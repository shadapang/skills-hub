//! 记忆进化因子引擎（Synapse V0.2 第一片）
//!
//! 吸收自 OpenHuman `agent/learning`（MIT）的 stability detector 模型：
//!   stability = base × cue_mult × state_mult
//!   base      = Σ(cue.weight × exp(-Δt/half_life(class)) × ln(1+evidence_count))
//!   cue_mult  = 2.0 显式证据（用户亲口说的）否则 1.0
//!   state_mult: Pinned=∞ Forgotten=0 其余 1
//! 阈值：≥1.5 Active / ≥0.7 Provisional / ≥0.4 Candidate / 其下 Forgotten
//! 与 OpenHuman 差异：Markdown-first（受管区块写回记忆页），SQLite 只存证据与因子；
//! 重建时机挂在 T2（每日）而非 30 分钟轮询。

use std::path::Path;

use anyhow::{Context, Result};
use rusqlite::Connection;
use serde::Serialize;

use super::memory_store::{memory_dir, imports_dir};

pub const TAU_PROMOTE: f64 = 1.5;
pub const TAU_PROVISIONAL: f64 = 0.7;
pub const TAU_EVICT: f64 = 0.4;

/// 类别 → 半衰期（天）。身份最久、沟通风格最快迭代——沿用 OpenHuman 取值。
fn half_life_days(class: &str) -> f64 {
    match class {
        "identity" => 90.0,
        "veto" => 60.0,
        "tooling" | "goal" => 30.0,
        "style" => 14.0,
        _ => 7.0, // channel 等
    }
}

/// 类别 → Active 预算（防胖内建于数学）。
fn class_budget(class: &str) -> usize {
    match class {
        "style" | "identity" => 4,
        "tooling" => 5,
        "veto" | "goal" => 3,
        _ => 5,
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Evidence {
    pub class: String, // identity/style/tooling/goal/veto/channel
    pub key: String,
    pub value: String,
    #[serde(default)]
    pub explicit: bool, // 用户显式表达（ CueFamily::Explicit，权重×2）
    pub at: i64,        // unix 秒
}

#[derive(Debug, serde::Serialize)]
pub struct Facet {
    pub class: String,
    pub key: String,
    pub value: String,
    pub score: f64,
    pub state: String, // Active / Provisional / Candidate / Forgotten
    pub evidence_count: u32,
}

fn ensure_factor_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS factor_evidence (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            class TEXT NOT NULL, key TEXT NOT NULL, value TEXT NOT NULL,
            explicit INTEGER NOT NULL DEFAULT 0, at INTEGER NOT NULL);
        CREATE INDEX IF NOT EXISTS idx_factor_evidence ON factor_evidence(class, key);
        CREATE TABLE IF NOT EXISTS factor_facets (
            class TEXT NOT NULL, key TEXT NOT NULL, value TEXT NOT NULL,
            score REAL NOT NULL, state TEXT NOT NULL,
            evidence_count INTEGER NOT NULL, rebuilt_at INTEGER NOT NULL,
            PRIMARY KEY (class, key));",
    )?;
    Ok(())
}

fn open_db(store: &super::skill_store::SkillStore) -> Result<Connection> {
    let conn = Connection::open(store.db_path())?;
    ensure_factor_schema(&conn)?;
    Ok(conn)
}

/// 记录一条证据（命令层调用；也供示例采集器用）。
pub fn record_evidence(store: &super::skill_store::SkillStore, e: &Evidence) -> Result<()> {
    let conn = open_db(store)?;
    conn.execute(
        "INSERT INTO factor_evidence (class, key, value, explicit, at) VALUES (?1,?2,?3,?4,?5)",
        rusqlite::params![e.class, e.key, e.value, e.explicit as i64, e.at],
    )?;
    Ok(())
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

/// 稳定度重建：聚合证据 → 打分 → 定态 → 预算裁剪 → 写因子表 + 渲染受管区块。
pub fn rebuild(central: &Path, store: &super::skill_store::SkillStore) -> Result<RebuildReport> {
    let conn = open_db(store)?;
    let now = now_secs();
    let mut rows: Vec<(String, String, String, i64, i64)> = Vec::new();
    {
        let mut stmt = conn.prepare("SELECT class, key, value, explicit, at FROM factor_evidence")?;
        rows = stmt
            .query_map([], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })?
            .filter_map(|r| r.ok())
            .collect();
    }

    // 按 (class,key) 聚合：value 取最近一条；显式证据计数
    #[derive(Clone)]
    struct Agg {
        value: String,
        last_at: i64,
        explicit: bool,
        count: u32,
        sum: f64,
    }
    let mut aggs: std::collections::HashMap<(String, String), Agg> = std::collections::HashMap::new();
    let mut order: Vec<(String, String)> = Vec::new();
    for (class, key, value, explicit, at) in &rows {
        let k = (class.clone(), key.clone());
        let e = aggs.entry(k.clone()).or_insert_with(|| {
            order.push(k.clone());
            Agg { value: value.clone(), last_at: *at, explicit: false, count: 0, sum: 0.0 }
        });
        e.count += 1;
        if *at > e.last_at || (*at == e.last_at && explicit != &0 && !e.explicit) {
            e.value = value.clone();
        }
        if *explicit != 0 {
            e.explicit = true;
        }
        e.last_at = e.last_at.max(*at);
        let hl = half_life_days(class) * 86400.0;
        let dt = (now - at).max(0) as f64;
        e.sum += (if *explicit != 0 { 2.0 } else { 1.0 }) * (-dt / hl).exp() * (1.0 + e.count as f64).ln();
    }

    // 打分 + 定态
    let mut facets: Vec<Facet> = Vec::new();
    for k in &order {
        let a = &aggs[k];
        let cue_mult = if a.explicit { 2.0 } else { 1.0 };
        let score = a.sum * cue_mult; // state_mult：Pinned/Forgotten V0.2 后续接 GUI
        let state = if score >= TAU_PROMOTE {
            "Active"
        } else if score >= TAU_PROVISIONAL {
            "Provisional"
        } else if score >= TAU_EVICT {
            "Candidate"
        } else {
            "Forgotten"
        };
        facets.push(Facet {
            class: k.0.clone(),
            key: k.1.clone(),
            value: a.value.clone(),
            score,
            state: state.to_string(),
            evidence_count: a.count,
        });
    }

    // 预算裁剪：每类 Active 超预算 → 降 Provisional
    let mut per_class: std::collections::HashMap<String, Vec<&mut Facet>> = std::collections::HashMap::new();
    for f in facets.iter_mut() {
        per_class.entry(f.class.clone()).or_default().push(f);
    }
    for (_, group) in per_class.iter_mut() {
        group.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
        let budget = class_budget(
            group.first().map(|f| f.class.as_str()).unwrap_or(""),
        );
        for (i, f) in group.iter_mut().enumerate() {
            if i >= budget && f.state == "Active" {
                f.state = "Provisional".into();
            }
        }
    }

    // 写因子表
    conn.execute("DELETE FROM factor_facets", [])?;
    for f in &facets {
        conn.execute(
            "INSERT OR REPLACE INTO factor_facets (class,key,value,score,state,evidence_count,rebuilt_at) VALUES (?1,?2,?3,?4,?5,?6,?7)",
            rusqlite::params![f.class, f.key, f.value, f.score, f.state, f.evidence_count, now],
        )?;
    }

    let active: Vec<&Facet> = facets.iter().filter(|f| f.state == "Active").collect();
    render_managed_blocks(central, &active)?;

    let report = RebuildReport {
        evidence_rows: rows.len(),
        facets_total: facets.len(),
        active: active.len(),
        provisional: facets.iter().filter(|f| f.state == "Provisional").count(),
        forgotten: facets.iter().filter(|f| f.state == "Forgotten").count(),
    };
    Ok(report)
}

/// 受管区块写回记忆页：`<!-- synapse:auto:CLASS -->` … `<!-- /synapse:auto:CLASS -->`
/// 人可以编辑区块外的内容；区块内以 Active 因子为准，每次重建覆盖。
fn render_managed_blocks(central: &Path, active: &[&Facet]) -> Result<()> {
    let targets = [
        ("identity", "03-用户画像.md", "## 自动画像（Synapse 因子）"),
        ("style", "01-协作风格.md", "## 自动风格（Synapse 因子）"),
        ("goal", "04-长期记忆.md", "## 自动目标（Synapse 因子）"),
    ];
    for (class, file, heading) in targets {
        let rows: Vec<&Facet> = active.iter().filter(|f| f.class == class).cloned().collect();
        let begin = format!("<!-- synapse:auto:{class} -->");
        let end = format!("<!-- /synapse:auto:{class} -->");
        let block = if rows.is_empty() {
            String::new()
        } else {
            let mut b = format!("{begin}
{heading}

| key | value | 稳定度 |
|---|---|---|
");
            for f in &rows {
                b.push_str(&format!("| {} | {} | {:.2} |
", f.key, f.value.replace('|', "／"), f.score));
            }
            b.push_str(&format!("
{end}
"));
            b
        };
        let path = memory_dir(central).join(file);
        let content = std::fs::read_to_string(&path).unwrap_or_default();
        let updated = match (content.find(&begin), content.find(&end)) {
            (Some(spos), Some(epos)) if epos >= spos => {
                let mut out = String::new();
                out.push_str(&content[..spos]);
                out.push_str(block.trim_end());
                out.push_str(&content[epos + end.len()..]);
                out
            }
            _ => {
                let mut out = content.clone();
                if !out.ends_with('\n') && !out.is_empty() {
                    out.push('\n');
                }
                if !block.is_empty() {
                    out.push('\n');
                    out.push_str(&block);
                }
                out
            }
        };
        if updated != content {
            std::fs::write(&path, updated)?;
        }
    }
    Ok(())
}

#[derive(Debug, serde::Serialize)]
pub struct RebuildReport {
    pub evidence_rows: usize,
    pub facets_total: usize,
    pub active: usize,
    pub provisional: usize,
    pub forgotten: usize,
}

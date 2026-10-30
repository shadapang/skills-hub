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

use walkdir::WalkDir;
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
    #[serde(default)]
    pub origin: String, // 来源标识（文件路径/事件 id）——同源证据按相关性折算，防分数通胀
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
            explicit INTEGER NOT NULL DEFAULT 0, at INTEGER NOT NULL,
            origin TEXT NOT NULL DEFAULT '');
        CREATE INDEX IF NOT EXISTS idx_factor_evidence ON factor_evidence(class, key);
        CREATE TABLE IF NOT EXISTS factor_facets (
            class TEXT NOT NULL, key TEXT NOT NULL, value TEXT NOT NULL,
            score REAL NOT NULL, state TEXT NOT NULL,
            evidence_count INTEGER NOT NULL, rebuilt_at INTEGER NOT NULL,
            PRIMARY KEY (class, key));",
    )?;
    // 旧库迁移：v1 无 origin 列
    let has_origin = conn
        .prepare("SELECT origin FROM factor_evidence LIMIT 1")
        .is_ok();
    if !has_origin {
        conn.execute_batch("ALTER TABLE factor_evidence ADD COLUMN origin TEXT NOT NULL DEFAULT '';")?;
    }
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
        "INSERT INTO factor_evidence (class, key, value, explicit, at, origin) VALUES (?1,?2,?3,?4,?5,?6)",
        rusqlite::params![e.class, e.key, e.value, e.explicit as i64, e.at, e.origin],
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
    let mut rows: Vec<(String, String, String, i64, i64, String)> = Vec::new();
    {
        let mut stmt =
            conn.prepare("SELECT class, key, value, explicit, at, origin FROM factor_evidence")?;
        rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            })?
            .filter_map(|r| r.ok())
            .collect();
    }

    // 按 (class,key) 聚合：value 取最近一条；显式证据计数
    #[derive(Clone)]
    struct ClusterAgg {
        last_at: i64,
        explicit: bool,
        count: u32,
    }
    #[derive(Clone)]
    struct Agg {
        value: String,
        last_at: i64,
        explicit: bool,
        count: u32,
        clusters: std::collections::HashMap<(String, String, String), ClusterAgg>,
        cluster_order: Vec<(String, String, String)>,
    }
    let mut aggs: std::collections::HashMap<(String, String), Agg> = std::collections::HashMap::new();
    let mut order: Vec<(String, String)> = Vec::new();
    // v2.1 聚合：按 (class,key,origin) 聚簇；n_eff = Σ_簇 c_i/(1+(c_i−1)×0.75)
    //（sqlite-memory-mcp 精确簇内折算）；非显式单簇因子受 single_origin_cap 封顶
    for (class, key, value, explicit, at, origin) in &rows {
        let k = (class.clone(), key.clone());
        let e = aggs.entry(k.clone()).or_insert_with(|| {
            order.push(k.clone());
            Agg {
                value: value.clone(),
                last_at: *at,
                explicit: false,
                count: 0,
                clusters: std::collections::HashMap::new(),
                cluster_order: Vec::new(),
            }
        });
        e.count += 1;
        if *at > e.last_at || (*at == e.last_at && explicit != &0 && !e.explicit) {
            e.value = value.clone();
        }
        if *explicit != 0 {
            e.explicit = true;
        }
        e.last_at = e.last_at.max(*at);
        let cluster_key = (k.0.clone(), k.1.clone(), origin.clone());
        let ce = e.clusters.entry(cluster_key).or_insert_with(|| {
            e.cluster_order.push((k.0.clone(), k.1.clone(), origin.clone()));
            ClusterAgg { last_at: *at, explicit: false, count: 0 }
        });
        ce.count += 1;
        if *at > ce.last_at {
            ce.last_at = *at;
        }
        if *explicit != 0 {
            ce.explicit = true;
        }
    }

    // 打分 + 定态
    let mut facets: Vec<Facet> = Vec::new();
    for k in &order {
        let a = &aggs[k];
        // v2.1：n_eff = Σ_簇 c_i/(1+(c_i−1)×0.75)（sqlite-memory-mcp 精确簇内折算）
        let mut n_eff = 0.0f64;
        let mut latest_at = a.last_at;
        for c in a.clusters.values() {
            let ci = c.count as f64;
            n_eff += ci / (1.0 + (ci - 1.0) * 0.75);
            latest_at = latest_at.max(c.last_at);
        }
        let hl = half_life_days(&k.0) * 86400.0;
        let dt = (now - latest_at).max(0) as f64;
        // base = 簇显式权重(2:1，任一显式簇即×2) × 最新簇 recency × ln(1+n_eff)
        let base_w = if a.explicit { 2.0 } else { 1.0 };
        let mut score = base_w * (-dt / hl).exp() * (1.0 + n_eff).ln();
        let cue_mult = if a.explicit { 2.0 } else { 1.0 };
        score *= cue_mult;
        if a.clusters.len() <= 1 && !a.explicit {
            // single_origin_cap：仅单一非显式来源时封顶（0.8×TAU_PROMOTE）——
            // 用户显式表达豁免：亲口说的不需要第二来源佐证
            score = score.min(0.8 * TAU_PROMOTE);
        }
        // state_mult：Pinned/Forgotten V0.2 后续接 GUI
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

/// 列出全部因子（GUI 因子视图；Active 优先、按分数降序）。
pub fn list_facets(store: &super::skill_store::SkillStore) -> Result<Vec<Facet>> {
    let conn = open_db(store)?;
    let mut stmt = conn.prepare(
        "SELECT class, key, value, score, state, evidence_count FROM factor_facets
         ORDER BY CASE state WHEN 'Active' THEN 0 WHEN 'Provisional' THEN 1 WHEN 'Candidate' THEN 2 ELSE 3 END,
                  score DESC",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(Facet {
                class: r.get(0)?,
                key: r.get(1)?,
                value: r.get(2)?,
                score: r.get(3)?,
                state: r.get(4)?,
                evidence_count: r.get(5)?,
            })
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}


// ── 证据采集（每日全链第一步）：从日记与 imports 挖隐式证据 ──

/// 从已收集数据挖证据写入 factor_evidence：
/// ① 日记 skills_used → tooling（origin=日记文件）
/// ② imports 记忆/核心文件 → style/veto/identity（origin=源文件；文件持续存在=每日强化，
///    配合半衰期实现"用进废退"；文件消失后停止强化、自然衰减）
/// 返回新增证据条数。
pub fn collect_evidence(central: &Path, store: &super::skill_store::SkillStore) -> Result<u32> {
    let mut added = 0u32;
    let now = now_secs();

    // ① 日记 skills_used → tooling
    let ddir = super::memory_store::diary_dir(central);
    if ddir.is_dir() {
        for entry in WalkDir::new(&ddir)
            .max_depth(1)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            let p = entry.path();
            if !p.is_file() || !p.extension().map(|x| x == "md").unwrap_or(false) {
                continue;
            }
            let content = std::fs::read_to_string(p).unwrap_or_default();
            let header = super::memory_store::parse_diary_header(&content);
            if !header.header_ok {
                continue;
            }
            let mtime = p
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(now);
            for skill in &header.skills_used {
                if skill.is_empty() {
                    continue;
                }
                record_evidence(
                    store,
                    &Evidence {
                        class: "tooling".into(),
                        key: skill.clone(),
                        value: format!("{skill} 用于 {}", header.date),
                        explicit: false,
                        at: mtime,
                        origin: p.to_string_lossy().replace('\\', "/"),
                    },
                )?;
                added += 1;
            }
        }
    }

    // ② imports 文件 → 隐式因子（按文件名启发式分类）
    let idir = imports_dir(central);
    if idir.is_dir() {
        for entry in WalkDir::new(&idir)
            .max_depth(4)
            .into_iter()
            .filter_entry(|e| {
                let n = e.file_name().to_string_lossy();
                n != "MANIFEST.md" && n != ".import-meta.json"
            })
            .filter_map(|e| e.ok())
        {
            let p = entry.path();
            if !p.is_file() || !p.extension().map(|x| x == "md").unwrap_or(false) {
                continue;
            }
            let stem = p
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase();
            let class = if stem.contains("feedback") || stem.contains("veto") || stem.contains("rule") {
                "veto"
            } else if stem.contains("identity") || stem.contains("soul") || stem.contains("agents")
                || stem.contains("user") || stem.contains("profile")
            {
                "identity"
            } else if stem == "memory" || stem.starts_with("kb-") || stem.contains("review") {
                continue; // 索引/评审类不入因子
            } else {
                "style"
            };
            let mtime = p
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(now);
            record_evidence(
                store,
                &Evidence {
                    class: class.into(),
                    key: stem.clone(),
                    value: stem,
                    explicit: false,
                    at: mtime,
                    origin: p.to_string_lossy().replace('\\', "/"),
                },
            )?;
            added += 1;
        }
    }
    Ok(added)
}

// ── T5 每周蒸馏：因子 Active + 近 7 日日记 + 项目核心资料 → 重建 04-长期记忆 ──

use super::memory_store::diary_dir;

#[derive(Debug, serde::Serialize)]
pub struct WeeklyDistillReport {
    pub version: String,
    pub active_facets: usize,
    pub diary_rows: usize,
    pub core_docs: usize,
}

fn month_label(iso: &str) -> String {
    let parts: Vec<&str> = iso.split('-').collect();
    if parts.len() == 3 {
        format!("{}年{}月", parts[0], parts[1].trim_start_matches('0'))
    } else {
        iso.to_string()
    }
}

/// T5（每周日 / 手动）：重建 04-长期记忆。
/// 结构：版本头 + 近 7 日主线（日记）+ 关键决策与铁律（Active veto/identity/goal 因子）
///     + 技能活跃度（Active tooling）+ 项目核心资料索引（imports 中项目仓库文件）。
pub fn run_weekly_distill(central: &Path, store: &super::skill_store::SkillStore) -> Result<WeeklyDistillReport> {
    use super::memory_store::parse_diary_header;
    let today = super::memory_store::today_iso();
    let week_ago = super::memory_store::shift_iso_date(&today, -7).unwrap_or_else(|| today.clone());

    // 近 7 日日记行
    let mut diary_rows: Vec<(String, String, String)> = Vec::new();
    let ddir = diary_dir(central);
    if ddir.is_dir() {
        for entry in WalkDir::new(&ddir).max_depth(1).into_iter().filter_map(|e| e.ok()) {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
            let Some(iso) = super::memory_store::extract_date_from_diary_filename(&name) else {
                continue;
            };
            if iso < week_ago {
                continue;
            }
            let agent = name.trim_end_matches(&format!("-{iso}.md")).to_string();
            let content = std::fs::read_to_string(p).unwrap_or_default();
            diary_rows.push((iso, agent, super::memory_store::extract_summary(&content, 2)));
        }
    }
    diary_rows.sort();
    diary_rows.reverse(); // 最新在前

    // Active 因子
    let facets = list_facets(store)?;
    let active: Vec<&Facet> = facets.iter().filter(|f| f.state == "Active").collect();
    let veto_identity: Vec<&Facet> = active
        .iter()
        .filter(|f| matches!(f.class.as_str(), "veto" | "identity" | "goal"))
        .map(|f| *f)
        .collect();
    let tooling: Vec<&Facet> = active
        .iter()
        .filter(|f| f.class == "tooling")
        .map(|f| *f)
        .collect();

    // 项目核心资料索引（imports 下 *-proj 代理的文件）
    let mut core_docs: Vec<String> = Vec::new();
    let idir = imports_dir(central);
    for entry in WalkDir::new(&idir).max_depth(3).into_iter().filter_map(|e| e.ok()) {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let rel = p.strip_prefix(&idir).unwrap_or(p).to_string_lossy().replace('\\', "/");
        if rel.ends_with("MANIFEST.md") {
            continue;
        }
        if let Some(agent_dir) = rel.split('/').next() {
            if agent_dir.ends_with("-proj") {
                core_docs.push(rel);
            }
        }
    }
    core_docs.sort();

    // 版本号递增
    let path04 = memory_dir(central).join("04-长期记忆.md");
    let existing = std::fs::read_to_string(&path04).unwrap_or_default();
    let prev_version = existing
        .lines()
        .find(|l| l.trim_start().starts_with("版本：V"))
        .and_then(|l| {
            l.trim_start()
                .trim_start_matches("版本：V")
                .trim_end_matches(|c: char| !c.is_ascii_digit())
                .parse::<u32>()
                .ok()
        })
        .unwrap_or(0);

    let mut doc = format!(
        "# 04-长期记忆\n\n> 跨会话持久保存的重要知识与结论。由每周蒸馏（T5）自动重建：近 7 日主线 + Active 因子 + 项目核心资料索引。\n\n版本：V{} | 最近蒸馏：{today}\n",
        prev_version + 1
    );

    doc.push_str(&format!("\n## 近 7 日主线（{week_ago} ~ {today}）\n\n"));
    if diary_rows.is_empty() {
        doc.push_str("（本周无日记）\n");
    } else {
        doc.push_str("| 日期 | Agent | 摘要 |\n|---|---|---|\n");
        for (iso, agent, summary) in &diary_rows {
            doc.push_str(&format!(
                "| {iso} | {agent} | {} |\n",
                summary.replace('|', "／")
            ));
        }
    }

    doc.push_str("\n## 关键决策与铁律（Active 因子）\n\n");
    if veto_identity.is_empty() {
        doc.push_str("（暂无 Active 的 veto/identity/goal 因子）\n");
    } else {
        doc.push_str("| 类别 | key | 内容 | 稳定度 |\n|---|---|---|---|\n");
        for f in &veto_identity {
            doc.push_str(&format!(
                "| {} | {} | {} | {:.2} |\n",
                f.class,
                f.key,
                f.value.replace('|', "／"),
                f.score
            ));
        }
    }

    doc.push_str("\n## 技能活跃度（Active tooling）\n\n");
    if tooling.is_empty() {
        doc.push_str("（暂无 Active 技能因子）\n");
    } else {
        doc.push_str(&format!(
            "{}\n",
            tooling.iter().map(|f| f.key.as_str()).collect::<Vec<_>>().join("、")
        ));
    }

    doc.push_str("\n## 项目核心资料索引\n\n");
    if core_docs.is_empty() {
        doc.push_str("（无）\n");
    } else {
        doc.push_str(&format!(
            "项目仓库根级宪法文件（AGENTS/CLAUDE/MEMORY/RULES/ARCHITECTURE 等）已集中至 imports，共 {} 份：\n\n",
            core_docs.len()
        ));
        for rel in &core_docs {
            doc.push_str(&format!("- `{rel}`\n"));
        }
    }

    std::fs::write(&path04, doc)?;

    Ok(WeeklyDistillReport {
        version: format!("V{}", prev_version + 1),
        active_facets: active.len(),
        diary_rows: diary_rows.len(),
        core_docs: core_docs.len(),
    })
}

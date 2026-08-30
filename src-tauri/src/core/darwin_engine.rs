//! 达尔文 Gene 引擎骨架（Synapse V0.2 模块②）
//!
//! 吸收 evolver（MIT）：Gene 五件套 schema、信号→Gene 选择、干跑计划、审计事件。
//! 安全边界：forbidden_paths 硬拒绝；allow_self_modify 默认 false；
//! V0.2 只干跑（零改动技能目录），执行版随 V0.3 鲁班 LLM 一起落地。

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::Serialize;

use super::memory_store::memory_dir;

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct GeneConstraints {
    #[serde(default)]
    pub max_files: Option<u32>,
    #[serde(default)]
    pub forbidden_paths: Vec<String>,
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct Gene {
    pub id: String,      // 必须 gene_ 前缀 snake_case
    pub category: String, // repair | optimize | innovate
    #[serde(default)]
    pub signals_match: Vec<String>,
    #[serde(default)]
    pub preconditions: Vec<String>,
    #[serde(default)]
    pub strategy: Vec<String>,
    #[serde(default)]
    pub constraints: Option<GeneConstraints>,
    #[serde(default)]
    pub validation: Vec<String>,
    // 未知字段透传（evolver seed 含 summary/anti_patterns 等可选字段），不拒绝
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

pub fn genes_dir(central: &Path) -> PathBuf {
    central.join("genes")
}

#[derive(Debug, serde::Serialize)]
pub struct GeneLoadReport {
    pub loaded: usize,
    pub rejected: Vec<String>,
}

pub fn load_genes(central: &Path) -> Result<(Vec<Gene>, GeneLoadReport)> {
    let dir = genes_dir(central);
    std::fs::create_dir_all(&dir)?;
    let mut genes = Vec::new();
    let mut rejected = Vec::new();
    for entry in std::fs::read_dir(&dir)?.flatten() {
        let p = entry.path();
        if !p.is_file() || !p.to_string_lossy().ends_with(".json") {
            continue;
        }
        let raw = std::fs::read_to_string(&p)?;
        match serde_json::from_str::<Gene>(&raw) {
            Ok(g) => {
                if let Err(reason) = validate_gene(&g) {
                    rejected.push(format!("{}: {reason}", g.id));
                } else {
                    genes.push(g);
                }
            }
            Err(err) => rejected.push(format!("{}: {err}", p.display())),
        }
    }
    let report = GeneLoadReport { loaded: genes.len(), rejected };
    Ok((genes, report))
}

fn validate_gene(g: &Gene) -> Result<()> {
    if !g.id.starts_with("gene_")
        || !g.id[5..]
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    {
        bail!("id 必须 gene_ 前缀 snake_case");
    }
    if !matches!(g.category.as_str(), "repair" | "optimize" | "innovate") {
        bail!("category 必须是 repair/optimize/innovate");
    }
    if g.signals_match.is_empty() {
        bail!("signals_match 不能为空");
    }
    if g.strategy.is_empty() {
        bail!("strategy 不能为空");
    }
    Ok(())
}

/// 信号扫描（MVP）：从给定文本语料中挑出命中任一 Gene 信号的条目。
pub fn scan_signals(texts: &[String], genes: &[Gene]) -> Vec<String> {
    let mut signals = Vec::new();
    for t in texts {
        let lower = t.to_lowercase();
        for g in genes {
            for sig in &g.signals_match {
                if lower.contains(&sig.to_lowercase()) && !signals.contains(sig) {
                    signals.push(sig.clone());
                }
            }
        }
    }
    signals
}

#[derive(Debug, serde::Serialize)]
pub struct Selection {
    pub gene_id: String,
    pub matched_signals: Vec<String>,
}

/// 选择器：信号 ↔ Gene 匹配评分（命中信号数降序）；无匹配返回空（提示新建 Gene）。
pub fn select(genes: &[Gene], signals: &[String]) -> Vec<Selection> {
    let mut out = Vec::new();
    for g in genes {
        let matched: Vec<String> = g
            .signals_match
            .iter()
            .filter(|sig| {
                signals
                    .iter()
                    .any(|s| s.to_lowercase().contains(&sig.to_lowercase()))
            })
            .cloned()
            .collect();
        if !matched.is_empty() {
            out.push(Selection { gene_id: g.id.clone(), matched_signals: matched });
        }
    }
    out.sort_by(|a, b| b.matched_signals.len().cmp(&a.matched_signals.len()));
    out
}

fn events_log(central: &Path) -> PathBuf {
    memory_dir(central).join("_logs/darwin-events.jsonl")
}

fn audit(central: &Path, event: serde_json::Value) -> Result<()> {
    use std::io::Write;
    let path = events_log(central);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&path)?;
    writeln!(f, "{event}")?;
    Ok(())
}

#[derive(Debug, serde::Serialize)]
pub struct PlanReport {
    pub gene_id: String,
    pub target: String,
    pub plan_path: String,
    pub forbidden_hits: Vec<String>,
    pub dry_run: bool,
}

/// 干跑：生成进化计划文件（零改动技能目录），forbidden_paths 命中即拒绝并留审计。
pub fn dry_run(
    central: &Path,
    gene: &Gene,
    signals: &[String],
    target: &Path,
) -> Result<PlanReport> {
    // forbidden_paths 检查（目标路径规范化后前缀匹配）
    let target_norm = target.to_string_lossy().replace(chr_bs(), "/");
    let mut forbidden_hits = Vec::new();
    if let Some(constraints) = &gene.constraints {
        for fp in &constraints.forbidden_paths {
            let fp_norm = fp.replace("**", "");
            let fp_norm = fp_norm.trim_end_matches('/');
            if !fp_norm.is_empty() && target_norm.contains(fp_norm) {
                forbidden_hits.push(fp.clone());
            }
        }
    }
    if !forbidden_hits.is_empty() {
        audit(
            central,
            serde_json::json!({
                "event": "plan_rejected", "gene": gene.id,
                "target": target_norm, "forbidden": forbidden_hits, "at": now_secs()
            }),
        )?;
        bail!("forbidden_paths 命中：{}", forbidden_hits.join(", "));
    }

    let ts = now_secs();
    let plan_path = memory_dir(central).join(format!("_logs/darwin-plan-{}-{ts}.md", gene.id));
    let mut plan = format!(
        "# 达尔文进化计划（干跑）\n\n- Gene: {}\n- 类别: {}\n- 目标: {}\n- 命中信号: {}\n- 时间: {ts}\n\n## 前置条件\n",
        gene.id,
        gene.category,
        target_norm,
        signals.join("、")
    );
    for p in &gene.preconditions {
        plan.push_str(&format!("- [ ] {p}\n"));
    }
    plan.push_str("\n## 策略步骤\n");
    for (i, st) in gene.strategy.iter().enumerate() {
        plan.push_str(&format!("{}. {st}\n", i + 1));
    }
    plan.push_str("\n## 约束\n");
    if let Some(c) = &gene.constraints {
        if let Some(mf) = c.max_files {
            plan.push_str(&format!("- 最多改动 {mf} 个文件\n"));
        }
        for fp in &c.forbidden_paths {
            plan.push_str(&format!("- 禁止路径: {fp}\n"));
        }
    }
    plan.push_str("\n## 验证命令\n");
    for v in &gene.validation {
        plan.push_str(&format!("- [ ] {v}\n"));
    }
    plan.push_str("\n> V0.2 干跑：本计划未执行任何改动。执行版（V0.3）接净收益门控 + 回滚。\n");
    std::fs::write(&plan_path, plan)?;
    audit(
        central,
        serde_json::json!({
            "event": "plan_dry_run", "gene": gene.id,
            "target": target_norm, "signals": signals, "at": now_secs()
        }),
    )?;
    Ok(PlanReport {
        gene_id: gene.id.clone(),
        target: target_norm,
        plan_path: plan_path.to_string_lossy().replace(chr_bs(), "/"),
        forbidden_hits,
        dry_run: true,
    })
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

fn chr_bs() -> char {
    char::from(92)
}

// ── S3 自动扫描：T2 归档后对最新日记语料跑 信号→Gene→干跑 ──

/// 从最近日记（ yesterday+today ）构建语料，扫描信号并干跑最优 Gene。
/// 无 Gene 或无信号时返回 Ok(None)（静默跳过，不报错）。
pub fn auto_scan(
    central: &Path,
    store: &super::skill_store::SkillStore,
) -> Result<Option<PlanReport>> {
    let (genes, _report) = load_genes(central)?;
    if genes.is_empty() {
        return Ok(None);
    }
    // 语料：最近两天的日记全文 + 05 归档内容
    let today = super::memory_store::today_iso();
    let yesterday = super::memory_store::shift_iso_date(&today, -1).unwrap_or_else(|| today.clone());
    let mut corpus: Vec<String> = Vec::new();
    let ddir = super::memory_store::diary_dir(central);
    for iso in [&yesterday, &today] {
        for entry in std::fs::read_dir(&ddir)?.flatten() {
            let p = entry.path();
            let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
            if name.contains(iso) && name.ends_with(".md") {
                if let Ok(c) = std::fs::read_to_string(&p) {
                    corpus.push(c);
                }
            }
        }
    }
    let m05 = super::memory_store::memory_dir(central).join("05-短期记忆归档.md");
    if let Ok(c) = std::fs::read_to_string(&m05) {
        corpus.push(c);
    }
    let signals = scan_signals(&corpus, &genes);
    if signals.is_empty() {
        return Ok(None);
    }
    let selections = select(&genes, &signals);
    let Some(best) = selections.first() else {
        return Ok(None);
    };
    let gene = genes.iter().find(|g| g.id == best.gene_id).unwrap();
    let target = central.to_path_buf();
    dry_run(central, gene, &signals, &target).map(Some)
}

// ── V0.3 执行版：repair 类 Gene 的计划执行（净收益门控 + 验证失败回滚） ──

use super::luban;

#[derive(Debug, serde::Serialize)]
pub struct ExecuteReport {
    pub gene_id: String,
    pub target: String,
    pub executed: bool,
    pub rolled_back: bool,
    pub score: Option<u32>,
    pub reason: String,
}

fn forbidden_hits(gene: &Gene, target: &Path) -> Vec<String> {
    let target_norm = target.to_string_lossy().replace(chr_bs(), "/");
    let mut hits = Vec::new();
    if let Some(constraints) = &gene.constraints {
        for fp in &constraints.forbidden_paths {
            let fp_norm = fp.replace("**", "");
            let fp_norm = fp_norm.trim_end_matches('/');
            if !fp_norm.is_empty() && target_norm.contains(fp_norm) {
                hits.push(fp.clone());
            }
        }
    }
    hits
}

/// 执行 repair 类 Gene：目标技能的 SKILL.md 由 LLM 生成/打磨，
/// 净收益门控（quality_score 棘轮）+ gene.validation 验证 + 失败回滚（恢复原状）。
/// innovate/optimize 类 V0.3 仍干跑（返回未执行）。
pub fn execute_plan_with(
    central: &Path,
    store: &super::skill_store::SkillStore,
    gene: &Gene,
    target: &Path,
    llm: &dyn Fn(&str) -> Result<String>,
) -> Result<ExecuteReport> {
    let target_norm = target.to_string_lossy().replace(chr_bs(), "/");
    let fail = |rolled_back: bool, reason: String| -> ExecuteReport {
        ExecuteReport {
            gene_id: gene.id.clone(),
            target: target_norm.clone(),
            executed: false,
            rolled_back,
            score: None,
            reason,
        }
    };

    if gene.category != "repair" {
        return Ok(fail(false, format!("{} 类 Gene V0.3 仅支持干跑", gene.category)));
    }
    let hits = forbidden_hits(gene, target);
    if !hits.is_empty() {
        audit(central, serde_json::json!({"event":"execute_rejected","gene":gene.id,"target":target_norm,"forbidden":hits,"at":now_secs()}))?;
        return Ok(fail(false, format!("forbidden_paths 命中：{}", hits.join(", "))));
    }

    let skill_md = target.join("SKILL.md");
    let pre_existed = skill_md.exists();
    let pre_content = if pre_existed {
        std::fs::read_to_string(&skill_md).unwrap_or_default()
    } else {
        String::new()
    };

    // 生成/打磨内容（polish_with 内含棘轮与备份）
    let polish_report = if pre_existed {
        super::luban::polish_with(central, target.file_name().unwrap_or_default().to_string_lossy().as_ref(), llm)?
    } else {
        // 缺 SKILL.md：LLM 生成骨架（策略步骤作为生成要求）
        let prompt = format!(
            "为技能目录 {} 生成完整 SKILL.md。要求：\n{}\n\n只输出完整 SKILL.md（含 YAML frontmatter：name={}, description 20-1024 字符）。",
            target_norm,
            gene.strategy.iter().enumerate().map(|(i, st)| format!("{}. {st}", i + 1)).collect::<Vec<_>>().join("\n"),
            target.file_name().unwrap_or_default().to_string_lossy()
        );
        let content = llm(&prompt)?;
        let new_score = super::luban::quality_score(&content);
        if new_score == 0 {
            return Ok(fail(false, format!("LLM 生成内容质量分为 0，放弃写入")));
        }
        std::fs::create_dir_all(target)?;
        std::fs::write(&skill_md, content)?;
        super::luban::PolishReport {
            skill: target.file_name().unwrap_or_default().to_string_lossy().to_string(),
            old_score: 0,
            new_score,
            accepted: true,
            backup: None,
            reason: "新建 SKILL.md".into(),
        }
    };

    // 验证 gene.validation（白名单语义：可识别的检查才执行，未知跳过）
    let final_content = std::fs::read_to_string(&skill_md).unwrap_or_default();
    let mut validation_failed: Vec<String> = Vec::new();
    for v in &gene.validation {
        let vl = v.to_lowercase();
        if vl.contains("skill.md") && (vl.contains("存在") || vl.contains("exist")) {
            if !skill_md.exists() {
                validation_failed.push(v.clone());
            }
        } else if vl.contains("frontmatter") && vl.contains("解析") || vl.contains("pars") {
            let ok = final_content.starts_with("---")
                && final_content.lines().take(15).any(|l| l.trim_start().starts_with("name:"));
            if !ok {
                validation_failed.push(v.clone());
            }
        } else if vl.contains("description") && vl.contains("非空") {
            let has_desc = final_content.lines().any(|l| {
                let t = l.trim_start();
                t.starts_with("description:") && t.len() > "description:".len() + 3
            });
            if !has_desc {
                validation_failed.push(v.clone());
            }
        }
        // 未知验证命令：跳过（白名单外不执行任意命令）
    }

    if !validation_failed.is_empty() {
        // 回滚：恢复原内容或删除新建文件
        if pre_existed {
            std::fs::write(&skill_md, pre_content)?;
        } else {
            let _ = std::fs::remove_file(&skill_md);
        }
        audit(central, serde_json::json!({
            "event":"execute_rolled_back","gene":gene.id,"target":target_norm,
            "validation_failed":validation_failed,"at":now_secs()
        }))?;
        return Ok(ExecuteReport {
            gene_id: gene.id.clone(),
            target: target_norm,
            executed: false,
            rolled_back: true,
            score: Some(polish_report.new_score),
            reason: format!("验证失败回滚：{}", validation_failed.join("、")),
        });
    }

    audit(central, serde_json::json!({
        "event":"execute_ok","gene":gene.id,"target":target_norm,
        "score":polish_report.new_score,"at":now_secs()
    }))?;
    Ok(ExecuteReport {
        gene_id: gene.id.clone(),
        target: target_norm,
        executed: true,
        rolled_back: false,
        score: Some(polish_report.new_score),
        reason: format!("执行成功（{}）", polish_report.reason),
    })
}

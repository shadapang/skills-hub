//! Skill evolution batch command (Synapse V0.3+).
//!
// Wraps the existing single-skill luban polish + darwin execute_plan paths
//! so a user can pick N skills in the My Skills view and trigger them in one
//! click. The LLM endpoint, system prompt, ratchet, and backup rotation are
//! all reused as-is from `core::luban` / `core::darwin_engine` — this command
//! is a thin orchestrator, not a new polishing pipeline.
//!
// Naming discipline (PR #110 lesson): this file is its own submodule;
//! `commands/mod.rs` only re-exports it. No business logic is pasted back into
//! mod.rs.

use std::path::Path;

use serde::{Deserialize, Serialize};
use tauri::State;

use crate::core::central_repo::resolve_central_repo_path;
use crate::core::darwin_engine::{self, Gene};
use crate::core::luban::{self, PolishReport};
use crate::core::skill_store::SkillStore;
use std::fs;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EvolutionMode {
    /// Reuse `luban::polish_real` for each skill (LLM-driven, 9-dim quality
    /// score ratchet). Default mode.
    Polish,
    /// Reuse `darwin_engine::execute_plan_with` for each skill against the
    /// best matching Gene. Currently the only Gene category that runs is
    /// `repair` (darwin_engine.rs gates the others to dry-run).
    ExecutePlan,
}

#[derive(Debug, Serialize)]
pub struct EvolutionItemReport {
    pub skill: String,
    pub mode: String,
    pub ok: bool,
    pub accepted: bool,
    pub old_score: Option<u32>,
    pub new_score: Option<u32>,
    pub backup: Option<String>,
    pub reason: String,
}

#[derive(Debug, Serialize)]
pub struct EvolutionBatchReport {
    pub mode: String,
    pub total: usize,
    pub executed: usize,
    pub accepted: usize,
    pub rejected: usize,
    pub errored: usize,
    pub llm_configured: bool,
    pub items: Vec<EvolutionItemReport>,
}

fn resolve_central(
    app: &tauri::AppHandle,
    store: &SkillStore,
) -> Result<std::path::PathBuf, String> {
    resolve_central_repo_path(app, store).map_err(|e| format!("{e:#}"))
}

/// Run polish (or execute_plan) over a batch of skills.
///
/// Each skill is processed independently — a failure in one does not abort the
/// others. The function returns once every skill has either succeeded,
/// declined by the ratchet, or errored. The result list is order-preserved
/// (input order).
#[tauri::command]
pub async fn evolution_batch_run(
    app: tauri::AppHandle,
    store: State<'_, SkillStore>,
    skill_names: Vec<String>,
    mode: Option<EvolutionMode>,
) -> Result<EvolutionBatchReport, String> {
    let mode = mode.unwrap_or(EvolutionMode::Polish);
    let mode_label = match mode {
        EvolutionMode::Polish => "polish",
        EvolutionMode::ExecutePlan => "execute_plan",
    };

    let central = resolve_central(&app, &store)?;
    let store = store.inner().clone();

    tauri::async_runtime::spawn_blocking(move || {
        run_batch(&central, &store, &skill_names, &mode, mode_label)
    })
    .await
    .map_err(|e| format!("{e:#}"))?
    .map_err(|e| format!("{e:#}"))
}

fn run_batch(
    central: &Path,
    store: &SkillStore,
    skill_names: &[String],
    mode: &EvolutionMode,
    mode_label: &str,
) -> anyhow::Result<EvolutionBatchReport> {
    use anyhow::Context;

    let llm_configured = match luban::load_llm_config(central) {
        Ok(cfg) if cfg.enabled && !cfg.api_key.is_empty() => true,
        _ => false,
    };

    // For execute_plan mode we need a Gene; pick the first available one. V0.3
    // will only execute `repair` Genes against the selected skills.
    let selected_gene: Option<Gene> = if matches!(mode, EvolutionMode::ExecutePlan) {
        let (genes, _report) = darwin_engine::load_genes(central)
            .context("加载 genes/ 失败（execute_plan 模式需要 Gene）")?;
        genes.into_iter().find(|g| g.category == "repair")
    } else {
        None
    };

    let mut items: Vec<EvolutionItemReport> = Vec::with_capacity(skill_names.len());
    let mut executed = 0usize;
    let mut accepted = 0usize;
    let mut rejected = 0usize;
    let mut errored = 0usize;

    for name in skill_names {
        if name.is_empty() {
            items.push(EvolutionItemReport {
                skill: name.clone(),
                mode: mode_label.to_string(),
                ok: false,
                accepted: false,
                old_score: None,
                new_score: None,
                backup: None,
                reason: "技能名为空，已跳过".into(),
            });
            errored += 1;
            continue;
        }

        let result = match mode {
            EvolutionMode::Polish => {
                run_polish_one(central, store, name, &mut items, mode_label)
            }
            EvolutionMode::ExecutePlan => {
                run_execute_one(central, store, name, selected_gene.as_ref(), &mut items, mode_label)
            }
        };

        match result {
            Ok(RunOutcome::Accepted) => {
                executed += 1;
                accepted += 1;
            }
            Ok(RunOutcome::Rejected) => {
                executed += 1;
                rejected += 1;
            }
            Err(e) => {
                items.push(EvolutionItemReport {
                    skill: name.clone(),
                    mode: mode_label.to_string(),
                    ok: false,
                    accepted: false,
                    old_score: None,
                    new_score: None,
                    backup: None,
                    reason: format!("{e:#}"),
                });
                errored += 1;
            }
        }
    }

    Ok(EvolutionBatchReport {
        mode: mode_label.to_string(),
        total: skill_names.len(),
        executed,
        accepted,
        rejected,
        errored,
        llm_configured,
        items,
    })
}

enum RunOutcome {
    Accepted,
    Rejected,
}

fn run_polish_one(
    central: &Path,
    _store: &SkillStore,
    name: &str,
    items: &mut Vec<EvolutionItemReport>,
    mode_label: &str,
) -> anyhow::Result<RunOutcome> {
    // Reuse the exact ratchet + backup rotation as `luban_polish_skill`.
    let report: PolishReport = luban::polish_real(central, _store, name)?;
    let outcome = if report.accepted {
        RunOutcome::Accepted
    } else {
        RunOutcome::Rejected
    };
    items.push(EvolutionItemReport {
        skill: name.to_string(),
        mode: mode_label.to_string(),
        ok: true,
        accepted: report.accepted,
        old_score: Some(report.old_score),
        new_score: Some(report.new_score),
        backup: report.backup,
        reason: report.reason,
    });
    Ok(outcome)
}

fn run_execute_one(
    central: &Path,
    _store: &SkillStore,
    name: &str,
    gene: Option<&Gene>,
    items: &mut Vec<EvolutionItemReport>,
    mode_label: &str,
) -> anyhow::Result<RunOutcome> {
    let gene = match gene {
        Some(g) => g,
        None => {
            items.push(EvolutionItemReport {
                skill: name.to_string(),
                mode: mode_label.to_string(),
                ok: true,
                accepted: false,
                old_score: None,
                new_score: None,
                backup: None,
                reason: "execute_plan 模式无 repair Gene（genes/ 为空或无 repair 类），跳过".into(),
            });
            return Ok(RunOutcome::Rejected);
        }
    };

    let cfg = luban::load_llm_config(central)?;
    let system = luban::polish_system_prompt(central);
    let llm = |prompt: &str| -> anyhow::Result<String> { luban::chat(&cfg, &system, prompt) };

    let target = central.join(name);
    let report = darwin_engine::execute_plan_with(central, _store, gene, &target, &llm)?;

    let outcome = if report.executed && !report.rolled_back {
        RunOutcome::Accepted
    } else {
        RunOutcome::Rejected
    };
    items.push(EvolutionItemReport {
        skill: name.to_string(),
        mode: mode_label.to_string(),
        ok: true,
        accepted: report.executed && !report.rolled_back,
        old_score: None,
        new_score: report.score,
        backup: None,
        reason: report.reason,
    });
    Ok(outcome)
}

// ── 静态质量分批量查询（feat/evolution-ui） ─────────────────────────────────

#[derive(Debug, Serialize)]
pub struct QualityScoreEntry {
    pub skill: String,
    pub score: u32,
}

/// Batch 9-dim ratchet quality score for a list of skill names.
///
/// Reads each `<central>/<skill_name>/SKILL.md`, runs `luban::quality_score`,
/// and returns the score. Per-skill errors are isolated: a single missing or
/// unreadable file does not abort the batch — that skill is simply absent
/// from the returned vector. Designed for the GUI to populate the
/// "quality score" column / card on startup; not part of the evolution
/// pipeline itself.
#[tauri::command]
pub async fn compute_quality_scores(
    app: tauri::AppHandle,
    store: State<'_, SkillStore>,
    skill_names: Vec<String>,
) -> Result<Vec<QualityScoreEntry>, String> {
    let central = resolve_central(&app, &store)?;

    tauri::async_runtime::spawn_blocking(move || {
        let mut out: Vec<QualityScoreEntry> = Vec::with_capacity(skill_names.len());
        for name in skill_names {
            if name.is_empty() {
                continue;
            }
            let path = central.join(&name).join("SKILL.md");
            match fs::read_to_string(&path) {
                Ok(content) => out.push(QualityScoreEntry {
                    skill: name,
                    score: luban::quality_score(&content),
                }),
                Err(_) => {
                    // 静默跳过：单个技能读不到不阻塞整批；GUI 端无分数显示即可
                    continue;
                }
            }
        }
        Ok::<Vec<QualityScoreEntry>, anyhow::Error>(out)
    })
    .await
    .map_err(|e| format!("{e:#}"))?
    .map_err(|e| format!("{e:#}"))
}

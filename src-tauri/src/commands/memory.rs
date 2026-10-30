//! Memory & diary Tauri commands — V0.1 记忆地基
//!
//! 命名纪律（PR #110 教训）：本文件独立成模块，commands/mod.rs 只挂 `pub mod memory;`，
//! 不把实现体粘贴进 mod.rs，避免同名函数遮蔽。

use tauri::State;

use crate::core::central_repo::resolve_central_repo_path;
use crate::core::luban::{self, PolishReport};
use crate::core::memory_store::{
    self, DiaryEntry, MemoryInitReport, MemoryStatus,
};
use crate::core::skill_store::SkillStore;

fn resolve_central(
    app: &tauri::AppHandle,
    store: &SkillStore,
) -> Result<std::path::PathBuf, String> {
    resolve_central_repo_path(app, store).map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub async fn memory_status(
    app: tauri::AppHandle,
    store: State<'_, SkillStore>,
) -> Result<MemoryStatus, String> {
    let central = resolve_central(&app, &store)?;
    let store = store.inner().clone();
    tauri::async_runtime::spawn_blocking(move || memory_store::memory_status(&central, &store))
        .await
        .map_err(|e| format!("{e:#}"))?
        .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub async fn memory_init(
    app: tauri::AppHandle,
    store: State<'_, SkillStore>,
    force: Option<bool>,
) -> Result<MemoryInitReport, String> {
    let central = resolve_central(&app, &store)?;
    tauri::async_runtime::spawn_blocking(move || {
        memory_store::memory_init(&central, force.unwrap_or(false))
    })
    .await
    .map_err(|e| format!("{e:#}"))?
    .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub async fn memory_read_page(
    app: tauri::AppHandle,
    store: State<'_, SkillStore>,
    name: String,
) -> Result<String, String> {
    let central = resolve_central(&app, &store)?;
    tauri::async_runtime::spawn_blocking(move || memory_store::read_page(&central, &name))
        .await
        .map_err(|e| format!("{e:#}"))?
        .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub async fn memory_write_page(
    app: tauri::AppHandle,
    store: State<'_, SkillStore>,
    name: String,
    content: String,
) -> Result<(), String> {
    let central = resolve_central(&app, &store)?;
    tauri::async_runtime::spawn_blocking(move || {
        memory_store::write_page(&central, &name, &content)
    })
    .await
    .map_err(|e| format!("{e:#}"))?
    .map_err(|e| format!("{e:#}"))
}

/// 给无文件系统能力的 Agent 用：按小节追加到日记文件（同 section 先删旧节再追加，幂等）。
#[tauri::command]
pub async fn diary_append_note(
    app: tauri::AppHandle,
    store: State<'_, SkillStore>,
    agent: String,
    date: String,
    section: String,
    content: String,
) -> Result<String, String> {
    let central = resolve_central(&app, &store)?;
    tauri::async_runtime::spawn_blocking(move || {
        diary_append_note_impl(&central, &agent, &date, &section, &content)
    })
    .await
    .map_err(|e| format!("{e:#}"))?
    .map_err(|e| format!("{e:#}"))
}

fn diary_append_note_impl(
    central: &std::path::Path,
    agent: &str,
    date: &str,
    section: &str,
    content: &str,
) -> anyhow::Result<String> {
    use anyhow::Context;
    if agent.is_empty() || date.len() != 10 {
        anyhow::bail!("agent 必填，date 格式须为 YYYY-MM-DD");
    }
    let ddir = memory_store::diary_dir(central);
    std::fs::create_dir_all(&ddir)?;
    let path = ddir.join(format!("{agent}-{date}.md"));
    let existing = std::fs::read_to_string(&path).unwrap_or_default();

    let header = if existing.starts_with("---") {
        existing.clone()
    } else {
        format!("---\nagent: {agent}\ndate: {date}\nskills_used: []\nproposals_filed: []\n---\n")
    };
    let body = if existing.starts_with("---") {
        existing
            .split_once("---\n")
            .and_then(|(_, rest)| rest.split_once("\n---\n").map(|(_, b)| b.to_string()))
            .unwrap_or_default()
    } else {
        existing
    };

    // 删除旧 section（若有），再追加
    let section_marker = format!("## {section}");
    let mut kept: Vec<String> = Vec::new();
    let mut skipping = false;
    for line in body.lines() {
        if line.trim() == section_marker {
            skipping = true;
            continue;
        }
        if skipping && line.trim().starts_with("## ") {
            skipping = false;
        }
        if !skipping {
            kept.push(line.to_string());
        }
    }
    let mut new_body = kept.join("\n");
    if !new_body.is_empty() && !new_body.ends_with('\n') {
        new_body.push('\n');
    }
    new_body.push_str(&format!("\n## {section}\n{content}\n"));

    let full = format!("{}{}", header, new_body);
    std::fs::write(&path, &full).with_context(|| format!("write {:?}", path))?;
    Ok(path.to_string_lossy().replace('\\', "/"))
}

#[tauri::command]
pub async fn diary_list(
    store: State<'_, SkillStore>,
    agent: Option<String>,
    limit: Option<u32>,
) -> Result<Vec<DiaryEntry>, String> {
    memory_store::list_diary(&store, agent.as_deref(), limit.unwrap_or(50))
        .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub async fn diary_rescan(
    app: tauri::AppHandle,
    store: State<'_, SkillStore>,
) -> Result<u32, String> {
    let central = resolve_central(&app, &store)?;
    let store = store.inner().clone();
    tauri::async_runtime::spawn_blocking(move || memory_store::rescan_diary(&central, &store))
        .await
        .map_err(|e| format!("{e:#}"))?
        .map_err(|e| format!("{e:#}"))
}

/// 手动触发每日全链（T2 归档 → 因子重建 → 达尔文扫描；验收测试与排障用）。
#[tauri::command]
pub async fn memory_run_evaluation_now(
    app: tauri::AppHandle,
    store: State<'_, SkillStore>,
) -> Result<memory_store::DailyChainReport, String> {
    let central = resolve_central(&app, &store)?;
    let store = store.inner().clone();
    tauri::async_runtime::spawn_blocking(move || memory_store::run_daily_chain(&central, &store))
        .await
        .map_err(|e| format!("{e:#}"))?
        .map_err(|e| format!("{e:#}"))
}

/// 手动触发记忆源发现导入（把各 Agent 工具的记忆/核心资料集中到 imports/）。
#[tauri::command]
pub async fn memory_discover_import(
    app: tauri::AppHandle,
    store: State<'_, SkillStore>,
) -> Result<memory_store::DiscoveryReport, String> {
    let central = resolve_central(&app, &store)?;
    tauri::async_runtime::spawn_blocking(move || memory_store::discover_and_import(&central))
        .await
        .map_err(|e| format!("{e:#}"))?
        .map_err(|e| format!("{e:#}"))
}

/// 鲁班打磨：LLM 重写技能 SKILL.md，棘轮（新分>旧分才写入，备份轮换 5 份）。
#[tauri::command]
pub async fn luban_polish_skill(
    app: tauri::AppHandle,
    store: State<'_, SkillStore>,
    skill: String,
) -> Result<PolishReport, String> {
    let central = resolve_central(&app, &store)?;
    let store = store.inner().clone();
    tauri::async_runtime::spawn_blocking(move || luban::polish_real(&central, &store, &skill))
        .await
        .map_err(|e| format!("{e:#}"))?
        .map_err(|e| format!("{e:#}"))
}

/// 因子列表（GUI 因子视图；Active 优先、按分数降序）。
#[tauri::command]
pub async fn factors_list(
    store: State<'_, SkillStore>,
) -> Result<Vec<crate::core::evolution_factors::Facet>, String> {
    crate::core::evolution_factors::list_facets(&store).map_err(|e| format!("{e:#}"))
}

/// 执行 repair 类 Gene 计划（LLM 生成/打磨 + 棘轮 + 验证回滚）。
#[tauri::command]
pub async fn darwin_execute_plan(
    app: tauri::AppHandle,
    store: State<'_, SkillStore>,
    gene_id: String,
    target: String,
) -> Result<crate::core::darwin_engine::ExecuteReport, String> {
    let central = resolve_central(&app, &store)?;
    let store = store.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (genes, _) = crate::core::darwin_engine::load_genes(&central)?;
        let gene = genes
            .iter()
            .find(|g| g.id == gene_id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("Gene 不存在: {gene_id}"))?;
        let cfg = crate::core::luban::load_llm_config(&central)?;
        let system_prompt = crate::core::luban::polish_system_prompt(&central);
        let llm = |prompt: &str| -> anyhow::Result<String> {
            crate::core::luban::chat(&cfg, &system_prompt, prompt)
        };
        crate::core::darwin_engine::execute_plan_with(
            &central,
            &store,
            &gene,
            std::path::Path::new(&target),
            &llm,
        )
    })
    .await
    .map_err(|e| format!("{e:#}"))?
    .map_err(|e| format!("{e:#}"))
}

/// 来源盘点：按 Agent 分组的已收集记忆/核心资料清单（文件/大小/时间/源路径）。
#[tauri::command]
pub async fn memory_imports_inventory(
    app: tauri::AppHandle,
    store: State<'_, SkillStore>,
) -> Result<Vec<memory_store::AgentInventory>, String> {
    let central = resolve_central(&app, &store)?;
    let store = store.inner().clone();
    tauri::async_runtime::spawn_blocking(move || memory_store::imports_inventory(&central, &store))
        .await
        .map_err(|e| format!("{e:#}"))?
        .map_err(|e| format!("{e:#}"))
}

//! 全机 Agent 工具盘点 + 记忆/核心资料集中收集
//! 1) 枚举本机已知 Agent 工具家目录 → 核心资料（根级 md/json）+ 记忆子目录（memory/memery/recall 等）
//! 2) 合并既有 discovery.json（zcode 项目记忆 / claw 日志不动）→ 写配置
//! 3) 立即执行导入，打印报告
//! 运行：cargo run --example mem_discover

use app_lib::core::memory_store::*;
use app_lib::core::skill_store::SkillStore;
use std::path::PathBuf;

const AGENT_HOMES: &[&str] = &[
    "claude", "codex", "hermes", "workbuddy", "codebuddy", "evox", "dsh", "qoder",
    "qoderwork", "qwen", "trae-cn", "trae", "gemini", "zcode", "iflow", "agents",
];

const MEMORY_SUBDIRS: &[&str] = &["memory", "memories", "memery", "recall", "daily"];

fn root_core_files(home: &std::path::Path) -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(home) {
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_file() {
                continue;
            }
            let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase());
            let size = p.metadata().map(|m| m.len()).unwrap_or(0);
            let is_doc = matches!(ext.as_deref(), Some("md") | Some("txt") | Some("yaml") | Some("yml"));
            let is_cfg = ext.as_deref() == Some("json") && size <= 200 * 1024;
            if (is_doc || is_cfg) && size <= 512 * 1024 {
                out.push(p.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    out.sort();
    out
}

fn memory_subdirs(home: &std::path::Path) -> Vec<String> {
    let mut out = Vec::new();
    for sub in MEMORY_SUBDIRS {
        let d = home.join(sub);
        if d.is_dir() {
            out.push(d.to_string_lossy().replace('\\', "/"));
        }
    }
    out
}

fn main() {
    let home = dirs::home_dir().expect("no home");
    let central = home.join(".skillshub");

    // ── 1) 既有配置（zcode 项目记忆 / claw 日志）保留合并 ──
    let mut sources: Vec<MemorySource> = load_discovery_config(&central).unwrap_or_default();

    // ── 项目仓库本体：根级核心宪法文件（AGENTS/CLAUDE/MEMORY/RULES/ARCHITECTURE...）──
    for (name, repo) in [
        ("shujupingtai-proj", "E:/shujupingtai"),
        ("daimaku-proj", "E:/daimaku"),
        ("kc-proj", "E:/Agent知识中心"),
    ] {
        let root = PathBuf::from(repo);
        if !root.is_dir() {
            continue;
        }
        let mut files = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&root) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_file()
                    && p.extension().map(|x| x == "md").unwrap_or(false)
                    && p.metadata().map(|m| m.len() <= 512 * 1024).unwrap_or(false)
                {
                    files.push(p.to_string_lossy().replace('\\', "/"));
                }
            }
        }
        if files.is_empty() {
            continue;
        }
        let agent = format!("{name}");
        match sources.iter_mut().find(|s| s.agent == agent) {
            Some(existing) => existing.files = files,
            None => sources.push(MemorySource {
                agent,
                label: format!("{repo} 根级核心资料"),
                files,
                paths: vec![],
                max_files: 300,
                max_depth: 3,
            }),
        }
    }

    // ── 2) 全机 Agent 工具家目录盘点 ──
    let mut inventoried = 0usize;
    for name in AGENT_HOMES {
        let agent_home = home.join(format!(".{name}"));
        if !agent_home.is_dir() {
            continue;
        }
        let files = root_core_files(&agent_home);
        let paths = memory_subdirs(&agent_home);
        if files.is_empty() && paths.is_empty() {
            continue;
        }
        // 已有同名 agent 源则合并，否则新建
        if let Some(existing) = sources.iter_mut().find(|s| s.agent == *name) {
            for f in &files {
                if !existing.files.contains(f) {
                    existing.files.push(f.clone());
                }
            }
            for pth in &paths {
                if !existing.paths.contains(pth) {
                    existing.paths.push(pth.clone());
                }
            }
        } else {
            sources.push(MemorySource {
                agent: (*name).to_string(),
                label: format!("{name} 工具家目录核心资料"),
                files,
                paths,
                max_files: 300,
                max_depth: 3,
            });
        }
        inventoried += 1;
    }

    // 排除把 .agents（工具侧链接聚合目录）当源：它没有核心资料，只会引入噪音
    sources.retain(|s| !(s.agent == "agents" && s.paths.is_empty() && s.files.is_empty()));

    // ── 3) 写配置 ──
    let mut json = String::from(
        "# 记忆源发现配置：files=具体文件（核心资料直拷），paths=目录（递归 .md，限深）\n# 生成：examples/mem_discover 全机盘点；# 开头为注释\n",
    );
    json.push_str(
        &serde_json::to_string_pretty(&serde_json::json!({ "sources": sources })).unwrap(),
    );
    let cfg_path = discovery_config_path(&central);
    std::fs::create_dir_all(cfg_path.parent().unwrap()).unwrap();
    std::fs::write(&cfg_path, json + "\n").unwrap();
    println!(
        "盘点完成：{} 个工具家目录有核心资料；配置共 {} 个源 → {}",
        inventoried,
        sources.len(),
        cfg_path.display()
    );

    // ── 4) 立即导入 ──
    let db = std::env::var("APPDATA")
        .map(|d| PathBuf::from(d).join("com.qufei1993.skillshub/skills_hub.db"))
        .unwrap();
    let mut report = discover_and_import(&central).expect("discover failed");
    match backfill_diary_from_imports(&central) {
        Ok(b) => {
            report.diary_backfilled = b.backfilled;
            println!("历史回填: 扫描 {} → 回填 {} 条日记（已存在跳过 {}）", b.scanned, b.backfilled, b.skipped_exists);
            for (agent, n) in &b.per_agent { println!("  [{agent}] +{n}"); }
        }
        Err(e) => println!("回填失败: {e:#}"),
    }
    println!(
        "\n===== 收集完成：新导入 {} 个文件 → {} =====",
        report.total_imported, report.manifest_path
    );
    for s in &report.sources {
        println!(
            "  [{:>10}] 发现 {:>3} | 新导入 {:>3} | 未变化 {:>3}",
            s.agent, s.found, s.imported, s.unchanged
        );
    }
}

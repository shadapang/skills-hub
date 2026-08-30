//! 记忆源发现引导：枚举本机各 Agent 的记忆/日记目录 → 写 discovery.json → 立即执行导入。
//! 运行：cargo run --example mem_discover

use app_lib::core::memory_store::*;
use app_lib::core::skill_store::SkillStore;
use std::path::PathBuf;

fn list_subdirs_with(pattern_root: &str, sub: &str) -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(pattern_root) {
        for e in rd.flatten() {
            let dir = e.path().join(sub);
            if dir.is_dir() {
                out.push(dir.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    out.sort();
    out
}

fn main() {
    let central = dirs::home_dir().expect("no home").join(".skillshub");
    let mut sources: Vec<MemorySource> = Vec::new();

    // zcode：各项目的 memory 目录
    let zcode_dirs = list_subdirs_with(
        "C:/Users/xiaoyidemm/.zcode/cli/memories/projects",
        "memory",
    );
    if !zcode_dirs.is_empty() {
        sources.push(MemorySource {
            agent: "zcode".into(),
            label: "ZCode 项目记忆（MEMORY.md + 事实文件）".into(),
            paths: zcode_dirs,
            max_files: 200,
        });
    }

    // claw：知识中心 agents daily + raw-daily 子目录
    let mut claw_paths = list_subdirs_with("E:/Agent知识中心/08-记忆库/agents", "daily");
    claw_paths.extend(list_subdirs_with("E:/Agent知识中心/08-记忆库/raw-daily", ""));
    if !claw_paths.is_empty() {
        sources.push(MemorySource {
            agent: "claw".into(),
            label: "Claw 统一日记 + raw-daily 投稿".into(),
            paths: claw_paths,
            max_files: 400,
        });
    }

    // 写配置（带注释头，JSON 剔除 # 行）
    let mut json = String::from(
        "# 记忆源发现配置：paths 为具体目录（发现逻辑生成的具体枚举），# 开头为注释\n# 生成方式：examples/mem_discover（后续由 GUI「自动发现」接管）\n",
    );
    json.push_str(&serde_json::to_string_pretty(&serde_json::json!({ "sources": sources })).unwrap());
    let cfg_path = discovery_config_path(&central);
    std::fs::create_dir_all(cfg_path.parent().unwrap()).unwrap();
    std::fs::write(&cfg_path, json + "\n").unwrap();
    println!("配置已写: {}", cfg_path.display());
    for s in &sources {
        println!("  源 [{}]: {} 个目录", s.agent, s.paths.len());
    }

    // 执行导入（用真实 App 数据库建索引辅助状态，导入本身只写文件）
    let db = std::env::var("APPDATA")
        .map(|d| PathBuf::from(d).join("com.qufei1993.skillshub/skills_hub.db"))
        .unwrap();
    let _store = SkillStore::new(db);
    let report = discover_and_import(&central).expect("discover failed");
    println!(
        "\n===== 导入完成：共新导入 {} 个文件 → {} =====",
        report.total_imported, report.manifest_path
    );
    for s in &report.sources {
        println!(
            "  [{}] 发现 {} | 新导入 {} | 未变化 {}",
            s.agent, s.found, s.imported, s.unchanged
        );
    }
}

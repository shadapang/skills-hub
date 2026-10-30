//! 鲁班批量打磨（定时任务载体）：枚举中心库技能 → 按质量分升序取最低 N 个 → 逐个打磨
//! 运行：cargo run --example luban_batch [-- N]（默认 3）
use app_lib::core::luban::{polish_real, quality_score};
use app_lib::core::skill_store::SkillStore;
use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let max_per_run: usize = args.get(1).and_then(|a| a.parse().ok()).unwrap_or(3);

    let central = dirs::home_dir().expect("no home").join(".skillshub");
    let db = std::env::var("APPDATA")
        .map(|d| std::path::PathBuf::from(d).join("com.qufei1993.skillshub/skills_hub.db"))
        .expect("no APPDATA");
    let store = SkillStore::new(db);

    // 枚举中心库一级目录下有 SKILL.md 的技能
    let mut candidates: Vec<(String, u32, PathBuf)> = Vec::new();
    for entry in std::fs::read_dir(&central).expect("read central").flatten() {
        let dir = entry.path();
        let skill_md = dir.join("SKILL.md");
        if !skill_md.is_file() {
            continue;
        }
        let name = dir.file_name().unwrap_or_default().to_string_lossy().to_string();
        if name.starts_with('.') || name == "memory" || name == "genes" || name == "diary" {
            continue;
        }
        let content = std::fs::read_to_string(&skill_md).unwrap_or_default();
        let score = quality_score(&content);
        candidates.push((name, score, skill_md));
    }
    candidates.sort_by_key(|(_, s, _)| *s);

    let total = candidates.len();
    let batch: Vec<_> = candidates.into_iter().take(max_per_run).collect();
    println!(
        "鲁班批量打磨：共 {} 个技能，本轮打磨最低分 {} 个（阈值 {}）",
        total,
        batch.len(),
        batch.last().map(|(_, s, _)| *s).unwrap_or(0)
    );

    let mut accepted = 0u32;
    for (name, old_score, _) in &batch {
        match polish_real(&central, &store, name) {
            Ok(r) => {
                println!(
                    "  [{}] {} old={} new={} — {}",
                    if r.accepted { "PASS" } else { "SKIP" },
                    name,
                    r.old_score,
                    r.new_score,
                    r.reason
                );
                if r.accepted {
                    accepted += 1;
                }
            }
            Err(err) => {
                let msg = format!("{err:#}");
                println!("  [ERR ] {} — {}", name, msg.lines().next().unwrap_or(""));
                if msg.contains("LLM 未配置") || msg.contains("LLM 未启用") {
                    println!("（首次请检查 ~/.skillshub/memory/_config/llm.json）");
                    break;
                }
                if msg.contains("429") || msg.contains("Rate limit") {
                    println!("→ 免费端点额度耗尽，本轮提前结束（下次计划任务再试）");
                    break;
                }
            }
        }
    }
    println!("本轮采纳 {accepted}/{}", batch.len());
}

//! 手动执行 T5 周蒸馏（重建 04-长期记忆）
//! 运行：cargo run --example mem_t5
use app_lib::core::evolution_factors::run_weekly_distill;
use app_lib::core::skill_store::SkillStore;

fn main() {
    let central = dirs::home_dir().unwrap().join(".skillshub");
    let db = std::env::var("APPDATA")
        .map(|d| std::path::PathBuf::from(d).join("com.qufei1993.skillshub/skills_hub.db"))
        .unwrap();
    let r = run_weekly_distill(&central, &SkillStore::new(db)).expect("T5 failed");
    println!(
        "T5 完成: 版本 {} | Active 因子 {} | 近7日日记 {} | 项目核心资料 {}",
        r.version, r.active_facets, r.diary_rows, r.core_docs
    );
}

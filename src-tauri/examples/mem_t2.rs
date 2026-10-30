//! 对真实中心库手动执行一次 T2（重建式，幂等自愈）
//! 运行：cargo run --example mem_t2
use app_lib::core::memory_store::run_daily_chain;
use app_lib::core::skill_store::SkillStore;

fn main() {
    let central = dirs::home_dir().expect("no home").join(".skillshub");
    let db = std::env::var("APPDATA")
        .map(|d| std::path::PathBuf::from(d).join("com.qufei1993.skillshub/skills_hub.db"))
        .unwrap();
    let store = SkillStore::new(db);
    let r = run_daily_chain(&central, &store).expect("chain failed");
    println!(
        "chain done: t2_scanned={} t2_rows={} factors_active={:?} darwin_plan={:?} errors={:?}",
        r.t2.diary_files_scanned, r.t2.archive_lines_added,
        r.factors.as_ref().map(|f| f.active), r.darwin_plan.as_ref().map(|p| p.gene_id.clone()),
        r.errors
    );
}

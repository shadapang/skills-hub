//! 对真实中心库手动执行一次 T2（重建式，幂等自愈）
//! 运行：cargo run --example mem_t2
use app_lib::core::memory_store::run_daily_evaluation;

fn main() {
    let central = dirs::home_dir().expect("no home").join(".skillshub");
    let r = run_daily_evaluation(&central).expect("T2 failed");
    println!(
        "T2 done: scanned={} rows={} skipped={:?}",
        r.diary_files_scanned, r.archive_lines_added, r.skipped_reason
    );
}

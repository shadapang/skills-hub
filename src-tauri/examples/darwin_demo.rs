//! 达尔文 Gene 引擎演示：造 2 个 Gene → 扫描因子/记忆文本出信号 → 选择器 → 干跑计划
//! 运行：cargo run --example darwin_demo
use app_lib::core::darwin_engine::*;
use app_lib::core::memory_store::memory_dir;
use std::path::PathBuf;

fn main() {
    let central = dirs::home_dir().unwrap().join(".skillshub");
    let gdir = genes_dir(&central);
    std::fs::create_dir_all(&gdir).unwrap();

    // Gene 1：修缺 frontmatter（repair）
    std::fs::write(gdir.join("gene_fix_missing_frontmatter.json"), serde_json::json!({
        "id": "gene_fix_missing_frontmatter", "category": "repair",
        "signals_match": ["missing frontmatter", "缺少 frontmatter", "SKILL_INVALID"],
        "preconditions": ["目标目录存在"],
        "strategy": ["读取或生成 SKILL.md 骨架", "补 name/description", "frontmatter 可解析校验"],
        "constraints": { "max_files": 3, "forbidden_paths": ["**/.git"] },
        "validation": ["SKILL.md 存在", "frontmatter 可解析"]
    }).to_string());

    // Gene 2：描述优化（optimize）
    std::fs::write(gdir.join("gene_optimize_description_keywords.json"), serde_json::json!({
        "id": "gene_optimize_description_keywords", "category": "optimize",
        "signals_match": ["描述过短", "description 过短", "触发词不足"],
        "preconditions": ["SKILL.md 存在"],
        "strategy": ["统计 description 触发词", "补齐触发场景", "≤1024 字符校验"],
        "constraints": { "max_files": 1, "forbidden_paths": ["**/.git"] },
        "validation": ["description 非空", "长度 ≤1024"]
    }).to_string());

    let (genes, report) = load_genes(&central).unwrap();
    println!("Gene 加载: {} 成功, 拒绝 {:?}", report.loaded, report.rejected);

    // 信号语料：模拟来自 T2 日志/因子表的文本
    let corpus = vec![
        "因子 tooling: kc-ops missing frontmatter 风险".to_string(),
        "03-用户画像 存在".to_string(),
    ];
    let signals = scan_signals(&corpus, &genes);
    println!("扫描信号: {signals:?}");

    let selections = select(&genes, &signals);
    if selections.is_empty() {
        println!("无匹配 Gene → 建议新建（ signals={signals:?} ）");
        return;
    }
    let best = &selections[0];
    println!("选择器 top: {} (命中 {:?})", best.gene_id, best.matched_signals);

    let gene = genes.iter().find(|g| g.id == best.gene_id).unwrap();
    let target = PathBuf::from("C:/Users/xiaoyidemm/.skillshub/find-skills");
    let plan = dry_run(&central, gene, &signals, &target).unwrap();
    println!(
        "干跑计划: {} (forbidden_hits={:?})",
        plan.plan_path, plan.forbidden_hits
    );

    // 反例：forbidden 拒绝
    let bad = PathBuf::from("C:/Users/xiaoyidemm/.skillshub/find-skills/.git/objects");
    match dry_run(&central, gene, &signals, &bad) {
        Ok(_) => println!("⚠️ forbidden 未拦截！"),
        Err(e) => println!("forbidden 拦截生效: {e}"),
    }
}

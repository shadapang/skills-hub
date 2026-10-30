//! 执行版验证（规格 §2.4 + 回滚）：repair Gene 在缺失/劣化目标上的执行与回滚
//! 运行：cargo run --example darwin_execute_verify
use app_lib::core::darwin_engine::{execute_plan_with, Gene};
use app_lib::core::memory_store::memory_init;
use app_lib::core::skill_store::SkillStore;

fn repair_gene() -> Gene {
    serde_json::from_value(serde_json::json!({
        "id": "gene_fix_missing_frontmatter", "category": "repair",
        "signals_match": ["missing frontmatter"],
        "preconditions": ["目标目录存在"],
        "strategy": ["读取或生成 SKILL.md 骨架", "补 name/description"],
        "constraints": { "max_files": 3, "forbidden_paths": ["**/.git"] },
        "validation": ["SKILL.md 存在", "frontmatter 可解析", "description 非空"]
    })).unwrap()
}

fn main() {
    let mut failed = 0u32;
    let check = |name: &str, ok: bool, detail: &str, failed: &mut u32| {
        println!("[{}] {} {}", if ok { "PASS" } else { "FAIL" }, name, detail);
        if !ok {
            *failed += 1;
        }
    };
    let tmp = std::env::temp_dir().join(format!(
        "skillshub-darwin-x-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
    ));
    std::fs::create_dir_all(&tmp).unwrap();
    memory_init(&tmp, false).unwrap();
    let store = SkillStore::new(tmp.join("t.db"));
    let gene = repair_gene();

    let llm_good = |_p: &str| -> anyhow::Result<String> {
        Ok("---\nname: demo-skill\ndescription: 演示技能：当需要演示执行版回滚与修复流程时触发使用\n---\n# demo-skill\n\n## 使用场景\n\n- 演示\n\n## 步骤\n\n- 执行\n".to_string())
    };

    // 用例 1：目标缺 SKILL.md → LLM 生成 → 验证过 → executed
    let target1 = tmp.join("broken-skill");
    std::fs::create_dir_all(&target1).unwrap();
    let r1 = execute_plan_with(&tmp, &store, &gene, &target1, &llm_good).unwrap();
    check(
        "1 缺失修复：executed 且无回滚",
        r1.executed && !r1.rolled_back,
        &format!("score={:?}", r1.score),
        &mut failed,
    );
    check("1b SKILL.md 已生成", target1.join("SKILL.md").is_file(), "", &mut failed);

    // 用例 2：劣化 LLM（结构尚可但缺 description）→ 先过棘轮（原文件低分 < 劣化分）
    //   → 验证失败（description 非空）→ 回滚恢复原状
    let llm_bad = |_p: &str| -> anyhow::Result<String> {
        Ok("---\nname: demo-skill\n---\n# 没有描述\n\n## 场景\n\n## 步骤\n\n## 说明\n\n- a\n- b\n\n```text\nc\n```\n".to_string())
    };
    // 低分原文件（~46 分：有 description、无示例无场景），确保棘轮放行劣化版（~53 分）
    std::fs::write(
        target1.join("SKILL.md"),
        "---\nname: demo-skill\ndescription: 占位描述内容足够长以通过最小检查\n---\n# demo-skill\n\n## a\n",
    )
    .unwrap();
    let before = std::fs::read_to_string(target1.join("SKILL.md")).unwrap();
    let r2 = execute_plan_with(&tmp, &store, &gene, &target1, &llm_bad).unwrap();
    let after = std::fs::read_to_string(target1.join("SKILL.md")).unwrap();
    check(
        "2 劣化过棘轮但被验证拦截 → 回滚",
        !r2.executed && r2.rolled_back,
        &r2.reason,
        &mut failed,
    );
    check("2b 回滚后内容复原", after == before, "", &mut failed);

    // 用例 3：forbidden 拒绝
    let r3 =
        execute_plan_with(&tmp, &store, &gene, &tmp.join("other").join(".git"), &llm_good).unwrap();
    check(
        "3 forbidden 拒绝",
        !r3.executed && r3.reason.contains("forbidden"),
        &r3.reason,
        &mut failed,
    );

    // 用例 4：optimize 类 → 拒绝执行（V0.3 仅 repair）
    let opt: Gene = serde_json::from_value(serde_json::json!({
        "id": "gene_optimize_x", "category": "optimize",
        "signals_match": ["desc"], "strategy": ["优化"]
    }))
    .unwrap();
    let r4 = execute_plan_with(&tmp, &store, &opt, &target1, &llm_good).unwrap();
    check(
        "4 optimize 类干跑拒绝",
        !r4.executed && r4.reason.contains("干跑"),
        &r4.reason,
        &mut failed,
    );

    let _ = std::fs::remove_dir_all(&tmp);
    println!("\n===== 结果：{} 项失败 =====", failed);
    if failed > 0 {
        std::process::exit(1);
    }
}

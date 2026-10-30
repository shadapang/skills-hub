//! 鲁班打磨 验收脚本（规格 §5 验收 1-3：未配置引导/提升写入/劣化拒绝）
//! 运行：cargo run --example luban_verify
use app_lib::core::luban::{polish_with, quality_score};
use app_lib::core::memory_store::memory_init;
use app_lib::core::skill_store::SkillStore;
use std::path::PathBuf;

fn main() {
    let mut failed = 0u32;
    let tmp = std::env::temp_dir().join(format!(
        "skillshub-luban-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
    ));
    std::fs::create_dir_all(&tmp).unwrap();
    memory_init(&tmp, false).unwrap();
    let check = |name: &str, ok: bool, detail: &str, failed: &mut u32| {
        println!("[{}] {} {}", if ok { "PASS" } else { "FAIL" }, name, detail);
        if !ok { *failed += 1; }
    };

    // 造一个低分技能
    let skill_dir = tmp.join("find-skills");
    std::fs::create_dir_all(&skill_dir).unwrap();
    std::fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: find-skills\ndescription: 短\n---\n# find-skills\n\n正文\n",
    ).unwrap();
    let old_score = quality_score(&std::fs::read_to_string(skill_dir.join("SKILL.md")).unwrap());

    // 验收1：注入"未配置"型 LLM → 引导错误
    let not_configured = |_p: &str| -> anyhow::Result<String> {
        anyhow::bail!("LLM 未配置：请编辑 memory/_config/llm.json")
    };
    let r = polish_with(&tmp, "find-skills", &not_configured);
    check("1 未配置引导错误（非 panic）", r.is_err(), "", &mut failed);

    // 验收2：假 LLM 提升（补结构+示例）→ 写入 + 备份 + 分数上升
    let improver = |_p: &str| -> anyhow::Result<String> {
        Ok("---\nname: find-skills\ndescription: 帮用户发现并安装合适的 Agent 技能，当用户想找某种能力或提到安装技能时触发\n---\n# find-skills\n\n## 使用场景\n\n- 用户问能不能做某事时\n\n## 示例\n\n```json\n{\"q\": \"pdf\"}\n```\n\n- 列出候选\n- 说明用途\n\n## 注意\n\n- 无\n".to_string())
    };
    let r2 = polish_with(&tmp, "find-skills", &improver).unwrap();
    check(
        "2 提升写入（accepted + 分数上升 + 备份）",
        r2.accepted && r2.new_score > r2.old_score && r2.backup.is_some(),
        &format!("old={} new={}", r2.old_score, r2.new_score),
        &mut failed,
    );
    check(
        "2b frontmatter quality 语义（文件已更新）",
        std::fs::read_to_string(skill_dir.join("SKILL.md")).unwrap().contains("使用场景"),
        "",
        &mut failed,
    );

    // 验收3：假 LLM 劣化（空文档）→ 拒绝写入
    let degrader = |_p: &str| -> anyhow::Result<String> { Ok(String::new()) };
    let r3 = polish_with(&tmp, "find-skills", &degrader).unwrap();
    check(
        "3 劣化拒绝（未达棘轮）",
        !r3.accepted,
        &r3.reason,
        &mut failed,
    );
    let after = std::fs::read_to_string(skill_dir.join("SKILL.md")).unwrap();
    check("3b 原文件未被动", after.contains("使用场景"), "", &mut failed);

    let _ = (old_score, PathBuf::new());
    let _ = std::fs::remove_dir_all(&tmp);
    println!("\n===== 结果：{} 项失败 =====", failed);
    if failed > 0 { std::process::exit(1); }
}

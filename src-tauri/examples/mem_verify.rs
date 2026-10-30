//! V0.1 记忆地基 端到端验收脚本
//! 运行：cargo run --example mem_verify
//! 覆盖 design-skill-evolution-hub-v01-spec.md §6 验收测试 1/2/3/4（测试 5 是三日真人试运行）。

use app_lib::core::memory_store::*;
use app_lib::core::skill_store::SkillStore;
use std::path::PathBuf;

fn main() {
    let mut failed = 0usize;
    let tmp = std::env::temp_dir().join(format!(
        "skillshub-memverify-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
    ));
    std::fs::create_dir_all(&tmp).unwrap();
    println!("工作目录: {}", tmp.display());

    let check = |name: &str, ok: bool, detail: &str, failed: &mut usize| {
        println!("[{}] {} {}", if ok { "PASS" } else { "FAIL" }, name, detail);
        if !ok {
            *failed += 1;
        }
    };

    let db_path: PathBuf = tmp.join("verify.db");
    let store = SkillStore::new(db_path);

    // ── 验收 1：模板幂等 ──
    let r1 = memory_init(&tmp, false).unwrap();
    check(
        "1a 首次初始化创建 12 个文件",
        r1.created.len() == 12,
        &format!("created={}", r1.created.len()),
        &mut failed,
    );
    let r2 = memory_init(&tmp, false).unwrap();
    check(
        "1b 二次初始化零创建",
        r2.created.is_empty() && r2.skipped.len() == 12,
        &format!("created={} skipped={}", r2.created.len(), r2.skipped.len()),
        &mut failed,
    );
    let page02 = memory_dir(&tmp).join("02-工作手册.md");
    std::fs::remove_file(&page02).unwrap();
    let r3 = memory_init(&tmp, false).unwrap();
    check(
        "1c 删一页后只补一页",
        r3.created == vec!["02-工作手册".to_string()],
        &format!("created={:?}", r3.created),
        &mut failed,
    );
    let content02 = std::fs::read_to_string(&page02).unwrap();
    check(
        "1d 模板含收尾提示词",
        content02.contains("diary/<你的名字>-<今天日期>.md") && content02.contains("## 做了什么"),
        "",
        &mut failed,
    );

    // ── 验收 2：日记往返 ──
    let today = today_iso();
    let yesterday = shift_iso_date(&today, -1).unwrap();
    let ddir = diary_dir(&tmp);
    std::fs::write(
        ddir.join(format!("zcode-{yesterday}.md")),
        format!(
            "---\nagent: zcode\ndate: {yesterday}\nskills_used:\n  - lark-base\n  - kc-ops\nproposals_filed: []\n---\n## 做了什么\n- 完成 V0.1 记忆模块\n- 修复 T2 调度\n## 卡在哪\n- 无\n"
        ),
    )
    .unwrap();
    std::fs::write(
        ddir.join(format!("claw-{yesterday}.md")),
        format!(
            "---\nagent: claw\ndate: {yesterday}\nskills_used: []\n---\n## 做了什么\n- 例行同步\n"
        ),
    )
    .unwrap();
    std::fs::write(
        ddir.join("broken-agent.md"),
        "# 没有 frontmatter 的坏文件\n",
    )
    .unwrap();

    let indexed = rescan_diary(&tmp, &store).unwrap();
    check(
        "2a 重扫索引 3 个文件",
        indexed == 3,
        &format!("indexed={indexed}"),
        &mut failed,
    );
    let all = list_diary(&store, None, 50).unwrap();
    let broken = all.iter().find(|e| e.path.ends_with("broken-agent.md"));
    check(
        "2b 坏文件 header_ok=false",
        broken.map(|e| !e.header_ok).unwrap_or(false),
        "",
        &mut failed,
    );
    let zc = list_diary(&store, Some("zcode"), 10).unwrap();
    check(
        "2c 按 agent 过滤 + skills 解析",
        zc.len() == 1 && zc[0].skills_used == vec!["lark-base", "kc-ops"],
        &format!(
            "{:?}",
            zc.iter().map(|e| &e.skills_used).collect::<Vec<_>>()
        ),
        &mut failed,
    );

    // ── 验收 3：T2 端到端 ──
    let report = run_daily_evaluation(&tmp).unwrap();
    check(
        "3a T2 扫描 2 个昨日日记",
        report.diary_files_scanned == 2,
        &format!("scanned={}", report.diary_files_scanned),
        &mut failed,
    );
    let m05 = std::fs::read_to_string(memory_dir(&tmp).join("05-短期记忆归档.md")).unwrap();
    check(
        "3b 05 归档含摘要行",
        m05.contains("完成 V0.1 记忆模块") && m05.contains("例行同步"),
        "",
        &mut failed,
    );
    let m03 = std::fs::read_to_string(memory_dir(&tmp).join("03-用户画像.md")).unwrap();
    check(
        "3c 03 画像新增 agent 占位",
        m03.contains("### Agent：zcode") && m03.contains("### Agent：claw"),
        "",
        &mut failed,
    );
    let log_exists = std::fs::read_dir(logs_dir_path(&tmp))
        .map(|d| d.count() > 0)
        .unwrap_or(false);
    check("3d 运行日志已写", log_exists, "", &mut failed);
    let report2 = run_daily_evaluation(&tmp).unwrap();
    let m05_again = std::fs::read_to_string(memory_dir(&tmp).join("05-短期记忆归档.md")).unwrap();
    let dup_count = m05_again.matches("完成 V0.1 记忆模块").count();
    check(
        "3e 幂等：重复执行后摘要行仅 1 条（重建式自愈）",
        report2.diary_files_scanned == 2 && dup_count == 1,
        &format!("dup_count={dup_count}"),
        &mut failed,
    );

    // ── 验收 4：写保护备份轮换 ──
    for i in 0..6 {
        write_page(&tmp, "01-协作风格", &format!("# v{i}\n")).unwrap();
    }
    let backups = std::fs::read_dir(backup_dir_path(&tmp))
        .map(|d| {
            d.filter_map(|e| e.ok())
                .filter(|e| e.file_name().to_string_lossy().starts_with("01-协作风格-"))
                .count()
        })
        .unwrap_or(0);
    check(
        "4 备份轮换保持 5 份",
        backups == 5,
        &format!("backups={backups}"),
        &mut failed,
    );
    let m01 = std::fs::read_to_string(memory_dir(&tmp).join("01-协作风格.md")).unwrap();
    check("4b 页面写入生效", m01.contains("# v5"), "", &mut failed);

    // ── T1 提醒数据 ──
    let missing = missing_diary_agents(&tmp).unwrap();
    check(
        "T1 昨日都写了→missing 为空",
        missing.is_empty(),
        &format!("missing={missing:?}"),
        &mut failed,
    );
    std::fs::remove_file(ddir.join(format!("claw-{yesterday}.md"))).unwrap();
    let missing = missing_diary_agents(&tmp).unwrap();
    check(
        "T1 删掉 claw 日记→missing=[claw]",
        missing == vec!["claw".to_string()],
        &format!("missing={missing:?}"),
        &mut failed,
    );

    // 清理
    let _ = std::fs::remove_dir_all(&tmp);
    println!("\n===== 结果：{} 通过 / {} 失败 =====", 15 - failed, failed);
    if failed > 0 {
        std::process::exit(1);
    }
}

fn logs_dir_path(central: &std::path::Path) -> PathBuf {
    memory_dir(central).join("_logs")
}
fn backup_dir_path(central: &std::path::Path) -> PathBuf {
    memory_dir(central).join("_backup")
}

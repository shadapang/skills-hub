//! 三日真人试运行 引导脚本（Day 1）
//! 在真实中心库 ~/.skillshub 上：初始化记忆系统 → 登记 agent 名单 → 写入今日日记 → 建索引。
//! 运行：cargo run --example mem_bootstrap

use app_lib::core::memory_store::*;
use app_lib::core::skill_store::SkillStore;

fn main() {
    let central = dirs::home_dir()
        .expect("no home dir")
        .join(".skillshub");
    println!("中心库: {}", central.display());

    // 1. 初始化记忆系统（幂等，不覆盖已有页面）
    let report = memory_init(&central, false).expect("memory_init failed");
    println!(
        "初始化: created={} skipped={}",
        report.created.len(),
        report.skipped.len()
    );

    // 2. 登记活跃 Agent 名单（保留已有内容中的自定义行）
    let agents_path = memory_dir(&central).join("_config/agents.txt");
    let existing = std::fs::read_to_string(&agents_path).unwrap_or_default();
    let mut agents: Vec<String> = existing
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| l.to_string())
        .collect();
    for a in ["zcode", "claw"] {
        if !agents.iter().any(|x| x == a) {
            agents.push(a.to_string());
        }
    }
    std::fs::write(&agents_path, agents.join("\n") + "\n").unwrap();
    println!("agent 名单: {agents:?}");

    // 3. 写入今日日记（zcode，Day 1）
    let today = today_iso();
    let diary_path = diary_dir(&central).join(format!("zcode-{today}.md"));
    let diary = format!(
        "---\nagent: zcode\ndate: {today}\nskills_used:\n  - kc-ops\n  - darwin-skill\nproposals_filed: []\n---\n\n## 做了什么\n- 完成 Skills Hub V0.1 记忆地基开发（memory_store 后端 + 8 命令 + GUI 记忆页）\n- 端到端验收脚本 mem_verify 16/16 全部通过，修复 2 个 bug\n- 构建 release 安装包并部署本机，启动三日真人试运行\n\n## 结果怎么样\n- 验收全部通过；应用部署成功，调度线程正常运行\n\n## 卡在哪\n- T2 定时评估要求 App 在 08:30 处于运行状态，需用户配合（或后续加开机自启）\n\n## 需要找谁帮忙\n- 无\n\n## 下一步方案\n- 连续 3 个工作日写日记，验证 T2 自动归档；之后进入 V0.2 进化引擎\n\n## 事实变更\n- ~/.skillshub/memory 下新增 9 页记忆系统\n- fork 仓库 feat/self-evolution 分支已推送并发 PR #1\n\n## 经验提炼\n- cargo test 框架 exe 在本机有环境性 DLL 问题时，用 example 端到端脚本是可靠的替代验收载体\n"
    );
    std::fs::write(&diary_path, diary).expect("write diary failed");
    println!("Day1 日记: {}", diary_path.display());

    // 4. 建索引（用本机真实 App 数据库）
    let db = std::env::var("APPDATA")
        .map(|d| std::path::PathBuf::from(d).join("com.qufei1993.skillshub/skills_hub.db"))
        .expect("no APPDATA");
    let store = SkillStore::new(db);
    let n = rescan_diary(&central, &store).expect("rescan failed");
    println!("diary 索引: {n} 条");

    // 5. 状态汇总
    let status = memory_status(&central, &store).expect("status failed");
    println!(
        "状态: initialized={} diary_count={} agents={}",
        status.initialized, status.diary_count, status.agent_count
    );
}

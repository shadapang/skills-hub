//! 记忆进化因子演示：从已集中的 imports 数据挖证据 → 稳定度重建 → 受管区块渲染
//! 运行：cargo run --example factor_demo
use app_lib::core::evolution_factors::{rebuild, record_evidence, Evidence};
use app_lib::core::memory_store::{diary_dir, imports_dir};
use app_lib::core::skill_store::SkillStore;

fn main() {
    let home = dirs::home_dir().unwrap();
    let central = home.join(".skillshub");
    let db = std::env::var("APPDATA")
        .map(|d| std::path::PathBuf::from(d).join("com.qufei1993.skillshub/skills_hub.db"))
        .unwrap();
    let store = SkillStore::new(db);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;

    // ── 证据挖掘 1：tooling —— 日记 skills_used（每次使用=一条隐式证据，日久衰减）──
    let ddir = diary_dir(&central);
    let mut tool_evidence = 0u32;
    if let Ok(rd) = std::fs::read_dir(&ddir) {
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_file() || !p.to_string_lossy().ends_with(".md") {
                continue;
            }
            let content = std::fs::read_to_string(&p).unwrap_or_default();
            let mut in_skills = false;
            for line in content.lines() {
                let t = line.trim();
                if t.starts_with("skills_used") {
                    in_skills = t.ends_with(":") || t.ends_with("[]") == false && t.contains(':');
                    continue;
                }
                if in_skills && t.starts_with("- ") {
                    let skill = t[2..].trim();
                    if !skill.is_empty() {
                        let _ = record_evidence(&store, &Evidence {
                            class: "tooling".into(), key: skill.to_string(),
                            value: format!("{} 使用于 {}", skill, p.file_name().unwrap_or_default().to_string_lossy()),
                            explicit: false, at: now - 86400 / 2,
                            origin: p.to_string_lossy().replace(char::from(92), "/"),
                        });
                        tool_evidence += 1;
                    }
                    continue;
                }
                if !t.starts_with("- ") { in_skills = false; }
            }
        }
    }
    println!("tooling 证据: {tool_evidence} 条");

    // ── 证据挖掘 2：style/veto —— zcode 记忆事实文件名（文件存在=反复出现的偏好/规则）──
    let mut pref_evidence = 0u32;
    let zc = imports_dir(&central).join("zcode");
    if let Ok(rd) = std::fs::read_dir(&zc) {
        for proj in rd.flatten() {
            let mem = proj.path();
            if !mem.is_dir() { continue; }
            if let Ok(rd2) = std::fs::read_dir(&mem) {
                for f in rd2.flatten() {
                    let name = f.file_name().to_string_lossy().to_string();
                    let stem = name.trim_end_matches(".md").to_string();
                    if stem == "MEMORY" || stem.starts_with("kb-") { continue; }
                    let class = if stem.contains("feedback") { "veto" } else { "style" };
                    let _ = record_evidence(&store, &Evidence {
                        class: class.into(), key: stem.clone(),
                        value: stem.clone(),
                        explicit: false, at: now - 86400 * 3,
                        origin: f.path().to_string_lossy().replace(char::from(92), "/"),
                    });
                    pref_evidence += 1;
                }
            }
        }
    }
    println!("style/veto 证据（记忆事实文件）: {pref_evidence} 条");

    // ── 证据挖掘 3：identity 显式 —— 用户亲口定下的（×2 权重演示）──
    for (k, v) in [
        ("name", "五花肉w / 肖哥"),
        ("role", "流程架构师 + 数据平台搭建者 + 知识库构建者"),
    ] {
        let _ = record_evidence(&store, &Evidence {
            class: "identity".into(), key: k.into(), value: v.into(),
            explicit: true, at: now, origin: "user-explicit".into(),
        });
    }
    println!("identity 显式证据: 2 条");

    // ── 重建：打分 → 定态 → 预算裁剪 → 受管区块渲染 ──
    let r = rebuild(&central, &store).expect("rebuild failed");
    println!(
        "\n重建: 证据 {} 行 | 因子 {} 个 | Active {} | Provisional {} | Forgotten {}",
        r.evidence_rows, r.facets_total, r.active, r.provisional, r.forgotten
    );
    println!("受管区块已写入 01-协作风格 / 03-用户画像 / 04-长期记忆（synapse:auto 标记内）");
}

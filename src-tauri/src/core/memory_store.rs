//! Memory & diary store — 自进化技能中枢 V0.1（记忆地基）
//!
//! 设计文档：知识中心 `00-核心项目/design-skill-evolution-hub.md` + `...-v01-spec.md`
//! 铁律：Markdown 文件是唯一事实源，SQLite（diary_entries / memory_pages）只是可重建的索引。
//! 本模块不复用 SkillStore::with_conn（私有），自行打开连接——每次调用独立连接，与现有写入互不冲突。

use std::io::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use rusqlite::Connection;
use walkdir::WalkDir;

use super::skill_store::SkillStore;

// ── 路径 ─────────────────────────────────────────────────────────────────

pub fn memory_dir(central: &Path) -> PathBuf {
    central.join("memory")
}
pub fn diary_dir(central: &Path) -> PathBuf {
    central.join("diary")
}
fn backup_dir(central: &Path) -> PathBuf {
    memory_dir(central).join("_backup")
}
fn logs_dir(central: &Path) -> PathBuf {
    memory_dir(central).join("_logs")
}
fn config_dir(central: &Path) -> PathBuf {
    memory_dir(central).join("_config")
}

pub const MEMORY_PAGE_NAMES: [&str; 9] = [
    "00-系统维护规则",
    "01-协作风格",
    "02-工作手册",
    "03-用户画像",
    "04-长期记忆",
    "05-短期记忆归档",
    "06-索引",
    "07-经验提炼",
    "08-三级归档体系",
];

// ── 页面模板（预置骨架；只创建不覆盖，幂等） ─────────────────────────────

fn page_template(name: &str) -> String {
    let generated = "\n<!-- generated-by: skillshub-v0.1 -->\n";
    let body = match name {
        "00-系统维护规则" => format!("# 00-记忆系统维护规则\n\n> 记忆系统的维护规范与任务调度。双轨驱动：定时任务（每日评估）+ 手动触发。\n> 任务清单与偏差处理原则见《三级归档体系》与 App 内调度配置。\n\n## 定时任务一览\n\n| 编号 | 任务 | 周期 | 说明 |\n|---|---|---|---|\n| T1 | 日记提醒 | 每日 08:00 | 昨日未写日记的活跃 Agent 在 GUI 提醒 |\n| T2 | 记忆系统每日评估 | 每日 08:30 | 读取昨日日记 → 更新 05-短期记忆归档 / 03-用户画像 |\n| T3~T7 | 周报/月报/蒸馏/防胖/达尔文体检 | V0.2+ | 见 design-skill-evolution-hub.md |\n\n## 偏差处理\n\n| 偏差现象 | 处理方式 |\n|---|---|\n| 模块信息过时 | 手动触发评估，检查任务日志（memory/_logs/） |\n| 内容矛盾 | 以最近时间为准，标注冲突请主人确认 |\n| 页面膨胀 | 手动压缩，旧内容移入归档 |\n"),
        "01-协作风格" => format!("# 01-协作风格\n\n> 定义 Agent 与主人之间的沟通与协作方式。\n\n## 沟通风格\n\n<!-- TODO：直接/简洁/信息密度/数据驱动等偏好 -->\n\n## 报告格式\n\n<!-- TODO：日报五步结构：做了什么→结果怎么样→卡在哪→需要找谁帮忙→下一步方案 -->\n\n## 决策习惯\n\n<!-- TODO：先查证再回复 / 问题直接指出 / 不确定先问 -->\n\n## 职责边界\n\n<!-- TODO：哪些事项纳入待办；不可逆操作由人决策；不编造数据 -->\n"),
        "02-工作手册" => format!("# 02-工作手册\n\n> Agent 工作规范与行为准则。\n\n## 开工流程\n\n1. 读 00-系统维护规则\n2. 读 01-协作风格\n3. 读 03-用户画像\n4. 读 04-长期记忆\n5. 开始干活\n\n## 收尾流程（预设提示词）\n\n任务完成后，Agent 必须把下面的内容写入 `diary/<你的名字>-<今天日期>.md`（无则创建，有则追加）：\n\n```\n---\nagent: <你的名字>\ndate: <YYYY-MM-DD>\nskills_used: [<今天用过的技能名>]\nproposals_filed: []\n---\n\n## 做了什么\n## 结果怎么样\n## 卡在哪\n## 需要找谁帮忙\n## 下一步方案\n## 事实变更\n## 经验提炼\n```\n\n要求：文件头 YAML 必填 agent/date；五步结构逐节填写，没有就写\"无\"；经验提炼只写可复用的方法论。\n\n## 错误处理\n\n- 犯错时干脆承认，不过度道歉\n- 工具报错如实说明，给出下一步建议\n"),
        "03-用户画像" => format!("# 03-用户画像\n\n> 主人身份与关键协作人。\n\n## 基本信息\n\n<!-- TODO：姓名/部门/角色/语言/时区 -->\n\n## 关键协作人\n\n| 姓名 | 角色 | 职责 |\n|---|---|---|\n\n## 关注领域\n\n| 领域 | 优先级 | 说明 |\n|---|---|---|\n"),
        "04-长期记忆" => format!("# 04-长期记忆\n\n> 跨会话持久保存的重要知识与结论。由每周蒸馏（V0.2 T5）更新，版本号递增。\n\n版本：V0 | 最近蒸馏：无\n\n## 活跃项目状态\n\n<!-- 格式：#### 项目名 → 状态 / 最新进展 / 下一步 -->\n\n## 关键决策记录\n\n| 日期 | 决策内容 | 决策人 |\n|---|---|---|\n"),
        "05-短期记忆归档" => format!("# 05-短期记忆归档\n\n> 按天记录的日记摘要索引，正文在 diary/ 下。由每日评估（T2）自动追加，按月分节。\n"),
        "06-索引" => format!("# 06-索引\n\n> 快速检索映射。页面结构变化时由 App 自动重写。\n\n| 想找什么 | 去哪个文件 |\n|---|---|\n| 工作规范 / 收尾提示词 | 02-工作手册 |\n| 主人是谁 / 协作人 | 03-用户画像 |\n| 项目进展 / 决策记录 | 04-长期记忆 |\n| 近期发生了什么 | 05-短期记忆归档 / diary/ |\n| 沟通要求 / 报告格式 | 01-协作风格 |\n| 可复用方法论 | 07-经验提炼 |\n"),
        "07-经验提炼" => format!("# 07-经验提炼\n\n> 可复用的方法论沉淀。统一三段式：标题 / 摘要 / 正文（背景·方案·效果）。\n\n### 示例条目（可删除）\n\n摘要：示例——按三段式写一条经验。\n\n正文：背景：……。方案：……。效果：……。\n"),
        "08-三级归档体系" => format!("# 08-三级归档体系\n\n> diary/ 日明细 → archive/weekly.md 周报 → archive/monthly.md 月报。\n\n| 层级 | 文件 | 定位 | 写入方式 |\n|---|---|---|---|\n| 日明细 | diary/<agent>-<date>.md | 原始日志 | 各 Agent 收尾时写 |\n| 周报 | diary/archive/weekly.md | 一年≤52节 | V0.2 T3 每周一提炼 |\n| 月报 | diary/archive/monthly.md | 一年≤12节 | V0.2 T4 每月1日提炼 |\n"),
        _ => return String::new(),
    };
    format!("{body}{generated}")
}

fn weekly_archive_template() -> String {
    "# 周报汇总\n\n> 每节一周，由 V0.2 T3 每周一自动提炼。\n".to_string()
}
fn monthly_archive_template() -> String {
    "# 月度总结\n\n> 每节一月，由 V0.2 T4 每月1日自动提炼。\n".to_string()
}
fn agents_config_template() -> String {
    "# 活跃 Agent 名单（一行一个名字），T1 提醒与统计使用\nzcode\nclaw\n".to_string()
}

// ── 索引 schema（独立于 SkillStore 的表，可随时重建） ────────────────────

pub fn ensure_memory_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS diary_entries (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            agent TEXT NOT NULL,
            date TEXT NOT NULL,
            path TEXT NOT NULL UNIQUE,
            skills_used TEXT NOT NULL DEFAULT '[]',
            header_ok INTEGER NOT NULL DEFAULT 0,
            file_mtime INTEGER NOT NULL,
            indexed_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_diary_agent_date ON diary_entries(agent, date);
        CREATE TABLE IF NOT EXISTS memory_pages (
            name TEXT PRIMARY KEY,
            path TEXT NOT NULL,
            size INTEGER NOT NULL,
            file_mtime INTEGER NOT NULL,
            indexed_at INTEGER NOT NULL
        );",
    )?;
    Ok(())
}

fn open_db(store: &SkillStore) -> Result<Connection> {
    let conn = Connection::open(store.db_path())
        .with_context(|| format!("failed to open db at {:?}", store.db_path()))?;
    ensure_memory_schema(&conn)?;
    Ok(conn)
}

// ── 日期工具（无 chrono 依赖，Howard Hinnant 民用日期算法） ──────────────

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as i64;
    let mp = ((m + 9) % 12) as i64;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// 星期几（0=周日..6=周六）。1970-01-01 为周四。
pub fn chrono_weekday() -> u32 {
    let days = (now_secs().div_euclid(86400) + 4).rem_euclid(7);
    days as u32
}

pub fn today_iso() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let (y, m, d) = civil_from_days(secs.div_euclid(86400));
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn shift_iso_date(iso: &str, days: i64) -> Option<String> {
    let parts: Vec<i64> = iso.split('-').filter_map(|p| p.parse().ok()).collect();
    if parts.len() != 3 {
        return None;
    }
    let (y, m, d) =
        civil_from_days(days_from_civil(parts[0], parts[1] as u32, parts[2] as u32) + days);
    Some(format!("{y:04}-{m:02}-{d:02}"))
}

// ── 日记 frontmatter 解析（固定 schema，手写解析避免新增依赖） ────────────

#[derive(Debug, Clone, serde::Serialize)]
pub struct DiaryHeader {
    pub agent: String,
    pub date: String,
    pub skills_used: Vec<String>,
    pub header_ok: bool,
}

pub fn parse_diary_header(content: &str) -> DiaryHeader {
    let mut header = DiaryHeader {
        agent: String::new(),
        date: String::new(),
        skills_used: Vec::new(),
        header_ok: false,
    };
    let mut lines = content.lines();
    if lines.next() != Some("---") {
        return header;
    }
    let mut in_skills = false;
    for line in lines {
        let trimmed = line.trim();
        if trimmed == "---" {
            header.header_ok = !header.agent.is_empty() && !header.date.is_empty();
            return header;
        }
        if trimmed.starts_with("- ") && in_skills {
            header.skills_used.push(trimmed[2..].trim().to_string());
            continue;
        }
        in_skills = false;
        if let Some((k, v)) = trimmed.split_once(':') {
            let key = k.trim();
            let value = v.trim();
            match key {
                "agent" => header.agent = value.trim_matches('"').to_string(),
                "date" => header.date = value.trim_matches('"').to_string(),
                "skills_used" => {
                    if value == "[]" {
                        continue;
                    }
                    if value.is_empty() {
                        in_skills = true;
                        continue;
                    }
                    // 行内数组 [a, b] 或空（列表写在后续行）
                    let inner = value.trim_start_matches('[').trim_end_matches(']').trim();
                    if inner.is_empty() {
                        in_skills = true;
                    } else {
                        header.skills_used = inner
                            .split(',')
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                            .collect();
                    }
                }
                _ => {}
            }
        }
    }
    header
}

fn diary_file_stem(agent: &str, date: &str) -> String {
    format!("{agent}-{date}.md")
}

// ── 状态 / 初始化 / 页面读写 ─────────────────────────────────────────────

#[derive(Debug, serde::Serialize)]
pub struct MemoryInitReport {
    pub created: Vec<String>,
    pub skipped: Vec<String>,
    pub backed_up: Vec<String>,
}

pub fn memory_init(central: &Path, force: bool) -> Result<MemoryInitReport> {
    let mdir = memory_dir(central);
    std::fs::create_dir_all(mdir.join("archive"))?;
    std::fs::create_dir_all(logs_dir(central))?;
    std::fs::create_dir_all(config_dir(central))?;

    let mut report = MemoryInitReport {
        created: Vec::new(),
        skipped: Vec::new(),
        backed_up: Vec::new(),
    };

    for name in MEMORY_PAGE_NAMES {
        let path = mdir.join(format!("{name}.md"));
        if path.exists() && !force {
            report.skipped.push(name.to_string());
            continue;
        }
        if path.exists() && force {
            let backup = backup_existing(central, &path)?;
            if let Some(b) = backup {
                report.backed_up.push(b);
            }
        }
        std::fs::write(&path, page_template(name))?;
        report.created.push(name.to_string());
    }

    for (path, tpl) in [
        (
            diary_dir(central).join("archive/weekly.md"),
            weekly_archive_template(),
        ),
        (
            diary_dir(central).join("archive/monthly.md"),
            monthly_archive_template(),
        ),
        (
            config_dir(central).join("agents.txt"),
            agents_config_template(),
        ),
    ] {
        if !path.exists() {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&path, tpl)?;
            report.created.push(
                path.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string(),
            );
        } else {
            report.skipped.push(
                path.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string(),
            );
        }
    }
    Ok(report)
}

/// 写前备份并轮换（保留最近 5 份）。返回备份文件名。
fn backup_existing(central: &Path, path: &Path) -> Result<Option<String>> {
    if !path.exists() {
        return Ok(None);
    }
    let bdir = backup_dir(central);
    std::fs::create_dir_all(&bdir)?;
    let stem = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let backup_name = format!("{stem}-{ts}.md");
    std::fs::copy(path, bdir.join(&backup_name))?;

    // 轮换：同前缀备份按修改时间倒序，保留 5 份
    let mut backups: Vec<PathBuf> = std::fs::read_dir(&bdir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .map(|n| n.to_string_lossy().starts_with(&format!("{stem}-")))
                .unwrap_or(false)
        })
        .collect();
    backups.sort_by_key(|p| {
        std::cmp::Reverse(
            p.metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0),
        )
    });
    for old in backups.iter().skip(5) {
        let _ = std::fs::remove_file(old);
    }
    Ok(Some(backup_name))
}

pub fn read_page(central: &Path, name: &str) -> Result<String> {
    if !MEMORY_PAGE_NAMES.contains(&name) {
        bail!("unknown memory page: {name}");
    }
    let path = memory_dir(central).join(format!("{name}.md"));
    let content = std::fs::read_to_string(&path).with_context(|| format!("read {:?}", path))?;
    Ok(content)
}

pub fn write_page(central: &Path, name: &str, content: &str) -> Result<()> {
    if !MEMORY_PAGE_NAMES.contains(&name) {
        bail!("unknown memory page: {name}");
    }
    let path = memory_dir(central).join(format!("{name}.md"));
    if path.exists() {
        backup_existing(central, &path)?;
    }
    let mut f = std::fs::File::create(&path).with_context(|| format!("create {:?}", path))?;
    f.write_all(content.as_bytes())?;
    Ok(())
}

// ── 日记索引（全量重扫，保证 SQLite 可从文件重建） ────────────────────────

pub fn rescan_diary(central: &Path, store: &SkillStore) -> Result<u32> {
    let ddir = diary_dir(central);
    std::fs::create_dir_all(&ddir)?;
    let mut conn = open_db(store)?;
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM diary_entries", [])?;

    let mut indexed = 0u32;
    for entry in WalkDir::new(&ddir)
        .max_depth(1)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let file_name = path.file_name().unwrap_or_default().to_string_lossy();
        if !file_name.ends_with(".md") {
            continue;
        }
        let rel = path
            .strip_prefix(central)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        let content = match std::fs::read_to_string(path) {
            Ok(c) => c,
            Err(err) => {
                log::warn!("diary rescan skip {file_name}: {err}");
                continue;
            }
        };
        let header = parse_diary_header(&content);
        let mtime = path
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        tx.execute(
            "INSERT OR REPLACE INTO diary_entries
             (agent, date, path, skills_used, header_ok, file_mtime, indexed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            rusqlite::params![
                header.agent,
                header.date,
                rel,
                serde_json::to_string(&header.skills_used).unwrap_or_else(|_| "[]".into()),
                header.header_ok as i64,
                mtime,
                now_secs(),
            ],
        )?;
        indexed += 1;
    }
    tx.commit()?;
    Ok(indexed)
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

#[derive(Debug, serde::Serialize)]
pub struct DiaryEntry {
    pub agent: String,
    pub date: String,
    pub path: String,
    pub skills_used: Vec<String>,
    pub header_ok: bool,
}

pub fn list_diary(store: &SkillStore, agent: Option<&str>, limit: u32) -> Result<Vec<DiaryEntry>> {
    let conn = open_db(store)?;
    let limit = limit.clamp(1, 500);
    let mut stmt = conn.prepare(
        "SELECT agent, date, path, skills_used, header_ok FROM diary_entries
         WHERE (?1 IS NULL OR agent = ?1) ORDER BY date DESC, agent DESC LIMIT ?2",
    )?;
    let map_row = |row: &rusqlite::Row| -> rusqlite::Result<DiaryEntry> {
        let skills_json: String = row.get(3)?;
        Ok(DiaryEntry {
            agent: row.get(0)?,
            date: row.get(1)?,
            path: row.get(2)?,
            skills_used: serde_json::from_str(&skills_json).unwrap_or_default(),
            header_ok: row.get::<_, i64>(4)? != 0,
        })
    };
    let entries = stmt
        .query_map(rusqlite::params![agent, limit], map_row)?
        .filter_map(|r| r.ok())
        .collect::<Vec<_>>();
    Ok(entries)
}

// ── T2 记忆系统每日评估 ─────────────────────────────────────────────────

#[derive(Debug, serde::Serialize)]
pub struct EvaluationReport {
    pub date: String,
    pub diary_files_scanned: usize,
    pub archive_lines_added: usize,
    pub profile_agents_added: Vec<String>,
    pub skipped_reason: Option<String>,
}

/// 从日记正文提取「做了什么」节的前 `max_lines` 个非空行作为摘要。
pub fn extract_summary(content: &str, max_lines: usize) -> String {
    let mut in_section = false;
    let mut picked: Vec<String> = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') {
            if in_section {
                break; // 进入下一节，结束
            }
            in_section = trimmed.contains("做了什么");
            continue;
        }
        if in_section && !trimmed.is_empty() && !trimmed.starts_with("---") {
            picked.push(trimmed.to_string());
            if picked.len() >= max_lines {
                break;
            }
        }
    }
    if picked.is_empty() {
        "（未填写）".to_string()
    } else {
        picked.join("；")
    }
}


/// 03-用户画像 中为新 Agent 追加占位小节。
fn ensure_profile_agent(central: &Path, agent: &str) -> Result<bool> {
    let path = memory_dir(central).join("03-用户画像.md");
    let content = std::fs::read_to_string(&path).unwrap_or_default();
    if content.contains(&format!("### Agent：{agent}")) {
        return Ok(false);
    }
    let mut new_content = content.clone();
    if !new_content.ends_with('\n') && !new_content.is_empty() {
        new_content.push('\n');
    }
    new_content.push_str(&format!(
        "\n### Agent：{agent}\n\n- 首次记录：{}\n- 备注：（T2 自动追加，待补充）\n",
        today_iso()
    ));
    std::fs::write(&path, new_content)?;
    Ok(true)
}

/// T2 主流程：汇总昨日以来的日记 → 05 短期归档；新 agent → 03 画像占位；写运行日志。
pub fn run_daily_evaluation(central: &Path) -> Result<EvaluationReport> {
    let today = today_iso();
    let yesterday = shift_iso_date(&today, -1).unwrap_or_else(|| today.clone());
    let ddir = diary_dir(central);
    std::fs::create_dir_all(&ddir)?;

    // 收集 diary/ 根下全部日记（按文件名日期），用于全量重建 05 的月度表格
    // ——T2 天然幂等：重跑 = 重建，重复行/孤儿行自愈
    let mut rows: Vec<(String, String, String)> = Vec::new(); // (date, agent, summary)
    let mut recent_files = 0usize;
    for entry in WalkDir::new(&ddir)
        .max_depth(1)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
        let Some(iso) = extract_date_from_diary_filename(&name) else {
            continue;
        };
        let agent = name.trim_end_matches(&format!("-{iso}.md")).to_string();
        if iso == yesterday || iso == today {
            recent_files += 1;
        }
        let content = std::fs::read_to_string(path).unwrap_or_default();
        let summary = extract_summary(&content, 3);
        rows.push((iso, agent, summary));
    }
    rows.sort();

    let mut report = EvaluationReport {
        date: today.clone(),
        diary_files_scanned: recent_files,
        archive_lines_added: rows.len(),
        profile_agents_added: Vec::new(),
        skipped_reason: None,
    };

    // 重建 05：保留导语（第一个 "## " 之前），其后所有月度分节按日记全量重写
    let path05 = memory_dir(central).join("05-短期记忆归档.md");
    let existing = std::fs::read_to_string(&path05).unwrap_or_default();
    let preamble_end = existing
        .find("\n## ")
        .unwrap_or(existing.len());
    let mut preamble = existing[..preamble_end].to_string();
    if preamble.is_empty() {
        preamble = "# 05-短期记忆归档

> 按天记录的日记摘要索引，正文在 diary/ 下。由每日评估（T2）自动重建，按月分节。
".into();
    }
    if !preamble.ends_with('\n') {
        preamble.push('\n');
    }

    // 按月分组（月头格式：## YYYY年M月）
    let mut months: Vec<(String, Vec<&(String, String, String)>)> = Vec::new();
    for row in &rows {
        let parts: Vec<&str> = row.0.split('-').collect();
        let month = if parts.len() == 3 {
            format!("## {}年{}月", parts[0], parts[1].trim_start_matches('0'))
        } else {
            "## 未分类".to_string()
        };
        match months.iter_mut().find(|(m, _)| *m == month) {
            Some((_, v)) => v.push(row),
            None => months.push((month, vec![row])),
        }
    }
    months.sort_by(|a, b| a.0.cmp(&b.0));

    let mut body = String::new();
    for (month, mrows) in &months {
        body.push_str(&format!("
{month}

| 日期 | Agent | 摘要 |
|---|---|---|
"));
        for (iso, agent, summary) in mrows {
            body.push_str(&format!("| {iso} | {agent} | {} |
", summary.replace('|', "／")));
        }
    }
    std::fs::write(&path05, format!("{preamble}{body}"))?;

    // 新 Agent → 03 画像占位
    for (iso, agent, _) in &rows {
        if ensure_profile_agent(central, agent)? {
            report.profile_agents_added.push(agent.clone());
        }
    }

    if rows.is_empty() {
        report.skipped_reason = Some(format!("no diary at all (checked {yesterday}..{today})"));
    }
    write_eval_log(central, &report)?;
    Ok(report)
}

pub fn extract_date_from_diary_filename(file_name: &str) -> Option<String> {
    // <agent>-YYYY-MM-DD.md
    let stem = file_name.strip_suffix(".md")?;
    let date_start = stem.len().checked_sub(10)?;
    let candidate = &stem[date_start..];
    if candidate.len() == 10
        && candidate.as_bytes()[4] == b'-'
        && candidate.as_bytes()[7] == b'-'
        && candidate.chars().all(|c| c.is_ascii_digit() || c == '-')
    {
        Some(candidate.to_string())
    } else {
        None
    }
}

fn write_eval_log(central: &Path, report: &EvaluationReport) -> Result<()> {
    let dir = logs_dir(central);
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("T2-{}.md", report.date));
    let body = format!(
        "# T2 每日评估 {}\n\n- 扫描日记文件：{}\n- 归档新增行：{}\n- 画像新增 Agent：{}\n- 跳过原因：{}\n",
        report.date,
        report.diary_files_scanned,
        report.archive_lines_added,
        if report.profile_agents_added.is_empty() {
            "无".to_string()
        } else {
            report.profile_agents_added.join("、")
        },
        report.skipped_reason.clone().unwrap_or_else(|| "无".to_string()),
    );
    std::fs::write(path, body)?;
    Ok(())
}

// ── S3 每日全链：T2 归档 → 因子重建 → 达尔文信号扫描（各段失败不阻断后续） ──

#[derive(Debug, serde::Serialize)]
pub struct DailyChainReport {
    pub t2: EvaluationReport,
    pub factors: Option<super::evolution_factors::RebuildReport>,
    pub darwin_plan: Option<super::darwin_engine::PlanReport>,
    pub errors: Vec<String>,
}

pub fn run_daily_chain(
    central: &Path,
    store: &super::skill_store::SkillStore,
) -> Result<DailyChainReport> {
    let mut errors = Vec::new();

    let t2 = match run_daily_evaluation(central) {
        Ok(r) => r,
        Err(err) => {
            errors.push(format!("T2: {err:#}"));
            EvaluationReport {
                date: today_iso(),
                diary_files_scanned: 0,
                archive_lines_added: 0,
                profile_agents_added: vec![],
                skipped_reason: Some("failed".into()),
            }
        }
    };

    // 因子证据采集（日记 + imports），失败不阻断
    match super::evolution_factors::collect_evidence(central, store) {
        Ok(n) => log::info!("factor evidence collected: {n}"),
        Err(err) => errors.push(format!("evidence: {err:#}")),
    }

    let factors = match super::evolution_factors::rebuild(central, store) {
        Ok(r) => Some(r),
        Err(err) => {
            errors.push(format!("factors: {err:#}"));
            None
        }
    };

    let darwin_plan = match super::darwin_engine::auto_scan(central, store) {
        Ok(r) => r,
        Err(err) => {
            errors.push(format!("darwin: {err:#}"));
            None
        }
    };

    Ok(DailyChainReport { t2, factors, darwin_plan, errors })
}

// ── T1 提醒数据 ────────────────────────────────────────────────────────

/// 昨日未写日记的活跃 Agent 名单（名单来自 memory/_config/agents.txt）。
pub fn missing_diary_agents(central: &Path) -> Result<Vec<String>> {
    let cfg = config_dir(central).join("agents.txt");
    let content = std::fs::read_to_string(&cfg).unwrap_or_default();
    let yesterday = shift_iso_date(&today_iso(), -1).unwrap_or_default();
    let ddir = diary_dir(central);
    let mut missing = Vec::new();
    for line in content.lines() {
        let agent = line.trim();
        if agent.is_empty() || agent.starts_with('#') {
            continue;
        }
        let path = ddir.join(diary_file_stem(agent, &yesterday));
        if !path.exists() {
            missing.push(agent.to_string());
        }
    }
    Ok(missing)
}

// ── 状态汇总 ───────────────────────────────────────────────────────────

#[derive(Debug, serde::Serialize)]
pub struct MemoryPageInfo {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub exists: bool,
}

#[derive(Debug, serde::Serialize)]
pub struct MemoryStatus {
    pub initialized: bool,
    pub pages: Vec<MemoryPageInfo>,
    pub diary_count: u32,
    pub agent_count: u32,
    pub last_diary_date: Option<String>,
    pub missing_diary_agents: Vec<String>,
}

pub fn memory_status(central: &Path, store: &SkillStore) -> Result<MemoryStatus> {
    let mdir = memory_dir(central);
    let mut pages = Vec::new();
    let mut initialized = true;
    for name in MEMORY_PAGE_NAMES {
        let path = mdir.join(format!("{name}.md"));
        let exists = path.exists();
        if !exists {
            initialized = false;
        }
        pages.push(MemoryPageInfo {
            name: name.to_string(),
            path: path.to_string_lossy().replace('\\', "/"),
            size: path.metadata().map(|m| m.len()).unwrap_or(0),
            exists,
        });
    }

    let conn = open_db(store)?;
    let diary_count: u32 =
        conn.query_row("SELECT COUNT(*) FROM diary_entries", [], |r| r.get(0))?;
    let agent_count: u32 =
        conn.query_row("SELECT COUNT(DISTINCT agent) FROM diary_entries", [], |r| {
            r.get(0)
        })?;
    let last_diary_date: Option<String> = conn
        .query_row(
            "SELECT date FROM diary_entries ORDER BY date DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .ok();

    Ok(MemoryStatus {
        initialized,
        pages,
        diary_count,
        agent_count,
        last_diary_date,
        missing_diary_agents: missing_diary_agents(central)?,
    })
}

// ── 每日调度线程（V0.1：错过的当天不补偿，V0.2 再补） ────────────────────

pub fn schedule_time_from_store(store: &SkillStore) -> String {
    store
        .get_setting("memory_schedule_time")
        .ok()
        .flatten()
        .unwrap_or_else(|| "08:30".to_string())
}

/// 启动每日调度线程：到点顺序执行 T2（T1 的提醒数据由 GUI 查询 missing_diary_agents 实时得出）。
pub fn spawn_daily_scheduler(central: PathBuf, store: SkillStore) {
    std::thread::spawn(move || loop {
        let schedule = schedule_time_from_store(&store);
        let sleep_secs = secs_until_today_schedule(&schedule);
        log::info!("memory scheduler: next run in {sleep_secs}s (schedule={schedule})");
        std::thread::sleep(std::time::Duration::from_secs(sleep_secs));
        match run_daily_chain(&central, &store) {
            Ok(chain) => log::info!(
                "memory chain done: t2_scanned={}, t2_rows={}, factors_active={}, darwin_plan={:?}",
                chain.t2.diary_files_scanned,
                chain.t2.archive_lines_added,
                chain.factors.as_ref().map(|f| f.active).unwrap_or(0),
                chain.darwin_plan.as_ref().map(|p| p.gene_id.clone())
            ),
            Err(err) => log::error!("memory chain failed: {err:#}"),
        }
        // 防止同一分钟内重复触发：睡过点
        std::thread::sleep(std::time::Duration::from_secs(60));
    });
}

fn secs_until_today_schedule(hhmm: &str) -> u64 {
    let mut parts = hhmm.split(':');
    let h: u64 = parts.next().and_then(|v| v.parse().ok()).unwrap_or(8);
    let m: u64 = parts.next().and_then(|v| v.parse().ok()).unwrap_or(30);
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let secs_of_day = now_secs % 86400;
    let target = h * 3600 + m * 60;
    if target > secs_of_day {
        target - secs_of_day
    } else {
        86400 - secs_of_day + target
    }
}

// ── 测试 ───────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn date_roundtrip() {
        assert_eq!(shift_iso_date("2026-09-01", -1).unwrap(), "2026-08-31");
        assert_eq!(shift_iso_date("2026-03-01", -1).unwrap(), "2026-02-28");
        assert_eq!(shift_iso_date("2026-01-01", -1).unwrap(), "2025-12-31");
        assert_eq!(shift_iso_date("2025-12-31", 1).unwrap(), "2026-01-01");
        assert_eq!(today_iso().len(), 10);
    }

    #[test]
    fn diary_header_parsing() {
        let ok = parse_diary_header("---\nagent: zcode\ndate: 2026-09-02\nskills_used:\n  - lark-base\n  - kc-ops\nproposals_filed: []\n---\n# 正文");
        assert!(ok.header_ok);
        assert_eq!(ok.agent, "zcode");
        assert_eq!(ok.skills_used, vec!["lark-base", "kc-ops"]);

        let inline =
            parse_diary_header("---\nagent: claw\ndate: 2026-09-02\nskills_used: []\n---\n");
        assert!(inline.header_ok);
        assert!(inline.skills_used.is_empty());

        let bad = parse_diary_header("# 没有 frontmatter");
        assert!(!bad.header_ok);
    }

    #[test]
    fn diary_filename_date() {
        assert_eq!(
            extract_date_from_diary_filename("zcode-2026-09-02.md"),
            Some("2026-09-02".to_string())
        );
        assert_eq!(extract_date_from_diary_filename("random.md"), None);
    }

    #[test]
    fn summary_extraction() {
        let content = "# 日记\n\n## 做了什么\n- 修复 A\n- 修复 B\n## 卡在哪\n- 无\n";
        assert_eq!(extract_summary(content, 3), "- 修复 A；- 修复 B");
        assert_eq!(extract_summary("# 空", 3), "（未填写）");
    }

    #[test]
    fn memory_init_idempotent() {
        let tmp = std::env::temp_dir().join(format!("skillshub-memtest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let r1 = memory_init(&tmp, false).unwrap();
        assert_eq!(r1.created.len(), 12); // 9 页 + weekly + monthly + agents.txt
        let r2 = memory_init(&tmp, false).unwrap();
        assert!(r2.created.is_empty());
        assert_eq!(r2.skipped.len(), 12);
        // 删一页补一页
        std::fs::remove_file(memory_dir(&tmp).join("02-工作手册.md")).unwrap();
        let r3 = memory_init(&tmp, false).unwrap();
        assert_eq!(r3.created, vec!["02-工作手册".to_string()]);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn t2_evaluation_end_to_end() {
        let tmp = std::env::temp_dir().join(format!("skillshub-t2test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        memory_init(&tmp, false).unwrap();

        let today = today_iso();
        let yesterday = shift_iso_date(&today, -1).unwrap();
        let ddir = diary_dir(&tmp);
        std::fs::write(
            ddir.join(format!("zcode-{yesterday}.md")),
            format!("---\nagent: zcode\ndate: {yesterday}\nskills_used: []\n---\n## 做了什么\n- 完成 V0.1 记忆模块\n## 卡在哪\n- 无\n"),
        )
        .unwrap();
        std::fs::write(
            ddir.join(format!("claw-{yesterday}.md")),
            "# 无 frontmatter 的坏文件\n",
        )
        .unwrap();

        let db_path = tmp.join("test.db");
        let store = SkillStore::new(db_path);
        let indexed = rescan_diary(&tmp, &store).unwrap();
        assert_eq!(indexed, 2);

        let report = run_daily_evaluation(&tmp).unwrap();
        assert_eq!(report.diary_files_scanned, 2);
        assert_eq!(report.archive_lines_added, 2);
        assert!(report.profile_agents_added.contains(&"zcode".to_string()));
        assert!(report.profile_agents_added.contains(&"claw".to_string()));

        let memory05 =
            std::fs::read_to_string(memory_dir(&tmp).join("05-短期记忆归档.md")).unwrap();
        assert!(memory05.contains("完成 V0.1 记忆模块"));
        assert!(memory05.contains("（未填写）"));
        let profile = std::fs::read_to_string(memory_dir(&tmp).join("03-用户画像.md")).unwrap();
        assert!(profile.contains("### Agent：zcode"));

        let missing = missing_diary_agents(&tmp).unwrap();
        assert!(missing.is_empty()); // 名单里的 zcode/claw 昨天都写了日记
        let _ = std::fs::remove_dir_all(&tmp);
    }
}

// ── Agent 记忆源发现与导入（复用"自动发现 Agent 工具"思路：配置化源映射 → 集中入库） ──

pub const DISCOVERY_CONFIG_REL: &str = "memory/_config/discovery.json";
pub const IMPORTS_DIR_REL: &str = "memory/imports";

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MemorySource {
    pub agent: String,
    pub label: String,
    /// 具体目录（不支持通配符；枚举工作交给生成配置的一方）
    #[serde(default)]
    pub paths: Vec<String>,
    /// 具体文件（任意扩展名，直拷——工具家目录的 AGENTS/SOUL/RULES/配置等核心资料）
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default = "default_max_files")]
    pub max_files: u32,
    /// 目录递归深度上限（默认 3，防大目录爆炸）
    #[serde(default = "default_max_depth")]
    pub max_depth: u32,
}

fn default_max_depth() -> u32 {
    3
}

fn default_max_files() -> u32 {
    200
}

#[derive(Debug, serde::Serialize)]
pub struct SourceImportStats {
    pub agent: String,
    pub label: String,
    pub found: u32,
    pub imported: u32,
    pub unchanged: u32,
}

#[derive(Debug, serde::Serialize)]
pub struct DiscoveryReport {
    pub sources: Vec<SourceImportStats>,
    pub total_imported: u32,
    pub manifest_path: String,
    pub diary_backfilled: u32,
}

pub fn discovery_config_path(central: &Path) -> PathBuf {
    central.join(DISCOVERY_CONFIG_REL)
}

pub fn imports_dir(central: &Path) -> PathBuf {
    central.join(IMPORTS_DIR_REL)
}

/// 读取 discovery 配置；不存在则返回 Err（由调用方决定生成默认配置）。
pub fn load_discovery_config(central: &Path) -> Result<Vec<MemorySource>> {
    let path = discovery_config_path(central);
    let raw = std::fs::read_to_string(&path)
        .with_context(|| format!("read {:?}", path))?;
    let trimmed = raw.trim_start_matches('\u{feff}');
    // 允许 # 注释行（JSON 无注释，这里做行级剔除）
    let cleaned: String = trimmed
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n");
    let cfg: serde_json::Value = serde_json::from_str(&cleaned)
        .with_context(|| format!("parse {:?}", path))?;
    let sources = cfg
        .get("sources")
        .cloned()
        .unwrap_or(serde_json::Value::Array(vec![]));
    serde_json::from_value(sources).with_context(|| format!("sources in {:?}", path))
}

fn sanitize_dir_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// 对单个源目录做递归收集（.md 文件，跳过 _backup/_logs/imports），返回 (路径, mtime, size)。
fn collect_md_files(root: &Path, max_files: u32, max_depth: u32) -> Vec<(PathBuf, i64, u64)> {
    let mut out = Vec::new();
    for entry in WalkDir::new(root)
        .max_depth(max_depth as usize)
        .into_iter()
        .filter_entry(|e| {
            let name = e.file_name().to_string_lossy();
            !matches!(name.as_ref(), "_backup" | "_logs" | "imports" | "node_modules" | ".git")
        })
        .filter_map(|e| e.ok())
    {
        let p = entry.path();
        if !p.is_file() || !p.extension().map(|x| x == "md").unwrap_or(false) {
            continue;
        }
        let meta = match p.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        if meta.len() > 512 * 1024 {
            continue;
        }
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        out.push((p.to_path_buf(), mtime, meta.len()));
        if out.len() >= max_files as usize {
            break;
        }
    }
    out.sort();
    out
}

/// 执行发现与导入：把各源目录的 .md 集中复制到 memory/imports/<agent>/<源目录名>/。
/// 未变化的文件（同 size 同 mtime）跳过；结束后重写 MANIFEST.md。
pub fn discover_and_import(central: &Path) -> Result<DiscoveryReport> {
    let sources = load_discovery_config(central)?;
    let idir = imports_dir(central);
    std::fs::create_dir_all(&idir)?;

    let mut report = DiscoveryReport {
        sources: Vec::new(),
        total_imported: 0,
        manifest_path: idir.join("MANIFEST.md").to_string_lossy().replace('\\', "/"),
        diary_backfilled: 0,
    };
    let meta_path = idir.join(".import-meta.json");
    let mut meta_map: std::collections::HashMap<String, (u64, i64)> =
        std::fs::read_to_string(&meta_path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
    let mut manifest = String::from("# 记忆源导入清单\n\n> 由「发现并导入」生成。源映射配置：memory/_config/discovery.json\n\n");

    for src in &sources {
        let mut stats = SourceImportStats {
            agent: src.agent.clone(),
            label: src.label.clone(),
            found: 0,
            imported: 0,
            unchanged: 0,
        };
        manifest.push_str(&format!("\n## {}（{}）\n\n", src.agent, src.label));

        // 显式文件清单（工具家目录核心资料：AGENTS/SOUL/RULES/MEMORY/配置等）
        for file_str in &src.files {
            let fp = PathBuf::from(file_str);
            if !fp.is_file() {
                manifest.push_str(&format!("- ⚠️ 文件不存在：`{file_str}`\n"));
                continue;
            }
            stats.found += 1;
            let fname = fp.file_name().unwrap_or_default().to_string_lossy().to_string();
            let dest = idir.join(&src.agent).join("core").join(&fname);
            std::fs::create_dir_all(dest.parent().unwrap())?;
            let dest_key = format!("{}/core/{fname}", src.agent);
            let size = fp.metadata().map(|m| m.len()).unwrap_or(0);
            let mtime = fp
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            if meta_map
                .get(&dest_key)
                .map(|(m, t)| *m == size && *t == mtime)
                .unwrap_or(false)
            {
                stats.unchanged += 1;
                continue;
            }
            std::fs::copy(&fp, &dest)?;
            meta_map.insert(dest_key, (size, mtime));
            stats.imported += 1;
            manifest.push_str(&format!("- core/{fname}（{size} B）\n"));
        }

        for path_str in &src.paths {
            let root = PathBuf::from(path_str);
            if !root.is_dir() {
                manifest.push_str(&format!("- ⚠️ 源目录不存在：`{path_str}`\n"));
                continue;
            }
            // 源目录去重名：<末级目录名>，冲突加序号
            let own = root.file_name().unwrap_or_default().to_string_lossy().to_string();
            let parent = root
                .parent()
                .and_then(|pp| pp.file_name())
                .map(|pp| pp.to_string_lossy().to_string())
                .unwrap_or_default();
            let raw_label = if parent.is_empty() { own.clone() } else { format!("{parent}__{own}") };
            let dir_label = sanitize_dir_name(&raw_label);
            let mut dest_base = idir.join(&src.agent).join(&dir_label);
            let mut suffix = 2;
            while dest_base.exists() && dest_base != idir.join(&src.agent).join(&dir_label) {
                // 同名但可能属于不同源路径：用内容无关的序号避让
                let probe = idir.join(&src.agent).join(format!("{dir_label}-{suffix}"));
                if !probe.exists() {
                    dest_base = probe;
                    break;
                }
                suffix += 1;
            }
            // 上面的避让逻辑在目录已存在（重复导入）时应复用原目录：
            // 规则：若已存在同名目录且其中有同结构文件，视为同一源，直接复用。
            let simple = idir.join(&src.agent).join(&dir_label);
            dest_base = if simple.exists() { simple } else { dest_base };
            std::fs::create_dir_all(&dest_base)?;

            let files = collect_md_files(&root, src.max_files, src.max_depth);
            manifest.push_str(&format!(
                "\n### 源：`{path_str}`（{} 个文件）\n\n",
                files.len()
            ));
            for (src_path, mtime, size) in files {
                stats.found += 1;
                let rel = src_path
                    .strip_prefix(&root)
                    .unwrap_or(&src_path)
                    .to_string_lossy()
                    .replace('\\', "/");
                let dest = dest_base.join(&rel);
                let dest_key = format!(
                    "{}/{}",
                    src.agent,
                    dest.strip_prefix(&idir).unwrap_or(&dest).to_string_lossy().replace('\\', "/")
                );
                if let Some(parent) = dest.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                let unchanged = meta_map
                    .get(&dest_key)
                    .map(|(m, t)| *m == size && *t == mtime)
                    .unwrap_or(false);
                if unchanged {
                    stats.unchanged += 1;
                    continue;
                }
                std::fs::copy(&src_path, &dest)?;
                meta_map.insert(dest_key, (size, mtime));
                stats.imported += 1;
                manifest.push_str(&format!("- `{rel}`（{size} B）\n"));
            }
        }
        manifest.push_str(&format!(
            "\n小计：发现 {}，新导入 {}，未变化 {}\n",
            stats.found, stats.imported, stats.unchanged
        ));
        report.total_imported += stats.imported;
        report.sources.push(stats);
    }

    std::fs::write(
        &meta_path,
        serde_json::to_string_pretty(&meta_map).unwrap_or_else(|_| "{}".into()),
    )?;
    std::fs::write(idir.join("MANIFEST.md"), manifest)?;
    Ok(report)
}


// ── 来源盘点视图：按 Agent 分组展示已收集的记忆/核心资料 ──

#[derive(Debug, serde::Serialize)]
pub struct ImportFileInfo {
    pub rel: String,      // imports/<agent>/ 下的相对路径
    pub size: u64,
    pub mtime: i64,       // 源文件修改时间（来自旁车 meta，缺失则用文件自身）
    pub origin: String,   // 源路径（discovery.json 的源目录/文件）
}

#[derive(Debug, serde::Serialize)]
pub struct AgentInventory {
    pub agent: String,
    pub file_count: u32,
    pub latest_mtime: i64,
    pub sources: Vec<String>, // 涉及的 discovery 源目录
    pub files: Vec<ImportFileInfo>,
}

pub fn imports_inventory(central: &Path, store: &super::skill_store::SkillStore) -> Result<Vec<AgentInventory>> {
    let idir = imports_dir(central);
    if !idir.is_dir() {
        return Ok(vec![]);
    }
    // 旁车 meta：dest 相对 idir 的路径 -> (size, mtime)
    let meta_path = idir.join(".import-meta.json");
    let meta: std::collections::HashMap<String, (u64, i64)> =
        std::fs::read_to_string(&meta_path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();

    // discovery 源映射：origin -> agent（用于展示"来自哪个工具目录"）
    let sources = load_discovery_config(central).unwrap_or_default();
    let mut origin_agent: Vec<(String, String, String)> = Vec::new(); // (origin路径, agent, label)
    for s in &sources {
        for p in &s.paths {
            origin_agent.push((p.replace('\\', "/"), s.agent.clone(), s.label.clone()));
        }
        for f in &s.files {
            if let Some(parent) = Path::new(f).parent() {
                origin_agent.push((parent.to_string_lossy().replace('\\', "/"), s.agent.clone(), s.label.clone()));
            }
        }
    }

    let mut agents: std::collections::BTreeMap<String, AgentInventory> = std::collections::BTreeMap::new();
    for entry in WalkDir::new(&idir)
        .max_depth(4)
        .into_iter()
        .filter_entry(|e| e.file_name() != "MANIFEST.md" && e.file_name() != ".import-meta.json")
        .filter_map(|e| e.ok())
    {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let rel_full = p.strip_prefix(&idir).unwrap_or(p).to_string_lossy().replace('\\', "/");
        let mut parts = rel_full.splitn(2, '/');
        let agent = parts.next().unwrap_or("").to_string();
        let rel = parts.next().unwrap_or("").to_string();
        if agent.is_empty() || rel.is_empty() {
            continue;
        }
        let key_probe = format!("{agent}/{rel}");
        let (size, mtime) = meta
            .get(&key_probe)
            .map(|(s, m)| (*s, *m))
            .unwrap_or_else(|| {
                let m = p.metadata().ok();
                (
                    m.as_ref().map(|x| x.len()).unwrap_or(0),
                    m.and_then(|x| x.modified().ok())
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_secs() as i64)
                        .unwrap_or(0),
                )
            });
        // origin：找包含该文件的源路径（前缀最长匹配）
        let abs = p.to_string_lossy().replace('\\', "/");
        let mut origin = String::new();
        let mut best = 0usize;
        for (op, a, _label) in &origin_agent {
            if a == &agent && abs.contains(op.as_str()) && op.len() > best {
                origin = op.clone();
                best = op.len();
            }
        }
        // 兜底：rel 的源目录段
        if origin.is_empty() {
            if let Some(first) = rel.split('/').next() {
                origin = format!("imports/{agent}/{first}");
            }
        }
        let inv = agents.entry(agent.clone()).or_insert_with(|| AgentInventory {
            agent: agent.clone(),
            file_count: 0,
            latest_mtime: 0,
            sources: Vec::new(),
            files: Vec::new(),
        });
        inv.file_count += 1;
        inv.latest_mtime = inv.latest_mtime.max(mtime);
        if !inv.sources.contains(&origin) {
            inv.sources.push(origin.clone());
        }
        inv.files.push(ImportFileInfo {
            rel,
            size,
            mtime,
            origin,
        });
    }
    let mut out: Vec<AgentInventory> = agents.into_values().collect();
    out.sort_by(|a, b| b.latest_mtime.cmp(&a.latest_mtime));
    let _ = store;
    Ok(out)
}

// ── 历史回填：把 imports 中带日期的历史日志回填为正式 diary 条目 ──

#[derive(Debug, serde::Serialize)]
pub struct BackfillReport {
    pub scanned: u32,
    pub backfilled: u32,
    pub skipped_exists: u32,
    pub per_agent: Vec<(String, u32)>,
}

/// 从 imports/** 提取带 YYYY-MM-DD 日期的 .md 文件 → diary/<agent>-<date>.md。
/// agent 推断：源目录名去掉 __daily/__memory/__memery 后缀；泛化名（daily/memory）回退顶层目录。
/// 不覆盖任何已存在的 diary 文件；历史原文全量保留（截断 20KB）。
pub fn backfill_diary_from_imports(central: &Path) -> Result<BackfillReport> {
    let idir = imports_dir(central);
    if !idir.is_dir() {
        bail!("imports 目录不存在");
    }
    let ddir = diary_dir(central);
    std::fs::create_dir_all(&ddir)?;

    let mut report = BackfillReport {
        scanned: 0,
        backfilled: 0,
        skipped_exists: 0,
        per_agent: Vec::new(),
    };
    let mut per_agent_map: std::collections::BTreeMap<String, u32> = std::collections::BTreeMap::new();

    for entry in WalkDir::new(&idir)
        .max_depth(4)
        .into_iter()
        .filter_entry(|e| {
            let n = e.file_name().to_string_lossy();
            n != "MANIFEST.md" && n != ".import-meta.json" && n != "core"
        })
        .filter_map(|e| e.ok())
    {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let fname = p.file_name().unwrap_or_default().to_string_lossy().to_string();
        // 只回填"日期开头"的日志命名（2026-08-17.md）——事实文件（audit-2026-08-27.md）
        // 名中带日期但不是日记，混入会污染 diary
        if !fname.starts_with("20") || fname.get(4..5) != Some("-") {
            continue;
        }
        let Some(date) = find_date_in_filename(&fname) else {
            continue;
        };
        report.scanned += 1;

        // agent 推断：rel 第二段（源目录名）剥后缀；泛化名回退顶层
        let rel_full = p.strip_prefix(&idir).unwrap_or(p).to_string_lossy().replace('\\', "/");
        let mut parts = rel_full.splitn(3, '/');
        let top = parts.next().unwrap_or("unknown").to_string();
        let source_dir = parts.next().unwrap_or("").to_string();
        let stripped = source_dir
            .split("__")
            .next()
            .unwrap_or(&source_dir)
            .to_string();
        let generic = ["daily", "memory", "memery", "core", ""].contains(&stripped.as_str());
        let agent = if generic { top.clone() } else { stripped };

        let dest = ddir.join(format!("{agent}-{date}.md"));
        if dest.exists() {
            report.skipped_exists += 1;
            continue;
        }

        let mut content = std::fs::read_to_string(p).unwrap_or_default();
        if content.len() > 20 * 1024 {
            content = content.chars().take(20 * 1024).collect();
        }

        let diary = format!(
            "---\nagent: {agent}\ndate: {date}\nskills_used: []\nproposals_filed: []\n---\n\n{content}\n\n<!-- backfill from imports {rel_full} -->\n"
        );
        std::fs::write(&dest, diary)?;
        report.backfilled += 1;
        *per_agent_map.entry(agent).or_insert(0) += 1;
    }
    report.per_agent = per_agent_map.into_iter().collect();
    Ok(report)
}

/// 在文件名任意位置找 YYYY-MM-DD。
fn find_date_in_filename(fname: &str) -> Option<String> {
    let bytes = fname.as_bytes();
    if bytes.len() < 10 {
        return None;
    }
    for i in 0..=(bytes.len() - 10) {
        let Some(w) = fname.get(i..i + 10) else { continue };
        let b = w.as_bytes();
        if b[4] == b'-' && b[7] == b'-' && b.iter().all(|c| c.is_ascii_digit() || *c == b'-') {
            return Some(w.to_string());
        }
    }
    None
}

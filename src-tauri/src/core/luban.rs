//! 鲁班打磨（Synapse V0.3）——LLM 打磨技能 + 静态质量分棘轮 + 备份回滚
//!
//! 设计约束：LLM 可插拔（注入式 `dyn Fn(&str) -> Result<String>`，命令层接真实供应商，
//! 测试/示例接假 LLM）；棘轮只认静态质量分（可解释、免费）；写入前必备份。

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::Serialize;

use super::memory_store::memory_dir;
use super::skill_store::SkillStore;

// ── LLM 配置与客户端 ─────────────────────────────────────────────────────

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct LlmConfig {
    pub enabled: bool,
    pub base_url: String,
    #[serde(default)]
    pub api_key: String,
    pub model: String,
    #[serde(default = "default_temperature")]
    pub temperature: f64,
    #[serde(default = "default_timeout")]
    pub timeout_secs: u64,
    /// 推理模型（如 MiMo）会先花预算思考，需要宽裕的生成上限
    #[serde(default = "default_max_tokens")]
    pub max_tokens: u32,
}

fn default_max_tokens() -> u32 {
    8192
}

fn default_temperature() -> f64 {
    0.3
}
fn default_timeout() -> u64 {
    120
}

pub fn llm_config_path(central: &Path) -> PathBuf {
    memory_dir(central).join("_config/llm.json")
}

/// 读配置；不存在则生成模板并返回未配置错误引导。
pub fn load_llm_config(central: &Path) -> Result<LlmConfig> {
    let path = llm_config_path(central);
    if !path.exists() {
        let template = r#"{
  "enabled": false,
  "base_url": "https://api.example.com/v1/chat/completions",
  "api_key": "",
  "model": "gpt-4o-mini",
  "temperature": 0.3,
  "timeout_secs": 120
}
"#;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&path, template)?;
        bail!(
            "LLM 未配置：请编辑 {} 填入 base_url/api_key/model 并将 enabled 改为 true",
            path.display()
        );
    }
    let cfg: LlmConfig = serde_json::from_str(&std::fs::read_to_string(&path)?)
        .with_context(|| format!("parse {:?}", path))?;
    if !cfg.enabled || cfg.api_key.is_empty() {
        bail!(
            "LLM 未启用：请编辑 {} 将 enabled 改为 true 并填入 api_key",
            path.display()
        );
    }
    Ok(cfg)
}

/// OpenAI 兼容 /chat/completions 调用（临时错误重试 1 次）。
pub fn chat(cfg: &LlmConfig, system: &str, user: &str) -> Result<String> {
    let payload = serde_json::json!({
        "model": cfg.model,
        "temperature": cfg.temperature,
        "max_tokens": cfg.max_tokens,
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": user}
        ]
    });
    let send = || -> Result<String> {
        let agent = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(cfg.timeout_secs))
            .build()?;
        let resp = agent
            .post(&cfg.base_url)
            .bearer_auth(&cfg.api_key)
            .json(&payload)
            .send()
            .context("LLM 请求发送失败")?;
        let status = resp.status();
        let body: serde_json::Value = resp.json().context("LLM 响应非 JSON")?;
        if !status.is_success() {
            bail!("LLM HTTP {}: {}", status, body);
        }
        let msg = &body["choices"][0]["message"];
        let text = msg["content"]
            .as_str()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                // 推理模型：内容可能全在 reasoning_content 里
                msg["reasoning_content"].as_str().map(|s| s.to_string())
            })
            .context("LLM 响应缺少内容（content/reasoning_content 均空）")?;
        Ok(text)
    };
    match send() {
        Ok(t) => Ok(t),
        Err(first) => match send() {
            Ok(t) => Ok(t),
            Err(_) => Err(first),
        },
    }
}

// ── 静态质量分（0-100，棘轮标尺） ─────────────────────────────────────────

pub fn quality_score(content: &str) -> u32 {
    let mut score = 0u32;

    // frontmatter 完备（20）
    let fm_ok = content.starts_with("---")
        && content
            .lines()
            .skip(1)
            .take(15)
            .any(|l| l.trim_start().starts_with("name:"))
        && content.lines().take(15).any(|l| {
            let t = l.trim_start();
            t.starts_with("description:") && t.len() > "description:".len() + 3
        });
    if fm_ok {
        score += 20;
    }

    // description 质量（15）
    let desc = content
        .lines()
        .find(|l| l.trim_start().starts_with("description:"))
        .map(|l| l.trim_start()["description:".len()..].trim())
        .unwrap_or("");
    let desc_len = desc.chars().count();
    if (20..=1024).contains(&desc_len) {
        score += 8;
    }
    let keywordish = ["当", "如果", "触发", "用于", "支持", "、"]
        .iter()
        .filter(|k| desc.contains(**k))
        .count();
    if keywordish >= 2 || desc_len >= 60 {
        score += 7;
    }

    // 结构完备（25）
    let h2 = content.lines().filter(|l| l.starts_with("## ")).count();
    if h2 >= 3 {
        score += 15;
    } else if h2 >= 1 {
        score += 6;
    }
    let scene = ["场景", "何时", "使用", "触发", "适用"]
        .iter()
        .any(|k| content.to_lowercase().contains(k));
    if scene {
        score += 10;
    }

    // 示例充分（20）
    let code_blocks = content.matches("```").count() / 2;
    let list_items = content.lines().filter(|l| l.trim_start().starts_with("- ")).count();
    if code_blocks >= 1 {
        score += 12;
    }
    if list_items >= 2 {
        score += 8;
    }

    // 简洁度（10）
    let lines = content.lines().count();
    if lines <= 400 {
        score += 10;
    }

    // 链接/引用（10）：文内相对链接指向存在文件才给分（此处仅检查无死链格式）
    let has_md_links = content.contains("](");
    if !has_md_links {
        score += 10; // 无链接=无死链风险
    } else {
        score += 5; // 有链接无法本地校验时给保守分
    }

    score.min(100)
}

// ── 鲁班打磨管线 ─────────────────────────────────────────────────────────

/// 打磨提示词资产：`memory/_config/luban-prompt.md`（App 内置鲁班与 Agent 侧 SKILL 共用正本）。
/// 不存在时自动生成默认资产。
pub fn polish_system_prompt(central: &Path) -> String {
    let path = memory_dir(central).join("_config/luban-prompt.md");
    if !path.exists() {
        let default = "你是鲁班——技能打磨师。给定一个 Agent 技能的 SKILL.md，重写为更高质量的版本。

规则：
1. 保留并完善 YAML frontmatter（name/description 必填，description 20-1024 字符、含触发场景词）
2. 结构清晰（≥3 个 ## 小节，含使用场景/何时用）
3. 补充必要示例（代码块或列表）
4. 总长不超过 400 行
5. 只输出完整的新 SKILL.md 内容，不要解释、不要代码围栏包裹
";
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&path, default);
        return default.to_string();
    }
    std::fs::read_to_string(&path).unwrap_or_else(|_| {
        "你是鲁班——技能打磨师。重写给定的 SKILL.md 为更高质量版本，只输出完整新内容。".to_string()
    })
}

#[derive(Debug, serde::Serialize)]
pub struct PolishReport {
    pub skill: String,
    pub old_score: u32,
    pub new_score: u32,
    pub accepted: bool,
    pub backup: Option<String>,
    pub reason: String,
}

fn skill_md_path(central: &Path, skill_name: &str) -> PathBuf {
    central.join(skill_name).join("SKILL.md")
}

/// 打磨核心（LLM 可注入）。棘轮：新分 > 旧分才写入（备份轮换 5 份）。
pub fn polish_with(
    central: &Path,
    skill_name: &str,
    llm: &dyn Fn(&str) -> Result<String>,
) -> Result<PolishReport> {
    let path = skill_md_path(central, skill_name);
    if !path.exists() {
        bail!("技能不存在：{}", path.display());
    }
    let old_content = std::fs::read_to_string(&path)?;
    let old_score = quality_score(&old_content);

    let prompt = format!(
        "以下是技能 {} 的 SKILL.md，请打磨：\n\n{}",
        skill_name, old_content
    );
    let new_content = llm(&prompt)?;
    // 剥掉可能的代码围栏包裹
    let new_content = new_content.trim();
    let new_content = new_content
        .strip_prefix("```markdown")
        .or_else(|| new_content.strip_prefix("```md"))
        .or_else(|| new_content.strip_prefix("```"))
        .unwrap_or(new_content)
        .trim()
        .strip_suffix("```")
        .unwrap_or(new_content)
        .trim();
    let new_score = quality_score(new_content);

    if new_content.is_empty() {
        return Ok(PolishReport {
            skill: skill_name.into(),
            old_score,
            new_score,
            accepted: false,
            backup: None,
            reason: "LLM 返回空内容".into(),
        });
    }

    if new_score <= old_score {
        return Ok(PolishReport {
            skill: skill_name.into(),
            old_score,
            new_score,
            accepted: false,
            backup: None,
            reason: format!("未达棘轮阈值：new {new_score} ≤ old {old_score}"),
        });
    }

    // 备份轮换（保留 5 份）
    let bdir = memory_dir(central).join("_skill_backups");
    std::fs::create_dir_all(&bdir)?;
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let backup_name = format!("{skill_name}-{ts}.md");
    std::fs::copy(&path, bdir.join(&backup_name))?;
    // 轮换
    let mut backups: Vec<PathBuf> = std::fs::read_dir(&bdir)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .map(|n| n.to_string_lossy().starts_with(&format!("{skill_name}-")))
                .unwrap_or(false)
        })
        .collect();
    backups.sort_by_key(|p| {
        std::cmp::Reverse(
            p.metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0),
        )
    });
    for old in backups.iter().skip(5) {
        let _ = std::fs::remove_file(old);
    }

    std::fs::write(&path, new_content)?;
    audit_polish(central, skill_name, old_score, new_score, true)?;

    Ok(PolishReport {
        skill: skill_name.into(),
        old_score,
        new_score,
        accepted: true,
        backup: Some(backup_name),
        reason: "棘轮通过：已写入".into(),
    })
}

fn audit_polish(central: &Path, skill: &str, old_score: u32, new_score: u32, accepted: bool) -> Result<()> {
    use std::io::Write;
    let path = memory_dir(central).join("_logs/darwin-events.jsonl");
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let event = serde_json::json!({
        "event": "luban_polish",
        "skill": skill,
        "old_score": old_score,
        "new_score": new_score,
        "accepted": accepted,
        "at": std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
    });
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&path)?;
    writeln!(f, "{event}")?;
    Ok(())
}

/// 命令层便捷封装：读取 LLM 配置 → 真实调用 → 打磨。
pub fn polish_real(central: &Path, store: &SkillStore, skill_name: &str) -> Result<PolishReport> {
    let _ = store;
    let cfg = load_llm_config(central)?;
    let system = polish_system_prompt(central);
    let llm = |prompt: &str| -> Result<String> { chat(&cfg, &system, prompt) };
    polish_with(central, skill_name, &llm)
}

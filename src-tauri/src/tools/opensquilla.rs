/// OpenSquilla Skill Adapter Implementation
/// 
/// This module provides the OpenSquilla-specific skill management adapter
/// that integrates with the skills-hub tool adapter system.

use std::path::{Path, PathBuf};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::tool_adapters::{ToolId, ToolAdapter, adapter_by_key};

/// OpenSquilla-specific skill configuration
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OpenSquillaSkillConfig {
    /// Global skills directory (relative to user home)
    pub global_skills_dir: String,
    /// Project skills directory (relative to project root)
    pub project_skills_dir: String,
    /// Whether to sync skills automatically
    pub auto_sync: bool,
}

impl Default for OpenSquillaSkillConfig {
    fn default() -> Self {
        Self {
            global_skills_dir: ".opensquilla/skills".to_string(),
            project_skills_dir: ".agents/skills".to_string(),
            auto_sync: true,
        }
    }
}

/// OpenSquilla adapter implementation
pub struct OpenSquillaAdapter {
    pub base_adapter: ToolAdapter,
    pub config: OpenSquillaSkillConfig,
}

impl OpenSquillaAdapter {
    /// Create a new OpenSquilla adapter instance
    pub fn new() -> Self {
        let base_adapter = adapter_by_key("opensquilla")
            .expect("OpenSquilla adapter should be registered");
        
        Self {
            base_adapter,
            config: OpenSquillaSkillConfig::default(),
        }
    }
    
    /// Get the global skills directory path
    pub fn global_skills_dir(&self) -> Result<PathBuf> {
        let home = dirs::home_dir()
            .context("Failed to resolve home directory")?;
        Ok(home.join(&self.config.global_skills_dir))
    }
    
    /// Get the project skills directory path
    pub fn project_skills_dir(&self, project_root: &Path) -> Result<PathBuf> {
        Ok(project_root.join(&self.config.project_skills_dir))
    }
    
    /// Check if OpenSquilla is installed
    pub fn is_installed(&self) -> Result<bool> {
        let detect_path = self.base_adapter.relative_detect_dir;
        let home = dirs::home_dir()
            .context("Failed to resolve home directory")?;
        Ok(home.join(detect_path).exists())
    }
    
    /// Scan skills in the global directory
    pub fn scan_global_skills(&self) -> Result<Vec<crate::tool_adapters::DetectedSkill>> {
        let skills_dir = self.global_skills_dir()?;
        if !skills_dir.exists() {
            return Ok(Vec::new());
        }
        
        crate::tool_adapters::scan_tool_dir(&self.base_adapter, &skills_dir)
    }
    
    /// Scan skills in the project directory
    pub fn scan_project_skills(&self, project_root: &Path) -> Result<Vec<crate::tool_adapters::DetectedSkill>> {
        let skills_dir = self.project_skills_dir(project_root)?;
        if !skills_dir.exists() {
            return Ok(Vec::new());
        }
        
        crate::tool_adapters::scan_tool_dir(&self.base_adapter, &skills_dir)
    }
    
    /// Install a skill to the global directory
    pub fn install_skill(&self, skill_name: &str, source_path: &Path) -> Result<PathBuf> {
        let skills_dir = self.global_skills_dir()?;
        let target_dir = skills_dir.join(skill_name);
        
        // Create target directory if it doesn't exist
        std::fs::create_dir_all(&target_dir)
            .with_context(|| format!("Failed to create skills directory: {:?}", target_dir))?;
        
        // Copy skill files
        copy_directory(source_path, &target_dir)?;
        
        Ok(target_dir)
    }
    
    /// Install a skill to the project directory
    pub fn install_project_skill(&self, project_root: &Path, skill_name: &str, source_path: &Path) -> Result<PathBuf> {
        let skills_dir = self.project_skills_dir(project_root)?;
        let target_dir = skills_dir.join(skill_name);
        
        // Create target directory if it doesn't exist
        std::fs::create_dir_all(&target_dir)
            .with_context(|| format!("Failed to create project skills directory: {:?}", target_dir))?;
        
        // Copy skill files
        copy_directory(source_path, &target_dir)?;
        
        Ok(target_dir)
    }
    
    /// Uninstall a skill from the global directory
    pub fn uninstall_skill(&self, skill_name: &str) -> Result<()> {
        let skills_dir = self.global_skills_dir()?;
        let target_dir = skills_dir.join(skill_name);
        
        if target_dir.exists() {
            std::fs::remove_dir_all(&target_dir)
                .with_context(|| format!("Failed to uninstall skill: {}", skill_name))?;
        }
        
        Ok(())
    }
    
    /// Uninstall a skill from the project directory
    pub fn uninstall_project_skill(&self, project_root: &Path, skill_name: &str) -> Result<()> {
        let skills_dir = self.project_skills_dir(project_root)?;
        let target_dir = skills_dir.join(skill_name);
        
        if target_dir.exists() {
            std::fs::remove_dir_all(&target_dir)
                .with_context(|| format!("Failed to uninstall project skill: {}", skill_name))?;
        }
        
        Ok(())
    }
}

/// Helper function to copy directory contents
fn copy_directory(src: &Path, dst: &Path) -> Result<()> {
    if !src.exists() {
        anyhow::bail!("Source directory does not exist: {:?}", src);
    }
    
    std::fs::create_dir_all(dst)
        .with_context(|| format!("Failed to create destination directory: {:?}", dst))?;
    
    for entry in std::fs::read_dir(src)
        .with_context(|| format!("Failed to read source directory: {:?}", src))?
    {
        let entry = entry?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        
        if src_path.is_dir() {
            copy_directory(&src_path, &dst_path)?;
        } else {
            std::fs::copy(&src_path, &dst_path)
                .with_context(|| format!("Failed to copy file: {:?}", src_path))?;
        }
    }
    
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    
    #[test]
    fn test_opensquilla_adapter_creation() {
        let adapter = OpenSquillaAdapter::new();
        assert_eq!(adapter.base_adapter.id, ToolId::OpenSquilla);
    }
    
    #[test]
    fn test_default_config() {
        let config = OpenSquillaSkillConfig::default();
        assert_eq!(config.global_skills_dir, ".opensquilla/skills");
        assert_eq!(config.project_skills_dir, ".agents/skills");
        assert!(config.auto_sync);
    }
}

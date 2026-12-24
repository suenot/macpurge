//! Configuration module for macpurge
//!
//! Handles loading and saving configuration from ~/.macpurge/config.toml

use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Main configuration structure
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Config {
    /// Directories containing projects to scan
    #[serde(default)]
    pub project_dirs: Vec<PathBuf>,

    /// Directory where archived projects are stored (external disk, cloud folder, etc.)
    #[serde(default)]
    pub archive_dir: Option<PathBuf>,

    /// Scan settings
    #[serde(default)]
    pub scan: ScanConfig,

    /// Cleanup settings
    #[serde(default)]
    pub cleanup: CleanupConfig,

    /// Schedule settings for automated cleanup
    #[serde(default)]
    pub schedule: Option<ScheduleConfig>,

    /// Archive settings
    #[serde(default)]
    pub archive: ArchiveConfig,

    /// Folders that must never be scanned by any feature (global ignore list).
    #[serde(default)]
    pub excluded_dirs: Vec<PathBuf>,

    /// Whether the first-launch permissions onboarding has been completed.
    #[serde(default)]
    pub onboarding_completed: bool,
}

/// Scan-related configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanConfig {
    /// Maximum depth for directory scanning
    #[serde(default = "default_max_depth")]
    pub max_depth: usize,

    /// Include hidden directories
    #[serde(default)]
    pub include_hidden: bool,

    /// Minimum size in bytes to report
    #[serde(default)]
    pub min_size_bytes: Option<u64>,
}

impl Default for ScanConfig {
    fn default() -> Self {
        Self {
            max_depth: default_max_depth(),
            include_hidden: false,
            min_size_bytes: None,
        }
    }
}

fn default_max_depth() -> usize {
    10
}

/// Cleanup-related configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanupConfig {
    /// Require confirmation before deletion
    #[serde(default = "default_true")]
    pub confirm_before_delete: bool,

    /// Move to trash instead of permanent delete
    #[serde(default = "default_true")]
    pub use_trash: bool,

    /// Scheduled cleanup spares dev artifacts modified in the last N days (30 when unset)
    #[serde(default)]
    pub older_than_days: Option<u32>,
}

impl Default for CleanupConfig {
    fn default() -> Self {
        Self {
            confirm_before_delete: true,
            use_trash: true,
            older_than_days: None,
        }
    }
}

fn default_true() -> bool {
    true
}

/// Archive-related configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchiveConfig {
    /// Number of projects to scan sizes for concurrently
    #[serde(default = "default_scan_batch_size")]
    pub scan_batch_size: usize,

    /// Leave dev artifacts (node_modules, target, venv, etc.) out of the archive
    #[serde(default = "default_true")]
    pub clean_artifacts_before_archive: bool,
}

impl Default for ArchiveConfig {
    fn default() -> Self {
        Self {
            scan_batch_size: default_scan_batch_size(),
            clean_artifacts_before_archive: true,
        }
    }
}

fn default_scan_batch_size() -> usize {
    3
}

/// Schedule configuration for automated cleanup
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduleConfig {
    /// Whether scheduled cleanup is enabled
    pub enabled: bool,

    /// Cron expression for schedule
    pub cron: String,

    /// Tasks to run on schedule
    #[serde(default)]
    pub tasks: ScheduleTasks,
}

/// Tasks to run on schedule
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ScheduleTasks {
    /// Clean dev artifacts
    #[serde(default)]
    pub clean_dev: bool,

    /// Clean package manager caches
    #[serde(default)]
    pub clean_packages: bool,

    /// Clean Docker resources
    #[serde(default)]
    pub clean_docker: bool,

    /// Clean log files (~/Library/Logs)
    #[serde(default)]
    pub clean_system: bool,

    /// Clean browser caches
    #[serde(default)]
    pub clean_browsers: bool,

    /// Empty trash
    #[serde(default)]
    pub empty_trash: bool,
}

impl ScheduleTasks {
    /// What a new schedule starts with: only what the tools download or build again.
    pub fn recommended() -> Self {
        Self { clean_dev: true, clean_packages: true, ..Default::default() }
    }
}

/// Get the path to the config directory (~/.macpurge/)
pub fn get_config_dir() -> Result<PathBuf> {
    let home = dirs::home_dir().context("Could not find home directory")?;
    Ok(home.join(".macpurge"))
}

/// Get the path to the config file (~/.macpurge/config.toml)
pub fn get_config_path() -> Result<PathBuf> {
    Ok(get_config_dir()?.join("config.toml"))
}

/// Get the path to the schedule log file
pub fn get_schedule_log_path() -> Result<PathBuf> {
    Ok(get_config_dir()?.join("schedule.log"))
}

/// Load configuration from ~/.macpurge/config.toml
/// Returns default config if file doesn't exist
///
/// A file that cannot be read is an error, never the defaults: they would drop the
/// excluded folders, and the next save would overwrite the file.
pub fn load_config() -> Result<Config> {
    load_from(&get_config_path()?)
}

fn load_from(path: &Path) -> Result<Config> {
    if !path.exists() {
        return Ok(Config::default());
    }

    let content = std::fs::read_to_string(path)
        .with_context(|| format!("Failed to read config file: {}", path.display()))?;

    toml::from_str(&content).map_err(|e| {
        let line = e.span().map_or(1, |s| content[..s.start].matches('\n').count() + 1);
        anyhow!("The config file {} has an error in line {line}: {}", path.display(), e.message())
    })
}

/// Save configuration to ~/.macpurge/config.toml
pub fn save_config(config: &Config) -> Result<()> {
    save_to(&get_config_path()?, config)
}

/// Written next to the file and renamed, so an interrupted save leaves the old one.
fn save_to(path: &Path, config: &Config) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)
            .with_context(|| format!("Failed to create config directory: {}", dir.display()))?;
    }

    let content = toml::to_string_pretty(config)
        .context("Failed to serialize config")?;

    // The config may be a link into a dotfiles folder: replace the file, not the link.
    let target = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let draft = target.with_extension("toml.tmp");
    std::fs::write(&draft, content)
        .and_then(|()| std::fs::rename(&draft, &target))
        .with_context(|| format!("Failed to write config file: {}", target.display()))
}

/// Initialize config with default values and save to disk
pub fn init_config() -> Result<Config> {
    let config = Config::default();
    save_config(&config)?;
    Ok(config)
}

/// Expand tilde in paths to full home directory path
pub fn expand_path(path: &Path) -> PathBuf {
    match (path.strip_prefix("~"), dirs::home_dir()) {
        (Ok(rest), Some(home)) => home.join(rest),
        _ => path.to_path_buf(),
    }
}

/// Get expanded project directories from config
pub fn get_project_dirs(config: &Config) -> Vec<PathBuf> {
    config.project_dirs.iter().map(|d| expand_path(d)).collect()
}

/// Get the expanded global exclude list (folders that must never be scanned).
pub fn get_excluded_dirs(config: &Config) -> Vec<PathBuf> {
    config.excluded_dirs.iter().map(|d| expand_path(d)).collect()
}

/// Returns true if `path` is equal to, or nested inside, any excluded directory.
/// `excluded` must already be expanded (see [`get_excluded_dirs`]).
pub fn is_path_excluded(path: &std::path::Path, excluded: &[PathBuf]) -> bool {
    excluded.iter().any(|ex| path == ex.as_path() || path.starts_with(ex))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_config() {
        let config = Config::default();
        assert!(config.project_dirs.is_empty());
        assert!(config.cleanup.confirm_before_delete);
        assert!(config.cleanup.use_trash);
    }

    #[test]
    fn test_expand_path() {
        let path = PathBuf::from("~/projects");
        let expanded = expand_path(&path);
        assert!(!expanded.to_str().unwrap().starts_with("~/"));
    }

    #[test]
    fn test_serialize_deserialize() {
        let config = Config {
            project_dirs: vec![PathBuf::from("~/projects"), PathBuf::from("~/work")],
            ..Default::default()
        };

        let toml_str = toml::to_string(&config).unwrap();
        let parsed: Config = toml::from_str(&toml_str).unwrap();

        assert_eq!(config.project_dirs, parsed.project_dirs);
    }

    #[test]
    fn a_broken_file_is_an_error_with_the_line() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "project_dirs = []\nexcluded_dirs = oops\n").unwrap();
        let error = load_from(&path).unwrap_err().to_string();
        assert!(error.contains("has an error in line 2"), "{error}");

        assert!(load_from(&dir.path().join("missing.toml")).unwrap().project_dirs.is_empty());
    }

    #[test]
    fn saving_keeps_a_linked_config_linked() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("dotfiles.toml");
        let link = dir.path().join("home/config.toml");
        std::fs::write(&real, "").unwrap();
        std::fs::create_dir(dir.path().join("home")).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();

        let config = Config { excluded_dirs: vec![PathBuf::from("~/big")], ..Default::default() };
        save_to(&link, &config).unwrap();

        assert!(link.is_symlink());
        assert_eq!(load_from(&real).unwrap().excluded_dirs, config.excluded_dirs);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2, "no draft is left behind");
    }
}

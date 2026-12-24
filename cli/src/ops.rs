//! Shared high-level operations used by both the CLI subcommands and the TUI.
//!
//! Everything here is UI-agnostic: no printing, no prompts. Deletes are always
//! validated through [`validate_delete_target`] and go to the Trash unless the
//! user's config says otherwise.

use crate::archive::{self, ArchivedProjectEntry};
use crate::clean::{remove_path, CleanResult};
use crate::config::{expand_path, get_excluded_dirs, get_project_dirs, load_config, save_config};
use crate::scanner::{
    build_usage_tree, system_items, AiToolType, CachePath, DevToolType, DirectoryScanner, FileType,
    PackageScanner, PkgManagerType, ScanOptions, ScanResult, ScannedEntry, SystemCacheType,
    UsageNode, UsageScanOptions,
};
use crate::utils::{home_dir_checked, validate_delete_target};
use anyhow::{anyhow, bail, Result};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

/// Whether deletes should go to the Trash (from config, default true).
pub fn use_trash() -> bool {
    load_config().map(|c| c.cleanup.use_trash).unwrap_or(true)
}

/// Whether `path` is already in the Trash and can only be deleted for good.
fn is_in_trash(path: &Path) -> bool {
    home_dir_checked().is_some_and(|h| path.starts_with(h.join(".Trash")))
}

/// Whether everything in `paths` can be restored from the Trash after `clean_paths`.
pub fn all_go_to_trash(paths: &[PathBuf]) -> bool {
    use_trash() && !paths.iter().any(|p| is_in_trash(p))
}

/// Delete (or preview deleting) a list of paths. Each path is validated against
/// the protected-target rules first; failures are collected, not fatal.
pub fn clean_paths(paths: &[PathBuf], dry_run: bool) -> CleanResult {
    let mut res = CleanResult::new();
    let use_trash = use_trash();
    for p in paths {
        if !p.exists() && std::fs::symlink_metadata(p).is_err() {
            res.errors.push(format!("{}: does not exist", p.display()));
            continue;
        }
        if let Err(e) = validate_delete_target(p) {
            res.errors.push(format!("{}: {}", p.display(), e));
            continue;
        }
        match remove_path(p, dry_run, use_trash && !is_in_trash(p)) {
            Ok(bytes) => {
                res.items_removed += 1;
                res.bytes_freed += bytes;
                res.removed_paths.push(p.clone());
            }
            Err(e) => res.errors.push(format!("{}: {}", p.display(), e)),
        }
    }
    res
}

/// Clean one system category. `min_age_days` applies to old downloads only.
pub fn clean_system(kind: SystemCacheType, dry_run: bool, min_age_days: Option<u64>) -> Result<CleanResult> {
    let paths: Vec<PathBuf> = system_items(kind, min_age_days)?.into_iter().map(|(p, _)| p).collect();
    Ok(clean_paths(&paths, dry_run))
}

// ---------- dev artifacts ----------

const SECONDS_PER_DAY: u64 = 86_400;

/// A group of dev artifacts that can be cleaned on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DevKind {
    NodeModules,
    PythonVenv,
    RustTarget,
}

impl DevKind {
    fn matches(self, file_type: &FileType) -> bool {
        match self {
            Self::NodeModules => matches!(file_type, FileType::NodeModules),
            Self::PythonVenv => matches!(file_type, FileType::PythonVenv | FileType::PythonCache),
            Self::RustTarget => matches!(file_type, FileType::RustTarget),
        }
    }
}

/// Which dev artifacts to report. The default reports all of them.
#[derive(Debug, Clone, Copy, Default)]
pub struct DevFilter {
    pub kind: Option<DevKind>,
    pub min_age_days: Option<u64>,
    /// Falls back to `scan.min_size_bytes` from the config.
    pub min_size: Option<u64>,
}

/// Find dev artifacts under `root` with the scan settings from the config.
pub fn scan_dev(root: &Path, filter: &DevFilter) -> Result<ScanResult> {
    if !root.is_dir() {
        bail!("Not a directory: {}", root.display());
    }
    let cfg = load_config()?;
    let found = DirectoryScanner::new(ScanOptions {
        dev_mode: true,
        include_hidden: cfg.scan.include_hidden,
        max_depth: Some(cfg.scan.max_depth),
        min_size: filter.min_size.or(cfg.scan.min_size_bytes),
        show_progress: false,
        excluded: get_excluded_dirs(&cfg),
    })
    .scan(root)?;
    let entries = found
        .entries
        .into_iter()
        .filter(|e| filter.kind.is_none_or(|k| k.matches(&e.file_type)))
        .filter(|e| is_old_enough(e, filter.min_age_days))
        .collect();
    Ok(ScanResult::new(found.root_path, entries, found.scan_duration_ms))
}

/// Whether an artifact passes the age filter: with a filter set, it must have been
/// modified at least `min_age_days` ago. An entry without a readable modification
/// time is kept, because its age cannot be checked.
fn is_old_enough(entry: &ScannedEntry, min_age_days: Option<u64>) -> bool {
    let Some(days) = min_age_days else { return true };
    let now_secs = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let cutoff = now_secs.saturating_sub(days.saturating_mul(SECONDS_PER_DAY));
    entry.last_modified.is_some_and(|modified| (modified.max(0) as u64) <= cutoff)
}

/// The configured project directories that exist. An error when there is none.
pub fn project_dirs() -> Result<Vec<PathBuf>> {
    let dirs = get_project_dirs(&load_config()?);
    if dirs.is_empty() {
        bail!("No project directories configured. Add one in Settings of the app or run: macpurge config --add-dir ~/projects");
    }
    let existing: Vec<PathBuf> = dirs.into_iter().filter(|d| d.is_dir()).collect();
    if existing.is_empty() {
        bail!("None of the configured project directories exists. Check them in Settings of the app or run: macpurge config --show");
    }
    Ok(existing)
}

/// Package manager caches that are safe to clean and not empty.
pub fn package_caches(manager: Option<PkgManagerType>) -> Result<Vec<CachePath>> {
    let scanner = PackageScanner::new();
    let managers = match manager {
        Some(m) => vec![scanner.scan_manager(m)?],
        None => scanner.scan_all()?.managers,
    };
    Ok(managers
        .into_iter()
        .flat_map(|m| m.cache_paths)
        .filter(|c| c.safe_to_clean && c.size_bytes > 0)
        .collect())
}

// ---------- name parsing ----------

pub fn parse_ai_tool(s: &str) -> Result<AiToolType> {
    Ok(match s.to_lowercase().as_str() {
        "ollama" => AiToolType::Ollama,
        "lmstudio" | "lm_studio" | "lm-studio" => AiToolType::LmStudio,
        "huggingface" | "hf" => AiToolType::HuggingFace,
        "comfyui" | "comfy" => AiToolType::ComfyUi,
        _ => bail!("Unknown AI tool: {s} (ollama, lmstudio, huggingface, comfyui)"),
    })
}

pub fn parse_devtool(s: &str) -> Result<DevToolType> {
    Ok(match s.to_lowercase().as_str() {
        "xcode" => DevToolType::Xcode,
        "android" | "android_studio" => DevToolType::AndroidStudio,
        "docker" => DevToolType::Docker,
        "vm" | "vms" | "virtual_machines" => DevToolType::VirtualMachines,
        _ => bail!("Unknown dev tool: {s} (xcode, android, docker, vm)"),
    })
}

pub fn parse_system_category(s: &str) -> Result<SystemCacheType> {
    Ok(match s.to_lowercase().replace('-', "_").as_str() {
        "user_cache" => SystemCacheType::UserCache,
        "browser_cache" => SystemCacheType::BrowserCache,
        "system_logs" | "logs" => SystemCacheType::SystemLogs,
        "ios_backups" => SystemCacheType::IOSBackups,
        "trash" => SystemCacheType::Trash,
        "downloads_old" | "downloads" => SystemCacheType::DownloadsOld,
        "mail_caches" | "mail" => SystemCacheType::MailCaches,
        _ => bail!(
            "Unknown system category: {s} (user_cache, browser_cache, system_logs, ios_backups, trash, downloads_old, mail_caches)"
        ),
    })
}

pub fn parse_pkg_manager(s: &str) -> Result<PkgManagerType> {
    PkgManagerType::all()
        .into_iter()
        .find(|m| m.name().eq_ignore_ascii_case(s))
        .ok_or_else(|| {
            let known: Vec<_> = PkgManagerType::all().iter().map(|m| m.name()).collect();
            anyhow!("Unknown package manager: {s} ({})", known.join(", "))
        })
}

// ---------- disk usage ----------

/// Walk `root` into a size tree (blocking). Honors the global exclude list.
pub fn scan_usage(root: &Path, on_disk: bool, cancel: &AtomicBool) -> Result<UsageNode> {
    if !root.exists() {
        bail!("Path does not exist: {}", root.display());
    }
    let excluded = get_excluded_dirs(&load_config()?);
    let opts = UsageScanOptions { on_disk, excluded, ..Default::default() };
    build_usage_tree(root, &opts, cancel, &mut |_| {})
}

// ---------- projects: archive / restore ----------

/// The configured archive directory. An error when it is not set or missing.
pub fn archive_dir() -> Result<PathBuf> {
    let cfg = load_config()?;
    let dir = cfg
        .archive_dir
        .as_ref()
        .map(|p| expand_path(p))
        .ok_or_else(|| anyhow!("Archive directory not configured (macpurge config --archive-dir PATH)"))?;
    if !dir.exists() {
        bail!("Archive directory not found: {}", dir.display());
    }
    Ok(dir)
}

/// Archive a project into the configured archive directory. See [`archive`].
pub fn archive_project(source: &Path) -> Result<ArchivedProjectEntry> {
    let skip_artifacts = load_config()?.archive.clean_artifacts_before_archive;
    archive::archive_project(&archive_dir()?, source, skip_artifacts, &|_, _, _| {})
}

pub fn list_archives() -> Result<Vec<ArchivedProjectEntry>> {
    Ok(archive::load_manifest(&archive_dir()?)?.entries)
}

/// Restore an archived project to its original location. `name` is the archive
/// file name or the project name.
pub fn restore_archive(name: &str) -> Result<PathBuf> {
    let dir = archive_dir()?;
    let entries = archive::load_manifest(&dir)?.entries;
    archive::restore_project(&dir, &find_archive(&entries, name)?.archived_path, &|_, _, _| {})
}

/// A file name is unique, a project name is not: with several archives of the
/// same name the user has to pick one.
fn find_archive<'a>(entries: &'a [ArchivedProjectEntry], name: &str) -> Result<&'a ArchivedProjectEntry> {
    let file_name = |e: &ArchivedProjectEntry| {
        e.archived_path.file_name().unwrap_or_default().to_string_lossy().to_string()
    };
    if let Some(entry) = entries.iter().find(|e| file_name(e) == name) {
        return Ok(entry);
    }
    let matches: Vec<_> = entries.iter().filter(|e| e.name == name).collect();
    match matches[..] {
        [] => bail!("No archived project named '{name}'"),
        [entry] => Ok(entry),
        _ => {
            let files: Vec<_> = matches.iter().map(|e| file_name(e)).collect();
            bail!("Several archives are named '{name}'. Use the file name: {}", files.join(", "))
        }
    }
}

// ---------- config helpers ----------

pub fn set_archive_dir(path: Option<PathBuf>) -> Result<()> {
    let mut cfg = load_config()?;
    cfg.archive_dir = path;
    save_config(&cfg)
}

/// Add (`add = true`) or remove an excluded directory. Returns whether the list changed.
pub fn update_excluded_dir(path: &Path, add: bool) -> Result<bool> {
    let mut cfg = load_config()?;
    let before = cfg.excluded_dirs.len();
    if add {
        if !cfg.excluded_dirs.iter().any(|p| p == path) {
            cfg.excluded_dirs.push(path.to_path_buf());
        }
    } else {
        cfg.excluded_dirs.retain(|p| p != path);
    }
    let changed = cfg.excluded_dirs.len() != before;
    save_config(&cfg)?;
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_is_found_by_file_name_or_unique_project_name() {
        let entry = |name: &str, file: &str| ArchivedProjectEntry {
            name: name.into(),
            original_path: PathBuf::from("/code").join(name),
            archived_path: PathBuf::from("/archive").join(file),
            archived_at: 0,
            size_bytes: 0,
            project_type: crate::scanner::ProjectType::Unknown,
            archive_format: Some("zip".into()),
        };
        let list = [entry("app", "app.zip"), entry("app", "app_2.zip"), entry("web", "web.zip")];
        let file = |name: &str| find_archive(&list, name).map(|e| e.archived_path.clone());
        assert_eq!(file("web").unwrap(), Path::new("/archive/web.zip"));
        assert_eq!(file("app_2.zip").unwrap(), Path::new("/archive/app_2.zip"));
        assert!(file("app").unwrap_err().to_string().contains("app.zip, app_2.zip"));
        assert!(file("none").is_err());
    }

    #[test]
    fn parses_names() {
        assert!(matches!(parse_ai_tool("HF").unwrap(), AiToolType::HuggingFace));
        assert!(matches!(parse_devtool("vms").unwrap(), DevToolType::VirtualMachines));
        assert!(matches!(parse_system_category("downloads").unwrap(), SystemCacheType::DownloadsOld));
        assert!(matches!(parse_system_category("browser-cache").unwrap(), SystemCacheType::BrowserCache));
        assert!(parse_ai_tool("nope").is_err());
        assert!(parse_pkg_manager("npm").is_ok());
        assert!(parse_pkg_manager("zzz").is_err());
    }

    #[test]
    fn dry_run_keeps_files_and_reports_missing() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("junk.bin");
        std::fs::write(&f, vec![0u8; 4096]).unwrap();
        let missing = dir.path().join("nope");
        let r = clean_paths(&[f.clone(), missing], true);
        assert_eq!(r.items_removed, 1);
        assert_eq!(r.bytes_freed, 4096);
        assert_eq!(r.errors.len(), 1);
        assert!(f.exists());
    }

    #[test]
    fn dry_run_reports_protected_paths() {
        let r = clean_paths(&[PathBuf::from("/usr")], true);
        assert_eq!((r.items_removed, r.errors.len()), (0, 1));
    }

    #[test]
    fn items_in_the_trash_are_deleted_for_good() {
        let home = home_dir_checked().unwrap();
        let trashed = home.join(".Trash/old.zip");
        let download = home.join("Downloads/old.zip");
        assert_eq!(all_go_to_trash(std::slice::from_ref(&download)), use_trash());
        assert!(!all_go_to_trash(&[download, trashed]));
    }

    fn entry_modified_secs_ago(secs_ago: u64) -> ScannedEntry {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs();
        ScannedEntry {
            path: PathBuf::from("/tmp/some-project/node_modules"),
            file_type: FileType::NodeModules,
            size_bytes: 1024,
            file_count: 1,
            last_modified: Some((now - secs_ago) as i64),
        }
    }

    #[test]
    fn age_filter_spares_recent_and_undated_artifacts() {
        let recent = entry_modified_secs_ago(60);
        assert!(is_old_enough(&recent, None));
        assert!(!is_old_enough(&recent, Some(30)));
        assert!(!is_old_enough(&recent, Some(u64::MAX)));
        assert!(is_old_enough(&entry_modified_secs_ago(60 * SECONDS_PER_DAY), Some(30)));

        let undated = ScannedEntry { last_modified: None, ..recent };
        assert!(!is_old_enough(&undated, Some(30)));
        assert!(is_old_enough(&undated, None));
    }

    #[test]
    fn scan_dev_filters_by_kind_and_age() {
        let dir = tempfile::tempdir().unwrap();
        for (project, marker, artifact) in
            [("web", "package.json", "node_modules"), ("cli", "Cargo.toml", "target")]
        {
            let artifact = dir.path().join(project).join(artifact);
            std::fs::create_dir_all(&artifact).unwrap();
            std::fs::write(dir.path().join(project).join(marker), "").unwrap();
            std::fs::write(artifact.join("x"), [0u8; 10]).unwrap();
        }
        let count = |filter: DevFilter| scan_dev(dir.path(), &filter).unwrap().entries.len();
        assert_eq!(count(DevFilter::default()), 2);
        assert_eq!(count(DevFilter { kind: Some(DevKind::RustTarget), ..Default::default() }), 1);
        assert_eq!(count(DevFilter { min_age_days: Some(30), ..Default::default() }), 0);
        assert!(scan_dev(&dir.path().join("missing"), &DevFilter::default()).is_err());
    }

    #[test]
    fn scan_usage_sizes_tree() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("a")).unwrap();
        std::fs::write(dir.path().join("a/x"), vec![1u8; 10_000]).unwrap();
        std::fs::write(dir.path().join("y"), vec![1u8; 100]).unwrap();
        let t = scan_usage(dir.path(), false, &AtomicBool::new(false)).unwrap();
        assert_eq!(t.size_bytes, 10_100);
        assert_eq!(t.children[0].name, "a");
    }
}

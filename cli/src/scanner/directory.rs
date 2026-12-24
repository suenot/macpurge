use anyhow::Result;
use indicatif::{ProgressBar, ProgressStyle};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use walkdir::{DirEntry, WalkDir};

use super::file_types::FileType;

/// Represents a scanned directory entry
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScannedEntry {
    pub path: PathBuf,
    pub file_type: FileType,
    pub size_bytes: u64,
    pub file_count: u64,
    /// When the artifact or the project around it last changed (unix seconds).
    /// The date of the folder alone says little: a build writes deep inside
    /// `target`, and `node_modules` of a project in daily use may be a year old.
    pub last_modified: Option<i64>,
}

impl ScannedEntry {
    pub fn size_human(&self) -> String {
        crate::utils::format_size(self.size_bytes)
    }
}

/// Result of a directory scan
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanResult {
    pub root_path: PathBuf,
    pub entries: Vec<ScannedEntry>,
    pub total_size: u64,
    pub total_files: u64,
    pub scan_duration_ms: u64,
    pub by_type: HashMap<String, Vec<ScannedEntry>>,
}

impl ScanResult {
    /// Build a result with totals and the per-type index computed from `entries`.
    pub fn new(root_path: PathBuf, entries: Vec<ScannedEntry>, scan_duration_ms: u64) -> Self {
        let mut by_type: HashMap<String, Vec<ScannedEntry>> = HashMap::new();
        for entry in &entries {
            by_type.entry(entry.file_type.display_name().to_string()).or_default().push(entry.clone());
        }
        Self {
            root_path,
            total_size: entries.iter().map(|e| e.size_bytes).sum(),
            total_files: entries.iter().map(|e| e.file_count).sum(),
            entries,
            scan_duration_ms,
            by_type,
        }
    }

    pub fn total_size_human(&self) -> String {
        crate::utils::format_size(self.total_size)
    }

    /// Get entries sorted by size (largest first)
    pub fn sorted_by_size(&self) -> Vec<&ScannedEntry> {
        let mut entries: Vec<&ScannedEntry> = self.entries.iter().collect();
        entries.sort_by_key(|e| std::cmp::Reverse(e.size_bytes));
        entries
    }

    /// Get top N entries by size
    pub fn top_n(&self, n: usize) -> Vec<&ScannedEntry> {
        self.sorted_by_size().into_iter().take(n).collect()
    }
}

/// Options for scanning
#[derive(Debug, Clone, Default)]
pub struct ScanOptions {
    pub dev_mode: bool,
    pub include_hidden: bool,
    pub max_depth: Option<usize>,
    pub min_size: Option<u64>,
    pub show_progress: bool,
    /// Globally-excluded directories (already expanded). Any entry equal to or
    /// nested under one of these is pruned from the walk and never reported.
    /// Empty by default.
    pub excluded: Vec<PathBuf>,
}

/// Scanner for directories
pub struct DirectoryScanner {
    options: ScanOptions,
}

impl DirectoryScanner {
    pub fn new(options: ScanOptions) -> Self {
        Self { options }
    }

    /// Scan a directory for dev artifacts
    pub fn scan(&self, root: &Path) -> Result<ScanResult> {
        let start = std::time::Instant::now();

        let progress = if self.options.show_progress {
            let pb = ProgressBar::new_spinner();
            pb.set_style(
                ProgressStyle::default_spinner()
                    .template("{spinner:.green} [{elapsed_precise}] {msg}")
                    .unwrap(),
            );
            pb.set_message("Scanning...");
            Some(pb)
        } else {
            None
        };

        let mut found: Vec<(PathBuf, FileType)> = Vec::new();
        let mut scanned_count = 0u64;
        let mut walker = self.walk(root).into_iter().filter_entry(|e| self.is_walked(e));
        while let Some(entry) = walker.next() {
            let Ok(entry) = entry else { continue };
            if let Some(pb) = &progress {
                scanned_count += 1;
                if scanned_count.is_multiple_of(100) {
                    pb.set_message(format!("Scanned {} items...", scanned_count));
                }
            }
            if !entry.file_type().is_dir() {
                continue;
            }
            if let Some(file_type) = FileType::detect_artifact(entry.path()) {
                walker.skip_current_dir();
                found.push((entry.into_path(), file_type));
            }
        }

        let changes = self.project_changes(root, &found);
        let entries = found
            .into_iter()
            .filter(|(_, file_type)| self.options.dev_mode || is_common_artifact(file_type))
            .filter_map(|(path, file_type)| {
                let stats = dir_stats(&path);
                if self.options.min_size.is_some_and(|min| stats.size < min) {
                    return None;
                }
                let project_change = changes.get(&project_of(&path, root)).copied();
                Some(ScannedEntry {
                    path,
                    file_type,
                    size_bytes: stats.size,
                    file_count: stats.files,
                    last_modified: stats.last_modified.max(project_change),
                })
            })
            .collect();

        if let Some(pb) = progress {
            pb.finish_with_message("Scan complete");
        }

        Ok(ScanResult::new(root.to_path_buf(), entries, start.elapsed().as_millis() as u64))
    }

    fn walk(&self, root: &Path) -> WalkDir {
        let walker = WalkDir::new(root).follow_links(false);
        match self.options.max_depth {
            Some(max_depth) => walker.max_depth(max_depth),
            None => walker,
        }
    }

    /// Whether the walk visits this entry. The scan root itself is always walked:
    /// it may be "." or a hidden folder.
    fn is_walked(&self, entry: &DirEntry) -> bool {
        if crate::config::is_path_excluded(entry.path(), &self.options.excluded) {
            return false;
        }
        if entry.depth() == 0 {
            return true;
        }
        // Applications ship their own `node_modules` and cannot run without them.
        if entry.file_type().is_dir() && crate::utils::is_application_area(entry.path()) {
            return false;
        }
        self.options.include_hidden
            || !entry.file_name().to_string_lossy().starts_with('.')
            || FileType::detect(entry.path()).is_dev_artifact()
    }

    /// The last change of a source file in each project that owns one of the
    /// `artifacts`. Every folder is walked once, however deep projects nest.
    fn project_changes(&self, root: &Path, artifacts: &[(PathBuf, FileType)]) -> HashMap<PathBuf, i64> {
        let artifact_dirs: HashSet<&Path> = artifacts.iter().map(|(p, _)| p.as_path()).collect();
        let projects: HashSet<PathBuf> = artifacts.iter().map(|(p, _)| project_of(p, root)).collect();
        let outermost = projects.iter().filter(|p| !p.ancestors().skip(1).any(|a| projects.contains(a)));

        let mut changes: HashMap<PathBuf, i64> = HashMap::new();
        for project in outermost {
            let files = self
                .walk(project)
                .into_iter()
                .filter_entry(|e| self.is_walked(e) && !artifact_dirs.contains(e.path()))
                .flatten()
                .filter(|e| e.file_type().is_file());
            for file in files {
                let Some(changed) = file.metadata().ok().and_then(|m| modified_secs(&m)) else { continue };
                for owner in file.path().ancestors().skip(1).take(file.depth()) {
                    if projects.contains(owner) {
                        let latest = changes.entry(owner.to_path_buf()).or_insert(changed);
                        *latest = changed.max(*latest);
                    }
                }
            }
        }
        changes
    }
}

/// The artifacts that a scan without the dev mode reports.
fn is_common_artifact(file_type: &FileType) -> bool {
    matches!(
        file_type,
        FileType::NodeModules | FileType::PythonVenv | FileType::RustTarget | FileType::MavenTarget
    )
}

/// The project an artifact belongs to: the git repository around it, or the folder
/// that holds the artifact when there is none inside the scanned directory.
fn project_of(artifact: &Path, root: &Path) -> PathBuf {
    let parent = artifact.parent().unwrap_or(artifact);
    parent
        .ancestors()
        .take_while(|dir| dir.starts_with(root))
        .find(|dir| dir.join(".git").exists())
        .unwrap_or(parent)
        .to_path_buf()
}

fn modified_secs(metadata: &fs::Metadata) -> Option<i64> {
    let modified: SystemTime = metadata.modified().ok()?;
    Some(modified.duration_since(UNIX_EPOCH).ok()?.as_secs() as i64)
}

struct DirStats {
    size: u64,
    files: u64,
    /// The latest date of the folder itself and the files in it.
    last_modified: Option<i64>,
}

fn dir_stats(path: &Path) -> DirStats {
    let mut stats = DirStats {
        size: 0,
        files: 0,
        last_modified: fs::metadata(path).ok().and_then(|m| modified_secs(&m)),
    };
    for entry in WalkDir::new(path).into_iter().flatten().filter(|e| e.file_type().is_file()) {
        if let Ok(metadata) = entry.metadata() {
            stats.size += metadata.len();
            stats.files += 1;
            stats.last_modified = stats.last_modified.max(modified_secs(&metadata));
        }
    }
    stats
}

/// Calculate the total size of a directory
pub fn calculate_dir_size(path: &Path) -> (u64, u64) {
    let stats = dir_stats(path);
    (stats.size, stats.files)
}

fn size_on_disk(metadata: &fs::Metadata) -> u64 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // blocks are 512-byte blocks on Unix
        metadata.blocks() * 512
    }
    #[cfg(not(unix))]
    {
        metadata.len()
    }
}

/// Calculate the actual disk usage (not logical size) of a directory.
/// Uses blocks * 512 on Unix to correctly handle sparse files (e.g. Docker.raw).
pub fn calculate_dir_size_on_disk(path: &Path) -> (u64, u64) {
    let mut total_size = 0u64;
    let mut file_count = 0u64;

    for entry in WalkDir::new(path).into_iter().filter_map(|e| e.ok()) {
        if entry.file_type().is_file() {
            if let Ok(metadata) = entry.metadata() {
                total_size += size_on_disk(&metadata);
                file_count += 1;
            }
        }
    }

    (total_size, file_count)
}

/// Space that a single file or directory takes on disk, and that deleting it frees.
/// A sparse file like Docker.raw claims the maximum size of the virtual disk (can be
/// ~1 TB) as its length.
pub fn get_size(path: &Path) -> u64 {
    if path.is_file() {
        fs::metadata(path).map(|m| m.len().min(size_on_disk(&m))).unwrap_or(0)
    } else if path.is_dir() {
        calculate_dir_size_on_disk(path).0
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dir_size_counts_bytes_and_files() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("sub")).unwrap();
        fs::write(dir.path().join("a"), [0u8; 100]).unwrap();
        fs::write(dir.path().join("sub/b"), [0u8; 23]).unwrap();
        assert_eq!(calculate_dir_size(dir.path()), (123, 2));
    }

    fn put(path: PathBuf, days_old: u64) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "x").unwrap();
        let date = SystemTime::now() - std::time::Duration::from_secs(days_old * 86_400);
        fs::File::open(&path).unwrap().set_modified(date).unwrap();
    }

    /// Paths of the artifacts found under `root` with their age in days.
    fn found(root: &Path, options: ScanOptions) -> Vec<(String, i64)> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64;
        let mut found: Vec<_> = DirectoryScanner::new(options)
            .scan(root)
            .unwrap()
            .entries
            .iter()
            .map(|e| {
                let path = e.path.strip_prefix(root).unwrap().display().to_string();
                (path, (now - e.last_modified.unwrap()) / 86_400)
            })
            .collect();
        found.sort();
        found
    }

    fn dev() -> ScanOptions {
        ScanOptions { dev_mode: true, ..Default::default() }
    }

    #[test]
    fn only_folders_that_a_tool_can_recreate_are_found() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        for file in [
            // Hand-written folders that share a name with build output.
            "notes/build/plan.txt", "tools/bin/run.sh", "legal/vendor/contract.pdf", "game/target/x",
            // Real artifacts, hidden ones included.
            "web/package.json", "web/.next/x", "web/node_modules/a/x", "web/node_modules/a/node_modules/x",
            "swift/Package.swift", "swift/.build/x", "py/.pytest_cache/x", "hs/.stack-work/x",
            "dart/pubspec.yaml", "dart/.dart_tool/x", "ruby/Gemfile", "ruby/vendor/bundle/x", "ruby/vendor/own.rb",
            // Not walked: hidden folders and applications.
            ".cache/web/node_modules/x", "Some.app/Contents/node_modules/x",
        ] {
            put(root.join(file), 0);
        }
        let paths = |options| found(root, options).into_iter().map(|(p, _)| p).collect::<Vec<_>>();
        assert_eq!(
            paths(dev()),
            [
                "dart/.dart_tool", "hs/.stack-work", "py/.pytest_cache", "ruby/vendor/bundle",
                "swift/.build", "web/.next", "web/node_modules",
            ]
        );
        assert_eq!(paths(ScanOptions::default()), ["web/node_modules"]);
        assert!(paths(ScanOptions { include_hidden: true, ..dev() }).contains(&".cache/web/node_modules".into()));
        assert!(paths(ScanOptions { excluded: vec![root.join("web")], ..dev() }).iter().all(|p| !p.starts_with("web")));
    }

    #[test]
    fn age_is_the_last_change_of_the_project_or_the_artifact() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        put(root.join("idle/package.json"), 90);
        put(root.join("idle/src/deep/main.js"), 80);
        put(root.join("idle/node_modules/a/x"), 95);
        put(root.join("used/package.json"), 90);
        put(root.join("used/src/deep/main.js"), 2);
        put(root.join("used/node_modules/a/x"), 95);
        put(root.join("built/Cargo.toml"), 90);
        put(root.join("built/target/debug/deps/x"), 3);
        // A repository counts as one project.
        fs::create_dir_all(root.join("mono/.git")).unwrap();
        put(root.join("mono/a/node_modules/x"), 95);
        put(root.join("mono/b/main.js"), 5);
        for dir in ["idle/node_modules", "used/node_modules", "built/target", "mono/a/node_modules"] {
            let date = SystemTime::now() - std::time::Duration::from_secs(95 * 86_400);
            fs::File::open(root.join(dir)).unwrap().set_modified(date).unwrap();
        }
        let expected = [("built/target", 3), ("idle/node_modules", 80), ("mono/a/node_modules", 5), ("used/node_modules", 2)];
        assert_eq!(found(root, dev()), expected.map(|(p, d)| (p.to_string(), d)));
    }

    #[test]
    fn result_totals_and_index_come_from_the_entries() {
        let entry = |name: &str, file_type, size_bytes| ScannedEntry {
            path: name.into(),
            file_type,
            size_bytes,
            file_count: 2,
            last_modified: None,
        };
        let r = ScanResult::new(
            "/code".into(),
            vec![entry("a", FileType::NodeModules, 10), entry("b", FileType::NodeModules, 5), entry("c", FileType::RustTarget, 1)],
            7,
        );
        assert_eq!((r.total_size, r.total_files), (16, 6));
        assert_eq!(r.by_type[FileType::NodeModules.display_name()].len(), 2);
        assert_eq!(r.by_type[FileType::RustTarget.display_name()].len(), 1);
    }
}

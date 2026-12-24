use anyhow::Result;
use indicatif::{ProgressBar, ProgressStyle};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use walkdir::WalkDir;

use super::file_types::FileType;

/// Represents a scanned directory entry
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScannedEntry {
    pub path: PathBuf,
    pub file_type: FileType,
    pub size_bytes: u64,
    pub file_count: u64,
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
        let mut entries = Vec::new();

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

        let patterns = if self.options.dev_mode {
            super::file_types::DEV_ARTIFACT_PATTERNS.to_vec()
        } else {
            vec![
                ("node_modules", FileType::NodeModules),
                (".venv", FileType::PythonVenv),
                ("venv", FileType::PythonVenv),
                ("target", FileType::RustTarget),
            ]
        };

        let mut walker = WalkDir::new(root).follow_links(false);

        if let Some(max_depth) = self.options.max_depth {
            walker = walker.max_depth(max_depth);
        }

        let scanned_count = Arc::new(AtomicU64::new(0));
        let mut skip_prefixes: Vec<PathBuf> = Vec::new();

        // Pre-expanded global exclude list, captured once and checked per entry
        // so excluded folders are never descended into nor reported.
        let excluded = self.options.excluded.clone();

        for entry in walker.into_iter().filter_entry(|e| {
            // Prune globally-excluded directories (and anything nested under them).
            if crate::config::is_path_excluded(e.path(), &excluded) {
                return false;
            }
            let name = e.file_name().to_string_lossy();
            // Skip hidden directories unless include_hidden (but allow .venv, .next, .nuxt, .gradle)
            // The scan root itself is always walked: it may be "." or a hidden folder.
            if !self.options.include_hidden && e.depth() > 0 && name.starts_with('.') {
                // Allow certain dotfiles that are dev artifacts
                let allowed = [".venv", ".next", ".nuxt", ".gradle"];
                if !allowed.contains(&name.as_ref()) {
                    return false;
                }
            }
            true
        }) {
            let entry = match entry {
                Ok(e) => e,
                Err(_) => continue,
            };

            let name = entry.file_name().to_string_lossy();
            let path = entry.path();

            // Skip if this path is inside an already-found artifact directory
            if skip_prefixes.iter().any(|prefix| path.starts_with(prefix)) {
                continue;
            }

            if let Some(pb) = &progress {
                let count = scanned_count.fetch_add(1, Ordering::Relaxed);
                if count.is_multiple_of(100) {
                    pb.set_message(format!("Scanned {} items...", count));
                }
            }

            for (pattern, file_type) in &patterns {
                if name == *pattern && entry.file_type().is_dir() {
                    let detected_type = FileType::detect(path);
                    let actual_type = if detected_type != FileType::Unknown {
                        detected_type
                    } else {
                        file_type.clone()
                    };

                    let (size, count) = calculate_dir_size(path);

                    if let Some(min_size) = self.options.min_size {
                        if size < min_size {
                            continue;
                        }
                    }

                    let last_modified = fs::metadata(path)
                        .ok()
                        .and_then(|m| m.modified().ok())
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_secs() as i64);

                    entries.push(ScannedEntry {
                        path: path.to_path_buf(),
                        file_type: actual_type,
                        size_bytes: size,
                        file_count: count,
                        last_modified,
                    });

                    // Skip processing contents of this directory
                    skip_prefixes.push(path.to_path_buf());
                    break;
                }
            }
        }

        if let Some(pb) = progress {
            pb.finish_with_message("Scan complete");
        }

        Ok(ScanResult::new(root.to_path_buf(), entries, start.elapsed().as_millis() as u64))
    }
}

/// Calculate the total size of a directory
pub fn calculate_dir_size(path: &Path) -> (u64, u64) {
    let mut total_size = 0u64;
    let mut file_count = 0u64;

    for entry in WalkDir::new(path).into_iter().filter_map(|e| e.ok()) {
        if entry.file_type().is_file() {
            if let Ok(metadata) = entry.metadata() {
                total_size += metadata.len();
                file_count += 1;
            }
        }
    }

    (total_size, file_count)
}

/// Calculate the actual disk usage (not logical size) of a directory.
/// Uses blocks * 512 on Unix to correctly handle sparse files (e.g. Docker.raw).
pub fn calculate_dir_size_on_disk(path: &Path) -> (u64, u64) {
    let mut total_size = 0u64;
    let mut file_count = 0u64;

    for entry in WalkDir::new(path).into_iter().filter_map(|e| e.ok()) {
        if entry.file_type().is_file() {
            if let Ok(metadata) = entry.metadata() {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::MetadataExt;
                    // blocks are 512-byte blocks on Unix
                    total_size += metadata.blocks() * 512;
                }
                #[cfg(not(unix))]
                {
                    total_size += metadata.len();
                }
                file_count += 1;
            }
        }
    }

    (total_size, file_count)
}

/// Get the size of a single file or directory
pub fn get_size(path: &Path) -> u64 {
    if path.is_file() {
        fs::metadata(path).map(|m| m.len()).unwrap_or(0)
    } else if path.is_dir() {
        calculate_dir_size(path).0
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
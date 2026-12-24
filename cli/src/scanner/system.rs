//! System-level junk: caches, logs, iOS backups, the Trash and old downloads.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use super::get_size;

/// Caches and logs below this size are not worth listing.
const MIN_LISTED_BYTES: u64 = 1024 * 1024;

/// Downloads count as old after this many days unless the caller says otherwise.
const DEFAULT_DOWNLOAD_AGE_DAYS: u64 = 30;

/// A category of system data that can be cleaned
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SystemCacheType {
    UserCache,
    BrowserCache,
    SystemLogs,
    #[serde(rename = "ios_backups")]
    IOSBackups,
    Trash,
    DownloadsOld,
    MailCaches,
}

impl SystemCacheType {
    pub fn name(&self) -> &'static str {
        match self {
            Self::UserCache => "User Cache",
            Self::BrowserCache => "Browser Cache",
            Self::SystemLogs => "System Logs",
            Self::IOSBackups => "iOS Backups",
            Self::Trash => "Trash",
            Self::DownloadsOld => "Old Downloads",
            Self::MailCaches => "Mail Caches",
        }
    }

    pub fn description(&self) -> &'static str {
        match self {
            Self::UserCache => "Application cache files in ~/Library/Caches, without browsers and Mail",
            Self::BrowserCache => "Browser cache files (Chrome, Safari, Firefox, etc.)",
            Self::SystemLogs => "Application log files in ~/Library/Logs",
            Self::IOSBackups => "iOS device backup files",
            Self::Trash => "Files in the Trash",
            Self::DownloadsOld => "Old files in ~/Downloads",
            Self::MailCaches => {
                "Mail application cache files (does not touch the ~/Library/Mail message store)"
            }
        }
    }

    pub fn all_categories() -> Vec<Self> {
        vec![
            Self::UserCache,
            Self::BrowserCache,
            Self::SystemLogs,
            Self::IOSBackups,
            Self::Trash,
            Self::DownloadsOld,
            Self::MailCaches,
        ]
    }

    /// Folders of this category under `home`, whether they exist or not.
    fn roots(&self, home: &Path) -> Vec<PathBuf> {
        let relative: &[&str] = match self {
            Self::UserCache => &["Library/Caches"],
            Self::BrowserCache => &[
                "Library/Caches/Google/Chrome",
                "Library/Caches/com.apple.Safari",
                "Library/Caches/Firefox",
                "Library/Caches/Microsoft Edge",
                "Library/Caches/BraveSoftware",
            ],
            Self::SystemLogs => &["Library/Logs"],
            Self::IOSBackups => &["Library/Application Support/MobileSync/Backup"],
            Self::Trash => &[".Trash"],
            Self::DownloadsOld => &["Downloads"],
            // NEVER ~/Library/Mail: it is the message store, not a cache, and may
            // hold local-only email.
            Self::MailCaches => &[
                "Library/Caches/com.apple.mail",
                "Library/Containers/com.apple.mail/Data/Library/Caches",
            ],
        };
        relative.iter().map(|r| home.join(r)).collect()
    }
}

/// What can be cleaned in a category, largest first. `min_age_days` applies to
/// old downloads only.
pub fn system_items(kind: SystemCacheType, min_age_days: Option<u64>) -> Result<Vec<(PathBuf, u64)>> {
    // Without a home directory every path below would resolve against "/"
    // (GitLab #11), so refuse instead of falling back.
    let home = crate::utils::home_dir_checked().context("Could not find the home directory")?;
    items_under(&home, kind, min_age_days)
}

fn items_under(home: &Path, kind: SystemCacheType, min_age_days: Option<u64>) -> Result<Vec<(PathBuf, u64)>> {
    let days = min_age_days.unwrap_or(DEFAULT_DOWNLOAD_AGE_DAYS);
    let cutoff = SystemTime::now()
        .checked_sub(Duration::from_secs(days.saturating_mul(86_400)))
        .unwrap_or(SystemTime::UNIX_EPOCH);

    let mut items = Vec::new();
    for root in kind.roots(home).into_iter().filter(|r| r.is_dir()) {
        // A browser or mail cache is one folder that goes as a whole.
        if matches!(kind, SystemCacheType::BrowserCache | SystemCacheType::MailCaches) {
            let size = get_size(&root);
            if size > 0 {
                items.push((root, size));
            }
            continue;
        }
        let children = match kind {
            SystemCacheType::UserCache => {
                let covered: Vec<PathBuf> = [SystemCacheType::BrowserCache, SystemCacheType::MailCaches]
                    .iter()
                    .flat_map(|k| k.roots(home))
                    .collect();
                folders_outside(&root, &covered)?
            }
            _ => children_of(&root)?,
        };
        for path in children {
            let keep = match kind {
                SystemCacheType::IOSBackups => path.is_dir(),
                SystemCacheType::DownloadsOld => !is_hidden(&path) && modified_before(&path, cutoff),
                _ => true,
            };
            if !keep {
                continue;
            }
            let size = get_size(&path);
            let min_size = match kind {
                SystemCacheType::UserCache | SystemCacheType::SystemLogs => MIN_LISTED_BYTES,
                // An empty file in the Trash still has to go.
                SystemCacheType::Trash => 0,
                _ => 1,
            };
            if size >= min_size {
                items.push((path, size));
            }
        }
    }
    items.sort_by_key(|(_, size)| std::cmp::Reverse(*size));
    Ok(items)
}

fn children_of(dir: &Path) -> Result<Vec<PathBuf>> {
    let entries = std::fs::read_dir(dir).with_context(|| format!("Cannot read {}", dir.display()))?;
    Ok(entries.flatten().map(|e| e.path()).collect())
}

/// The folders in `dir` without the ones in `covered`, which another category lists.
/// A folder around a covered one (`Google` around `Google/Chrome`) is replaced by
/// its other subfolders.
fn folders_outside(dir: &Path, covered: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let mut folders = Vec::new();
    for path in children_of(dir)? {
        if covered.contains(&path) || !path.is_dir() {
            continue;
        }
        if covered.iter().any(|c| c.starts_with(&path)) {
            folders.extend(folders_outside(&path, covered)?);
        } else {
            folders.push(path);
        }
    }
    Ok(folders)
}

fn is_hidden(path: &Path) -> bool {
    path.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))
}

/// An unreadable date counts as recent, so the file stays.
fn modified_before(path: &Path, cutoff: SystemTime) -> bool {
    std::fs::metadata(path).and_then(|m| m.modified()).is_ok_and(|t| t < cutoff)
}

/// Info about a single system category (for scan-system)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemCategoryInfo {
    pub category: SystemCacheType,
    pub name: String,
    pub description: String,
    pub size_bytes: u64,
    pub item_count: usize,
    pub paths: Vec<SystemCategoryPath>,
}

impl SystemCategoryInfo {
    pub fn size_human(&self) -> String {
        crate::utils::format_size(self.size_bytes)
    }
}

/// A path within a system category
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemCategoryPath {
    pub path: PathBuf,
    pub size_bytes: u64,
    pub description: String,
}

/// Result of scanning all system categories
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemScanResult {
    pub categories: Vec<SystemCategoryInfo>,
    pub total_size: u64,
    pub scan_duration_ms: u64,
}

impl SystemScanResult {
    pub fn total_size_human(&self) -> String {
        crate::utils::format_size(self.total_size)
    }
}

/// Scanner for system-level cleanable data
pub struct SystemScanner;

impl Default for SystemScanner {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemScanner {
    pub fn new() -> Self {
        Self
    }

    /// Scan all system categories and return sizes without cleaning
    pub fn scan_all(&self) -> Result<SystemScanResult> {
        let start = std::time::Instant::now();
        let mut categories = Vec::new();

        for cat in SystemCacheType::all_categories() {
            if let Ok(info) = self.scan_category(cat) {
                if info.size_bytes > 0 {
                    categories.push(info);
                }
            }
        }

        let total_size = categories.iter().map(|c| c.size_bytes).sum();

        Ok(SystemScanResult {
            categories,
            total_size,
            scan_duration_ms: start.elapsed().as_millis() as u64,
        })
    }

    /// Scan a specific category
    pub fn scan_category(&self, category: SystemCacheType) -> Result<SystemCategoryInfo> {
        let items = system_items(category, None)?;

        let paths: Vec<SystemCategoryPath> = items
            .iter()
            .map(|(path, size)| SystemCategoryPath {
                path: path.clone(),
                size_bytes: *size,
                description: path.file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| path.display().to_string()),
            })
            .collect();

        Ok(SystemCategoryInfo {
            category,
            name: category.name().to_string(),
            description: category.description().to_string(),
            size_bytes: items.iter().map(|(_, s)| *s).sum(),
            item_count: items.len(),
            paths,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(path: PathBuf, bytes: usize) -> PathBuf {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, vec![0u8; bytes]).unwrap();
        path
    }

    fn names(home: &Path, kind: SystemCacheType, days: Option<u64>) -> Vec<String> {
        items_under(home, kind, days)
            .unwrap()
            .iter()
            .map(|(p, _)| p.strip_prefix(home).unwrap().display().to_string())
            .collect()
    }

    /// The desktop app sends the serialized name back to pick what to clean.
    #[test]
    fn serialized_names_are_understood_by_the_parser() {
        for kind in SystemCacheType::all_categories() {
            let name = serde_json::to_value(kind).unwrap();
            assert_eq!(crate::ops::parse_system_category(name.as_str().unwrap()).unwrap(), kind);
        }
    }

    #[test]
    fn missing_folders_are_empty_not_an_error() {
        let home = tempfile::tempdir().unwrap();
        for kind in SystemCacheType::all_categories() {
            assert!(names(home.path(), kind, None).is_empty(), "{}", kind.name());
        }
    }

    #[test]
    fn small_caches_are_skipped_and_the_rest_is_sorted() {
        let home = tempfile::tempdir().unwrap();
        let caches = home.path().join("Library/Caches");
        put(caches.join("mid/x"), 2 << 20);
        put(caches.join("big/x"), 3 << 20);
        put(caches.join("tiny/x"), 10);
        put(caches.join("loose-file"), 2 << 20);
        assert_eq!(
            names(home.path(), SystemCacheType::UserCache, None),
            ["Library/Caches/big", "Library/Caches/mid"]
        );
    }

    #[test]
    fn a_cache_belongs_to_one_category() {
        let home = tempfile::tempdir().unwrap();
        let caches = home.path().join("Library/Caches");
        for folder in ["Google/Chrome", "Google/AndroidStudio", "Firefox", "com.apple.mail", "app"] {
            put(caches.join(folder).join("x"), 2 << 20);
        }
        let sorted = |kind| {
            let mut found = names(home.path(), kind, None);
            found.sort();
            found
        };
        assert_eq!(
            sorted(SystemCacheType::UserCache),
            ["Library/Caches/Google/AndroidStudio", "Library/Caches/app"]
        );
        assert_eq!(
            sorted(SystemCacheType::BrowserCache),
            ["Library/Caches/Firefox", "Library/Caches/Google/Chrome"]
        );
        assert_eq!(sorted(SystemCacheType::MailCaches), ["Library/Caches/com.apple.mail"]);
    }

    #[test]
    fn trash_lists_everything_even_empty_files() {
        let home = tempfile::tempdir().unwrap();
        put(home.path().join(".Trash/empty"), 0);
        put(home.path().join(".Trash/.hidden"), 5);
        assert_eq!(names(home.path(), SystemCacheType::Trash, None), [".Trash/.hidden", ".Trash/empty"]);
    }

    #[test]
    fn downloads_honor_the_age_filter() {
        let home = tempfile::tempdir().unwrap();
        let old = put(home.path().join("Downloads/old.dmg"), 10);
        put(home.path().join("Downloads/new.dmg"), 10);
        let ten_days_ago = SystemTime::now() - Duration::from_secs(10 * 86_400);
        std::fs::File::open(&old).unwrap().set_modified(ten_days_ago).unwrap();

        assert!(names(home.path(), SystemCacheType::DownloadsOld, None).is_empty());
        assert_eq!(names(home.path(), SystemCacheType::DownloadsOld, Some(7)), ["Downloads/old.dmg"]);
        // An absurd age must not overflow.
        assert!(names(home.path(), SystemCacheType::DownloadsOld, Some(u64::MAX)).is_empty());
    }

    #[test]
    fn mail_caches_never_include_the_mail_store() {
        // Regression test (GitLab #5): "Mail Caches" must never resolve to the
        // ~/Library/Mail message store, which holds local-only email and is NOT
        // a cache.
        let home = Path::new("/Users/someone");
        for root in SystemCacheType::MailCaches.roots(home) {
            assert!(!root.starts_with(home.join("Library/Mail")), "{}", root.display());
        }
    }
}

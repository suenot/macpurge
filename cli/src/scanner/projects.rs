//! Project scanner module
//!
//! Scans configured project directories for projects, detects project types,
//! and reads git status. Archiving lives in `crate::archive`.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::UNIX_EPOCH;

use crate::scanner::directory::calculate_dir_size;
use crate::scanner::file_types::FileType;
use crate::utils::secrets::{contains_secret, has_secret_name};

/// Type of project detected by marker files
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProjectType {
    Node,
    Rust,
    Go,
    Python,
    Java,
    DotNet,
    Ruby,
    Php,
    Elixir,
    Haskell,
    Swift,
    Dart,
    Unknown,
}

impl ProjectType {
    /// Detect project type by checking for marker files in the root directory
    pub fn detect(project_root: &Path) -> Self {
        if project_root.join("Cargo.toml").exists() {
            ProjectType::Rust
        } else if project_root.join("package.json").exists() {
            ProjectType::Node
        } else if project_root.join("go.mod").exists() {
            ProjectType::Go
        } else if project_root.join("pyproject.toml").exists()
            || project_root.join("setup.py").exists()
            || project_root.join("requirements.txt").exists()
        {
            ProjectType::Python
        } else if project_root.join("pom.xml").exists()
            || project_root.join("build.gradle").exists()
            || project_root.join("build.gradle.kts").exists()
        {
            ProjectType::Java
        } else if has_extension_in_dir(project_root, &["csproj", "fsproj", "sln"]) {
            ProjectType::DotNet
        } else if project_root.join("Gemfile").exists() {
            ProjectType::Ruby
        } else if project_root.join("composer.json").exists() {
            ProjectType::Php
        } else if project_root.join("mix.exs").exists() {
            ProjectType::Elixir
        } else if project_root.join("stack.yaml").exists()
            || has_extension_in_dir(project_root, &["cabal"])
        {
            ProjectType::Haskell
        } else if project_root.join("Package.swift").exists()
            || has_extension_in_dir(project_root, &["xcodeproj"])
        {
            ProjectType::Swift
        } else if project_root.join("pubspec.yaml").exists() {
            ProjectType::Dart
        } else {
            ProjectType::Unknown
        }
    }

    /// Human-readable display name
    pub fn display_name(&self) -> &'static str {
        match self {
            ProjectType::Node => "Node.js",
            ProjectType::Rust => "Rust",
            ProjectType::Go => "Go",
            ProjectType::Python => "Python",
            ProjectType::Java => "Java",
            ProjectType::DotNet => ".NET",
            ProjectType::Ruby => "Ruby",
            ProjectType::Php => "PHP",
            ProjectType::Elixir => "Elixir",
            ProjectType::Haskell => "Haskell",
            ProjectType::Swift => "Swift",
            ProjectType::Dart => "Dart",
            ProjectType::Unknown => "Unknown",
        }
    }
}

/// Information about a single project
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectInfo {
    /// Display name (directory name)
    pub name: String,
    /// Full path to the project root
    pub path: PathBuf,
    /// Total project size in bytes (None = not yet calculated)
    pub size_bytes: Option<u64>,
    /// Last modification time (Unix timestamp)
    pub last_modified: Option<i64>,
    /// Detected project type
    pub project_type: ProjectType,
    /// Whether .git directory exists
    pub has_git: bool,
    /// Last git commit timestamp (Unix timestamp)
    pub last_commit_time: Option<i64>,
    /// Size of cleanable artifacts (None = not yet calculated)
    pub artifact_size: Option<u64>,
}

/// A tree entry: either a standalone project or a group folder containing child projects.
/// Uses serde tag for TypeScript discriminated union.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum ProjectTreeEntry {
    /// A standalone project at depth-1
    Project {
        #[serde(flatten)]
        info: ProjectInfo,
    },
    /// A non-project folder containing child projects
    Group {
        name: String,
        path: PathBuf,
        last_modified: Option<i64>,
        size_bytes: Option<u64>,
        artifact_size: Option<u64>,
        children: Vec<ProjectInfo>,
    },
}

/// Git remote status (ahead/behind per remote)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitRemoteStatus {
    pub name: String,
    pub url: String,
    pub ahead: u32,
    pub behind: u32,
}

/// Git status for a project
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitStatus {
    pub has_uncommitted: bool,
    pub uncommitted_count: u32,
    pub current_branch: Option<String>,
    pub remotes: Vec<GitRemoteStatus>,
}

/// Project scanner for enumerating and analyzing projects
pub struct ProjectScanner;

impl ProjectScanner {
    /// Scan project directories for projects (fast, no size calculation).
    /// Checks 2 levels deep: immediate children + children of non-project folders.
    /// Returns projects sorted by last_modified descending.
    ///
    /// `excluded` is the pre-expanded global "never scan" list; any folder equal
    /// to or nested under one of those is skipped and never listed as a project.
    pub fn scan_projects(project_dirs: &[PathBuf], excluded: &[PathBuf]) -> Vec<ProjectInfo> {
        let mut projects = Vec::new();

        for dir in project_dirs {
            if !dir.exists() || !dir.is_dir() {
                continue;
            }

            let entries = match fs::read_dir(dir) {
                Ok(entries) => entries,
                Err(_) => continue,
            };

            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }

                // Skip globally-excluded folders.
                if crate::config::is_path_excluded(&path, excluded) {
                    continue;
                }

                // Skip hidden directories
                let name = match path.file_name().and_then(|n| n.to_str()) {
                    Some(n) if !n.starts_with('.') => n.to_string(),
                    _ => continue,
                };

                let project_type = ProjectType::detect(&path);
                let has_git = path.join(".git").exists();

                if project_type != ProjectType::Unknown || has_git {
                    // Depth-1: this is a project
                    projects.push(make_project_info(name, path, project_type, has_git));
                } else {
                    // Depth-2: check children of this grouping folder
                    let sub_entries = match fs::read_dir(&path) {
                        Ok(e) => e,
                        Err(_) => continue,
                    };
                    for sub_entry in sub_entries.flatten() {
                        let sub_path = sub_entry.path();
                        if !sub_path.is_dir() {
                            continue;
                        }
                        if crate::config::is_path_excluded(&sub_path, excluded) {
                            continue;
                        }
                        let sub_name = match sub_path.file_name().and_then(|n| n.to_str()) {
                            Some(n) if !n.starts_with('.') => n.to_string(),
                            _ => continue,
                        };
                        let sub_type = ProjectType::detect(&sub_path);
                        let sub_git = sub_path.join(".git").exists();
                        if sub_type != ProjectType::Unknown || sub_git {
                            projects.push(make_project_info(sub_name, sub_path, sub_type, sub_git));
                        }
                    }
                }
            }
        }

        // Sort by last_modified descending (most recent first)
        projects.sort_by(|a, b| {
            let a_time = a.last_modified.unwrap_or(0);
            let b_time = b.last_modified.unwrap_or(0);
            b_time.cmp(&a_time)
        });

        projects
    }

    /// Scan project directories and return a tree structure.
    /// Depth-1 projects become ProjectTreeEntry::Project.
    /// Depth-1 non-project folders with project children become ProjectTreeEntry::Group.
    /// Returns entries sorted by last_modified descending.
    ///
    /// `excluded` is the pre-expanded global "never scan" list; any folder equal
    /// to or nested under one of those is skipped (neither listed as a project
    /// nor descended into as a group).
    pub fn scan_projects_tree(project_dirs: &[PathBuf], excluded: &[PathBuf]) -> Vec<ProjectTreeEntry> {
        let mut entries = Vec::new();

        for dir in project_dirs {
            if !dir.exists() || !dir.is_dir() {
                continue;
            }

            let dir_entries = match fs::read_dir(dir) {
                Ok(e) => e,
                Err(_) => continue,
            };

            for entry in dir_entries.flatten() {
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }

                // Skip globally-excluded folders.
                if crate::config::is_path_excluded(&path, excluded) {
                    continue;
                }

                let name = match path.file_name().and_then(|n| n.to_str()) {
                    Some(n) if !n.starts_with('.') => n.to_string(),
                    _ => continue,
                };

                let project_type = ProjectType::detect(&path);
                let has_git = path.join(".git").exists();

                if project_type != ProjectType::Unknown || has_git {
                    // Depth-1: standalone project
                    entries.push(ProjectTreeEntry::Project {
                        info: make_project_info(name, path, project_type, has_git),
                    });
                } else {
                    // Potential group folder - scan children
                    let sub_entries = match fs::read_dir(&path) {
                        Ok(e) => e,
                        Err(_) => continue,
                    };

                    let mut children = Vec::new();
                    for sub_entry in sub_entries.flatten() {
                        let sub_path = sub_entry.path();
                        if !sub_path.is_dir() {
                            continue;
                        }
                        if crate::config::is_path_excluded(&sub_path, excluded) {
                            continue;
                        }
                        let sub_name = match sub_path.file_name().and_then(|n| n.to_str()) {
                            Some(n) if !n.starts_with('.') => n.to_string(),
                            _ => continue,
                        };
                        let sub_type = ProjectType::detect(&sub_path);
                        let sub_git = sub_path.join(".git").exists();
                        if sub_type != ProjectType::Unknown || sub_git {
                            children.push(make_project_info(sub_name, sub_path, sub_type, sub_git));
                        }
                    }

                    if !children.is_empty() {
                        // Sort children by last_modified descending
                        children.sort_by(|a, b| {
                            b.last_modified.unwrap_or(0).cmp(&a.last_modified.unwrap_or(0))
                        });
                        let group_mtime = children.iter()
                            .filter_map(|c| c.last_modified)
                            .max();

                        entries.push(ProjectTreeEntry::Group {
                            name,
                            path,
                            last_modified: group_mtime,
                            size_bytes: None,
                            artifact_size: None,
                            children,
                        });
                    }
                }
            }
        }

        // Sort top-level entries by last_modified descending
        entries.sort_by(|a, b| {
            let a_time = match a {
                ProjectTreeEntry::Project { info } => info.last_modified.unwrap_or(0),
                ProjectTreeEntry::Group { last_modified, .. } => last_modified.unwrap_or(0),
            };
            let b_time = match b {
                ProjectTreeEntry::Project { info } => info.last_modified.unwrap_or(0),
                ProjectTreeEntry::Group { last_modified, .. } => last_modified.unwrap_or(0),
            };
            b_time.cmp(&a_time)
        });

        entries
    }

    /// Calculate size for a single project.
    /// Returns (total_size, artifact_size).
    pub fn calculate_project_size(path: &Path) -> (u64, u64) {
        let (total_size, _) = calculate_dir_size(path);

        (total_size, artifact_size(path))
    }

    /// Get last git commit time via `git log -1 --format=%ct`
    pub fn get_last_commit_time(project_path: &Path) -> Option<i64> {
        if !project_path.join(".git").exists() {
            return None;
        }

        let output = Command::new("git")
            .args(["-C", &project_path.to_string_lossy(), "log", "-1", "--format=%ct"])
            .output()
            .ok()?;

        if !output.status.success() {
            return None;
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        stdout.trim().parse::<i64>().ok()
    }

    /// Get detailed git status: uncommitted changes, branch, remotes with ahead/behind
    pub fn get_git_status(project_path: &Path) -> Option<GitStatus> {
        if !project_path.join(".git").exists() {
            return None;
        }

        let path_str = project_path.to_string_lossy();

        // git status --porcelain
        let uncommitted_count = Command::new("git")
            .args(["-C", &path_str, "status", "--porcelain"])
            .output()
            .ok()
            .map(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .lines()
                    .filter(|l| !l.is_empty())
                    .count() as u32
            })
            .unwrap_or(0);

        // git branch --show-current
        let current_branch = Command::new("git")
            .args(["-C", &path_str, "branch", "--show-current"])
            .output()
            .ok()
            .and_then(|o| {
                let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
                if s.is_empty() { None } else { Some(s) }
            });

        // git remote -v (parse fetch lines)
        let remotes_output = Command::new("git")
            .args(["-C", &path_str, "remote", "-v"])
            .output()
            .ok();

        let mut remotes = Vec::new();
        let mut seen_remotes = std::collections::HashSet::new();

        if let Some(output) = remotes_output {
            let text = String::from_utf8_lossy(&output.stdout);
            for line in text.lines() {
                // format: "origin\tgit@github.com:user/repo.git (fetch)"
                if !line.contains("(fetch)") {
                    continue;
                }
                let parts: Vec<&str> = line.split_whitespace().collect();
                if parts.len() < 2 {
                    continue;
                }
                let remote_name = parts[0].to_string();
                if !seen_remotes.insert(remote_name.clone()) {
                    continue;
                }
                let url = parts[1].to_string();

                // Calculate ahead/behind for this remote + current branch
                let (ahead, behind) = if let Some(ref branch) = current_branch {
                    let remote_ref = format!("{}/{}", remote_name, branch);
                    let ahead = git_rev_count(&path_str, &format!("{}..HEAD", remote_ref));
                    let behind = git_rev_count(&path_str, &format!("HEAD..{}", remote_ref));
                    (ahead, behind)
                } else {
                    (0, 0)
                };

                remotes.push(GitRemoteStatus {
                    name: remote_name,
                    url,
                    ahead,
                    behind,
                });
            }
        }

        Some(GitStatus {
            has_uncommitted: uncommitted_count > 0,
            uncommitted_count,
            current_branch,
            remotes,
        })
    }

    /// Auto-commit all changes with a standard message.
    /// Returns the commit hash on success. Refuses when one of the files looks
    /// like a secret: a commit is hard to take back once it is pushed.
    pub fn auto_commit(project_path: &Path) -> anyhow::Result<String> {
        let path_str = project_path.to_string_lossy();

        let secrets = changed_secrets(project_path)?;
        if !secrets.is_empty() {
            anyhow::bail!(
                "Not committed, these files may hold secrets: {}. Add them to .gitignore or commit them yourself.",
                secrets.join(", ")
            );
        }

        // git add -A
        let add_output = Command::new("git")
            .args(["-C", &path_str, "add", "-A"])
            .output()?;
        if !add_output.status.success() {
            anyhow::bail!(
                "git add failed: {}",
                String::from_utf8_lossy(&add_output.stderr)
            );
        }

        // git commit -m "macpurge auto commit"
        let commit_output = Command::new("git")
            .args(["-C", &path_str, "commit", "-m", "macpurge auto commit"])
            .output()?;
        if !commit_output.status.success() {
            let stderr = String::from_utf8_lossy(&commit_output.stderr);
            anyhow::bail!("git commit failed: {}", stderr);
        }

        // Get the commit hash
        let hash_output = Command::new("git")
            .args(["-C", &path_str, "rev-parse", "--short", "HEAD"])
            .output()?;
        let hash = String::from_utf8_lossy(&hash_output.stdout).trim().to_string();

        Ok(hash)
    }

    /// Push current branch to a specific remote
    pub fn push_to_remote(project_path: &Path, remote: &str) -> anyhow::Result<()> {
        let path_str = project_path.to_string_lossy();

        // Get current branch
        let branch_output = Command::new("git")
            .args(["-C", &path_str, "branch", "--show-current"])
            .output()?;
        let branch = String::from_utf8_lossy(&branch_output.stdout).trim().to_string();
        if branch.is_empty() {
            anyhow::bail!("Not on a branch (detached HEAD?)");
        }

        let push_output = Command::new("git")
            .args(["-C", &path_str, "push", remote, &branch])
            .output()?;
        if !push_output.status.success() {
            let stderr = String::from_utf8_lossy(&push_output.stderr);
            anyhow::bail!("git push {} failed: {}", remote, stderr);
        }

        Ok(())
    }

    /// Push current branch to all remotes.
    /// Returns a list of (remote_name, result) for each push attempt.
    pub fn push_to_all_remotes(project_path: &Path) -> anyhow::Result<Vec<(String, Result<(), String>)>> {
        let path_str = project_path.to_string_lossy();

        // List remotes
        let remote_output = Command::new("git")
            .args(["-C", &path_str, "remote"])
            .output()?;
        let remote_text = String::from_utf8_lossy(&remote_output.stdout);
        let remotes: Vec<&str> = remote_text.lines().filter(|l| !l.is_empty()).collect();

        if remotes.is_empty() {
            anyhow::bail!("No remotes configured");
        }

        let mut results = Vec::new();
        for remote in remotes {
            match Self::push_to_remote(project_path, remote) {
                Ok(()) => results.push((remote.to_string(), Ok(()))),
                Err(e) => results.push((remote.to_string(), Err(e.to_string()))),
            }
        }

        Ok(results)
    }
}

/// Create a ProjectInfo from scanned directory data
fn make_project_info(name: String, path: PathBuf, project_type: ProjectType, has_git: bool) -> ProjectInfo {
    let last_modified = get_dir_mtime(&path);
    ProjectInfo {
        name,
        path,
        size_bytes: None,
        last_modified,
        project_type,
        has_git,
        last_commit_time: None,
        artifact_size: None,
    }
}

// ── Helper functions ─────────────────────────────

/// Files that a commit of all changes would add and that look like secrets.
/// A file that git already tracks is judged by its content only.
fn changed_secrets(repo: &Path) -> anyhow::Result<Vec<String>> {
    let git = |args: &[&str]| -> anyhow::Result<String> {
        let out = Command::new("git").arg("-C").arg(repo).args(args).output()?;
        if !out.status.success() {
            anyhow::bail!("git {} failed: {}", args[0], String::from_utf8_lossy(&out.stderr));
        }
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    };
    let top = PathBuf::from(git(&["rev-parse", "--show-toplevel"])?.trim_end_matches('\n'));
    // Without renames every record is "XY path".
    let status = git(&["status", "--porcelain=v1", "-z", "--untracked-files=all", "--no-renames"])?;
    Ok(status
        .split('\0')
        .filter_map(|record| Some((record.get(..2)?, record.get(3..)?)))
        .filter(|(state, file)| {
            let path = top.join(file);
            let is_new = state.contains('?') || state.contains('A');
            path.is_file() && ((is_new && has_secret_name(&path)) || contains_secret(&path))
        })
        .map(|(_, file)| file.to_string())
        .collect())
}

/// Count commits in a git revision range (e.g., "origin/main..HEAD")
fn git_rev_count(path_str: &str, range: &str) -> u32 {
    Command::new("git")
        .args(["-C", path_str, "rev-list", "--count", range])
        .output()
        .ok()
        .and_then(|o| {
            if o.status.success() {
                String::from_utf8_lossy(&o.stdout).trim().parse().ok()
            } else {
                None
            }
        })
        .unwrap_or(0)
}

/// Check if any file in a directory has one of the given extensions
fn has_extension_in_dir(dir: &Path, extensions: &[&str]) -> bool {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return false,
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            if extensions.contains(&ext) {
                return true;
            }
        }
        // Also check directory names (e.g., .xcodeproj)
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            for wanted_ext in extensions {
                if name.ends_with(&format!(".{}", wanted_ext)) {
                    return true;
                }
            }
        }
    }

    false
}

/// Get modification time of a directory (most recent file within depth=1)
fn get_dir_mtime(path: &Path) -> Option<i64> {
    let mut latest: Option<i64> = None;

    // First check the directory itself
    if let Ok(meta) = fs::metadata(path) {
        if let Ok(modified) = meta.modified() {
            if let Ok(duration) = modified.duration_since(UNIX_EPOCH) {
                latest = Some(duration.as_secs() as i64);
            }
        }
    }

    // Then check immediate children for a more recent mtime
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            if let Ok(meta) = entry.metadata() {
                if let Ok(modified) = meta.modified() {
                    if let Ok(duration) = modified.duration_since(UNIX_EPOCH) {
                        let ts = duration.as_secs() as i64;
                        if latest.is_none_or(|l| ts > l) {
                            latest = Some(ts);
                        }
                    }
                }
            }
        }
    }

    latest
}

/// Total size of the project's artifact folders.
pub fn artifact_size(project: &Path) -> u64 {
    let children = fs::read_dir(project).into_iter().flatten().flatten();
    children
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .chain([project.join("vendor/bundle")])
        .filter(|p| FileType::detect_artifact(p).is_some())
        .map(|p| calculate_dir_size(&p).0)
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn auto_commit_refuses_files_with_secrets() {
        let dir = tempdir().unwrap();
        let repo = dir.path();
        let git = |args: &[&str]| {
            let out = Command::new("git").arg("-C").arg(repo).args(args).output().unwrap();
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        git(&["init", "-q"]);
        git(&["config", "user.name", "Test"]);
        git(&["config", "user.email", "test@example.com"]);
        git(&["config", "commit.gpgsign", "false"]);
        fs::write(repo.join("main.rs"), "fn main() {}").unwrap();
        fs::create_dir(repo.join("my app")).unwrap();
        fs::write(repo.join("my app/.env"), "A=1").unwrap();

        let error = ProjectScanner::auto_commit(repo).unwrap_err().to_string();
        assert!(error.contains("my app/.env") && !error.contains("main.rs"), "{error}");
        assert_eq!(git(&["status", "--porcelain"]), "?? main.rs\n?? \"my app/\"", "nothing is staged");

        fs::write(repo.join(".gitignore"), ".env\n").unwrap();
        ProjectScanner::auto_commit(repo).unwrap();
        assert_eq!(git(&["ls-files"]), ".gitignore\nmain.rs");

        // A token pasted into a file that git already tracks.
        fs::write(repo.join("main.rs"), format!("let t = \"{}{}\";", "glpat-", "x1".repeat(12))).unwrap();
        assert!(ProjectScanner::auto_commit(repo).unwrap_err().to_string().contains("main.rs"));
        // A deleted file is no reason to stop.
        fs::remove_file(repo.join("main.rs")).unwrap();
        ProjectScanner::auto_commit(repo).unwrap();
    }

    #[test]
    fn test_detect_node_project() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("package.json"), "{}").unwrap();
        assert_eq!(ProjectType::detect(dir.path()), ProjectType::Node);
    }

    #[test]
    fn test_detect_rust_project() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("Cargo.toml"), "").unwrap();
        assert_eq!(ProjectType::detect(dir.path()), ProjectType::Rust);
    }

    #[test]
    fn test_detect_unknown_project() {
        let dir = tempdir().unwrap();
        assert_eq!(ProjectType::detect(dir.path()), ProjectType::Unknown);
    }

    #[test]
    fn test_scan_projects_empty() {
        let dir = tempdir().unwrap();
        let projects = ProjectScanner::scan_projects(&[dir.path().to_path_buf()], &[]);
        assert!(projects.is_empty());
    }

    #[test]
    fn test_scan_projects_with_node() {
        let dir = tempdir().unwrap();
        let project_dir = dir.path().join("my-app");
        fs::create_dir(&project_dir).unwrap();
        fs::write(project_dir.join("package.json"), "{}").unwrap();

        let projects = ProjectScanner::scan_projects(&[dir.path().to_path_buf()], &[]);
        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0].name, "my-app");
        assert_eq!(projects[0].project_type, ProjectType::Node);
    }

    #[test]
    fn test_scan_projects_skips_excluded() {
        let dir = tempdir().unwrap();
        // Two sibling Node projects; one is on the exclude list.
        let kept = dir.path().join("kept");
        fs::create_dir(&kept).unwrap();
        fs::write(kept.join("package.json"), "{}").unwrap();

        let skipped = dir.path().join("skipped");
        fs::create_dir(&skipped).unwrap();
        fs::write(skipped.join("package.json"), "{}").unwrap();

        let projects =
            ProjectScanner::scan_projects(&[dir.path().to_path_buf()], std::slice::from_ref(&skipped));
        assert_eq!(projects.len(), 1, "excluded project must not be listed");
        assert_eq!(projects[0].name, "kept");
    }
}

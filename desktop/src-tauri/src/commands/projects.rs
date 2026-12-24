//! Project management commands with background size scanning

use macpurge::{archive, ops, ArchiveStep};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter};

// ── Event payloads ───────────────────────────────

#[derive(Clone, serde::Serialize)]
pub struct ProjectSizePayload {
    pub path: String,
    pub size_bytes: u64,
    pub artifact_size: u64,
    pub last_commit_time: Option<i64>,
}

#[derive(Clone, serde::Serialize)]
pub struct GitStatusPayload {
    pub path: String,
    pub status: macpurge::GitStatus,
}

#[derive(Clone, serde::Serialize)]
pub struct PushRemoteResult {
    pub remote: String,
    pub success: bool,
    pub error: Option<String>,
}

#[derive(Clone, serde::Serialize)]
pub struct ArchiveProgressPayload {
    pub project_name: String,
    pub status: &'static str, // "compressing", "extracting", "deleting_source", "completed", "error"
    pub bytes_copied: u64,
    pub total_bytes: u64,
    pub error: Option<String>,
}

/// What an archive or restore run did. One failure does not stop the others.
#[derive(Default, serde::Serialize)]
pub struct ArchiveOutcome {
    pub done: Vec<String>,
    pub errors: Vec<ArchiveError>,
}

#[derive(serde::Serialize)]
pub struct ArchiveError {
    pub name: String,
    pub error: String,
}

#[derive(Clone, serde::Serialize)]
pub struct ArchiveStatusResponse {
    pub configured: bool,
    pub archive_path: Option<String>,
    pub exists: bool,
    pub total_size: u64,
    pub project_count: usize,
}

// ── Commands ─────────────────────────────────────

/// List all projects from configured project directories (fast, no sizes)
#[tauri::command]
pub async fn list_projects() -> Result<Vec<macpurge::ProjectInfo>, String> {
    tokio::task::spawn_blocking(|| {
        let config = macpurge::load_config().map_err(|e| e.to_string())?;
        let project_dirs = macpurge::get_project_dirs(&config);

        if project_dirs.is_empty() {
            return Ok(Vec::new());
        }

        let excluded = macpurge::get_excluded_dirs(&config);
        let projects = macpurge::ProjectScanner::scan_projects(&project_dirs, &excluded);
        Ok::<_, String>(projects)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// List all projects as a tree structure (groups + standalone projects)
#[tauri::command]
pub async fn list_projects_tree() -> Result<Vec<macpurge::ProjectTreeEntry>, String> {
    tokio::task::spawn_blocking(|| {
        let config = macpurge::load_config().map_err(|e| e.to_string())?;
        let project_dirs = macpurge::get_project_dirs(&config);

        if project_dirs.is_empty() {
            return Ok(Vec::new());
        }

        let excluded = macpurge::get_excluded_dirs(&config);
        let tree = macpurge::ProjectScanner::scan_projects_tree(&project_dirs, &excluded);
        Ok::<_, String>(tree)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Clone, serde::Serialize)]
pub struct GroupSizePayload {
    pub path: String,
    pub size_bytes: u64,
    pub artifact_size: u64,
}

/// Calculate size for a project group folder and emit event
#[tauri::command]
pub async fn calculate_group_size(app: AppHandle, path: String) -> Result<(), String> {
    let app = app.clone();
    tokio::task::spawn_blocking(move || {
        let path_buf = PathBuf::from(&path);
        if !path_buf.exists() {
            return Err("Path does not exist".to_string());
        }

        let (total_size, _) = macpurge::calculate_dir_size(&path_buf);

        // Sum artifact sizes across child projects
        let children = std::fs::read_dir(&path_buf).into_iter().flatten().flatten();
        let total_artifact_size = children
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .map(|p| macpurge::artifact_size(&p))
            .sum();

        let _ = app.emit("group-size-calculated", GroupSizePayload {
            path,
            size_bytes: total_size,
            artifact_size: total_artifact_size,
        });

        Ok::<_, String>(())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Calculate size for a single project and emit event
#[tauri::command]
pub async fn calculate_project_size(app: AppHandle, path: String) -> Result<(), String> {
    let app = app.clone();
    tokio::task::spawn_blocking(move || {
        let path_buf = PathBuf::from(&path);
        if !path_buf.exists() {
            return Err("Path does not exist".to_string());
        }

        let (size, artifact_size) = macpurge::ProjectScanner::calculate_project_size(&path_buf);
        let commit_time = macpurge::ProjectScanner::get_last_commit_time(&path_buf);

        let _ = app.emit("project-size-calculated", ProjectSizePayload {
            path,
            size_bytes: size,
            artifact_size,
            last_commit_time: commit_time,
        });

        Ok::<_, String>(())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Run `job` for every path, report progress as events and collect the results.
fn run_archive_jobs(
    app: &AppHandle,
    paths: Vec<String>,
    job: impl Fn(&Path, archive::OnStep) -> anyhow::Result<()>,
) -> ArchiveOutcome {
    let mut outcome = ArchiveOutcome::default();
    for path in paths {
        let name = Path::new(&path)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path.clone());
        let emit = |status, bytes_copied, total_bytes, error| {
            let payload = ArchiveProgressPayload {
                project_name: name.clone(),
                status,
                bytes_copied,
                total_bytes,
                error,
            };
            let _ = app.emit("archive-progress", payload);
        };
        let result = job(Path::new(&path), &|step, done, total| {
            let status = match step {
                ArchiveStep::Compressing => "compressing",
                ArchiveStep::Extracting => "extracting",
                ArchiveStep::MovingToTrash => "deleting_source",
            };
            emit(status, done, total, None);
        });
        match result {
            Ok(()) => {
                emit("completed", 0, 0, None);
                outcome.done.push(path);
            }
            Err(e) => {
                let error = format!("{e:#}");
                emit("error", 0, 0, Some(error.clone()));
                outcome.errors.push(ArchiveError { name, error });
            }
        }
    }
    outcome
}

/// Archive the selected projects. See [`macpurge::archive`].
#[tauri::command]
pub async fn archive_projects(app: AppHandle, paths: Vec<String>) -> Result<ArchiveOutcome, String> {
    tokio::task::spawn_blocking(move || {
        let archive_dir = ops::archive_dir().map_err(|e| e.to_string())?;
        let config = macpurge::load_config().map_err(|e| e.to_string())?;
        let skip_artifacts = config.archive.clean_artifacts_before_archive;
        Ok(run_archive_jobs(&app, paths, |path, on_step| {
            archive::archive_project(&archive_dir, path, skip_artifacts, on_step).map(|_| ())
        }))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// List archived projects whose archive still exists
#[tauri::command]
pub async fn list_archived_projects() -> Result<Vec<macpurge::ArchivedProjectEntry>, String> {
    let config = macpurge::load_config().map_err(|e| e.to_string())?;
    match config.archive_dir.as_ref().map(macpurge::expand_path) {
        Some(dir) if dir.exists() => existing_archives(&dir),
        _ => Ok(Vec::new()),
    }
}

fn existing_archives(archive_dir: &Path) -> Result<Vec<macpurge::ArchivedProjectEntry>, String> {
    let mut entries = archive::load_manifest(archive_dir).map_err(|e| format!("{e:#}"))?.entries;
    entries.retain(|e| e.archived_path.exists());
    Ok(entries)
}

/// Restore archived projects to their original location
#[tauri::command]
pub async fn restore_projects(app: AppHandle, archived_paths: Vec<String>) -> Result<ArchiveOutcome, String> {
    tokio::task::spawn_blocking(move || {
        let archive_dir = ops::archive_dir().map_err(|e| e.to_string())?;
        Ok(run_archive_jobs(&app, archived_paths, |path, on_step| {
            archive::restore_project(&archive_dir, path, on_step).map(|_| ())
        }))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Get archive directory status
#[tauri::command]
pub async fn get_archive_status() -> Result<ArchiveStatusResponse, String> {
    let config = macpurge::load_config().map_err(|e| e.to_string())?;

    let archive_path = config
        .archive_dir
        .as_ref()
        .map(|p| macpurge::expand_path(p));

    let (exists, total_size, project_count) = match &archive_path {
        Some(p) if p.exists() => {
            let archives = existing_archives(p)?;
            (true, archives.iter().map(|e| e.size_bytes).sum(), archives.len())
        }
        _ => (false, 0, 0),
    };

    Ok(ArchiveStatusResponse {
        configured: config.archive_dir.is_some(),
        archive_path: archive_path.map(|p| p.display().to_string()),
        exists,
        total_size,
        project_count,
    })
}

/// Get archive configuration
#[tauri::command]
pub async fn get_archive_config() -> Result<ArchiveConfigResponse, String> {
    let config = macpurge::load_config().map_err(|e| e.to_string())?;
    Ok(ArchiveConfigResponse {
        scan_batch_size: config.archive.scan_batch_size,
        clean_artifacts_before_archive: config.archive.clean_artifacts_before_archive,
    })
}

/// Save archive configuration
#[tauri::command]
pub async fn save_archive_config(archive_config: ArchiveConfigInput) -> Result<(), String> {
    let mut config = macpurge::load_config().map_err(|e| e.to_string())?;
    config.archive.scan_batch_size = archive_config.scan_batch_size;
    config.archive.clean_artifacts_before_archive = archive_config.clean_artifacts_before_archive;
    macpurge::save_config(&config).map_err(|e| e.to_string())
}

#[derive(Clone, serde::Serialize)]
pub struct ArchiveConfigResponse {
    pub scan_batch_size: usize,
    pub clean_artifacts_before_archive: bool,
}

#[derive(Clone, serde::Deserialize)]
pub struct ArchiveConfigInput {
    pub scan_batch_size: usize,
    pub clean_artifacts_before_archive: bool,
}

// ── Project management actions ───────────────────

/// Remove a project folder. It goes to the Trash unless the user turned that off.
#[tauri::command]
pub async fn delete_project(path: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let path = PathBuf::from(path);
        if !path.is_dir() {
            return Err("Project folder not found".to_string());
        }
        macpurge::remove_path(&path, false, ops::use_trash())
            .map(|_| ())
            .map_err(|e| format!("Failed to delete project: {e:#}"))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Open a project folder in Finder (macOS)
#[tauri::command]
pub async fn open_project_in_finder(path: String) -> Result<(), String> {
    let path_buf = PathBuf::from(&path);
    if !path_buf.exists() {
        return Err("Path does not exist".to_string());
    }
    std::process::Command::new("open")
        .arg(&path)
        .spawn()
        .map_err(|e| format!("Failed to open Finder: {}", e))?;
    Ok(())
}

// ── Git status & actions ────────────────────────

/// Check git status for a project and emit event
#[tauri::command]
pub async fn check_git_status(app: AppHandle, path: String) -> Result<(), String> {
    let app = app.clone();
    tokio::task::spawn_blocking(move || {
        let path_buf = PathBuf::from(&path);
        if !path_buf.exists() {
            return Err("Path does not exist".to_string());
        }

        if let Some(status) = macpurge::ProjectScanner::get_git_status(&path_buf) {
            let _ = app.emit("project-git-status", GitStatusPayload {
                path,
                status,
            });
        }

        Ok::<_, String>(())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Auto-commit all changes in a project
#[tauri::command]
pub async fn auto_commit_project(path: String) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        let path_buf = PathBuf::from(&path);
        macpurge::ProjectScanner::auto_commit(&path_buf).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Push to a specific remote
#[tauri::command]
pub async fn push_project(path: String, remote: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let path_buf = PathBuf::from(&path);
        macpurge::ProjectScanner::push_to_remote(&path_buf, &remote).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Push to all remotes
#[tauri::command]
pub async fn push_project_all(path: String) -> Result<Vec<PushRemoteResult>, String> {
    tokio::task::spawn_blocking(move || {
        let path_buf = PathBuf::from(&path);
        let results = macpurge::ProjectScanner::push_to_all_remotes(&path_buf)
            .map_err(|e| e.to_string())?;

        Ok::<_, String>(results
            .into_iter()
            .map(|(remote, result)| PushRemoteResult {
                remote,
                success: result.is_ok(),
                error: result.err(),
            })
            .collect())
    })
    .await
    .map_err(|e| e.to_string())?
}

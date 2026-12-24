//! Application management commands

use std::path::{Path, PathBuf};

use macpurge::{AppInfo, ApplicationScanner};

/// List installed applications.
///
/// Runs on a blocking thread (via spawn_blocking) so the disk walk never stalls
/// the async runtime / main thread, which on macOS would freeze the WebView and
/// delay the page transition.
#[tauri::command]
pub async fn list_apps() -> Result<Vec<AppInfo>, String> {
    tokio::task::spawn_blocking(|| ApplicationScanner::list_apps().map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

/// Get data and cache sizes for a specific app (can be slow — call per-app)
#[tauri::command]
pub async fn get_app_sizes(path: PathBuf) -> Result<AppSizesResult, String> {
    tokio::task::spawn_blocking(move || {
        let (data_size_bytes, cache_size_bytes) = ApplicationScanner::get_app_sizes(&path);
        AppSizesResult { data_size_bytes, cache_size_bytes }
    })
    .await
    .map_err(|e| e.to_string())
}

/// Move an application bundle to the macOS Trash (reversible).
///
/// Takes the exact bundle path (e.g. `/Applications/Docker.app`) rather than a
/// name, so there is no fuzzy/substring matching that could trash the wrong
/// thing. Only a path that `list_apps` returns is accepted.
#[tauri::command]
pub async fn trash_app(path: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let app = ApplicationScanner::find_app(&path).map_err(|e| e.to_string())?;
        if app != Path::new(&path) {
            return Err(format!("Not the path of an application: {}", path));
        }
        macpurge::validate_delete_target(&app).map_err(|e| e.to_string())?;
        trash::delete(&app).map_err(|e| format!("Failed to move to Trash: {}", e))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(serde::Serialize)]
pub struct AppSizesResult {
    pub data_size_bytes: u64,
    pub cache_size_bytes: u64,
}

//! Application management commands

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
pub async fn get_app_sizes(
    app_name: String,
    bundle_id: Option<String>,
) -> Result<AppSizesResult, String> {
    tokio::task::spawn_blocking(move || {
        let (data_size, cache_size) =
            ApplicationScanner::get_app_sizes(&app_name, bundle_id.as_deref());
        Ok(AppSizesResult {
            app_name,
            data_size_bytes: data_size,
            cache_size_bytes: cache_size,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Move an application bundle to the macOS Trash (reversible).
///
/// Takes the exact bundle path (e.g. `/Applications/Docker.app`) rather than a
/// name, so there is no fuzzy/substring matching that could trash the wrong
/// thing. Only `.app` bundles under an `Applications` directory are accepted.
#[tauri::command]
pub fn trash_app(path: String) -> Result<(), String> {
    let p = std::path::Path::new(&path);

    if !p.exists() {
        return Err(format!("Path does not exist: {}", path));
    }
    if p.extension().and_then(|e| e.to_str()) != Some("app") {
        return Err(format!("Refusing to trash non-.app path: {}", path));
    }
    if !path.contains("/Applications/") {
        return Err(format!("Refusing to trash path outside Applications: {}", path));
    }

    trash::delete(p).map_err(|e| format!("Failed to move to Trash: {}", e))
}

#[derive(serde::Serialize)]
pub struct AppSizesResult {
    pub app_name: String,
    pub data_size_bytes: u64,
    pub cache_size_bytes: u64,
}
//! System scanning and cleaning commands

use macpurge::{ops, CleanResult, SystemScanResult, SystemScanner};

/// Runs on a blocking thread so the disk walk never stalls the async runtime /
/// main thread (which on macOS would freeze the WebView and the page transition).
#[tauri::command]
pub async fn scan_system() -> Result<SystemScanResult, String> {
    tokio::task::spawn_blocking(|| SystemScanner::new().scan_all().map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn clean_system_category(category: String) -> Result<CleanResult, String> {
    tokio::task::spawn_blocking(move || {
        ops::parse_system_category(&category).and_then(|kind| ops::clean_system(kind, false, None))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

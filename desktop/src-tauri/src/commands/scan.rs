//! Scanning commands

use macpurge::ops::{self, DevFilter};
use macpurge::ScanResult;

/// Scan project directories from config for dev artifacts
#[tauri::command]
pub async fn scan_dev() -> Result<Vec<ScanResult>, String> {
    tokio::task::spawn_blocking(|| {
        ops::project_dirs()?.iter().map(|dir| ops::scan_dev(dir, &DevFilter::default())).collect::<anyhow::Result<_>>()
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

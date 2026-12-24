//! Package manager scanning commands

use macpurge::{PackageScanResult, PackageScanner};

/// Scan all package managers.
///
/// Runs on a blocking thread so the disk walk never stalls the async runtime /
/// main thread (which on macOS would freeze the WebView and the page transition).
#[tauri::command]
pub async fn scan_packages() -> Result<PackageScanResult, String> {
    tokio::task::spawn_blocking(|| PackageScanner::new().scan_all().map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

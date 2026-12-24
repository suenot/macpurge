//! AI / neural-network model scanning commands.

use macpurge::{AiModelScanResult, AiModelScanner};

/// Runs on a blocking thread so the disk walk never stalls the async runtime /
/// main thread (which on macOS would freeze the WebView and the page transition).
#[tauri::command]
pub async fn scan_ai_models() -> Result<AiModelScanResult, String> {
    tokio::task::spawn_blocking(|| AiModelScanner::new().scan_all().map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

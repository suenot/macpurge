//! Disk information commands

use macpurge::DiskInfo;

/// Get all user-accessible disks with type classification
#[tauri::command]
pub async fn get_user_disks() -> Result<Vec<DiskInfo>, String> {
    super::blocking(macpurge::get_user_disks).await
}

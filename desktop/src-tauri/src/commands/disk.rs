//! Disk information commands

use macpurge::DiskInfo;

/// Get all user-accessible disks with type classification
#[tauri::command]
pub fn get_user_disks() -> Result<Vec<DiskInfo>, String> {
    macpurge::get_user_disks().map_err(|e| e.to_string())
}

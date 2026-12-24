//! Tauri commands for MacPurge
//!
//! All commands are exposed to the frontend via Tauri IPC.

pub mod disk;
pub mod scan;
pub mod clean;
pub mod config;
pub mod apps;
pub mod packages;
pub mod system;
pub mod devtools;
pub mod ai_models;
pub mod schedule;
pub mod projects;
pub mod usage;
pub mod permissions;
pub mod cli_install;

/// Run blocking work (disk, launchd, child processes) off the main thread, so the
/// window does not freeze.
pub(crate) async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> anyhow::Result<T> + Send + 'static,
) -> Result<T, String> {
    match tokio::task::spawn_blocking(work).await {
        Ok(result) => result.map_err(|e| format!("{e:#}")),
        Err(e) => Err(e.to_string()),
    }
}

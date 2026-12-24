//! Schedule commands

use anyhow::{bail, Context};
use macpurge::{
    disable_schedule, enable_schedule, get_schedule_status, run_tasks, ScheduleRunResult, ScheduleStatus,
    ScheduleTasks,
};
use tauri::AppHandle;

use super::{blocking, cli_install::bundled_cli};

#[tauri::command]
pub async fn get_schedule_status_cmd() -> Result<ScheduleStatus, String> {
    blocking(get_schedule_status).await
}

/// The schedule runs the bundled command line tool: the program of this process is
/// the desktop app, and launchd would only open its window.
#[tauri::command]
pub async fn enable_schedule_cmd(app: AppHandle, cron: String, tasks: ScheduleTasks) -> Result<(), String> {
    blocking(move || {
        let cli = bundled_cli(&app).context("This build does not include the command line tool that runs the schedule")?;
        // macOS starts a downloaded app from a temporary folder until it is moved.
        if cli.to_string_lossy().contains("/AppTranslocation/") {
            bail!("Move MacPurge to the Applications folder and open it from there first");
        }
        enable_schedule(&cron, &tasks, &cli)
    })
    .await
}

#[tauri::command]
pub async fn disable_schedule_cmd() -> Result<(), String> {
    blocking(disable_schedule).await
}

/// Run the given tasks now, whether they are saved in the schedule or not.
#[tauri::command]
pub async fn run_schedule_now(tasks: ScheduleTasks) -> Result<ScheduleRunResult, String> {
    blocking(move || run_tasks(&tasks)).await
}

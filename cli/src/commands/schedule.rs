//! `macpurge schedule`: cleanup that launchd runs on its own.

use anyhow::Result;
use clap::Subcommand;
use colored::Colorize;
use macpurge::{
    disable_schedule, enable_schedule, get_launch_agent_path, get_schedule_status, run_scheduled_tasks, ScheduleTasks,
};

use super::output::{info, report, success};

#[derive(Subcommand)]
pub enum ScheduleCommand {
    /// Enable scheduled cleanup
    Enable {
        /// Schedule: daily, weekly, monthly, or cron expression (e.g. "0 3 * * *")
        #[arg(default_value = "daily")]
        cron: String,
    },

    /// Disable scheduled cleanup
    Disable,

    /// Show schedule status
    Status,

    /// Run scheduled tasks now
    RunNow,
}

pub fn schedule(action: ScheduleCommand) -> Result<()> {
    match action {
        ScheduleCommand::Enable { cron } => {
            let tasks = ScheduleTasks {
                clean_dev: true,
                clean_packages: true,
                clean_docker: true,
                clean_system: true,
                clean_browsers: true,
                empty_trash: true,
            };

            enable_schedule(&cron, &tasks)?;
            success(&format!("Schedule enabled: {}", cron));
            println!("LaunchAgent installed at: {}", get_launch_agent_path()?.display());
        }

        ScheduleCommand::Disable => {
            disable_schedule()?;
            success("Schedule disabled and LaunchAgent removed.");
        }

        ScheduleCommand::Status => {
            let status = get_schedule_status()?;

            println!("\n{} Schedule Status:\n", "⏰".cyan());
            println!("  Enabled:      {}", if status.enabled { "Yes".green() } else { "No".red() });
            println!("  Schedule:     {}", status.cron);
            println!("  Plist:        {}", status.plist_path);
            println!("  Plist exists: {}", status.plist_exists);
            println!("  Loaded:       {}", status.is_loaded);

            println!("\n  {}", "Tasks:".cyan());
            println!("    Dev artifacts:    {}", status.tasks.clean_dev);
            println!("    Package caches:   {}", status.tasks.clean_packages);
            println!("    Docker:           {}", status.tasks.clean_docker);
            println!("    System caches:    {}", status.tasks.clean_system);
            println!("    Browser caches:   {}", status.tasks.clean_browsers);
            println!("    Empty trash:      {}", status.tasks.empty_trash);

            if let Some(last_run) = &status.last_run {
                println!("\n  Last run: {}", last_run);
            }
            println!();
        }

        ScheduleCommand::RunNow => {
            info("Running scheduled tasks...");
            let run = run_scheduled_tasks()?;
            println!("Tasks: {}", run.tasks_run.join(", "));
            report(&run.result, false)?;
        }
    }

    Ok(())
}

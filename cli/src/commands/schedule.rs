//! `macpurge schedule`: cleanup that launchd runs on its own.

use anyhow::Result;
use clap::{Subcommand, ValueEnum};
use colored::Colorize;
use macpurge::{
    disable_schedule, enable_schedule, get_launch_agent_path, get_schedule_status, run_scheduled_tasks, task_names,
    ScheduleTasks,
};

use super::output::{confirm, info, report, success};

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Task {
    /// Build artifacts of projects not changed for a month
    Dev,
    /// Package manager caches
    Packages,
    /// Dangling Docker images and the build cache
    Docker,
    /// Log files
    Logs,
    /// Browser caches
    Browsers,
    /// Everything in the Trash, for good
    Trash,
}

#[derive(Subcommand)]
pub enum ScheduleCommand {
    /// Enable scheduled cleanup
    Enable {
        /// daily, weekly, monthly or a cron expression such as "30 2 * * 1" [default: the last one, or weekly]
        cron: Option<String>,

        /// What to clean, separated by commas [default: the last choice, or dev,packages]
        #[arg(long, value_enum, value_delimiter = ',')]
        tasks: Vec<Task>,

        /// Enable without asking
        #[arg(short, long)]
        yes: bool,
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
        ScheduleCommand::Enable { cron, tasks, yes } => {
            let last = get_schedule_status()?;
            let cron = cron.unwrap_or(last.cron);
            let tasks = if tasks.is_empty() { last.tasks } else { chosen(&tasks) };

            println!("Schedule: {cron}");
            println!("Tasks:    {}", task_names(&tasks).join(", "));
            if !yes && !confirm("Clean these on schedule, without asking each time?") {
                info("Cancelled.");
                return Ok(());
            }

            enable_schedule(&cron, &tasks, &std::env::current_exe()?)?;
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

            println!("  Tasks:        {}", task_names(&status.tasks).join(", "));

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

fn chosen(tasks: &[Task]) -> ScheduleTasks {
    ScheduleTasks {
        clean_dev: tasks.contains(&Task::Dev),
        clean_packages: tasks.contains(&Task::Packages),
        clean_docker: tasks.contains(&Task::Docker),
        clean_system: tasks.contains(&Task::Logs),
        clean_browsers: tasks.contains(&Task::Browsers),
        empty_trash: tasks.contains(&Task::Trash),
    }
}

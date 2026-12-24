//! macpurge - CLI tool for cleaning macOS disk space

use anyhow::Result;
use clap::{CommandFactory, Parser, Subcommand};
use std::io::IsTerminal;

mod commands;
mod tui;

use commands::{apps, clean, config, projects, scan, schedule, usage};

#[derive(Parser)]
#[command(name = "macpurge")]
#[command(author = "Evgeny <github.com/suenot>")]
#[command(version)]
#[command(about = "CLI tool for cleaning macOS disk space", long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Scan a directory for cleanable items
    Scan(scan::ScanArgs),

    /// Scan project directories from config for dev artifacts
    ScanDev(scan::ScanDevArgs),

    /// Scan package manager caches (npm, cargo, pip, brew, etc.)
    ScanPackages(scan::ScanPackagesArgs),

    /// Scan system caches, logs, trash, downloads, and more
    ScanSystem(scan::FormatArg),

    /// Scan development tools (Xcode, Android Studio, Docker, VMs)
    ScanDevtools(scan::ScanToolArgs),

    /// Scan AI/ML model artifacts (Ollama, LM Studio, Hugging Face, ComfyUI)
    ScanAi(scan::ScanToolArgs),

    /// Show disk usage information
    Disks,

    /// Show what takes disk space as a size tree (like the Disk Usage view)
    Usage(usage::UsageArgs),

    /// Clean what the scans find, or any path you name
    Clean {
        #[command(subcommand)]
        target: clean::CleanTarget,
    },

    /// Manage applications
    Apps {
        #[command(subcommand)]
        action: apps::AppsAction,
    },

    /// Manage projects: list, git status, commit, push, archive, restore, delete
    Projects {
        #[command(subcommand)]
        action: projects::ProjectsAction,
    },

    /// Manage scheduled cleanup
    Schedule {
        #[command(subcommand)]
        action: schedule::ScheduleCommand,
    },

    /// Show or change the configuration
    Config(config::ConfigArgs),

    /// Open the interactive terminal UI (default when run in a terminal)
    Tui,
}

fn main() -> Result<()> {
    let command = match Cli::parse().command {
        Some(command) => command,
        None if std::io::stdout().is_terminal() && std::io::stdin().is_terminal() => Commands::Tui,
        None => {
            Cli::command().print_help()?;
            return Ok(());
        }
    };

    match command {
        Commands::Scan(args) => scan::scan(args),
        Commands::ScanDev(args) => scan::dev(args),
        Commands::ScanPackages(args) => scan::packages(args),
        Commands::ScanSystem(args) => scan::system(args),
        Commands::ScanDevtools(args) => scan::devtools(args),
        Commands::ScanAi(args) => scan::ai(args),
        Commands::Disks => scan::disks(),
        Commands::Usage(args) => usage::usage(args),
        Commands::Clean { target } => clean::clean(target),
        Commands::Apps { action } => apps::apps(action),
        Commands::Projects { action } => projects::projects(action),
        Commands::Schedule { action } => schedule::schedule(action),
        Commands::Config(args) => config::config(args),
        Commands::Tui => tui::run(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_are_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn a_size_that_cannot_be_read_is_an_error() {
        assert!(Cli::try_parse_from(["macpurge", "scan", "--min-size", "100MB"]).is_ok());
        assert!(Cli::try_parse_from(["macpurge", "scan", "--min-size", "lots"]).is_err());
    }

    #[test]
    fn deleting_ai_models_needs_a_model() {
        assert!(Cli::try_parse_from(["macpurge", "clean", "ai"]).is_err());
        assert!(Cli::try_parse_from(["macpurge", "clean", "ai", "--model", "llama"]).is_ok());
    }
}

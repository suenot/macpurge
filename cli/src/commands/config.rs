//! `macpurge config`: show and change the configuration.

use anyhow::Result;
use clap::Args;
use colored::Colorize;
use macpurge::{expand_path, get_config_path, init_config, load_config, ops, save_config};
use std::path::PathBuf;

use super::output::{confirm, info, success, warn};

#[derive(Args)]
pub struct ConfigArgs {
    /// Add a project directory
    #[arg(long, value_parser = parse_dir)]
    add_dir: Option<PathBuf>,

    /// Remove a project directory
    #[arg(long, value_parser = parse_dir)]
    remove_dir: Option<PathBuf>,

    /// Show current configuration
    #[arg(long)]
    show: bool,

    /// Initialize default configuration
    #[arg(long)]
    init: bool,

    /// Set the archive directory for archived projects
    #[arg(long, value_parser = parse_dir)]
    archive_dir: Option<PathBuf>,

    /// Clear the archive directory
    #[arg(long, conflicts_with = "archive_dir")]
    clear_archive_dir: bool,

    /// Add a directory to the global exclude list
    #[arg(long, value_parser = parse_dir)]
    exclude: Option<PathBuf>,

    /// Remove a directory from the global exclude list
    #[arg(long, value_parser = parse_dir)]
    unexclude: Option<PathBuf>,
}

/// The config is read from any working directory, so a relative path is stored as an
/// absolute one. "~" stays as it is.
fn parse_dir(text: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(text);
    if path.starts_with("~") {
        return Ok(path);
    }
    std::path::absolute(&path).map_err(|e| e.to_string())
}

pub fn config(args: ConfigArgs) -> Result<()> {
    let ConfigArgs { add_dir, remove_dir, show, init, archive_dir, clear_archive_dir, exclude, unexclude } = args;

    let extra_change = archive_dir.is_some() || clear_archive_dir || exclude.is_some() || unexclude.is_some();
    if let Some(dir) = archive_dir {
        ops::set_archive_dir(Some(dir.clone()))?;
        success(&format!("Archive directory set to {}", dir.display()));
    }
    if clear_archive_dir {
        ops::set_archive_dir(None)?;
        success("Archive directory cleared");
    }
    if let Some(dir) = exclude {
        if ops::update_excluded_dir(&dir, true)? {
            success(&format!("Excluded {}", dir.display()));
        } else {
            info("Directory is already excluded.");
        }
    }
    if let Some(dir) = unexclude {
        if ops::update_excluded_dir(&dir, false)? {
            success(&format!("No longer excluded: {}", dir.display()));
        } else {
            warn("Directory not found in the exclude list.");
        }
    }
    if extra_change && add_dir.is_none() && remove_dir.is_none() && !show && !init {
        return Ok(());
    }

    if init {
        let config_path = get_config_path()?;
        if config_path.exists() {
            warn("Configuration file already exists.");
            if !confirm("Overwrite with defaults?") {
                return Ok(());
            }
        }
        init_config()?;
        success(&format!("Configuration initialized at {}", config_path.display()));
        return Ok(());
    }

    let mut config = load_config()?;
    let mut modified = false;

    if let Some(ref dir) = add_dir {
        let expanded = expand_path(dir);
        if !config.project_dirs.contains(dir) && !config.project_dirs.contains(&expanded) {
            config.project_dirs.push(dir.clone());
            modified = true;
            success(&format!("Added project directory: {}", dir.display()));
        } else {
            info("Directory already in config.");
        }
    }

    if let Some(ref dir) = remove_dir {
        let expanded = expand_path(dir);
        let before_len = config.project_dirs.len();
        config.project_dirs.retain(|p| p != dir && p != &expanded);
        if config.project_dirs.len() < before_len {
            modified = true;
            success(&format!("Removed project directory: {}", dir.display()));
        } else {
            warn("Directory not found in config.");
        }
    }

    if modified {
        save_config(&config)?;
    }

    if show || (!modified && add_dir.is_none() && remove_dir.is_none()) {
        let config_path = get_config_path()?;
        println!("\n{} {}\n", "Config file:".cyan().bold(), config_path.display());

        println!("{}", "Project directories:".cyan());
        if config.project_dirs.is_empty() {
            println!("  (none configured)");
        } else {
            for dir in &config.project_dirs {
                let expanded = expand_path(dir);
                let exists = expanded.exists();
                let status = if exists {
                    "✓".green()
                } else {
                    "✗".red()
                };
                println!("  {} {}", status, dir.display());
            }
        }

        println!("\n{}", "Scan settings:".cyan());
        println!("  Max depth: {}", config.scan.max_depth);
        println!("  Include hidden: {}", config.scan.include_hidden);

        println!("\n{}", "Cleanup settings:".cyan());
        println!("  Confirm before delete: {}", config.cleanup.confirm_before_delete);
        println!("  Use trash: {}", config.cleanup.use_trash);

        if let Some(schedule) = &config.schedule {
            println!("\n{}", "Schedule:".cyan());
            println!("  Enabled: {}", schedule.enabled);
            println!("  Cron: {}", schedule.cron);
        }

        println!();
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_directories_are_stored_as_absolute() {
        assert!(parse_dir("projects").unwrap().is_absolute());
        assert_eq!(parse_dir("~/projects").unwrap(), PathBuf::from("~/projects"));
        assert_eq!(parse_dir("/code").unwrap(), PathBuf::from("/code"));
    }
}

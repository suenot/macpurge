//! `macpurge projects`: sizes, git, archive and removal of whole projects.

use anyhow::{bail, Result};
use clap::Subcommand;
use colored::Colorize;
use macpurge::ops;
use macpurge::utils::format_size;
use macpurge::{get_excluded_dirs, get_size, load_config, ProjectInfo, ProjectScanner};
use std::path::{Path, PathBuf};

use super::clean::{clean_items, CleanFlags};
use super::output::confirm;
use super::scan::{Format, FormatArg};

#[derive(Subcommand)]
pub enum ProjectsAction {
    /// List projects from configured directories with sizes and git state
    List(FormatArg),
    /// Git status of one project (or all projects when no path is given)
    Status { path: Option<PathBuf> },
    /// Stage everything and commit with an automatic message
    Commit { path: PathBuf },
    /// Push to a remote (all remotes when --remote is omitted)
    Push {
        path: PathBuf,
        #[arg(long)]
        remote: Option<String>,
    },
    /// Archive projects into the configured archive directory
    Archive {
        #[arg(required = true)]
        paths: Vec<PathBuf>,
        #[command(flatten)]
        flags: CleanFlags,
    },
    /// List archived projects
    Archives,
    /// Restore an archived project by project name or archive file name
    Restore { name: String },
    /// Remove a project with everything in it
    Delete {
        path: PathBuf,
        #[command(flatten)]
        flags: CleanFlags,
    },
}

/// Every project in the configured directories
fn configured_projects() -> Result<Vec<ProjectInfo>> {
    let excluded = get_excluded_dirs(&load_config()?);
    Ok(ProjectScanner::scan_projects(&ops::project_dirs()?, &excluded))
}

fn print_git(path: &Path) {
    match ProjectScanner::get_git_status(path) {
        None => println!("  {} not a git repository", "-".dimmed()),
        Some(s) => {
            let branch = s.current_branch.clone().unwrap_or_else(|| "(detached)".into());
            let dirty = if s.has_uncommitted {
                format!("{} uncommitted", s.uncommitted_count).yellow().to_string()
            } else {
                "clean".green().to_string()
            };
            println!("  branch {}  {}", branch.bold(), dirty);
            for r in &s.remotes {
                println!("    {} ahead {} behind {}  {}", r.name, r.ahead, r.behind, r.url.dimmed());
            }
        }
    }
}

pub fn projects(action: ProjectsAction) -> Result<()> {
    match action {
        ProjectsAction::List(format) => {
            let mut projects = configured_projects()?;
            for p in projects.iter_mut() {
                let (size, artifacts) = ProjectScanner::calculate_project_size(&p.path);
                p.size_bytes = Some(size);
                p.artifact_size = Some(artifacts);
            }
            projects.sort_by_key(|p| std::cmp::Reverse(p.size_bytes.unwrap_or(0)));
            if format.output == Format::Json {
                println!("{}", serde_json::to_string_pretty(&projects)?);
                return Ok(());
            }
            for p in &projects {
                println!(
                    "{:>10} {:>10}  {:<8} {}  {}",
                    format_size(p.size_bytes.unwrap_or(0)).bold(),
                    format_size(p.artifact_size.unwrap_or(0)).truecolor(245, 158, 11),
                    p.project_type.display_name(),
                    p.name,
                    p.path.display().to_string().dimmed()
                );
            }
            println!("\n{} projects (columns: total, cleanable artifacts)", projects.len());
        }
        ProjectsAction::Status { path } => {
            let paths = match path {
                Some(p) => vec![p],
                None => configured_projects()?.into_iter().filter(|p| p.has_git).map(|p| p.path).collect(),
            };
            for p in paths {
                println!("{}", p.display().to_string().bold());
                print_git(&p);
            }
        }
        ProjectsAction::Commit { path } => {
            let msg = ProjectScanner::auto_commit(&path)?;
            println!("{} {}", "Committed:".green().bold(), msg);
        }
        ProjectsAction::Push { path, remote } => match remote {
            Some(r) => {
                ProjectScanner::push_to_remote(&path, &r)?;
                println!("{} {}", "Pushed to".green().bold(), r);
            }
            None => {
                let mut failed = 0;
                for (name, res) in ProjectScanner::push_to_all_remotes(&path)? {
                    match res {
                        Ok(()) => println!("{} {}", "pushed".green(), name),
                        Err(e) => {
                            failed += 1;
                            eprintln!("{} {}: {}", "failed".red(), name, e);
                        }
                    }
                }
                if failed > 0 {
                    bail!("{failed} remote(s) did not accept the push");
                }
            }
        },
        ProjectsAction::Archive { paths, flags } => {
            for p in &paths {
                if flags.dry_run {
                    println!("Would archive {}", p.display());
                    continue;
                }
                if !flags.yes && !confirm(&format!("Archive {} (source goes to the Trash)?", p.display())) {
                    continue;
                }
                let e = ops::archive_project(p)?;
                println!("{} {} -> {} ({})", "Archived".green().bold(), e.name, e.archived_path.display(), format_size(e.size_bytes));
            }
        }
        ProjectsAction::Archives => {
            let list = ops::list_archives()?;
            for e in &list {
                let file = e.archived_path.file_name().unwrap_or_default().to_string_lossy();
                println!("{:>10}  {}  {}", format_size(e.size_bytes), file.bold(), e.original_path.display().to_string().dimmed());
            }
            println!("\n{} archived project(s)", list.len());
        }
        ProjectsAction::Restore { name } => {
            let dest = ops::restore_archive(&name)?;
            println!("{} {}", "Restored to".green().bold(), dest.display());
        }
        ProjectsAction::Delete { path, flags } => {
            let size = get_size(&path);
            clean_items(vec![(path, size)], flags)?;
        }
    }
    Ok(())
}

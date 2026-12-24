//! `macpurge clean`: everything that removes things.
//!
//! Each command collects a list, shows it, asks once, and removes exactly that list.

use anyhow::{bail, Result};
use clap::{Args, Subcommand, ValueEnum};
use macpurge::ops::{self, DevFilter, DevKind};
use macpurge::utils::format_size;
use macpurge::{docker, get_size, system_items, AiModelPath, AiModelScanner, DevToolScanner};
use std::path::PathBuf;

use super::output::{confirm, info, report};
use super::scan::parse_min_size;

/// How many items to list before a question; a dry run lists all of them.
const SHOWN_ITEMS: usize = 30;

#[derive(Args, Clone, Copy)]
pub struct CleanFlags {
    /// Show what would be removed, remove nothing
    #[arg(long, short = 'n')]
    pub dry_run: bool,

    /// Do not ask for confirmation
    #[arg(long, short = 'y')]
    pub yes: bool,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum DevType {
    NodeModules,
    Venv,
    Rust,
}

impl From<DevType> for DevKind {
    fn from(value: DevType) -> Self {
        match value {
            DevType::NodeModules => DevKind::NodeModules,
            DevType::Venv => DevKind::PythonVenv,
            DevType::Rust => DevKind::RustTarget,
        }
    }
}

#[derive(Subcommand)]
pub enum CleanTarget {
    /// Clean dev artifacts of projects (dependencies, build output, caches)
    Dev {
        /// Directories to look in (default: project directories from config)
        paths: Vec<PathBuf>,

        /// Only this type of artifacts
        #[arg(long = "type", value_enum)]
        kind: Option<DevType>,

        /// Only artifacts not modified in the last N days
        #[arg(long)]
        older_than: Option<u64>,

        /// Only artifacts of at least this size (e.g., "100MB")
        #[arg(long, value_parser = parse_min_size)]
        min_size: Option<u64>,

        #[command(flatten)]
        flags: CleanFlags,
    },

    /// Clean package manager caches
    Packages {
        /// Only this manager (npm, yarn, pnpm, pip, cargo, rustup, go, gem, brew, composer)
        #[arg(long)]
        manager: Option<String>,

        #[command(flatten)]
        flags: CleanFlags,
    },

    /// Clean dev tool caches (Xcode, Android Studio)
    Devtools {
        /// Only this tool (xcode, android, docker, vm)
        #[arg(long)]
        tool: Option<String>,

        /// Only this category (as printed by scan-devtools)
        #[arg(long)]
        category: Option<String>,

        #[command(flatten)]
        flags: CleanFlags,
    },

    /// Delete AI models chosen by name
    Ai {
        /// Only models of this tool (ollama, lmstudio, huggingface, comfyui)
        #[arg(long)]
        tool: Option<String>,

        /// Part of the model name, as printed by scan-ai
        #[arg(long)]
        model: String,

        #[command(flatten)]
        flags: CleanFlags,
    },

    /// Clean one system category
    System {
        /// user_cache, browser_cache, system_logs, ios_backups, trash, downloads_old, mail_caches
        category: String,

        /// For downloads_old: spare files modified in the last N days (default 30)
        #[arg(long)]
        min_age_days: Option<u64>,

        #[command(flatten)]
        flags: CleanFlags,
    },

    /// Remove dangling Docker images and the build cache
    Docker {
        #[command(flatten)]
        flags: CleanFlags,
    },

    /// Clean the given files or directories (protected locations are refused)
    Path {
        #[arg(required = true)]
        paths: Vec<PathBuf>,

        #[command(flatten)]
        flags: CleanFlags,
    },
}

pub fn clean(target: CleanTarget) -> Result<()> {
    match target {
        CleanTarget::Dev { paths, kind, older_than, min_size, flags } => {
            let roots = if paths.is_empty() { ops::project_dirs()? } else { paths };
            let filter = DevFilter { kind: kind.map(Into::into), min_age_days: older_than, min_size };
            let mut items = Vec::new();
            for root in roots {
                let found = ops::scan_dev(&macpurge::expand_path(&root), &filter)?;
                items.extend(found.entries.into_iter().map(|e| (e.path, e.size_bytes)));
            }
            clean_items(items, flags)
        }

        CleanTarget::Packages { manager, flags } => {
            let manager = manager.map(|m| ops::parse_pkg_manager(&m)).transpose()?;
            let caches = ops::package_caches(manager)?;
            clean_items(caches.into_iter().map(|c| (c.path, c.size_bytes)).collect(), flags)
        }

        CleanTarget::Devtools { tool, category, flags } => {
            let scanner = DevToolScanner::new();
            let tools = match tool {
                Some(t) => vec![scanner.scan_tool(ops::parse_devtool(&t)?)?],
                None => scanner.scan_all()?.tools,
            };
            let items = tools
                .into_iter()
                .flat_map(|t| t.cache_paths)
                .filter(|c| c.safe_to_clean && c.size_bytes > 0)
                .filter(|c| category.as_ref().is_none_or(|k| c.category.eq_ignore_ascii_case(k)))
                .map(|c| (c.path, c.size_bytes))
                .collect();
            clean_items(items, flags)
        }

        CleanTarget::Ai { tool, model, flags } => {
            let scanner = AiModelScanner::new();
            let tools = match tool {
                Some(t) => vec![scanner.scan_tool(ops::parse_ai_tool(&t)?)?],
                None => scanner.scan_all()?.tools,
            };
            let items: Vec<_> = tools
                .into_iter()
                .flat_map(|t| t.models)
                .filter(|m| model_matches(m, &model))
                .map(|m| (m.path, m.size_bytes))
                .collect();
            if items.is_empty() {
                bail!("No model matches '{model}'. List them with: macpurge scan-ai");
            }
            clean_items(items, flags)
        }

        CleanTarget::System { category, min_age_days, flags } => {
            clean_items(system_items(ops::parse_system_category(&category)?, min_age_days)?, flags)
        }

        CleanTarget::Docker { flags } => {
            if !flags.dry_run
                && !flags.yes
                && !confirm("Remove dangling images and the build cache? Docker does not keep a copy.")
            {
                println!("Aborted.");
                return Ok(());
            }
            report(&docker::prune(flags.dry_run)?, flags.dry_run)
        }

        CleanTarget::Path { paths, flags } => {
            clean_items(paths.into_iter().map(|p| { let size = get_size(&p); (p, size) }).collect(), flags)
        }
    }
}

/// Models are chosen by what scan-ai prints, never by the folders they live in:
/// "models" or the user name would match every one of them.
fn model_matches(model: &AiModelPath, needle: &str) -> bool {
    let needle = needle.trim().to_lowercase();
    let file_name = model.path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    !needle.is_empty() && (file_name.contains(&needle) || model.description.to_lowercase().contains(&needle))
}

/// Show the items, ask, and remove exactly these items.
pub fn clean_items(mut items: Vec<(PathBuf, u64)>, flags: CleanFlags) -> Result<()> {
    if items.is_empty() {
        info("Nothing to clean.");
        return Ok(());
    }

    items.sort_by_key(|(_, size)| std::cmp::Reverse(*size));
    let shown = if flags.dry_run { items.len() } else { items.len().min(SHOWN_ITEMS) };
    for (path, size) in &items[..shown] {
        println!("{:>10}  {}", format_size(*size), path.display());
    }
    if shown < items.len() {
        println!("{:>10}  ... and {} more, --dry-run lists all", "", items.len() - shown);
    }
    println!("{} item(s), {}", items.len(), format_size(items.iter().map(|(_, size)| size).sum()));

    let paths: Vec<PathBuf> = items.into_iter().map(|(path, _)| path).collect();
    if !flags.dry_run && !flags.yes {
        let question = if ops::all_go_to_trash(&paths) {
            format!("Move {} item(s) to the Trash?", paths.len())
        } else {
            format!("Permanently delete {} item(s)?", paths.len())
        };
        if !confirm(&question) {
            println!("Aborted.");
            return Ok(());
        }
    }
    report(&ops::clean_paths(&paths, flags.dry_run), flags.dry_run)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_are_matched_by_name_not_by_folder() {
        let model = AiModelPath {
            path: PathBuf::from("/Users/me/.lmstudio/models/acme/Llama-3-8B"),
            size_bytes: 1,
            description: "acme/Llama-3-8B".into(),
            category: "model".into(),
            safe_to_clean: true,
        };
        assert!(model_matches(&model, "llama"));
        assert!(model_matches(&model, "acme/"));
        assert!(!model_matches(&model, "models"));
        assert!(!model_matches(&model, "me/.lmstudio"));
        assert!(!model_matches(&model, " "));
    }
}

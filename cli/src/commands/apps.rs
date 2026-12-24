//! `macpurge apps`: installed applications and what they leave behind.

use anyhow::{bail, Result};
use clap::Subcommand;
use macpurge::{get_size, ApplicationScanner};

use super::clean::{clean_items, CleanFlags};
use super::output::{display_apps, display_remnants, info};

#[derive(Subcommand)]
pub enum AppsAction {
    /// List installed applications
    List,

    /// Find remnants of uninstalled applications
    Remnants,

    /// Uninstall an application completely
    Uninstall {
        /// Application name
        name: String,

        #[command(flatten)]
        flags: CleanFlags,
    },
}

pub fn apps(action: AppsAction) -> Result<()> {
    match action {
        AppsAction::List => {
            info("Scanning installed applications...");
            display_apps(&ApplicationScanner::list_apps()?);
        }

        AppsAction::Remnants => {
            info("Scanning for application remnants...");
            display_remnants(&ApplicationScanner::find_remnants()?);
        }

        AppsAction::Uninstall { name, flags } => {
            info(&format!("Finding files for {}...", name));
            let files = ApplicationScanner::find_app_files(&name)?;
            if files.is_empty() {
                bail!("No files found for application: {name}");
            }

            // Delete the exact list found and confirmed here. Re-scanning after
            // the confirmation would open a TOCTOU window and could remove
            // something the user has not seen (GitLab #13).
            let items = files.into_iter().map(|f| { let size = get_size(&f); (f, size) }).collect();
            clean_items(items, flags)?;
        }
    }
    Ok(())
}

use anyhow::{bail, Result};
use colored::Colorize;
use macpurge::utils::format_size;
use macpurge::{AppInfo, AppRemnant, CleanResult, DiskInfo, ScanResult, ScannedEntry};
use std::io::{self, Write};

/// Horizontal line around a block of results
fn rule() {
    println!("{}", "━".repeat(78).bright_blue());
}

/// Print what was removed. Items that could not be removed make the command fail.
pub fn report(result: &CleanResult, dry_run: bool) -> Result<()> {
    println!(
        "{} {} across {} item(s)",
        if dry_run { "Would free" } else { "Freed" }.green().bold(),
        result.bytes_freed_human().bold(),
        result.items_removed
    );
    for error in &result.errors {
        eprintln!("  {} {}", "!".red(), error);
    }
    if !result.errors.is_empty() {
        bail!("{} item(s) could not be cleaned", result.errors.len());
    }
    Ok(())
}

/// Display scan results in an interactive terminal format
pub fn display_scan_results(result: &ScanResult) {
    println!();
    rule();
    println!(
        "  {} {}",
        "Scan Results for:".bold(),
        result.root_path.display().to_string().cyan()
    );
    rule();
    println!();

    // Summary
    println!(
        "  {} {}",
        "Total cleanable:".bold(),
        result.total_size_human().green().bold()
    );
    println!(
        "  {} {}",
        "Items found:".bold(),
        result.entries.len().to_string().yellow()
    );
    println!(
        "  {} {}ms",
        "Scan time:".bold(),
        result.scan_duration_ms
    );
    println!();

    // By category
    if !result.by_type.is_empty() {
        println!("  {}", "By Category:".bold().underline());
        println!();

        let mut categories: Vec<_> = result.by_type.iter().collect();
        categories.sort_by(|a, b| {
            let size_a: u64 = a.1.iter().map(|e| e.size_bytes).sum();
            let size_b: u64 = b.1.iter().map(|e| e.size_bytes).sum();
            size_b.cmp(&size_a)
        });

        for (category, entries) in categories {
            let total_size: u64 = entries.iter().map(|e| e.size_bytes).sum();
            let size_str = format_size(total_size);
            println!(
                "    {:.<40} {:>6} items  {:>10}",
                category.bright_white(),
                entries.len().to_string().yellow(),
                size_str.green()
            );
        }
        println!();
    }

    // Top items
    println!("  {}", "Top 10 Largest Items:".bold().underline());
    println!();

    let top_items = result.top_n(10);
    for (i, entry) in top_items.iter().enumerate() {
        print_entry(i + 1, entry);
    }

    println!();
    rule();
}

/// Keep the end of a long path, which tells more than its beginning
fn shorten_path(path: &str) -> String {
    let length = path.chars().count();
    if length <= 60 {
        return path.to_string();
    }
    format!("...{}", path.chars().skip(length - 57).collect::<String>())
}

/// Print a single entry in formatted style
fn print_entry(index: usize, entry: &ScannedEntry) {
    let truncated_path = shorten_path(&entry.path.display().to_string());

    println!(
        "    {:>2}. {} {}",
        index.to_string().bright_black(),
        truncated_path.cyan(),
        format!("[{}]", entry.file_type.display_name()).bright_black()
    );
    println!(
        "        {} {}  {} files",
        "Size:".bright_black(),
        entry.size_human().green().bold(),
        entry.file_count.to_string().yellow()
    );
}

/// Display disk information
pub fn display_disk_info(disks: &[DiskInfo]) {
    println!();
    rule();
    println!("  {}", "Disk Usage".bold());
    rule();
    println!();

    for disk in disks {
        let usage_bar = create_usage_bar(disk.usage_percent, 30);
        let usage_color = if disk.usage_percent > 90.0 {
            disk.usage_percent.to_string().red()
        } else if disk.usage_percent > 70.0 {
            disk.usage_percent.to_string().yellow()
        } else {
            disk.usage_percent.to_string().green()
        };

        println!("  {} ({})", disk.name.bold(), disk.mount_point.display());
        println!(
            "    {} {:>10} / {:>10}  [{:.1}%]",
            usage_bar,
            disk.used_human().yellow(),
            disk.total_human().bright_white(),
            usage_color
        );
        println!(
            "    {} {}",
            "Available:".bright_black(),
            disk.available_human().green()
        );
        println!();
    }

    rule();
}

/// Create a visual usage bar
fn create_usage_bar(percent: f64, width: usize) -> String {
    let filled = ((percent / 100.0) * width as f64) as usize;
    let empty = width.saturating_sub(filled);

    let bar_char = "█";
    let empty_char = "░";

    let bar = format!(
        "{}{}",
        bar_char.repeat(filled),
        empty_char.repeat(empty)
    );

    if percent > 90.0 {
        bar.red().to_string()
    } else if percent > 70.0 {
        bar.yellow().to_string()
    } else {
        bar.green().to_string()
    }
}

/// Prompt user for confirmation
pub fn confirm(message: &str) -> bool {
    print!("{} {} ", message.yellow(), "[y/N]:".bright_black());
    let _ = io::stdout().flush();

    let mut input = String::new();
    if io::stdin().read_line(&mut input).is_err() {
        return false;
    }

    matches!(input.trim().to_lowercase().as_str(), "y" | "yes")
}

/// Display a warning message
pub fn warn(message: &str) {
    eprintln!("{} {}", "WARNING:".yellow().bold(), message);
}

/// Display an error message
pub fn error(message: &str) {
    eprintln!("{} {}", "ERROR:".red().bold(), message);
}

/// Display a success message
pub fn success(message: &str) {
    println!("{} {}", "SUCCESS:".green().bold(), message);
}

/// Display an info message
pub fn info(message: &str) {
    println!("{} {}", "INFO:".cyan().bold(), message);
}

/// Display application list
pub fn display_apps(apps: &[AppInfo]) {
    println!();
    rule();
    println!(
        "  {} ({} apps)",
        "Installed Applications".bold(),
        apps.len()
    );
    rule();
    println!();

    for app in apps.iter().take(30) {
        let version = app.version.as_deref().unwrap_or("N/A");
        println!(
            "  {:.<50} {:>10}  v{}",
            app.name.bright_white(),
            app.size_human().green(),
            version.bright_black()
        );
    }

    if apps.len() > 30 {
        println!();
        println!(
            "  {} {} more apps...",
            "...and".bright_black(),
            (apps.len() - 30).to_string().yellow()
        );
    }

    println!();
    rule();
}

/// Display application remnants
pub fn display_remnants(remnants: &[AppRemnant]) {
    println!();
    rule();
    println!(
        "  {} ({} found)",
        "Application Remnants".bold(),
        remnants.len()
    );
    rule();
    println!();

    if remnants.is_empty() {
        println!("  {}", "No application remnants found.".bright_black());
    } else {
        let total_size: u64 = remnants.iter().map(|r| r.total_size).sum();
        println!(
            "  {} {}",
            "Total size:".bold(),
            format_size(total_size).green().bold()
        );
        println!();

        for remnant in remnants.iter().take(20) {
            println!("  {:.<50} {:>10}", remnant.app_name.yellow(), remnant.size_human().green());
            for path in &remnant.paths {
                println!("    {}", path.display().to_string().bright_black());
            }
        }

        if remnants.len() > 20 {
            println!();
            println!(
                "  {} {} more remnants...",
                "...and".bright_black(),
                (remnants.len() - 20).to_string().yellow()
            );
        }
        println!();
        println!("  These are guesses by file name. Check a file before you delete it.");
    }

    println!();
    rule();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_create_usage_bar() {
        let bar = create_usage_bar(50.0, 10);
        assert!(!bar.is_empty());
    }

    #[test]
    fn long_paths_are_cut_by_characters() {
        let path = format!("/Users/me/{}", "папка/".repeat(20));
        let short = shorten_path(&path);
        assert_eq!(short.chars().count(), 60);
        assert!(short.starts_with("..."));
        assert_eq!(shorten_path("/tmp/a"), "/tmp/a");
    }
}

//! `macpurge scan*` and `disks`: read-only commands that show what takes space.

use anyhow::{anyhow, bail, Result};
use clap::{Args, ValueEnum};
use colored::Colorize;
use macpurge::ops::{self, DevFilter};
use macpurge::utils::{self, format_size};
use macpurge::{
    expand_path, get_all_disks, get_excluded_dirs, get_user_disks, load_config, AiModelScanResult, AiModelScanner,
    DevToolScanResult, DevToolScanner, DirectoryScanner, PackageScanResult, PackageScanner, ScanOptions, ScanResult,
    SystemScanner,
};
use std::path::{Path, PathBuf};

use super::output::{display_disk_info, display_scan_results, error};
use super::report::generate_json_report;

#[derive(Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
pub enum Format {
    #[default]
    Text,
    Json,
}

#[derive(Args, Clone, Copy)]
pub struct FormatArg {
    /// Output format
    #[arg(long, short, value_enum, default_value_t)]
    pub output: Format,
}

/// Read a size such as "100MB". A typo must not turn the filter off silently.
pub fn parse_min_size(text: &str) -> Result<u64, String> {
    utils::parse_size(text).ok_or_else(|| "expected a size such as 100MB or 2GB".to_string())
}

#[derive(Args)]
pub struct ScanArgs {
    /// Path to scan (default: current directory)
    path: Option<PathBuf>,

    /// Scan all user disks
    #[arg(long, conflicts_with = "path")]
    all: bool,

    /// Developer mode - scan for all dev artifacts
    #[arg(long, short)]
    dev: bool,

    /// Include hidden directories
    #[arg(long)]
    hidden: bool,

    /// Maximum scan depth
    #[arg(long)]
    max_depth: Option<usize>,

    /// Minimum size to report (e.g., "100MB")
    #[arg(long, value_parser = parse_min_size)]
    min_size: Option<u64>,

    #[command(flatten)]
    format: FormatArg,
}

#[derive(Args)]
pub struct ScanDevArgs {
    /// Override project directories from config
    #[arg(long, num_args = 1..)]
    dirs: Option<Vec<PathBuf>>,

    /// Minimum size to report (e.g., "100MB")
    #[arg(long, value_parser = parse_min_size)]
    min_size: Option<u64>,

    /// Only report artifacts not modified in the last N days
    #[arg(long)]
    older_than: Option<u64>,

    #[command(flatten)]
    format: FormatArg,
}

#[derive(Args)]
pub struct ScanPackagesArgs {
    /// Specific package manager to scan (npm, yarn, pnpm, pip, cargo, rustup, go, gem, brew, composer)
    #[arg(long)]
    manager: Option<String>,

    #[command(flatten)]
    format: FormatArg,
}

#[derive(Args)]
pub struct ScanToolArgs {
    /// Specific tool to scan; an unknown name lists the available ones
    #[arg(long)]
    tool: Option<String>,

    #[command(flatten)]
    format: FormatArg,
}

pub fn scan(args: ScanArgs) -> Result<()> {
    let scanner = DirectoryScanner::new(ScanOptions {
        dev_mode: args.dev,
        include_hidden: args.hidden,
        max_depth: args.max_depth,
        min_size: args.min_size,
        show_progress: args.format.output == Format::Text,
        excluded: get_excluded_dirs(&load_config()?),
    });
    let roots = if args.all {
        get_user_disks()?.into_iter().map(|d| d.mount_point).collect()
    } else {
        vec![match args.path {
            Some(path) => expand_path(&path),
            None => std::env::current_dir()?,
        }]
    };
    scan_roots(&roots, args.format, |root| scanner.scan(root))
}

pub fn dev(args: ScanDevArgs) -> Result<()> {
    let roots = match args.dirs {
        Some(dirs) => dirs.iter().map(|d| expand_path(d)).collect(),
        None => ops::project_dirs()?,
    };
    let filter = DevFilter { kind: None, min_age_days: args.older_than, min_size: args.min_size };
    scan_roots(&roots, args.format, |root| ops::scan_dev(root, &filter))
}

/// Scan every root and print the results: one report per root as text, one document
/// for all of them as JSON. A root that fails does not stop the others, but it makes
/// the command fail.
fn scan_roots(roots: &[PathBuf], format: FormatArg, scan: impl Fn(&Path) -> Result<ScanResult>) -> Result<()> {
    let text = format.output == Format::Text;
    let mut results = Vec::new();
    for root in roots {
        if text {
            println!("\n{} {}", "Scanning:".cyan().bold(), root.display());
        }
        let result = if root.is_dir() { scan(root) } else { Err(anyhow!("not a directory")) };
        match result {
            Ok(result) => {
                if text {
                    display_scan_results(&result);
                }
                results.push(result);
            }
            Err(e) => error(&format!("Failed to scan {}: {}", root.display(), e)),
        }
    }

    let failed = roots.len() - results.len();
    if !text {
        println!("{}", generate_json_report(results)?);
    } else if results.len() > 1 {
        println!(
            "\nFound {} items totaling {}",
            results.iter().map(|r| r.entries.len()).sum::<usize>().to_string().yellow().bold(),
            format_size(results.iter().map(|r| r.total_size).sum()).green().bold()
        );
    }
    if failed > 0 {
        bail!("Could not scan {failed} of {} directories", roots.len());
    }
    Ok(())
}

pub fn disks() -> Result<()> {
    display_disk_info(&get_all_disks()?);
    Ok(())
}

pub fn packages(args: ScanPackagesArgs) -> Result<()> {
    let scanner = PackageScanner::new();
    let result = match args.manager {
        Some(name) => {
            let info = scanner.scan_manager(ops::parse_pkg_manager(&name)?)?;
            PackageScanResult { total_cache_size: info.total_cache_size, managers: vec![info], scan_duration_ms: 0 }
        }
        None => scanner.scan_all()?,
    };

    if args.format.output == Format::Json {
        println!("{}", serde_json::to_string_pretty(&result)?);
    } else {
        display_package_scan_results(&result);
    }
    Ok(())
}

fn display_package_scan_results(result: &PackageScanResult) {
    for info in &result.managers {
        if !info.is_installed && info.cache_paths.is_empty() {
            continue;
        }

        let status = if info.is_installed {
            "✓".green()
        } else {
            "✗".red()
        };

        println!(
            "{} {} {}",
            status,
            info.manager.name().cyan().bold(),
            if info.is_installed { "" } else { "(not installed)" }
        );

        if info.cache_paths.is_empty() {
            println!("    No caches found\n");
            continue;
        }

        for cache in &info.cache_paths {
            let safe_indicator = if cache.safe_to_clean {
                "🗑️ ".to_string()
            } else {
                "⚠️ ".to_string()
            };

            println!(
                "    {} {} {}",
                safe_indicator,
                cache.size_human().yellow(),
                cache.path.display()
            );
            println!("       {}", cache.description.dimmed());
        }

        if !info.global_packages.is_empty() {
            println!("    {} global packages installed", info.global_packages.len());
        }

        println!(
            "    {} Total: {}\n",
            "→".dimmed(),
            info.total_cache_size_human().green().bold()
        );
    }

    println!("{}", "═".repeat(60).dimmed());
    println!(
        "{} Total package cache: {}",
        "📊".cyan(),
        result.total_cache_size_human().green().bold()
    );
    println!(
        "   Scan completed in {}ms\n",
        result.scan_duration_ms.to_string().dimmed()
    );
}

pub fn system(format: FormatArg) -> Result<()> {
    let result = SystemScanner::new().scan_all()?;

    if format.output == Format::Json {
        println!("{}", serde_json::to_string_pretty(&result)?);
        return Ok(());
    }
    for cat in &result.categories {
        println!("{} {}  {}", "●".green(), cat.name.cyan().bold(), cat.size_human().yellow());
        println!("  {}", cat.description.dimmed());
        for path in &cat.paths {
            println!("    {} {}", format_size(path.size_bytes).yellow(), path.description);
        }
        println!();
    }
    print_total("Total cleanable", &result.total_size_human());
    Ok(())
}

pub fn devtools(args: ScanToolArgs) -> Result<()> {
    let scanner = DevToolScanner::new();
    let result = match args.tool {
        Some(name) => {
            let info = scanner.scan_tool(ops::parse_devtool(&name)?)?;
            DevToolScanResult { total_size: info.total_size, tools: vec![info], scan_duration_ms: 0 }
        }
        None => scanner.scan_all()?,
    };

    if args.format.output == Format::Json {
        println!("{}", serde_json::to_string_pretty(&result)?);
        return Ok(());
    }
    for tool in &result.tools {
        print_tool(tool.tool.name(), tool.is_installed, &tool.total_size_human());
        for cache in &tool.cache_paths {
            print_tool_item(cache.safe_to_clean, &cache.size_human(), &cache.category, &cache.description, &cache.path);
        }
        println!();
    }
    print_total("Total dev tools data", &result.total_size_human());
    Ok(())
}

pub fn ai(args: ScanToolArgs) -> Result<()> {
    let scanner = AiModelScanner::new();
    let result = match args.tool {
        Some(name) => {
            let info = scanner.scan_tool(ops::parse_ai_tool(&name)?)?;
            AiModelScanResult { total_size: info.total_size, tools: vec![info], scan_duration_ms: 0 }
        }
        None => scanner.scan_all()?,
    };

    if args.format.output == Format::Json {
        println!("{}", serde_json::to_string_pretty(&result)?);
        return Ok(());
    }
    for tool in &result.tools {
        print_tool(tool.tool.name(), tool.is_installed, &tool.total_size_human());
        for model in &tool.models {
            print_tool_item(model.safe_to_clean, &model.size_human(), &model.category, &model.description, &model.path);
        }
        println!();
    }
    print_total("Total AI model data", &result.total_size_human());
    Ok(())
}

fn installed_mark(installed: bool) -> colored::ColoredString {
    if installed { "✓".green() } else { "✗".red() }
}

fn print_tool(name: &str, installed: bool, size: &str) {
    println!("{} {}  {}", installed_mark(installed), name.cyan().bold(), size.yellow());
}

/// The category is printed because `clean devtools --category` takes it.
fn print_tool_item(safe: bool, size: &str, category: &str, description: &str, path: &Path) {
    let mark = if safe { "🗑️ " } else { "⚠️ " };
    println!("    {} {} {} {}", mark, size.yellow(), format!("[{category}]").dimmed(), description);
    println!("       {}", path.display().to_string().dimmed());
}

fn print_total(label: &str, size: &str) {
    println!("{}", "═".repeat(60).dimmed());
    println!("{}: {}", label, size.green().bold());
}

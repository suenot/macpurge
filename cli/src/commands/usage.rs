//! `macpurge usage`: what takes disk space, as a size tree.

use anyhow::Result;
use clap::Args;
use colored::Colorize;
use macpurge::utils::format_size;
use macpurge::{ops, UsageNode};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use super::scan::{Format, FormatArg};

#[derive(Args)]
pub struct UsageArgs {
    /// Directory to analyze (default: home)
    path: Option<PathBuf>,

    /// How many levels to show
    #[arg(long, default_value = "2")]
    depth: usize,

    /// Items per level
    #[arg(long, default_value = "10")]
    top: usize,

    #[command(flatten)]
    format: FormatArg,
}

fn bar(frac: f64, width: usize) -> String {
    let n = ((frac.clamp(0.0, 1.0)) * width as f64).round() as usize;
    format!("{}{}", "█".repeat(n), "░".repeat(width - n))
}

pub fn usage(args: UsageArgs) -> Result<()> {
    let UsageArgs { path, depth, top, format } = args;
    let root = match path {
        Some(p) => p,
        None => dirs::home_dir().ok_or_else(|| anyhow::anyhow!("No home directory"))?,
    };
    let tree = ops::scan_usage(&root, true, &AtomicBool::new(false))?;
    if format.output == Format::Json {
        let payload = tree.to_payload(depth, top, 0);
        println!("{}", serde_json::to_string_pretty(&payload)?);
        return Ok(());
    }
    println!(
        "{} {}  {} files\n",
        root.display().to_string().bold(),
        format_size(tree.size_bytes).green().bold(),
        tree.file_count
    );
    fn walk(n: &UsageNode, total: u64, level: usize, depth: usize, top: usize) {
        for c in n.children.iter().take(top) {
            let frac = if total == 0 { 0.0 } else { c.size_bytes as f64 / total as f64 };
            println!(
                "{}{} {:>10}  {}{}",
                "  ".repeat(level),
                bar(frac, 12).truecolor(245, 158, 11),
                format_size(c.size_bytes),
                c.name,
                if c.is_dir { "/" } else { "" }
            );
            if c.is_dir && level + 1 < depth {
                walk(c, total, level + 1, depth, top);
            }
        }
    }
    walk(&tree, tree.size_bytes, 0, depth, top);
    Ok(())
}

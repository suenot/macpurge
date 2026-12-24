//! Docker cleanup: dangling images and the build cache.
//!
//! Containers, networks and volumes are left alone, because they can hold data
//! that exists nowhere else.

use crate::clean::CleanResult;
use crate::scanner::parse_docker_size;
use anyhow::{bail, Context, Result};
use std::process::Command;

/// Remove dangling images and unused build cache, or estimate what that would free.
pub fn prune(dry_run: bool) -> Result<CleanResult> {
    let mut result = CleanResult::new();
    let steps = if dry_run {
        let images = docker(&["images", "--filter", "dangling=true", "--format", "{{.Size}}"])?;
        let usage = docker(&["system", "df", "--format", "{{.Type}}\t{{.Reclaimable}}"])?;
        [images.lines().map(parse_docker_size).sum(), build_cache_size(&usage)]
    } else {
        [
            reclaimed(&docker(&["image", "prune", "-f"])?),
            reclaimed(&docker(&["builder", "prune", "-f"])?),
        ]
    };
    for freed in steps.into_iter().filter(|b| *b > 0) {
        result.items_removed += 1;
        result.bytes_freed += freed;
    }
    Ok(result)
}

fn docker(args: &[&str]) -> Result<String> {
    let output = Command::new("docker").args(args).output().context("Docker is not installed")?;
    if !output.status.success() {
        bail!("docker {}: {}", args.join(" "), String::from_utf8_lossy(&output.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Reclaimable build cache in the output of `docker system df`.
fn build_cache_size(usage: &str) -> u64 {
    usage
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .find(|(kind, _)| *kind == "Build Cache")
        .map_or(0, |(_, size)| parse_docker_size(size))
}

/// Freed bytes from the last line of a prune: "Total reclaimed space: 1.2GB" for
/// images, "Total: 1.2GB" for the build cache.
fn reclaimed(output: &str) -> u64 {
    output
        .lines()
        .rev()
        .find(|line| line.starts_with("Total"))
        .and_then(|line| line.split_once(':'))
        .map_or(0, |(_, size)| parse_docker_size(size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_prune_totals() {
        assert_eq!(reclaimed("Deleted Images:\ndeleted: sha256:1\n\nTotal reclaimed space: 1.5GB\n"), 1_500_000_000);
        assert_eq!(reclaimed("ID\tRECLAIMABLE\tSIZE\nabc\ttrue\t10MB\nTotal:\t10MB\n"), 10_000_000);
        assert_eq!(reclaimed(""), 0);
    }

    #[test]
    fn reads_the_reclaimable_build_cache() {
        let usage = "Images\t2GB (50%)\nContainers\t0B (0%)\nLocal Volumes\t1GB (10%)\nBuild Cache\t300MB\n";
        assert_eq!(build_cache_size(usage), 300_000_000);
        assert_eq!(build_cache_size(""), 0);
    }
}

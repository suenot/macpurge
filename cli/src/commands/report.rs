use anyhow::Result;
use macpurge::utils::format_size;
use macpurge::ScanResult;
use serde::Serialize;

/// JSON report structure
#[derive(Debug, Serialize)]
pub struct JsonReport {
    pub generated_at: String,
    pub system_info: SystemInfo,
    /// One entry per scanned directory
    pub scan_results: Vec<ScanResult>,
    pub summary: Summary,
}

#[derive(Debug, Serialize)]
pub struct SystemInfo {
    pub os: String,
    pub os_version: String,
    pub hostname: String,
}

#[derive(Debug, Serialize)]
pub struct Summary {
    pub total_scannable_size: u64,
    pub total_scannable_size_human: String,
    pub total_items: usize,
    pub by_category: Vec<CategorySummary>,
}

#[derive(Debug, Serialize)]
pub struct CategorySummary {
    pub name: String,
    pub count: usize,
    pub size: u64,
    pub size_human: String,
}

impl JsonReport {
    pub fn new(scan_results: Vec<ScanResult>) -> Self {
        let mut by_category: std::collections::BTreeMap<String, (usize, u64)> = Default::default();
        for entry in scan_results.iter().flat_map(|r| &r.entries) {
            let (count, size) = by_category
                .entry(entry.file_type.display_name().to_string())
                .or_default();
            *count += 1;
            *size += entry.size_bytes;
        }
        let total: u64 = scan_results.iter().map(|r| r.total_size).sum();

        Self {
            generated_at: chrono::Utc::now().to_rfc3339(),
            system_info: SystemInfo {
                os: "macOS".to_string(),
                os_version: get_macos_version(),
                hostname: hostname::get()
                    .map(|h| h.to_string_lossy().to_string())
                    .unwrap_or_else(|_| "unknown".to_string()),
            },
            summary: Summary {
                total_scannable_size: total,
                total_scannable_size_human: format_size(total),
                total_items: scan_results.iter().map(|r| r.entries.len()).sum(),
                by_category: by_category
                    .into_iter()
                    .map(|(name, (count, size))| CategorySummary {
                        name,
                        count,
                        size,
                        size_human: format_size(size),
                    })
                    .collect(),
            },
            scan_results,
        }
    }
}

/// Generate one JSON document for everything that was scanned
pub fn generate_json_report(scan_results: Vec<ScanResult>) -> Result<String> {
    Ok(serde_json::to_string_pretty(&JsonReport::new(scan_results))?)
}

/// Get macOS version string
fn get_macos_version() -> String {
    std::process::Command::new("sw_vers")
        .arg("-productVersion")
        .output()
        .ok()
        .and_then(|o| {
            if o.status.success() {
                Some(String::from_utf8_lossy(&o.stdout).trim().to_string())
            } else {
                None
            }
        })
        .unwrap_or_else(|| "unknown".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use macpurge::{FileType, ScannedEntry};
    use std::path::PathBuf;

    fn scan(root: &str, size: u64) -> ScanResult {
        let entry = ScannedEntry {
            path: PathBuf::from(root).join("node_modules"),
            file_type: FileType::NodeModules,
            size_bytes: size,
            file_count: 1,
            last_modified: None,
        };
        ScanResult::new(PathBuf::from(root), vec![entry], 0)
    }

    #[test]
    fn several_directories_make_one_document() {
        let json = generate_json_report(vec![scan("/a", 1), scan("/b", 2)]).unwrap();
        let doc: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(doc["scan_results"].as_array().unwrap().len(), 2);
        assert_eq!(doc["summary"]["total_items"], 2);
        assert_eq!(doc["summary"]["total_scannable_size"], 3);
        assert_eq!(doc["summary"]["by_category"][0]["count"], 2);
    }
}

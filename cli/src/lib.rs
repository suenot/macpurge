//! macpurge - CLI tool for cleaning macOS disk space
//!
//! A comprehensive tool for analyzing and cleaning disk space on macOS,
//! with special focus on development artifacts and package manager caches.

pub mod archive;
pub mod clean;
pub mod config;
pub mod docker;
pub mod ops;
pub mod scanner;
pub mod schedule;
pub mod utils;

pub use scanner::{
    DiskInfo, DiskType, DirectoryScanner, FileType, ScanOptions, ScanResult, ScannedEntry,
    calculate_dir_size, get_all_disks, get_size, get_system_disk, get_user_disks,
    // Package scanner
    CachePath, GlobalPackage, PackageManagerInfo, PackageScanResult, PackageScanner,
    PkgManagerType,
    // DevTools scanner
    DevToolType, DevToolCachePath, DevToolInfo, DevToolScanResult, DevToolScanner,
    // AI model scanner
    AiToolType, AiModelPath, AiToolInfo, AiModelScanResult, AiModelScanner,
    // Installed applications
    AppInfo, AppRemnant, ApplicationScanner,
    // System scanner
    SystemCacheType, SystemCategoryInfo, SystemCategoryPath, SystemScanResult, SystemScanner,
    system_items,
    // Project scanner
    ProjectType, ProjectInfo, ProjectScanner, ProjectTreeEntry,
    GitRemoteStatus, GitStatus, artifact_size,
    // Usage tree (sunburst)
    UsageNode, UsageScanOptions, UsageScanProgressData, build_usage_tree,
};

pub use archive::{ArchiveManifest, ArchiveStep, ArchivedProjectEntry};

pub use clean::{remove_path, CleanResult};

pub use utils::validate_delete_target;

pub use config::{
    Config, ScanConfig, CleanupConfig, ScheduleConfig, ScheduleTasks, ArchiveConfig,
    get_config_dir, get_config_path, get_schedule_log_path,
    load_config, save_config, init_config, expand_path, get_project_dirs,
    get_excluded_dirs, is_path_excluded, path_is_globally_excluded,
};

pub use schedule::{
    ScheduleStatus, ScheduleRunResult,
    get_launch_agent_path, enable_schedule, disable_schedule,
    get_schedule_status, run_scheduled_tasks,
};

/// Library version
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Library name
pub const NAME: &str = env!("CARGO_PKG_NAME");
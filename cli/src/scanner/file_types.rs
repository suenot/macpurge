use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::Command;

/// Types of files/directories that can be cleaned
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FileType {
    // Development artifacts
    NodeModules,
    PythonVenv,
    PythonCache,
    RustTarget,
    GoVendor,
    GradleBuild,
    MavenTarget,
    RubyVendor,
    PhpVendor,
    DotNetBin,
    DotNetObj,
    ElixirBuild,
    ElixirDeps,
    HaskellStackWork,
    WebBuild,
    SwiftBuild,
    DartBuild,

    // Package manager caches
    NpmCache,
    CargoCache,
    HomebrewCache,
    PipCache,
    GradleCache,
    MavenCache,

    // System caches
    SystemCache,
    UserCache,
    BrowserCache,

    // Application remnants
    AppSupport,
    AppPreferences,
    AppCache,
    LaunchAgent,
    LaunchDaemon,

    // Other
    LogFile,
    TempFile,
    DsStore,
    Unknown,
}

impl FileType {
    /// Get display name for the file type
    pub fn display_name(&self) -> &'static str {
        match self {
            FileType::NodeModules => "Node.js modules",
            FileType::PythonVenv => "Python virtual environment",
            FileType::PythonCache => "Python cache",
            FileType::RustTarget => "Rust build artifacts",
            FileType::GoVendor => "Go vendor directory",
            FileType::GradleBuild => "Gradle build",
            FileType::MavenTarget => "Maven target",
            FileType::RubyVendor => "Ruby vendor",
            FileType::PhpVendor => "PHP vendor",
            FileType::DotNetBin => ".NET bin directory",
            FileType::DotNetObj => ".NET obj directory",
            FileType::ElixirBuild => "Elixir build",
            FileType::ElixirDeps => "Elixir dependencies",
            FileType::HaskellStackWork => "Haskell Stack work",
            FileType::WebBuild => "Next.js / Nuxt build",
            FileType::SwiftBuild => "Swift build",
            FileType::DartBuild => "Dart build",
            FileType::NpmCache => "npm cache",
            FileType::CargoCache => "Cargo cache",
            FileType::HomebrewCache => "Homebrew cache",
            FileType::PipCache => "pip cache",
            FileType::GradleCache => "Gradle cache",
            FileType::MavenCache => "Maven cache",
            FileType::SystemCache => "System cache",
            FileType::UserCache => "User cache",
            FileType::BrowserCache => "Browser cache",
            FileType::AppSupport => "Application support",
            FileType::AppPreferences => "Application preferences",
            FileType::AppCache => "Application cache",
            FileType::LaunchAgent => "Launch agent",
            FileType::LaunchDaemon => "Launch daemon",
            FileType::LogFile => "Log file",
            FileType::TempFile => "Temporary file",
            FileType::DsStore => ".DS_Store",
            FileType::Unknown => "Unknown",
        }
    }

    /// Whether a build tool or a package manager can recreate this folder.
    fn is_dev_artifact(&self) -> bool {
        matches!(
            self,
            FileType::NodeModules
                | FileType::PythonVenv
                | FileType::PythonCache
                | FileType::RustTarget
                | FileType::GoVendor
                | FileType::GradleBuild
                | FileType::MavenTarget
                | FileType::RubyVendor
                | FileType::PhpVendor
                | FileType::DotNetBin
                | FileType::DotNetObj
                | FileType::ElixirBuild
                | FileType::ElixirDeps
                | FileType::HaskellStackWork
                | FileType::WebBuild
                | FileType::SwiftBuild
                | FileType::DartBuild
        )
    }

    /// Detect file type from path
    pub fn detect(path: &Path) -> Self {
        let name = path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("");

        match name {
            "node_modules" => FileType::NodeModules,
            ".venv" => FileType::PythonVenv,
            "venv" | ".virtualenv" | "virtualenv" if is_virtualenv(path) => FileType::PythonVenv,
            "__pycache__" | ".pytest_cache" | ".mypy_cache" | ".tox" => FileType::PythonCache,
            "target" if beside(path, "Cargo.toml") => FileType::RustTarget,
            "target" if beside(path, "pom.xml") => FileType::MavenTarget,
            "vendor" if beside(path, "go.mod") => FileType::GoVendor,
            "vendor" if beside(path, "composer.json") => FileType::PhpVendor,
            // Only what Bundler installs. The rest of `vendor` is the project's own.
            "bundle" if path.parent().is_some_and(|v| v.ends_with("vendor") && beside(v, "Gemfile")) => {
                FileType::RubyVendor
            }
            ".gradle" => FileType::GradleBuild,
            "build" if beside(path, "build.gradle") || beside(path, "build.gradle.kts") => FileType::GradleBuild,
            "build" if beside(path, "pubspec.yaml") => FileType::DartBuild,
            ".dart_tool" => FileType::DartBuild,
            "bin" if has_dotnet_project(path) => FileType::DotNetBin,
            "obj" if has_dotnet_project(path) => FileType::DotNetObj,
            "_build" if beside(path, "mix.exs") => FileType::ElixirBuild,
            "deps" if beside(path, "mix.exs") => FileType::ElixirDeps,
            ".stack-work" => FileType::HaskellStackWork,
            ".next" | ".nuxt" => FileType::WebBuild,
            ".build" if beside(path, "Package.swift") => FileType::SwiftBuild,
            ".DS_Store" => FileType::DsStore,
            _ if name.ends_with(".log") => FileType::LogFile,
            _ if name.ends_with(".tmp") || name.ends_with(".temp") => FileType::TempFile,
            _ => FileType::Unknown,
        }
    }

    /// The artifact type of a folder that a tool can recreate, or `None`.
    ///
    /// Names such as `vendor` or `build` also hold hand-written and committed
    /// code, so a folder with files tracked by git is never an artifact.
    pub fn detect_artifact(dir: &Path) -> Option<FileType> {
        let kind = FileType::detect(dir);
        if !kind.is_dev_artifact() || (!is_reserved_name(dir) && has_tracked_files(dir)) {
            return None;
        }
        Some(kind)
    }
}

/// Whether an archive can leave this folder out.
///
/// Stricter than [`FileType::detect_artifact`]: nothing tracked by git may be
/// lost, and a name that is also used for hand-written code (`vendor`, `build`,
/// `bin`...) counts only when git ignores the folder.
pub fn is_skippable_artifact(dir: &Path) -> bool {
    FileType::detect_artifact(dir).is_some()
        && !has_tracked_files(dir)
        && (!may_hold_source(dir) || is_git_ignored(dir))
}

fn file_name(path: &Path) -> &str {
    path.file_name().and_then(|n| n.to_str()).unwrap_or("")
}

/// Names that only tools use. They need no git check while scanning.
fn is_reserved_name(dir: &Path) -> bool {
    let name = file_name(dir);
    name.starts_with('.') || matches!(name, "node_modules" | "__pycache__")
}

fn may_hold_source(dir: &Path) -> bool {
    matches!(file_name(dir), "vendor" | "bundle" | "build" | "bin" | "obj" | "deps")
}

fn git_at_parent(dir: &Path, args: &[&str]) -> Option<std::process::Output> {
    Command::new("git")
        .arg("-C")
        .arg(dir.parent()?)
        .args(args)
        .arg("--")
        .arg(Path::new(".").join(dir.file_name()?))
        .env("LC_ALL", "C")
        .output()
        .ok()
}

/// Whether git tracks anything in `dir`. If git cannot tell, the answer is yes:
/// the folder is then left alone.
fn has_tracked_files(dir: &Path) -> bool {
    match git_at_parent(dir, &["ls-files"]) {
        Some(out) if out.status.success() => !out.stdout.is_empty(),
        Some(out) => !String::from_utf8_lossy(&out.stderr).contains("not a git repository"),
        None => true,
    }
}

fn is_git_ignored(dir: &Path) -> bool {
    git_at_parent(dir, &["check-ignore", "-q"]).is_some_and(|out| out.status.success())
}

/// Whether `marker` exists in the same folder as `path`.
fn beside(path: &Path, marker: &str) -> bool {
    path.parent().is_some_and(|p| p.join(marker).exists())
}

fn is_virtualenv(path: &Path) -> bool {
    path.join("pyvenv.cfg").exists() || path.join("bin/activate").exists()
}

fn has_dotnet_project(path: &Path) -> bool {
    path.parent()
        .and_then(|p| std::fs::read_dir(p).ok())
        .is_some_and(|entries| {
            entries.flatten().any(|e| {
                e.path().extension().is_some_and(|x| x == "csproj" || x == "fsproj" || x == "vbproj")
            })
        })
}

/// Patterns for dev artifacts to scan
pub const DEV_ARTIFACT_PATTERNS: &[(&str, FileType)] = &[
    ("node_modules", FileType::NodeModules),
    (".venv", FileType::PythonVenv),
    ("venv", FileType::PythonVenv),
    ("__pycache__", FileType::PythonCache),
    ("target", FileType::RustTarget),
    ("vendor", FileType::GoVendor),
    (".gradle", FileType::GradleBuild),
    ("build", FileType::GradleBuild),
    (".stack-work", FileType::HaskellStackWork),
    ("_build", FileType::ElixirBuild),
    ("deps", FileType::ElixirDeps),
    ("bin", FileType::DotNetBin),
    ("obj", FileType::DotNetObj),
];
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    fn folder(root: &Path, rel: &str) -> std::path::PathBuf {
        let path = root.join(rel);
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("file"), "x").unwrap();
        path
    }

    #[test]
    fn ordinary_folders_with_artifact_names_are_not_artifacts() {
        let tmp = tempdir().unwrap();
        for name in ["target", "build", "bin", "obj", "vendor", "deps", "_build", "venv", "dist", ".build"] {
            assert_eq!(FileType::detect_artifact(&folder(tmp.path(), name)), None, "{name}");
        }
    }

    #[test]
    fn build_folders_are_found_by_their_marker() {
        let tmp = tempdir().unwrap();
        let cases = [
            ("a/Cargo.toml", "a/target", FileType::RustTarget),
            ("b/pom.xml", "b/target", FileType::MavenTarget),
            ("c/go.mod", "c/vendor", FileType::GoVendor),
            ("d/App.csproj", "d/obj", FileType::DotNetObj),
            ("e/build.gradle.kts", "e/build", FileType::GradleBuild),
            ("f/mix.exs", "f/deps", FileType::ElixirDeps),
            ("g/Package.swift", "g/.build", FileType::SwiftBuild),
            ("h/venv/pyvenv.cfg", "h/venv", FileType::PythonVenv),
            ("i/Gemfile", "i/vendor/bundle", FileType::RubyVendor),
            ("j/package.json", "j/.next", FileType::WebBuild),
        ];
        for (marker, dir, kind) in cases {
            let dir = folder(tmp.path(), dir);
            fs::write(tmp.path().join(marker), "").unwrap();
            assert_eq!(FileType::detect_artifact(&dir), Some(kind), "{marker}");
        }
        assert_eq!(FileType::detect_artifact(&tmp.path().join("i/vendor")), None);
    }

    #[test]
    fn folder_tracked_by_git_is_not_an_artifact() {
        let tmp = tempdir().unwrap();
        fs::write(tmp.path().join("go.mod"), "").unwrap();
        let vendor = folder(tmp.path(), "vendor");
        let git = |args: &[&str]| {
            assert!(Command::new("git").arg("-C").arg(tmp.path()).args(args).output().unwrap().status.success());
        };
        git(&["init", "-q"]);
        assert_eq!(FileType::detect_artifact(&vendor), Some(FileType::GoVendor));
        assert!(!is_skippable_artifact(&vendor), "not ignored by git, may be new work");
        fs::write(tmp.path().join(".gitignore"), "vendor\n").unwrap();
        assert!(is_skippable_artifact(&vendor));
        git(&["add", "-f", "vendor"]);
        assert_eq!(FileType::detect_artifact(&vendor), None);
        assert!(!is_skippable_artifact(&vendor));
    }
}

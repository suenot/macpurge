//! Installed applications, the files they keep in `~/Library`, and what stays there
//! after an application is gone.
//!
//! macOS has no record of which file belongs to which application, only names. So
//! names are compared strictly: a file that may belong to something else stays.

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use walkdir::WalkDir;

use crate::scanner::get_size;
use crate::utils::home_dir_checked;

/// Folders of `~/Library` with one entry per application.
const DATA_DIRS: &[&str] =
    &["Application Support", "Containers", "Group Containers", "Preferences", "Saved Application State"];
const CACHE_DIRS: &[&str] = &["Caches", "HTTPStorages", "Logs", "WebKit"];
const LAUNCH_DIRS: &[&str] = &["LaunchAgents"];

/// Information about an installed application
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppInfo {
    pub name: String,
    pub path: PathBuf,
    pub bundle_id: Option<String>,
    pub size_bytes: u64,
    pub data_size_bytes: u64,
    pub cache_size_bytes: u64,
    pub total_size_bytes: u64,
    pub version: Option<String>,
}

impl AppInfo {
    pub fn size_human(&self) -> String {
        crate::utils::format_size(self.size_bytes)
    }
}

/// Files that an application which is gone seems to have left
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppRemnant {
    /// The bundle ID the files are named after
    pub app_name: String,
    pub paths: Vec<PathBuf>,
    pub total_size: u64,
}

impl AppRemnant {
    pub fn size_human(&self) -> String {
        crate::utils::format_size(self.total_size)
    }
}

/// Scanner for installed applications
pub struct ApplicationScanner;

impl ApplicationScanner {
    /// Get list of all installed applications (fast — only app bundle size).
    /// Use `get_app_sizes()` to get data/cache sizes per-app on demand.
    pub fn list_apps() -> Result<Vec<AppInfo>> {
        let mut apps: Vec<AppInfo> = installed_bundles(&application_dirs())
            .into_iter()
            .map(|bundle| {
                let size = get_size(&bundle.path);
                AppInfo {
                    name: bundle.name,
                    path: bundle.path,
                    bundle_id: bundle.id,
                    size_bytes: size,
                    data_size_bytes: 0,
                    cache_size_bytes: 0,
                    total_size_bytes: size,
                    version: bundle.version,
                }
            })
            .collect();

        // Sort by size descending
        apps.sort_by_key(|a| std::cmp::Reverse(a.total_size_bytes));
        Ok(apps)
    }

    /// Path of the installed application with this name, bundle ID or path.
    pub fn find_app(query: &str) -> Result<PathBuf> {
        Ok(resolve(query, &installed_bundles(&application_dirs()))?.path.clone())
    }

    /// Data and cache sizes of the application at `app_path`: what uninstalling it
    /// would free besides the application itself.
    /// This can be slow for apps with large data (e.g. Docker), so it's
    /// designed to be called per-app (not for all apps at once in list_apps).
    pub fn get_app_sizes(app_path: &Path) -> (u64, u64) {
        let installed = installed_bundles(&application_dirs());
        let (Some(home), Some(app)) = (home_dir_checked(), installed.iter().find(|b| b.path == app_path)) else {
            return (0, 0);
        };
        let size = |dirs| files_in_library(app, &installed, &home, dirs).iter().map(|p| get_size(p)).sum();
        (size(DATA_DIRS), size(CACHE_DIRS))
    }

    /// The application with this name, bundle ID or path, and all files that belong
    /// to it. An error when no such application is installed, so that a part of a
    /// name ("com") never selects the data of other applications.
    pub fn find_app_files(query: &str) -> Result<Vec<PathBuf>> {
        let Some(home) = home_dir_checked() else { bail!("The home directory is unknown") };
        app_files(query, &installed_bundles(&application_dirs()), &home)
    }

    /// Files that applications which are gone seem to have left. A guess by name,
    /// to be checked by a person: nothing deletes them automatically.
    pub fn find_remnants() -> Result<Vec<AppRemnant>> {
        let Some(home) = home_dir_checked() else { return Ok(Vec::new()) };
        let launch_dirs =
            [home.join("Library/LaunchAgents"), "/Library/LaunchAgents".into(), "/Library/LaunchDaemons".into()];
        Ok(remnants(&known_bundles(), &home, &launch_dirs))
    }
}

/// What identifies an application on disk.
#[derive(Debug)]
struct Bundle {
    path: PathBuf,
    name: String,
    id: Option<String>,
    version: Option<String>,
}

impl Bundle {
    fn read(path: PathBuf) -> Self {
        // Applications made for iPhone and iPad sit in a wrapper.
        let info = ["Contents/Info.plist", "WrappedBundle/Info.plist"]
            .iter()
            .find_map(|file| plist::Value::from_file(path.join(file)).ok()?.into_dictionary());
        let text = |key: &str| {
            let value = info.as_ref()?.get(key)?.as_string()?.trim();
            (!value.is_empty()).then(|| value.to_string())
        };
        Self {
            name: path.file_stem().unwrap_or_default().to_string_lossy().to_string(),
            id: text("CFBundleIdentifier"),
            version: text("CFBundleShortVersionString"),
            path,
        }
    }
}

fn application_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![PathBuf::from("/Applications")];
    // Without a usable absolute home there is no second folder: a relative path
    // would resolve under the current directory (GitLab #11).
    dirs.extend(home_dir_checked().map(|home| home.join("Applications")));
    dirs
}

/// Applications in `dirs` and up to two folders below ("Utilities", "Adobe").
fn installed_bundles(dirs: &[PathBuf]) -> Vec<Bundle> {
    let mut bundles = Vec::new();
    for dir in dirs {
        let mut walker = WalkDir::new(dir).min_depth(1).max_depth(3).into_iter();
        while let Some(entry) = walker.next() {
            let Ok(entry) = entry else { continue };
            if entry.path().extension().is_none_or(|e| e != "app") || !entry.path().is_dir() {
                continue;
            }
            // A link is not entered anyway, skipping would leave its parent folder.
            if entry.file_type().is_dir() {
                walker.skip_current_dir();
            }
            bundles.push(Bundle::read(entry.into_path()));
        }
    }
    bundles
}

/// All applications this Mac knows, wherever they are.
fn known_bundles() -> Vec<Bundle> {
    let mut dirs = application_dirs();
    dirs.push("/System/Applications".into());
    let mut bundles = installed_bundles(&dirs);
    let seen: HashSet<PathBuf> = bundles.iter().map(|b| b.path.clone()).collect();
    if let Ok(found) = Command::new("mdfind").arg("kMDItemContentType == 'com.apple.application-bundle'").output() {
        bundles.extend(
            String::from_utf8_lossy(&found.stdout)
                .lines()
                .map(PathBuf::from)
                .filter(|path| !seen.contains(path) && !path.iter().any(|part| part == ".Trash"))
                .map(Bundle::read),
        );
    }
    bundles
}

fn resolve<'a>(query: &str, installed: &'a [Bundle]) -> Result<&'a Bundle> {
    let wanted = query.trim().to_lowercase();
    let name = wanted.strip_suffix(".app").unwrap_or(&wanted);
    let found: Vec<&Bundle> = installed
        .iter()
        .filter(|b| {
            b.path == Path::new(query)
                || b.name.to_lowercase() == name
                || b.id.as_ref().is_some_and(|id| id.to_lowercase() == wanted)
        })
        .collect();
    match found[..] {
        [app] => Ok(app),
        [] => bail!("No application named \"{query}\" is installed. `macpurge apps list` shows the names."),
        _ => {
            let paths: Vec<_> = found.iter().map(|b| b.path.display().to_string()).collect();
            bail!("Several applications match \"{query}\", give the full path of one: {}", paths.join(", "))
        }
    }
}

fn app_files(query: &str, installed: &[Bundle], home: &Path) -> Result<Vec<PathBuf>> {
    let app = resolve(query, installed)?;
    if app.path.canonicalize()?.starts_with("/System") {
        bail!("{} is a part of macOS and cannot be uninstalled", app.name);
    }
    let mut files = vec![app.path.clone()];
    for dirs in [DATA_DIRS, CACHE_DIRS, LAUNCH_DIRS] {
        files.extend(files_in_library(app, installed, home, dirs));
    }
    Ok(files)
}

fn files_in_library(app: &Bundle, installed: &[Bundle], home: &Path, dirs: &[&str]) -> Vec<PathBuf> {
    library_entries(home, dirs)
        .filter(|(owner, _)| belongs_to(owner, app, installed))
        .map(|(_, path)| path)
        .collect()
}

/// Entries of folders in `~/Library`, each with the name of its owner.
fn library_entries<'a>(home: &'a Path, dirs: &'a [&str]) -> impl Iterator<Item = (String, PathBuf)> + 'a {
    dirs.iter()
        .filter_map(|dir| fs::read_dir(home.join("Library").join(dir)).ok())
        .flatten()
        .flatten()
        .map(|entry| (owner_name(&entry.file_name().to_string_lossy()), entry.path()))
}

/// The bundle ID or application name in the name of a file, in lower case, without
/// what macOS adds: `TEAMID1234.group.com.example.app.plist` is `com.example.app`.
fn owner_name(entry: &str) -> String {
    let mut name = entry;
    for suffix in [".plist", ".savedState", ".binarycookies"] {
        name = name.strip_suffix(suffix).unwrap_or(name);
    }
    while let Some((first, rest)) = name.split_once('.') {
        let is_team_id = first.len() == 10 && first.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
        if !is_team_id && first != "group" && first != "groups" {
            break;
        }
        name = rest;
    }
    name.to_lowercase()
}

/// Whether `owner` is the bundle ID `id` or a part of that application, such as
/// `com.example.app.helper`. An ID of two words ("com.example") names a vendor, so
/// only the exact ID counts.
fn in_namespace(owner: &str, id: &str) -> bool {
    let id = id.to_lowercase();
    match owner.strip_prefix(id.as_str()) {
        Some(rest) => rest.is_empty() || (rest.starts_with('.') && id.matches('.').count() >= 2),
        None => false,
    }
}

/// Whether files named after `owner` belong to `app` and to no other installed
/// application. The bundle ID decides, the most specific one first: the data of
/// `com.example.app.beta` is not a part of `com.example.app` while both are installed.
/// Without an ID in the name the full name of the application has to match.
fn belongs_to(owner: &str, app: &Bundle, installed: &[Bundle]) -> bool {
    let match_len = |b: &Bundle| b.id.as_deref().filter(|id| in_namespace(owner, id)).map(str::len);
    let has_name = |b: &Bundle| is_specific_name(owner) && b.name.to_lowercase() == owner;
    let mut others = installed.iter().filter(|b| b.path != app.path);
    match match_len(app) {
        Some(len) => !others.any(|b| match_len(b) >= Some(len)),
        None => has_name(app) && !others.any(|b| match_len(b).is_some() || has_name(b)),
    }
}

/// Whether a name can point to one application. Short and generic names also stand
/// for shared folders.
fn is_specific_name(name: &str) -> bool {
    const GENERIC_NAMES: &[&str] = &[
        "app", "apps", "data", "cache", "caches", "log", "logs", "tmp", "temp", "support", "library", "user",
        "users", "shared", "common", "default", "client", "desktop", "helper", "mac", "macos", "electron", "github",
    ];
    name.chars().count() >= 3 && !GENERIC_NAMES.contains(&name)
}

/// The first two words of a bundle ID.
fn vendor(id: &str) -> Option<String> {
    let mut words = id.split('.');
    Some(format!("{}.{}", words.next()?, words.next()?).to_lowercase())
}

/// Whether a name in lower case has the form of a bundle ID of a third-party
/// application: a reversed domain and a product.
fn is_foreign_bundle_id(name: &str) -> bool {
    const DOMAINS: &[&str] =
        &["com", "org", "net", "app", "dev", "edu", "gov", "info", "pro", "tech", "one", "cloud", "software", "xyz"];
    const APPLE: &[&str] = &["com.apple.", "is.workflow.", "org.cups.", "org.swift."];
    let words: Vec<&str> = name.split('.').collect();
    let is_word = |w: &&str| !w.is_empty() && w.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    let is_country = words[0].len() == 2 && words[0].chars().all(|c| c.is_ascii_lowercase());
    words.len() >= 3
        && words.iter().all(is_word)
        && (is_country || DOMAINS.contains(&words[0]))
        && !APPLE.iter().any(|prefix| name.starts_with(prefix))
}

/// Whether the program of a launch item is there. Anything unclear counts as yes.
fn is_live_launch_item(plist_file: &Path) -> bool {
    let Some(item) = plist::Value::from_file(plist_file).ok().and_then(|v| v.into_dictionary()) else { return true };
    let program = item.get("Program").or_else(|| item.get("ProgramArguments")?.as_array()?.first());
    match program.and_then(|p| p.as_string()) {
        Some(path) if path.starts_with('/') => Path::new(path).exists(),
        _ => true,
    }
}

fn remnants(installed: &[Bundle], home: &Path, launch_dirs: &[PathBuf]) -> Vec<AppRemnant> {
    let launch_items: Vec<(String, PathBuf, bool)> = launch_dirs
        .iter()
        .filter_map(|dir| fs::read_dir(dir).ok())
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|ext| ext == "plist"))
        .map(|e| (owner_name(&e.file_name().to_string_lossy()), e.path(), is_live_launch_item(&e.path())))
        .collect();

    // One vendor names the files of its products in many ways, so while any product
    // of a vendor is there, all files of that vendor stay.
    let present: HashSet<String> = installed
        .iter()
        .filter_map(|b| b.id.as_deref())
        .chain(launch_items.iter().filter(|(.., live)| *live).map(|(owner, ..)| owner.as_str()))
        .filter_map(vendor)
        .collect();
    let is_left = |owner: &str| is_foreign_bundle_id(owner) && vendor(owner).is_some_and(|v| !present.contains(&v));

    let dirs = [DATA_DIRS, CACHE_DIRS].concat();
    let (left, other): (Vec<_>, Vec<_>) = library_entries(home, &dirs)
        .chain(launch_items.into_iter().filter(|(.., live)| !live).map(|(owner, path, _)| (owner, path)))
        .partition(|(owner, _)| is_left(owner));

    // "com.example.app.helper" goes under "com.example.app": the shorter ID sorts first.
    let mut groups: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    let mut left = left;
    left.sort();
    for (owner, path) in left {
        let group = groups.keys().find(|id| in_namespace(&owner, id)).cloned().unwrap_or(owner);
        groups.entry(group).or_default().push(path);
    }
    // A folder with a plain name ("Spotify") counts only next to a bundle ID with
    // that word ("com.spotify.client").
    let names: HashSet<String> = installed.iter().map(|b| b.name.to_lowercase()).collect();
    for (owner, path) in other {
        if !is_specific_name(&owner) || names.contains(&owner) {
            continue;
        }
        if let Some((_, paths)) = groups.iter_mut().find(|(id, _)| id.split('.').skip(1).any(|word| word == owner)) {
            paths.push(path);
        }
    }

    let mut remnants: Vec<AppRemnant> = groups
        .into_iter()
        .map(|(app_name, paths)| {
            let total_size = paths.iter().map(|p| get_size(p)).sum();
            AppRemnant { app_name, paths, total_size }
        })
        .filter(|r| r.total_size > 0)
        .collect();
    remnants.sort_by_key(|r| std::cmp::Reverse(r.total_size));
    remnants
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(path: PathBuf) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "x").unwrap();
    }

    fn plist(path: PathBuf, key: &str, value: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut dict = plist::Dictionary::new();
        dict.insert(key.into(), value.into());
        plist::Value::from(dict).to_file_xml(path).unwrap();
    }

    /// A home with the given applications and one-byte files in `~/Library`.
    fn home_with(apps: &[(&str, &str)], files: &[&str]) -> (tempfile::TempDir, Vec<Bundle>) {
        let home = tempfile::tempdir().unwrap();
        for (app, id) in apps {
            let info = home.path().join("Applications").join(app).join("Contents/Info.plist");
            plist(info, "CFBundleIdentifier", id);
        }
        for file in files {
            put(home.path().join("Library").join(file));
        }
        let installed = installed_bundles(&[home.path().join("Applications")]);
        (home, installed)
    }

    fn relative(paths: &[PathBuf], home: &Path) -> Vec<String> {
        let mut paths: Vec<_> = paths.iter().map(|p| p.strip_prefix(home).unwrap().display().to_string()).collect();
        paths.sort();
        paths
    }

    #[test]
    fn owner_is_read_from_the_file_name() {
        for (entry, owner) in [
            ("com.example.App.plist", "com.example.app"),
            ("com.example.App.savedState", "com.example.app"),
            ("ABCDE12345.com.example.App", "com.example.app"),
            ("group.com.example.App", "com.example.app"),
            ("ABCDE12345.group.com.example.App", "com.example.app"),
            ("Some App", "some app"),
        ] {
            assert_eq!(owner_name(entry), owner);
        }
    }

    #[test]
    fn applications_are_found_in_subfolders_but_not_in_other_applications() {
        let (_home, installed) = home_with(
            &[("One.app", "com.one.app"), ("Suite/Two.app", "com.two.app"), ("One.app/Contents/In.app", "com.one.in")],
            &[],
        );
        let mut names: Vec<_> = installed.iter().map(|b| b.name.as_str()).collect();
        names.sort();
        assert_eq!(names, ["One", "Two"]);
    }

    #[test]
    fn uninstall_takes_only_the_files_of_that_application() {
        let (home, installed) = home_with(
            &[
                ("Notion.app", "notion.id"),
                ("Notion Calendar.app", "com.cron.electron"),
                ("Browser.app", "com.vendor.browser"),
                ("Browser Beta.app", "com.vendor.browser.beta"),
                ("Go.app", "com.go.dev.app"),
            ],
            &[
                "Application Support/Notion/x",
                "Application Support/Notion Calendar/x",
                "Application Support/Notion-old/x",
                "Application Support/go/x",
                "Preferences/notion.id.plist",
                "Caches/notion.id.helper/x",
                "Caches/com.vendor.browser/x",
                "Caches/com.vendor.browser.helper/x",
                "Caches/com.vendor.browser.beta/x",
                "Caches/com.vendor.browsers/x",
                "Group Containers/ABCDE12345.com.vendor.browser/x",
                "LaunchAgents/com.vendor.browser.update.plist",
            ],
        );
        let files = |app| relative(&app_files(app, &installed, home.path()).unwrap(), home.path());
        assert_eq!(
            files("notion"),
            ["Applications/Notion.app", "Library/Application Support/Notion", "Library/Preferences/notion.id.plist"]
        );
        assert_eq!(
            files("Browser.app"),
            [
                "Applications/Browser.app",
                "Library/Caches/com.vendor.browser",
                "Library/Caches/com.vendor.browser.helper",
                "Library/Group Containers/ABCDE12345.com.vendor.browser",
                "Library/LaunchAgents/com.vendor.browser.update.plist",
            ]
        );
        // A name this short may stand for anything else as well.
        assert_eq!(files("Go"), ["Applications/Go.app"]);
    }

    #[test]
    fn only_an_installed_application_can_be_uninstalled() {
        let (home, installed) = home_with(
            &[("Notes.app", "com.a.notes"), ("Sub/Notes.app", "com.b.notes"), ("Other.app", "com.c.other")],
            &["Application Support/Gone/x"],
        );
        for query in ["com", "com.c", "Oth", "Gone", ""] {
            assert!(app_files(query, &installed, home.path()).is_err(), "{query}");
        }
        assert!(app_files("Notes", &installed, home.path()).unwrap_err().to_string().contains("Sub/Notes.app"));
        assert_eq!(resolve("COM.C.Other", &installed).unwrap().name, "Other");
        let path = home.path().join("Applications/Sub/Notes.app");
        assert_eq!(resolve(path.to_str().unwrap(), &installed).unwrap().path, path);
    }

    #[test]
    fn remnants_do_not_include_files_of_present_software() {
        let (home, installed) = home_with(
            &[("Editor.app", "com.present.editor")],
            &[
                "Application Support/Editor/x",
                "Application Support/Unknown/x",
                "Application Support/Player/x",
                "Caches/com.gone.player/x",
                "Caches/com.gone.player.helper/x",
                "Caches/com.present.updater/x",
                "Caches/com.apple.Safari/x",
                "Caches/com.served.tool/x",
                "Caches/python.3.11/x",
                "Preferences/com.gone.player.plist",
            ],
        );
        let agents = home.path().join("Library/LaunchAgents");
        plist(agents.join("com.served.agent.plist"), "Program", "/bin/sh");
        plist(agents.join("com.gone.player.agent.plist"), "Program", "/nonexistent/agent");

        let found = remnants(&installed, home.path(), &[agents]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].app_name, "com.gone.player");
        assert_eq!(
            relative(&found[0].paths, home.path()),
            [
                "Library/Application Support/Player",
                "Library/Caches/com.gone.player",
                "Library/Caches/com.gone.player.helper",
                "Library/LaunchAgents/com.gone.player.agent.plist",
                "Library/Preferences/com.gone.player.plist",
            ]
        );
    }
}

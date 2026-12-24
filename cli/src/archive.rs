//! Project archive: the single implementation used by the CLI, the TUI and the
//! desktop app.
//!
//! A project is packed into `<archive dir>/<name>.zip`, the zip is read back and
//! compared with what was packed, the manifest is saved, and only then the
//! source folder goes to the Trash. If any step fails, the source stays where it
//! is. Restore works the same way in reverse: the project is unpacked next to its
//! original location and renamed into place, and the archive goes to the Trash
//! only after that succeeded.

use crate::clean::remove_path;
use crate::scanner::{is_skippable_artifact, ProjectType};
use crate::utils::validate_delete_target;
use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, Permissions};
use std::io::{Read, Write};
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;

const MANIFEST_FILE: &str = ".macpurge-archive.json";

/// Files at least this large need the zip64 format. The margin below 4 GB covers
/// data that grows a little when it is compressed.
const ZIP64_THRESHOLD: u64 = 4_000_000_000;

const S_IFMT: u32 = 0o170000;
const S_IFLNK: u32 = 0o120000;

/// Archived project manifest entry
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchivedProjectEntry {
    pub name: String,
    pub original_path: PathBuf,
    pub archived_path: PathBuf,
    pub archived_at: i64,
    pub size_bytes: u64,
    pub project_type: ProjectType,
    /// "zip" for everything written today. "directory" or `None` marks a plain
    /// folder copy made by version 0.1, which can still be restored.
    #[serde(default)]
    pub archive_format: Option<String>,
}

/// The manifest file stored in the archive directory
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchiveManifest {
    pub version: u32,
    pub entries: Vec<ArchivedProjectEntry>,
}

impl Default for ArchiveManifest {
    fn default() -> Self {
        Self { version: 1, entries: Vec::new() }
    }
}

/// What an archive or restore is doing right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveStep {
    Compressing,
    MovingToTrash,
    Extracting,
}

/// Progress callback: step, bytes done, bytes in total (0 when unknown).
pub type OnStep<'a> = &'a dyn Fn(ArchiveStep, u64, u64);

/// Load the manifest. A missing file is an empty manifest. A damaged one is an
/// error: treating it as empty would overwrite the list of existing archives.
pub fn load_manifest(archive_dir: &Path) -> Result<ArchiveManifest> {
    let path = archive_dir.join(MANIFEST_FILE);
    let content = match fs::read_to_string(&path) {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(ArchiveManifest::default()),
        Err(e) => return Err(e).with_context(|| format!("Cannot read the archive list {}", path.display())),
    };
    serde_json::from_str(&content)
        .with_context(|| format!("The archive list {} is damaged. Fix or move it, then try again", path.display()))
}

/// Replace the manifest in one step, so a crash or a full disk cannot leave half
/// of it behind.
fn save_manifest(archive_dir: &Path, manifest: &ArchiveManifest) -> Result<()> {
    let path = archive_dir.join(MANIFEST_FILE);
    let tmp = archive_dir.join(format!("{MANIFEST_FILE}.tmp"));
    let write = || -> Result<()> {
        let mut f = File::create(&tmp)?;
        f.write_all(serde_json::to_string_pretty(manifest)?.as_bytes())?;
        f.sync_all()?;
        fs::rename(&tmp, &path)?;
        Ok(())
    };
    write().with_context(|| format!("Cannot save the archive list {}", path.display()))
}

/// Archive `source` into `archive_dir` and move the source to the Trash.
///
/// With `skip_artifacts`, folders that a build tool can recreate are left out of
/// the zip (see [`is_skippable_artifact`]). They go to the Trash with the source.
pub fn archive_project(
    archive_dir: &Path,
    source: &Path,
    skip_artifacts: bool,
    on_step: OnStep,
) -> Result<ArchivedProjectEntry> {
    archive_with(archive_dir, source, skip_artifacts, on_step, &move_to_trash)
}

/// Restore the project stored at `archived_path` to its original location.
pub fn restore_project(archive_dir: &Path, archived_path: &Path, on_step: OnStep) -> Result<PathBuf> {
    restore_with(archive_dir, archived_path, on_step, &move_to_trash)
}

fn move_to_trash(path: &Path) -> Result<()> {
    remove_path(path, false, true).map(|_| ())
}

type Dispose<'a> = &'a dyn Fn(&Path) -> Result<()>;

fn archive_with(
    archive_dir: &Path,
    source: &Path,
    skip_artifacts: bool,
    on_step: OnStep,
    dispose: Dispose,
) -> Result<ArchivedProjectEntry> {
    // Resolves symlinks, so the recorded path is the real folder.
    let source = validate_delete_target(source)?;
    if !source.is_dir() {
        bail!("{} is not a folder", source.display());
    }
    let archive_dir = fs::canonicalize(archive_dir)
        .with_context(|| format!("Archive directory not found: {}", archive_dir.display()))?;
    if archive_dir.starts_with(&source) {
        bail!("The archive directory is inside {}", source.display());
    }
    if source.starts_with(&archive_dir) {
        bail!("{} is already inside the archive directory", source.display());
    }
    let name = source
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| anyhow!("Invalid project path: {}", source.display()))?
        .to_string();
    // Refuse before the long part when the manifest is unusable.
    load_manifest(&archive_dir)?;

    let partial = archive_dir.join(format!(".{name}.zip.partial"));
    let packed = pack(&source, &partial, skip_artifacts, on_step).and_then(|()| {
        let dest = unique_zip_path(&archive_dir, &name);
        fs::rename(&partial, &dest)?;
        Ok(dest)
    });
    let dest = match packed {
        Ok(dest) => dest,
        Err(e) => {
            let _ = fs::remove_file(&partial);
            return Err(e.context(format!("Cannot archive {name}. The project was not changed")));
        }
    };

    let entry = ArchivedProjectEntry {
        name: name.clone(),
        original_path: source.clone(),
        archived_path: dest.clone(),
        archived_at: chrono::Utc::now().timestamp(),
        size_bytes: fs::metadata(&dest)?.len(),
        project_type: ProjectType::detect(&source),
        archive_format: Some("zip".to_string()),
    };
    let saved = load_manifest(&archive_dir).and_then(|mut m| {
        m.entries.push(entry.clone());
        save_manifest(&archive_dir, &m)
    });
    if let Err(e) = saved {
        let _ = fs::remove_file(&dest);
        return Err(e.context(format!("Cannot archive {name}. The project was not changed")));
    }

    on_step(ArchiveStep::MovingToTrash, 0, 0);
    dispose(&source).with_context(|| {
        format!(
            "{name} is archived at {}, but its folder could not be moved to the Trash",
            dest.display()
        )
    })?;
    Ok(entry)
}

fn restore_with(
    archive_dir: &Path,
    archived_path: &Path,
    on_step: OnStep,
    dispose: Dispose,
) -> Result<PathBuf> {
    let manifest = load_manifest(archive_dir)?;
    let entry = manifest
        .entries
        .iter()
        .find(|e| e.archived_path == archived_path)
        .ok_or_else(|| anyhow!("{} is not in the archive list", archived_path.display()))?;
    if !archived_path.exists() {
        bail!("The archive file is missing: {}", archived_path.display());
    }
    let dest = entry.original_path.clone();
    if fs::symlink_metadata(&dest).is_ok() {
        bail!("Destination already exists: {}", dest.display());
    }
    let (parent, dir_name) = match (dest.parent(), dest.file_name()) {
        (Some(p), Some(n)) => (p, n.to_string_lossy()),
        _ => bail!("Invalid original path: {}", dest.display()),
    };
    fs::create_dir_all(parent).with_context(|| format!("Cannot create {}", parent.display()))?;

    // Unpack beside the target, so a failure never leaves half a project there.
    let staging = parent.join(format!(".{dir_name}.macpurge-restore-{}", std::process::id()));
    fs::create_dir(&staging).with_context(|| format!("Cannot create {}", staging.display()))?;
    on_step(ArchiveStep::Extracting, 0, 0);
    let unpacked = if entry.archive_format.as_deref() == Some("zip") {
        unpack(archived_path, &staging, on_step)
    } else {
        copy_dir(archived_path, &staging)
    };
    if let Err(e) = unpacked.and_then(|()| fs::rename(&staging, &dest).map_err(Into::into)) {
        let _ = fs::remove_dir_all(&staging);
        return Err(e.context(format!("Cannot restore {}. The archive was kept", entry.name)));
    }

    load_manifest(archive_dir)
        .and_then(|mut m| {
            m.entries.retain(|e| e.archived_path != archived_path);
            save_manifest(archive_dir, &m)
        })
        .with_context(|| format!("Restored to {}, but the archive list was not updated", dest.display()))?;
    on_step(ArchiveStep::MovingToTrash, 0, 0);
    dispose(archived_path).with_context(|| {
        format!(
            "Restored to {}, but the archive {} could not be moved to the Trash",
            dest.display(),
            archived_path.display()
        )
    })?;
    Ok(dest)
}

/// `name.zip`, then `name_2.zip`, `name_3.zip` and so on.
fn unique_zip_path(archive_dir: &Path, name: &str) -> PathBuf {
    let first = archive_dir.join(format!("{name}.zip"));
    if !first.exists() {
        return first;
    }
    (2u32..)
        .map(|n| archive_dir.join(format!("{name}_{n}.zip")))
        .find(|p| !p.exists())
        .expect("an unused archive name exists")
}

// ---------- zip ----------

/// Calls the progress callback at most about a hundred times per archive.
struct Progress<'a> {
    on_step: OnStep<'a>,
    step: ArchiveStep,
    done: u64,
    total: u64,
    reported: u64,
}

impl<'a> Progress<'a> {
    fn new(on_step: OnStep<'a>, step: ArchiveStep, total: u64) -> Self {
        on_step(step, 0, total);
        Self { on_step, step, done: 0, total, reported: 0 }
    }

    fn add(&mut self, bytes: u64) {
        self.done += bytes;
        if self.done - self.reported > self.total / 100 {
            self.reported = self.done;
            (self.on_step)(self.step, self.done, self.total);
        }
    }
}

enum Kind {
    Dir,
    File(u64),
    Symlink(String),
}

struct Item {
    path: PathBuf,
    /// Path inside the zip
    name: String,
    mode: u32,
    kind: Kind,
}

/// List everything to be archived. Symlinks are recorded as links, never
/// followed. Sockets and pipes (git's fsmonitor socket, for example) exist only
/// while a program runs and cannot be stored, so they are left out.
fn collect(source: &Path, skip_artifacts: bool) -> Result<Vec<Item>> {
    let mut items = Vec::new();
    let walk = WalkDir::new(source)
        .min_depth(1)
        .into_iter()
        .filter_entry(|e| !(skip_artifacts && e.file_type().is_dir() && is_skippable_artifact(e.path())));
    for entry in walk {
        let entry = entry?;
        let path = entry.path().to_path_buf();
        let name = utf8(path.strip_prefix(source)?)?;
        let meta = fs::symlink_metadata(&path)?;
        let kind = if meta.is_symlink() {
            Kind::Symlink(utf8(&fs::read_link(&path)?)?)
        } else if meta.is_dir() {
            Kind::Dir
        } else if meta.is_file() {
            Kind::File(meta.len())
        } else {
            continue;
        };
        items.push(Item { path, name, mode: meta.permissions().mode() & 0o777, kind });
    }
    Ok(items)
}

fn utf8(path: &Path) -> Result<String> {
    path.to_str()
        .map(str::to_string)
        .ok_or_else(|| anyhow!("File name is not valid UTF-8: {}", path.display()))
}

/// Write `source` to `zip_path` and check the result.
fn pack(source: &Path, zip_path: &Path, skip_artifacts: bool, on_step: OnStep) -> Result<()> {
    let items = collect(source, skip_artifacts)?;
    let total = items.iter().map(|i| if let Kind::File(len) = i.kind { len } else { 0 }).sum();
    let mut progress = Progress::new(on_step, ArchiveStep::Compressing, total);
    let mut zip = zip::ZipWriter::new(File::create(zip_path)?);
    let mut written = 0u64;

    for item in &items {
        let options = SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .unix_permissions(item.mode);
        match &item.kind {
            Kind::Dir => zip.add_directory(format!("{}/", item.name), options)?,
            Kind::Symlink(target) => zip.add_symlink(item.name.as_str(), target.as_str(), SimpleFileOptions::default())?,
            Kind::File(len) => {
                zip.start_file(item.name.as_str(), options.large_file(*len >= ZIP64_THRESHOLD))?;
                let mut file = File::open(&item.path).with_context(|| format!("Cannot read {}", item.path.display()))?;
                let bytes = std::io::copy(&mut file, &mut zip)
                    .with_context(|| format!("Cannot archive {}", item.path.display()))?;
                written += bytes;
                progress.add(bytes);
            }
        }
    }
    zip.finish()?.sync_all()?;
    verify(zip_path, items.len(), written)
}

/// Read the whole zip back. The zip reader checks the CRC of every entry; the
/// number of entries and of bytes must match what was packed.
fn verify(zip_path: &Path, entries: usize, bytes: u64) -> Result<()> {
    let mut archive = zip::ZipArchive::new(File::open(zip_path)?).context("The new archive is unreadable")?;
    if archive.len() != entries {
        bail!("The new archive has {} entries instead of {entries}", archive.len());
    }
    let mut read = 0;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let n = std::io::copy(&mut entry, &mut std::io::sink())
            .with_context(|| format!("The new archive is damaged at {}", entry.name().unwrap_or_default()))?;
        if !is_symlink(entry.unix_mode()) {
            read += n;
        }
    }
    if read != bytes {
        bail!("The new archive holds {read} bytes instead of {bytes}");
    }
    Ok(())
}

fn is_symlink(mode: Option<u32>) -> bool {
    mode.is_some_and(|m| m & S_IFMT == S_IFLNK)
}

/// The path of a zip entry inside `dest`, or an error when it would leave it.
fn entry_path(dest: &Path, name: &str) -> Result<PathBuf> {
    let relative = Path::new(name);
    let inside = relative.components().all(|c| matches!(c, Component::Normal(_)));
    if !inside || relative.as_os_str().is_empty() {
        bail!("Unsafe path in the archive: {name}");
    }
    Ok(dest.join(relative))
}

/// Unpack into the empty folder `dest`. Any entry that cannot be restored is an
/// error: the caller removes the archive after a success.
fn unpack(zip_path: &Path, dest: &Path, on_step: OnStep) -> Result<()> {
    let mut archive = zip::ZipArchive::new(File::open(zip_path)?)?;
    let mut total = 0;
    for i in 0..archive.len() {
        let entry = archive.by_index_raw(i)?;
        entry_path(dest, &entry.name()?)?;
        total += entry.size();
    }
    let mut progress = Progress::new(on_step, ArchiveStep::Extracting, total);
    let mut links = Vec::new();
    let mut dir_modes = Vec::new();

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let path = entry_path(dest, &entry.name()?)?;
        let mode = entry.unix_mode();
        if entry.is_dir() {
            fs::create_dir_all(&path)?;
            dir_modes.push((path, mode));
            continue;
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        if is_symlink(mode) {
            let mut target = String::new();
            entry.read_to_string(&mut target)?;
            links.push((path, target));
            continue;
        }
        let mut file = File::create_new(&path).with_context(|| format!("Cannot create {}", path.display()))?;
        progress.add(std::io::copy(&mut entry, &mut file)?);
        set_mode(&path, mode)?;
    }

    // Links come after all files, so nothing is ever written through one. A link
    // placed below another link would land outside `dest`, hence the check.
    let root = fs::canonicalize(dest)?;
    for (path, target) in links {
        let parent = path.parent().unwrap_or(dest);
        if !fs::canonicalize(parent)?.starts_with(&root) {
            bail!("Unsafe link in the archive: {}", path.display());
        }
        symlink(&target, &path).with_context(|| format!("Cannot create the link {}", path.display()))?;
    }
    // Folder modes last and deepest first: a read-only folder accepts no files.
    for (path, mode) in dir_modes.iter().rev() {
        set_mode(path, *mode)?;
    }
    Ok(())
}

fn set_mode(path: &Path, mode: Option<u32>) -> Result<()> {
    match mode.map(|m| m & 0o777) {
        Some(m) if m != 0 => Ok(fs::set_permissions(path, Permissions::from_mode(m))?),
        _ => Ok(()),
    }
}

/// Copy a folder archive made by version 0.1 into the empty folder `dest`.
fn copy_dir(src: &Path, dest: &Path) -> Result<()> {
    for entry in WalkDir::new(src).min_depth(1) {
        let entry = entry?;
        let target = dest.join(entry.path().strip_prefix(src)?);
        if entry.path_is_symlink() {
            symlink(fs::read_link(entry.path())?, &target)?;
        } else if entry.file_type().is_dir() {
            fs::create_dir(&target)?;
        } else {
            fs::copy(entry.path(), &target).with_context(|| format!("Cannot copy {}", entry.path().display()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    use tempfile::{tempdir, TempDir};

    /// Tests never touch the real Trash: "disposing" deletes inside the temp dir.
    fn dispose(path: &Path) -> Result<()> {
        if path.is_dir() { fs::remove_dir_all(path)? } else { fs::remove_file(path)? }
        Ok(())
    }

    fn quiet(_: ArchiveStep, _: u64, _: u64) {}

    struct Fixture {
        _tmp: TempDir,
        archive: PathBuf,
        project: PathBuf,
    }

    fn fixture() -> Fixture {
        let tmp = tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap();
        let archive = root.join("archive");
        let project = root.join("code/app");
        fs::create_dir_all(&archive).unwrap();
        fs::create_dir_all(&project).unwrap();
        Fixture { _tmp: tmp, archive, project }
    }

    fn put(base: &Path, rel: &str, content: &str) -> PathBuf {
        let path = base.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        path
    }

    fn archive(f: &Fixture, skip: bool) -> Result<ArchivedProjectEntry> {
        archive_with(&f.archive, &f.project, skip, &quiet, &dispose)
    }

    fn restore(f: &Fixture, entry: &ArchivedProjectEntry) -> Result<PathBuf> {
        restore_with(&f.archive, &entry.archived_path, &quiet, &dispose)
    }

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    fn git(dir: &Path, args: &[&str]) {
        let ok = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "git {args:?}");
    }

    #[test]
    fn round_trip_keeps_content_modes_links_and_odd_names() {
        let f = fixture();
        put(&f.project, "src/main.txt", "hello");
        put(&f.project, "odd \\ name: \u{43f}\u{440}\u{438}.txt", "odd");
        let script = put(&f.project, "run.sh", "#!/bin/sh\n");
        fs::set_permissions(&script, Permissions::from_mode(0o755)).unwrap();
        put(&f.project, "locked/file", "x");
        fs::set_permissions(f.project.join("locked"), Permissions::from_mode(0o555)).unwrap();
        fs::create_dir(f.project.join("empty")).unwrap();
        symlink("src/main.txt", f.project.join("link")).unwrap();
        symlink("/nowhere/at/all", f.project.join("broken")).unwrap();

        // A read-only folder cannot be emptied by the test's own dispose.
        let unlock = |p: &Path| {
            let locked = p.join("locked");
            if locked.is_dir() {
                fs::set_permissions(locked, Permissions::from_mode(0o755))?;
            }
            dispose(p)
        };
        let entry = archive_with(&f.archive, &f.project, false, &quiet, &unlock).unwrap();
        assert!(!f.project.exists());
        assert_eq!(load_manifest(&f.archive).unwrap().entries.len(), 1);

        assert_eq!(restore(&f, &entry).unwrap(), f.project);
        assert_eq!(fs::read_to_string(f.project.join("src/main.txt")).unwrap(), "hello");
        assert_eq!(fs::read_to_string(f.project.join("odd \\ name: \u{43f}\u{440}\u{438}.txt")).unwrap(), "odd");
        assert_eq!(mode(&f.project.join("run.sh")), 0o755);
        assert_eq!(mode(&f.project.join("locked")), 0o555);
        assert!(f.project.join("empty").is_dir());
        assert_eq!(fs::read_link(f.project.join("link")).unwrap(), Path::new("src/main.txt"));
        assert_eq!(fs::read_link(f.project.join("broken")).unwrap(), Path::new("/nowhere/at/all"));
        assert!(!entry.archived_path.exists());
        assert!(load_manifest(&f.archive).unwrap().entries.is_empty());
        fs::set_permissions(f.project.join("locked"), Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn empty_project_can_be_archived() {
        let f = fixture();
        let entry = archive(&f, true).unwrap();
        restore(&f, &entry).unwrap();
        assert!(f.project.is_dir());
    }

    #[test]
    fn damaged_manifest_stops_everything_and_is_kept() {
        let f = fixture();
        put(&f.project, "a", "a");
        let manifest = put(&f.archive, MANIFEST_FILE, "{ not json");
        assert!(archive(&f, false).unwrap_err().to_string().contains("damaged"));
        assert!(f.project.join("a").exists());
        assert_eq!(fs::read_to_string(manifest).unwrap(), "{ not json");
        assert_eq!(fs::read_dir(&f.archive).unwrap().count(), 1);
    }

    #[test]
    fn archive_survives_when_the_source_cannot_be_removed() {
        let f = fixture();
        put(&f.project, "a", "a");
        let err = archive_with(&f.archive, &f.project, false, &quiet, &|_| bail!("no")).unwrap_err();
        assert!(err.to_string().contains("is archived at"));
        assert!(f.project.join("a").exists());
        let entries = load_manifest(&f.archive).unwrap().entries;
        assert!(entries[0].archived_path.exists());
    }

    #[test]
    fn unreadable_file_leaves_the_project_and_no_archive() {
        let f = fixture();
        let secret = put(&f.project, "secret", "x");
        fs::set_permissions(&secret, Permissions::from_mode(0o000)).unwrap();
        if File::open(&secret).is_ok() {
            return; // running as root
        }
        assert!(archive(&f, false).is_err());
        assert!(secret.exists());
        assert_eq!(fs::read_dir(&f.archive).unwrap().count(), 0);
    }

    #[test]
    fn same_name_gets_its_own_archive() {
        let f = fixture();
        put(&f.project, "v", "1");
        let first = archive(&f, false).unwrap();
        put(&f.project, "v", "2");
        let second = archive(&f, false).unwrap();
        assert_eq!(second.archived_path.file_name().unwrap(), "app_2.zip");
        restore(&f, &first).unwrap();
        assert_eq!(fs::read_to_string(f.project.join("v")).unwrap(), "1");
        assert!(restore(&f, &second).unwrap_err().to_string().contains("already exists"));
        assert!(second.archived_path.exists());
    }

    #[test]
    fn archive_directory_and_project_must_not_overlap() {
        let f = fixture();
        let inner = f.project.join("archive");
        fs::create_dir(&inner).unwrap();
        assert!(archive_with(&inner, &f.project, false, &quiet, &dispose).is_err());
        let stored = f.archive.join("x");
        fs::create_dir(&stored).unwrap();
        assert!(archive_with(&f.archive, &stored, false, &quiet, &dispose).is_err());
    }

    #[test]
    fn folder_archive_from_an_old_version_is_restored() {
        let f = fixture();
        fs::remove_dir(&f.project).unwrap();
        let stored = f.archive.join("app");
        put(&stored, "src/a", "a");
        symlink("src/a", stored.join("l")).unwrap();
        put(
            &f.archive,
            MANIFEST_FILE,
            &format!(
                r#"{{"version":1,"entries":[{{"name":"app","original_path":{:?},"archived_path":{:?},"archived_at":1,"size_bytes":1,"project_type":"Node"}}]}}"#,
                f.project, stored
            ),
        );
        restore_with(&f.archive, &stored, &quiet, &dispose).unwrap();
        assert_eq!(fs::read_to_string(f.project.join("src/a")).unwrap(), "a");
        assert_eq!(fs::read_link(f.project.join("l")).unwrap(), Path::new("src/a"));
        assert!(!stored.exists());
    }

    /// Register a hand-made zip as the archive of the fixture's project.
    fn register(f: &Fixture, build: impl FnOnce(&mut zip::ZipWriter<File>)) -> ArchivedProjectEntry {
        fs::remove_dir(&f.project).unwrap();
        let path = f.archive.join("app.zip");
        let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
        build(&mut zip);
        zip.finish().unwrap();
        let entry = ArchivedProjectEntry {
            name: "app".into(),
            original_path: f.project.clone(),
            archived_path: path,
            archived_at: 1,
            size_bytes: 1,
            project_type: ProjectType::Unknown,
            archive_format: Some("zip".into()),
        };
        save_manifest(&f.archive, &ArchiveManifest { version: 1, entries: vec![entry.clone()] }).unwrap();
        entry
    }

    fn assert_refused(f: &Fixture, entry: &ArchivedProjectEntry) {
        assert!(restore(f, entry).unwrap_err().to_string().contains("archive was kept"));
        assert!(entry.archived_path.exists());
        assert_eq!(load_manifest(&f.archive).unwrap().entries.len(), 1);
        // Neither the project nor a staging folder is left behind.
        assert_eq!(fs::read_dir(f.project.parent().unwrap()).unwrap().count(), 0);
    }

    #[test]
    fn entry_outside_the_project_keeps_the_archive() {
        let f = fixture();
        let entry = register(&f, |zip| {
            zip.start_file("ok", SimpleFileOptions::default()).unwrap();
            zip.start_file("../../evil", SimpleFileOptions::default()).unwrap();
        });
        assert_refused(&f, &entry);
        assert!(!f.archive.parent().unwrap().join("evil").exists());
    }

    #[test]
    fn link_below_a_link_keeps_the_archive() {
        let f = fixture();
        let outside = f.archive.to_str().unwrap().to_string();
        let entry = register(&f, |zip| {
            zip.add_symlink("dir", outside.as_str(), SimpleFileOptions::default()).unwrap();
            zip.add_symlink("dir/evil", "/etc/hosts", SimpleFileOptions::default()).unwrap();
        });
        assert_refused(&f, &entry);
        assert!(fs::symlink_metadata(f.archive.join("evil")).is_err());
    }

    #[test]
    fn artifacts_are_left_out_but_committed_folders_are_kept() {
        let f = fixture();
        put(&f.project, "package.json", "{}");
        put(&f.project, "composer.json", "{}");
        put(&f.project, ".gitignore", "node_modules\n");
        put(&f.project, "node_modules/x/index.js", "x");
        put(&f.project, "vendor/patched.php", "mine");
        put(&f.project, "dist/release.js", "built");
        git(&f.project, &["init", "-q"]);
        git(&f.project, &["add", "-A"]);
        git(&f.project, &["commit", "-qm", "init"]);

        let entry = archive(&f, true).unwrap();
        restore(&f, &entry).unwrap();
        assert!(!f.project.join("node_modules").exists());
        assert!(f.project.join("vendor/patched.php").exists());
        assert!(f.project.join("dist/release.js").exists());
    }

    #[test]
    fn everything_is_kept_when_artifacts_are_not_skipped() {
        let f = fixture();
        put(&f.project, "node_modules/x/index.js", "x");
        let entry = archive(&f, false).unwrap();
        restore(&f, &entry).unwrap();
        assert!(f.project.join("node_modules/x/index.js").exists());
    }

    #[test]
    fn verify_rejects_a_truncated_or_incomplete_zip() {
        let f = fixture();
        put(&f.project, "a", &"data ".repeat(5000));
        put(&f.project, "b", "b");
        let zip = f.archive.join("t.zip");
        pack(&f.project, &zip, false, &quiet).unwrap();
        assert!(verify(&zip, 2, 25001).is_ok());
        assert!(verify(&zip, 3, 25001).is_err());
        assert!(verify(&zip, 2, 25000).is_err());
        let bytes = fs::read(&zip).unwrap();
        fs::write(&zip, &bytes[..bytes.len() / 2]).unwrap();
        assert!(verify(&zip, 2, 25001).is_err());
    }
}

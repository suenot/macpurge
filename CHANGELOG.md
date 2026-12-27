# Changelog

All notable changes to MacPurge (CLI and desktop app) are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), versions follow [SemVer](https://semver.org/).

## [Unreleased]

### Fixed
- The README links to the website [macpurge.suenot.com](https://macpurge.suenot.com). Before, it pointed to a private repository, so visitors got a 404 (#39, thanks to @Ribeiro-MD).

## [0.2.0] - 2026-12-25

### Removed
- Recipes, in the CLI, the terminal UI and the desktop app. The pages Dev Artifacts, Packages, System and Dev Tools and the schedule cover the same cleanups.
- The `ask` and `analyze` commands and Markdown reports.
- The settings `scan.artifact_types` and `cleanup.log_deletions`, which had no effect. A config that still has them is read as before.

### Changed
- The CLI has one family of cleanup commands: `clean dev`, `packages`, `devtools`, `ai`, `system`, `docker` and `path`. They replace `clean npm`, `clean rust-target` and similar, and `clean-packages`, `clean-devtools`, `clean-ai`, `clean-system`, `clean-path`. Each one lists what it found and asks first, unless `--yes` is given.
- JSON output holds all scanned directories in one `scan_results` array.
- The scheduled package task cleans every supported package manager.
- The system logs category covers only the logs of the user, not `/var/log`.
- Archives are always zip files. The "Compress to ZIP" setting is gone; folder archives made by earlier versions can still be restored.
- "Clean artifacts" became "Skip Build Artifacts": `node_modules`, `target` and similar folders are left out of the zip and are no longer deleted from the project first. Folders with files tracked by git are always archived.
- The desktop app asks for confirmation before it archives projects.
- `apps uninstall` takes the name, bundle ID or path of an installed application; a part of a name is an error. It removes only files with the bundle ID or the full name of that application.
- `apps remnants` lists the files it found and leaves out everything of vendors whose software is still on the Mac.
- Xcode Archives, simulators and Android emulators are no longer called safe: `clean devtools` skips them, and the desktop app marks them "check first".
- The age of a dev artifact is the last change of its project or of any file in it, not the date of the folder.
- `schedule enable` shows what it will clean and asks first, unless `--yes` is given. `--tasks` chooses the tasks; a new schedule is weekly and cleans dev artifacts and package caches, no longer everything. The terminal UI asks too.
- "Run Now" on the Schedule page runs the tasks that are ticked, saved or not, after a confirmation.
- Closing the window of the desktop app keeps MacPurge in the menu bar. A click on the Dock icon or "Show MacPurge" opens it again.
- Dialogs say where the items go: to the Trash, which frees the space once you empty it, or away for good.
- The Dashboard lists the largest artifacts first and shows a size only for what was scanned. "Review and Clean" opens the list of artifacts.
- The desktop window runs under a content security policy.
- A commit from MacPurge is refused when a new or changed file looks like it holds keys or passwords.
- All dependencies are up to date, among them Tauri 2.13, Next.js 16, React 19 and the zip library.
- Tests and lints run on every pull request and before every release, and releases use the locked dependency versions.

### Fixed
- Folders that only share a name with build output (`build`, `bin`, `vendor`, `target`...) are no longer offered as dev artifacts, and neither are `node_modules` inside installed applications.
- `.next`, `.nuxt`, `.stack-work`, `.build`, `.dart_tool`, `.pytest_cache`, `.mypy_cache` and `.tox` are found.
- Standard folders of the home directory, folders with keys and mail, and parts of macOS cannot be deleted by any command.
- Sizes of applications and other deleted items are what they take on disk: Docker no longer shows the maximum size of its virtual disk.
- Applications in subfolders of `/Applications` are listed.
- Scheduled cleanup spares dev artifacts modified in the last 30 days, or in the period set in `cleanup.older_than_days`, and reports tasks that failed.
- "Empty Trash" empties the Trash instead of moving its files into it again.
- Xcode data is no longer deleted without a question.
- The Docker cleanup removes only dangling images and the build cache, and its dry run shows the size.
- `macpurge scan .` finds artifacts; a missing directory or a wrong `--min-size` is an error with a non-zero exit code.
- The size shown for old downloads uses the age you asked for.
- iOS backups can be cleaned by the id that the scan prints.
- `clean ai --model` matches model names only, not folders of the path.
- Directories added to the config with a relative path are stored in full.
- Archiving and restoring no longer lose data: the zip is checked entry by entry and recorded before the original goes to the Trash, and any failure leaves the original in place.
- A damaged archive list is reported instead of being replaced with an empty one.
- Zip archives keep the executable bit, accept files over 4 GB and can be made from an empty project.
- "Delete project" in the desktop app respects the Trash setting.
- The Projects screen shows archive and restore errors, project sizes and git states that arrive late.
- A schedule enabled in the desktop app runs the cleanup instead of opening the app, and a changed schedule takes effect at once. **Enable your schedule once more after the update** to get both.
- Weekly and monthly cron expressions run on their day instead of every day, and a schedule that cannot be read is an error.
- A config file with a mistake is reported with the line. Before, the app could replace it with an empty one and scan excluded folders.
- The Schedule page shows errors, and names the Docker and log tasks after what they clean.
- Disk Usage counts files at any depth. Folders deeper than 12 levels were left out of the sizes.
- A cancelled Disk Usage scan is no longer kept as a complete one, and moving an item to the Trash makes the folders above it smaller.
- Browser and mail caches, the Go module cache and Homebrew downloads are counted once.
- Unusual volumes no longer crash the list of disks.
- "Select All" on the Dev Artifacts page takes only the artifacts that the filter shows.
- "Quick Scan" in the menu bar starts a scan.
- "Package Caches" on the Dashboard opens the Packages page.
- The desktop app marks an item as cleaned only when it is gone, and shows why the others are left.
- An application moved to the Trash no longer comes back to the list while sizes are loading.
- The window stays responsive during a cleanup, a scheduled run and the CLI install.
- Dialogs are opaque, so the page behind no longer shows through the text.

## [0.1.1] - 2026-11-11

### Added
- Browser demo of the desktop UI with invented data.

### Fixed
- Moving files to the Trash no longer plays the Finder sound.

## [0.1.0] - 2026-11-10

### Added
- CLI and terminal UI for scanning and cleaning build artifacts, package caches, system caches, developer tools and AI models.
- Desktop app: dashboard, disk usage sunburst, projects with git status and archiving, applications, schedule, settings, onboarding for Full Disk Access.
- Global list of excluded folders.
- Release builds for Apple silicon and Intel.

[Unreleased]: https://github.com/suenot/macpurge/compare/v0.2.0...HEAD
[0.2.0]: https://github.com/suenot/macpurge/compare/v0.1.1...v0.2.0
[0.1.1]: https://github.com/suenot/macpurge/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/suenot/macpurge/releases/tag/v0.1.0

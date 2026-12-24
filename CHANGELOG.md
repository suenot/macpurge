# Changelog

All notable changes to MacPurge (CLI and desktop app) are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), versions follow [SemVer](https://semver.org/).

## [Unreleased]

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

### Fixed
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

[Unreleased]: https://github.com/suenot/macpurge/compare/v0.1.1...HEAD
[0.1.1]: https://github.com/suenot/macpurge/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/suenot/macpurge/releases/tag/v0.1.0
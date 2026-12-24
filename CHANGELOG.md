# Changelog

All notable changes to MacPurge (CLI and desktop app) are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), versions follow [SemVer](https://semver.org/).

## [Unreleased]

### Changed
- Archives are always zip files. The "Compress to ZIP" setting is gone; folder archives made by earlier versions can still be restored.
- "Clean artifacts" became "Skip Build Artifacts": `node_modules`, `target` and similar folders are left out of the zip and are no longer deleted from the project first. Folders with files tracked by git are always archived.
- The desktop app asks for confirmation before it archives projects.

### Fixed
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

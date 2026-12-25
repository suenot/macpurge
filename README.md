# MacPurge

Disk cleanup tool for macOS developers. Finds build artifacts, package caches, system caches, developer tool data and AI models, shows what they take and removes what you pick.

Two components: **CLI** with a terminal UI (Rust) and **Desktop App** (Tauri 2 + Next.js). The landing page lives in [macpurge-landing](https://github.com/suenot/macpurge-landing).

## Architecture

```
macpurge/
  cli/                    # Rust crate: library + `macpurge` binary (CLI and TUI)
  desktop/
    src/                  # Next.js 16 frontend (App Router)
    src-tauri/            # Tauri 2 backend (Rust)
```

The desktop app uses the CLI crate as a library (`macpurge = { path = "../../cli" }`), so all scanning and cleaning logic is shared.

## Features

Deleted files go to the macOS Trash by default (`cleanup.use_trash`), so a cleanup can be undone. Folders such as `~/Documents` and `~/Library` themselves, everything in `~/.ssh` and other key folders, and parts of macOS are never deleted.

### Disk Overview and Disk Usage
- Free space of all mounted volumes in the app and in the menu bar, updated when a drive is connected or removed (DiskArbitration)
- Interactive sunburst of what takes space in any folder

### Dev Artifacts
- Finds `node_modules`, `target`, `.venv`, `__pycache__`, `.next`, `.gradle`, `build`, `vendor`, `deps`, `.stack-work`, `.build`, `.dart_tool` and similar folders in your project directories
- A folder counts only when a tool can recreate it: `target` next to `Cargo.toml`, `build` next to a Gradle file and so on; folders tracked by git are left alone
- Filters by minimum size and by the last change of the project, dry run in the CLI

### Applications
- Installed applications with sizes
- CLI: full uninstall of an application with its files in `~/Library`, a list of what applications that are gone seem to have left

### Package Caches
- npm, yarn, pnpm, pip, cargo, rustup, go, gem, brew, composer

### System
- User caches, browser caches, logs, iOS backups, Trash, old downloads, mail caches

### Dev Tools
- Xcode: DerivedData, Archives, device support files, simulators
- Android Studio: SDK, AVD images, Gradle caches
- Archives, simulators, AVD images, the SDK and virtual machines are marked "check first" and are not part of a general cleanup
- Docker: disk use of images, containers, volumes and build cache; the cleanup removes dangling images and the build cache, never containers or volumes
- Virtual machines: Parallels, UTM, VMware, VirtualBox

### AI Models
- **Ollama**, **LM Studio**, **ComfyUI** and the **Hugging Face cache**, with the size of every model
- Models are chosen one by one, so you keep what you use

### Projects
- Projects from the configured directories with their type, size and git state (uncommitted changes, unpushed commits per remote)
- Commit and push to all remotes; a commit is refused when a file looks like it holds secrets
- Archive a project to a zip in a directory you choose, and restore it later

### Scheduled Cleanup
- Runs through a macOS LaunchAgent: daily, weekly, monthly or by a cron expression
- You choose the tasks: dev artifacts, packages, Docker, system logs, browser caches, Trash
- Dev artifacts of projects changed in the last 30 days are spared (`cleanup.older_than_days`)

## CLI

Install it with Cargo, or from the desktop app: Settings → Command line tool → Install CLI.

```bash
cargo install --git https://github.com/suenot/macpurge macpurge

macpurge                                  # terminal UI
macpurge scan-dev --min-size 100MB        # artifacts in the configured project directories
macpurge clean dev ~/projects --dry-run   # what a cleanup would remove
macpurge usage ~ --depth 2                # what takes space
```

All commands are described in [cli/README.md](cli/README.md).

## Desktop App

| Page | Description |
|------|-------------|
| Dashboard | Free space and quick scan of dev artifacts |
| Disk Usage | Sunburst of a folder, move to Trash from the chart |
| Projects | Projects with git state, commit and push, archive and restore |
| Dev Artifacts | Build artifacts across projects |
| Packages | Package manager caches |
| System | System caches, logs, downloads, Trash |
| Applications | Installed applications |
| Dev Tools | Xcode, Android Studio, Docker, virtual machines |
| AI Models | Ollama, LM Studio, Hugging Face, ComfyUI |
| Schedule | Automatic cleanup |
| Settings | Project directories, exclusions, archive directory, cleanup options, CLI install |

Closing the window keeps MacPurge in the menu bar, with the free space next to its icon. The menu there opens the window, starts a scan of dev artifacts or quits the app.

```bash
cd desktop
npm install
npm run tauri:dev    # Development
npm run tauri:build  # Production build
```

Built with Tauri 2, Next.js 16, Tailwind CSS, D3, Framer Motion and Lucide icons.

`desktop/scripts/build-demo.sh` builds the browser demo: the same UI with invented data instead of the Rust backend.

## Configuration

Config file: `~/.macpurge/config.toml`, shared by the CLI and the desktop app. Every key is optional; the values below are the defaults, except the paths.

```toml
project_dirs = ["~/projects", "~/work"]
archive_dir = "~/archive"          # where archived projects go, unset by default
excluded_dirs = ["~/projects/big"] # never scanned

[scan]
max_depth = 10
include_hidden = false
# min_size_bytes = 104857600       # hide smaller artifacts

[cleanup]
confirm_before_delete = true       # desktop app: ask before a cleanup
use_trash = true                   # false deletes permanently
# older_than_days = 30             # scheduled cleanup spares newer artifacts

[archive]
scan_batch_size = 3
clean_artifacts_before_archive = true  # leave build artifacts out of the zip

[schedule]
enabled = false
cron = "weekly"

[schedule.tasks]
clean_dev = true
clean_packages = true
clean_docker = false
clean_system = false
clean_browsers = false
empty_trash = false
```

## Building

Requires the stable Rust toolchain, Node.js 20.9+ and Xcode Command Line Tools.

```bash
cd cli && cargo build --release            # target/release/macpurge
cd cli && cargo test
cd desktop && npm install && npm run tauri:build   # src-tauri/target/release/bundle/
```

## Project Structure

```
cli/src/
  main.rs               # command line (clap)
  commands/             # one file per command group, text and JSON output
  tui/                  # terminal UI
  lib.rs                # library exports
  ops.rs                # operations shared by the CLI, the TUI and the desktop app
  scanner/              # dev artifacts, packages, dev tools, AI models, system, apps, disks, usage tree
  clean.rs              # deleting files and what was freed
  docker.rs             # Docker cleanup
  archive.rs            # project archives
  schedule.rs           # LaunchAgent
  config.rs             # ~/.macpurge/config.toml
  utils/                # sizes, protected paths, files with secrets

desktop/src-tauri/src/
  lib.rs                # app setup and the list of commands
  commands/             # Tauri commands, one file per page
  disk_watcher.rs       # DiskArbitration
  tray.rs               # menu bar item

desktop/src/
  app/                  # one folder per page
  components/           # shared UI components
  lib/                  # Tauri wrappers, types, demo data
```

Changes per version are in [CHANGELOG.md](CHANGELOG.md).

## License

MIT

## Author

Evgeny ([github.com/suenot](https://github.com/suenot))

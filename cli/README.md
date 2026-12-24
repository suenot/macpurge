# macpurge

Command line tool and terminal UI for cleaning macOS disk space: build artifacts of projects, package manager caches, system caches, developer tools and AI models.

## Installation

```bash
cargo install --git https://github.com/suenot/macpurge macpurge
```

Or from the sources: `cd cli && cargo build --release`, the binary is `target/release/macpurge`. The desktop app can install it too: Settings → Command line tool.

## Terminal UI

Run `macpurge` in a terminal (or `macpurge tui`). Sections: Disk Usage, Projects, Dev Artifacts, Packages, System, Applications, Dev Tools, AI Models, Schedule, Settings.

`j/k` move · `Tab` switch pane · `Space` select · `a` all · `d` delete (asks first) · `D` dry run · `o` reveal in Finder · `/` filter · `r` rescan · `c`/`p`/`A` commit/push/archive (Projects) · `?` help · `q` quit

## Scanning

```bash
macpurge scan [PATH]              # one directory, the current one by default
macpurge scan ~/projects --dev    # dev artifacts only
macpurge scan --all               # all user disks
macpurge scan-dev                 # dev artifacts in the project directories from the config
macpurge scan-dev --min-size 100MB --older-than 30
macpurge scan-packages            # npm, cargo, pip, brew...
macpurge scan-system              # caches, logs, Trash, downloads
macpurge scan-devtools            # Xcode, Android Studio, Docker, virtual machines
macpurge scan-ai                  # Ollama, LM Studio, Hugging Face, ComfyUI
macpurge usage ~/projects --depth 2 --top 10   # size tree
macpurge disks                    # free space of the disks
```

`scan`, `scan-dev` and `usage` print JSON with `-o json`. The largest `node_modules` folders, for example:

```bash
macpurge scan ~/projects --dev -o json \
  | jq '[.scan_results[].entries[] | select(.file_type == "NodeModules")] | sort_by(-.size_bytes) | .[:10]'
```

## Cleaning

Every `clean` command lists what it found and asks before it deletes. `-n`, `--dry-run` shows the list and removes nothing; `-y`, `--yes` skips the question. Files go to the Trash unless `cleanup.use_trash` is `false` in the config.

```bash
macpurge clean dev                        # project directories from the config
macpurge clean dev ~/projects --type node-modules --older-than 30
macpurge clean packages --manager npm     # all managers without --manager
macpurge clean devtools --tool xcode
macpurge clean ai --model llama3          # part of the model name, required
macpurge clean system user_cache          # or browser_cache, system_logs, ios_backups, trash, downloads_old, mail_caches
macpurge clean docker                     # dangling images and the build cache
macpurge clean path PATH...               # protected locations are refused
```

## Applications

```bash
macpurge apps list
macpurge apps remnants                    # what applications that are gone seem to have left
macpurge apps uninstall "App Name"        # or the bundle ID or path; asks first
```

## Projects

```bash
macpurge projects list                    # sizes and git state
macpurge projects status [PATH]
macpurge projects commit PATH             # stage everything, automatic message; stops at files with secrets
macpurge projects push PATH               # all remotes, or --remote NAME
macpurge projects archive PATH...         # zip into the archive directory
macpurge projects archives
macpurge projects restore NAME
macpurge projects delete PATH
```

## Schedule

```bash
macpurge schedule enable                  # weekly, dev artifacts and package caches; asks first
macpurge schedule enable daily --tasks dev,packages,docker,logs,browsers,trash
macpurge schedule enable '30 2 * * 1'     # Mondays at 2:30
macpurge schedule status
macpurge schedule run-now
macpurge schedule disable
```

## Configuration

```bash
macpurge config --show
macpurge config --add-dir ~/projects      # --remove-dir
macpurge config --exclude ~/projects/big  # --unexclude
macpurge config --archive-dir ~/archive   # --clear-archive-dir
```

The file is `~/.macpurge/config.toml`; all keys are in the [main README](../README.md#configuration).

## Dev Artifacts

| Language | Folders |
|----------|---------|
| Node.js | `node_modules`, `.next`, `.nuxt` |
| Python | `.venv`, `venv`, `__pycache__`, `.pytest_cache`, `.mypy_cache`, `.tox` |
| Rust | `target` |
| Go, PHP | `vendor` |
| Java, Kotlin | `.gradle`, `build`, `target` |
| Ruby | `vendor/bundle` |
| .NET | `bin`, `obj` |
| Elixir | `_build`, `deps` |
| Haskell | `.stack-work` |
| Swift | `.build` |
| Dart, Flutter | `.dart_tool`, `build` |

A folder counts only with the marks of its tool, for example `target` next to `Cargo.toml` or `build` next to a Gradle file. Folders with files tracked by git and folders inside applications are skipped. The age is that of the last change in the project or in the folder, whichever is later.

## Requirements

macOS 10.15+, a stable Rust toolchain for building.

## License

MIT

## Author

Evgeny (github.com/suenot)

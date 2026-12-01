# Changelog

All notable changes to CopyForge will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.2.0-alpha.2] - 2026-12-01 (Early Alpha)

### Added
- **Portable Storage Override (`COPYFORGE_DATA_DIR`)**: Optional environment variable to store `profiles.json`, `favorites.json`, `history.json`, and `logs/` in a custom folder instead of `%APPDATA%\CopyForge`.
- **In-App Log Reader Popup Modal**: Added a `Logs (N)` header button and per-run `Log Reader` buttons opening a master-detail popup with runs on the left and a line-by-line severity-colored log viewer on the right (`Error` red, `Warning` orange, `Success` green, `Section` blue) plus `All Lines`, `Errors & Warnings`, and `Errors Only` filters.
- **Favorite Folders**: Added `Pin` buttons next to Source and Destination to save frequent paths to `%APPDATA%\CopyForge\favorites.json` with one-click `-> Src`, `-> Dst`, and remove actions.
- **CPU-Aware `/MT` Thread Advisor**: Added processor logical-core detection (`detected_logical_cores`, `recommended_mt_threads`) to scale default `/MT` threads safely on older PCs, an `Auto (/MT:...)` button, and a high-thread warning banner.
- **Safety Legend & Caution Highlighting**: Added a color-coded Safety Legend (`DANGER` red, `CAUTION` orange, `SAFE` blue) in `Robocopy Options`, highlighted `/COPYALL`, `/SEC`, `/B`, `/ZB` as `CAUTION` options, and added a footer caution banner.
- **Fast Start Mode**: Optional single-pass execution toggle in the pinned action bar and generated PowerShell scripts to skip the initial `/L` scan pass on large NAS/SMB shares when immediate transfer start is preferred over ETA calculation.
- **Win32 Job Object Process Management**: Replaced external `taskkill.exe` cancellation with a native Win32 Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`) so `robocopy.exe` terminates cleanly on cancel or unexpected app exit.
- **Unicode & Multi-Locale Parsing**: Added `/UNICODE` output handling with UTF-8 / UTF-16LE / Windows OEM codepage fallback decoding (`decode_robocopy_bytes`) and positional 6-column summary parsing (`SummaryTableParser`) for non-English Windows installations.
- **Windows/PowerShell Quoting Hardening**: Added Windows CRT-safe argument quoting (`quote_windows_arg`), `/XD` trailing-slash normalization, and runtime `$Destination` normalization in `.ps1` scripts.
- **Unit Test Suite & CI Enforcement**: Added unit tests across `options`, `script`, `runner`, and `storage`, and added `cargo test --locked` to both CI and Release workflows.

### Changed
- Updated `README.md` with full-feature screenshots (`workspace-overview.png`, `options-and-safety.png`, `log-reader.png`) and a Technical Specifications & Resource Footprint table.
- Made the entire `Workflows and Templates` panel collapsible (`[-]` / `[+]`) with a colored summary badge (`N saved | 6 templates`) and color-coded Built-in Template cards.
- Pinned the Action Bar, `Fast Start` toggle, `Copy Cmd` button, and live preview drawer at the bottom of the configuration pane so controls stay visible without scrolling.
- Added a live destructive-flag warning banner with a one-click `Enable /L Dry Run` safety button and header mode indicator badges (`DRY RUN`, `DESTRUCTIVE`, `FAST START`).
- Improved the Workflows & Templates card layout (full-width workflow name input, compact 3-column built-in templates grid), added `Reset Defaults` to options, and added `Open .log` directly on finished task cards.

## [0.2.0-alpha.1] - 2026-12-01 (Early Alpha)

### Added
- Rebranded the project to CopyForge (`copyforge` crate, `CopyForge.exe` binary, `%APPDATA%\CopyForge` data folder) for open-source distribution without trademarked product names.
- Explicit OS window titlebar (`CopyForge`) and optional `COPYFORGE_THEME` environment variable (`dark` or `light`) for startup theme selection.
- MIT license (`LICENSE`), contribution guide (`CONTRIBUTING.md`), and documentation screenshots in `docs/screenshots/`.
- GitHub Actions CI workflow (`.github/workflows/ci.yml`) running `rustfmt`, `clippy`, and Windows release builds on push and pull requests.
- GitHub Actions automated release workflow (`.github/workflows/release.yml`) publishing `CopyForge-<tag>-windows-x64.exe`, `.zip`, and `SHA256SUMS.txt` on version tags (`v*`) or manual dispatch.
- Two-pass `robocopy.exe` visual runner with live progress, ETA, throughput (MB/s), and process cancellation.
- Saved workflow profiles (`profiles.json`), 6 built-in templates (`Safe Backup`, `NAS / Samba Sync`, `Dev Project Backup`, `Large Media / ISOs`, `Mirror Sync`, `Dry Run Preview`), and persistent run history archive (`history.json` + `.log` files).
- PowerShell `.ps1` two-pass `Write-Progress` script preview, export, clipboard copy, and external console runner.

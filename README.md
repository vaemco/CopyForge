# CopyForge

An independent, open-source Windows desktop GUI frontend for `robocopy.exe`, built with Rust, GPUI, and `gpui-kit`.

CopyForge provides a visual job builder with collapsible flag categories, hover tooltips for every option, reusable workflow profiles, curated templates with usage guidance, live in-app two-pass progress tracking, persistent run history with archived `.log` files, and PowerShell `.ps1` script export.

> **Early Alpha Notice**: CopyForge is currently in early alpha (`0.2.0-alpha.2`). Features, configuration schemas, and UI workflows are actively evolving. Always test new paths and options with `/L` (Dry Run) before running live transfers on critical data.

## Screenshots

### Workspace Overview (Folders, Favorites, Workflows & History)

![CopyForge Workspace Overview](docs/screenshots/workspace-overview.png)

### Safety Legend, Color-Coded Options & Destructive Guardrails

![CopyForge Options and Safety Legend](docs/screenshots/options-and-safety.png)

### In-App Log Reader (Line-by-Line Severity Highlighting)

![CopyForge In-App Log Reader](docs/screenshots/log-reader.png)

Both **Dark** and **Light** themes are built in and can be switched anytime from the header button (or started in Light mode via `COPYFORGE_THEME=light`).

## Technical Specifications & Resource Footprint

CopyForge is compiled as a native Windows desktop executable in Rust using GPU-accelerated GPUI (`gpui-kit`) with no Electron, WebView, Node.js, or JVM runtime overhead.

| Metric | Value / Details |
| :--- | :--- |
| **Language & UI Stack** | Rust (Edition 2024), GPUI (`gpui-kit`), native Windows APIs (`windows-sys`) |
| **Standalone Binary Size** | ~27.2 MB (`CopyForge.exe`, single portable executable with embedded icon) |
| **Idle RAM (Task Manager / Private Working Set)** | ~21-25 MB (measured 21.4 MB idle on Windows 11 x64) |
| **Idle RAM (Total Working Set incl. shared OS/GPU DLLs)** | ~73 MB |
| **Idle CPU Usage** | ~0% (background event ticker stops automatically when no tasks are active) |
| **Process Lifecycle Safety** | Native Win32 Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`) |
| **Data & Logs Storage** | `%APPDATA%\CopyForge` (overridable via `COPYFORGE_DATA_DIR` for portable setups) |

Note: Memory figures vary slightly depending on Windows version, DPI display scaling, GPU driver, and the number of loaded history records.

## Features

- **Smart Folder Pickers & Favorite Folders**: `Browse` opens the native Windows picker in the currently entered Source or Destination folder (or the nearest existing parent directory), with a one-click `Swap` button. Use `Pin` to save frequently used folders as Favorite Folders (`favorites.json`) with one-click `-> Src` / `-> Dst` assignment.
- **Collapsible Workflows & Built-in Templates**: Collapse or expand the entire Workflows and Templates panel, save recurring Source, Destination, Task Name, and option setups as named workflows, or apply 6 color-coded presets (`Safe Backup`, `NAS / Samba Sync`, `Dev Project Backup`, `Large Media / ISOs`, `Mirror Sync`, `Dry Run Preview`) with "When to use" guidance.
- **Safety Legend & Color-Coded Options**: Toggle 26 flags organized into `Copy Behavior`, `Links and Junctions`, `Attributes and Security`, `File Selection`, and `Network and I/O`, plus `Performance, Retries, and Exclusions` (`/MT`, `/R`, `/W`, `/XD`, `/XF`). A built-in Safety Legend highlights `DANGER` flags (red: `/MIR`, `/PURGE`, `/MOV`, `/MOVE`), `CAUTION` flags (orange: `/COPYALL`, `/SEC`, `/B`, `/ZB`), and `SAFE` options.
- **CPU-Aware `/MT` Thread Advisor**: Automatically detects the machine's logical CPU thread count (`available_parallelism`) to pick a balanced default `/MT` setting (preventing 16-thread overload on older 2-4 core PCs), includes a one-click `Auto (/MT:...)` button, and warns when `/MT` is unusually high for the detected CPU.
- **In-App Log Reader Popup**: Click `Logs (N)` in the top bar or `Log Reader` on any task/history card to open a master-detail popup listing all runs on the left and a line-by-line color-coded log viewer on the right (red = Error, orange = Warning, green = Success, blue = Section), with `All Lines`, `Errors & Warnings`, and `Errors Only` filters.
- **Two-Pass Live Progress Queue & Fast Start Mode**: By default, runs Pass 1 (`/L /NFL /UNICODE`) to scan planned file and byte totals, followed by Pass 2 (`/NC /FP /BYTES /UNICODE`) with a live progress bar, file and GiB counters, MB/s throughput, ETA, elapsed time, live log tail, and `Open .log`. Enable **Fast Start** to skip Pass 1 on huge NAS/SMB shares and start copying immediately with live counters.
- **Native Win32 Job Object Cancellation**: Attaches spawned `robocopy.exe` processes to a Windows Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`) for instant cancellation without external `taskkill.exe` calls and automatic cleanup if the app closes.
- **Unicode & Multi-Locale Output Support**: Uses `/UNICODE` with BOM/UTF-16LE/UTF-8/OEM decoding and positional 6-column Robocopy summary parsing so accented/CJK paths and non-English Windows locales work reliably.
- **Destructive Flag Guardrails**: Pinned bottom action bar highlights active destructive flags (`/MIR`, `/PURGE`, `/MOV`, `/MOVE`) with a warning banner, header mode pills (`DRY RUN`, `DESTRUCTIVE`, `FAST START`), and a one-click `Enable /L Dry Run` button.
- **Persistent Run History & Log Archive**: Automatically records every completed, failed, or cancelled run with a plain-English Robocopy exit code explanation, extracted error highlights, inline log viewer, `Open .log`, `Open Archive Folder`, and one-click `Load Config` restore.
- **PowerShell `.ps1` Generator**: Live preview of both the raw `robocopy.exe` command and a standalone two-pass PowerShell `Write-Progress` script, with `Save .ps1`, `Run in PowerShell`, and `Copy .ps1`.
- **Dark & Light Themes**: Switch themes at any time from the header button, or start in Light mode by setting `COPYFORGE_THEME=light`.

## Installation

### Option 1: Download Prebuilt Windows Executable (Recommended)

1. Open the repository's **Releases** page on GitHub.
2. Download `CopyForge-vX.Y.Z-windows-x64.exe` (standalone portable binary) or `CopyForge-vX.Y.Z-windows-x64.zip`, along with `SHA256SUMS.txt`.
3. Verify the file checksum in PowerShell before running:

```powershell
Get-FileHash .\CopyForge-vX.Y.Z-windows-x64.exe -Algorithm SHA256
```

Compare the output against `SHA256SUMS.txt`.

> **Windows SmartScreen Note**: Prebuilt binaries are compiled in GitHub Actions directly from this public source code and are not signed with a commercial Authenticode certificate. On first launch, Windows Defender SmartScreen may display an unrecognized app warning. After verifying the SHA-256 hash, select **More info** -> **Run anyway** if you choose to run the binary.

### Option 2: Build from Source

#### Prerequisites

- Windows 10 or Windows 11 (x64, includes `robocopy.exe` and `powershell.exe` or `pwsh.exe`)
- Rust toolchain (`rustc` and `cargo`, Edition 2024 compatible)
- Visual Studio Build Tools (MSVC C++ linker and Windows 10/11 SDK)

#### Run in Debug Mode

```powershell
cargo run
```

#### Build Standalone Release Executable

```powershell
cargo build --release --locked
New-Item -ItemType Directory -Force -Path dist | Out-Null
Copy-Item target\release\CopyForge.exe dist\CopyForge.exe -Force
```

The release executable uses `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` so no extra console window opens when launched, and embeds [assets/app.ico](assets/app.ico) plus Windows version metadata via [build.rs](build.rs).

## How to Use

1. **Set Task Name and Folders**: Enter a descriptive `Task Name`, then select or paste your `Source Folder` and `Destination Folder`.
2. **Pick a Template or Configure Flags**:
   - Click a card under **Built-in Templates** (for example `Safe Backup`, `NAS / Samba Sync`, or `Dev Project Backup`) to pre-populate tested options without overwriting your Source and Destination folders.
   - Optionally expand individual categories under **Robocopy Options** to customize flags, `/MT` thread count, `/R` retries, `/W` wait seconds, or `/XD` / `/XF` exclusions.
3. **Preview Safely with a Dry Run (Recommended First Step)**:
   - Select the **Dry Run Preview** template or enable `/L (Dry run)` under `Copy Behavior`, then click **Start Task**.
   - Review the live command or inspect the generated `.ps1` script using the `Command` and `PowerShell .ps1` toggle buttons.
4. **Run and Monitor**:
   - Click **Start Task** to run in the app. The right sidebar (`Tasks` tab) shows Pass 1 scanning, Pass 2 copying progress, speed in MB/s, ETA, and a `Cancel` button if you need to abort.
   - Or click **Save .ps1** / **Run in PowerShell** to export and run the job in an external PowerShell window.
5. **Save Recurring Workflows**:
   - Type a name next to **Save Workflow** to store your current folders and options for one-click `Load` or `Run` later.
6. **Review Run History**:
   - Switch to the **History** tab in the right sidebar to filter `All` vs `Failed Only`, inspect extracted error highlights, read the full `.log` inline, or click **Load Config** to restore an earlier run's settings.

## Persistent Data Location

Saved workflows, favorite folders, run history metadata (capped at 500 records), and archived `.log` files are stored locally under `%APPDATA%\CopyForge` by default (or inside `COPYFORGE_DATA_DIR` when that environment variable is set for portable usage):

- `%APPDATA%\CopyForge\profiles.json`
- `%APPDATA%\CopyForge\favorites.json`
- `%APPDATA%\CopyForge\history.json`
- `%APPDATA%\CopyForge\logs\*.log`

## Automated CI/CD and Releases

This repository includes two GitHub Actions workflows:

- **CI ([.github/workflows/ci.yml](.github/workflows/ci.yml))**: Runs on `push` to `main`, pull requests, and manual dispatch on `windows-latest`. Verifies formatting (`cargo fmt --all -- --check`), linting (`cargo clippy --all-targets -- -D warnings`), unit tests (`cargo test --locked`), and builds `target/release/CopyForge.exe`, uploading it as a workflow artifact.
- **Automated Releases ([.github/workflows/release.yml](.github/workflows/release.yml))**: Triggers on version tags matching `v*` (or manual `workflow_dispatch`). Verifies that the tag matches the version in `Cargo.toml`, marks pre-release tags containing `-alpha`, `-beta`, or `-rc` automatically as GitHub Pre-releases, runs formatting/clippy/unit test/release build checks, packages `CopyForge-<tag>-windows-x64.exe`, `CopyForge-<tag>-windows-x64.zip`, and `SHA256SUMS.txt`, and publishes a GitHub Release automatically.

To trigger a new release after updating `version` in `Cargo.toml` and `CHANGELOG.md`:

```powershell
git tag -s v0.2.0-alpha.2 -m "CopyForge v0.2.0-alpha.2 (Early Alpha)"
git push origin v0.2.0-alpha.2
```

## Project Structure

- `Cargo.toml` and `Cargo.lock`: Package manifest (`copyforge`) and locked dependency graph.
- `build.rs` and `assets/app.ico`: Embeds the Windows application icon (resource ID `1`) and executable metadata.
- `src/main.rs`: Application entry point, optional `COPYFORGE_THEME` override, window setup, and GPUI launch.
- `src/robocopy/options.rs`: Flag catalog, built-in templates, Robocopy exit code decoder, path normalization, exclusion token parser, and argument builder.
- `src/robocopy/storage.rs`: Persistent JSON storage for workflows (`profiles.json`), favorite folders (`favorites.json`), run history (`history.json`), `.log` archive paths, error highlight extraction, and log line severity classification.
- `src/robocopy/script.rs`: Two-pass PowerShell `.ps1` generator, file saver, and external PowerShell launcher.
- `src/robocopy/runner.rs`: Background two-pass or Fast Start `robocopy.exe` runner with Win32 Job Object management and locale-independent summary parsing.
- `src/robocopy/win_platform.rs`: Windows Job Object RAII wrapper (`WinJobObject`) and `decode_robocopy_bytes` (UTF-8, UTF-16LE, hybrid `/UNICODE`, and OEM fallback).
- `src/ui/app.rs`: Main split-pane GPUI view (`CopyForgeApp`), smart `rfd` folder/file pickers, favorite folders, workflow/history actions, and background event ticker.
- `src/ui/log_reader_modal.rs`: Full-window In-App Log Reader popup with left run picker, line-by-line severity coloring, and error/warning filters.
- `src/ui/workflows_panel.rs`: Saved workflows manager and collapsible built-in templates grid.
- `src/ui/options_panel.rs`: Collapsible option categories with hover tooltips and performance/exclusion fields.
- `src/ui/task_panel.rs`: Tabbed right sidebar switching between the live `Tasks` queue and `History` archive.
- `src/ui/history_panel.rs`: Run history viewer with `All` / `Failed Only` filter, error highlights, inline log viewer, and config restore.
- `.github/workflows/ci.yml` and `.github/workflows/release.yml`: Windows CI checks and automated GitHub Release pipeline.

## Disclaimers

### Independent UI & Trademark Notice

CopyForge is an independent, third-party graphical user interface (GUI) frontend and PowerShell script generator that invokes Windows `robocopy.exe`. **Robocopy** (Robust File Copy) and **Windows** are utilities and trademarks of Microsoft Corporation. CopyForge is not affiliated with, endorsed by, sponsored by, or officially connected with Microsoft Corporation in any way.

### Data Safety & No Warranty

File synchronization and mirroring operations can permanently overwrite or delete data. Flags such as `/MIR`, `/PURGE`, `/MOV`, and `/MOVE` are destructive if misconfigured. Always test new paths and options with `/L` (Dry Run) before running live transfers against important data. This software is provided "as is", without warranty of any kind, as detailed in the [LICENSE](LICENSE).

### AI-Assisted Development Disclosure

This project was created and prepared for open-source release with **AI-assisted development** tools under human direction, review, and verification.

## Contributing and License

Contributions are welcome; please read [CONTRIBUTING.md](CONTRIBUTING.md) and review [CHANGELOG.md](CHANGELOG.md). Licensed under the [MIT License](LICENSE).

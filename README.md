# CopyForge

An independent, open-source Windows desktop GUI frontend for `robocopy.exe`, built with Rust, GPUI, and `gpui-kit`.

CopyForge provides a visual job builder with collapsible flag categories, hover tooltips for every option, reusable workflow profiles, curated templates with usage guidance, live in-app two-pass progress tracking, persistent run history with archived `.log` files, and PowerShell `.ps1` script export.

> **Early Alpha Notice**: CopyForge is currently in early alpha (`0.2.0-alpha.1`). Features, configuration schemas, and UI workflows are actively evolving. Always test new paths and options with `/L` (Dry Run) before running live transfers on critical data.

## Screenshots

### Dark Theme

![CopyForge Dark Theme](docs/screenshots/main-dark.png)

### Light Theme

![CopyForge Light Theme](docs/screenshots/main-light.png)

## Features

- **Smart Folder Pickers**: `Browse` opens the native Windows picker in the currently entered Source or Destination folder (or the nearest existing parent directory), with a one-click `Swap` button.
- **Workflows and Built-in Templates**: Save recurring Source, Destination, Task Name, and option setups as named workflows, or apply 6 built-in presets (`Safe Backup`, `NAS / Samba Sync`, `Dev Project Backup`, `Large Media / ISOs`, `Mirror Sync`, `Dry Run Preview`) with "When to use" guidance.
- **Collapsible Flag Categories**: Toggle 26 flags organized into `Copy Behavior`, `Links and Junctions`, `Attributes and Security`, `File Selection`, and `Network and I/O`, plus `Performance, Retries, and Exclusions` (`/MT`, `/R`, `/W`, `/XD`, `/XF`). Every option includes hover tooltips, active flag summaries, and visual highlights for destructive flags.
- **Two-Pass Live Progress Queue**: Executes Pass 1 (`/L /NFL`) to scan planned file and byte totals, followed by Pass 2 (`/NC /FP /BYTES`) with a live progress bar, file and GiB counters, MB/s throughput, ETA, elapsed time, live log tail, and process tree cancellation (`taskkill.exe`).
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

Saved workflows, run history metadata (capped at 500 records), and archived `.log` files are stored locally under your Windows user profile:

- `%APPDATA%\CopyForge\profiles.json`
- `%APPDATA%\CopyForge\history.json`
- `%APPDATA%\CopyForge\logs\*.log`

## Automated CI/CD and Releases

This repository includes two GitHub Actions workflows:

- **CI ([.github/workflows/ci.yml](.github/workflows/ci.yml))**: Runs on `push` to `main`, pull requests, and manual dispatch on `windows-latest`. Verifies formatting (`cargo fmt --all -- --check`), linting (`cargo clippy --all-targets -- -D warnings`), and builds `target/release/CopyForge.exe`, uploading it as a workflow artifact.
- **Automated Releases ([.github/workflows/release.yml](.github/workflows/release.yml))**: Triggers on version tags matching `v*` (or manual `workflow_dispatch`). Verifies that the tag matches the version in `Cargo.toml`, marks pre-release tags containing `-alpha`, `-beta`, or `-rc` automatically as GitHub Pre-releases, runs formatting/clippy/release build checks, packages `CopyForge-<tag>-windows-x64.exe`, `CopyForge-<tag>-windows-x64.zip`, and `SHA256SUMS.txt`, and publishes a GitHub Release automatically.

To trigger a new release after updating `version` in `Cargo.toml` and `CHANGELOG.md`:

```powershell
git tag -s v0.2.0-alpha.1 -m "CopyForge v0.2.0-alpha.1 (Early Alpha)"
git push origin v0.2.0-alpha.1
```

## Project Structure

- `Cargo.toml` and `Cargo.lock`: Package manifest (`copyforge`) and locked dependency graph.
- `build.rs` and `assets/app.ico`: Embeds the Windows application icon (resource ID `1`) and executable metadata.
- `src/main.rs`: Application entry point, optional `COPYFORGE_THEME` override, window setup, and GPUI launch.
- `src/robocopy/options.rs`: Flag catalog, built-in templates, Robocopy exit code decoder, path normalization, exclusion token parser, and argument builder.
- `src/robocopy/storage.rs`: Persistent JSON storage for workflows (`profiles.json`), run history (`history.json`), `.log` archive paths, and error highlight extraction.
- `src/robocopy/script.rs`: Two-pass PowerShell `.ps1` generator, file saver, and external PowerShell launcher.
- `src/robocopy/runner.rs`: Background two-pass `robocopy.exe` runner streaming stdout and stderr into archive logs and live UI events.
- `src/ui/app.rs`: Main split-pane GPUI view (`CopyForgeApp`), smart `rfd` folder/file pickers, workflow/history actions, and background event ticker.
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

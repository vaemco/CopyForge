# Changelog

All notable changes to CopyForge will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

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

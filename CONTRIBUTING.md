# Contributing to CopyForge

Thank you for your interest in contributing to CopyForge.

## Prerequisites

- Windows 10 or Windows 11 (x64)
- Rust toolchain (`rustc` and `cargo`, Edition 2024 compatible) with `rustfmt` and `clippy`
- Visual Studio Build Tools with the MSVC C++ linker and Windows 10/11 SDK

## Local Development Workflow

1. Fork the repository and create a feature branch from `main`.
2. Run formatting and linting before committing:

```powershell
cargo fmt --all
cargo clippy --all-targets -- -D warnings
```

3. Build and run the application locally:

```powershell
cargo run
```

4. Verify the optimized Windows release executable builds cleanly:

```powershell
cargo build --release --locked
```

## Pull Request Guidelines

- Keep pull requests focused on a single bug fix, feature, or documentation improvement.
- Ensure `cargo fmt --all -- --check` and `cargo clippy --all-targets -- -D warnings` pass without warnings (these checks are enforced by GitHub Actions CI).
- Do not commit personal file paths, local build outputs (`target/`, `dist/`), or generated `.ps1`/`.log` artifacts.
- Do not use trademarked Microsoft product names in crate, binary, or branding identifiers. Descriptive references to `robocopy.exe` as the underlying Windows CLI tool are fine.

## AI-Assisted Development Notice

CopyForge was developed with AI-assisted software engineering tools under human direction, review, and verification. Contributors using AI coding assistants are welcome, provided all submitted changes are thoroughly reviewed, tested on Windows, and compliant with the MIT License.

use std::collections::BTreeSet;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// Logical grouping for Robocopy command-line flags in the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FlagCategory {
    CopyBehavior,
    LinksAndJunctions,
    AttributesAndSecurity,
    FileSelection,
    NetworkAndIo,
}

impl FlagCategory {
    /// Ordered list of all flag categories for rendering.
    pub const ALL: [FlagCategory; 5] = [
        FlagCategory::CopyBehavior,
        FlagCategory::LinksAndJunctions,
        FlagCategory::AttributesAndSecurity,
        FlagCategory::FileSelection,
        FlagCategory::NetworkAndIo,
    ];

    /// Human-readable section title for the category.
    pub fn label(&self) -> &'static str {
        match self {
            FlagCategory::CopyBehavior => "Copy Behavior",
            FlagCategory::LinksAndJunctions => "Links and Junctions",
            FlagCategory::AttributesAndSecurity => "Attributes and Security",
            FlagCategory::FileSelection => "File Selection",
            FlagCategory::NetworkAndIo => "Network and I/O",
        }
    }
}

/// Returns the number of logical CPU threads detected on this machine (minimum 1, fallback 4).
pub fn detected_logical_cores() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .max(1)
}

/// Computes a balanced Robocopy `/MT` thread count based on available logical CPU cores
/// so older dual/quad-core machines are not overloaded while multi-core systems stay fast.
pub fn recommended_mt_threads(logical_cores: usize) -> u16 {
    match logical_cores {
        0..=2 => 2,
        3..=4 => 4,
        5..=8 => 8,
        9..=16 => 12,
        _ => 16,
    }
}

/// Returns the default `/MT` thread count tailored to the current processor.
pub fn default_mt_threads() -> u16 {
    recommended_mt_threads(detected_logical_cores())
}

/// Static metadata describing a single Robocopy checkbox option.
#[derive(Debug, Clone, Copy)]
pub struct FlagSpec {
    pub id: &'static str,
    pub flag: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub category: FlagCategory,
    pub default_enabled: bool,
    pub destructive: bool,
    pub caution: bool,
}

/// Complete catalog of supported Robocopy options with hover descriptions.
pub const ALL_FLAGS: &[FlagSpec] = &[
    // Copy Behavior
    FlagSpec {
        id: "flag_e",
        flag: "/E",
        label: "/E (Include empty dirs)",
        description: "Copy subdirectories, including empty ones.",
        category: FlagCategory::CopyBehavior,
        default_enabled: true,
        destructive: false,
        caution: false,
    },
    FlagSpec {
        id: "flag_s",
        flag: "/S",
        label: "/S (Non-empty dirs only)",
        description: "Copy subdirectories, excluding empty ones.",
        category: FlagCategory::CopyBehavior,
        default_enabled: false,
        destructive: false,
        caution: false,
    },
    FlagSpec {
        id: "flag_mir",
        flag: "/MIR",
        label: "/MIR (Mirror tree)",
        description: "Mirror directory tree (equivalent to /E plus /PURGE). Warning: deletes files and folders in destination not present in source.",
        category: FlagCategory::CopyBehavior,
        default_enabled: false,
        destructive: true,
        caution: false,
    },
    FlagSpec {
        id: "flag_purge",
        flag: "/PURGE",
        label: "/PURGE (Delete extras)",
        description: "Delete destination files and folders that no longer exist in source.",
        category: FlagCategory::CopyBehavior,
        default_enabled: false,
        destructive: true,
        caution: false,
    },
    FlagSpec {
        id: "flag_mov",
        flag: "/MOV",
        label: "/MOV (Move files)",
        description: "Move files (delete from source after copying).",
        category: FlagCategory::CopyBehavior,
        default_enabled: false,
        destructive: true,
        caution: false,
    },
    FlagSpec {
        id: "flag_move",
        flag: "/MOVE",
        label: "/MOVE (Move files and dirs)",
        description: "Move files and directories (delete from source after copying).",
        category: FlagCategory::CopyBehavior,
        default_enabled: false,
        destructive: true,
        caution: false,
    },
    FlagSpec {
        id: "flag_l",
        flag: "/L",
        label: "/L (Dry run)",
        description: "Dry run (list only). Previews what would be copied or deleted without making any changes.",
        category: FlagCategory::CopyBehavior,
        default_enabled: false,
        destructive: false,
        caution: false,
    },
    // Links and Junctions
    FlagSpec {
        id: "flag_xj",
        flag: "/XJ",
        label: "/XJ (Exclude junctions)",
        description: "Exclude junction points for both files and directories to avoid loops.",
        category: FlagCategory::LinksAndJunctions,
        default_enabled: true,
        destructive: false,
        caution: false,
    },
    FlagSpec {
        id: "flag_xjd",
        flag: "/XJD",
        label: "/XJD (Exclude dir junctions)",
        description: "Exclude junction points for directories only.",
        category: FlagCategory::LinksAndJunctions,
        default_enabled: false,
        destructive: false,
        caution: false,
    },
    FlagSpec {
        id: "flag_xjf",
        flag: "/XJF",
        label: "/XJF (Exclude file junctions)",
        description: "Exclude junction points for files only.",
        category: FlagCategory::LinksAndJunctions,
        default_enabled: false,
        destructive: false,
        caution: false,
    },
    FlagSpec {
        id: "flag_sl",
        flag: "/SL",
        label: "/SL (Copy symlinks as links)",
        description: "Copy symbolic links as links rather than copying their target contents.",
        category: FlagCategory::LinksAndJunctions,
        default_enabled: true,
        destructive: false,
        caution: false,
    },
    // Attributes and Security
    FlagSpec {
        id: "flag_copyall",
        flag: "/COPYALL",
        label: "/COPYALL (All metadata & ACLs)",
        description: "Copy all file info: Data, Attributes, Timestamps, Security ACLs, Owner, and Auditing (/COPY:DATSOU). May overwrite destination ACLs and require Administrator privileges.",
        category: FlagCategory::AttributesAndSecurity,
        default_enabled: false,
        destructive: false,
        caution: true,
    },
    FlagSpec {
        id: "flag_sec",
        flag: "/SEC",
        label: "/SEC (NTFS security)",
        description: "Copy files with NTFS security permissions (/COPY:DATS). May overwrite destination permissions or fail on non-NTFS shares.",
        category: FlagCategory::AttributesAndSecurity,
        default_enabled: false,
        destructive: false,
        caution: true,
    },
    FlagSpec {
        id: "flag_dcopy_dat",
        flag: "/DCOPY:DAT",
        label: "/DCOPY:DAT (Dir timestamps)",
        description: "Preserve directory Data, Attributes, and Timestamps.",
        category: FlagCategory::AttributesAndSecurity,
        default_enabled: false,
        destructive: false,
        caution: false,
    },
    FlagSpec {
        id: "flag_fft",
        flag: "/FFT",
        label: "/FFT (FAT 2s granularity)",
        description: "Assume FAT 2-second file time granularity. Recommended for NAS, Samba, or FAT/exFAT targets.",
        category: FlagCategory::AttributesAndSecurity,
        default_enabled: false,
        destructive: false,
        caution: false,
    },
    FlagSpec {
        id: "flag_dst",
        flag: "/DST",
        label: "/DST (Compensate DST)",
        description: "Compensate for one-hour Daylight Saving Time differences.",
        category: FlagCategory::AttributesAndSecurity,
        default_enabled: false,
        destructive: false,
        caution: false,
    },
    // File Selection
    FlagSpec {
        id: "flag_xo",
        flag: "/XO",
        label: "/XO (Exclude older)",
        description: "Exclude older files (skip source files older than destination).",
        category: FlagCategory::FileSelection,
        default_enabled: false,
        destructive: false,
        caution: false,
    },
    FlagSpec {
        id: "flag_xn",
        flag: "/XN",
        label: "/XN (Exclude newer)",
        description: "Exclude newer files (skip source files newer than destination).",
        category: FlagCategory::FileSelection,
        default_enabled: false,
        destructive: false,
        caution: false,
    },
    FlagSpec {
        id: "flag_xc",
        flag: "/XC",
        label: "/XC (Exclude changed)",
        description: "Exclude changed files.",
        category: FlagCategory::FileSelection,
        default_enabled: false,
        destructive: false,
        caution: false,
    },
    FlagSpec {
        id: "flag_xl",
        flag: "/XL",
        label: "/XL (Exclude lonely)",
        description: "Exclude lonely files (only update files that already exist in destination).",
        category: FlagCategory::FileSelection,
        default_enabled: false,
        destructive: false,
        caution: false,
    },
    // Network and I/O
    FlagSpec {
        id: "flag_z",
        flag: "/Z",
        label: "/Z (Restartable mode)",
        description: "Restartable mode for resuming interrupted network transfers (slower on local disks).",
        category: FlagCategory::NetworkAndIo,
        default_enabled: false,
        destructive: false,
        caution: false,
    },
    FlagSpec {
        id: "flag_b",
        flag: "/B",
        label: "/B (Backup mode)",
        description: "Backup mode using Windows SeBackupPrivilege (requires Administrator rights; bypasses standard ACL checks).",
        category: FlagCategory::NetworkAndIo,
        default_enabled: false,
        destructive: false,
        caution: true,
    },
    FlagSpec {
        id: "flag_zb",
        flag: "/ZB",
        label: "/ZB (Restartable + Backup)",
        description: "Try restartable mode first, fall back to Backup mode (requires Administrator rights) if access is denied.",
        category: FlagCategory::NetworkAndIo,
        default_enabled: false,
        destructive: false,
        caution: true,
    },
    FlagSpec {
        id: "flag_j",
        flag: "/J",
        label: "/J (Unbuffered I/O)",
        description: "Unbuffered I/O, recommended for very large files.",
        category: FlagCategory::NetworkAndIo,
        default_enabled: false,
        destructive: false,
        caution: false,
    },
    FlagSpec {
        id: "flag_compress",
        flag: "/COMPRESS",
        label: "/COMPRESS (SMB compression)",
        description: "Request SMB network compression during transfer when supported.",
        category: FlagCategory::NetworkAndIo,
        default_enabled: false,
        destructive: false,
        caution: false,
    },
    FlagSpec {
        id: "flag_nooffload",
        flag: "/NOOFFLOAD",
        label: "/NOOFFLOAD (Disable offload)",
        description: "Copy without Windows Copy Offload mechanism.",
        category: FlagCategory::NetworkAndIo,
        default_enabled: false,
        destructive: false,
        caution: false,
    },
];

/// Static metadata describing a built-in Robocopy workflow template and when to use it.
#[derive(Debug, Clone, Copy)]
pub struct BuiltinTemplate {
    pub id: &'static str,
    pub name: &'static str,
    pub summary_flags: &'static str,
    pub when_to_use: &'static str,
    pub destructive: bool,
}

/// Curated presets covering common local, NAS, dev, media, mirror, and dry-run scenarios.
pub const BUILTIN_TEMPLATES: &[BuiltinTemplate] = &[
    BuiltinTemplate {
        id: "safe_backup",
        name: "Safe Backup",
        summary_flags: "/E /XJ /SL /MT:auto /R:2 /W:2",
        when_to_use: "Routine backups to another drive or external disk. Copies new and updated files without deleting anything in destination.",
        destructive: false,
    },
    BuiltinTemplate {
        id: "nas_samba",
        name: "NAS / Samba Sync",
        summary_flags: "/E /XJ /SL /FFT /Z /MT:auto /R:3 /W:3",
        when_to_use: "Backing up over LAN or Wi-Fi to a NAS, Unraid, TrueNAS, Synology, or Linux Samba share. Uses 2s FAT timestamp tolerance (/FFT) and resumable mode (/Z).",
        destructive: false,
    },
    BuiltinTemplate {
        id: "dev_project",
        name: "Dev Project Backup",
        summary_flags: "/E /XJ /SL /MT:auto /XD node_modules target .git ...",
        when_to_use: "Backing up code repositories while automatically skipping heavy build folders, virtualenvs, and caches.",
        destructive: false,
    },
    BuiltinTemplate {
        id: "large_media",
        name: "Large Media / ISOs",
        summary_flags: "/E /XJ /SL /J /MT:auto /R:3 /W:5",
        when_to_use: "Transferring multi-GB videos, archives, or disk images with unbuffered I/O (/J) so Windows RAM cache does not stall.",
        destructive: false,
    },
    BuiltinTemplate {
        id: "mirror_sync",
        name: "Mirror Sync",
        summary_flags: "/MIR /XJ /SL /MT:auto /R:2 /W:2",
        when_to_use: "Exact 1:1 folder replica. WARNING: Deletes files and folders in destination that no longer exist in source.",
        destructive: true,
    },
    BuiltinTemplate {
        id: "dry_run",
        name: "Dry Run Preview",
        summary_flags: "/E /XJ /SL /L /MT:auto /R:2 /W:2",
        when_to_use: "Testing paths, options, or exclusions safely. Scans and previews changes without writing or deleting any files.",
        destructive: false,
    },
];

/// Full user configuration for a Robocopy job and script export.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct RobocopyConfig {
    pub task_name: String,
    pub source: String,
    pub destination: String,
    pub enabled_flags: BTreeSet<String>,
    pub enable_mt: bool,
    pub mt_threads: u16,
    pub retries: u32,
    pub wait_seconds: u32,
    pub exclude_dirs: String,
    pub exclude_files: String,
    pub fast_start: bool,
}

impl Default for RobocopyConfig {
    fn default() -> Self {
        let mut enabled_flags = BTreeSet::new();
        for spec in ALL_FLAGS {
            if spec.default_enabled {
                enabled_flags.insert(spec.flag.to_string());
            }
        }
        Self {
            task_name: "Backup task".to_string(),
            source: String::new(),
            destination: String::new(),
            enabled_flags,
            enable_mt: true,
            mt_threads: default_mt_threads(),
            retries: 2,
            wait_seconds: 2,
            exclude_dirs: String::new(),
            exclude_files: String::new(),
            fast_start: false,
        }
    }
}

impl RobocopyConfig {
    /// Checks whether a given flag string (e.g. "/E") is currently enabled.
    pub fn is_flag_enabled(&self, flag: &str) -> bool {
        self.enabled_flags.contains(flag)
    }

    /// Returns enabled flags that can delete or move files (`/MIR`, `/PURGE`, `/MOV`, `/MOVE`).
    pub fn active_destructive_flags(&self) -> Vec<&'static str> {
        ALL_FLAGS
            .iter()
            .filter(|spec| spec.destructive && self.enabled_flags.contains(spec.flag))
            .map(|spec| spec.flag)
            .collect()
    }

    /// Returns enabled flags requiring extra caution (`/COPYALL`, `/SEC`, `/B`, `/ZB`).
    pub fn active_caution_flags(&self) -> Vec<&'static str> {
        ALL_FLAGS
            .iter()
            .filter(|spec| spec.caution && self.enabled_flags.contains(spec.flag))
            .map(|spec| spec.flag)
            .collect()
    }

    /// Returns true if `/L` (dry-run list-only) is currently enabled.
    pub fn is_dry_run(&self) -> bool {
        self.enabled_flags.contains("/L")
    }

    /// Resets flags, performance settings, exclusions, and Fast Start to defaults
    /// while preserving `task_name`, `source`, and `destination`.
    pub fn reset_defaults(&mut self) {
        let defaults = Self::default();
        self.enabled_flags = defaults.enabled_flags;
        self.enable_mt = defaults.enable_mt;
        self.mt_threads = defaults.mt_threads;
        self.retries = defaults.retries;
        self.wait_seconds = defaults.wait_seconds;
        self.exclude_dirs = defaults.exclude_dirs;
        self.exclude_files = defaults.exclude_files;
        self.fast_start = defaults.fast_start;
    }

    /// Toggles a flag by its spec ID while enforcing mutually exclusive Robocopy flags.
    pub fn toggle_flag(&mut self, id: &str, checked: bool) {
        let Some(spec) = ALL_FLAGS.iter().find(|item| item.id == id) else {
            return;
        };

        if checked {
            match spec.flag {
                "/E" => {
                    self.enabled_flags.remove("/S");
                }
                "/S" => {
                    self.enabled_flags.remove("/E");
                    self.enabled_flags.remove("/MIR");
                }
                "/MIR" => {
                    self.enabled_flags.remove("/S");
                }
                "/MOV" => {
                    self.enabled_flags.remove("/MOVE");
                }
                "/MOVE" => {
                    self.enabled_flags.remove("/MOV");
                }
                "/ZB" => {
                    self.enabled_flags.remove("/Z");
                    self.enabled_flags.remove("/B");
                }
                "/Z" | "/B" => {
                    self.enabled_flags.remove("/ZB");
                }
                _ => {}
            }
            self.enabled_flags.insert(spec.flag.to_string());
        } else {
            self.enabled_flags.remove(spec.flag);
        }
    }

    /// Applies a safe incremental backup preset (/E, /XJ, /SL, CPU-tuned /MT, /R:2, /W:2).
    pub fn apply_safe_backup(&mut self) {
        self.enabled_flags.clear();
        self.enabled_flags.insert("/E".to_string());
        self.enabled_flags.insert("/XJ".to_string());
        self.enabled_flags.insert("/SL".to_string());
        self.enable_mt = true;
        self.mt_threads = default_mt_threads();
        self.retries = 2;
        self.wait_seconds = 2;
    }

    /// Applies a mirror sync preset (/MIR, /XJ, /SL, CPU-tuned /MT, /R:2, /W:2).
    pub fn apply_mirror_sync(&mut self) {
        self.enabled_flags.clear();
        self.enabled_flags.insert("/MIR".to_string());
        self.enabled_flags.insert("/XJ".to_string());
        self.enabled_flags.insert("/SL".to_string());
        self.enable_mt = true;
        self.mt_threads = default_mt_threads();
        self.retries = 2;
        self.wait_seconds = 2;
    }

    /// Applies a non-destructive dry run preset (/E, /XJ, /SL, /L).
    pub fn apply_dry_run(&mut self) {
        self.enabled_flags.clear();
        self.enabled_flags.insert("/E".to_string());
        self.enabled_flags.insert("/XJ".to_string());
        self.enabled_flags.insert("/SL".to_string());
        self.enabled_flags.insert("/L".to_string());
        self.enable_mt = true;
        self.mt_threads = default_mt_threads();
        self.retries = 2;
        self.wait_seconds = 2;
    }

    /// Applies one of the built-in templates while preserving Source, Destination, and Task Name.
    pub fn apply_template(&mut self, template_id: &str) {
        match template_id {
            "safe_backup" => self.apply_safe_backup(),
            "nas_samba" => {
                self.enabled_flags.clear();
                self.enabled_flags.insert("/E".to_string());
                self.enabled_flags.insert("/XJ".to_string());
                self.enabled_flags.insert("/SL".to_string());
                self.enabled_flags.insert("/FFT".to_string());
                self.enabled_flags.insert("/Z".to_string());
                self.enable_mt = true;
                self.mt_threads = default_mt_threads().min(8);
                self.retries = 3;
                self.wait_seconds = 3;
            }
            "dev_project" => {
                self.apply_safe_backup();
                self.exclude_dirs =
                    "node_modules target .git dist build .venv __pycache__".to_string();
            }
            "large_media" => {
                self.enabled_flags.clear();
                self.enabled_flags.insert("/E".to_string());
                self.enabled_flags.insert("/XJ".to_string());
                self.enabled_flags.insert("/SL".to_string());
                self.enabled_flags.insert("/J".to_string());
                self.enable_mt = true;
                self.mt_threads = default_mt_threads().min(4);
                self.retries = 3;
                self.wait_seconds = 5;
            }
            "mirror_sync" => self.apply_mirror_sync(),
            "dry_run" => self.apply_dry_run(),
            _ => {}
        }
    }

    /// Normalizes a Windows directory path by trimming surrounding quotes/spaces and trailing slashes,
    /// while preserving drive roots such as `C:\`.
    pub fn normalize_windows_path(path: &str) -> String {
        let trimmed = path.trim().trim_matches('"').trim();
        if trimmed.is_empty() {
            return String::new();
        }

        // Preserve drive root like "C:\" or "C:/".
        let bytes = trimmed.as_bytes();
        if bytes.len() == 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && (bytes[2] == b'\\' || bytes[2] == b'/')
        {
            return format!("{}:\\", bytes[0] as char);
        }

        // Preserve bare drive like "C:" as "C:\".
        if bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            return format!("{}:\\", bytes[0] as char);
        }

        // Preserve UNC root like "\\server\share" while trimming any extra trailing slashes.
        let without_trailing = trimmed.trim_end_matches(['\\', '/']);
        if without_trailing.is_empty() {
            return trimmed.to_string();
        }
        without_trailing.to_string()
    }

    /// Returns the normalized source path.
    pub fn normalized_source(&self) -> String {
        Self::normalize_windows_path(&self.source)
    }

    /// Returns the normalized destination path.
    pub fn normalized_destination(&self) -> String {
        Self::normalize_windows_path(&self.destination)
    }

    /// Splits a space- or comma-separated exclusion field into clean tokens.
    pub fn parse_exclusion_tokens(raw: &str) -> Vec<String> {
        let mut tokens = Vec::new();
        let mut current = String::new();
        let mut in_quotes = false;

        for ch in raw.chars() {
            match ch {
                '"' => {
                    in_quotes = !in_quotes;
                }
                ',' | ' ' | '\t' | '\r' | '\n' if !in_quotes => {
                    let trimmed = current.trim();
                    if !trimmed.is_empty() {
                        tokens.push(trimmed.to_string());
                    }
                    current.clear();
                }
                _ => current.push(ch),
            }
        }

        let trimmed = current.trim();
        if !trimmed.is_empty() {
            tokens.push(trimmed.to_string());
        }
        tokens
    }

    /// Quotes a single argument according to Windows `CommandLineToArgvW` CRT rules.
    ///
    /// Arguments without whitespace or quotes are returned bare so drive roots like `C:\`
    /// do not become `"C:\"` (which Windows CRT parses as a trailing escaped quote).
    pub fn quote_windows_arg(arg: &str) -> String {
        if arg.is_empty() {
            return "\"\"".to_string();
        }
        let needs_quotes = arg.chars().any(|ch| ch.is_whitespace() || ch == '"');
        if !needs_quotes {
            return arg.to_string();
        }

        let mut out = String::with_capacity(arg.len() + 4);
        out.push('"');
        let mut pending_backslashes = 0usize;
        for ch in arg.chars() {
            if ch == '\\' {
                pending_backslashes += 1;
            } else if ch == '"' {
                for _ in 0..(pending_backslashes * 2 + 1) {
                    out.push('\\');
                }
                pending_backslashes = 0;
                out.push('"');
            } else {
                for _ in 0..pending_backslashes {
                    out.push('\\');
                }
                pending_backslashes = 0;
                out.push(ch);
            }
        }
        for _ in 0..(pending_backslashes * 2) {
            out.push('\\');
        }
        out.push('"');
        out
    }

    /// Builds the ordered Robocopy option arguments shared by both preview and execution.
    pub fn base_options(&self) -> Vec<String> {
        let mut opts = Vec::new();

        for spec in ALL_FLAGS {
            if self.enabled_flags.contains(spec.flag) {
                opts.push(spec.flag.to_string());
            }
        }

        if self.enable_mt {
            let threads = self.mt_threads.clamp(1, 128);
            opts.push(format!("/MT:{threads}"));
        }

        opts.push(format!("/R:{}", self.retries));
        opts.push(format!("/W:{}", self.wait_seconds));

        let xd_tokens: Vec<String> = Self::parse_exclusion_tokens(&self.exclude_dirs)
            .into_iter()
            .map(|tok| {
                if tok.ends_with('\\') || tok.ends_with('/') {
                    Self::normalize_windows_path(&tok)
                } else {
                    tok
                }
            })
            .filter(|tok| !tok.is_empty())
            .collect();
        if !xd_tokens.is_empty() {
            opts.push("/XD".to_string());
            opts.extend(xd_tokens);
        }

        let xf_tokens = Self::parse_exclusion_tokens(&self.exclude_files);
        if !xf_tokens.is_empty() {
            opts.push("/XF".to_string());
            opts.extend(xf_tokens);
        }

        // Required for structured progress parsing in both the app and generated PowerShell script.
        opts.push("/BYTES".to_string());
        opts.push("/NP".to_string());
        opts.push("/NDL".to_string());
        opts.push("/NJH".to_string());

        opts
    }

    /// Arguments for Pass 1 (dry-run scan to determine planned file and byte counts).
    pub fn pass1_args(&self) -> Vec<String> {
        let mut args = vec![self.normalized_source(), self.normalized_destination()];
        let base = self.base_options();
        let has_list_only = base.iter().any(|item| item == "/L");
        args.extend(base);
        if !has_list_only {
            args.push("/L".to_string());
        }
        args.push("/NFL".to_string());
        args.push("/UNICODE".to_string());
        args
    }

    /// Arguments for Pass 2 (actual execution with full file paths and byte sizes per file).
    pub fn pass2_args(&self) -> Vec<String> {
        let mut args = vec![self.normalized_source(), self.normalized_destination()];
        args.extend(self.base_options());
        args.push("/NC".to_string());
        args.push("/FP".to_string());
        args.push("/UNICODE".to_string());
        args
    }

    /// Single-line command preview shown in the UI.
    pub fn command_preview(&self) -> String {
        let src = self.normalized_source();
        let dst = self.normalized_destination();
        let src_display = if src.is_empty() { "<source>" } else { &src };
        let dst_display = if dst.is_empty() {
            "<destination>"
        } else {
            &dst
        };

        let mut parts = vec![
            "robocopy.exe".to_string(),
            Self::quote_windows_arg(src_display),
            Self::quote_windows_arg(dst_display),
        ];

        for opt in self.base_options() {
            parts.push(Self::quote_windows_arg(&opt));
        }

        parts.join(" ")
    }

    /// Validates that source and destination are set and the source directory exists.
    pub fn validate(&self) -> Result<(), String> {
        let src = self.normalized_source();
        let dst = self.normalized_destination();

        if src.is_empty() {
            return Err("Source folder cannot be empty.".to_string());
        }
        if dst.is_empty() {
            return Err("Destination folder cannot be empty.".to_string());
        }

        let src_path = Path::new(&src);
        if !src_path.exists() {
            return Err(format!("Source folder does not exist: {src}"));
        }
        if !src_path.is_dir() {
            return Err(format!("Source path is not a directory: {src}"));
        }

        Ok(())
    }
}

/// Translates Robocopy's bitmask exit code into a plain-English explanation.
pub fn robocopy_exit_code_description(code: i32) -> String {
    if code < 0 {
        return format!("Exit code {code}: Unknown termination status.");
    }
    if code == 0 {
        return "Exit code 0: No files were copied (source and destination already in sync)."
            .to_string();
    }

    let mut notes = Vec::new();
    if code & 1 != 0 {
        notes.push("files copied");
    }
    if code & 2 != 0 {
        notes.push("extra files/dirs detected in destination");
    }
    if code & 4 != 0 {
        notes.push("mismatched files/dirs detected");
    }
    if code & 8 != 0 {
        notes.push("some files or directories could not be copied (retry limit exceeded)");
    }
    if code & 16 != 0 {
        notes.push("fatal error (usage error, invalid path, or insufficient permissions)");
    }

    if notes.is_empty() {
        format!("Exit code {code}")
    } else if code >= 8 {
        format!("Exit code {code} (Failure): {}", notes.join("; "))
    } else {
        format!("Exit code {code} (Success): {}", notes.join("; "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flag_mutual_exclusions_are_enforced() {
        let mut cfg = RobocopyConfig::default();
        assert!(cfg.is_flag_enabled("/E"));

        cfg.toggle_flag("flag_s", true);
        assert!(cfg.is_flag_enabled("/S"));
        assert!(!cfg.is_flag_enabled("/E"));

        cfg.toggle_flag("flag_mir", true);
        assert!(cfg.is_flag_enabled("/MIR"));
        assert!(!cfg.is_flag_enabled("/S"));
        assert_eq!(cfg.active_destructive_flags(), vec!["/MIR"]);

        cfg.toggle_flag("flag_mov", true);
        cfg.toggle_flag("flag_move", true);
        assert!(cfg.is_flag_enabled("/MOVE"));
        assert!(!cfg.is_flag_enabled("/MOV"));

        cfg.toggle_flag("flag_z", true);
        cfg.toggle_flag("flag_zb", true);
        assert!(cfg.is_flag_enabled("/ZB"));
        assert!(!cfg.is_flag_enabled("/Z"));
    }

    #[test]
    fn windows_path_normalization_handles_trailing_slashes_and_drive_roots() {
        assert_eq!(RobocopyConfig::normalize_windows_path(r#" "C:\" "#), r"C:\");
        assert_eq!(RobocopyConfig::normalize_windows_path("c:"), "c:\\");
        assert_eq!(
            RobocopyConfig::normalize_windows_path(r"D:\My Folder\Sub\"),
            r"D:\My Folder\Sub"
        );
        assert_eq!(
            RobocopyConfig::normalize_windows_path(r"\\nas\share\backups\"),
            r"\\nas\share\backups"
        );
    }

    #[test]
    fn quote_windows_arg_prevents_trailing_backslash_escape_bug() {
        assert_eq!(RobocopyConfig::quote_windows_arg(r"C:\"), r"C:\");
        assert_eq!(
            RobocopyConfig::quote_windows_arg(r"D:\Folder With Spaces"),
            r#""D:\Folder With Spaces""#
        );
        assert_eq!(
            RobocopyConfig::quote_windows_arg(r"D:\Trailing Slash\"),
            r#""D:\Trailing Slash\\""#
        );
    }

    #[test]
    fn exclusion_tokens_and_command_preview_work() {
        let tokens = RobocopyConfig::parse_exclusion_tokens(r#"node_modules, "My Cache\" target"#);
        assert_eq!(tokens, vec!["node_modules", r"My Cache\", "target"]);

        let mut cfg = RobocopyConfig {
            source: r"C:\Projects\My App\".to_string(),
            destination: r"D:\Backups\My App\".to_string(),
            exclude_dirs: r#"node_modules "Build Output\""#.to_string(),
            ..Default::default()
        };
        let preview = cfg.command_preview();
        assert!(preview.contains(r#""C:\Projects\My App""#));
        assert!(preview.contains(r#""D:\Backups\My App""#));
        assert!(preview.contains(r#""Build Output""#));

        cfg.toggle_flag("flag_l", true);
        assert!(cfg.is_dry_run());
        cfg.reset_defaults();
        assert!(!cfg.is_dry_run());
        assert!(!cfg.fast_start);
        assert_eq!(cfg.source, r"C:\Projects\My App\");
    }

    #[test]
    fn exit_code_descriptions_cover_success_and_failure_bits() {
        assert!(robocopy_exit_code_description(0).contains("No files were copied"));
        assert!(robocopy_exit_code_description(3).contains("Success"));
        assert!(robocopy_exit_code_description(8).contains("Failure"));
        assert!(robocopy_exit_code_description(16).contains("fatal error"));
    }
}

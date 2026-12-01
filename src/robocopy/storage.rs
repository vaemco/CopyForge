use std::path::{Path, PathBuf};

use chrono::Local;
use serde::{Deserialize, Serialize};

use super::options::RobocopyConfig;

const MAX_HISTORY_RECORDS: usize = 500;
const MAX_ERROR_HIGHLIGHTS: usize = 40;

/// Persistent user-pinned folder location for quick Source/Destination reuse.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FavoriteFolder {
    pub id: String,
    pub label: String,
    pub path: String,
}

/// Reusable user-saved workflow preset (folders, task name, and all Robocopy options).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedProfile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub notes: String,
    pub config: RobocopyConfig,
    pub updated_at: String,
}

/// Final outcome of an archived Robocopy run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunStatus {
    Completed,
    Failed,
    Cancelled,
}

/// Persistent metadata for a single completed, failed, or cancelled Robocopy run.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunRecord {
    pub id: String,
    pub started_at: String,
    pub finished_at: String,
    pub duration_secs: u64,
    pub config: RobocopyConfig,
    pub command_line: String,
    pub status: RunStatus,
    pub exit_code: Option<i32>,
    pub exit_summary: String,
    pub planned_files: u64,
    pub planned_bytes: u64,
    pub files_copied: u64,
    pub bytes_copied: u64,
    #[serde(default)]
    pub error_lines: Vec<String>,
    pub log_file: PathBuf,
}

/// Returns the root application data folder, honoring `COPYFORGE_DATA_DIR` when set
/// and otherwise defaulting to `%APPDATA%\CopyForge`.
pub fn data_root_dir() -> PathBuf {
    if let Ok(override_dir) = std::env::var("COPYFORGE_DATA_DIR") {
        let trimmed = override_dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("CopyForge")
}

/// Returns the folder storing archived per-run `.log` files.
pub fn logs_dir() -> PathBuf {
    data_root_dir().join("logs")
}

fn profiles_path() -> PathBuf {
    data_root_dir().join("profiles.json")
}

fn history_path() -> PathBuf {
    data_root_dir().join("history.json")
}

fn favorites_path() -> PathBuf {
    data_root_dir().join("favorites.json")
}

/// Loads pinned favorite folders from `favorites.json`.
pub fn load_favorites() -> Vec<FavoriteFolder> {
    let path = favorites_path();
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

/// Writes pinned favorite folders to `favorites.json`.
pub fn save_favorites(favorites: &[FavoriteFolder]) -> Result<(), String> {
    let path = favorites_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|err| format!("Failed to create favorites directory: {err}"))?;
    }
    let json = serde_json::to_string_pretty(favorites)
        .map_err(|err| format!("Failed to serialize favorites: {err}"))?;
    std::fs::write(&path, json).map_err(|err| format!("Failed to write {}: {err}", path.display()))
}

/// Adds or updates a favorite folder by normalized path (case-insensitive) and returns its label.
pub fn upsert_favorite(
    favorites: &mut Vec<FavoriteFolder>,
    label: Option<String>,
    raw_path: &str,
) -> Result<String, String> {
    let normalized = RobocopyConfig::normalize_windows_path(raw_path);
    if normalized.is_empty() {
        return Err("Folder path cannot be empty.".to_string());
    }

    let derived_label = label
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            Path::new(&normalized)
                .file_name()
                .and_then(|n| n.to_str())
                .filter(|n| !n.is_empty())
                .map(|n| n.to_string())
                .unwrap_or_else(|| normalized.clone())
        });

    if let Some(existing) = favorites
        .iter_mut()
        .find(|fav| fav.path.eq_ignore_ascii_case(&normalized))
    {
        existing.label = derived_label.clone();
        existing.path = normalized;
    } else {
        let id = format!(
            "fav_{}_{}",
            Local::now().format("%Y%m%d_%H%M%S"),
            favorites.len() + 1
        );
        favorites.insert(
            0,
            FavoriteFolder {
                id,
                label: derived_label.clone(),
                path: normalized,
            },
        );
    }

    save_favorites(favorites)?;
    Ok(derived_label)
}

/// Deletes a pinned favorite folder by ID and persists the updated list.
pub fn delete_favorite(favorites: &mut Vec<FavoriteFolder>, id: &str) -> Result<(), String> {
    favorites.retain(|fav| fav.id != id);
    save_favorites(favorites)
}

/// Generates a unique timestamped run ID and corresponding `.log` file path.
pub fn new_run_id_and_log_path(task_id: u64) -> (String, PathBuf) {
    let stamp = Local::now().format("%Y%m%d_%H%M%S");
    let run_id = format!("run_{stamp}_{task_id}");
    let path = logs_dir().join(format!("{run_id}.log"));
    (run_id, path)
}

/// Loads saved workflow profiles from `profiles.json`. Returns empty list if none exist yet.
pub fn load_profiles() -> Vec<SavedProfile> {
    let path = profiles_path();
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

/// Writes the saved workflow profiles list to `profiles.json`.
pub fn save_profiles(profiles: &[SavedProfile]) -> Result<(), String> {
    let path = profiles_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|err| format!("Failed to create profile directory: {err}"))?;
    }
    let json = serde_json::to_string_pretty(profiles)
        .map_err(|err| format!("Failed to serialize profiles: {err}"))?;
    std::fs::write(&path, json).map_err(|err| format!("Failed to write {}: {err}", path.display()))
}

/// Upserts a saved workflow profile by case-insensitive name and returns the updated list.
pub fn upsert_profile(
    profiles: &mut Vec<SavedProfile>,
    name: String,
    config: RobocopyConfig,
) -> Result<(), String> {
    let trimmed = name.trim().to_string();
    if trimmed.is_empty() {
        return Err("Workflow name cannot be empty.".to_string());
    }

    let now = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    if let Some(existing) = profiles
        .iter_mut()
        .find(|p| p.name.eq_ignore_ascii_case(&trimmed))
    {
        existing.name = trimmed;
        existing.config = config;
        existing.updated_at = now;
    } else {
        let id = format!(
            "wf_{}_{}",
            Local::now().format("%Y%m%d_%H%M%S"),
            profiles.len() + 1
        );
        profiles.insert(
            0,
            SavedProfile {
                id,
                name: trimmed,
                notes: String::new(),
                config,
                updated_at: now,
            },
        );
    }

    save_profiles(profiles)
}

/// Deletes a saved workflow profile by ID and persists the remaining profiles.
pub fn delete_profile(profiles: &mut Vec<SavedProfile>, id: &str) -> Result<(), String> {
    profiles.retain(|p| p.id != id);
    save_profiles(profiles)
}

/// Loads archived run records from `history.json`.
pub fn load_history() -> Vec<RunRecord> {
    let path = history_path();
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

/// Writes archived run records to `history.json`.
pub fn save_history(records: &[RunRecord]) -> Result<(), String> {
    let path = history_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|err| format!("Failed to create history directory: {err}"))?;
    }
    let json = serde_json::to_string_pretty(records)
        .map_err(|err| format!("Failed to serialize run history: {err}"))?;
    std::fs::write(&path, json).map_err(|err| format!("Failed to write {}: {err}", path.display()))
}

/// Prepends a completed run record to `history.json` (capped at 500 entries) and returns all records.
pub fn record_completed_run(record: RunRecord) -> Result<Vec<RunRecord>, String> {
    let mut records = load_history();
    records.insert(0, record);
    if records.len() > MAX_HISTORY_RECORDS {
        records.truncate(MAX_HISTORY_RECORDS);
    }
    save_history(&records)?;
    Ok(records)
}

/// Deletes a history entry by ID (and removes its `.log` file if present) and returns updated list.
pub fn delete_history_entry(id: &str) -> Result<Vec<RunRecord>, String> {
    let mut records = load_history();
    if let Some(pos) = records.iter().position(|r| r.id == id) {
        let removed = records.remove(pos);
        if removed.log_file.exists() {
            let _ = std::fs::remove_file(&removed.log_file);
        }
    }
    save_history(&records)?;
    Ok(records)
}

/// Reads an archived `.log` file from disk.
pub fn read_log_file(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path)
        .map_err(|err| format!("Could not read log file {}: {err}", path.display()))
}

/// Scans archived Robocopy log text for error/warning/retry lines so failures are easy to diagnose.
pub fn extract_error_highlights(log_text: &str) -> Vec<String> {
    let mut highlights = Vec::new();

    for line in log_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();

        // Skip Robocopy's standard summary header row that contains the column label "FAILED".
        if lower.contains("total")
            && lower.contains("copied")
            && lower.contains("skipped")
            && lower.contains("extras")
        {
            continue;
        }

        // Skip our own header/footer metadata lines unless they indicate failure.
        if trimmed.starts_with("Command:")
            || trimmed.starts_with("Source:")
            || trimmed.starts_with("Destination:")
        {
            continue;
        }

        let is_error = lower.contains("error ")
            || lower.contains("access is denied")
            || lower.contains("the system cannot")
            || lower.contains("network path was not found")
            || lower.contains("invalid parameter")
            || lower.contains("retrying")
            || lower.contains("failed")
            || lower.starts_with("[stderr]")
            || lower.starts_with("fatal:");

        if is_error {
            highlights.push(trimmed.to_string());
            if highlights.len() >= MAX_ERROR_HIGHLIGHTS {
                break;
            }
        }
    }

    highlights
}

/// Semantic severity level for a line inside a CopyForge/Robocopy `.log` file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogSeverity {
    Error,
    Warning,
    Success,
    Section,
    Info,
}

/// Classifies a single log line for color-coded rendering and filtering in the Log Reader.
pub fn classify_log_line(line: &str) -> LogSeverity {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return LogSeverity::Info;
    }
    let lower = trimmed.to_ascii_lowercase();

    // Skip Robocopy's standard column header row that contains the literal word "FAILED".
    if lower.contains("total")
        && lower.contains("copied")
        && lower.contains("skipped")
        && lower.contains("extras")
    {
        return LogSeverity::Section;
    }

    if lower.starts_with("[stderr]")
        || lower.starts_with("fatal:")
        || lower.starts_with("status: failed")
        || lower.starts_with("error:")
        || lower.contains("error ")
        || lower.contains("access is denied")
        || lower.contains("the system cannot")
        || lower.contains("network path was not found")
        || lower.contains("invalid parameter")
        || (lower.contains("failed") && !lower.starts_with("command:"))
    {
        return LogSeverity::Error;
    }

    if lower.contains("retrying")
        || lower.contains("waiting ")
        || lower.contains("warning")
        || lower.contains("cancelled")
        || lower.contains("mismatch")
        || lower.contains("*extra ")
        || lower.contains("extra dir")
        || lower.contains("extra file")
        || lower.contains("skipped")
    {
        return LogSeverity::Warning;
    }

    if lower.starts_with("status: completed")
        || lower.contains("exit code 0")
        || lower.contains("(success)")
    {
        return LogSeverity::Success;
    }

    if trimmed.starts_with("====")
        || trimmed.starts_with("----")
        || lower.starts_with("pass 1:")
        || lower.starts_with("pass 2:")
        || lower.starts_with("fast start")
        || lower.starts_with("executing copy")
        || lower.starts_with("task:")
        || lower.starts_with("started:")
        || lower.starts_with("finished:")
        || lower.starts_with("source:")
        || lower.starts_with("destination:")
        || lower.starts_with("mode:")
        || lower.starts_with("command:")
        || lower.starts_with("files copied:")
        || lower.starts_with("files :")
        || lower.starts_with("bytes :")
        || lower.starts_with("dirs :")
    {
        return LogSeverity::Section;
    }

    LogSeverity::Info
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_error_highlights_skips_summary_header_and_captures_real_errors() {
        let sample = "\
Source: C:\\Data\\Src
Destination: D:\\Data\\Dst
Command: robocopy.exe C:\\Data\\Src D:\\Data\\Dst /E
               Total    Copied   Skipped  Mismatch    FAILED    Extras
   Files :         2         1         0         0         1         0
2026/12/01 11:00:00 ERROR 5 (0x00000005) Copying File C:\\Data\\Src\\locked.bin
Access is denied.
[STDERR] unexpected failure
FATAL: Robocopy scan failed
";
        let highlights = extract_error_highlights(sample);
        assert_eq!(highlights.len(), 4);
        assert!(highlights[0].contains("ERROR 5"));
        assert_eq!(highlights[1], "Access is denied.");
        assert_eq!(highlights[2], "[STDERR] unexpected failure");
        assert_eq!(highlights[3], "FATAL: Robocopy scan failed");
    }
}

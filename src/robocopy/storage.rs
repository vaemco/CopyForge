use std::path::{Path, PathBuf};

use chrono::Local;
use serde::{Deserialize, Serialize};

use super::options::RobocopyConfig;

const MAX_HISTORY_RECORDS: usize = 500;
const MAX_ERROR_HIGHLIGHTS: usize = 40;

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

/// Returns the root application data folder under `%APPDATA%\CopyForge`.
pub fn data_root_dir() -> PathBuf {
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

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use super::options::RobocopyConfig;

const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;

/// Escapes single quotes for PowerShell single-quoted string literals.
fn ps_single_quote(value: &str) -> String {
    value.replace('\'', "''")
}

/// Generates a complete PowerShell script with `Write-Progress`, optional Pass 1 scan,
/// safe path normalization, and Unicode output handling.
pub fn generate_powershell_script(config: &RobocopyConfig) -> String {
    let src = config.normalized_source();
    let dst = config.normalized_destination();
    let src_literal = ps_single_quote(if src.is_empty() {
        "C:\\SourceFolder"
    } else {
        &src
    });
    let dst_literal = ps_single_quote(if dst.is_empty() {
        "C:\\DestinationFolder"
    } else {
        &dst
    });

    let task_name = config.task_name.trim();
    let activity_literal = ps_single_quote(if task_name.is_empty() {
        "CopyForge Backup"
    } else {
        task_name
    });

    let options_array = config
        .base_options()
        .into_iter()
        .map(|opt| format!("'{}'", ps_single_quote(&opt)))
        .collect::<Vec<_>>()
        .join(", ");

    let scan_and_totals_block = if config.fast_start {
        r#"    Write-Host 'Fast Start enabled: skipping Pass 1 scan (live counters only, no ETA).'
    $plannedFiles = 0L
    $plannedBytes = 0L
    Write-Progress -Activity $activity -Status 'Starting the copy (Fast Start)'"#
    } else {
        r#"    Write-Host 'Checking which files are still needed. This can take a few minutes.'
    Write-Progress -Activity $activity -Status 'Scanning source and destination'
    $scanArgs = @($options)
    if ($scanArgs -notcontains '/L') {
        $scanArgs += '/L'
    }
    $scanArgs += @('/NFL', '/UNICODE')

    $preview = & robocopy.exe $sourceArg $destArg @scanArgs
    $previewExitCode = $LASTEXITCODE
    if ($previewExitCode -ge 8) {
        $preview | Out-Host
        throw "Robocopy could not scan the backup (exit code $previewExitCode)."
    }

    # Parse 6-column Robocopy summary rows positionally (Dirs, Files, Bytes) for locale resilience.
    $summaryRows = @(
        $preview | ForEach-Object {
            $cleanLine = ($_ -replace "^[\uFEFF\uFFFD]+", "")
            if ($cleanLine -match '^\s*.+?\s*:\s+(\d+)\s+(\d+)\s+(\d+)\s+(\d+)\s+(\d+)\s+(\d+)\s*$') {
                [long]$Matches[2]
            }
        }
    )

    if ($summaryRows.Count -ge 3) {
        $plannedFiles = $summaryRows[1]
        $plannedBytes = $summaryRows[2]
    } else {
        $fileRow = $preview | Select-String -Pattern '^\s*Files\s*:\s+\d+\s+(\d+)\s' | Select-Object -First 1
        $byteRow = $preview | Select-String -Pattern '^\s*Bytes\s*:\s+\d+\s+(\d+)\s' | Select-Object -First 1
        if (-not $fileRow -or -not $byteRow) {
            $preview | Out-Host
            throw 'Could not read the file and byte counts in the Robocopy summary.'
        }
        $plannedFiles = [long]$fileRow.Matches[0].Groups[1].Value
        $plannedBytes = [long]$byteRow.Matches[0].Groups[1].Value
    }

    Write-Host ('Still to copy: {0:N0} files, {1:N2} GiB.' -f $plannedFiles, ($plannedBytes / 1GB))
    Write-Progress -Activity $activity -Status 'Starting the copy' -PercentComplete 0"#
    };

    let progress_update_block = if config.fast_start {
        r#"                $status = '{0:N0} files | {1:N2} GiB | {2:N0}s elapsed' -f `
                    $filesCopied, ($bytesCopied / 1GB), $elapsed
                Write-Progress -Activity $activity -Status $status"#
    } else {
        r#"                $fraction = 0.0
                if ($plannedBytes -gt 0) {
                    $fraction = [Math]::Min(1.0, $bytesCopied / [double]$plannedBytes)
                } elseif ($plannedFiles -gt 0) {
                    $fraction = [Math]::Min(1.0, $filesCopied / [double]$plannedFiles)
                }

                $status = '{0:N0} / {1:N0} files | {2:N2} / {3:N2} GiB' -f `
                    $filesCopied, $plannedFiles, ($bytesCopied / 1GB), ($plannedBytes / 1GB)
                $remaining = -1
                if ($elapsed -ge 5 -and $fraction -gt 0 -and $fraction -lt 1) {
                    $estimatedSeconds = [Math]::Ceiling($elapsed * (1 - $fraction) / $fraction)
                    $remaining = [int][Math]::Min([double][int]::MaxValue, $estimatedSeconds)
                }

                # Keep the bar below 100% until Robocopy has returned its final status.
                $percent = [int][Math]::Min(99, [Math]::Floor($fraction * 100))
                Write-Progress -Activity $activity -Status $status -PercentComplete $percent -SecondsRemaining $remaining"#
    };

    format!(
        r#"[CmdletBinding()]
param(
    [string]$Source = '{src_literal}',
    [string]$Destination = '{dst_literal}'
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)

function Normalize-RobocopyDir([string]$PathValue) {{
    $trimmed = $PathValue.Trim().Trim('"').Trim()
    if ($trimmed -match '^([A-Za-z]):[\\/]?$') {{
        return ($Matches[1] + ':\')
    }}
    return $trimmed.TrimEnd('\', '/')
}}

$activity = '{activity_literal}'
$sourcePath = (Get-Item -LiteralPath $Source).FullName
$sourceArg = Normalize-RobocopyDir $sourcePath
$destArg = Normalize-RobocopyDir $Destination
$sourcePrefix = $sourceArg.TrimEnd('\') + '\'
$options = @({options_array})

Write-Host "Source:      $sourceArg"
Write-Host "Destination: $destArg"

try {{
{scan_and_totals_block}

    $filesCopied = 0L
    $bytesCopied = 0L
    $lastUpdate = -1.0
    $timer = [Diagnostics.Stopwatch]::StartNew()

    & robocopy.exe $sourceArg $destArg @options /NC /FP /UNICODE | ForEach-Object {{
        $line = ($_ -replace "^[\uFEFF\uFFFD]+", "")
        # With /NC /FP /BYTES, each file line contains its byte count and absolute path.
        if ($line -match '^\s*(\d+)\s+(.+)$' -and $Matches[2].StartsWith($sourcePrefix, [StringComparison]::OrdinalIgnoreCase)) {{
            $filesCopied++
            $bytesCopied += [long]$Matches[1]
            $elapsed = $timer.Elapsed.TotalSeconds
            if ($elapsed -ge $lastUpdate + 1) {{
{progress_update_block}
                $lastUpdate = $elapsed
            }}
        }} else {{
            Write-Host $line
        }}
    }}

    $copyExitCode = $LASTEXITCODE
    if ($copyExitCode -ge 8) {{
        throw "Robocopy reported a copy failure (exit code $copyExitCode). Check the errors and summary above."
    }}

    Write-Host "Robocopy finished with exit code $copyExitCode. Review the summary above."
}} finally {{
    Write-Progress -Activity $activity -Completed
}}
"#
    )
}

/// Saves a generated PowerShell script to disk as UTF-8, creating parent directories if needed.
pub fn save_script(path: &Path, content: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, content)
}

/// Sanitizes a task name into a safe file stem for generated scripts.
fn sanitize_file_stem(name: &str) -> String {
    let mut stem = String::with_capacity(name.len());
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            stem.push(ch.to_ascii_lowercase());
        } else if (ch.is_whitespace() || ch == '.') && !stem.ends_with('_') {
            stem.push('_');
        }
    }
    let trimmed = stem.trim_matches('_');
    if trimmed.is_empty() {
        "copyforge_task".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Saves the generated script under `generated_scripts/` and opens it in a new PowerShell console.
pub fn launch_in_powershell(config: &RobocopyConfig) -> Result<PathBuf, String> {
    let cwd = std::env::current_dir()
        .map_err(|err| format!("Failed to resolve current directory: {err}"))?;
    let scripts_dir = cwd.join("generated_scripts");
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let stem = sanitize_file_stem(&config.task_name);
    let script_path = scripts_dir.join(format!("{stem}_{ts}.ps1"));

    let content = generate_powershell_script(config);
    save_script(&script_path, &content)
        .map_err(|err| format!("Failed to save script to {}: {err}", script_path.display()))?;

    #[cfg(target_os = "windows")]
    use std::os::windows::process::CommandExt;

    let script_arg = script_path.to_string_lossy().to_string();
    let pwsh_available = Command::new("pwsh.exe")
        .arg("-NoProfile")
        .arg("-Command")
        .arg("exit 0")
        .output()
        .is_ok();

    let shell_exe = if pwsh_available {
        "pwsh.exe"
    } else {
        "powershell.exe"
    };

    let mut cmd = Command::new(shell_exe);
    cmd.args([
        "-NoExit",
        "-ExecutionPolicy",
        "Bypass",
        "-File",
        &script_arg,
    ]);

    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NEW_CONSOLE);

    cmd.spawn()
        .map_err(|err| format!("Failed to start {shell_exe}: {err}"))?;

    Ok(script_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn powershell_script_escapes_special_characters_safely() {
        let cfg = RobocopyConfig {
            task_name: "Bob's $Test `Backup` [2026]".to_string(),
            source: r"C:\Data\[Projects]\$Input's\".to_string(),
            destination: r"D:\Backups\O'Reilly`s [Archive]\".to_string(),
            ..Default::default()
        };
        let ps1 = generate_powershell_script(&cfg);

        assert!(ps1.contains("Bob''s $Test `Backup` [2026]"));
        assert!(ps1.contains(r"C:\Data\[Projects]\$Input''s"));
        assert!(ps1.contains(r"D:\Backups\O''Reilly`s [Archive]"));
        assert!(ps1.contains("Get-Item -LiteralPath $Source"));
        assert!(ps1.contains("Normalize-RobocopyDir"));
        assert!(ps1.contains("/UNICODE"));
    }

    #[test]
    fn fast_start_script_skips_pass1_scan() {
        let cfg = RobocopyConfig {
            fast_start: true,
            ..Default::default()
        };
        let ps1 = generate_powershell_script(&cfg);
        assert!(ps1.contains("Fast Start enabled: skipping Pass 1 scan"));
        assert!(!ps1.contains("$scanArgs += '/L'"));
    }

    #[test]
    fn sanitize_file_stem_handles_empty_and_punctuation() {
        assert_eq!(sanitize_file_stem("..."), "copyforge_task");
        assert_eq!(sanitize_file_stem("NAS / Backup 2026!"), "nas_backup_2026");
    }
}

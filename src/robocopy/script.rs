use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use super::options::RobocopyConfig;

const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;

/// Escapes single quotes for PowerShell single-quoted string literals.
fn ps_single_quote(value: &str) -> String {
    value.replace('\'', "''")
}

/// Generates a complete two-pass PowerShell script with Write-Progress and ETA.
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

    format!(
        r#"[CmdletBinding()]
param(
    [string]$Source = '{src_literal}',
    [string]$Destination = '{dst_literal}'
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$activity = '{activity_literal}'
$sourcePath = (Get-Item -LiteralPath $Source).FullName
$sourcePrefix = $sourcePath.TrimEnd('\') + '\'
$options = @({options_array})

Write-Host "Source:      $sourcePath"
Write-Host "Destination: $Destination"
Write-Host 'Checking which files are still needed. This can take a few minutes.'

try {{
    Write-Progress -Activity $activity -Status 'Scanning source and destination'
    $scanArgs = @($options)
    if ($scanArgs -notcontains '/L') {{
        $scanArgs += '/L'
    }}
    $scanArgs += '/NFL'

    $preview = & robocopy.exe $sourcePath $Destination @scanArgs
    $previewExitCode = $LASTEXITCODE
    if ($previewExitCode -ge 8) {{
        $preview | Out-Host
        throw "Robocopy could not scan the backup (exit code $previewExitCode)."
    }}

    # /BYTES prints plain integer counts in the Robocopy summary.
    $fileRow = $preview | Select-String -Pattern '^\s*Files\s*:\s+\d+\s+(\d+)\s' | Select-Object -First 1
    $byteRow = $preview | Select-String -Pattern '^\s*Bytes\s*:\s+\d+\s+(\d+)\s' | Select-Object -First 1
    if (-not $fileRow -or -not $byteRow) {{
        $preview | Out-Host
        throw 'Could not read the file and byte counts in the Robocopy summary.'
    }}

    $plannedFiles = [long]$fileRow.Matches[0].Groups[1].Value
    $plannedBytes = [long]$byteRow.Matches[0].Groups[1].Value
    Write-Host ('Still to copy: {{0:N0}} files, {{1:N2}} GiB.' -f $plannedFiles, ($plannedBytes / 1GB))

    $filesCopied = 0L
    $bytesCopied = 0L
    $lastUpdate = -1.0
    $timer = [Diagnostics.Stopwatch]::StartNew()
    Write-Progress -Activity $activity -Status 'Starting the copy' -PercentComplete 0

    & robocopy.exe $sourcePath $Destination @options /NC /FP | ForEach-Object {{
        # With /NC /FP /BYTES, each file line contains its byte count and absolute path.
        if ($_ -match '^\s*(\d+)\s+(.+)$' -and $Matches[2].StartsWith($sourcePrefix, [StringComparison]::OrdinalIgnoreCase)) {{
            $filesCopied++
            $bytesCopied += [long]$Matches[1]
            $elapsed = $timer.Elapsed.TotalSeconds
            if ($elapsed -ge $lastUpdate + 1) {{
                $fraction = 0.0
                if ($plannedBytes -gt 0) {{
                    $fraction = [Math]::Min(1.0, $bytesCopied / [double]$plannedBytes)
                }} elseif ($plannedFiles -gt 0) {{
                    $fraction = [Math]::Min(1.0, $filesCopied / [double]$plannedFiles)
                }}

                $status = '{{0:N0}} / {{1:N0}} files | {{2:N2}} / {{3:N2}} GiB' -f `
                    $filesCopied, $plannedFiles, ($bytesCopied / 1GB), ($plannedBytes / 1GB)
                $remaining = -1
                if ($elapsed -ge 5 -and $fraction -gt 0 -and $fraction -lt 1) {{
                    $estimatedSeconds = [Math]::Ceiling($elapsed * (1 - $fraction) / $fraction)
                    $remaining = [int][Math]::Min([double][int]::MaxValue, $estimatedSeconds)
                }}

                # Keep the bar below 100% until Robocopy has returned its final status.
                $percent = [int][Math]::Min(99, [Math]::Floor($fraction * 100))
                Write-Progress -Activity $activity -Status $status -PercentComplete $percent -SecondsRemaining $remaining
                $lastUpdate = $elapsed
            }}
        }} else {{
            Write-Host $_
        }}
    }}

    $copyExitCode = $LASTEXITCODE
    if ($copyExitCode -ge 8) {{
        throw "Robocopy reported a copy failure (exit code $copyExitCode). Check the errors and summary above."
    }}

    Write-Host "Robocopy finished with exit code $copyExitCode. Review the Files row in the summary above."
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

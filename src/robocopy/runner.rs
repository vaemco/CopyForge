use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use chrono::Local;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

use super::options::{RobocopyConfig, robocopy_exit_code_description};
use super::win_platform::{WinJobObject, decode_robocopy_bytes};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Lifecycle state of an in-app Robocopy task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskPhase {
    Scanning,
    Copying,
    Completed { exit_code: i32 },
    Failed(String),
    Cancelled,
}

impl TaskPhase {
    /// Returns true while the task is actively running.
    pub fn is_active(&self) -> bool {
        matches!(self, TaskPhase::Scanning | TaskPhase::Copying)
    }
}

/// Incremental update emitted by a background Robocopy worker thread.
#[derive(Debug, Clone)]
pub enum TaskEvent {
    PhaseChanged {
        task_id: u64,
        phase: TaskPhase,
    },
    ScanSummary {
        task_id: u64,
        planned_files: u64,
        planned_bytes: u64,
    },
    Progress {
        task_id: u64,
        files_copied: u64,
        bytes_copied: u64,
        current_file: String,
    },
    LogLine {
        task_id: u64,
        line: String,
    },
}

/// Handle used by the UI to cancel a running Robocopy task via its Win32 Job Object.
#[derive(Debug, Clone)]
pub struct TaskHandle {
    cancel_flag: Arc<AtomicBool>,
    job: Arc<Mutex<Option<WinJobObject>>>,
}

impl std::fmt::Debug for WinJobObject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("WinJobObject")
    }
}

impl TaskHandle {
    /// Signals cancellation and terminates the active `robocopy.exe` job tree immediately.
    pub fn cancel(&self) {
        self.cancel_flag.store(true, Ordering::SeqCst);
        if let Ok(guard) = self.job.lock()
            && let Some(job) = guard.as_ref()
        {
            let _ = job.terminate(1);
        }
    }
}

type LogSink = Arc<Mutex<Option<BufWriter<File>>>>;

fn open_log_sink(log_path: &Path) -> LogSink {
    if let Some(parent) = log_path.parent()
        && !parent.as_os_str().is_empty()
    {
        let _ = std::fs::create_dir_all(parent);
    }
    let writer = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(log_path)
        .ok()
        .map(BufWriter::new);
    Arc::new(Mutex::new(writer))
}

fn write_log_line(sink: &LogSink, line: &str) {
    if let Ok(mut guard) = sink.lock()
        && let Some(writer) = guard.as_mut()
    {
        let _ = writeln!(writer, "{line}");
    }
}

fn flush_and_close_log(sink: &LogSink) {
    if let Ok(mut guard) = sink.lock()
        && let Some(mut writer) = guard.take()
    {
        let _ = writer.flush();
    }
}

/// Resolves the case-insensitive source prefix used to identify copied file output lines.
fn resolve_source_prefix(source: &str) -> String {
    let abs = std::path::absolute(Path::new(source))
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| source.to_string());
    let trimmed = abs.trim_end_matches(['\\', '/']);
    format!("{trimmed}\\")
}

/// Parses a 6-column Robocopy summary row (`<label> : <n1> <n2> <n3> <n4> <n5> <n6>`)
/// and returns `(label, second_column)` where the second column is the Copied/Planned count.
fn parse_six_column_summary_row(line: &str) -> Option<(&str, u64)> {
    let trimmed = line.trim();
    let (label_part, after_colon) = trimmed.split_once(':')?;
    let label = label_part.trim();
    if label.is_empty() {
        return None;
    }

    let nums: Vec<u64> = after_colon
        .split_whitespace()
        .filter_map(|tok| tok.parse::<u64>().ok())
        .collect();
    if nums.len() == 6 {
        Some((label, nums[1]))
    } else {
        None
    }
}

/// Stateful parser for Robocopy's trailing summary table across English and localized Windows builds.
///
/// Robocopy always emits the summary rows in fixed order after a dashed separator line:
/// row 0 = Dirs, row 1 = Files, row 2 = Bytes.
#[derive(Default)]
struct SummaryTableParser {
    saw_separator: bool,
    table_rows: Vec<u64>,
    keyword_files: Option<u64>,
    keyword_bytes: Option<u64>,
}

impl SummaryTableParser {
    fn feed(&mut self, line: &str) {
        let trimmed = line.trim();
        if trimmed.len() >= 20 && trimmed.chars().all(|ch| ch == '-') {
            self.saw_separator = true;
            self.table_rows.clear();
            return;
        }

        if let Some((label, second_col)) = parse_six_column_summary_row(trimmed) {
            if self.saw_separator && self.table_rows.len() < 3 {
                self.table_rows.push(second_col);
            }
            if label.eq_ignore_ascii_case("Files") {
                self.keyword_files = Some(second_col);
            } else if label.eq_ignore_ascii_case("Bytes") {
                self.keyword_bytes = Some(second_col);
            }
        }
    }

    fn totals(&self) -> (Option<u64>, Option<u64>) {
        if self.table_rows.len() >= 3 {
            (Some(self.table_rows[1]), Some(self.table_rows[2]))
        } else {
            (self.keyword_files, self.keyword_bytes)
        }
    }
}

/// Parses a `/NC /FP /BYTES` file line into `(bytes, full_path)` if it starts inside `source_prefix`.
fn parse_file_progress_line<'a>(
    line: &'a str,
    source_prefix_lower: &str,
) -> Option<(u64, &'a str)> {
    let trimmed = line.trim_start();
    let split_idx = trimmed.find(char::is_whitespace)?;
    let (num_part, rest) = trimmed.split_at(split_idx);
    let bytes = num_part.parse::<u64>().ok()?;
    let path_str = rest.trim();
    if path_str.is_empty() {
        return None;
    }

    let path_lower = path_str.to_lowercase();
    if path_lower.starts_with(source_prefix_lower) {
        Some((bytes, path_str))
    } else {
        None
    }
}

/// Spawns a helper thread that drains stderr concurrently to avoid pipe deadlocks and capture errors.
fn spawn_stderr_reader(
    stderr: Option<std::process::ChildStderr>,
    task_id: u64,
    tx: mpsc::Sender<TaskEvent>,
    log_sink: LogSink,
) -> Option<std::thread::JoinHandle<()>> {
    let stderr = stderr?;
    Some(std::thread::spawn(move || {
        let mut reader = BufReader::new(stderr);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            match reader.read_until(b'\n', &mut buf) {
                Ok(0) => break,
                Ok(_) => {
                    let raw = decode_robocopy_bytes(&buf);
                    let line = raw.trim_end_matches(['\r', '\n']);
                    if !line.trim().is_empty() {
                        let tagged = format!("[STDERR] {line}");
                        write_log_line(&log_sink, &tagged);
                        send_event(
                            &tx,
                            TaskEvent::LogLine {
                                task_id,
                                line: tagged,
                            },
                        );
                    }
                }
                Err(_) => break,
            }
        }
    }))
}

/// Spawns a background thread that runs Robocopy (two-pass or Fast Start) and writes the full log archive.
pub fn spawn_robocopy_task(
    task_id: u64,
    log_path: PathBuf,
    config: RobocopyConfig,
    tx: mpsc::Sender<TaskEvent>,
) -> TaskHandle {
    let cancel_flag = Arc::new(AtomicBool::new(false));
    let job = Arc::new(Mutex::new(WinJobObject::new_kill_on_close()));
    let handle = TaskHandle {
        cancel_flag: Arc::clone(&cancel_flag),
        job: Arc::clone(&job),
    };

    std::thread::spawn(move || {
        run_robocopy_job(task_id, log_path, config, tx, cancel_flag, job);
    });

    handle
}

fn send_event(tx: &mpsc::Sender<TaskEvent>, event: TaskEvent) {
    let _ = tx.send(event);
}

fn assign_child_to_job(job: &Arc<Mutex<Option<WinJobObject>>>, child: &std::process::Child) {
    if let Ok(guard) = job.lock()
        && let Some(job_obj) = guard.as_ref()
    {
        let _ = job_obj.assign_child(child);
    }
}

fn finish_with_phase(
    task_id: u64,
    phase: TaskPhase,
    files_copied: u64,
    bytes_copied: u64,
    tx: &mpsc::Sender<TaskEvent>,
    log_sink: &LogSink,
) {
    let finished_at = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    write_log_line(log_sink, "");
    write_log_line(
        log_sink,
        "================================================================================",
    );
    write_log_line(log_sink, &format!("Finished: {finished_at}"));
    match &phase {
        TaskPhase::Completed { exit_code } => {
            write_log_line(
                log_sink,
                &format!(
                    "Status: Completed - {}",
                    robocopy_exit_code_description(*exit_code)
                ),
            );
        }
        TaskPhase::Failed(err) => {
            write_log_line(log_sink, &format!("Status: Failed - {err}"));
        }
        TaskPhase::Cancelled => {
            write_log_line(log_sink, "Status: Cancelled by user");
        }
        TaskPhase::Scanning | TaskPhase::Copying => {}
    }
    write_log_line(
        log_sink,
        &format!("Files copied: {files_copied} | Bytes copied: {bytes_copied}"),
    );
    write_log_line(
        log_sink,
        "================================================================================",
    );

    // Flush and close before notifying UI so History Archive reads the complete log immediately.
    flush_and_close_log(log_sink);
    send_event(tx, TaskEvent::PhaseChanged { task_id, phase });
}

fn run_robocopy_job(
    task_id: u64,
    log_path: PathBuf,
    config: RobocopyConfig,
    tx: mpsc::Sender<TaskEvent>,
    cancel_flag: Arc<AtomicBool>,
    job: Arc<Mutex<Option<WinJobObject>>>,
) {
    let log_sink = open_log_sink(&log_path);
    let started_at = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();

    write_log_line(
        &log_sink,
        "================================================================================",
    );
    write_log_line(&log_sink, &format!("Task:        {}", config.task_name));
    write_log_line(&log_sink, &format!("Started:     {started_at}"));
    write_log_line(
        &log_sink,
        &format!("Source:      {}", config.normalized_source()),
    );
    write_log_line(
        &log_sink,
        &format!("Destination: {}", config.normalized_destination()),
    );
    write_log_line(
        &log_sink,
        &format!(
            "Mode:        {}",
            if config.fast_start {
                "Fast Start (single pass, no Pass 1 scan)"
            } else {
                "Two-Pass (scan totals + copy progress)"
            }
        ),
    );
    write_log_line(
        &log_sink,
        &format!("Command:     {}", config.command_preview()),
    );
    write_log_line(
        &log_sink,
        "================================================================================",
    );
    write_log_line(&log_sink, "");

    let source_prefix = resolve_source_prefix(&config.normalized_source());
    let source_prefix_lower = source_prefix.to_lowercase();

    let (planned_files, planned_bytes) = if config.fast_start {
        let fast_banner = "Fast Start enabled: skipping Pass 1 scan.".to_string();
        write_log_line(&log_sink, &fast_banner);
        send_event(
            &tx,
            TaskEvent::LogLine {
                task_id,
                line: fast_banner,
            },
        );
        (0, 0)
    } else {
        // Pass 1: Scan source and destination with /L /NFL /UNICODE.
        send_event(
            &tx,
            TaskEvent::PhaseChanged {
                task_id,
                phase: TaskPhase::Scanning,
            },
        );
        let scan_banner = format!(
            "Pass 1: Scanning '{}' -> '{}'",
            config.normalized_source(),
            config.normalized_destination()
        );
        write_log_line(&log_sink, &scan_banner);
        send_event(
            &tx,
            TaskEvent::LogLine {
                task_id,
                line: scan_banner,
            },
        );

        let mut scan_cmd = Command::new("robocopy.exe");
        scan_cmd
            .args(config.pass1_args())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(target_os = "windows")]
        scan_cmd.creation_flags(CREATE_NO_WINDOW);

        let mut scan_child = match scan_cmd.spawn() {
            Ok(child) => child,
            Err(err) => {
                let msg = format!("Failed to launch robocopy.exe: {err}");
                write_log_line(&log_sink, &format!("FATAL: {msg}"));
                finish_with_phase(task_id, TaskPhase::Failed(msg), 0, 0, &tx, &log_sink);
                return;
            }
        };

        assign_child_to_job(&job, &scan_child);
        if cancel_flag.load(Ordering::SeqCst) {
            let _ = scan_child.kill();
        }

        let scan_stderr_thread = spawn_stderr_reader(
            scan_child.stderr.take(),
            task_id,
            tx.clone(),
            Arc::clone(&log_sink),
        );

        let mut summary_parser = SummaryTableParser::default();

        if let Some(stdout) = scan_child.stdout.take() {
            let mut reader = BufReader::new(stdout);
            let mut buf = Vec::new();
            loop {
                buf.clear();
                match reader.read_until(b'\n', &mut buf) {
                    Ok(0) => break,
                    Ok(_) => {
                        let raw = decode_robocopy_bytes(&buf);
                        let line = raw.trim_end_matches(['\r', '\n']);
                        summary_parser.feed(line);
                        if !line.trim().is_empty() {
                            write_log_line(&log_sink, line);
                            send_event(
                                &tx,
                                TaskEvent::LogLine {
                                    task_id,
                                    line: line.to_string(),
                                },
                            );
                        }
                    }
                    Err(_) => break,
                }
            }
        }

        let scan_status = scan_child.wait();
        if let Some(handle) = scan_stderr_thread {
            let _ = handle.join();
        }

        if cancel_flag.load(Ordering::SeqCst) {
            finish_with_phase(task_id, TaskPhase::Cancelled, 0, 0, &tx, &log_sink);
            return;
        }

        let scan_code = match scan_status {
            Ok(status) => status.code().unwrap_or(16),
            Err(err) => {
                let msg = format!("Robocopy scan wait error: {err}");
                write_log_line(&log_sink, &format!("FATAL: {msg}"));
                finish_with_phase(task_id, TaskPhase::Failed(msg), 0, 0, &tx, &log_sink);
                return;
            }
        };

        if scan_code >= 8 {
            let msg = format!(
                "Robocopy scan failed: {}",
                robocopy_exit_code_description(scan_code)
            );
            write_log_line(&log_sink, &format!("FATAL: {msg}"));
            finish_with_phase(task_id, TaskPhase::Failed(msg), 0, 0, &tx, &log_sink);
            return;
        }

        let (files_opt, bytes_opt) = summary_parser.totals();
        let planned_files = files_opt.unwrap_or(0);
        let planned_bytes = bytes_opt.unwrap_or(0);
        send_event(
            &tx,
            TaskEvent::ScanSummary {
                task_id,
                planned_files,
                planned_bytes,
            },
        );

        (planned_files, planned_bytes)
    };

    // Pass 2 (or direct Fast Start pass): Execute Robocopy with /NC /FP /BYTES /UNICODE.
    send_event(
        &tx,
        TaskEvent::PhaseChanged {
            task_id,
            phase: TaskPhase::Copying,
        },
    );
    write_log_line(&log_sink, "");
    if config.fast_start {
        write_log_line(&log_sink, "Executing copy in Fast Start mode...");
    } else {
        write_log_line(
            &log_sink,
            &format!(
                "Pass 2: Executing copy (planned {planned_files} files, {planned_bytes} bytes)"
            ),
        );
    }

    let mut copy_cmd = Command::new("robocopy.exe");
    copy_cmd
        .args(config.pass2_args())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(target_os = "windows")]
    copy_cmd.creation_flags(CREATE_NO_WINDOW);

    let mut copy_child = match copy_cmd.spawn() {
        Ok(child) => child,
        Err(err) => {
            let msg = format!("Failed to launch robocopy.exe: {err}");
            write_log_line(&log_sink, &format!("FATAL: {msg}"));
            finish_with_phase(task_id, TaskPhase::Failed(msg), 0, 0, &tx, &log_sink);
            return;
        }
    };

    assign_child_to_job(&job, &copy_child);
    if cancel_flag.load(Ordering::SeqCst) {
        let _ = copy_child.kill();
    }

    let copy_stderr_thread = spawn_stderr_reader(
        copy_child.stderr.take(),
        task_id,
        tx.clone(),
        Arc::clone(&log_sink),
    );

    let mut files_copied: u64 = 0;
    let mut bytes_copied: u64 = 0;
    let mut current_file = String::new();
    let mut last_emit = Instant::now() - Duration::from_secs(1);

    if let Some(stdout) = copy_child.stdout.take() {
        let mut reader = BufReader::new(stdout);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            match reader.read_until(b'\n', &mut buf) {
                Ok(0) => break,
                Ok(_) => {
                    let raw = decode_robocopy_bytes(&buf);
                    let line = raw.trim_end_matches(['\r', '\n']);

                    if let Some((file_bytes, file_path)) =
                        parse_file_progress_line(line, &source_prefix_lower)
                    {
                        files_copied += 1;
                        bytes_copied += file_bytes;
                        current_file = file_path.to_string();

                        if last_emit.elapsed() >= Duration::from_millis(100) {
                            send_event(
                                &tx,
                                TaskEvent::Progress {
                                    task_id,
                                    files_copied,
                                    bytes_copied,
                                    current_file: current_file.clone(),
                                },
                            );
                            last_emit = Instant::now();
                        }
                    } else if !line.trim().is_empty() {
                        write_log_line(&log_sink, line);
                        send_event(
                            &tx,
                            TaskEvent::LogLine {
                                task_id,
                                line: line.to_string(),
                            },
                        );
                    }
                }
                Err(_) => break,
            }
        }
    }

    // Emit final progress before evaluating completion.
    send_event(
        &tx,
        TaskEvent::Progress {
            task_id,
            files_copied,
            bytes_copied,
            current_file,
        },
    );

    let copy_status = copy_child.wait();
    if let Some(handle) = copy_stderr_thread {
        let _ = handle.join();
    }

    if cancel_flag.load(Ordering::SeqCst) {
        finish_with_phase(
            task_id,
            TaskPhase::Cancelled,
            files_copied,
            bytes_copied,
            &tx,
            &log_sink,
        );
        return;
    }

    match copy_status {
        Ok(status) => {
            let code = status.code().unwrap_or(16);
            if code >= 8 {
                let msg = robocopy_exit_code_description(code);
                write_log_line(&log_sink, &format!("FATAL: {msg}"));
                finish_with_phase(
                    task_id,
                    TaskPhase::Failed(msg),
                    files_copied,
                    bytes_copied,
                    &tx,
                    &log_sink,
                );
            } else {
                finish_with_phase(
                    task_id,
                    TaskPhase::Completed { exit_code: code },
                    files_copied,
                    bytes_copied,
                    &tx,
                    &log_sink,
                );
            }
        }
        Err(err) => {
            let msg = format!("Robocopy copy wait error: {err}");
            write_log_line(&log_sink, &format!("FATAL: {msg}"));
            finish_with_phase(
                task_id,
                TaskPhase::Failed(msg),
                files_copied,
                bytes_copied,
                &tx,
                &log_sink,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_table_parser_handles_english_and_localized_tables() {
        let german_table = [
            "------------------------------------------------------------------------------",
            "               Insgesamt   Kopiert  Übersprungen  Keine Übereinstimmung  FEHLER    Extras",
            "    Verzeich.:         3         1         2         0         0         0",
            "      Dateien:        42        15        27         0         0         0",
            "        Bytes:   1048576    524288    524288         0         0         0",
            "       Zeiten:   0:00:01   0:00:00                       0:00:00   0:00:01",
        ];

        let mut parser = SummaryTableParser::default();
        for line in german_table {
            parser.feed(line);
        }
        assert_eq!(parser.totals(), (Some(15), Some(524_288)));
    }

    #[test]
    fn summary_table_parser_falls_back_to_english_keywords_without_separator() {
        let mut parser = SummaryTableParser::default();
        parser.feed("   Files :        10         4         6         0         0         0");
        parser.feed("   Bytes :      4096      2048      2048         0         0         0");
        assert_eq!(parser.totals(), (Some(4), Some(2048)));
    }

    #[test]
    fn parse_file_progress_line_supports_unicode_paths() {
        let prefix = r"c:\projects\café\".to_lowercase();
        let line = "  12345\tC:\\Projects\\Café\\résumé_日.txt";
        assert_eq!(
            parse_file_progress_line(line, &prefix),
            Some((12345, r"C:\Projects\Café\résumé_日.txt"))
        );
        assert_eq!(
            parse_file_progress_line("   Total    Copied", &prefix),
            None
        );
    }

    #[test]
    fn decode_robocopy_bytes_handles_unicode_bom_variants() {
        // Hybrid /UNICODE piped output: UTF-16LE BOM followed by UTF-8 bytes
        let mut hybrid = vec![0xFF, 0xFE];
        hybrid.extend_from_slice("C:\\Café\\日.txt".as_bytes());
        assert_eq!(decode_robocopy_bytes(&hybrid), "C:\\Café\\日.txt");

        // True UTF-16LE with BOM
        let mut utf16 = vec![0xFF, 0xFE];
        for unit in "C:\\Test\\A.txt".encode_utf16() {
            utf16.extend_from_slice(&unit.to_le_bytes());
        }
        assert_eq!(decode_robocopy_bytes(&utf16), "C:\\Test\\A.txt");
    }
}

use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use chrono::Local;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

use super::options::{RobocopyConfig, robocopy_exit_code_description};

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

/// Handle used by the UI to cancel a running Robocopy task and terminate its child process.
#[derive(Debug, Clone)]
pub struct TaskHandle {
    cancel_flag: Arc<AtomicBool>,
    child_pid: Arc<AtomicU32>,
}

impl TaskHandle {
    /// Signals cancellation and forcefully terminates the active robocopy.exe process tree if running.
    pub fn cancel(&self) {
        self.cancel_flag.store(true, Ordering::SeqCst);
        let pid = self.child_pid.load(Ordering::SeqCst);
        if pid != 0 {
            let mut kill_cmd = Command::new("taskkill.exe");
            kill_cmd.args(["/PID", &pid.to_string(), "/T", "/F"]);
            #[cfg(target_os = "windows")]
            kill_cmd.creation_flags(CREATE_NO_WINDOW);
            let _ = kill_cmd.spawn();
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

/// Parses a Robocopy summary row such as `Files : 12 34 0 0 0 0` and returns the second integer
/// (planned or copied count).
fn parse_summary_row(line: &str, keyword: &str) -> Option<u64> {
    let trimmed = line.trim_start();
    let rest = trimmed.strip_prefix(keyword)?;
    let rest = rest.trim_start();
    let after_colon = rest.strip_prefix(':')?;
    let mut nums = after_colon
        .split_whitespace()
        .filter_map(|tok| tok.parse::<u64>().ok());
    let _total = nums.next()?;
    let planned_or_copied = nums.next()?;
    Some(planned_or_copied)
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

    let path_lower = path_str.to_ascii_lowercase();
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
                    let raw = String::from_utf8_lossy(&buf);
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

/// Spawns a background thread that performs a two-pass Robocopy execution and writes the full log archive.
pub fn spawn_robocopy_task(
    task_id: u64,
    log_path: PathBuf,
    config: RobocopyConfig,
    tx: mpsc::Sender<TaskEvent>,
) -> TaskHandle {
    let cancel_flag = Arc::new(AtomicBool::new(false));
    let child_pid = Arc::new(AtomicU32::new(0));
    let handle = TaskHandle {
        cancel_flag: Arc::clone(&cancel_flag),
        child_pid: Arc::clone(&child_pid),
    };

    std::thread::spawn(move || {
        run_two_pass(task_id, log_path, config, tx, cancel_flag, child_pid);
    });

    handle
}

fn send_event(tx: &mpsc::Sender<TaskEvent>, event: TaskEvent) {
    let _ = tx.send(event);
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

fn run_two_pass(
    task_id: u64,
    log_path: PathBuf,
    config: RobocopyConfig,
    tx: mpsc::Sender<TaskEvent>,
    cancel_flag: Arc<AtomicBool>,
    child_pid: Arc<AtomicU32>,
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
        &format!("Command:     {}", config.command_preview()),
    );
    write_log_line(
        &log_sink,
        "================================================================================",
    );
    write_log_line(&log_sink, "");

    let source_prefix = resolve_source_prefix(&config.normalized_source());
    let source_prefix_lower = source_prefix.to_ascii_lowercase();

    // Pass 1: Scan source and destination with /L /NFL.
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

    child_pid.store(scan_child.id(), Ordering::SeqCst);
    let scan_stderr_thread = spawn_stderr_reader(
        scan_child.stderr.take(),
        task_id,
        tx.clone(),
        Arc::clone(&log_sink),
    );

    let mut planned_files: Option<u64> = None;
    let mut planned_bytes: Option<u64> = None;

    if let Some(stdout) = scan_child.stdout.take() {
        let mut reader = BufReader::new(stdout);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            match reader.read_until(b'\n', &mut buf) {
                Ok(0) => break,
                Ok(_) => {
                    let raw = String::from_utf8_lossy(&buf);
                    let line = raw.trim_end_matches(['\r', '\n']);
                    if let Some(files) = parse_summary_row(line, "Files") {
                        planned_files = Some(files);
                    }
                    if let Some(bytes) = parse_summary_row(line, "Bytes") {
                        planned_bytes = Some(bytes);
                    }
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
    child_pid.store(0, Ordering::SeqCst);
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

    let planned_files = planned_files.unwrap_or(0);
    let planned_bytes = planned_bytes.unwrap_or(0);
    send_event(
        &tx,
        TaskEvent::ScanSummary {
            task_id,
            planned_files,
            planned_bytes,
        },
    );

    // Pass 2: Execute Robocopy with /NC /FP /BYTES and stream progress.
    send_event(
        &tx,
        TaskEvent::PhaseChanged {
            task_id,
            phase: TaskPhase::Copying,
        },
    );
    write_log_line(&log_sink, "");
    write_log_line(
        &log_sink,
        &format!("Pass 2: Executing copy (planned {planned_files} files, {planned_bytes} bytes)"),
    );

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

    child_pid.store(copy_child.id(), Ordering::SeqCst);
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
                    let raw = String::from_utf8_lossy(&buf);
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
    child_pid.store(0, Ordering::SeqCst);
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

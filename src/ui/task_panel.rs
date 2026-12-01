use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Sizable as _, StyledExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    progress::Progress,
    scroll::ScrollableElement as _,
    tab::{Tab, TabBar},
    v_flex,
};
use gpui_kit::*;

use crate::robocopy::options::RobocopyConfig;
use crate::robocopy::runner::{TaskHandle, TaskPhase};
use crate::robocopy::storage::RunRecord;

use super::app::CopyForgeApp;
use super::history_panel::render_history_panel;
use super::log_reader_modal::tint;

/// UI state for a single Robocopy execution tracked in the active queue.
pub struct TaskItem {
    pub id: u64,
    pub run_id: String,
    pub log_file: PathBuf,
    pub started_at_str: String,
    pub config: RobocopyConfig,
    pub phase: TaskPhase,
    pub started_at: Instant,
    pub finished_at: Option<Instant>,
    pub copy_started_at: Option<Instant>,
    pub planned_files: u64,
    pub planned_bytes: u64,
    pub files_copied: u64,
    pub bytes_copied: u64,
    pub current_file: String,
    pub logs: Vec<String>,
    pub show_logs: bool,
    pub archived: bool,
    pub handle: TaskHandle,
}

impl TaskItem {
    /// Creates a new task item in the initial scanning state.
    pub fn new(
        id: u64,
        run_id: String,
        log_file: PathBuf,
        started_at_str: String,
        config: RobocopyConfig,
        handle: TaskHandle,
    ) -> Self {
        Self {
            id,
            run_id,
            log_file,
            started_at_str,
            config,
            phase: TaskPhase::Scanning,
            started_at: Instant::now(),
            finished_at: None,
            copy_started_at: None,
            planned_files: 0,
            planned_bytes: 0,
            files_copied: 0,
            bytes_copied: 0,
            current_file: String::new(),
            logs: Vec::new(),
            show_logs: false,
            archived: false,
            handle,
        }
    }

    /// Computes normalized completion fraction [0.0, 1.0].
    pub fn fraction(&self) -> f64 {
        match &self.phase {
            TaskPhase::Completed { .. } => 1.0,
            TaskPhase::Scanning => 0.0,
            TaskPhase::Copying | TaskPhase::Failed(_) | TaskPhase::Cancelled => {
                if self.planned_bytes > 0 {
                    (self.bytes_copied as f64 / self.planned_bytes as f64).clamp(0.0, 1.0)
                } else if self.planned_files > 0 {
                    (self.files_copied as f64 / self.planned_files as f64).clamp(0.0, 1.0)
                } else {
                    0.0
                }
            }
        }
    }

    /// Computes percentage value [0.0, 100.0] for the Progress component.
    pub fn percent(&self) -> f32 {
        match &self.phase {
            TaskPhase::Completed { .. } => 100.0,
            TaskPhase::Scanning => 0.0,
            TaskPhase::Copying => (self.fraction() * 100.0).min(99.0) as f32,
            TaskPhase::Failed(_) | TaskPhase::Cancelled => (self.fraction() * 100.0) as f32,
        }
    }

    /// Elapsed duration since task start (frozen when finished).
    pub fn elapsed(&self) -> Duration {
        match self.finished_at {
            Some(done) => done.saturating_duration_since(self.started_at),
            None => self.started_at.elapsed(),
        }
    }

    /// Estimated remaining duration while copying, after at least 3 seconds of copy activity.
    pub fn estimated_remaining(&self) -> Option<Duration> {
        if !matches!(self.phase, TaskPhase::Copying) {
            return None;
        }
        let copy_start = self.copy_started_at?;
        let copy_elapsed = copy_start.elapsed().as_secs_f64();
        let frac = self.fraction();
        if copy_elapsed < 3.0 || frac <= 0.0 || frac >= 1.0 {
            return None;
        }
        let remaining_secs = (copy_elapsed * (1.0 - frac) / frac).ceil();
        if remaining_secs.is_finite() && remaining_secs >= 0.0 {
            Some(Duration::from_secs(remaining_secs.min(864_000.0) as u64))
        } else {
            None
        }
    }

    /// Average copy throughput in MB/s during the copy phase.
    pub fn speed_mb_per_sec(&self) -> Option<f64> {
        let copy_start = self.copy_started_at?;
        let end = self.finished_at.unwrap_or_else(Instant::now);
        let secs = end.saturating_duration_since(copy_start).as_secs_f64();
        if secs < 0.5 || self.bytes_copied == 0 {
            return None;
        }
        Some((self.bytes_copied as f64) / (1024.0 * 1024.0) / secs)
    }

    /// Appends a log line while capping stored in-memory log history per active task.
    pub fn push_log(&mut self, line: String) {
        const MAX_LOG_LINES: usize = 300;
        if self.logs.len() >= MAX_LOG_LINES {
            self.logs.remove(0);
        }
        self.logs.push(line);
    }
}

/// Formats bytes as GiB with 2 decimals, or MiB when small.
pub(crate) fn format_size(bytes: u64) -> String {
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    if bytes as f64 >= GIB {
        format!("{:.2} GiB", bytes as f64 / GIB)
    } else {
        format!("{:.2} MiB", bytes as f64 / MIB)
    }
}

/// Formats a duration compactly as `HH:MM:SS` or `Xm Ys`.
pub(crate) fn format_duration(dur: Duration) -> String {
    let total = dur.as_secs();
    let hours = total / 3600;
    let mins = (total % 3600) / 60;
    let secs = total % 60;
    if hours > 0 {
        format!("{hours:02}:{mins:02}:{secs:02}")
    } else if mins > 0 {
        format!("{mins}m {secs:02}s")
    } else {
        format!("{secs}s")
    }
}

/// Truncates a string safely on UTF-8 character boundaries, keeping the trailing part for paths.
pub(crate) fn truncate_tail(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_string();
    }
    let skip = count.saturating_sub(max_chars.saturating_sub(3));
    let tail: String = text.chars().skip(skip).collect();
    format!("...{tail}")
}

/// Renders the right-hand sidebar with `Tasks` (live queue) and `History` (persistent archive) tabs.
pub fn render_task_panel(
    tasks: &[TaskItem],
    history_records: &[RunRecord],
    active_tab: usize,
    history_failed_only: bool,
    expanded_history_logs: &HashMap<String, String>,
    cx: &mut Context<CopyForgeApp>,
) -> impl IntoElement {
    let border_color = cx.theme().border;
    let bg = cx.theme().background;
    let card_bg = cx.theme().secondary;
    let fg = cx.theme().foreground;
    let muted_fg = cx.theme().muted_foreground;
    let primary = cx.theme().primary;
    let success = cx.theme().success;
    let danger = cx.theme().danger;

    let active_count = tasks.iter().filter(|t| t.phase.is_active()).count();
    let total_count = tasks.len();
    let has_finished = tasks.iter().any(|t| !t.phase.is_active());

    let header = v_flex().border_b_1().border_color(border_color).child(
        div().px_3().pt_2().child(
            TabBar::new("sidebar-tabs")
                .selected_index(active_tab)
                .on_click(cx.listener(|this, index, _, cx| {
                    this.set_sidebar_tab(*index, cx);
                }))
                .child(Tab::new().label(format!("Tasks ({total_count})")))
                .child(Tab::new().label(format!("History ({})", history_records.len()))),
        ),
    );

    if active_tab == 1 {
        return v_flex()
            .w(px(460.))
            .h_full()
            .bg(bg)
            .border_l_1()
            .border_color(border_color)
            .child(header)
            .child(render_history_panel(
                history_records,
                history_failed_only,
                expanded_history_logs,
                cx,
            ));
    }

    let mut list = v_flex()
        .id("tasks-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scrollbar()
        .gap_3()
        .p_3();

    if tasks.is_empty() {
        list = list.child(
            v_flex()
                .gap_2()
                .p_4()
                .rounded_lg()
                .bg(card_bg)
                .border_1()
                .border_color(border_color)
                .child(
                    div()
                        .text_sm()
                        .font_semibold()
                        .text_color(fg)
                        .child("No active tasks"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(muted_fg)
                        .child("Select Source and Destination folders on the left and click Start Task. Completed runs are archived automatically in the History tab."),
                ),
        );
    } else {
        for task in tasks {
            let task_id = task.id;
            let (status_label, status_color) = match &task.phase {
                TaskPhase::Scanning => ("Scanning...".to_string(), primary),
                TaskPhase::Copying => ("Copying".to_string(), primary),
                TaskPhase::Completed { exit_code } => {
                    (format!("Completed (code {exit_code})"), success)
                }
                TaskPhase::Failed(_) => ("Failed".to_string(), danger),
                TaskPhase::Cancelled => ("Cancelled".to_string(), muted_fg),
            };

            let is_fast_copying =
                task.config.fast_start && matches!(task.phase, TaskPhase::Copying);
            let is_indeterminate = matches!(task.phase, TaskPhase::Scanning)
                || (is_fast_copying && task.planned_bytes == 0);
            let percent = task.percent();
            let eta_text = match &task.phase {
                TaskPhase::Scanning => "ETA: Scanning...".to_string(),
                TaskPhase::Copying if task.config.fast_start && task.planned_bytes == 0 => {
                    "Fast Start (no ETA)".to_string()
                }
                TaskPhase::Copying => match task.estimated_remaining() {
                    Some(rem) => format!("ETA: {}", format_duration(rem)),
                    None => "ETA: Calculating...".to_string(),
                },
                TaskPhase::Completed { .. } => "Done".to_string(),
                TaskPhase::Failed(_) => "Stopped".to_string(),
                TaskPhase::Cancelled => "Cancelled".to_string(),
            };

            let speed_text = match task.speed_mb_per_sec() {
                Some(mbps) => format!("{mbps:.1} MB/s"),
                None => "-- MB/s".to_string(),
            };

            let files_counter = if task.config.fast_start && task.planned_files == 0 {
                format!("Copied: {} files", task.files_copied)
            } else {
                format!("{} / {} files", task.files_copied, task.planned_files)
            };

            let size_counter = if task.config.fast_start && task.planned_bytes == 0 {
                format!("{} | {}", format_size(task.bytes_copied), speed_text)
            } else {
                format!(
                    "{} / {} | {}",
                    format_size(task.bytes_copied),
                    format_size(task.planned_bytes),
                    speed_text
                )
            };

            let route_text = format!(
                "{} -> {}",
                truncate_tail(&task.config.normalized_source(), 24),
                truncate_tail(&task.config.normalized_destination(), 24)
            );
            let log_path = task.log_file.clone();
            let run_id_reader = task.run_id.clone();

            let mut card = v_flex()
                .gap_2()
                .p_3()
                .rounded_lg()
                .bg(card_bg)
                .border_1()
                .border_color(border_color)
                .child(
                    h_flex()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .font_semibold()
                                .text_color(fg)
                                .child(task.config.task_name.clone()),
                        )
                        .child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded_sm()
                                .bg(tint(status_color, 0.16))
                                .text_xs()
                                .font_semibold()
                                .text_color(status_color)
                                .child(status_label),
                        ),
                )
                .child(div().text_xs().text_color(muted_fg).child(route_text))
                .child(
                    Progress::new(SharedString::from(format!("task-progress-{task_id}")))
                        .value(percent)
                        .loading(is_indeterminate),
                )
                .child(
                    h_flex()
                        .justify_between()
                        .text_xs()
                        .text_color(fg)
                        .child(if is_fast_copying && task.planned_bytes == 0 {
                            eta_text
                        } else {
                            format!("{percent:.0}% | {eta_text}")
                        })
                        .child(format!("Elapsed: {}", format_duration(task.elapsed()))),
                )
                .child(
                    h_flex()
                        .justify_between()
                        .text_xs()
                        .text_color(muted_fg)
                        .child(files_counter)
                        .child(size_counter),
                );

            if !task.current_file.is_empty() && task.phase.is_active() {
                card = card.child(
                    div()
                        .text_xs()
                        .text_color(muted_fg)
                        .child(format!("File: {}", truncate_tail(&task.current_file, 52))),
                );
            }

            if let TaskPhase::Failed(err_msg) = &task.phase {
                card = card.child(div().text_xs().text_color(danger).child(err_msg.clone()));
            }

            let mut actions_row = h_flex().gap_2().pt_1();
            if task.phase.is_active() {
                actions_row = actions_row.child(
                    Button::new(SharedString::from(format!("cancel-task-{task_id}")))
                        .xsmall()
                        .danger()
                        .label("Cancel")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.cancel_task(task_id, cx);
                        })),
                );
            } else {
                actions_row = actions_row
                    .child(
                        Button::new(SharedString::from(format!("rerun-task-{task_id}")))
                            .xsmall()
                            .primary()
                            .label("Re-run")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.rerun_task(task_id, cx);
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("remove-task-{task_id}")))
                            .xsmall()
                            .ghost()
                            .label("Remove")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.remove_task(task_id, cx);
                            })),
                    );
            }

            let logs_label = if task.show_logs { "Hide Logs" } else { "Tail" };
            actions_row = actions_row
                .child(
                    Button::new(SharedString::from(format!("logs-task-{task_id}")))
                        .xsmall()
                        .label(logs_label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toggle_task_logs(task_id, cx);
                        })),
                )
                .child(
                    Button::new(SharedString::from(format!("reader-task-{task_id}")))
                        .xsmall()
                        .label("Log Reader")
                        .tooltip("Open this run in the color-coded In-App Log Reader.")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_log_reader(Some(run_id_reader.clone()), cx);
                        })),
                );
            if !task.phase.is_active() {
                actions_row = actions_row.child(
                    Button::new(SharedString::from(format!("open-task-log-{task_id}")))
                        .xsmall()
                        .label("Open .log")
                        .tooltip("Open the archived .log file in your default text viewer.")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_log_file_external(&log_path, cx);
                        })),
                );
            }

            card = card.child(actions_row);

            if task.show_logs {
                let tail_start = task.logs.len().saturating_sub(40);
                let log_text = if task.logs.is_empty() {
                    "No log lines recorded yet.".to_string()
                } else {
                    task.logs[tail_start..].join("\n")
                };

                card = card.child(
                    div()
                        .id(SharedString::from(format!("task-logs-{task_id}")))
                        .max_h(px(150.))
                        .overflow_y_scrollbar()
                        .p_2()
                        .rounded_sm()
                        .bg(bg)
                        .border_1()
                        .border_color(border_color)
                        .text_xs()
                        .text_color(muted_fg)
                        .child(log_text),
                );
            }

            list = list.child(card);
        }
    }

    v_flex()
        .w(px(460.))
        .h_full()
        .bg(bg)
        .border_l_1()
        .border_color(border_color)
        .child(header)
        .child(
            h_flex()
                .justify_between()
                .px_3()
                .py_2()
                .border_b_1()
                .border_color(border_color)
                .child(
                    div()
                        .text_xs()
                        .text_color(muted_fg)
                        .child(format!("{active_count} active | {total_count} in queue")),
                )
                .child(
                    Button::new("clear-finished-tasks")
                        .xsmall()
                        .disabled(!has_finished)
                        .label("Clear Finished")
                        .tooltip("Clears finished cards from this queue. Full logs remain saved in the History tab.")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.clear_finished_tasks(cx);
                        })),
                ),
        )
        .child(list)
}

use std::path::PathBuf;

use gpui_kit::component::{
    ActiveTheme as _, Selectable as _, Sizable as _, StyledExt as _, button::Button, h_flex,
    scroll::ScrollableElement as _, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::robocopy::storage::{LogSeverity, classify_log_line};

use super::app::CopyForgeApp;
use super::task_panel::truncate_tail;

const MAX_RENDERED_LINES: usize = 2000;

/// Returns a semi-transparent version of a theme color for subtle row and card highlights.
pub(crate) fn tint(color: Hsla, alpha: f32) -> Hsla {
    Hsla { a: alpha, ..color }
}

/// Line visibility filter inside the in-app Log Reader modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLineFilter {
    All,
    IssuesOnly,
    ErrorsOnly,
}

/// Status bucket used for semantic coloring in the Log Reader runs list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogRunStatusKind {
    Running,
    Completed,
    Failed,
    Cancelled,
}

/// Unified summary row representing either an active/recent task or an archived history run.
#[derive(Debug, Clone)]
pub struct LogRunSummary {
    pub run_id: String,
    pub task_name: String,
    pub started_at: String,
    pub route: String,
    pub status_label: String,
    pub status_kind: LogRunStatusKind,
    pub exit_summary: String,
    pub error_count: usize,
    pub log_file: PathBuf,
}

/// Renders the full-window in-app Log Reader popup modal with a left run picker
/// and right line-by-line severity-colored log viewer.
#[allow(clippy::too_many_arguments)]
pub fn render_log_reader_modal(
    runs: &[LogRunSummary],
    selected_run_id: Option<&str>,
    log_text: &str,
    failed_only: bool,
    line_filter: LogLineFilter,
    cx: &mut Context<CopyForgeApp>,
) -> impl IntoElement {
    let border_color = cx.theme().border;
    let bg = cx.theme().background;
    let card_bg = cx.theme().secondary;
    let fg = cx.theme().foreground;
    let muted_fg = cx.theme().muted_foreground;
    let info = cx.theme().info;
    let danger = cx.theme().danger;
    let warning = cx.theme().warning;
    let success = cx.theme().success;

    let filtered_runs: Vec<&LogRunSummary> = runs
        .iter()
        .filter(|run| {
            if failed_only {
                matches!(run.status_kind, LogRunStatusKind::Failed) || run.error_count > 0
            } else {
                true
            }
        })
        .collect();

    let selected_run = selected_run_id
        .and_then(|id| runs.iter().find(|r| r.run_id == id))
        .or_else(|| filtered_runs.first().copied())
        .or_else(|| runs.first());

    let total_runs = runs.len();
    let failed_runs = runs
        .iter()
        .filter(|r| matches!(r.status_kind, LogRunStatusKind::Failed) || r.error_count > 0)
        .count();

    let mut runs_list = v_flex()
        .id("log-modal-runs-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scrollbar()
        .gap_1p5()
        .p_2();

    if filtered_runs.is_empty() {
        runs_list = runs_list.child(
            div()
                .p_3()
                .rounded_md()
                .bg(card_bg)
                .border_1()
                .border_color(border_color)
                .text_xs()
                .text_color(muted_fg)
                .child(if total_runs == 0 {
                    "No runs recorded yet. Start a task to inspect its live and archived logs here."
                } else {
                    "No failed runs or runs with error lines match this filter."
                }),
        );
    } else {
        for run in &filtered_runs {
            let is_selected = selected_run.is_some_and(|sel| sel.run_id == run.run_id);
            let status_color = match run.status_kind {
                LogRunStatusKind::Running => info,
                LogRunStatusKind::Completed => success,
                LogRunStatusKind::Failed => danger,
                LogRunStatusKind::Cancelled => warning,
            };
            let run_id = run.run_id.clone();

            runs_list = runs_list.child(
                div()
                    .id(SharedString::from(format!("log-run-item-{}", run.run_id)))
                    .cursor_pointer()
                    .p_2()
                    .rounded_md()
                    .bg(if is_selected {
                        tint(info, 0.16)
                    } else {
                        card_bg
                    })
                    .border_1()
                    .border_color(if is_selected { info } else { border_color })
                    .border_l_2()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_log_reader_run(&run_id, cx);
                    }))
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                h_flex()
                                    .justify_between()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(fg)
                                            .child(truncate_tail(&run.task_name, 24)),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(status_color)
                                            .child(run.status_label.clone()),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .justify_between()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(muted_fg)
                                            .child(run.started_at.clone()),
                                    )
                                    .when(run.error_count > 0, |row| {
                                        row.child(
                                            div()
                                                .px_1p5()
                                                .rounded_sm()
                                                .bg(tint(danger, 0.18))
                                                .text_xs()
                                                .font_semibold()
                                                .text_color(danger)
                                                .child(format!("{} err", run.error_count)),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted_fg)
                                    .child(truncate_tail(&run.route, 36)),
                            ),
                    ),
            );
        }
    }

    // Classify all lines in the active log document
    let classified_lines: Vec<(usize, LogSeverity, &str)> = log_text
        .lines()
        .enumerate()
        .map(|(idx, line)| (idx + 1, classify_log_line(line), line))
        .collect();

    let total_lines = classified_lines.len();
    let error_count = classified_lines
        .iter()
        .filter(|(_, sev, _)| matches!(sev, LogSeverity::Error))
        .count();
    let issue_count = classified_lines
        .iter()
        .filter(|(_, sev, _)| matches!(sev, LogSeverity::Error | LogSeverity::Warning))
        .count();

    let visible_lines: Vec<(usize, LogSeverity, &str)> = classified_lines
        .into_iter()
        .filter(|(_, sev, _)| match line_filter {
            LogLineFilter::All => true,
            LogLineFilter::IssuesOnly => {
                matches!(sev, LogSeverity::Error | LogSeverity::Warning)
            }
            LogLineFilter::ErrorsOnly => matches!(sev, LogSeverity::Error),
        })
        .collect();

    let truncated = visible_lines.len() > MAX_RENDERED_LINES;

    let mut lines_col = v_flex()
        .id("log-modal-lines-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scrollbar()
        .gap_0p5()
        .p_2()
        .bg(bg);

    if selected_run.is_none() {
        lines_col = lines_col.child(
            div()
                .p_4()
                .text_xs()
                .text_color(muted_fg)
                .child("Select a run on the left to inspect its log line by line."),
        );
    } else if visible_lines.is_empty() {
        lines_col = lines_col.child(div().p_4().text_xs().text_color(muted_fg).child(
            match line_filter {
                LogLineFilter::All => "No log lines recorded yet for this run.",
                LogLineFilter::IssuesOnly => "No errors or warnings found in this run's log.",
                LogLineFilter::ErrorsOnly => "No errors found in this run's log.",
            },
        ));
    } else {
        if truncated {
            lines_col = lines_col.child(
                div()
                    .p_2()
                    .mb_1()
                    .rounded_sm()
                    .bg(tint(info, 0.14))
                    .border_1()
                    .border_color(info)
                    .text_xs()
                    .text_color(info)
                    .child(format!(
                        "Showing first {MAX_RENDERED_LINES} of {} matching lines. Use filters above or click Open .log for the full file.",
                        visible_lines.len()
                    )),
            );
        }

        for (line_num, severity, text) in visible_lines.into_iter().take(MAX_RENDERED_LINES) {
            let (text_color, row_bg, accent_border) = match severity {
                LogSeverity::Error => (danger, Some(tint(danger, 0.14)), Some(danger)),
                LogSeverity::Warning => (warning, Some(tint(warning, 0.12)), Some(warning)),
                LogSeverity::Success => (success, Some(tint(success, 0.10)), Some(success)),
                LogSeverity::Section => (info, Some(tint(info, 0.08)), None),
                LogSeverity::Info => (fg, None, None),
            };

            let mut row = h_flex()
                .gap_2()
                .px_2()
                .py_0p5()
                .rounded_sm()
                .items_start()
                .when_some(row_bg, |el, bg_tint| el.bg(bg_tint))
                .when_some(accent_border, |el, border_col| {
                    el.border_l_2().border_color(border_col)
                })
                .child(
                    div()
                        .w(px(42.))
                        .text_xs()
                        .text_color(muted_fg)
                        .child(format!("{line_num:4}")),
                );

            let content = div()
                .flex_1()
                .min_w_0()
                .text_xs()
                .text_color(text_color)
                .when(
                    matches!(severity, LogSeverity::Section | LogSeverity::Error),
                    |el| el.font_semibold(),
                )
                .child(if text.is_empty() {
                    " ".to_string()
                } else {
                    text.to_string()
                });

            row = row.child(content);
            lines_col = lines_col.child(row);
        }
    }

    let mut right_pane = v_flex().flex_1().min_w_0().h_full().bg(bg);

    if let Some(run) = selected_run {
        let log_path = run.log_file.clone();
        let status_color = match run.status_kind {
            LogRunStatusKind::Running => info,
            LogRunStatusKind::Completed => success,
            LogRunStatusKind::Failed => danger,
            LogRunStatusKind::Cancelled => warning,
        };

        right_pane = right_pane
            .child(
                v_flex()
                    .gap_1p5()
                    .px_3()
                    .py_2p5()
                    .bg(card_bg)
                    .border_b_1()
                    .border_color(border_color)
                    .child(
                        h_flex()
                            .justify_between()
                            .gap_2()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_semibold()
                                            .text_color(fg)
                                            .child(run.task_name.clone()),
                                    )
                                    .child(
                                        div()
                                            .px_2()
                                            .py_0p5()
                                            .rounded_sm()
                                            .bg(tint(status_color, 0.15))
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(status_color)
                                            .child(run.status_label.clone()),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .gap_1p5()
                                    .child(
                                        Button::new("log-modal-copy")
                                            .xsmall()
                                            .label("Copy Log")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.copy_log_reader_text(cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("log-modal-open-file")
                                            .xsmall()
                                            .label("Open .log")
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.open_log_file_external(&log_path, cx);
                                            })),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted_fg)
                            .child(format!("{} | {}", run.route, run.exit_summary)),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .child(
                                Button::new("log-filter-all")
                                    .xsmall()
                                    .selected(line_filter == LogLineFilter::All)
                                    .label(format!("All Lines ({total_lines})"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_log_reader_line_filter(LogLineFilter::All, cx);
                                    })),
                            )
                            .child(
                                Button::new("log-filter-issues")
                                    .xsmall()
                                    .selected(line_filter == LogLineFilter::IssuesOnly)
                                    .label(format!("Errors & Warnings ({issue_count})"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_log_reader_line_filter(
                                            LogLineFilter::IssuesOnly,
                                            cx,
                                        );
                                    })),
                            )
                            .child(
                                Button::new("log-filter-errors")
                                    .xsmall()
                                    .selected(line_filter == LogLineFilter::ErrorsOnly)
                                    .label(format!("Errors Only ({error_count})"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_log_reader_line_filter(
                                            LogLineFilter::ErrorsOnly,
                                            cx,
                                        );
                                    })),
                            ),
                    ),
            )
            .child(lines_col);
    } else {
        right_pane = right_pane.child(lines_col);
    }

    let modal_card = v_flex()
        .id("log-reader-modal-card")
        .w_full()
        .h_full()
        .max_w(px(1220.))
        .max_h(px(780.))
        .rounded_lg()
        .bg(bg)
        .border_1()
        .border_color(border_color)
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            cx.stop_propagation();
        })
        .child(
            // Modal Header
            h_flex()
                .justify_between()
                .gap_3()
                .px_4()
                .py_3()
                .bg(card_bg)
                .border_b_1()
                .border_color(border_color)
                .child(
                    v_flex()
                        .gap_1()
                        .child(
                            div()
                                .text_base()
                                .font_semibold()
                                .text_color(fg)
                                .child("In-App Log Reader"),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(
                                    div()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded_sm()
                                        .bg(tint(danger, 0.16))
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(danger)
                                        .child("Error"),
                                )
                                .child(
                                    div()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded_sm()
                                        .bg(tint(warning, 0.16))
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(warning)
                                        .child("Warning"),
                                )
                                .child(
                                    div()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded_sm()
                                        .bg(tint(success, 0.16))
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(success)
                                        .child("Success"),
                                )
                                .child(
                                    div()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded_sm()
                                        .bg(tint(info, 0.16))
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(info)
                                        .child("Section / Summary"),
                                ),
                        ),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("log-modal-open-folder")
                                .small()
                                .label("Open Logs Folder")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.open_logs_archive_folder(cx);
                                })),
                        )
                        .child(
                            Button::new("log-modal-close")
                                .small()
                                .label("Close")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.close_log_reader(cx);
                                })),
                        ),
                ),
        )
        .child(
            // Two-column body: Runs list on left, line-by-line viewer on right
            h_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(
                    v_flex()
                        .w(px(320.))
                        .h_full()
                        .border_r_1()
                        .border_color(border_color)
                        .child(
                            h_flex()
                                .gap_1()
                                .px_2()
                                .py_2()
                                .border_b_1()
                                .border_color(border_color)
                                .child(
                                    Button::new("log-runs-all")
                                        .xsmall()
                                        .selected(!failed_only)
                                        .label(format!("All Runs ({total_runs})"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.set_log_reader_failed_only(false, cx);
                                        })),
                                )
                                .child(
                                    Button::new("log-runs-failed")
                                        .xsmall()
                                        .selected(failed_only)
                                        .label(format!("Failed ({failed_runs})"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.set_log_reader_failed_only(true, cx);
                                        })),
                                ),
                        )
                        .child(runs_list),
                )
                .child(right_pane),
        );

    div()
        .id("log-reader-backdrop")
        .absolute()
        .inset_0()
        .bg(hsla(0., 0., 0., 0.62))
        .flex()
        .items_center()
        .justify_center()
        .p_6()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                this.close_log_reader(cx);
            }),
        )
        .child(modal_card)
}

use std::collections::HashMap;
use std::time::Duration;

use gpui_kit::component::{
    ActiveTheme as _, Selectable as _, Sizable as _, StyledExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    scroll::ScrollableElement as _,
    v_flex,
};
use gpui_kit::*;

use crate::robocopy::storage::{RunRecord, RunStatus};

use super::app::CopyForgeApp;
use super::log_reader_modal::tint;
use super::task_panel::{format_duration, format_size, truncate_tail};

/// Renders the persistent Run History & Log Archive tab inside the right sidebar.
pub fn render_history_panel(
    records: &[RunRecord],
    failed_only: bool,
    expanded_logs: &HashMap<String, String>,
    cx: &mut Context<CopyForgeApp>,
) -> impl IntoElement {
    let border_color = cx.theme().border;
    let bg = cx.theme().background;
    let card_bg = cx.theme().secondary;
    let fg = cx.theme().foreground;
    let muted_fg = cx.theme().muted_foreground;
    let success = cx.theme().success;
    let danger = cx.theme().danger;
    let warning = cx.theme().warning;

    let total_count = records.len();
    let failed_count = records
        .iter()
        .filter(|r| matches!(r.status, RunStatus::Failed) || !r.error_lines.is_empty())
        .count();

    let filtered: Vec<&RunRecord> = records
        .iter()
        .filter(|r| {
            if failed_only {
                matches!(r.status, RunStatus::Failed) || !r.error_lines.is_empty()
            } else {
                true
            }
        })
        .collect();

    let mut list = v_flex()
        .id("history-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scrollbar()
        .gap_3()
        .p_3();

    if filtered.is_empty() {
        let empty_msg = if total_count == 0 {
            "No archived runs yet. Finished, failed, and cancelled runs are saved here automatically with full .log files."
        } else {
            "No failed runs or runs with error highlights match this filter."
        };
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
                        .child("No Matching Runs"),
                )
                .child(div().text_xs().text_color(muted_fg).child(empty_msg)),
        );
    } else {
        for record in filtered {
            let rec_id = record.id.clone();
            let rec_id_log = record.id.clone();
            let rec_id_reader = record.id.clone();
            let rec_id_load = record.id.clone();
            let rec_id_del = record.id.clone();
            let log_path = record.log_file.clone();

            let (status_label, status_color) = match record.status {
                RunStatus::Completed => ("Completed", success),
                RunStatus::Failed => ("Failed", danger),
                RunStatus::Cancelled => ("Cancelled", warning),
            };

            let route_text = format!(
                "{} -> {}",
                truncate_tail(&record.config.normalized_source(), 22),
                truncate_tail(&record.config.normalized_destination(), 22)
            );
            let dur_text = format_duration(Duration::from_secs(record.duration_secs));
            let is_log_open = expanded_logs.contains_key(&rec_id);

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
                                .child(record.config.task_name.clone()),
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
                .child(
                    div()
                        .text_xs()
                        .text_color(muted_fg)
                        .child(format!("{} | Duration: {dur_text}", record.started_at)),
                )
                .child(div().text_xs().text_color(muted_fg).child(route_text))
                .child(
                    div()
                        .text_xs()
                        .text_color(fg)
                        .child(record.exit_summary.clone()),
                )
                .child(div().text_xs().text_color(muted_fg).child(
                    if record.config.fast_start && record.planned_files == 0 {
                        format!(
                            "Copied: {} files | {} (Fast Start)",
                            record.files_copied,
                            format_size(record.bytes_copied),
                        )
                    } else {
                        format!(
                            "Copied: {} / {} files | {} / {}",
                            record.files_copied,
                            record.planned_files,
                            format_size(record.bytes_copied),
                            format_size(record.planned_bytes)
                        )
                    },
                ));

            if !record.error_lines.is_empty() {
                let preview_count = record.error_lines.len().min(5);
                let mut err_text = record.error_lines[..preview_count].join("\n");
                if record.error_lines.len() > 5 {
                    err_text.push_str(&format!(
                        "\n... and {} more (open Full Log for details)",
                        record.error_lines.len() - 5
                    ));
                }

                card = card.child(
                    v_flex()
                        .gap_1()
                        .p_2()
                        .rounded_sm()
                        .bg(bg)
                        .border_1()
                        .border_color(danger)
                        .child(
                            div()
                                .text_xs()
                                .font_semibold()
                                .text_color(danger)
                                .child(format!("Detected Issues ({}):", record.error_lines.len())),
                        )
                        .child(div().text_xs().text_color(fg).child(err_text)),
                );
            }

            card = card.child(
                h_flex()
                    .gap_1p5()
                    .pt_1()
                    .child(
                        Button::new(SharedString::from(format!("hist-reader-{rec_id}")))
                            .xsmall()
                            .label("Log Reader")
                            .tooltip("Inspect this run line by line in the color-coded In-App Log Reader.")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open_log_reader(Some(rec_id_reader.clone()), cx);
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("hist-log-{rec_id}")))
                            .xsmall()
                            .label(if is_log_open {
                                "Hide Inline"
                            } else {
                                "Inline Log"
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_history_log(&rec_id_log, cx);
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("hist-open-file-{rec_id}")))
                            .xsmall()
                            .label("Open .log")
                            .tooltip("Open the archived .log file in your default text viewer.")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open_log_file_external(&log_path, cx);
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("hist-load-cfg-{rec_id}")))
                            .xsmall()
                            .primary()
                            .label("Load Config")
                            .tooltip("Restore this run's folders and options into the editor.")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.load_history_config(&rec_id_load, window, cx);
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("hist-del-{rec_id}")))
                            .xsmall()
                            .ghost()
                            .label("Delete")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.delete_history_entry(&rec_id_del, cx);
                            })),
                    ),
            );

            if let Some(full_log) = expanded_logs.get(&rec_id) {
                card = card.child(
                    div()
                        .id(SharedString::from(format!("hist-log-box-{rec_id}")))
                        .max_h(px(210.))
                        .overflow_y_scrollbar()
                        .p_2()
                        .rounded_sm()
                        .bg(bg)
                        .border_1()
                        .border_color(border_color)
                        .text_xs()
                        .text_color(muted_fg)
                        .child(full_log.clone()),
                );
            }

            list = list.child(card);
        }
    }

    v_flex()
        .flex_1()
        .min_h_0()
        .w_full()
        .child(
            h_flex()
                .justify_between()
                .gap_2()
                .px_3()
                .py_2()
                .border_b_1()
                .border_color(border_color)
                .child(
                    h_flex()
                        .gap_1()
                        .child(
                            Button::new("hist-filter-all")
                                .xsmall()
                                .selected(!failed_only)
                                .label(format!("All ({total_count})"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.set_history_failed_only(false, cx);
                                })),
                        )
                        .child(
                            Button::new("hist-filter-failed")
                                .xsmall()
                                .selected(failed_only)
                                .label(format!("Failed Only ({failed_count})"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.set_history_failed_only(true, cx);
                                })),
                        ),
                )
                .child(
                    Button::new("open-archive-folder")
                        .xsmall()
                        .label("Open Archive Folder")
                        .tooltip("Open %APPDATA%\\CopyForge\\logs in Explorer.")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.open_logs_archive_folder(cx);
                        })),
                ),
        )
        .child(list)
}

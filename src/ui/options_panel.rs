use std::collections::BTreeSet;

use gpui_kit::component::{
    ActiveTheme as _, Sizable as _, StyledExt as _,
    button::Button,
    checkbox::Checkbox,
    h_flex,
    input::{Input, InputState},
    tooltip::Tooltip,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::robocopy::options::{
    ALL_FLAGS, FlagCategory, RobocopyConfig, detected_logical_cores, recommended_mt_threads,
};

use super::app::CopyForgeApp;
use super::log_reader_modal::tint;

/// Renders collapsible Robocopy option categories with a Safety Legend, hover tooltips,
/// and CPU-aware performance/exclusion settings.
#[allow(clippy::too_many_arguments)]
pub fn render_options_panel(
    config: &RobocopyConfig,
    expanded_categories: &BTreeSet<FlagCategory>,
    perf_expanded: bool,
    mt_threads_input: &Entity<InputState>,
    retries_input: &Entity<InputState>,
    wait_seconds_input: &Entity<InputState>,
    exclude_dirs_input: &Entity<InputState>,
    exclude_files_input: &Entity<InputState>,
    cx: &mut Context<CopyForgeApp>,
) -> impl IntoElement {
    let border_color = cx.theme().border;
    let bg = cx.theme().background;
    let card_bg = cx.theme().secondary;
    let fg = cx.theme().foreground;
    let muted_fg = cx.theme().muted_foreground;
    let danger_color = cx.theme().danger;
    let warning_color = cx.theme().warning;
    let info_color = cx.theme().info;

    let logical_cores = detected_logical_cores();
    let rec_threads = recommended_mt_threads(logical_cores);
    let high_threads_threshold = (logical_cores * 2).max(8);

    let mut categories_col = v_flex().gap_2();

    for (idx, category) in FlagCategory::ALL.iter().copied().enumerate() {
        let specs: Vec<_> = ALL_FLAGS
            .iter()
            .filter(|spec| spec.category == category)
            .collect();
        let active_specs: Vec<_> = specs
            .iter()
            .copied()
            .filter(|spec| config.is_flag_enabled(spec.flag))
            .collect();
        let active_flags: Vec<&'static str> = active_specs.iter().map(|s| s.flag).collect();
        let has_active_danger = active_specs.iter().any(|s| s.destructive);
        let has_active_caution = active_specs.iter().any(|s| s.caution);

        let is_expanded = expanded_categories.contains(&category);
        let marker = if is_expanded { "[-]" } else { "[+]" };
        let summary = if active_flags.is_empty() {
            "0 active".to_string()
        } else {
            format!("{} active: {}", active_flags.len(), active_flags.join(" "))
        };
        let summary_color = if has_active_danger {
            danger_color
        } else if has_active_caution {
            warning_color
        } else if !active_flags.is_empty() {
            info_color
        } else {
            muted_fg
        };

        let mut section = v_flex()
            .gap_2()
            .p_3()
            .rounded_md()
            .bg(bg)
            .border_1()
            .border_color(if has_active_danger {
                danger_color
            } else if has_active_caution {
                warning_color
            } else {
                border_color
            })
            .child(
                div()
                    .id(SharedString::from(format!("cat-header-{idx}")))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_category_expanded(category, cx);
                    }))
                    .child(
                        h_flex()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(fg)
                                    .child(format!("{marker} {}", category.label())),
                            )
                            .child(
                                div()
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded_sm()
                                    .when(!active_flags.is_empty(), |el| {
                                        el.bg(tint(summary_color, 0.14))
                                    })
                                    .text_xs()
                                    .text_color(summary_color)
                                    .child(summary),
                            ),
                    ),
            );

        if is_expanded {
            let mut grid = div().grid().grid_cols(2).gap_2().w_full();
            for spec in specs {
                let checked = config.is_flag_enabled(spec.flag);
                let spec_id = spec.id;

                let checkbox = Checkbox::new(spec.id)
                    .checked(checked)
                    .label(spec.label)
                    .tooltip(spec.description)
                    .on_click(cx.listener(move |this, next_checked, _, cx| {
                        this.on_toggle_flag(spec_id, *next_checked, cx);
                    }));

                let mut item_box = h_flex()
                    .justify_between()
                    .items_center()
                    .gap_1p5()
                    .px_2()
                    .py_1()
                    .rounded_sm();

                if spec.destructive {
                    item_box = item_box
                        .border_1()
                        .border_l_2()
                        .border_color(danger_color)
                        .bg(if checked {
                            tint(danger_color, 0.16)
                        } else {
                            tint(danger_color, 0.05)
                        })
                        .child(checkbox)
                        .child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded_sm()
                                .bg(tint(danger_color, 0.20))
                                .text_xs()
                                .font_semibold()
                                .text_color(danger_color)
                                .child("DANGER"),
                        );
                } else if spec.caution {
                    item_box = item_box
                        .border_1()
                        .border_l_2()
                        .border_color(warning_color)
                        .bg(if checked {
                            tint(warning_color, 0.14)
                        } else {
                            tint(warning_color, 0.05)
                        })
                        .child(checkbox)
                        .child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded_sm()
                                .bg(tint(warning_color, 0.20))
                                .text_xs()
                                .font_semibold()
                                .text_color(warning_color)
                                .child("CAUTION"),
                        );
                } else {
                    item_box = item_box
                        .when(checked, |el| el.bg(tint(info_color, 0.08)))
                        .child(checkbox);
                }

                grid = grid.child(item_box);
            }
            section = section.child(grid);
        }

        categories_col = categories_col.child(section);
    }

    let perf_marker = if perf_expanded { "[-]" } else { "[+]" };
    let mut perf_parts = Vec::new();
    if config.enable_mt {
        perf_parts.push(format!("/MT:{}", config.mt_threads));
    }
    perf_parts.push(format!("/R:{}", config.retries));
    perf_parts.push(format!("/W:{}", config.wait_seconds));
    if !config.exclude_dirs.trim().is_empty() {
        perf_parts.push("/XD".to_string());
    }
    if !config.exclude_files.trim().is_empty() {
        perf_parts.push("/XF".to_string());
    }
    let perf_summary = perf_parts.join(" ");

    let mut perf_section = v_flex()
        .gap_2()
        .p_3()
        .rounded_md()
        .bg(bg)
        .border_1()
        .border_color(border_color)
        .child(
            div()
                .id("perf-header")
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.toggle_perf_expanded(cx);
                }))
                .child(
                    h_flex()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .font_semibold()
                                .text_color(fg)
                                .child(format!(
                                    "{perf_marker} Performance, Retries, and Exclusions"
                                )),
                        )
                        .child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded_sm()
                                .bg(tint(info_color, 0.14))
                                .text_xs()
                                .text_color(info_color)
                                .child(perf_summary),
                        ),
                ),
        );

    if perf_expanded {
        perf_section = perf_section
            .child(
                // CPU-aware thread advisor strip
                h_flex()
                    .justify_between()
                    .gap_2()
                    .px_2p5()
                    .py_1p5()
                    .rounded_sm()
                    .bg(tint(info_color, 0.10))
                    .border_1()
                    .border_color(tint(info_color, 0.45))
                    .child(
                        div()
                            .text_xs()
                            .text_color(info_color)
                            .child(format!(
                                "Detected CPU: {logical_cores} logical threads | Recommended /MT:{rec_threads} for this PC"
                            )),
                    )
                    .child(
                        Button::new("auto-mt-btn")
                            .xsmall()
                            .label(format!("Auto (/MT:{rec_threads})"))
                            .tooltip("Apply the CPU-recommended Robocopy thread count for this machine.")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.apply_recommended_mt(window, cx);
                            })),
                    ),
            )
            .when(
                config.enable_mt && (config.mt_threads as usize) > high_threads_threshold,
                |sec| {
                    sec.child(
                        div()
                            .px_2p5()
                            .py_1p5()
                            .rounded_sm()
                            .bg(tint(warning_color, 0.12))
                            .border_1()
                            .border_color(warning_color)
                            .text_xs()
                            .text_color(warning_color)
                            .child(format!(
                                "Warning: /MT:{} is high for a {logical_cores}-thread CPU - may slow older drives or cause system stutter.",
                                config.mt_threads
                            )),
                    )
                },
            )
            .child(
                h_flex()
                    .gap_3()
                    .items_end()
                    .child(
                        v_flex()
                            .gap_1()
                            .w(px(170.))
                            .child(
                                Checkbox::new("enable-mt")
                                    .checked(config.enable_mt)
                                    .label("/MT Threads")
                                    .tooltip("Enable multi-threaded copying (/MT:1 to /MT:128) for faster transfers.")
                                    .on_click(cx.listener(|this, checked, _, cx| {
                                        this.on_toggle_mt(*checked, cx);
                                    })),
                            )
                            .child(
                                div()
                                    .id("mt-threads-wrap")
                                    .tooltip(|window, cx| {
                                        Tooltip::new(
                                            "Number of parallel copy threads (1 to 128). Default is tuned to your CPU.",
                                        )
                                        .build(window, cx)
                                    })
                                    .child(
                                        Input::new(mt_threads_input)
                                            .small()
                                            .disabled(!config.enable_mt),
                                    ),
                            ),
                    )
                    .child(
                        v_flex()
                            .gap_1()
                            .w(px(140.))
                            .child(div().text_xs().text_color(muted_fg).child("/R Retries"))
                            .child(
                                div()
                                    .id("retries-wrap")
                                    .tooltip(|window, cx| {
                                        Tooltip::new(
                                            "Number of retries on failed copies (/R:n). Default is 2.",
                                        )
                                        .build(window, cx)
                                    })
                                    .child(Input::new(retries_input).small()),
                            ),
                    )
                    .child(
                        v_flex()
                            .gap_1()
                            .w(px(140.))
                            .child(div().text_xs().text_color(muted_fg).child("/W Wait (sec)"))
                            .child(
                                div()
                                    .id("wait-seconds-wrap")
                                    .tooltip(|window, cx| {
                                        Tooltip::new(
                                            "Wait time between retries in seconds (/W:n). Default is 2.",
                                        )
                                        .build(window, cx)
                                    })
                                    .child(Input::new(wait_seconds_input).small()),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .gap_3()
                    .w_full()
                    .child(
                        v_flex()
                            .flex_1()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted_fg)
                                    .child("/XD Exclude Directories (space or comma separated)"),
                            )
                            .child(
                                div()
                                    .id("exclude-dirs-wrap")
                                    .tooltip(|window, cx| {
                                        Tooltip::new(
                                            "Directory names or paths to exclude (/XD), e.g. node_modules target .git",
                                        )
                                        .build(window, cx)
                                    })
                                    .child(Input::new(exclude_dirs_input).small().cleanable(true)),
                            ),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted_fg)
                                    .child("/XF Exclude Files (space or comma separated)"),
                            )
                            .child(
                                div()
                                    .id("exclude-files-wrap")
                                    .tooltip(|window, cx| {
                                        Tooltip::new(
                                            "File names or wildcards to exclude (/XF), e.g. *.tmp Thumbs.db *.log",
                                        )
                                        .build(window, cx)
                                    })
                                    .child(Input::new(exclude_files_input).small().cleanable(true)),
                            ),
                    ),
            );
    }

    v_flex()
        .gap_2p5()
        .p_3p5()
        .rounded_lg()
        .bg(card_bg)
        .border_1()
        .border_color(border_color)
        .child(
            h_flex()
                .justify_between()
                .gap_2()
                .child(
                    v_flex()
                        .gap_0p5()
                        .child(
                            div()
                                .text_base()
                                .font_semibold()
                                .text_color(fg)
                                .child("Robocopy Options"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted_fg)
                                .child("Click any category header to expand/collapse. Hover checkboxes for flag details."),
                        ),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("expand-all-cats")
                                .xsmall()
                                .label("Expand All")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.expand_all_categories(cx);
                                })),
                        )
                        .child(
                            Button::new("collapse-all-cats")
                                .xsmall()
                                .label("Collapse All")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.collapse_all_categories(cx);
                                })),
                        )
                        .child(
                            Button::new("reset-option-defaults")
                                .xsmall()
                                .label("Reset Defaults")
                                .tooltip("Reset flags, threads, retries, exclusions, and Fast Start to defaults (keeps folders).")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.reset_option_defaults(window, cx);
                                })),
                        ),
                ),
        )
        .child(
            // Safety Legend explaining why dangerous and caution options are highlighted
            v_flex()
                .gap_1()
                .px_2p5()
                .py_2()
                .rounded_md()
                .bg(bg)
                .border_1()
                .border_color(border_color)
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded_sm()
                                .bg(tint(danger_color, 0.18))
                                .text_xs()
                                .font_semibold()
                                .text_color(danger_color)
                                .child("DANGER"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(fg)
                                .child("Deletes extra destination files (/MIR, /PURGE) or deletes source files after copy (/MOV, /MOVE). Test with /L first."),
                        ),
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
                                .bg(tint(warning_color, 0.18))
                                .text_xs()
                                .font_semibold()
                                .text_color(warning_color)
                                .child("CAUTION"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(fg)
                                .child("Overwrites NTFS permissions/ACLs or requires Administrator Backup privileges (/COPYALL, /SEC, /B, /ZB)."),
                        ),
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
                                .bg(tint(info_color, 0.18))
                                .text_xs()
                                .font_semibold()
                                .text_color(info_color)
                                .child("SAFE"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted_fg)
                                .child("Standard additive copy, symlink, timestamp, or filter options."),
                        ),
                ),
        )
        .child(categories_col)
        .child(perf_section)
}

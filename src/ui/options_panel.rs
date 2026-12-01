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

use crate::robocopy::options::{ALL_FLAGS, FlagCategory, RobocopyConfig};

use super::app::CopyForgeApp;

/// Renders collapsible Robocopy option categories with hover tooltips and performance/exclusion settings.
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
    let primary = cx.theme().primary;

    let mut categories_col = v_flex().gap_2();

    for (idx, category) in FlagCategory::ALL.iter().copied().enumerate() {
        let specs: Vec<_> = ALL_FLAGS
            .iter()
            .filter(|spec| spec.category == category)
            .collect();
        let active_flags: Vec<&'static str> = specs
            .iter()
            .filter(|spec| config.is_flag_enabled(spec.flag))
            .map(|spec| spec.flag)
            .collect();

        let is_expanded = expanded_categories.contains(&category);
        let marker = if is_expanded { "[-]" } else { "[+]" };
        let summary = if active_flags.is_empty() {
            "0 active".to_string()
        } else {
            format!("{} active: {}", active_flags.len(), active_flags.join(" "))
        };
        let summary_color = if active_flags.is_empty() {
            muted_fg
        } else {
            primary
        };

        let mut section = v_flex()
            .gap_2()
            .p_3()
            .rounded_md()
            .bg(bg)
            .border_1()
            .border_color(border_color)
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
                            .child(div().text_xs().text_color(summary_color).child(summary)),
                    ),
            );

        if is_expanded {
            let mut grid = div().grid().grid_cols(2).gap_2().w_full();
            for spec in specs {
                let checked = config.is_flag_enabled(spec.flag);
                let spec_id = spec.id;
                let mut label_text = spec.label.to_string();
                if spec.destructive {
                    label_text.push_str(" [!]");
                }

                let checkbox = Checkbox::new(spec.id)
                    .checked(checked)
                    .label(label_text)
                    .tooltip(spec.description)
                    .on_click(cx.listener(move |this, next_checked, _, cx| {
                        this.on_toggle_flag(spec_id, *next_checked, cx);
                    }));

                let item_box = div()
                    .p_1()
                    .rounded_sm()
                    .when(spec.destructive && checked, |d| {
                        d.border_1().border_color(danger_color)
                    })
                    .child(checkbox);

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
                        .child(div().text_xs().text_color(primary).child(perf_summary)),
                ),
        );

    if perf_expanded {
        perf_section = perf_section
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
                                            "Number of parallel copy threads (1 to 128). Default is 16.",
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
        .gap_3()
        .p_4()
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
                        ),
                ),
        )
        .child(categories_col)
        .child(perf_section)
}

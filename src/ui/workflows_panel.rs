use gpui_kit::component::{
    ActiveTheme as _, Sizable as _, StyledExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputState},
    tooltip::Tooltip,
    v_flex,
};
use gpui_kit::*;

use crate::robocopy::options::BUILTIN_TEMPLATES;
use crate::robocopy::storage::SavedProfile;

use super::app::CopyForgeApp;
use super::log_reader_modal::tint;
use super::task_panel::truncate_tail;

/// Renders the collapsible Saved Workflows manager and Built-in Templates guide.
pub fn render_workflows_panel(
    profiles: &[SavedProfile],
    profile_name_input: &Entity<InputState>,
    workflows_expanded: bool,
    templates_expanded: bool,
    cx: &mut Context<CopyForgeApp>,
) -> impl IntoElement {
    let border_color = cx.theme().border;
    let bg = cx.theme().background;
    let card_bg = cx.theme().secondary;
    let fg = cx.theme().foreground;
    let muted_fg = cx.theme().muted_foreground;
    let info = cx.theme().info;
    let success = cx.theme().success;
    let danger = cx.theme().danger;
    let warning = cx.theme().warning;

    let panel_marker = if workflows_expanded { "[-]" } else { "[+]" };
    let header_summary = format!(
        "{} saved | {} templates",
        profiles.len(),
        BUILTIN_TEMPLATES.len()
    );

    let mut card = v_flex()
        .gap_2p5()
        .p_3p5()
        .rounded_lg()
        .bg(card_bg)
        .border_1()
        .border_color(border_color)
        .child(
            div()
                .id("toggle-workflows-panel")
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.toggle_workflows_expanded(cx);
                }))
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
                                        .child(format!("{panel_marker} Workflows and Templates")),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(muted_fg)
                                        .child("Save recurring folder + option profiles or apply a built-in template."),
                                ),
                        )
                        .child(
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded_sm()
                                .bg(tint(info, 0.14))
                                .text_xs()
                                .font_semibold()
                                .text_color(info)
                                .child(header_summary),
                        ),
                ),
        );

    if !workflows_expanded {
        return card;
    }

    let mut profiles_list = v_flex().gap_1p5();
    if profiles.is_empty() {
        profiles_list = profiles_list.child(
            div()
                .text_xs()
                .text_color(muted_fg)
                .child("No saved workflows yet. Configure folders and options below, enter a workflow name, and click Save Workflow."),
        );
    } else {
        for profile in profiles {
            let profile_id = profile.id.clone();
            let profile_id_run = profile.id.clone();
            let profile_id_del = profile.id.clone();

            let src_disp = if profile.config.normalized_source().is_empty() {
                "<unset>".to_string()
            } else {
                truncate_tail(&profile.config.normalized_source(), 28)
            };
            let dst_disp = if profile.config.normalized_destination().is_empty() {
                "<unset>".to_string()
            } else {
                truncate_tail(&profile.config.normalized_destination(), 28)
            };

            profiles_list = profiles_list.child(
                h_flex()
                    .justify_between()
                    .gap_2()
                    .p_2()
                    .rounded_md()
                    .bg(bg)
                    .border_1()
                    .border_color(border_color)
                    .border_l_2()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_0p5()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(fg)
                                            .child(profile.name.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(muted_fg)
                                            .child(format!("(updated {})", profile.updated_at)),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted_fg)
                                    .child(format!("{src_disp} -> {dst_disp}")),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .child(
                                Button::new(SharedString::from(format!("load-wf-{}", profile.id)))
                                    .xsmall()
                                    .label("Load")
                                    .tooltip("Load this workflow's folders, task name, and options.")
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.load_saved_profile(&profile_id, window, cx);
                                    })),
                            )
                            .child(
                                Button::new(SharedString::from(format!("run-wf-{}", profile.id)))
                                    .xsmall()
                                    .primary()
                                    .label("Run")
                                    .tooltip("Load this workflow and start the Robocopy task immediately.")
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.run_saved_profile(&profile_id_run, window, cx);
                                    })),
                            )
                            .child(
                                Button::new(SharedString::from(format!("del-wf-{}", profile.id)))
                                    .xsmall()
                                    .ghost()
                                    .label("Delete")
                                    .tooltip("Remove this saved workflow.")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.delete_saved_profile(&profile_id_del, cx);
                                    })),
                            ),
                    ),
            );
        }
    }

    let templates_marker = if templates_expanded { "[-]" } else { "[+]" };
    let mut templates_section = v_flex()
        .gap_2()
        .p_3()
        .rounded_md()
        .border_1()
        .border_color(border_color)
        .child(
            div()
                .id("toggle-builtin-templates")
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.toggle_templates_expanded(cx);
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
                                    "{templates_marker} Built-in Templates (When to Use)"
                                )),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted_fg)
                                .child("Click a template to apply its flags"),
                        ),
                ),
        );

    if templates_expanded {
        let mut grid = div().grid().grid_cols(3).gap_2().w_full();
        for tpl in BUILTIN_TEMPLATES {
            let tpl_id = tpl.id;
            let (accent, badge_text, card_fill, card_border) = if tpl.destructive {
                (danger, "DANGER", tint(danger, 0.10), danger)
            } else {
                match tpl.id {
                    "dry_run" => (warning, "PREVIEW", tint(warning, 0.08), border_color),
                    "nas_samba" => (info, "NETWORK", bg, border_color),
                    "large_media" => (info, "LARGE I/O", bg, border_color),
                    _ => (success, "SAFE", bg, border_color),
                }
            };

            grid = grid.child(
                div()
                    .id(SharedString::from(format!("tpl-card-{tpl_id}")))
                    .cursor_pointer()
                    .p_2()
                    .rounded_md()
                    .bg(card_fill)
                    .border_1()
                    .border_color(card_border)
                    .border_l_2()
                    .tooltip(|window, cx| {
                        Tooltip::new(
                            "Click to apply this template's Robocopy options (keeps your folders).",
                        )
                        .build(window, cx)
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.apply_builtin_template(tpl_id, window, cx);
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
                                            .text_color(accent)
                                            .child(tpl.name),
                                    )
                                    .child(
                                        div()
                                            .px_1p5()
                                            .rounded_sm()
                                            .bg(tint(accent, 0.16))
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(accent)
                                            .child(badge_text),
                                    ),
                            )
                            .child(div().text_xs().text_color(fg).child(tpl.summary_flags))
                            .child(div().text_xs().text_color(muted_fg).child(tpl.when_to_use)),
                    ),
            );
        }
        templates_section = templates_section.child(grid);
    }

    card = card
        .child(
            h_flex()
                .gap_2()
                .w_full()
                .child(div().flex_1().child(Input::new(profile_name_input).small()))
                .child(
                    Button::new("save-workflow-btn")
                        .small()
                        .primary()
                        .label("Save Workflow")
                        .tooltip(
                            "Save current Source, Destination, and options as a reusable workflow.",
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.save_current_profile(window, cx);
                        })),
                ),
        )
        .child(profiles_list)
        .child(templates_section);

    card
}

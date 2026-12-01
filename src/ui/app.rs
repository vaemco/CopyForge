use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use chrono::Local;
use gpui_kit::component::{
    ActiveTheme as _, Selectable as _, Sizable as _, StyledExt as _, Theme, ThemeMode,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    h_flex,
    input::{Input, InputEvent, InputState},
    scroll::ScrollableElement as _,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::robocopy::options::{
    FlagCategory, RobocopyConfig, default_mt_threads, robocopy_exit_code_description,
};
use crate::robocopy::runner::{TaskEvent, TaskPhase, spawn_robocopy_task};
use crate::robocopy::script::{generate_powershell_script, launch_in_powershell, save_script};
use crate::robocopy::storage::{
    self, FavoriteFolder, RunRecord, RunStatus, SavedProfile, extract_error_highlights,
};

use super::log_reader_modal::{
    LogLineFilter, LogRunStatusKind, LogRunSummary, render_log_reader_modal, tint,
};
use super::options_panel::render_options_panel;
use super::task_panel::{TaskItem, render_task_panel, truncate_tail};
use super::workflows_panel::render_workflows_panel;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PreviewMode {
    Hidden,
    Command,
    PowerShell,
}

/// Resolves the nearest existing directory from a user-entered path, falling back to an alternate path or home dir.
fn resolve_initial_directory(primary: &str, fallback: &str) -> PathBuf {
    for raw in [primary, fallback] {
        let normalized = RobocopyConfig::normalize_windows_path(raw);
        if normalized.is_empty() {
            continue;
        }
        let mut cursor = Some(Path::new(&normalized));
        while let Some(path) = cursor {
            if path.is_dir() {
                return path.to_path_buf();
            }
            cursor = path.parent();
        }
    }

    dirs::home_dir()
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("C:\\"))
}

/// Root application view holding form inputs, workflows, collapsible options, active tasks, and archived history.
pub struct CopyForgeApp {
    config: RobocopyConfig,
    task_name_input: Entity<InputState>,
    source_input: Entity<InputState>,
    destination_input: Entity<InputState>,
    mt_threads_input: Entity<InputState>,
    retries_input: Entity<InputState>,
    wait_seconds_input: Entity<InputState>,
    exclude_dirs_input: Entity<InputState>,
    exclude_files_input: Entity<InputState>,
    profile_name_input: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
    preview_mode: PreviewMode,
    status_banner: Option<(String, bool)>,
    is_dark: bool,
    expanded_categories: BTreeSet<FlagCategory>,
    perf_expanded: bool,
    workflows_expanded: bool,
    templates_expanded: bool,
    #[cfg(feature = "demo-screenshots")]
    demo_hide_top_cards: bool,
    saved_profiles: Vec<SavedProfile>,
    favorite_folders: Vec<FavoriteFolder>,
    history_records: Vec<RunRecord>,
    sidebar_tab: usize,
    history_failed_only: bool,
    expanded_history_logs: HashMap<String, String>,
    log_reader_open: bool,
    log_reader_selected_id: Option<String>,
    log_reader_text: String,
    log_reader_failed_only: bool,
    log_reader_line_filter: LogLineFilter,
    tasks: Vec<TaskItem>,
    next_task_id: u64,
    event_tx: mpsc::Sender<TaskEvent>,
    event_rx: mpsc::Receiver<TaskEvent>,
    ticker_running: bool,
}

impl CopyForgeApp {
    /// Initializes persistent input entities, saved workflows, and run history for the main window.
    pub fn new(is_dark: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let config = RobocopyConfig::default();

        let task_name_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Backup task name")
                .default_value(config.task_name.clone())
        });
        let source_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Source folder path (e.g. C:\\Projects\\Example)")
        });
        let destination_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Destination folder path (e.g. D:\\Backups\\Example)")
        });
        let mt_threads_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("16")
                .default_value(config.mt_threads.to_string())
        });
        let retries_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("2")
                .default_value(config.retries.to_string())
        });
        let wait_seconds_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("2")
                .default_value(config.wait_seconds.to_string())
        });
        let exclude_dirs_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("e.g. node_modules target .git"));
        let exclude_files_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("e.g. *.tmp Thumbs.db"));
        let profile_name_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Workflow name (e.g. NAS Backup)"));

        let subscriptions = vec![
            cx.subscribe(&task_name_input, |this, state, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.config.task_name = state.read(cx).value().to_string();
                    cx.notify();
                }
            }),
            cx.subscribe(&source_input, |this, state, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.config.source = state.read(cx).value().to_string();
                    cx.notify();
                }
            }),
            cx.subscribe(&destination_input, |this, state, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.config.destination = state.read(cx).value().to_string();
                    cx.notify();
                }
            }),
            cx.subscribe(&mt_threads_input, |this, state, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let raw = state.read(cx).value();
                    if let Ok(parsed) = raw.trim().parse::<u16>() {
                        this.config.mt_threads = parsed.clamp(1, 128);
                    }
                    cx.notify();
                }
            }),
            cx.subscribe(&retries_input, |this, state, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let raw = state.read(cx).value();
                    if let Ok(parsed) = raw.trim().parse::<u32>() {
                        this.config.retries = parsed;
                    }
                    cx.notify();
                }
            }),
            cx.subscribe(
                &wait_seconds_input,
                |this, state, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        let raw = state.read(cx).value();
                        if let Ok(parsed) = raw.trim().parse::<u32>() {
                            this.config.wait_seconds = parsed;
                        }
                        cx.notify();
                    }
                },
            ),
            cx.subscribe(
                &exclude_dirs_input,
                |this, state, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.config.exclude_dirs = state.read(cx).value().to_string();
                        cx.notify();
                    }
                },
            ),
            cx.subscribe(
                &exclude_files_input,
                |this, state, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.config.exclude_files = state.read(cx).value().to_string();
                        cx.notify();
                    }
                },
            ),
        ];

        let mut expanded_categories = BTreeSet::new();
        expanded_categories.insert(FlagCategory::CopyBehavior);
        expanded_categories.insert(FlagCategory::LinksAndJunctions);

        let saved_profiles = storage::load_profiles();
        let favorite_folders = storage::load_favorites();
        let history_records = storage::load_history();

        let (event_tx, event_rx) = mpsc::channel();

        #[allow(unused_mut)]
        let mut app = Self {
            config,
            task_name_input,
            source_input,
            destination_input,
            mt_threads_input,
            retries_input,
            wait_seconds_input,
            exclude_dirs_input,
            exclude_files_input,
            profile_name_input,
            _subscriptions: subscriptions,
            preview_mode: PreviewMode::Command,
            status_banner: None,
            is_dark,
            expanded_categories,
            perf_expanded: true,
            workflows_expanded: true,
            templates_expanded: true,
            #[cfg(feature = "demo-screenshots")]
            demo_hide_top_cards: false,
            saved_profiles,
            favorite_folders,
            history_records,
            sidebar_tab: 0,
            history_failed_only: false,
            expanded_history_logs: HashMap::new(),
            log_reader_open: false,
            log_reader_selected_id: None,
            log_reader_text: String::new(),
            log_reader_failed_only: false,
            log_reader_line_filter: LogLineFilter::All,
            tasks: Vec::new(),
            next_task_id: 1,
            event_tx,
            event_rx,
            ticker_running: false,
        };

        #[cfg(feature = "demo-screenshots")]
        app.apply_demo_view_if_set(window, cx);

        app
    }

    #[cfg(feature = "demo-screenshots")]
    fn apply_demo_view_if_set(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = std::env::var("COPYFORGE_DEMO_VIEW").unwrap_or_else(|_| "overview".to_string());
        self.config.task_name = "Nightly Project Sync".to_string();
        self.config.source = r"C:\Projects\MyApp".to_string();
        self.config.destination = r"D:\Backups\MyApp".to_string();

        match view.as_str() {
            "options" => {
                self.demo_hide_top_cards = true;
                self.workflows_expanded = false;
                self.expanded_categories.clear();
                self.expanded_categories.insert(FlagCategory::CopyBehavior);
                self.expanded_categories
                    .insert(FlagCategory::AttributesAndSecurity);
                self.perf_expanded = true;
                self.config.toggle_flag("flag_mir", true);
                self.config.toggle_flag("flag_copyall", true);
                self.preview_mode = PreviewMode::Hidden;
            }
            "logs" => {
                self.sidebar_tab = 1;
                self.sync_all_inputs(window, cx);
                self.open_log_reader(None, cx);
                return;
            }
            _ => {
                self.workflows_expanded = true;
                self.templates_expanded = true;
                self.preview_mode = PreviewMode::Command;
                self.sidebar_tab = 1;
            }
        }

        self.sync_all_inputs(window, cx);
    }

    /// Synchronizes all input widgets with `self.config` after loading a template, workflow, or history entry.
    fn sync_all_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let task_name = self.config.task_name.clone();
        let source = self.config.source.clone();
        let destination = self.config.destination.clone();
        let mt = self.config.mt_threads.to_string();
        let retries = self.config.retries.to_string();
        let wait = self.config.wait_seconds.to_string();
        let xd = self.config.exclude_dirs.clone();
        let xf = self.config.exclude_files.clone();

        self.task_name_input
            .update(cx, |s, cx| s.set_value(task_name, window, cx));
        self.source_input
            .update(cx, |s, cx| s.set_value(source, window, cx));
        self.destination_input
            .update(cx, |s, cx| s.set_value(destination, window, cx));
        self.mt_threads_input
            .update(cx, |s, cx| s.set_value(mt, window, cx));
        self.retries_input
            .update(cx, |s, cx| s.set_value(retries, window, cx));
        self.wait_seconds_input
            .update(cx, |s, cx| s.set_value(wait, window, cx));
        self.exclude_dirs_input
            .update(cx, |s, cx| s.set_value(xd, window, cx));
        self.exclude_files_input
            .update(cx, |s, cx| s.set_value(xf, window, cx));
    }

    pub fn on_toggle_flag(&mut self, id: &str, checked: bool, cx: &mut Context<Self>) {
        self.config.toggle_flag(id, checked);
        cx.notify();
    }

    pub fn on_toggle_mt(&mut self, checked: bool, cx: &mut Context<Self>) {
        self.config.enable_mt = checked;
        cx.notify();
    }

    pub fn on_toggle_fast_start(&mut self, checked: bool, cx: &mut Context<Self>) {
        self.config.fast_start = checked;
        cx.notify();
    }

    pub fn enable_dry_run_flag(&mut self, cx: &mut Context<Self>) {
        self.config.toggle_flag("flag_l", true);
        self.status_banner = Some((
            "Enabled /L (Dry run) preview mode. No files will be modified.".to_string(),
            false,
        ));
        cx.notify();
    }

    pub fn reset_option_defaults(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.config.reset_defaults();
        self.sync_all_inputs(window, cx);
        self.status_banner = Some((
            "Reset flags, threads, retries, exclusions, and Fast Start to defaults.".to_string(),
            false,
        ));
        cx.notify();
    }

    pub fn dismiss_status_banner(&mut self, cx: &mut Context<Self>) {
        self.status_banner = None;
        cx.notify();
    }

    pub fn toggle_category_expanded(&mut self, category: FlagCategory, cx: &mut Context<Self>) {
        if !self.expanded_categories.remove(&category) {
            self.expanded_categories.insert(category);
        }
        cx.notify();
    }

    pub fn expand_all_categories(&mut self, cx: &mut Context<Self>) {
        for cat in FlagCategory::ALL {
            self.expanded_categories.insert(cat);
        }
        self.perf_expanded = true;
        cx.notify();
    }

    pub fn collapse_all_categories(&mut self, cx: &mut Context<Self>) {
        self.expanded_categories.clear();
        self.perf_expanded = false;
        cx.notify();
    }

    pub fn toggle_perf_expanded(&mut self, cx: &mut Context<Self>) {
        self.perf_expanded = !self.perf_expanded;
        cx.notify();
    }

    pub fn toggle_workflows_expanded(&mut self, cx: &mut Context<Self>) {
        self.workflows_expanded = !self.workflows_expanded;
        cx.notify();
    }

    pub fn toggle_templates_expanded(&mut self, cx: &mut Context<Self>) {
        self.templates_expanded = !self.templates_expanded;
        cx.notify();
    }

    pub fn apply_recommended_mt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rec = default_mt_threads();
        self.config.enable_mt = true;
        self.config.mt_threads = rec;
        self.mt_threads_input
            .update(cx, |s, cx| s.set_value(rec.to_string(), window, cx));
        self.status_banner = Some((
            format!("Set multi-threading to CPU-recommended /MT:{rec}."),
            false,
        ));
        cx.notify();
    }

    pub fn save_favorite_folder(&mut self, is_source: bool, cx: &mut Context<Self>) {
        let raw_path = if is_source {
            self.config.source.clone()
        } else {
            self.config.destination.clone()
        };
        match storage::upsert_favorite(&mut self.favorite_folders, None, &raw_path) {
            Ok(label) => {
                self.status_banner = Some((format!("Pinned favorite folder '{label}'."), false));
            }
            Err(err) => {
                self.status_banner = Some((err, true));
            }
        }
        cx.notify();
    }

    pub fn apply_favorite_folder(
        &mut self,
        path: &str,
        is_source: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path_owned = path.to_string();
        if is_source {
            self.config.source = path_owned.clone();
            self.source_input
                .update(cx, |s, cx| s.set_value(path_owned, window, cx));
        } else {
            self.config.destination = path_owned.clone();
            self.destination_input
                .update(cx, |s, cx| s.set_value(path_owned, window, cx));
        }
        cx.notify();
    }

    pub fn delete_favorite_folder(&mut self, id: &str, cx: &mut Context<Self>) {
        match storage::delete_favorite(&mut self.favorite_folders, id) {
            Ok(()) => {
                self.status_banner = Some(("Removed pinned favorite folder.".to_string(), false));
            }
            Err(err) => {
                self.status_banner = Some((err, true));
            }
        }
        cx.notify();
    }

    pub fn apply_builtin_template(
        &mut self,
        template_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.config.apply_template(template_id);
        self.sync_all_inputs(window, cx);
        self.status_banner = Some((format!("Applied template '{template_id}'."), false));
        cx.notify();
    }

    pub fn save_current_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entered = self.profile_name_input.read(cx).value().trim().to_string();
        let name = if entered.is_empty() {
            let fallback = self.config.task_name.trim().to_string();
            if fallback.is_empty() {
                "Custom workflow".to_string()
            } else {
                fallback
            }
        } else {
            entered
        };

        match storage::upsert_profile(&mut self.saved_profiles, name.clone(), self.config.clone()) {
            Ok(()) => {
                self.profile_name_input
                    .update(cx, |state, cx| state.set_value(String::new(), window, cx));
                self.status_banner = Some((format!("Saved workflow '{name}'."), false));
            }
            Err(err) => {
                self.status_banner = Some((err, true));
            }
        }
        cx.notify();
    }

    pub fn load_saved_profile(
        &mut self,
        profile_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(profile) = self
            .saved_profiles
            .iter()
            .find(|p| p.id == profile_id)
            .cloned()
        else {
            return;
        };
        self.config = profile.config;
        self.sync_all_inputs(window, cx);
        self.status_banner = Some((format!("Loaded workflow '{}'.", profile.name), false));
        cx.notify();
    }

    pub fn run_saved_profile(
        &mut self,
        profile_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(profile) = self
            .saved_profiles
            .iter()
            .find(|p| p.id == profile_id)
            .cloned()
        else {
            return;
        };
        self.config = profile.config.clone();
        self.sync_all_inputs(window, cx);
        self.start_task_with_config(profile.config, cx);
    }

    pub fn delete_saved_profile(&mut self, profile_id: &str, cx: &mut Context<Self>) {
        match storage::delete_profile(&mut self.saved_profiles, profile_id) {
            Ok(()) => {
                self.status_banner = Some(("Deleted saved workflow.".to_string(), false));
            }
            Err(err) => {
                self.status_banner = Some((err, true));
            }
        }
        cx.notify();
    }

    /// Opens native Windows folder picker pre-positioned in the currently typed folder (or nearest parent).
    fn browse_folder(&mut self, is_source: bool, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = if is_source {
            "Select Source Folder"
        } else {
            "Select Destination Folder"
        };

        let start_dir = if is_source {
            resolve_initial_directory(&self.config.source, &self.config.destination)
        } else {
            resolve_initial_directory(&self.config.destination, &self.config.source)
        };

        let input_entity = if is_source {
            self.source_input.clone()
        } else {
            self.destination_input.clone()
        };

        let pick_task = cx.background_executor().spawn(async move {
            rfd::FileDialog::new()
                .set_title(prompt)
                .set_directory(&start_dir)
                .pick_folder()
        });

        cx.spawn_in(window, async move |this, window| {
            let selected = pick_task.await?;
            let path_str = selected.to_string_lossy().to_string();

            window
                .update(|window, cx| {
                    input_entity.update(cx, |state, cx| {
                        state.set_value(path_str.clone(), window, cx);
                    });
                    let _ = this.update(cx, |app, cx| {
                        if is_source {
                            app.config.source = path_str;
                        } else {
                            app.config.destination = path_str;
                        }
                        app.status_banner = None;
                        cx.notify();
                    });
                })
                .ok()?;

            Some(())
        })
        .detach();
    }

    fn swap_folders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let old_src = self.config.source.clone();
        let old_dst = self.config.destination.clone();
        self.config.source = old_dst.clone();
        self.config.destination = old_src.clone();

        self.source_input.update(cx, |state, cx| {
            state.set_value(old_dst, window, cx);
        });
        self.destination_input.update(cx, |state, cx| {
            state.set_value(old_src, window, cx);
        });
        cx.notify();
    }

    fn save_ps1_script(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let script = generate_powershell_script(&self.config);
        let start_dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));

        let save_task = cx.background_executor().spawn(async move {
            rfd::FileDialog::new()
                .set_title("Save PowerShell Copy Script")
                .set_directory(&start_dir)
                .set_file_name("copyforge_task.ps1")
                .add_filter("PowerShell Script", &["ps1"])
                .save_file()
        });

        cx.spawn_in(window, async move |this, window| {
            let target_path = save_task.await?;
            let result = save_script(&target_path, &script);

            window
                .update(|_, cx| {
                    let _ = this.update(cx, |app, cx| {
                        match result {
                            Ok(()) => {
                                app.status_banner = Some((
                                    format!("Saved PowerShell script to {}", target_path.display()),
                                    false,
                                ));
                            }
                            Err(err) => {
                                app.status_banner = Some((
                                    format!("Failed to save PowerShell script: {err}"),
                                    true,
                                ));
                            }
                        }
                        cx.notify();
                    });
                })
                .ok()?;

            Some(())
        })
        .detach();
    }

    fn copy_command_preview(&mut self, cx: &mut Context<Self>) {
        let cmd = self.config.command_preview();
        cx.write_to_clipboard(ClipboardItem::new_string(cmd));
        self.status_banner = Some(("Copied Robocopy command to clipboard.".to_string(), false));
        cx.notify();
    }

    fn copy_ps1_script(&mut self, cx: &mut Context<Self>) {
        let script = generate_powershell_script(&self.config);
        cx.write_to_clipboard(ClipboardItem::new_string(script));
        self.status_banner = Some(("Copied PowerShell script to clipboard.".to_string(), false));
        cx.notify();
    }

    fn launch_ps1_script(&mut self, cx: &mut Context<Self>) {
        if let Err(err) = self.config.validate() {
            self.status_banner = Some((err, true));
            cx.notify();
            return;
        }

        match launch_in_powershell(&self.config) {
            Ok(path) => {
                self.status_banner = Some((
                    format!("Launched PowerShell console using {}", path.display()),
                    false,
                ));
            }
            Err(err) => {
                self.status_banner = Some((err, true));
            }
        }
        cx.notify();
    }

    fn start_task_with_config(&mut self, task_config: RobocopyConfig, cx: &mut Context<Self>) {
        if let Err(err) = task_config.validate() {
            self.status_banner = Some((err, true));
            cx.notify();
            return;
        }

        let task_id = self.next_task_id;
        self.next_task_id += 1;
        let (run_id, log_file) = storage::new_run_id_and_log_path(task_id);
        let started_at_str = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();

        let handle = spawn_robocopy_task(
            task_id,
            log_file.clone(),
            task_config.clone(),
            self.event_tx.clone(),
        );
        let item = TaskItem::new(
            task_id,
            run_id,
            log_file,
            started_at_str,
            task_config,
            handle,
        );
        self.tasks.insert(0, item);
        self.sidebar_tab = 0;
        self.status_banner = Some((format!("Started task #{task_id}."), false));

        self.ensure_ticker(cx);
        cx.notify();
    }

    fn ensure_ticker(&mut self, cx: &mut Context<Self>) {
        if self.ticker_running {
            return;
        }
        self.ticker_running = true;

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;

                let should_continue = this
                    .update(cx, |app, cx| {
                        app.drain_task_events();
                        let active = app.tasks.iter().any(|t| t.phase.is_active());
                        if !active {
                            app.ticker_running = false;
                        }
                        cx.notify();
                        active
                    })
                    .unwrap_or(false);

                if !should_continue {
                    break;
                }
            }
        })
        .detach();
    }

    fn drain_task_events(&mut self) {
        while let Ok(event) = self.event_rx.try_recv() {
            match event {
                TaskEvent::PhaseChanged { task_id, phase } => {
                    let mut newly_finished_idx: Option<usize> = None;

                    if let Some((idx, task)) = self
                        .tasks
                        .iter_mut()
                        .enumerate()
                        .find(|(_, t)| t.id == task_id)
                    {
                        if matches!(phase, TaskPhase::Copying) && task.copy_started_at.is_none() {
                            task.copy_started_at = Some(Instant::now());
                        }
                        if !phase.is_active() {
                            task.finished_at = Some(Instant::now());
                            if !task.archived {
                                task.archived = true;
                                newly_finished_idx = Some(idx);
                            }
                        }
                        task.phase = phase;
                    }

                    if let Some(idx) = newly_finished_idx {
                        self.archive_task(idx);
                    }
                }
                TaskEvent::ScanSummary {
                    task_id,
                    planned_files,
                    planned_bytes,
                } => {
                    if let Some(task) = self.tasks.iter_mut().find(|t| t.id == task_id) {
                        task.planned_files = planned_files;
                        task.planned_bytes = planned_bytes;
                    }
                }
                TaskEvent::Progress {
                    task_id,
                    files_copied,
                    bytes_copied,
                    current_file,
                } => {
                    if let Some(task) = self.tasks.iter_mut().find(|t| t.id == task_id) {
                        task.files_copied = files_copied;
                        task.bytes_copied = bytes_copied;
                        if !current_file.is_empty() {
                            task.current_file = current_file;
                        }
                    }
                }
                TaskEvent::LogLine { task_id, line } => {
                    if let Some(task) = self.tasks.iter_mut().find(|t| t.id == task_id) {
                        task.push_log(line);
                    }
                }
            }
        }

        if self.log_reader_open
            && let Some(sel_id) = self.log_reader_selected_id.clone()
            && self.tasks.iter().any(|t| t.run_id == sel_id)
        {
            self.log_reader_text = self.load_log_text_for_run(&sel_id);
        }
    }

    fn archive_task(&mut self, task_idx: usize) {
        let Some(task) = self.tasks.get(task_idx) else {
            return;
        };

        let (status, exit_code, exit_summary) = match &task.phase {
            TaskPhase::Completed { exit_code } => (
                RunStatus::Completed,
                Some(*exit_code),
                robocopy_exit_code_description(*exit_code),
            ),
            TaskPhase::Failed(msg) => (RunStatus::Failed, None, msg.clone()),
            TaskPhase::Cancelled => (RunStatus::Cancelled, None, "Cancelled by user.".to_string()),
            TaskPhase::Scanning | TaskPhase::Copying => return,
        };

        let error_lines = match storage::read_log_file(&task.log_file) {
            Ok(text) => extract_error_highlights(&text),
            Err(_) => Vec::new(),
        };

        let record = RunRecord {
            id: task.run_id.clone(),
            started_at: task.started_at_str.clone(),
            finished_at: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
            duration_secs: task.elapsed().as_secs(),
            config: task.config.clone(),
            command_line: task.config.command_preview(),
            status,
            exit_code,
            exit_summary,
            planned_files: task.planned_files,
            planned_bytes: task.planned_bytes,
            files_copied: task.files_copied,
            bytes_copied: task.bytes_copied,
            error_lines,
            log_file: task.log_file.clone(),
        };

        if let Ok(updated) = storage::record_completed_run(record) {
            self.history_records = updated;
        }
    }

    pub fn cancel_task(&mut self, task_id: u64, cx: &mut Context<Self>) {
        if let Some(task) = self.tasks.iter_mut().find(|t| t.id == task_id) {
            task.handle.cancel();
            task.push_log("Cancellation requested by user.".to_string());
        }
        cx.notify();
    }

    pub fn rerun_task(&mut self, task_id: u64, cx: &mut Context<Self>) {
        let Some(cfg) = self
            .tasks
            .iter()
            .find(|t| t.id == task_id)
            .map(|t| t.config.clone())
        else {
            return;
        };
        self.start_task_with_config(cfg, cx);
    }

    pub fn remove_task(&mut self, task_id: u64, cx: &mut Context<Self>) {
        self.tasks
            .retain(|t| t.id != task_id || t.phase.is_active());
        cx.notify();
    }

    pub fn toggle_task_logs(&mut self, task_id: u64, cx: &mut Context<Self>) {
        if let Some(task) = self.tasks.iter_mut().find(|t| t.id == task_id) {
            task.show_logs = !task.show_logs;
        }
        cx.notify();
    }

    pub fn clear_finished_tasks(&mut self, cx: &mut Context<Self>) {
        self.tasks.retain(|t| t.phase.is_active());
        cx.notify();
    }

    pub fn set_sidebar_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        self.sidebar_tab = index;
        cx.notify();
    }

    pub fn set_history_failed_only(&mut self, failed_only: bool, cx: &mut Context<Self>) {
        self.history_failed_only = failed_only;
        cx.notify();
    }

    pub fn toggle_history_log(&mut self, run_id: &str, cx: &mut Context<Self>) {
        if self.expanded_history_logs.remove(run_id).is_none()
            && let Some(rec) = self.history_records.iter().find(|r| r.id == run_id)
        {
            let text = storage::read_log_file(&rec.log_file).unwrap_or_else(|err| err);
            self.expanded_history_logs.insert(run_id.to_string(), text);
        }
        cx.notify();
    }

    pub fn load_history_config(
        &mut self,
        run_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(rec) = self
            .history_records
            .iter()
            .find(|r| r.id == run_id)
            .cloned()
        else {
            return;
        };
        self.config = rec.config;
        self.sync_all_inputs(window, cx);
        self.status_banner = Some((
            format!("Loaded configuration from archived run '{}'.", rec.id),
            false,
        ));
        cx.notify();
    }

    pub fn delete_history_entry(&mut self, run_id: &str, cx: &mut Context<Self>) {
        self.expanded_history_logs.remove(run_id);
        match storage::delete_history_entry(run_id) {
            Ok(updated) => {
                self.history_records = updated;
                self.status_banner = Some(("Deleted archived run.".to_string(), false));
            }
            Err(err) => {
                self.status_banner = Some((err, true));
            }
        }
        cx.notify();
    }

    pub fn open_log_file_external(&self, log_path: &Path, cx: &mut Context<Self>) {
        cx.open_with_system(log_path);
    }

    pub fn open_logs_archive_folder(&self, cx: &mut Context<Self>) {
        let dir = storage::logs_dir();
        let _ = std::fs::create_dir_all(&dir);
        cx.open_with_system(&dir);
    }

    fn build_log_run_summaries(&self) -> Vec<LogRunSummary> {
        let mut runs = Vec::new();
        let mut seen_ids = std::collections::HashSet::new();

        for task in &self.tasks {
            seen_ids.insert(task.run_id.clone());
            let (status_label, status_kind) = match &task.phase {
                TaskPhase::Scanning => ("Scanning".to_string(), LogRunStatusKind::Running),
                TaskPhase::Copying => ("Copying".to_string(), LogRunStatusKind::Running),
                TaskPhase::Completed { exit_code } => {
                    (format!("Code {exit_code}"), LogRunStatusKind::Completed)
                }
                TaskPhase::Failed(_) => ("Failed".to_string(), LogRunStatusKind::Failed),
                TaskPhase::Cancelled => ("Cancelled".to_string(), LogRunStatusKind::Cancelled),
            };
            let exit_summary = match &task.phase {
                TaskPhase::Scanning => "Pass 1 scanning in progress...".to_string(),
                TaskPhase::Copying => "Copy in progress...".to_string(),
                TaskPhase::Completed { exit_code } => robocopy_exit_code_description(*exit_code),
                TaskPhase::Failed(err) => err.clone(),
                TaskPhase::Cancelled => "Cancelled by user.".to_string(),
            };
            let error_count = task
                .logs
                .iter()
                .filter(|line| {
                    matches!(
                        storage::classify_log_line(line),
                        storage::LogSeverity::Error
                    )
                })
                .count();
            runs.push(LogRunSummary {
                run_id: task.run_id.clone(),
                task_name: task.config.task_name.clone(),
                started_at: task.started_at_str.clone(),
                route: format!(
                    "{} -> {}",
                    task.config.normalized_source(),
                    task.config.normalized_destination()
                ),
                status_label,
                status_kind,
                exit_summary,
                error_count,
                log_file: task.log_file.clone(),
            });
        }

        for rec in &self.history_records {
            if !seen_ids.insert(rec.id.clone()) {
                continue;
            }
            let (status_label, status_kind) = match rec.status {
                RunStatus::Completed => ("Completed".to_string(), LogRunStatusKind::Completed),
                RunStatus::Failed => ("Failed".to_string(), LogRunStatusKind::Failed),
                RunStatus::Cancelled => ("Cancelled".to_string(), LogRunStatusKind::Cancelled),
            };
            runs.push(LogRunSummary {
                run_id: rec.id.clone(),
                task_name: rec.config.task_name.clone(),
                started_at: rec.started_at.clone(),
                route: format!(
                    "{} -> {}",
                    rec.config.normalized_source(),
                    rec.config.normalized_destination()
                ),
                status_label,
                status_kind,
                exit_summary: rec.exit_summary.clone(),
                error_count: rec.error_lines.len(),
                log_file: rec.log_file.clone(),
            });
        }

        runs
    }

    fn load_log_text_for_run(&self, run_id: &str) -> String {
        if let Some(task) = self.tasks.iter().find(|t| t.run_id == run_id) {
            if let Ok(text) = storage::read_log_file(&task.log_file)
                && !text.trim().is_empty()
            {
                return text;
            }
            return task.logs.join("\n");
        }
        if let Some(rec) = self.history_records.iter().find(|r| r.id == run_id) {
            return storage::read_log_file(&rec.log_file).unwrap_or_else(|err| err);
        }
        String::new()
    }

    pub fn open_log_reader(&mut self, run_id: Option<String>, cx: &mut Context<Self>) {
        let runs = self.build_log_run_summaries();
        let target_id = run_id.or_else(|| runs.first().map(|r| r.run_id.clone()));
        self.log_reader_text = target_id
            .as_deref()
            .map(|id| self.load_log_text_for_run(id))
            .unwrap_or_default();
        self.log_reader_selected_id = target_id;
        self.log_reader_open = true;
        cx.notify();
    }

    pub fn close_log_reader(&mut self, cx: &mut Context<Self>) {
        self.log_reader_open = false;
        cx.notify();
    }

    pub fn select_log_reader_run(&mut self, run_id: &str, cx: &mut Context<Self>) {
        self.log_reader_selected_id = Some(run_id.to_string());
        self.log_reader_text = self.load_log_text_for_run(run_id);
        cx.notify();
    }

    pub fn set_log_reader_failed_only(&mut self, failed_only: bool, cx: &mut Context<Self>) {
        self.log_reader_failed_only = failed_only;
        cx.notify();
    }

    pub fn set_log_reader_line_filter(&mut self, filter: LogLineFilter, cx: &mut Context<Self>) {
        self.log_reader_line_filter = filter;
        cx.notify();
    }

    pub fn copy_log_reader_text(&mut self, cx: &mut Context<Self>) {
        if !self.log_reader_text.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(self.log_reader_text.clone()));
            self.status_banner = Some(("Copied run log to clipboard.".to_string(), false));
            cx.notify();
        }
    }

    fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        self.is_dark = !self.is_dark;
        let mode = if self.is_dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        Theme::change(mode, None, cx);
        cx.notify();
    }
}

impl Render for CopyForgeApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bg = cx.theme().background;
        let card_bg = cx.theme().secondary;
        let border_color = cx.theme().border;
        let fg = cx.theme().foreground;
        let muted_fg = cx.theme().muted_foreground;
        let info = cx.theme().info;
        let danger = cx.theme().danger;
        let success = cx.theme().success;
        let warning = cx.theme().warning;

        let theme_label = if self.is_dark { "Light" } else { "Dark" };
        let is_dry_run = self.config.is_dry_run();
        let destructive_flags = self.config.active_destructive_flags();
        let caution_flags = self.config.active_caution_flags();
        let is_destructive_live = !destructive_flags.is_empty() && !is_dry_run;
        let log_runs = self.build_log_run_summaries();
        let total_log_runs = log_runs.len();
        let failed_log_runs = log_runs
            .iter()
            .filter(|r| matches!(r.status_kind, LogRunStatusKind::Failed) || r.error_count > 0)
            .count();

        let mut favorites_section = v_flex().gap_1p5().pt_1().child(
            h_flex()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .text_xs()
                        .font_semibold()
                        .text_color(info)
                        .child(format!(
                            "Favorite Folders ({})",
                            self.favorite_folders.len()
                        )),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(muted_fg)
                        .child("Use Pin to save frequent Source or Destination paths"),
                ),
        );

        if self.favorite_folders.is_empty() {
            favorites_section = favorites_section.child(
                div()
                    .text_xs()
                    .text_color(muted_fg)
                    .child("No favorite folders pinned yet."),
            );
        } else {
            let mut fav_rows = h_flex().flex_wrap().gap_1p5();
            for fav in &self.favorite_folders {
                let path_src = fav.path.clone();
                let path_dst = fav.path.clone();
                let fav_id = fav.id.clone();
                let fav_tooltip = fav.path.clone();

                fav_rows = fav_rows.child(
                    h_flex()
                        .gap_1()
                        .items_center()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(bg)
                        .border_1()
                        .border_color(border_color)
                        .child(
                            div()
                                .id(SharedString::from(format!("fav-label-{}", fav.id)))
                                .text_xs()
                                .font_semibold()
                                .text_color(fg)
                                .tooltip(move |window, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(fav_tooltip.clone())
                                        .build(window, cx)
                                })
                                .child(truncate_tail(&fav.label, 20)),
                        )
                        .child(
                            Button::new(SharedString::from(format!("fav-src-{}", fav.id)))
                                .xsmall()
                                .label("-> Src")
                                .tooltip("Set as Source folder.")
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.apply_favorite_folder(&path_src, true, window, cx);
                                })),
                        )
                        .child(
                            Button::new(SharedString::from(format!("fav-dst-{}", fav.id)))
                                .xsmall()
                                .label("-> Dst")
                                .tooltip("Set as Destination folder.")
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.apply_favorite_folder(&path_dst, false, window, cx);
                                })),
                        )
                        .child(
                            Button::new(SharedString::from(format!("fav-del-{}", fav.id)))
                                .xsmall()
                                .ghost()
                                .label("x")
                                .tooltip("Remove pinned favorite folder.")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.delete_favorite_folder(&fav_id, cx);
                                })),
                        ),
                );
            }
            favorites_section = favorites_section.child(fav_rows);
        }

        let preview_content = match self.preview_mode {
            PreviewMode::Hidden => None,
            PreviewMode::Command => Some(self.config.command_preview()),
            PreviewMode::PowerShell => Some(generate_powershell_script(&self.config)),
        };

        #[cfg(feature = "demo-screenshots")]
        let show_top_cards = !self.demo_hide_top_cards;
        #[cfg(not(feature = "demo-screenshots"))]
        let show_top_cards = true;

        let left_scroll = v_flex()
            .id("config-pane")
            .flex_1()
            .min_h_0()
            .overflow_y_scrollbar()
            .gap_3()
            .p_4()
            .when(show_top_cards, |pane| {
                pane.child(
                    // Folders & Task Card
                    v_flex()
                        .gap_2p5()
                        .p_3p5()
                        .rounded_lg()
                        .bg(card_bg)
                        .border_1()
                        .border_color(border_color)
                        .child(
                            div()
                                .text_base()
                                .font_semibold()
                                .text_color(fg)
                                .child("Folders and Task"),
                        )
                        .child(
                            v_flex()
                                .gap_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(muted_fg)
                                        .child("Task Name (used for progress title and .ps1 filename)"),
                                )
                                .child(Input::new(&self.task_name_input).small()),
                        )
                        .child(
                            v_flex()
                                .gap_1()
                                .child(div().text_xs().text_color(muted_fg).child("Source Folder"))
                                .child(
                                    h_flex()
                                        .gap_2()
                                        .child(div().flex_1().child(Input::new(&self.source_input).cleanable(true)))
                                        .child(
                                            Button::new("browse-source")
                                                .label("Browse")
                                                .tooltip("Open folder picker starting at the current Source folder path.")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.browse_folder(true, window, cx);
                                                })),
                                        )
                                        .child(
                                            Button::new("pin-source")
                                                .label("Pin")
                                                .tooltip("Save current Source folder to Favorite Folders.")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.save_favorite_folder(true, cx);
                                                })),
                                        ),
                                ),
                        )
                        .child(
                            v_flex()
                                .gap_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(muted_fg)
                                        .child("Destination Folder"),
                                )
                                .child(
                                    h_flex()
                                        .gap_2()
                                        .child(
                                            div()
                                                .flex_1()
                                                .child(Input::new(&self.destination_input).cleanable(true)),
                                        )
                                        .child(
                                            Button::new("browse-dest")
                                                .label("Browse")
                                                .tooltip("Open folder picker starting at the current Destination folder path.")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.browse_folder(false, window, cx);
                                                })),
                                        )
                                        .child(
                                            Button::new("pin-dest")
                                                .label("Pin")
                                                .tooltip("Save current Destination folder to Favorite Folders.")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.save_favorite_folder(false, cx);
                                                })),
                                        )
                                        .child(
                                            Button::new("swap-folders")
                                                .label("Swap")
                                                .tooltip("Swap Source and Destination folders.")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.swap_folders(window, cx);
                                                })),
                                        ),
                                ),
                        )
                        .child(favorites_section),
                )
                .child(render_workflows_panel(
                    &self.saved_profiles,
                    &self.profile_name_input,
                    self.workflows_expanded,
                    self.templates_expanded,
                    cx,
                ))
            })
            .child(render_options_panel(
                &self.config,
                &self.expanded_categories,
                self.perf_expanded,
                &self.mt_threads_input,
                &self.retries_input,
                &self.wait_seconds_input,
                &self.exclude_dirs_input,
                &self.exclude_files_input,
                cx,
            ));

        let start_label = if is_dry_run {
            "Start Dry Run"
        } else if is_destructive_live {
            "Start Destructive Task"
        } else {
            "Start Task"
        };
        let start_btn = Button::new("start-task")
            .label(start_label)
            .tooltip(if self.config.fast_start {
                "Run Robocopy directly in Fast Start mode (skips Pass 1 scan; live counters without ETA)."
            } else {
                "Run two-pass Robocopy in the app with live progress, ETA, and log archiving."
            })
            .on_click(cx.listener(|this, _, _, cx| {
                let cfg = this.config.clone();
                this.start_task_with_config(cfg, cx);
            }));
        let start_btn = if is_destructive_live {
            start_btn.danger()
        } else {
            start_btn.primary()
        };

        let mut pinned_footer = v_flex()
            .gap_2()
            .px_4()
            .py_3()
            .bg(card_bg)
            .border_t_1()
            .border_color(border_color);

        if is_destructive_live {
            let warn_text = format!(
                "Warning: Destructive flags active ({}) - files in Destination not in Source or moved files may be deleted.",
                destructive_flags.join(" ")
            );
            pinned_footer = pinned_footer.child(
                h_flex()
                    .justify_between()
                    .gap_2()
                    .px_3()
                    .py_1p5()
                    .rounded_sm()
                    .bg(bg)
                    .border_1()
                    .border_color(danger)
                    .child(div().text_xs().text_color(danger).child(warn_text))
                    .child(
                        Button::new("enable-safe-dry-run")
                            .xsmall()
                            .label("Enable /L Dry Run")
                            .tooltip("Turn on /L (list-only) to preview changes safely first.")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.enable_dry_run_flag(cx);
                            })),
                    ),
            );
        }

        if !caution_flags.is_empty() && !is_dry_run {
            let caution_text = format!(
                "Caution: Security/Admin flags active ({}) - may overwrite destination ACLs or require Administrator rights.",
                caution_flags.join(" ")
            );
            pinned_footer = pinned_footer.child(
                div()
                    .px_3()
                    .py_1()
                    .rounded_sm()
                    .bg(tint(warning, 0.10))
                    .border_1()
                    .border_color(warning)
                    .text_xs()
                    .text_color(warning)
                    .child(caution_text),
            );
        }

        pinned_footer = pinned_footer
            .child(
                h_flex()
                    .justify_between()
                    .gap_2()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(start_btn)
                            .child(
                                Button::new("save-ps1")
                                    .small()
                                    .label("Save .ps1")
                                    .tooltip("Export the generated PowerShell Write-Progress script to disk.")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.save_ps1_script(window, cx);
                                    })),
                            )
                            .child(
                                Button::new("run-ps1")
                                    .small()
                                    .label("Run in PowerShell")
                                    .tooltip("Save a .ps1 script to generated_scripts/ and run it in a new PowerShell window.")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.launch_ps1_script(cx);
                                    })),
                            )
                            .child(
                                Button::new("copy-cmd")
                                    .small()
                                    .label("Copy Cmd")
                                    .tooltip("Copy the single-line robocopy.exe command to the clipboard.")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.copy_command_preview(cx);
                                    })),
                            )
                            .child(
                                Button::new("copy-ps1")
                                    .small()
                                    .label("Copy .ps1")
                                    .tooltip("Copy the generated PowerShell script to the clipboard.")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.copy_ps1_script(cx);
                                    })),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .child(
                                Button::new("preview-cmd")
                                    .xsmall()
                                    .selected(self.preview_mode == PreviewMode::Command)
                                    .label("Command")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.preview_mode = if this.preview_mode == PreviewMode::Command {
                                            PreviewMode::Hidden
                                        } else {
                                            PreviewMode::Command
                                        };
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("preview-ps1")
                                    .xsmall()
                                    .selected(self.preview_mode == PreviewMode::PowerShell)
                                    .label("PowerShell .ps1")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.preview_mode = if this.preview_mode == PreviewMode::PowerShell {
                                            PreviewMode::Hidden
                                        } else {
                                            PreviewMode::PowerShell
                                        };
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .justify_between()
                    .gap_2()
                    .child(
                        Checkbox::new("fast-start-toggle")
                            .checked(self.config.fast_start)
                            .label("Fast Start (skip Pass 1 scan, no ETA)")
                            .tooltip("Skip the initial /L scan pass so copying starts immediately on huge NAS/SMB shares. Progress shows live file and GiB counts without ETA.")
                            .on_click(cx.listener(|this, checked, _, cx| {
                                this.on_toggle_fast_start(*checked, cx);
                            })),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted_fg)
                            .child(format!(
                                "{} flags active | /MT:{}",
                                self.config.enabled_flags.len(),
                                if self.config.enable_mt {
                                    self.config.mt_threads.to_string()
                                } else {
                                    "off".to_string()
                                }
                            )),
                    ),
            );

        if let Some(preview_text) = preview_content {
            pinned_footer = pinned_footer.child(
                v_flex()
                    .gap_1()
                    .child(div().text_xs().font_semibold().text_color(muted_fg).child(
                        match self.preview_mode {
                            PreviewMode::Command => "Live Robocopy Command Preview",
                            PreviewMode::PowerShell => "Generated PowerShell Script Preview",
                            PreviewMode::Hidden => "",
                        },
                    ))
                    .child(
                        div()
                            .id("preview-code-scroll")
                            .max_h(px(120.))
                            .overflow_y_scrollbar()
                            .p_2()
                            .rounded_sm()
                            .bg(bg)
                            .border_1()
                            .border_color(border_color)
                            .text_xs()
                            .text_color(fg)
                            .child(preview_text),
                    ),
            );
        }

        let log_btn = Button::new("open-log-reader-btn")
            .small()
            .label(if failed_log_runs > 0 {
                format!("Logs ({total_log_runs} | {failed_log_runs} err)")
            } else {
                format!("Logs ({total_log_runs})")
            })
            .tooltip("Open the In-App Log Reader popup with line-by-line error and warning highlighting.")
            .on_click(cx.listener(|this, _, _, cx| {
                this.open_log_reader(None, cx);
            }));

        v_flex()
            .relative()
            .size_full()
            .bg(bg)
            .text_color(fg)
            .child(
                // Top Header Bar
                h_flex()
                    .justify_between()
                    .px_4()
                    .py_3()
                    .border_b_1()
                    .border_color(border_color)
                    .child(
                        v_flex()
                            .gap_0p5()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(
                                        div()
                                            .w(px(6.))
                                            .h(px(18.))
                                            .rounded_sm()
                                            .bg(info),
                                    )
                                    .child(
                                        div()
                                            .text_lg()
                                            .font_semibold()
                                            .text_color(fg)
                                            .child("CopyForge"),
                                    )
                                    .when(is_dry_run, |row| {
                                        row.child(
                                            div()
                                                .px_2()
                                                .py_0p5()
                                                .rounded_sm()
                                                .bg(tint(info, 0.14))
                                                .border_1()
                                                .border_color(info)
                                                .text_xs()
                                                .font_semibold()
                                                .text_color(info)
                                                .child("DRY RUN"),
                                        )
                                    })
                                    .when(is_destructive_live, |row| {
                                        row.child(
                                            div()
                                                .px_2()
                                                .py_0p5()
                                                .rounded_sm()
                                                .bg(tint(danger, 0.14))
                                                .border_1()
                                                .border_color(danger)
                                                .text_xs()
                                                .font_semibold()
                                                .text_color(danger)
                                                .child("DESTRUCTIVE"),
                                        )
                                    })
                                    .when(self.config.fast_start, |row| {
                                        row.child(
                                            div()
                                                .px_2()
                                                .py_0p5()
                                                .rounded_sm()
                                                .bg(tint(warning, 0.14))
                                                .border_1()
                                                .border_color(warning)
                                                .text_xs()
                                                .font_semibold()
                                                .text_color(warning)
                                                .child("FAST START"),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted_fg)
                                    .child("Visual GUI frontend for Windows robocopy.exe - workflows, live progress, archived logs, and PowerShell export."),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .when_some(self.status_banner.as_ref(), |row, (msg, is_err)| {
                                let banner_color = if *is_err { danger } else { success };
                                row.child(
                                    h_flex()
                                        .gap_2()
                                        .items_center()
                                        .px_2p5()
                                        .py_1()
                                        .rounded_sm()
                                        .bg(tint(banner_color, 0.10))
                                        .border_1()
                                        .border_color(banner_color)
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(banner_color)
                                                .child(msg.clone()),
                                        )
                                        .child(
                                            Button::new("dismiss-banner")
                                                .xsmall()
                                                .ghost()
                                                .label("x")
                                                .tooltip("Dismiss status message.")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.dismiss_status_banner(cx);
                                                })),
                                        ),
                                )
                            })
                            .child(log_btn)
                            .child(
                                Button::new("toggle-theme")
                                    .small()
                                    .label(theme_label)
                                    .tooltip("Switch between Dark and Light themes.")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_theme(cx);
                                    })),
                            ),
                    ),
            )
            .child(
                // Main Two-Column Split Workspace
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .items_start()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(540.))
                            .h_full()
                            .flex()
                            .flex_col()
                            .child(left_scroll)
                            .child(pinned_footer),
                    )
                    .child(render_task_panel(
                        &self.tasks,
                        &self.history_records,
                        self.sidebar_tab,
                        self.history_failed_only,
                        &self.expanded_history_logs,
                        cx,
                    )),
            )
            .when(self.log_reader_open, |root| {
                root.child(render_log_reader_modal(
                    &log_runs,
                    self.log_reader_selected_id.as_deref(),
                    &self.log_reader_text,
                    self.log_reader_failed_only,
                    self.log_reader_line_filter,
                    cx,
                ))
            })
    }
}

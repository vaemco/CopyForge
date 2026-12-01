use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use chrono::Local;
use gpui_kit::component::{
    ActiveTheme as _, Selectable as _, Sizable as _, StyledExt as _, Theme, ThemeMode,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
    scroll::ScrollableElement as _,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::robocopy::options::{FlagCategory, RobocopyConfig, robocopy_exit_code_description};
use crate::robocopy::runner::{TaskEvent, TaskPhase, spawn_robocopy_task};
use crate::robocopy::script::{generate_powershell_script, launch_in_powershell, save_script};
use crate::robocopy::storage::{
    self, RunRecord, RunStatus, SavedProfile, extract_error_highlights,
};

use super::options_panel::render_options_panel;
use super::task_panel::{TaskItem, render_task_panel};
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
    templates_expanded: bool,
    saved_profiles: Vec<SavedProfile>,
    history_records: Vec<RunRecord>,
    sidebar_tab: usize,
    history_failed_only: bool,
    expanded_history_logs: HashMap<String, String>,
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
        let profile_name_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Workflow name (e.g. NAS Dev Backup)")
        });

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
        let history_records = storage::load_history();

        let (event_tx, event_rx) = mpsc::channel();

        Self {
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
            templates_expanded: true,
            saved_profiles,
            history_records,
            sidebar_tab: 0,
            history_failed_only: false,
            expanded_history_logs: HashMap::new(),
            tasks: Vec::new(),
            next_task_id: 1,
            event_tx,
            event_rx,
            ticker_running: false,
        }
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

    pub fn toggle_templates_expanded(&mut self, cx: &mut Context<Self>) {
        self.templates_expanded = !self.templates_expanded;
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
        let danger = cx.theme().danger;
        let success = cx.theme().success;

        let theme_label = if self.is_dark { "Light" } else { "Dark" };

        let preview_content = match self.preview_mode {
            PreviewMode::Hidden => None,
            PreviewMode::Command => Some(self.config.command_preview()),
            PreviewMode::PowerShell => Some(generate_powershell_script(&self.config)),
        };

        let mut left_scroll = v_flex()
            .id("config-pane")
            .flex_1()
            .min_h_0()
            .overflow_y_scrollbar()
            .gap_4()
            .p_4()
            .child(
                // Folders & Task Card
                v_flex()
                    .gap_3()
                    .p_4()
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
                                        Button::new("swap-folders")
                                            .label("Swap")
                                            .tooltip("Swap Source and Destination folders.")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.swap_folders(window, cx);
                                            })),
                                    ),
                            ),
                    ),
            )
            .child(render_workflows_panel(
                &self.saved_profiles,
                &self.profile_name_input,
                self.templates_expanded,
                cx,
            ))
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
            ))
            .child(
                // Action Bar + Live Command / PowerShell Preview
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
                                h_flex()
                                    .gap_2()
                                    .child(
                                        Button::new("start-task")
                                            .primary()
                                            .label("Start Task")
                                            .tooltip("Run two-pass Robocopy in the app with live progress, ETA, and log archiving.")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                let cfg = this.config.clone();
                                                this.start_task_with_config(cfg, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("save-ps1")
                                            .label("Save .ps1")
                                            .tooltip("Export the generated PowerShell Write-Progress script to disk.")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.save_ps1_script(window, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("run-ps1")
                                            .label("Run in PowerShell")
                                            .tooltip("Save a .ps1 script to generated_scripts/ and run it in a new PowerShell window.")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.launch_ps1_script(cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("copy-ps1")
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
                                            .small()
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
                                            .small()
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
                    ),
            );

        if let Some(preview_text) = preview_content {
            left_scroll = left_scroll.child(
                v_flex()
                    .gap_2()
                    .p_3()
                    .rounded_lg()
                    .bg(card_bg)
                    .border_1()
                    .border_color(border_color)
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
                            .max_h(px(220.))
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

        v_flex()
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
                                div()
                                    .text_lg()
                                    .font_semibold()
                                    .text_color(fg)
                                    .child("CopyForge"),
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
                            .gap_3()
                            .when_some(self.status_banner.as_ref(), |row, (msg, is_err)| {
                                let banner_color = if *is_err { danger } else { success };
                                row.child(
                                    div()
                                        .px_3()
                                        .py_1()
                                        .rounded_sm()
                                        .border_1()
                                        .border_color(banner_color)
                                        .text_xs()
                                        .text_color(banner_color)
                                        .child(msg.clone()),
                                )
                            })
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
                            .child(left_scroll),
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
    }
}

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use gpui_kit::base::VirtualListScrollHandle;
use gpui_kit::component::WindowExt as _;
use gpui_kit::*;
use oneasr_core::settings::Settings;
use oneasr_core::{ModelId, ModelKind};

use crate::app::task::{Task, TaskStatus, accept_input_path};
use crate::i18n::L;

pub mod confirm;
pub mod session;
pub mod task;
pub mod worker;

use confirm::{Confirm, ConfirmKind};

pub(crate) struct GuideDrag {
    pub start_offset: f32,

    pub start_x: f32,

    pub unit: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NoticeKind {
    Info,

    Ok,

    Warn,

    Error,
}

#[derive(Debug, Clone)]
pub(crate) struct Notice {
    pub(crate) kind: NoticeKind,
    pub(crate) text: String,

    pub(crate) at: Instant,

    sticky: bool,

    pub(crate) detail: Option<String>,
}

impl Notice {
    pub(crate) fn info(text: impl Into<String>) -> Self {
        Self {
            kind: NoticeKind::Info,
            text: text.into(),
            at: Instant::now(),
            sticky: false,
            detail: None,
        }
    }
    pub(crate) fn ok(text: impl Into<String>) -> Self {
        Self {
            kind: NoticeKind::Ok,
            text: text.into(),
            at: Instant::now(),
            sticky: false,
            detail: None,
        }
    }

    pub(crate) fn ok_sticky(text: impl Into<String>) -> Self {
        Self {
            kind: NoticeKind::Ok,
            text: text.into(),
            at: Instant::now(),
            sticky: true,
            detail: None,
        }
    }
    pub(crate) fn warn(text: impl Into<String>) -> Self {
        Self {
            kind: NoticeKind::Warn,
            text: text.into(),
            at: Instant::now(),
            sticky: false,
            detail: None,
        }
    }
    pub(crate) fn error(text: impl Into<String>) -> Self {
        Self {
            kind: NoticeKind::Error,
            text: text.into(),
            at: Instant::now(),
            sticky: false,
            detail: None,
        }
    }

    pub(crate) fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    fn transient(self_kind: NoticeKind, sticky: bool) -> bool {
        !sticky && matches!(self_kind, NoticeKind::Info | NoticeKind::Ok)
    }
}

pub(crate) const UNDO_WINDOW: Duration = Duration::from_secs(10);

pub(crate) const CLEAR_CONFIRM_WINDOW: Duration = Duration::from_secs(4);

pub(crate) fn clear_needs_confirm(tasks: &[Task]) -> bool {
    tasks
        .iter()
        .any(|t| matches!(t.status, TaskStatus::Processing | TaskStatus::Queued))
}

fn blocked_notice(reason: String) -> Notice {
    let short = if crate::i18n::is_model_reason(&reason) {
        crate::i18n::engine_reason(&reason).to_owned()
    } else {
        reason.clone()
    };
    Notice::warn(short).with_detail(reason)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UndoKind {
    Clear,
    Remove,

    Script,
}

pub(crate) struct UndoState {
    tasks: Vec<Task>,
    selected: Option<String>,

    pub(crate) removed: usize,
    pub(crate) kind: UndoKind,
    at: Instant,
}

impl UndoState {
    pub(crate) fn live(&self, now: Instant) -> bool {
        now.duration_since(self.at) < UNDO_WINDOW
    }

    fn restore(self, tasks: &mut Vec<Task>, selected: &mut Option<String>) {
        *tasks = self.tasks;
        *selected = self.selected;
    }
}

fn snapshot_before_destructive(
    tasks: Vec<Task>,
    selected: Option<String>,
    remove: Option<&str>,
    now: Instant,
    kind: UndoKind,
) -> (Vec<Task>, Option<String>, UndoState) {
    let kept: Vec<Task> = match remove {
        Some(id) => tasks.iter().filter(|t| t.id != id).cloned().collect(),
        None => Vec::new(),
    };
    // 撤销快照里不能留 `Processing`：取消是异步收尾的，恢复出一行「处理中」之后
    // 没有任何任务在跑，点开始只会命中 `session.request_cancel()` 的空操作。
    let snapshot: Vec<Task> = tasks
        .iter()
        .cloned()
        .map(|mut task| {
            if task.status == TaskStatus::Processing {
                task.status = TaskStatus::Pending;
                task.queue_seq = None;
            }
            task
        })
        .collect();
    let next_selected = if remove.is_none() {
        None
    } else if selected.as_deref() == remove {
        kept.first().map(|t| t.id.clone())
    } else {
        selected.clone()
    };
    let removed = tasks.len() - kept.len();
    (
        kept,
        next_selected,
        UndoState {
            tasks: snapshot,
            selected,
            removed,
            kind,
            at: now,
        },
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum UpdateState {
    Idle,

    Checking,

    UpToDate,

    Available { tag: String, url: String },

    Failed(oneasr_core::update::UpdateError),
}

pub enum Msg {
    Picked(Vec<PathBuf>),

    DownloadProgress {
        key: String,
        percent: u32,
        message: String,
    },

    DownloadDone {
        key: String,
        ok: bool,
        /// 用户主动取消：不算失败，不写入 Setup 的错误态。
        cancelled: bool,
        message: String,
    },

    DirPicked {
        target: DirTarget,
        path: Option<PathBuf>,
    },

    TranscriptPicked {
        id: String,
        path: Option<PathBuf>,
    },

    HistoryDirPicked {
        path: Option<PathBuf>,
        formats: std::collections::BTreeSet<String>,
    },

    Worker(crate::app::worker::WorkerMsg),

    Duration {
        id: String,
        secs: Option<f64>,
    },

    TranscriptBroken {
        id: String,
        input: String,
        text: String,
    },

    UpdateChecked(Result<oneasr_core::update::UpdateStatus, oneasr_core::update::UpdateError>),
}

/// 一行的浮起状态。`epoch` 一变，渲染侧的动画元素就重挂，动画从头播。
#[derive(Debug, Clone, Copy)]
pub(crate) struct ModelRowLift {
    /// 视觉上该不该浮着。
    pub(crate) lifted: bool,
    pub(crate) epoch: u32,
    /// 本次悬停的开始时刻。
    pub(crate) since: Instant,
    /// 这次切换的起始进度：离开时快照当时的上升进度，落下从它接续。
    pub(crate) from: f32,
}

#[derive(Debug, Clone)]
pub(crate) struct RecentTask {
    pub(crate) name: String,
    pub(crate) ok: bool,
    pub(crate) secs: f64,
}

#[derive(Debug, Clone, Copy, Default)]
struct BatchState {
    ok: usize,
    err: usize,

    media_sec: f64,

    process_sec: f64,
}

fn batch_saved_sec(media_sec: f64, process_sec: f64) -> f64 {
    (media_sec - process_sec).max(0.0)
}

pub struct EngineStatus {
    pub label: String,
    pub ready: bool,

    pub skipped: Option<String>,

    pub reason: Option<String>,
}

#[derive(Clone)]
pub(crate) struct StatsHover {
    pub(crate) chart: &'static str,

    pub(crate) text: String,
}

pub(crate) struct OneAsrApp {
    pub(crate) focus: FocusHandle,

    pub(crate) queue_focus: FocusHandle,

    pub(crate) queue_scroll: VirtualListScrollHandle,

    pub(crate) transcript_scroll: VirtualListScrollHandle,

    pub(crate) history_scroll: VirtualListScrollHandle,
    pub(crate) screen: crate::ui::Screen,

    /// 首启向导处于激活态时持有草稿；None 表示在工作台。
    pub(crate) setup: Option<crate::ui::setup::SetupState>,

    /// 说明书当前 tab（指南页只展示说明书）。
    pub(crate) manual_tab: crate::ui::manual::ManualTab,
    pub(crate) tasks: Vec<Task>,
    pub(crate) settings: Settings,

    pub(crate) selected: Option<String>,

    pub(crate) picking: bool,

    pub(crate) notice: Option<Notice>,

    pub(crate) undo: Option<UndoState>,

    clear_confirm: Option<Instant>,

    worker: Option<crate::app::worker::WorkerHandle>,

    session: crate::app::session::JobSession,

    pub(crate) resident: (bool, bool),

    /// 「全部停止」也要把显存还回去，但得等正在跑的那条真正收尾——不能边跑边抽。
    halt_release: bool,

    running_id: Option<String>,

    pub(crate) progress: Option<String>,

    settings_snapshot: Settings,

    pub(crate) update: UpdateState,

    pub(crate) settings_dirty: bool,

    pub(crate) settings_scroll: ScrollHandle,

    pub(crate) models_scroll: ScrollHandle,

    /// 模型行的悬停状态与世代：世代一换，动画 id 就换，离开时也能把淡出播完。
    pub(crate) models_hover: std::collections::BTreeMap<String, ModelRowLift>,

    pub(crate) manual_scroll: ScrollHandle,

    pub(crate) hotwords: oneasr_core::HotwordStore,

    pub(crate) hotword_dirty: bool,

    hotwords_saved: oneasr_core::HotwordStore,

    pub(crate) hotword_group: Option<String>,

    pub(crate) hotword_rename: Option<(String, Entity<gpui_kit::component::input::InputState>)>,

    rename_sub: Option<Subscription>,

    pub(crate) hotword_new_word: Option<Entity<gpui_kit::component::input::InputState>>,
    word_sub: Option<Subscription>,

    pub(crate) transcript_edit: Option<(
        String,
        usize,
        Entity<gpui_kit::component::input::InputState>,
    )>,
    edit_sub: Option<Subscription>,

    pub(crate) transcript_guide: Option<f32>,

    pub(crate) transcript_guide_drag: Option<GuideDrag>,

    pub(crate) downloading: std::collections::BTreeMap<String, u32>,

    download_cancel: std::collections::BTreeMap<String, oneasr_core::DownloadHandle>,

    pub(crate) stats: oneasr_core::stats::StatsSummary,

    pub(crate) stats_hover: Option<StatsHover>,

    pub(crate) recent: Vec<RecentTask>,

    pub(crate) history: Vec<crate::history::HistoryEntry>,

    pub(crate) history_checked: std::collections::BTreeSet<String>,

    pub(crate) history_search: Option<Entity<gpui_kit::component::input::InputState>>,
    history_sub: Option<Subscription>,
    history_query: String,

    pub(crate) history_export: Option<HistoryExport>,

    batch: Option<BatchState>,

    run_started: Option<std::time::Instant>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
}

pub(crate) fn open_confirm_dialog(
    window: &mut Window,
    cx: &mut App,
    app: WeakEntity<OneAsrApp>,
    confirm: Confirm,
) {
    if window.has_active_dialog(cx) {
        return;
    }
    let Confirm {
        kind,
        title,
        body,
        primary,
        secondary,
        cancel,
        primary_danger,
        secondary_danger,
    } = confirm;
    window.open_alert_dialog(cx, move |alert, _, _| {
        use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
        use gpui_kit::component::dialog::{DialogEntrance, DialogFooter};

        let alert = alert
            .centered()
            .entrance(DialogEntrance::Fade)
            .width(px(460.))
            .title(SharedString::from(title.clone()))
            .description(SharedString::from(body.clone()));
        if let Some(secondary_label) = secondary.clone() {
            let discard_app = app.clone();
            let commit_app = app.clone();
            let commit_kind = kind.clone();
            let mut commit = Button::new("confirm-commit").label(primary.clone());
            commit = if primary_danger {
                commit.danger()
            } else {
                commit.primary()
            };
            let mut discard = Button::new("confirm-discard").label(secondary_label);
            discard = if secondary_danger {
                discard.danger()
            } else {
                discard.secondary()
            };
            alert.close_button(true).footer(
                DialogFooter::new()
                    .child(discard.on_click(move |_, window, cx| {
                        let _ = discard_app.update(cx, |this, cx| this.quit_discard(cx));
                        window.close_dialog(cx);
                    }))
                    .child(commit.on_click(move |_, window, cx| {
                        let kind = commit_kind.clone();
                        let _ = commit_app.update(cx, |this, cx| {
                            this.apply_confirm(window, cx, kind);
                        });
                        window.close_dialog(cx);
                    })),
            )
        } else {
            let app = app.clone();
            let kind = kind.clone();
            alert
                .confirm()
                .ok_text(primary.clone())
                .ok_variant(if primary_danger {
                    ButtonVariant::Danger
                } else {
                    ButtonVariant::Primary
                })
                .cancel_text(cancel.clone())
                .on_ok(move |_, window, cx| {
                    let kind = kind.clone();
                    let _ = app.update(cx, |this, cx| this.apply_confirm(window, cx, kind));
                    true
                })
        }
    });
}

pub(crate) fn reconcile_hotword_group(
    hotwords: &oneasr_core::HotwordStore,
    language: &str,
    bound: Option<String>,
) -> Option<String> {
    if !oneasr_core::lang::supports_hotwords(language) {
        return None;
    }

    bound.filter(|id| hotwords.group_matches_language(id, language))
}

pub(crate) fn hotword_group_is_default(hotwords: &oneasr_core::HotwordStore, id: &str) -> bool {
    hotwords.default_group_enabled && hotwords.default_group.as_deref() == Some(id)
}

pub(crate) fn next_selection(current: Option<usize>, len: usize, delta: isize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let len_i = len as isize;
    match current {
        Some(ix) => Some((ix as isize + delta).rem_euclid(len_i) as usize),
        None if delta < 0 => Some(len - 1),
        None => Some(0),
    }
}

pub(crate) fn split_dropped(paths: &[PathBuf]) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut media = Vec::new();
    let mut scripts = Vec::new();
    for path in paths {
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if oneasr_core::transcript::TRANSCRIPT_EXTS.contains(&ext.as_str()) {
            scripts.push(path.clone());
        } else if crate::app::task::is_media_path(path) {
            media.push(path.clone());
        }
    }
    (media, scripts)
}

pub(crate) fn script_target(rows: &[(PathBuf, bool)], script: &std::path::Path) -> Option<usize> {
    let stem = stem_key(script)?;
    rows.iter()
        .position(|(path, attached)| !attached && stem_key(path).as_deref() == Some(stem.as_str()))
}

pub(crate) fn stem_key(path: &std::path::Path) -> Option<String> {
    path.file_stem().map(|s| s.to_string_lossy().to_lowercase())
}

pub(crate) fn deliverable_count(text: &str, ext: &str) -> u32 {
    match ext.to_ascii_lowercase().as_str() {
        "srt" | "vtt" => text.lines().filter(|l| l.contains("-->")).count() as u32,
        "ass" | "ssa" => text
            .lines()
            .filter(|l| l.trim_start().starts_with("Dialogue:"))
            .count() as u32,
        _ => text.lines().filter(|l| !l.trim().is_empty()).count() as u32,
    }
}

fn jumps_to_queue(screen: crate::ui::Screen, added: usize) -> bool {
    added > 0 && screen != crate::ui::Screen::Queue
}

fn first_setup(welcome_done: bool, opening_with_media: bool) -> bool {
    !welcome_done && !opening_with_media
}

fn settings_for_row(
    settings: &Settings,
    hotwords: &oneasr_core::HotwordStore,
    task: &Task,
    lang: oneasr_core::i18n::UiLang,
) -> Settings {
    let mut row = settings.clone();

    row.language = task.language.clone();
    row.hotword_run = hotwords.resolve_run(task.hotword_group.as_deref(), &task.language, lang);
    // 挂文稿的任务一律走 CTC：指南、`start_blocker_for` 和 CLI 的 `align` 子命令
    // 都是这个口径，不能门禁查 CTC、真跑却用设置里选的那个。
    if task.has_script() {
        row.select_aligner_model(oneasr_core::ModelId::OmniAsrCtc300M);
    }
    row
}

pub(crate) const MAX_DROP_DEPTH: usize = 8;

pub(crate) fn expand_dropped_dirs(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for path in paths {
        if path.is_dir() {
            collect_dropped_files(&path, 0, &mut out);
        } else {
            out.push(path);
        }
    }
    out
}

fn collect_dropped_files(dir: &std::path::Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth >= MAX_DROP_DEPTH {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut children: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    children.sort();
    for path in children {
        if path.is_dir() {
            collect_dropped_files(&path, depth + 1, out);
        } else if crate::app::task::is_media_path(&path)
            || oneasr_core::transcript::TRANSCRIPT_EXTS.iter().any(|ext| {
                path.extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case(ext))
            })
        {
            out.push(path);
        }
    }
}

fn settings_load_failed(report: &oneasr_core::SettingsLoadReport) -> bool {
    report.read_error.is_some() || report.parse_error.is_some()
}

fn hotword_load_failed(report: &oneasr_core::hotword::HotwordLoadReport) -> bool {
    report.read_error.is_some() || report.parse_error.is_some()
}

fn log_settings_report(report: &oneasr_core::SettingsLoadReport) {
    if !report.is_notable() {
        return;
    }
    let path = report
        .config_path
        .as_ref()
        .map_or_else(|| "<none>".to_string(), |p| p.display().to_string());
    let mut line = format!("settings load report: path={path} found={}", report.found);
    if let Some(e) = &report.read_error {
        line.push_str(&format!(" read_error={e}"));
    }
    if let Some(e) = &report.parse_error {
        line.push_str(&format!(" parse_error={e}"));
    }
    if !report.repairs.is_empty() {
        line.push_str(&format!(" repairs={:?}", report.repairs));
    }
    crate::crashlog::log_warn(line);
}

fn log_hotword_report(report: &oneasr_core::hotword::HotwordLoadReport) {
    if report.is_notable() {
        crate::crashlog::log_warn(format!("hotword load report: {}", report.summary()));
    }
}

fn history_query_active(query: &str) -> bool {
    !query.trim().is_empty()
}

fn restore_saved_settings(current: &mut Settings, saved: &Settings) {
    *current = saved.clone();
}

impl OneAsrApp {
    pub(crate) fn new(cx: &mut Context<Self>, initial: Vec<PathBuf>) -> Self {
        let (settings, settings_report) = Settings::load_with_report();
        log_settings_report(&settings_report);

        oneasr_core::i18n::set_ui_lang(settings.resolved_ui_language());
        let (hotwords, hotword_report) = oneasr_core::HotwordStore::load();
        log_hotword_report(&hotword_report);
        let startup_notice = if settings_load_failed(&settings_report) {
            Some(Notice::warn(crate::i18n::t(L::SETTINGS_LOAD_FAILED)))
        } else if hotword_load_failed(&hotword_report) {
            Some(Notice::warn(crate::i18n::t(L::HOTWORDS_LOAD_FAILED)))
        } else {
            None
        };
        let (tx, rx) = mpsc::channel();
        let settings_scroll = ScrollHandle::new();
        let models_scroll = ScrollHandle::new();
        let models_hover = std::collections::BTreeMap::new();
        let manual_scroll = ScrollHandle::new();

        let in_setup = first_setup(settings.welcome_done, !initial.is_empty());
        let mut app = Self {
            focus: cx.focus_handle(),
            queue_focus: cx.focus_handle(),
            queue_scroll: VirtualListScrollHandle::new(),
            transcript_scroll: VirtualListScrollHandle::new(),
            history_scroll: VirtualListScrollHandle::new(),
            screen: crate::ui::Screen::Queue,
            setup: in_setup.then(|| crate::ui::setup::SetupState::from_settings(&settings)),
            manual_tab: crate::ui::manual::ManualTab::Features,
            tasks: Vec::new(),
            settings: settings.clone(),
            selected: None,
            picking: false,
            notice: startup_notice,
            undo: None,
            clear_confirm: None,
            running_id: None,
            worker: None,
            session: crate::app::session::JobSession::new(),
            resident: (false, false),
            halt_release: false,
            progress: None,
            settings_snapshot: settings,
            update: UpdateState::Idle,
            settings_dirty: false,
            settings_scroll,
            models_scroll,
            models_hover,
            manual_scroll,
            hotwords_saved: hotwords.clone(),
            hotwords,
            hotword_dirty: false,
            hotword_group: None,
            hotword_rename: None,
            rename_sub: None,
            hotword_new_word: None,
            word_sub: None,
            transcript_edit: None,
            transcript_guide: None,
            transcript_guide_drag: None,
            edit_sub: None,
            downloading: std::collections::BTreeMap::new(),
            download_cancel: std::collections::BTreeMap::new(),
            stats: oneasr_core::stats::summarize(&oneasr_core::stats::load(
                &oneasr_core::paths::data_dir(),
            )),
            stats_hover: None,
            recent: Vec::new(),
            history: crate::history::load_all(&crate::history::root_dir()),
            history_checked: std::collections::BTreeSet::new(),
            history_search: None,
            history_sub: None,
            history_query: String::new(),
            history_export: None,
            batch: None,
            run_started: None,
            tx,
            rx,
        };

        if app.notice.is_none()
            && let Err(reason) = app.settings.can_start()
        {
            app.notice = Some(blocked_notice(reason));
        }
        app.start_pump(cx);
        app.restore_queue(cx);
        if !initial.is_empty() {
            app.add_paths(initial, cx);
        }
        app
    }

    fn resume_hint_for(task: &Task, settings: &Settings) -> Option<String> {
        let kind = if task.has_script() {
            oneasr_core::task::TaskKind::Transcript
        } else {
            oneasr_core::task::TaskKind::Transcribe
        };
        let store = oneasr_core::task::WorkStore::open(
            &oneasr_core::paths::data_dir(),
            &task.path,
            kind,
            settings,
        )
        .ok()?;
        let progress = store.progress()?;
        if progress.aligned > 0 && progress.segments > 0 {
            return Some(crate::i18n::resume_hint(
                oneasr_core::AsrStage::Aligning,
                progress.aligned,
                progress.segments,
            ));
        }
        if progress.transcribed > 0 && progress.chunks > 0 {
            return Some(crate::i18n::resume_hint(
                oneasr_core::AsrStage::Transcribing,
                progress.transcribed,
                progress.chunks,
            ));
        }
        if progress.has_wav {
            return Some(crate::i18n::t(L::TASK_RESUME_CONVERTED).to_owned());
        }
        None
    }

    fn queue_records(&self) -> Vec<oneasr_core::task::QueueRecord> {
        self.tasks
            .iter()
            .filter(|task| task.status != TaskStatus::Done)
            .map(|task| oneasr_core::task::QueueRecord {
                id: task.id.clone(),
                path: task.path.display().to_string(),
                name: task.name.clone(),
                size_bytes: task.size_bytes,
                duration_secs: task.duration_seconds(),
                language: task.language.clone(),
                hotword_group: task.hotword_group.clone(),
                transcript: task
                    .transcript
                    .as_ref()
                    .and_then(|staged| staged.path.as_ref())
                    .map(|path| path.display().to_string()),
                output_file: task
                    .output_file
                    .as_ref()
                    .map(|path| path.display().to_string()),
                status: match task.status {
                    TaskStatus::Processing => "running",
                    TaskStatus::Queued => "queued",
                    _ => "pending",
                }
                .to_owned(),
                queue_seq: task.queue_seq,
            })
            .collect()
    }

    fn save_queue(&self) {
        oneasr_core::task::save_index(&oneasr_core::paths::data_dir(), &self.queue_records());
    }

    fn restore_queue(&mut self, cx: &mut Context<Self>) {
        let data_root = oneasr_core::paths::data_dir();
        let records = oneasr_core::task::load_index(&data_root);
        if records.is_empty() {
            return;
        }
        let mut interrupted = 0usize;
        for record in records {
            let interrupted_row = record.restored().interrupted;
            let path = std::path::PathBuf::from(&record.path);
            let mut task = Task::from_path(path, record.language.clone());
            task.id = record.id;
            task.hotword_group = record.hotword_group;
            if let Some(secs) = record.duration_secs {
                task.duration = crate::app::task::DurationState::Known(secs);
            }
            if let Some(raw) = record.transcript.as_ref().map(std::path::PathBuf::from)
                && let Ok(transcript) = oneasr_core::transcript::read_transcript(&raw)
            {
                task.transcript = Some(crate::app::task::StagedTranscript::from_core(
                    &transcript,
                    Some(raw),
                ));
            }
            task.output_file = record.output_file.as_ref().map(std::path::PathBuf::from);
            if interrupted_row {
                interrupted += 1;
                task.interrupted = true;
                task.status = TaskStatus::Error;

                task.error = None;
                task.resume_hint = Self::resume_hint_for(&task, &self.settings);
            }
            self.tasks.push(task);
        }
        let keep: Vec<String> = self
            .tasks
            .iter()
            .map(|task| oneasr_core::task::work_dir_name(&task.path))
            .collect();
        oneasr_core::task::gc_work(
            &data_root,
            &keep,
            std::time::Duration::from_secs(7 * 24 * 3600),
            std::time::SystemTime::now(),
        );
        self.notice = Some(Notice::info(crate::i18n::queue_restored(
            self.tasks.len(),
            interrupted,
        )));
        cx.notify();
    }

    fn start_pump(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(100))
                    .await;

                match crate::tray::poll() {
                    Some(crate::tray::TrayCommand::Show) => {
                        let _ = this.update(cx, |_, cx| crate::tray::show_window(cx));
                    }
                    Some(crate::tray::TrayCommand::Quit) => {
                        let guard = this.update(cx, |this, cx| {
                            crate::tray::show_window(cx);
                            this.close_guard()
                        });
                        match guard {
                            Ok(Some(confirm)) => {
                                let app = this.clone();
                                if let Some(handle) = crate::tray::window_handle() {
                                    let _ = handle.update(cx, move |_root, window, cx| {
                                        open_confirm_dialog(window, cx, app.clone(), confirm);
                                    });
                                }
                            }
                            Ok(None) => {
                                let _ = this.update(cx, |_, cx| {
                                    crate::tray::shutdown();
                                    cx.quit();
                                });
                                break;
                            }
                            Err(_) => break,
                        }
                    }
                    None => {}
                }

                let _ = this.update(cx, |this, _| {
                    let tooltip = match this.progress.as_ref() {
                        Some(stage) if !stage.is_empty() => format!("OneAsr · {stage}"),
                        _ => "OneAsr".to_owned(),
                    };
                    crate::tray::set_tooltip(&tooltip);
                });

                let Ok(messages) = this.update(cx, |this, _| this.drain()) else {
                    break;
                };

                let _ = this.update(cx, |this, cx| {
                    let mut changed = false;
                    if this
                        .undo
                        .take_if(|undo| !undo.live(Instant::now()))
                        .is_some()
                    {
                        changed = true;
                    }
                    let transient = this
                        .notice
                        .as_ref()
                        .is_some_and(|n| Notice::transient(n.kind, n.sticky));
                    if transient
                        && this
                            .notice
                            .as_ref()
                            .is_some_and(|n| n.at.elapsed() >= Duration::from_secs(3))
                    {
                        this.notice = None;
                        changed = true;
                    }

                    if changed {
                        cx.notify();
                    }
                });
                for msg in messages {
                    let _ = this.update(cx, |this, cx| this.apply(msg, cx));
                }
            }
        })
        .detach();
    }

    fn drain(&mut self) -> Vec<Msg> {
        let mut out = Vec::new();
        while let Ok(msg) = self.rx.try_recv() {
            out.push(msg);
        }
        out
    }

    fn apply(&mut self, msg: Msg, cx: &mut Context<Self>) {
        match msg {
            Msg::Picked(paths) => {
                self.picking = false;
                self.add_paths(paths, cx);
            }
            Msg::UpdateChecked(result) => {
                self.update = match result {
                    Ok(oneasr_core::update::UpdateStatus::UpToDate(_version)) => {
                        UpdateState::UpToDate
                    }
                    Ok(oneasr_core::update::UpdateStatus::Newer { tag, url }) => {
                        UpdateState::Available { tag, url }
                    }
                    Err(reason) => UpdateState::Failed(reason),
                };
                cx.notify();
            }
            Msg::Worker(msg) => self.apply_worker(msg, cx),
            Msg::DownloadProgress {
                key,
                percent,
                message,
            } => {
                if let Some(pct) = self.downloading.get_mut(&key) {
                    *pct = percent;
                }
                self.notice = Some(Notice::info(message));
                cx.notify();
            }
            Msg::DownloadDone {
                key,
                ok,
                cancelled,
                message,
            } => {
                self.downloading.remove(&key);
                self.download_cancel.remove(&key);
                // 取消不该标红，也不该留在 Setup 的错误表里。
                if let Some(setup) = self.setup.as_mut() {
                    if ok || cancelled {
                        setup.errors.remove(&key);
                    } else {
                        setup.errors.insert(key.clone(), message.clone());
                    }
                }
                self.notice = Some(if ok {
                    Notice::ok(message)
                } else if cancelled {
                    Notice::info(message)
                } else {
                    Notice::error(message)
                });
                cx.notify();
            }
            Msg::DirPicked { target, path } => {
                self.picking = false;
                let Some(path) = path else {
                    cx.notify();
                    return;
                };

                let per_model = matches!(target, DirTarget::Model(_));
                apply_dir_pick(&mut self.settings, target, path);
                if per_model {
                    self.notice = Some(match self.settings.save() {
                        Ok(_) => {
                            self.settings_snapshot = self.settings.clone();
                            if let Some(worker) = self.worker.as_ref() {
                                worker.sync_settings(&self.settings);
                            }
                            Notice::ok(crate::i18n::t(L::PATH_UPDATED))
                        }
                        Err(err) => Notice::error(err),
                    });
                } else {
                    self.settings_dirty = true;
                    self.notice = Some(Notice::info(crate::i18n::t(L::PATH_UPDATED)));
                }
                cx.notify();
            }
            Msg::HistoryDirPicked { path, formats } => {
                self.picking = false;
                if let Some(dest) = path {
                    self.export_history_to(&dest, formats, cx);
                }
                cx.notify();
            }
            Msg::TranscriptPicked { id, path } => {
                self.picking = false;
                if let Some(path) = path {
                    self.attach_transcript(&id, path, cx);
                } else {
                    cx.notify();
                }
            }
            Msg::TranscriptBroken { id, input, text } => {
                if let Some(st) = self
                    .tasks
                    .iter_mut()
                    .find(|t| t.id == id && t.script().map(|s| s.text()) == Some(input.as_str()))
                    .and_then(|t| t.script_mut())
                {
                    let changed = text != input;
                    st.set_text(text);
                    self.notice = Some(if changed {
                        Notice::ok(crate::i18n::t(L::SPLIT_DONE))
                    } else {
                        Notice::info(crate::i18n::t(L::SPLIT_NO_CHANGE))
                    });
                }
                cx.notify();
            }
            Msg::Duration { id, secs } => {
                if let Some(task) = self.tasks.iter_mut().find(|t| t.id == id) {
                    task.duration = match secs {
                        Some(s) => crate::app::task::DurationState::Known(s),
                        None => crate::app::task::DurationState::Unknown,
                    };
                }
                cx.notify();
            }
        }
    }

    pub(crate) fn pick_files(&mut self, cx: &mut Context<Self>) {
        if self.picking {
            return;
        }
        self.picking = true;
        let tx = self.tx.clone();

        let mut exts = oneasr_core::media::supported_exts();
        exts.extend_from_slice(oneasr_core::transcript::TRANSCRIPT_EXTS);
        let title = crate::i18n::t(L::ADD_FILE_TITLE);
        let filter = crate::i18n::t(L::ADD_FILE_FILTER);

        cx.background_executor()
            .spawn(async move {
                let picked = rfd::FileDialog::new()
                    .set_title(title)
                    .add_filter(filter, &exts)
                    .pick_files();
                let _ = tx.send(Msg::Picked(picked.unwrap_or_default()));
            })
            .detach();
        cx.notify();
    }

    pub(crate) fn add_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let paths = expand_dropped_dirs(paths);
        let (media, scripts) = split_dropped(&paths);

        let first_new = self.tasks.len();
        let mut added = 0usize;
        for path in media.iter().cloned() {
            if !accept_input_path(&path) {
                continue;
            }
            if self.tasks.iter().any(|t| t.path == path) {
                continue;
            }
            let mut task = Task::from_path(path, self.settings.language.clone());

            task.hotword_group = reconcile_hotword_group(
                &self.hotwords,
                &task.language,
                self.hotwords.new_task_group(&task.language),
            );
            let id = task.id.clone();
            let probe_path = task.path.clone();
            let tx = self.tx.clone();
            oneasr_core::probe_duration_async(probe_path, move |secs| {
                let _ = tx.send(Msg::Duration { id, secs });
            });
            self.tasks.push(task);
            added += 1;
        }

        let mut paired = 0usize;
        for script in scripts {
            let rows: Vec<(PathBuf, bool)> = self.tasks[first_new..]
                .iter()
                .map(|t| (t.path.clone(), t.transcript.is_some()))
                .collect();
            let target = script_target(&rows, &script).map(|ix| first_new + ix);
            match target {
                Some(ix) => {
                    if let Ok(t) = oneasr_core::transcript::read_transcript(&script) {
                        self.tasks[ix].transcript = Some(
                            crate::app::task::StagedTranscript::from_core(&t, Some(script.clone())),
                        );
                        paired += 1;
                    }
                }
                None => match self.selected.clone() {
                    Some(id) => self.attach_transcript(&id, script.clone(), cx),
                    None => {
                        self.notice = Some(Notice::error(crate::i18n::t(L::SCRIPT_NO_MEDIA)));
                    }
                },
            }
        }
        if added > 0 {
            self.notice = Some(Notice::info(if paired > 0 {
                crate::i18n::script_paired(paired)
            } else {
                crate::i18n::tasks_added(added)
            }));

            if jumps_to_queue(self.screen, added) {
                self.screen = crate::ui::Screen::Queue;
            }

            self.queue_scroll
                .scroll_to_item(self.tasks.len().saturating_sub(1), ScrollStrategy::Bottom);
        }
        self.save_queue();
        cx.notify();
    }

    pub(crate) fn remove_task(&mut self, id: &str, cx: &mut Context<Self>) {
        let running = self
            .tasks
            .iter()
            .any(|t| t.id == id && t.status == TaskStatus::Processing);
        if running {
            self.stop_task(id, cx);
        }
        let (kept, selected, snapshot) = snapshot_before_destructive(
            std::mem::take(&mut self.tasks),
            self.selected.take(),
            Some(id),
            Instant::now(),
            UndoKind::Remove,
        );
        self.tasks = kept;
        self.selected = selected;
        self.undo = Some(snapshot);
        self.save_queue();
        cx.notify();
    }

    pub(crate) fn clear_armed(&self) -> bool {
        self.clear_confirm
            .is_some_and(|at| at.elapsed() < CLEAR_CONFIRM_WINDOW)
    }

    pub(crate) fn clear_all(&mut self, cx: &mut Context<Self>) {
        let needs = clear_needs_confirm(&self.tasks);
        let armed = self
            .clear_confirm
            .is_some_and(|at| at.elapsed() < CLEAR_CONFIRM_WINDOW);
        if needs && !armed {
            self.clear_confirm = Some(Instant::now());
            self.notice = Some(Notice::warn(crate::i18n::t(L::CLEAR_RUNNING_CONFIRM)));
            cx.notify();
            return;
        }
        self.clear_confirm = None;
        if needs {
            self.halt_run();
        }
        let (kept, selected, snapshot) = snapshot_before_destructive(
            std::mem::take(&mut self.tasks),
            self.selected.take(),
            None,
            Instant::now(),
            UndoKind::Clear,
        );
        self.tasks = kept;
        self.selected = selected;
        self.undo = Some(snapshot);
        self.batch = None;
        self.save_queue();
        cx.notify();
    }

    fn run_in_flight(&self) -> bool {
        self.running_id.is_some()
    }

    fn halt_run(&mut self) {
        if self.session.is_idle() {
            if let Some(worker) = self.worker.as_ref() {
                worker.release();
            }
            self.resident = (false, false);
        } else {
            self.session.request_cancel();
            self.halt_release = true;
            self.progress = Some(crate::i18n::t(L::TASK_STOPPING).to_owned());
        }
        for t in &mut self.tasks {
            if t.status == TaskStatus::Queued {
                t.status = TaskStatus::Pending;
                t.queue_seq = None;
            }
        }

        self.batch = None;
        self.save_queue();
    }

    pub(crate) fn undo_live(&self) -> Option<&UndoState> {
        self.undo.as_ref().filter(|u| u.live(Instant::now()))
    }

    pub(crate) fn undo_last(&mut self, cx: &mut Context<Self>) {
        match self.undo.take_if(|u| u.live(Instant::now())) {
            Some(state) => {
                state.restore(&mut self.tasks, &mut self.selected);
                self.notice = Some(Notice::info(crate::i18n::t(L::UNDONE)));
            }
            None => self.undo = None,
        }
        cx.notify();
    }

    pub(crate) fn select(&mut self, id: &str, cx: &mut Context<Self>) {
        self.selected = Some(id.to_owned());
        cx.notify();
    }

    pub(crate) fn clear_selection(&mut self, cx: &mut Context<Self>) {
        if self.selected.is_some() {
            self.selected = None;
            cx.notify();
        }
    }

    pub fn engine_status(&self) -> (EngineStatus, EngineStatus) {
        let asr_err = oneasr_core::asr::check_asr_model_dir(&self.settings.asr_model_dir).err();
        let timed_output = self.settings.output_srt || self.settings.output_ass;
        let align_err = if timed_output {
            oneasr_core::asr::check_aligner_model_dir(&self.settings.aligner_model_dir).err()
        } else {
            None
        };
        (
            EngineStatus {
                label: self.settings.asr_model.replace("-hf", ""),
                ready: asr_err.is_none(),
                skipped: None,
                reason: asr_err.map(|e| e.to_string()),
            },
            EngineStatus {
                label: self.settings.aligner_model.replace("-hf", ""),
                ready: timed_output && align_err.is_none(),
                skipped: (!timed_output).then(|| crate::i18n::t(L::NOT_NEEDED_TXT).to_owned()),
                reason: align_err.map(|e| e.to_string()),
            },
        )
    }

    pub fn sensevoice_status(&self) -> EngineStatus {
        let err = oneasr_core::asr::check_sensevoice_model_dir(
            &self.settings.resolved_sensevoice_model_dir(),
        )
        .err();
        EngineStatus {
            label: oneasr_core::ModelId::SenseVoiceSmall.as_str().to_owned(),
            ready: err.is_none(),
            skipped: None,
            reason: err.map(|e| e.to_string()),
        }
    }

    pub(crate) fn selected_task(&self) -> Option<&Task> {
        let id = self.selected.as_deref()?;
        self.tasks.iter().find(|t| t.id == id)
    }

    pub(crate) fn open_transcript_for(&mut self, id: &str, cx: &mut Context<Self>) {
        let attached = self
            .tasks
            .iter()
            .find(|t| t.id == id)
            .map(|t| t.script().is_some())
            .unwrap_or(false);
        self.selected = Some(id.to_owned());
        if attached {
            self.screen = crate::ui::Screen::Transcript;
            cx.notify();
        } else {
            self.pick_transcript(id, cx);
        }
    }

    pub(crate) fn go_screen(
        &mut self,
        screen: crate::ui::Screen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.screen == screen {
            return;
        }
        self.screen = screen;
        if screen == crate::ui::Screen::Queue {
            self.queue_focus.focus(window, cx);
        }
        match screen {
            crate::ui::Screen::Hotwords => {
                if self.hotword_group.is_none() {
                    self.hotword_group = self.hotword_current();
                }

                self.ensure_hotword_input(window, cx);
            }
            crate::ui::Screen::History => self.ensure_history_search(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn move_queue_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.screen != crate::ui::Screen::Queue || self.tasks.is_empty() {
            return;
        }
        let current = self
            .selected
            .as_deref()
            .and_then(|id| self.tasks.iter().position(|t| t.id == id));
        if let Some(ix) = next_selection(current, self.tasks.len(), delta) {
            self.selected = Some(self.tasks[ix].id.clone());
            self.queue_scroll.scroll_to_item(ix, ScrollStrategy::Center);
        }
        cx.notify();
    }

    pub(crate) fn select_prev_row(&mut self, cx: &mut Context<Self>) {
        self.move_queue_selection(-1, cx);
    }

    pub(crate) fn select_next_row(&mut self, cx: &mut Context<Self>) {
        self.move_queue_selection(1, cx);
    }

    pub(crate) fn start_selected_row(&mut self, cx: &mut Context<Self>) {
        let Some(task) = self.selected_task().cloned() else {
            return;
        };
        if task.status.locks_row_actions() || task.status == TaskStatus::Queued {
            self.stop_task(&task.id, cx);
        } else {
            self.start_task(&task.id, cx);
        }
    }

    pub(crate) fn delete_selected_row(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.selected.clone() else {
            return;
        };
        self.remove_task(&id, cx);
    }

    pub(crate) fn go_to_queue(&mut self, cx: &mut Context<Self>) {
        self.screen = crate::ui::Screen::Queue;
        cx.notify();
    }

    // ---- 首启向导 -------------------------------------------------------

    /// 按模型 id 查真实就绪态（不依赖当前选中的角色）。
    pub(crate) fn model_ready(&self, id: ModelId) -> bool {
        let dir = self.model_home_dir(id);
        match id.kind() {
            ModelKind::Asr => oneasr_core::asr::check_asr_model_dir(&dir).is_ok(),
            ModelKind::Align => oneasr_core::asr::check_aligner_model_dir(&dir).is_ok(),
            ModelKind::Hotword => oneasr_core::asr::check_sensevoice_model_dir(&dir).is_ok(),
        }
    }

    fn setup_state_mut(&mut self) -> Option<&mut crate::ui::setup::SetupState> {
        self.setup.as_mut()
    }

    pub(crate) fn setup_go(
        &mut self,
        step: crate::ui::setup::SetupStep,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(s) = self.setup_state_mut() {
            s.step = step;
        }
        cx.notify();
    }

    pub(crate) fn setup_next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = self
            .setup
            .as_ref()
            .and_then(|s| s.step.next())
            .unwrap_or(crate::ui::setup::SetupStep::Formats);
        self.setup_go(next, window, cx);
    }

    pub(crate) fn setup_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prev = self.setup.as_ref().and_then(|s| s.step.prev());
        if let Some(prev) = prev {
            self.setup_go(prev, window, cx);
        }
        // 第一步不响应 Escape，避免误触跳过首启。
    }

    pub(crate) fn setup_set_language(&mut self, lang: &str, cx: &mut Context<Self>) {
        if let Some(s) = self.setup_state_mut() {
            s.language = lang.to_owned();
        }
        cx.notify();
    }

    pub(crate) fn setup_set_format(
        &mut self,
        which: &'static str,
        on: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(s) = self.setup_state_mut() {
            // Checkbox 关掉最后一种时后端会拦；这里只接受变 true 或还有其它格式时的 false。
            let count = [s.output_srt, s.output_txt, s.output_ass]
                .into_iter()
                .filter(|v| *v)
                .count();
            let can_off = count > 1;
            match which {
                "srt" => s.output_srt = on || (s.output_srt && !can_off),
                "ass" => s.output_ass = on || (s.output_ass && !can_off),
                "txt" => s.output_txt = on || (s.output_txt && !can_off),
                _ => {}
            }
        }
        cx.notify();
    }

    pub(crate) fn setup_set_asr(&mut self, base: ModelId, cx: &mut Context<Self>) {
        if let Some(s) = self.setup_state_mut() {
            s.asr_base = base.asr_base();
        }
        cx.notify();
    }

    pub(crate) fn setup_set_quant(&mut self, on: bool, cx: &mut Context<Self>) {
        if let Some(s) = self.setup_state_mut() {
            s.asr_quantized = on;
        }
        cx.notify();
    }

    pub(crate) fn setup_set_aligner(&mut self, id: ModelId, cx: &mut Context<Self>) {
        if let Some(s) = self.setup_state_mut() {
            s.aligner = id;
        }
        cx.notify();
    }

    /// 第 4 步 → 第 5 步：把草稿统一落盘。失败则停在原步并就地报错。
    pub(crate) fn setup_commit_then_next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let draft = self.setup.as_ref().cloned();
        let Some(draft) = draft else {
            return;
        };
        self.settings.language = oneasr_core::lang::normalize_source_language(&draft.language);
        self.settings.output_srt = draft.output_srt;
        self.settings.output_txt = draft.output_txt;
        self.settings.output_ass = draft.output_ass;
        self.settings.select_asr_model(draft.effective_asr());
        self.settings.select_aligner_model(draft.aligner);
        match self.settings.save() {
            Ok(_) => {
                self.settings_snapshot = self.settings.clone();
                self.settings_dirty = false;
                if let Some(worker) = self.worker.as_ref() {
                    worker.sync_settings(&self.settings);
                }
                self.setup_go(crate::ui::setup::SetupStep::Download, window, cx);
            }
            Err(err) => {
                self.notice = Some(Notice::error(err));
                cx.notify();
            }
        }
    }

    pub(crate) fn setup_download_required(&mut self, cx: &mut Context<Self>) {
        let required = self
            .setup
            .as_ref()
            .map(|s| s.required_models())
            .unwrap_or_default();
        for id in required {
            if !self.model_ready(id) && !self.downloading.contains_key(id.as_str()) {
                self.download_model_id(id, cx);
            }
        }
    }

    pub(crate) fn setup_cancel_download_by_key(&mut self, key: &str, cx: &mut Context<Self>) {
        if let Some(handle) = self.download_cancel.get(key).cloned() {
            handle.cancel();
        }
        // 取消走 DownloadDone(cancelled)，那里统一清 downloading / errors。
        cx.notify();
    }

    /// 完成向导：写 welcome_done，关掉向导，切到目标屏并交接焦点。
    pub(crate) fn setup_finish_to(
        &mut self,
        target: Option<crate::ui::Screen>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings.welcome_done = true;
        match self.settings.save() {
            Ok(_) => {
                self.settings_snapshot = self.settings.clone();
                self.settings_dirty = false;
                self.setup = None;
                if let Some(screen) = target {
                    self.screen = screen;
                    if screen == crate::ui::Screen::Queue {
                        self.queue_focus.focus(window, cx);
                    }
                }
                self.notice = Some(Notice::ok(crate::i18n::t(L::WELCOME_DONE)));
            }
            Err(err) => {
                self.notice = Some(Notice::error(err));
            }
        }
        cx.notify();
    }

    pub(crate) fn select_next_task(&mut self, cx: &mut Context<Self>) {
        self.step_selection(1, cx);
    }

    pub(crate) fn select_prev_task(&mut self, cx: &mut Context<Self>) {
        self.step_selection(-1, cx);
    }

    fn step_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.tasks.is_empty() {
            return;
        }
        let current = self
            .selected
            .as_deref()
            .and_then(|id| self.tasks.iter().position(|t| t.id == id))
            .unwrap_or(0) as isize;
        let next = (current + delta).rem_euclid(self.tasks.len() as isize) as usize;
        self.selected = Some(self.tasks[next].id.clone());
        cx.notify();
    }

    pub fn queue_summary(&self) -> String {
        if self.tasks.is_empty() {
            return crate::i18n::t(L::QUEUE_EMPTY).into();
        }
        let pending = self
            .tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Pending)
            .count();
        let running = self
            .tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Processing)
            .count();
        let done = self
            .tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Done)
            .count();
        crate::i18n::queue_summary(self.tasks.len(), pending, running, done)
    }
}

impl OneAsrApp {
    pub(crate) fn start_all(&mut self, cx: &mut Context<Self>) {
        if let Some(reason) = self.start_blocker() {
            self.notice = Some(Notice::warn(reason));
            cx.notify();
            return;
        }
        let ids: Vec<String> = self
            .tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Pending)
            .map(|t| t.id.clone())
            .collect();
        if ids.is_empty() {
            self.notice = Some(Notice::info(crate::i18n::t(L::NO_PENDING)));
            cx.notify();
            return;
        }

        assign_queue_positions(&mut self.tasks, true);
        if !self.run_in_flight()
            && let Some(first) = self
                .tasks
                .iter()
                .filter(|t| t.status == TaskStatus::Queued)
                .min_by_key(|t| t.queue_seq.unwrap_or(u64::MAX))
                .map(|t| t.id.clone())
        {
            self.spawn_task(&first, cx);
        }
        self.save_queue();
        cx.notify();
    }

    pub(crate) fn open_model_folder(&mut self, target: DirTarget, cx: &mut Context<Self>) {
        let dir = match target {
            DirTarget::Asr => self.settings.asr_model_dir.clone(),
            DirTarget::Aligner => self.settings.aligner_model_dir.clone(),
            DirTarget::Output => self.settings.resolved_output_dir(),
            DirTarget::Model(id) => self.settings.model_dir(id),
        };
        if let Err(err) = crate::shell::open_dir(&dir) {
            self.notice = Some(Notice::error(err));
        }
        cx.notify();
    }

    pub(crate) fn set_language(&mut self, id: &str, lang: &str, cx: &mut Context<Self>) {
        if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
            t.language = lang.to_owned();

            t.hotword_group =
                reconcile_hotword_group(&self.hotwords, &t.language, t.hotword_group.clone());
        }
        self.save_queue();
        cx.notify();
    }

    pub(crate) fn set_hotword_group(
        &mut self,
        id: &str,
        group: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id)
            && oneasr_core::lang::supports_hotwords(&t.language)
        {
            t.hotword_group = group;
        }
        self.save_queue();
        cx.notify();
    }

    pub(crate) fn apply_language_to_all(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(language) = self
            .tasks
            .iter()
            .find(|t| t.id == id)
            .map(|t| t.language.clone())
        else {
            return;
        };
        let mut changed = 0usize;
        for row in &mut self.tasks {
            if row.id == id || row.status.locks_row_actions() {
                continue;
            }
            row.language = language.clone();
            row.hotword_group =
                reconcile_hotword_group(&self.hotwords, &row.language, row.hotword_group.take());
            changed += 1;
        }
        self.notice = Some(Notice::info(crate::i18n::applied_to_all(changed)));
        cx.notify();
    }

    pub(crate) fn attach_transcript(&mut self, id: &str, path: PathBuf, cx: &mut Context<Self>) {
        if self
            .transcript_edit
            .as_ref()
            .is_some_and(|(task_id, _, _)| task_id == id)
        {
            self.transcript_edit = None;
            self.edit_sub = None;
        }
        match oneasr_core::transcript::read_transcript(&path) {
            Ok(t) => {
                let staged = crate::app::task::StagedTranscript::from_core(&t, Some(path));
                if let Some(task) = self.tasks.iter_mut().find(|t| t.id == id) {
                    task.transcript = Some(staged);
                }
                self.notice = Some(Notice::ok(crate::i18n::t(L::SCRIPT_ATTACHED_OK)));
            }
            Err(err) => self.notice = Some(Notice::error(err.to_string())),
        }
        cx.notify();
    }

    pub(crate) fn pick_transcript(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.picking {
            return;
        }
        self.picking = true;
        let tx = self.tx.clone();
        let id = id.to_owned();
        let exts = oneasr_core::transcript::TRANSCRIPT_EXTS;
        cx.background_executor()
            .spawn(async move {
                let path = rfd::FileDialog::new()
                    .add_filter("Transcript", exts)
                    .pick_file();
                let _ = tx.send(Msg::TranscriptPicked { id, path });
            })
            .detach();
        cx.notify();
    }

    pub(crate) fn remove_transcript(&mut self, id: &str, cx: &mut Context<Self>) {
        let before = std::mem::take(&mut self.tasks);
        let mut after = before.clone();
        if let Some(t) = after.iter_mut().find(|t| t.id == id) {
            t.transcript = None;
        }
        self.tasks = after;
        self.undo = Some(UndoState {
            tasks: before,
            selected: self.selected.clone(),
            removed: 0,
            kind: UndoKind::Script,
            at: Instant::now(),
        });
        cx.notify();
    }

    pub(crate) fn smart_break(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some((input, lang)) = self.tasks.iter().find(|t| t.id == id).and_then(|t| {
            t.script()
                .map(|s| (s.text().to_owned(), t.language.clone()))
        }) else {
            return;
        };
        let preset = self.settings.subtitle_length_preset.clone();
        let tx = self.tx.clone();
        let job_id = id.to_owned();
        cx.background_executor()
            .spawn(async move {
                let text = broken_text(&input, &lang, &preset);
                let _ = tx.send(Msg::TranscriptBroken {
                    id: job_id,
                    input,
                    text,
                });
            })
            .detach();
        self.notice = Some(Notice::info(crate::i18n::t(L::SPLITTING)));
        cx.notify();
    }

    pub(crate) fn request_polish(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .tasks
            .iter()
            .find(|t| t.id == id)
            .and_then(|t| t.script())
            .is_none()
        {
            return;
        }
        self.present_confirm(
            window,
            cx,
            Confirm {
                kind: ConfirmKind::Polish {
                    task: id.to_owned(),
                },
                title: crate::i18n::t(L::POLISH_TITLE).to_owned(),
                body: crate::i18n::t(L::POLISH_BODY).to_owned(),
                primary: crate::i18n::t(L::POLISH_OK).to_owned(),
                secondary: None,
                cancel: crate::i18n::t(L::HISTORY_EXPORT_CANCEL).to_owned(),
                primary_danger: false,
                secondary_danger: false,
            },
        );
    }

    fn polish_now(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(st) = self
            .tasks
            .iter_mut()
            .find(|t| t.id == id)
            .and_then(|t| t.script_mut())
        {
            let out = oneasr_core::subtitle::polish::polish_text(st.text());
            st.set_text(out);
        }
        self.notice = Some(Notice::ok(crate::i18n::t(L::POLISHED)));
        cx.notify();
    }

    pub(crate) fn reread_transcript(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dirty = self
            .tasks
            .iter()
            .find(|t| t.id == id)
            .and_then(|t| t.script())
            .is_some_and(|s| s.dirty());
        if !dirty {
            self.reread_transcript_now(id, cx);
            return;
        }
        let weak = cx.entity().downgrade();
        let id = id.to_owned();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let weak = weak.clone();
            let id = id.clone();
            alert
                .confirm()
                .title(crate::i18n::t(L::TR_REREAD_TITLE))
                .description(crate::i18n::t(L::TR_REREAD_DESC))
                .ok_text(crate::i18n::t(L::TR_REREAD_OK))
                .ok_variant(gpui_kit::component::button::ButtonVariant::Danger)
                .cancel_text(crate::i18n::t(L::HISTORY_EXPORT_CANCEL))
                .on_ok(move |_, _, cx| {
                    let _ = weak.update(cx, |this, cx| this.reread_transcript_now(&id, cx));
                    true
                })
        });
    }

    fn reread_transcript_now(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(path) = self
            .tasks
            .iter()
            .find(|t| t.id == id)
            .and_then(|t| t.script()?.path.clone())
        else {
            return;
        };
        match oneasr_core::transcript::read_transcript(&path) {
            Ok(parsed) => {
                let staged = crate::app::task::StagedTranscript::from_core(&parsed, Some(path));
                if let Some(task) = self.tasks.iter_mut().find(|t| t.id == id) {
                    task.transcript = Some(staged);
                }
            }
            Err(err) => self.notice = Some(Notice::error(err.to_string())),
        }
        cx.notify();
    }

    pub(crate) fn begin_edit_transcript_line(
        &mut self,
        id: &str,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.transcript_edit.is_some() {
            self.commit_transcript_line(cx);
        }
        let Some((locked, line)) = self.tasks.iter().find(|t| t.id == id).and_then(|t| {
            t.script().map(|st| {
                (
                    t.status.locks_transcript_actions(),
                    st.text().lines().nth(index).unwrap_or("").to_owned(),
                )
            })
        }) else {
            return;
        };
        if locked {
            self.notice = Some(Notice::warn(crate::i18n::t(L::TR_EDIT_LOCKED)));
            cx.notify();
            return;
        }
        let state = cx
            .new(|cx| gpui_kit::component::input::InputState::new(window, cx).default_value(line));
        let sub = cx.subscribe_in(&state, window, |this, _, event, _, cx| {
            use gpui_kit::component::input::InputEvent;
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                this.commit_transcript_line(cx);
            }
        });
        self.edit_sub = Some(sub);
        self.transcript_edit = Some((id.to_owned(), index, state));
        cx.notify();
    }

    pub(crate) fn commit_transcript_line(&mut self, cx: &mut Context<Self>) {
        let Some((id, index, state)) = self.transcript_edit.take() else {
            return;
        };
        self.edit_sub = None;
        let value = state.read(cx).value().trim().to_owned();
        if let Some(st) = self
            .tasks
            .iter_mut()
            .find(|t| t.id == id)
            .and_then(|t| t.script_mut())
        {
            st.set_line(index, value);
        }
        cx.notify();
    }

    pub(crate) fn save_transcript(&mut self, id: &str, cx: &mut Context<Self>) {
        let locked = self
            .tasks
            .iter()
            .find(|t| t.id == id)
            .is_none_or(|t| t.status.locks_transcript_actions());
        if locked {
            self.notice = Some(Notice::warn(crate::i18n::t(L::TR_EDIT_LOCKED)));
            cx.notify();
            return;
        }
        let outcome = self
            .tasks
            .iter_mut()
            .find(|t| t.id == id)
            .and_then(|t| t.script_mut())
            .map(|st| st.save());
        match outcome {
            Some(Ok(())) => {
                self.transcript_edit = None;
                self.edit_sub = None;
                self.beep(crate::sfx::Sfx::Click);
                self.notice = Some(Notice::ok(crate::i18n::t(L::TR_SAVED)));
            }
            Some(Err(err)) => self.notice = Some(Notice::error(err)),
            None => self.notice = Some(Notice::warn(crate::i18n::t(L::TR_SAVE_NO_PATH))),
        }
        cx.notify();
    }

    pub(crate) fn run_first(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.tasks.first().map(|t| t.id.clone()) {
            self.start_task(&id, cx);
        }
    }

    pub(crate) fn start_blocker(&self) -> Option<String> {
        self.settings.can_start().err()
    }

    pub(crate) fn start_blocker_for(&self, task: &Task) -> Option<String> {
        let row = settings_for_row(
            &self.settings,
            &self.hotwords,
            task,
            oneasr_core::i18n::ui_lang(),
        );
        if task.has_script() {
            row.can_start_transcript().err()
        } else {
            row.can_start().err()
        }
    }

    pub(crate) fn start_task(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(row) = self.tasks.iter().find(|t| t.id == id).cloned() else {
            return;
        };

        let needs_save = self
            .tasks
            .iter()
            .find(|t| t.id == id)
            .and_then(|t| t.transcript.as_ref())
            .is_some_and(|s| s.dirty());
        if needs_save {
            let outcome = self
                .tasks
                .iter_mut()
                .find(|t| t.id == id)
                .and_then(|t| t.transcript.as_mut())
                .map(|s| s.save());
            if let Some(Err(err)) = outcome {
                self.notice = Some(Notice::error(crate::i18n::script_save_blocked(&err)));
                cx.notify();
                return;
            }
        }
        if let Some(reason) = self.start_blocker_for(&row) {
            self.notice = Some(blocked_notice(reason));
            cx.notify();
            return;
        }

        self.batch.get_or_insert(BatchState::default());

        let has_queued = self.tasks.iter().any(|t| t.status == TaskStatus::Queued);
        if self.run_in_flight() || has_queued {
            let seq = self
                .tasks
                .iter()
                .filter_map(|t| t.queue_seq)
                .max()
                .unwrap_or(0)
                + 1;
            if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
                t.status = TaskStatus::Queued;
                t.queue_seq = Some(seq);
            }
            cx.notify();
            return;
        }
        self.spawn_task(id, cx);
    }

    fn spawn_task(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(index) = self.tasks.iter().position(|t| t.id == id) else {
            return;
        };
        let task = self.tasks[index].clone();
        if self.worker.is_none() {
            match crate::app::worker::WorkerHandle::spawn(self.tx.clone()) {
                Ok(worker) => self.worker = Some(worker),
                Err(err) => {
                    self.tasks[index].status = TaskStatus::Error;
                    self.tasks[index].error = Some(err.to_string());
                    self.notice = Some(Notice::error(crate::i18n::start_failed(&err.to_string())));
                    cx.notify();
                    return;
                }
            }
        }
        let row = settings_for_row(
            &self.settings,
            &self.hotwords,
            &task,
            oneasr_core::i18n::ui_lang(),
        );
        let Some(started) = self.session.try_start(task.id.clone()) else {
            return;
        };
        let job =
            crate::app::worker::JobSpec::from_task(started.job_id, &task, &row, started.cancel);
        if let Some(worker) = self.worker.as_ref() {
            worker.run(job);
        }
        self.running_id = Some(id.to_owned());
        self.run_started = Some(std::time::Instant::now());
        self.progress = Some(crate::i18n::t(L::TASK_PREPARING).to_owned());
        self.tasks[index].status = TaskStatus::Processing;

        self.tasks[index].interrupted = false;
        self.tasks[index].resume_hint = None;
        self.tasks[index].error = None;
        self.tasks[index].timing = None;
        self.tasks[index].queue_seq = None;
        self.save_queue();
        cx.notify();
    }

    fn release_after_task(&mut self) {
        if self.settings.resident_models {
            return;
        }
        if let Some(worker) = self.worker.as_ref() {
            worker.release();
        }
        self.resident = (false, false);
    }

    pub(crate) fn stop_all(&mut self, cx: &mut Context<Self>) {
        self.halt_run();
        self.notice = Some(Notice::info(crate::i18n::t(L::TASK_CANCELLED)));
        cx.notify();
    }

    pub(crate) fn stop_task(&mut self, id: &str, cx: &mut Context<Self>) {
        let status = self.tasks.iter().find(|t| t.id == id).map(|t| t.status);
        match status {
            Some(TaskStatus::Processing) => {
                if self.session.request_cancel() {
                    self.progress = Some(crate::i18n::t(L::TASK_STOPPING).to_owned());
                }
            }
            Some(TaskStatus::Queued) => {
                if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
                    t.status = TaskStatus::Pending;
                    t.queue_seq = None;
                }
                self.notice = Some(Notice::info(crate::i18n::t(L::TASK_CANCELLED)));
            }
            _ => {}
        }
        self.save_queue();
        cx.notify();
    }

    fn apply_run(
        &mut self,
        id: String,
        event: crate::app::worker::RunEvent,
        cx: &mut Context<Self>,
    ) {
        use crate::app::worker::RunEvent;

        match event {
            RunEvent::Stage { label, chunk } => {
                self.progress = Some(crate::app::worker::stage_text(&label, chunk));
            }

            RunEvent::Timing { label, ms } => {
                if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
                    t.timing
                        .get_or_insert_with(Default::default)
                        .push_stage(label, ms);
                }
            }
            RunEvent::Total { ms } => {
                if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
                    t.timing.get_or_insert_with(Default::default).total_ms = ms;
                }
            }
            RunEvent::Done { output } => {
                let media_sec = self
                    .tasks
                    .iter()
                    .find(|t| t.id == id)
                    .and_then(|t| t.duration_seconds())
                    .unwrap_or(0.0);
                let elapsed = self.run_ms(&id) as f64 / 1000.0;
                if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
                    t.status = TaskStatus::Done;
                    t.output_file = output.clone();
                }

                self.beep(crate::sfx::Sfx::Reminder);
                self.notice = Some(Notice::ok(crate::i18n::t(L::TASK_DONE)));
                if let Some(batch) = self.batch.as_mut() {
                    batch.ok += 1;
                    batch.media_sec += media_sec;
                    batch.process_sec += elapsed;
                }
                self.record_stats(&id, true, output.as_deref());
                self.record_history(&id, output.as_deref(), elapsed);
                self.reload_stats();
                self.finish_child(cx);
            }
            RunEvent::Failed { message, cancelled } => {
                if cancelled {
                    if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
                        t.status = TaskStatus::Pending;
                        t.queue_seq = None;
                        t.error = None;
                    }
                    self.notice = Some(Notice::info(crate::i18n::t(L::TASK_CANCELLED)));
                    self.finish_child(cx);
                    // 状态是在这条事件里改的，不走这条 notify 的话行会一直显示「处理中」。
                    cx.notify();
                    return;
                }
                if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
                    t.status = TaskStatus::Error;
                    t.error = Some(message.clone());
                }
                self.beep(crate::sfx::Sfx::Reminder);
                self.notice = Some(Notice::error(message));
                let elapsed = self.run_ms(&id) as f64 / 1000.0;
                if let Some(batch) = self.batch.as_mut() {
                    batch.err += 1;
                    batch.process_sec += elapsed;
                }
                self.record_stats(&id, false, None);
                self.reload_stats();
                self.finish_child(cx);
            }
        }
        cx.notify();
    }

    fn apply_worker(&mut self, msg: crate::app::worker::WorkerMsg, cx: &mut Context<Self>) {
        use crate::app::worker::WorkerMsg;

        match msg {
            WorkerMsg::Resident { asr, aligner } => {
                self.resident = (asr, aligner);
                cx.notify();
            }
            WorkerMsg::Exited => {
                let was_running = self.running_id.clone();
                self.worker = None;
                self.session.reset();
                self.halt_release = false;
                self.resident = (false, false);
                if let Some(id) = was_running {
                    if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
                        t.status = TaskStatus::Error;
                        t.error = Some(crate::i18n::t(L::SERVE_DIED).to_owned());
                    }
                    self.notice = Some(Notice::error(crate::i18n::t(L::SERVE_DIED)));
                    self.finish_child(cx);
                }
                cx.notify();
            }
            WorkerMsg::Job { job_id, event } => {
                use crate::app::session::EventDecision;

                match self.session.on_job_event(job_id, &event) {
                    EventDecision::Ignore => {}
                    EventDecision::Progress { task_id } => self.apply_run(task_id, event, cx),
                    EventDecision::Finished { task_id } => self.apply_run(task_id, event, cx),
                }
            }
        }
    }

    fn finish_child(&mut self, cx: &mut Context<Self>) {
        self.running_id = None;
        self.progress = None;
        if std::mem::take(&mut self.halt_release) {
            if let Some(worker) = self.worker.as_ref() {
                worker.release();
            }
            self.resident = (false, false);
        }
        let next = self
            .tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Queued)
            .min_by_key(|t| t.queue_seq.unwrap_or(u64::MAX))
            .map(|t| t.id.clone());

        self.release_after_task();
        if let Some(next) = next {
            self.spawn_task(&next, cx);
        } else if let Some(batch) = self.batch.take()
            && batch.ok + batch.err > 0
        {
            let saved = batch_saved_sec(batch.media_sec, batch.process_sec);
            self.notice = Some(Notice::ok(crate::i18n::batch_summary(
                &crate::i18n::duration_s(saved.round() as u64),
                batch.ok + batch.err,
                batch.ok,
                batch.err,
            )));
        }

        self.save_queue();
    }
}

impl Drop for OneAsrApp {
    fn drop(&mut self) {
        self.session.request_cancel();
        if let Some(worker) = self.worker.take() {
            worker.shutdown(Duration::from_millis(500));
        }
    }
}

fn assign_queue_positions(tasks: &mut [crate::app::task::Task], mark_queued: bool) {
    let mut next = 0u64;
    for task in tasks.iter_mut() {
        if matches!(task.status, TaskStatus::Pending | TaskStatus::Queued) {
            task.queue_seq = Some(next);
            if mark_queued {
                task.status = TaskStatus::Queued;
            }
            next += 1;
        }
    }
}

pub(crate) fn broken_text(input: &str, lang: &str, preset: &str) -> String {
    oneasr_core::sentence_boundary::break_long_lines(input, lang, preset)
}

#[cfg(test)]
mod tests_ui;

#[cfg(test)]
mod tests {
    use super::OneAsrApp;
    use super::model_download_key;
    use super::settings_for_row;
    use super::{Notice, NoticeKind};
    use super::{
        UNDO_WINDOW, UndoKind, broken_text, expand_dropped_dirs, first_setup, history_query_active,
        hotword_group_is_default, hotword_load_failed, hotwords_need_save, jumps_to_queue,
        next_selection, reconcile_hotword_group, restore_saved_settings, script_target,
        settings_load_failed, snapshot_before_destructive, split_dropped, stem_key,
    };
    use crate::app::task::{Task, TaskStatus};
    use crate::ui::Screen;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    #[test]
    fn assign_queue_positions_follows_the_list_order() {
        use super::assign_queue_positions;
        let mut tasks = vec![task("a.wav"), task("b.wav"), task("c.wav")];

        tasks[1].status = TaskStatus::Queued;
        tasks[1].queue_seq = Some(9);
        assign_queue_positions(&mut tasks, false);
        assert_eq!(
            tasks.iter().map(|t| t.queue_seq).collect::<Vec<_>>(),
            vec![Some(0), Some(1), Some(2)]
        );

        tasks[0].queue_seq = None;
        assign_queue_positions(&mut tasks, true);
        assert!(tasks.iter().all(|t| t.status == TaskStatus::Queued));
    }

    fn task(name: &str) -> Task {
        let mut task = Task::from_path(PathBuf::from(name), "zh");
        task.id = name.to_owned();
        task
    }

    #[test]
    fn adding_files_jumps_back_to_the_queue_from_any_other_screen() {
        for screen in [
            Screen::Transcript,
            Screen::Hotwords,
            Screen::Stats,
            Screen::History,
            Screen::Settings,
            Screen::Guide,
        ] {
            assert!(
                jumps_to_queue(screen, 1),
                "{} 屏拖入文件后没有回队列",
                screen.nav_label()
            );
        }
        assert!(!jumps_to_queue(Screen::Queue, 1), "队列屏不该跳");
        assert!(!jumps_to_queue(Screen::Stats, 0), "一个都没加进来不该跳");
    }

    #[test]
    fn destructive_snapshot_keeps_order_and_selection() {
        let tasks = vec![task("a.wav"), task("b.wav"), task("c.wav")];
        let (kept, selected, undo) = snapshot_before_destructive(
            tasks,
            Some("b.wav".into()),
            Some("b.wav"),
            Instant::now(),
            UndoKind::Remove,
        );
        assert_eq!(
            kept.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            vec!["a.wav", "c.wav"]
        );
        assert_eq!(selected.as_deref(), Some("a.wav"));
        assert_eq!(undo.removed, 1);
        assert_eq!(undo.kind, UndoKind::Remove);

        let mut restored = kept;
        let mut sel = selected;
        undo.restore(&mut restored, &mut sel);
        assert_eq!(
            restored.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            vec!["a.wav", "b.wav", "c.wav"]
        );
        assert_eq!(sel.as_deref(), Some("b.wav"), "撤销后选中行也要回来");
    }

    #[test]
    fn clear_snapshot_restores_everything_and_expires() {
        let tasks = vec![task("a.wav"), task("b.wav")];
        let now = Instant::now();
        let (kept, selected, undo) =
            snapshot_before_destructive(tasks, Some("b.wav".into()), None, now, UndoKind::Clear);
        assert!(kept.is_empty());
        assert_eq!(selected, None);
        assert_eq!(undo.removed, 2);
        assert_eq!(undo.kind, UndoKind::Clear);
        assert!(undo.live(now + Duration::from_secs(4)));
        assert!(!undo.live(now + UNDO_WINDOW));

        let mut restored = kept;
        let mut sel = selected;
        undo.restore(&mut restored, &mut sel);
        assert_eq!(restored.len(), 2);
        assert_eq!(sel.as_deref(), Some("b.wav"));
    }

    #[test]
    fn media_alone_brings_no_script() {
        let (media, scripts) = split_dropped(&[PathBuf::from("/m/会议录音.wav")]);
        assert_eq!(media.len(), 1);
        assert!(scripts.is_empty(), "只拖媒体时不该有文稿入列");
    }

    #[test]
    fn media_and_script_dropped_together_are_separated() {
        let (media, scripts) =
            split_dropped(&[PathBuf::from("/m/a.wav"), PathBuf::from("/m/a.txt")]);
        assert_eq!(media, vec![PathBuf::from("/m/a.wav")]);
        assert_eq!(scripts, vec![PathBuf::from("/m/a.txt")]);
    }

    #[test]
    fn script_pairs_only_with_a_queue_row() {
        let rows = vec![(PathBuf::from("/m/a.wav"), false)];
        assert_eq!(
            script_target(&rows, std::path::Path::new("/m/a.txt")),
            Some(0)
        );

        let other = vec![(PathBuf::from("/m/b.wav"), false)];
        assert_eq!(
            script_target(&other, std::path::Path::new("/m/a.txt")),
            None
        );

        let taken = vec![(PathBuf::from("/m/a.wav"), true)];
        assert_eq!(
            script_target(&taken, std::path::Path::new("/m/a.txt")),
            None
        );
    }

    #[test]
    fn stem_key_ignores_case() {
        assert_eq!(
            stem_key(std::path::Path::new("/m/A.TXT")).as_deref(),
            Some("a")
        );
    }

    #[test]
    fn deliverable_count_counts_cues_not_lines() {
        let srt =
            "1\n00:00:00,020 --> 00:00:01,040\n嗯。\n\n2\n00:00:01,200 --> 00:00:02,500\n好的。\n";
        assert_eq!(super::deliverable_count(srt, "srt"), 2);
        assert_eq!(super::deliverable_count(srt, "SRT"), 2, "扩展名大小写");
        let vtt = "WEBVTT\n\n00:00.020 --> 00:01.040\n嗯。\n";
        assert_eq!(super::deliverable_count(vtt, "vtt"), 1);
        let ass = "[Events]\nFormat: Layer, Start, End, Style, Text\nDialogue: 0,0:00:00.02,0:00:01.04,Default,,0,0,0,,嗯。\nDialogue: 0,0:00:01.20,0:00:02.50,Default,,0,0,0,,好的。\n";
        assert_eq!(super::deliverable_count(ass, "ass"), 2);

        assert_eq!(super::deliverable_count("一\n二\n\n三\n", "txt"), 3);
    }

    #[test]
    fn picking_a_model_folder_remembers_it_per_model() {
        use crate::app::{DirTarget, apply_dir_pick};
        use oneasr_core::settings::Settings;

        let mut s = Settings::default();
        let small = oneasr_core::ModelId::Qwen3Asr06B;
        let large = oneasr_core::ModelId::Qwen3Asr17B;
        s.select_asr_model(small);
        let small_dir = PathBuf::from("D:/models/asr-0.6b");
        apply_dir_pick(&mut s, DirTarget::Asr, small_dir.clone());
        assert_eq!(s.asr_dir_for(small), small_dir);

        s.select_asr_model(large);
        let large_dir = PathBuf::from("D:/models/asr-1.7b");
        apply_dir_pick(&mut s, DirTarget::Asr, large_dir.clone());
        assert_eq!(
            s.asr_dir_for(small),
            small_dir,
            "换尺寸后上一个尺寸的目录丢了"
        );
        assert_eq!(s.asr_dir_for(large), large_dir);

        s.select_asr_model(small);
        assert_eq!(s.asr_model_dir, small_dir);

        let align = oneasr_core::ModelId::QwenAlignUltra;
        s.select_aligner_model(align);
        let align_dir = PathBuf::from("D:/models/align");
        apply_dir_pick(&mut s, DirTarget::Aligner, align_dir.clone());
        assert_eq!(s.aligner_dir_for(align), align_dir);
    }

    #[test]
    fn clear_asks_first_only_when_a_run_would_be_interrupted() {
        use super::clear_needs_confirm;

        let mut rows = vec![task("a.wav")];
        assert!(!clear_needs_confirm(&rows), "全是待处理时不该多问一句");
        rows[0].status = TaskStatus::Done;
        assert!(!clear_needs_confirm(&rows));
        rows[0].status = TaskStatus::Queued;
        assert!(clear_needs_confirm(&rows), "排队中的行也会被清掉，必须确认");
        rows[0].status = TaskStatus::Processing;
        assert!(clear_needs_confirm(&rows));
    }

    #[test]
    fn a_starred_group_only_counts_while_new_tasks_still_bind_it() {
        use oneasr_core::HotwordGroup;
        let mut store = oneasr_core::HotwordStore {
            groups: vec![HotwordGroup {
                id: "g1".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(!hotword_group_is_default(&store, "g1"));

        store.set_default_group(Some("g1"));
        assert!(
            !hotword_group_is_default(&store, "g1"),
            "开关是关的老配置：新任务不绑，星标就不能显示成已点亮"
        );

        store.set_default_group_enabled(true, Some("g1"));
        assert!(hotword_group_is_default(&store, "g1"));
        assert!(!hotword_group_is_default(&store, "nope"));
    }

    #[test]
    fn switching_language_drops_a_hotword_binding_it_cannot_use() {
        use oneasr_core::HotwordGroup;
        let store = oneasr_core::HotwordStore {
            groups: vec![
                HotwordGroup {
                    id: "g1".into(),
                    name: String::new(),
                    words: String::new(),
                    language: String::new(),
                },
                HotwordGroup {
                    id: "zh".into(),
                    name: String::new(),
                    words: String::new(),
                    language: "zh".into(),
                },
            ],
            ..Default::default()
        };
        assert_eq!(
            reconcile_hotword_group(&store, "ja", Some("g1".into())),
            None
        );
        assert_eq!(
            reconcile_hotword_group(&store, "zh", Some("g1".into())),
            Some("g1".into())
        );

        assert_eq!(
            reconcile_hotword_group(&store, "en", Some("g1".into())),
            None,
            "英文行不该保留任何热词绑定"
        );
        assert_eq!(
            reconcile_hotword_group(&store, "en", Some("zh".into())),
            None,
            "zh 组也不能挂到英文行"
        );
        assert_eq!(
            reconcile_hotword_group(&store, "zh", Some("zh".into())),
            Some("zh".into())
        );
        assert_eq!(reconcile_hotword_group(&store, "en", None), None);
    }

    #[test]
    fn dropped_folders_expand_recursively_and_ignore_other_files() {
        let root = std::env::temp_dir().join(format!("oneasr-drop-{}", std::process::id()));
        let nested = root.join("nested");
        std::fs::create_dir_all(&nested).expect("temp dir");
        let media = root.join("a.wav");
        let script = nested.join("a.txt");
        let other = nested.join("notes.md");
        std::fs::write(&media, b"x").expect("write media");
        std::fs::write(&script, "台词").expect("write script");
        std::fs::write(&other, "x").expect("write other");

        let out = expand_dropped_dirs(vec![root.clone()]);
        let _ = std::fs::remove_dir_all(&root);

        assert_eq!(out.len(), 2, "只应留下媒体与文稿：{out:?}");
        assert!(out.contains(&media));
        assert!(out.contains(&script));
    }

    #[test]
    fn first_launch_opens_the_setup_once() {
        assert!(first_setup(false, false));
        assert!(!first_setup(true, false));
        assert!(!first_setup(false, true), "带文件启动不该被引导挡住");
    }

    #[test]
    fn a_row_with_a_script_pins_the_ctc_aligner() {
        use oneasr_core::HotwordStore;
        use oneasr_core::i18n::UiLang;
        use oneasr_core::settings::Settings;
        use oneasr_core::transcript::{Transcript, TranscriptKind};

        let store = HotwordStore::default();
        let mut row = task("a.wav");
        let plain = settings_for_row(&Settings::default(), &store, &row, UiLang::Zh);
        assert_eq!(
            plain.selected_aligner_id(),
            oneasr_core::ModelId::default_aligner(),
            "没挂文稿时不该改用户选的时间轴模型"
        );

        row.transcript = Some(crate::app::task::StagedTranscript::from_core(
            &Transcript {
                text: "x".into(),
                kind: TranscriptKind::Plain,
                original: "x".into(),
                encoding: None,
            },
            Some(PathBuf::from("a.txt")),
        ));
        let with_script = settings_for_row(&Settings::default(), &store, &row, UiLang::Zh);
        assert_eq!(
            with_script.selected_aligner_id(),
            oneasr_core::ModelId::OmniAsrCtc300M,
            "挂了文稿必须走 CTC，否则门禁查的和真跑的不是一个模型"
        );
    }

    #[test]
    fn row_gate_feeds_the_bound_hotword_group_to_core() {
        use oneasr_core::HotwordStore;
        use oneasr_core::hotword::HotwordGroup;
        use oneasr_core::i18n::UiLang;
        use oneasr_core::settings::Settings;

        let store = HotwordStore {
            groups: vec![HotwordGroup {
                id: "g1".into(),
                name: "组".into(),
                words: String::new(),
                language: String::new(),
            }],
            ..Default::default()
        };
        let mut row = task("a.wav");
        row.language = "zh".into();
        row.hotword_group = Some("g1".into());

        let s = settings_for_row(&Settings::default(), &store, &row, UiLang::Zh);
        assert!(s.hotword_run.is_some(), "行绑定没进到门禁输入里");
        assert!(s.hotword_blocks_start(), "空词组的绑定必须挡开始");

        row.language = "ja".into();
        let s = settings_for_row(&Settings::default(), &store, &row, UiLang::Zh);
        assert!(!s.hotword_blocks_start(), "日文行不该被热词挡");
    }

    #[test]
    fn download_keys_are_per_model_not_per_role() {
        use crate::app::DownloadTarget;
        use oneasr_core::settings::Settings;

        let mut s = Settings::default();
        let asr_key = model_download_key(&s, DownloadTarget::Asr);
        let align_key = model_download_key(&s, DownloadTarget::Aligner);
        assert_ne!(asr_key, align_key, "两个角色必须是两个下载");
        s.select_asr_model(oneasr_core::ModelId::Qwen3Asr17B);
        assert_ne!(
            model_download_key(&s, DownloadTarget::Asr),
            asr_key,
            "换尺寸后仍是同一个 key，会把旧模型的下载状态算到新模型头上"
        );
    }

    #[test]
    fn pasting_a_list_adds_all_words_and_skips_duplicates() {
        let (merged, added, duplicate) = OneAsrApp::merge_hotwords("甲", "乙,丙，丁\n甲\n");
        assert_eq!(merged, "甲\n乙\n丙\n丁");
        assert_eq!(added, 3);
        assert!(duplicate, "重复词要被指出来");

        let (same, added, duplicate) = OneAsrApp::merge_hotwords("甲", " , ，\n");
        assert_eq!(same, "甲");
        assert_eq!(added, 0);
        assert!(!duplicate);
    }

    #[test]
    fn export_notice_stays_until_the_next_one() {
        assert!(!Notice::transient(NoticeKind::Ok, true));
        assert!(Notice::transient(NoticeKind::Ok, false));
        assert!(!Notice::transient(NoticeKind::Warn, false));
    }

    #[test]
    fn an_undo_snapshot_never_restores_a_running_row() {
        let mut running = task("a.wav");
        running.status = TaskStatus::Processing;
        running.queue_seq = Some(3);

        let (_, _, undo) =
            snapshot_before_destructive(vec![running], None, None, Instant::now(), UndoKind::Clear);
        assert_eq!(undo.tasks.len(), 1);
        assert_eq!(
            undo.tasks[0].status,
            TaskStatus::Pending,
            "撤销不能复原出一行「处理中」——那时已经没有任务在跑了"
        );
        assert_eq!(undo.tasks[0].queue_seq, None);
    }

    #[test]
    fn stale_job_events_are_dropped_by_the_session() {
        use crate::app::session::{EventDecision, JobSession};
        use crate::app::worker::RunEvent;

        let mut session = JobSession::new();
        let first = session.try_start("t1").expect("start");
        session.on_job_event(
            first.job_id,
            &RunEvent::Failed {
                message: "x".into(),
                cancelled: true,
            },
        );
        let second = session.try_start("t2").expect("start");
        assert_eq!(
            session.on_job_event(
                first.job_id,
                &RunEvent::Stage {
                    label: "x".into(),
                    chunk: None,
                }
            ),
            EventDecision::Ignore,
            "旧任务的事件不能推进新任务"
        );
        assert_eq!(second.job_id, first.job_id + 1);
    }

    #[test]
    fn smart_break_splits_only_long_lines() {
        let input = "大家好，今天我想聊聊我们团队最近在做的一个事情，就是把整个音频转写流程从原来的方案迁移到全新的架构上，中间踩了不少坑\n第三行：短句。";
        let out = broken_text(input, "zh", "standard");
        assert!(
            out.lines().count() > input.lines().count(),
            "长行没有被拆开: {out}"
        );
        assert!(out.contains("第三行：短句。"), "短行被改动了: {out}");

        let strip = |s: &str| s.chars().filter(|c| *c != '\n').collect::<String>();
        assert_eq!(strip(&out), strip(input), "断句改动了正文内容");
    }

    #[test]
    fn smart_break_is_idempotent() {
        let input = "第一句很短。\n第二句也很短。";
        let once = broken_text(input, "zh", "standard");
        assert_eq!(once, input);
        assert_eq!(broken_text(&once, "zh", "standard"), once);
    }

    #[test]
    fn keyboard_selection_wraps_and_handles_empty() {
        assert_eq!(next_selection(None, 3, 1), Some(0));
        assert_eq!(next_selection(None, 3, -1), Some(2));
        assert_eq!(next_selection(Some(0), 3, 1), Some(1));
        assert_eq!(next_selection(Some(2), 3, 1), Some(0));
        assert_eq!(next_selection(Some(0), 3, -1), Some(2));
        assert_eq!(next_selection(Some(1), 0, 1), None);
    }

    #[test]
    fn load_failures_are_distinct_from_repairs() {
        let mut settings = oneasr_core::SettingsLoadReport::default();
        settings.repairs.push("old -> new".into());
        assert!(!settings_load_failed(&settings));
        settings.parse_error = Some("bad json".into());
        assert!(settings_load_failed(&settings));

        let mut hotwords = oneasr_core::hotword::HotwordLoadReport::default();
        hotwords.repairs.push("renumbered g1".into());
        assert!(!hotword_load_failed(&hotwords));
        hotwords.read_error = Some("permission denied".into());
        assert!(hotword_load_failed(&hotwords));
    }

    #[test]
    fn hotword_dirty_follows_content_not_history() {
        use oneasr_core::HotwordStore;
        let saved = HotwordStore::default();

        let mut added = saved.clone();
        added.groups[0].words = "北京".to_string();
        assert!(hotwords_need_save(&saved, &added), "加了词就该提示保存");

        let mut round_trip = saved.clone();
        round_trip.groups[0].words = "北京".to_string();
        round_trip.groups[0].words = String::new();
        assert!(
            !hotwords_need_save(&saved, &round_trip),
            "只加又删，内容没变，不该提示保存"
        );

        let mut renamed = saved.clone();
        renamed.groups[0].name = "临时".to_string();
        renamed.groups[0].name = String::new();
        assert!(
            !hotwords_need_save(&saved, &renamed),
            "改名又改回，不该提示保存"
        );

        let mut toggled = saved.clone();
        toggled.groups[0].language = "zh".to_string();
        toggled.groups[0].language = String::new();
        toggled.default_group_enabled = true;
        toggled.default_group_enabled = false;
        assert!(
            !hotwords_need_save(&saved, &toggled),
            "开关来回切回原样，不该提示保存"
        );

        let mut real = saved.clone();
        real.groups[0].words = "上海".to_string();
        assert!(hotwords_need_save(&saved, &real));
    }

    #[test]
    fn settings_discard_restores_the_saved_baseline_more_than_once() {
        use oneasr_core::settings::Settings;

        let saved = Settings {
            sound: true,
            ui_language: "en".into(),
            ..Default::default()
        };
        let mut current = saved.clone();
        current.sound = false;
        current.ui_language = "zh".into();

        restore_saved_settings(&mut current, &saved);
        assert!(current.sound, "第一次放弃没有恢复提示音");
        assert_eq!(current.ui_language, "en");

        current.sound = false;
        current.ui_language = "zh".into();
        restore_saved_settings(&mut current, &saved);
        assert!(current.sound, "第二次放弃没有恢复提示音");
        assert_eq!(current.ui_language, "en");
    }

    #[test]
    fn blank_history_search_is_not_an_active_query() {
        assert!(!history_query_active(""));
        assert!(!history_query_active("   	"));
        assert!(history_query_active("sample"));
    }
}

// Asr / Aligner 变体生产路径已由 download_model_id(ModelId) 取代，单测仍覆盖其 key 规则。
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadTarget {
    Asr,
    Aligner,
    SenseVoice,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HistoryExport {
    pub(crate) formats: std::collections::BTreeSet<String>,
    pub(crate) available: std::collections::BTreeSet<String>,
}

// Asr / Aligner 变体由设置页/单测使用，生产路径优先用 DirTarget::Model。
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirTarget {
    Asr,
    Aligner,
    Output,
    /// 模型屏的「选择目录…」：指定给具体某个模型，不要求它是当前默认。
    Model(ModelId),
}

impl DirTarget {
    pub fn label(self) -> &'static str {
        match self {
            DirTarget::Asr => crate::i18n::t(L::S_ASR_DIR),
            DirTarget::Aligner => crate::i18n::t(L::S_ALIGN_DIR),
            DirTarget::Model(id) => id.label(oneasr_core::i18n::ui_lang()),
            DirTarget::Output => crate::i18n::t(L::S_OUTPUT_DIR),
        }
    }
}

fn apply_dir_pick(settings: &mut Settings, target: DirTarget, path: PathBuf) {
    match target {
        DirTarget::Asr => {
            settings.set_asr_dir(path);
        }
        DirTarget::Aligner => {
            settings.set_aligner_dir(path);
        }
        DirTarget::Output => {
            settings.output_dir = path;
            settings.save_next_to_source = false;
        }
        DirTarget::Model(id) => settings.set_model_dir(id, path),
    }
}

fn model_download_key(settings: &Settings, which: DownloadTarget) -> String {
    model_download_id(settings, which).as_str().to_owned()
}

fn model_download_id(settings: &Settings, which: DownloadTarget) -> ModelId {
    match which {
        DownloadTarget::Asr => settings.selected_asr_id(),
        DownloadTarget::Aligner => settings.selected_aligner_id(),
        DownloadTarget::SenseVoice => ModelId::SenseVoiceSmall,
    }
}

impl OneAsrApp {
    pub(crate) fn copy_config_path(&mut self, cx: &mut Context<Self>) {
        let path = oneasr_core::paths::settings_path().display().to_string();
        cx.write_to_clipboard(ClipboardItem::new_string(path));
        self.notice = Some(Notice::ok(crate::i18n::t(L::PATH_COPIED)));
        cx.notify();
    }

    pub(crate) fn check_update(&mut self, cx: &mut Context<Self>) {
        if self.update == UpdateState::Checking {
            return;
        }
        self.update = UpdateState::Checking;
        cx.notify();
        let tx = self.tx.clone();

        cx.background_executor()
            .spawn(async move {
                let result = oneasr_core::update::check_latest(env!("CARGO_PKG_VERSION"));
                let _ = tx.send(Msg::UpdateChecked(result));
            })
            .detach();
    }

    pub(crate) fn open_release_page(&mut self, url: &str, cx: &mut Context<Self>) {
        if let Err(err) = crate::shell::open_url(url) {
            self.notice = Some(Notice::error(err));
        }
        cx.notify();
    }

    pub(crate) fn open_task_log(&mut self, cx: &mut Context<Self>) {
        let path = crate::crashlog::log_path();
        if let Err(err) = crate::shell::open_path(&path) {
            self.notice = Some(Notice::error(err));
        }
        cx.notify();
    }

    pub(crate) fn reveal_task_log(&mut self, cx: &mut Context<Self>) {
        let path = crate::crashlog::log_path();
        if let Err(err) = crate::shell::open_containing_folder(&path) {
            self.notice = Some(Notice::error(err));
        }
        cx.notify();
    }

    pub(crate) fn request_clear_task_log(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let weak = weak.clone();
            alert
                .confirm()
                .title(crate::i18n::t(L::LOG_CLEAR_TITLE))
                .description(crate::i18n::t(L::LOG_CLEAR_DESC))
                .ok_text(crate::i18n::t(L::S_LOG_CLEAR))
                .ok_variant(gpui_kit::component::button::ButtonVariant::Danger)
                .cancel_text(crate::i18n::t(L::HISTORY_EXPORT_CANCEL))
                .on_ok(move |_, _, cx| {
                    let _ = weak.update(cx, |this, cx| this.clear_task_log(cx));
                    true
                })
        });
    }

    pub(crate) fn clear_task_log(&mut self, cx: &mut Context<Self>) {
        let path = crate::crashlog::log_path();
        match std::fs::write(&path, "") {
            Ok(()) => self.notice = Some(Notice::ok(crate::i18n::t(L::LOG_CLEARED))),
            Err(err) => {
                self.notice = Some(Notice::error(crate::i18n::log_clear_failed(
                    &err.to_string(),
                )))
            }
        }
        cx.notify();
    }

    /// 这一趟的用时，跟任务卡片、历史用的是同一个数。
    fn run_ms(&self, id: &str) -> u64 {
        let timing = self
            .tasks
            .iter()
            .find(|t| t.id == id)
            .and_then(|t| t.timing.as_ref());
        let fallback = self
            .run_started
            .map(|t| t.elapsed().as_millis() as u64)
            .unwrap_or(0);
        crate::app::task::elapsed_ms(timing, fallback)
    }

    fn record_stats(&mut self, id: &str, ok: bool, output: Option<&std::path::Path>) {
        let Some(task) = self.tasks.iter().find(|t| t.id == id) else {
            return;
        };
        let cues = output
            .and_then(|p| {
                let text = std::fs::read_to_string(p).ok()?;
                let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
                Some(deliverable_count(&text, ext))
            })
            .unwrap_or(0);
        let name = task.name.clone();
        let record = oneasr_core::stats::StatsRecord {
            v: oneasr_core::stats::LEDGER_VERSION,
            day: crate::history::local_today(),
            media_sec: task.duration_seconds(),
            process_ms: self.run_ms(id),
            lang: task.language.clone(),
            transcript: task.transcript.is_some(),
            ok,
            cues,
        };
        if let Err(err) = oneasr_core::stats::append(&oneasr_core::paths::data_dir(), &record) {
            crate::crashlog::log_warn(format!("stats append failed: {err}"));
        }

        self.recent.insert(
            0,
            RecentTask {
                name,
                ok,
                secs: record.process_ms as f64 / 1000.0,
            },
        );
        self.recent.truncate(6);
    }

    pub(crate) fn reload_stats(&mut self) {
        self.stats = oneasr_core::stats::summarize(&oneasr_core::stats::load(
            &oneasr_core::paths::data_dir(),
        ));
    }

    pub(crate) fn download_key(&self, which: DownloadTarget) -> String {
        model_download_key(&self.settings, which)
    }

    /// 这个模型当前该用哪个目录：自定义过就用自定义的，否则是安装目录下的同名子目录。
    pub(crate) fn model_home_dir(&self, id: ModelId) -> PathBuf {
        self.settings.model_dir(id)
    }

    /// 模型屏的「选择目录…」：立即生效的路径，先拒绝设置屏里的未保存草稿。
    pub(crate) fn pick_model_dir(&mut self, id: ModelId, cx: &mut Context<Self>) {
        if self.settings_dirty {
            self.notice = Some(Notice::warn(crate::i18n::t(L::MODELS_SAVE_FIRST)));
            cx.notify();
            return;
        }
        self.pick_dir(DirTarget::Model(id), cx);
    }

    pub(crate) fn reset_model_dir(&mut self, id: ModelId, cx: &mut Context<Self>) {
        if self.settings_dirty {
            self.notice = Some(Notice::warn(crate::i18n::t(L::MODELS_SAVE_FIRST)));
            cx.notify();
            return;
        }
        self.settings.reset_model_dir(id);
        self.notice = Some(match self.settings.save() {
            Ok(_) => {
                self.settings_snapshot = self.settings.clone();
                if let Some(worker) = self.worker.as_ref() {
                    worker.sync_settings(&self.settings);
                }
                Notice::ok(crate::i18n::t(L::MODELS_DIR_RESET))
            }
            Err(err) => Notice::error(err),
        });
        cx.notify();
    }

    /// 模型行的悬停：只记状态与世代，渲染侧据此播一次淡入或淡出。
    pub(crate) fn set_model_row_hover(
        &mut self,
        id: ModelId,
        hovered: bool,
        cx: &mut Context<Self>,
    ) {
        let key = id.as_str().to_string();
        let entry = self
            .models_hover
            .entry(key.clone())
            .or_insert(ModelRowLift {
                lifted: false,
                epoch: 0,
                since: Instant::now(),
                from: 0.0,
            });
        if hovered {
            // 重复的 enter 事件不要重播动画，否则鼠标每动一下都会从头升。
            if entry.lifted {
                return;
            }
            entry.lifted = true;
            entry.from = 0.0;
            entry.epoch = entry.epoch.wrapping_add(1);
            entry.since = Instant::now();
            cx.notify();
            return;
        }

        // 离开立刻落回，但从**当前进度**接续：不会先跳到顶点再降。
        if !entry.lifted {
            return;
        }
        entry.lifted = false;
        entry.from = crate::design::motion::lift_progress(entry.since.elapsed());
        entry.epoch = entry.epoch.wrapping_add(1);
        cx.notify();
    }

    pub(crate) fn open_models(&mut self, cx: &mut Context<Self>) {
        self.screen = crate::ui::Screen::Models;
        cx.notify();
    }

    /// 下载哪一行由模型自己决定，不再由“当前选中的角色”推出来。
    pub(crate) fn download_model_id(&mut self, id: ModelId, cx: &mut Context<Self>) {
        let dir = self.model_home_dir(id);
        self.start_download(id, dir, cx);
    }

    fn start_download(&mut self, model_id: ModelId, dir: PathBuf, cx: &mut Context<Self>) {
        let key = model_id.as_str().to_owned();
        if self.downloading.contains_key(&key) {
            return;
        }
        let label = model_id.label(oneasr_core::i18n::ui_lang()).to_owned();
        let handle = oneasr_core::DownloadHandle::new(model_id, dir);
        self.download_cancel.insert(key.clone(), handle.clone());
        self.downloading.insert(key.clone(), 0);
        let label_for_task = label.clone();
        let tx = self.tx.clone();
        cx.background_executor()
            .spawn(async move {
                let outcome = oneasr_core::download_model(&handle, |p| {
                    let percent = p
                        .downloaded_bytes
                        .min(p.total_bytes)
                        .checked_mul(100)
                        .and_then(|v| v.checked_div(p.total_bytes))
                        .unwrap_or(0) as u32;
                    let _ = tx.send(Msg::DownloadProgress {
                        key: key.clone(),
                        percent,
                        message: format!("{label_for_task} · {percent}%"),
                    });
                });
                let (ok, cancelled, message) = match outcome {
                    oneasr_core::DownloadOutcome::Completed { .. } => (
                        true,
                        false,
                        crate::i18n::model_download_done(&label_for_task),
                    ),
                    oneasr_core::DownloadOutcome::Cancelled { .. } => (
                        false,
                        true,
                        crate::i18n::t(L::DOWNLOAD_CANCELLED).to_owned(),
                    ),
                    oneasr_core::DownloadOutcome::Failed { message, .. } => (false, false, message),
                };
                let _ = tx.send(Msg::DownloadDone {
                    key,
                    ok,
                    cancelled,
                    message,
                });
            })
            .detach();
        self.beep(crate::sfx::Sfx::Click);
        self.notice = Some(Notice::info(crate::i18n::model_download_start(&label)));
        cx.notify();
    }

    pub(crate) fn download_model(&mut self, which: DownloadTarget, cx: &mut Context<Self>) {
        let id = model_download_id(&self.settings, which);
        self.download_model_id(id, cx);
    }

    /// 切默认模型：立即落盘。设置屏还有未保存的改动时不动盘，先让人保存。
    pub(crate) fn set_default_model(&mut self, id: ModelId, cx: &mut Context<Self>) {
        if id.kind() == ModelKind::Hotword {
            return;
        }
        if self.settings_dirty {
            self.notice = Some(Notice::warn(crate::i18n::t(L::MODELS_SAVE_FIRST)));
            cx.notify();
            return;
        }
        match id.kind() {
            ModelKind::Asr => self.settings.select_asr_model(id),
            ModelKind::Align => self.settings.select_aligner_model(id),
            ModelKind::Hotword => return,
        }
        self.notice = Some(match self.settings.save() {
            Ok(_) => {
                self.settings_snapshot = self.settings.clone();
                if let Some(worker) = self.worker.as_ref() {
                    worker.sync_settings(&self.settings);
                }
                self.beep(crate::sfx::Sfx::Click);
                Notice::ok(crate::i18n::models_default_set(
                    id.label(oneasr_core::i18n::ui_lang()),
                ))
            }
            Err(err) => Notice::error(err),
        });
        cx.notify();
    }

    pub(crate) fn open_model_dir(&mut self, id: ModelId, cx: &mut Context<Self>) {
        let dir = self.model_home_dir(id);
        if let Err(err) = crate::shell::open_dir(&dir) {
            self.notice = Some(Notice::error(err));
        }
        cx.notify();
    }

    pub(crate) fn open_models_root(&mut self, cx: &mut Context<Self>) {
        let dir = oneasr_core::model::resolve_models_root();
        if let Err(err) = crate::shell::open_dir(&dir) {
            self.notice = Some(Notice::error(err));
        }
        cx.notify();
    }

    pub(crate) fn cancel_download_id(&mut self, id: ModelId, cx: &mut Context<Self>) {
        if let Some(handle) = self.download_cancel.remove(id.as_str()) {
            handle.cancel();
        }
        cx.notify();
    }

    pub(crate) fn cancel_download(&mut self, which: DownloadTarget, cx: &mut Context<Self>) {
        let id = model_download_id(&self.settings, which);
        self.cancel_download_id(id, cx);
    }

    pub(crate) fn open_manual(
        &mut self,
        tab: crate::ui::manual::ManualTab,
        cx: &mut Context<Self>,
    ) {
        self.screen = crate::ui::Screen::Guide;
        self.manual_tab = tab;

        self.manual_scroll.set_offset(point(px(0.0), px(0.0)));
        cx.notify();
    }

    /// 从说明书/任意页面重新打开设置向导：用当前配置重建草稿，保留已保存设置。
    pub(crate) fn restart_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.setup = Some(crate::ui::setup::SetupState::from_settings(&self.settings));
        self.focus.focus(window, cx);
        cx.notify();
    }

    pub(crate) fn update_settings(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Settings),
    ) {
        f(&mut self.settings);
        self.settings_dirty = true;
        cx.notify();
    }

    pub(crate) fn settings_save(&mut self, cx: &mut Context<Self>) {
        let hotwords_dirty = self.hotword_dirty;
        let settings_result = self.settings.save();
        let hotwords_result = if hotwords_dirty {
            Some(self.hotwords.save())
        } else {
            None
        };
        let settings_ok = settings_result.is_ok();
        let hotwords_ok = hotwords_result.as_ref().is_none_or(|r| r.is_ok());
        if settings_ok {
            oneasr_core::i18n::set_ui_lang(self.settings.resolved_ui_language());
            self.settings_snapshot = self.settings.clone();
            self.settings_dirty = false;

            if let Some(worker) = self.worker.as_ref() {
                worker.sync_settings(&self.settings);
            }
        }
        if hotwords_dirty && hotwords_ok {
            self.hotwords_saved = self.hotwords.clone();
            self.hotword_dirty = false;
        }
        self.notice = Some(match (settings_result, hotwords_result) {
            (Ok(_), Some(Err(err))) => {
                Notice::error(crate::i18n::half_commit_hotwords_failed(&err))
            }
            (Err(err), Some(Ok(_))) => {
                Notice::error(crate::i18n::half_commit_settings_failed(&err))
            }
            (Err(err), _) => Notice::error(err),
            (Ok(_), _) => {
                self.beep(crate::sfx::Sfx::Click);
                Notice::ok(crate::i18n::t(L::SETTINGS_SAVED_OK))
            }
        });
        cx.notify();
    }

    pub(crate) fn settings_discard(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        restore_saved_settings(&mut self.settings, &self.settings_snapshot);
        oneasr_core::i18n::set_ui_lang(self.settings.resolved_ui_language());
        self.settings_dirty = false;
        self.notice = Some(Notice::info(crate::i18n::t(L::SETTINGS_DISCARDED)));
        cx.notify();
    }

    pub(crate) fn request_reset_default(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.present_confirm(
            window,
            cx,
            Confirm {
                kind: ConfirmKind::ResetSettings,
                title: crate::i18n::t(L::RESET_SETTINGS_TITLE).to_owned(),
                body: crate::i18n::t(L::RESET_SETTINGS_BODY).to_owned(),
                primary: crate::i18n::t(L::RESET_SETTINGS_OK).to_owned(),
                secondary: None,
                cancel: crate::i18n::t(L::HISTORY_EXPORT_CANCEL).to_owned(),
                primary_danger: true,
                secondary_danger: false,
            },
        );
    }

    pub(crate) fn settings_reset_default(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let keep_ui = self.settings.ui_language.clone();
        self.settings = Settings::default();
        self.settings.ui_language = keep_ui;
        self.settings.normalize();
        self.settings_dirty = true;
        self.notice = Some(Notice::info(crate::i18n::t(L::DEFAULTS_RESTORED)));
        cx.notify();
    }

    fn unsaved_parts(&self) -> Vec<String> {
        let mut parts = Vec::new();
        if self.settings_dirty {
            parts.push(crate::i18n::t(L::NAV_SETTINGS).to_owned());
        }
        if self.hotword_dirty {
            parts.push(crate::i18n::t(L::NAV_HOTWORDS).to_owned());
        }
        for task in &self.tasks {
            if task.script().is_some_and(|s| s.dirty()) {
                parts.push(crate::i18n::dirty_script_of(&task.name));
            }
        }
        parts
    }

    pub(crate) fn has_unsaved(&self) -> bool {
        self.settings_dirty
            || self.hotword_dirty
            || self
                .tasks
                .iter()
                .any(|t| t.script().is_some_and(|s| s.dirty()))
    }

    pub(crate) fn dirty_hint_text(&self) -> Option<String> {
        let owned_here = match self.screen {
            crate::ui::Screen::Settings => self.settings_dirty,
            crate::ui::Screen::Hotwords => self.hotword_dirty,
            crate::ui::Screen::Transcript => self
                .selected_task()
                .and_then(|t| t.script())
                .is_some_and(|s| s.dirty()),
            _ => false,
        };
        if owned_here {
            return None;
        }
        if self.settings_dirty {
            return Some(crate::i18n::dirty_settings());
        }
        if self.hotword_dirty {
            return Some(crate::i18n::dirty_hotwords());
        }
        self.tasks
            .iter()
            .find(|t| t.script().is_some_and(|s| s.dirty()))
            .map(|t| crate::i18n::dirty_script(&t.name))
    }

    pub(crate) fn go_dirty_target(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_dirty {
            self.go_screen(crate::ui::Screen::Settings, window, cx);
        } else if self.hotword_dirty {
            self.go_screen(crate::ui::Screen::Hotwords, window, cx);
        } else if let Some(id) = self
            .tasks
            .iter()
            .find(|t| t.script().is_some_and(|s| s.dirty()))
            .map(|t| t.id.clone())
        {
            self.selected = Some(id);
            self.go_screen(crate::ui::Screen::Transcript, window, cx);
        }
    }

    pub(crate) fn save_all_dirty(&mut self, cx: &mut Context<Self>) -> Result<usize, String> {
        let mut saved = 0usize;
        let mut errors: Vec<String> = Vec::new();
        if self.settings_dirty {
            match self.settings.save() {
                Ok(_) => {
                    oneasr_core::i18n::set_ui_lang(self.settings.resolved_ui_language());
                    self.settings_snapshot = self.settings.clone();
                    self.settings_dirty = false;
                    saved += 1;
                }
                Err(err) => errors.push(format!("{}：{err}", crate::i18n::t(L::NAV_SETTINGS))),
            }
        }
        if self.hotword_dirty {
            match self.hotwords.save() {
                Ok(_) => {
                    self.hotwords_saved = self.hotwords.clone();
                    self.hotword_dirty = false;
                    saved += 1;
                }
                Err(err) => errors.push(format!("{}：{err}", crate::i18n::t(L::NAV_HOTWORDS))),
            }
        }
        let dirty_scripts: Vec<(String, String)> = self
            .tasks
            .iter()
            .filter(|t| t.script().is_some_and(|s| s.dirty()))
            .map(|t| (t.id.clone(), t.name.clone()))
            .collect();
        for (id, name) in dirty_scripts {
            let outcome = self
                .tasks
                .iter_mut()
                .find(|t| t.id == id)
                .and_then(|t| t.script_mut())
                .map(|st| st.save());
            match outcome {
                Some(Ok(())) => saved += 1,
                Some(Err(err)) => errors.push(format!("{name}：{err}")),
                None => {}
            }
        }
        if errors.is_empty() {
            if saved > 0 {
                self.beep(crate::sfx::Sfx::Click);
                self.notice = Some(Notice::ok(crate::i18n::saved_all(saved)));
            }
            cx.notify();
            Ok(saved)
        } else {
            cx.notify();
            Err(errors.join("；"))
        }
    }

    pub(crate) fn save_shortcut(&mut self, cx: &mut Context<Self>) {
        if !self.has_unsaved() {
            return;
        }
        if let Err(err) = self.save_all_dirty(cx) {
            self.notice = Some(Notice::error(err));
            cx.notify();
        }
    }

    pub(crate) fn close_guard(&self) -> Option<Confirm> {
        let parts = self.unsaved_parts();
        let running = self.run_in_flight()
            || self
                .tasks
                .iter()
                .any(|t| matches!(t.status, TaskStatus::Processing | TaskStatus::Queued));
        if parts.is_empty() && !running {
            return None;
        }
        let unsaved = !parts.is_empty();
        let title = if unsaved {
            crate::i18n::t(L::QUIT_UNSAVED_TITLE)
        } else {
            crate::i18n::t(L::QUIT_RUNNING_TITLE)
        };
        Some(Confirm {
            kind: ConfirmKind::Quit { running },
            title: title.to_owned(),
            body: crate::i18n::quit_body(&parts, running),
            primary: if unsaved {
                crate::i18n::t(L::QUIT_SAVE_EXIT).to_owned()
            } else {
                crate::i18n::t(L::QUIT_STOP_EXIT).to_owned()
            },
            secondary: unsaved.then(|| crate::i18n::t(L::QUIT_DISCARD_EXIT).to_owned()),
            cancel: crate::i18n::t(L::QUIT_KEEP_EDITING).to_owned(),
            primary_danger: !unsaved,
            secondary_danger: true,
        })
    }

    fn apply_confirm(&mut self, window: &mut Window, cx: &mut Context<Self>, kind: ConfirmKind) {
        match kind {
            ConfirmKind::Quit { running } => {
                if self.has_unsaved() {
                    match self.save_all_dirty(cx) {
                        Ok(_) => {
                            if running {
                                self.halt_run();
                            }
                            cx.quit();
                        }
                        Err(err) => {
                            self.notice = Some(
                                Notice::warn(crate::i18n::t(L::QUIT_SAVE_FAILED)).with_detail(err),
                            );
                            cx.notify();
                        }
                    }
                } else {
                    if running {
                        self.halt_run();
                    }
                    cx.quit();
                }
            }
            ConfirmKind::Polish { task } => self.polish_now(&task, cx),
            ConfirmKind::DeleteHotword { group } => self.remove_hotword_group_now(&group, cx),
            ConfirmKind::ResetSettings => self.settings_reset_default(window, cx),
        }
    }

    fn quit_discard(&mut self, cx: &mut Context<Self>) {
        self.halt_run();
        cx.quit();
    }

    pub(crate) fn present_confirm(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        confirm: Confirm,
    ) {
        let weak = cx.entity().downgrade();
        open_confirm_dialog(window, cx, weak, confirm);
    }

    pub(crate) fn cancel_transcript_line(&mut self, cx: &mut Context<Self>) {
        if self.transcript_edit.take().is_some() {
            self.edit_sub = None;
            cx.notify();
        }
    }

    pub(crate) fn pick_dir(&mut self, target: DirTarget, cx: &mut Context<Self>) {
        if self.picking {
            return;
        }
        self.picking = true;
        let tx = self.tx.clone();
        cx.background_executor()
            .spawn(async move {
                let path = rfd::FileDialog::new()
                    .set_title(target.label())
                    .pick_folder();
                let _ = tx.send(Msg::DirPicked { target, path });
            })
            .detach();
        cx.notify();
    }
}

impl OneAsrApp {
    pub fn hotword_current(&self) -> Option<String> {
        self.hotword_group
            .clone()
            .or_else(|| self.hotwords.default_group_id())
            .or_else(|| self.hotwords.groups.first().map(|g| g.id.clone()))
    }

    pub fn hotword_current_group(&self) -> Option<&oneasr_core::HotwordGroup> {
        let id = self.hotword_current()?;
        self.hotwords.groups.iter().find(|g| g.id == id)
    }

    pub(crate) fn begin_rename_hotword_group(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self
            .hotwords
            .groups
            .iter()
            .find(|g| g.id == id)
            .map(|g| g.name.clone())
            .unwrap_or_default();
        let state = cx.new(|cx| {
            let s = gpui_kit::component::input::InputState::new(window, cx);
            if current.is_empty() {
                s.placeholder(crate::i18n::t(L::GROUP_NAME))
            } else {
                s.default_value(current.clone())
            }
        });

        let sub = cx.subscribe_in(&state, window, |this, _, event, _, cx| {
            use gpui_kit::component::input::InputEvent;
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                this.commit_rename_hotword_group(cx);
            }
        });
        self.rename_sub = Some(sub);
        self.hotword_rename = Some((id.to_owned(), state));
        cx.notify();
    }

    pub(crate) fn cancel_rename_hotword_group(&mut self, cx: &mut Context<Self>) {
        self.hotword_rename = None;
        self.rename_sub = None;
        cx.notify();
    }

    pub(crate) fn commit_rename_hotword_group(&mut self, cx: &mut Context<Self>) {
        let Some((id, state)) = self.hotword_rename.take() else {
            return;
        };
        self.rename_sub = None;
        let name = state.read(cx).value().trim().to_owned();
        let mut changed = false;
        if let Some(group) = self.hotwords.groups.iter_mut().find(|g| g.id == id)
            && group.name != name
        {
            group.name = name;
            changed = true;
        }
        if changed {
            self.refresh_hotword_dirty();
        }
        cx.notify();
    }

    pub(crate) fn select_hotword_group(&mut self, id: &str, cx: &mut Context<Self>) {
        self.hotword_group = Some(id.to_owned());
        cx.notify();
    }

    pub(crate) fn toggle_default_hotword_group_of(&mut self, id: &str, cx: &mut Context<Self>) {
        if hotword_group_is_default(&self.hotwords, id) {
            self.hotwords.set_default_group(None);
        } else {
            self.hotwords.set_default_group(Some(id));
            self.hotwords.set_default_group_enabled(true, Some(id));
        }
        self.refresh_hotword_dirty();
        cx.notify();
    }

    pub(crate) fn dismiss_overlays(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let mut changed = false;
        if self.history_export.is_some() {
            self.history_export = None;
            changed = true;
        }
        if self.hotword_rename.is_some() {
            self.commit_rename_hotword_group(cx);
            changed = true;
        }
        if self.transcript_edit.is_some() {
            self.transcript_edit = None;
            self.edit_sub = None;
            changed = true;
        }
        if changed {
            cx.notify();
        }
    }

    pub(crate) fn add_hotword_group(&mut self, cx: &mut Context<Self>) {
        let name = crate::i18n::hotword_default_group(self.hotwords.groups.len() + 1);
        let id = self.hotwords.add_group(&name);
        self.hotword_group = Some(id);
        self.refresh_hotword_dirty();
        cx.notify();
    }

    pub(crate) fn request_remove_hotword_group_of(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(group) = self.hotwords.groups.iter().find(|g| g.id == id) else {
            return;
        };
        let name = if group.name.is_empty() {
            crate::i18n::t(L::HW_UNNAMED).to_owned()
        } else {
            group.name.clone()
        };
        let words = oneasr_core::hotword::count_group_words(&group.words);
        self.present_confirm(
            window,
            cx,
            Confirm {
                kind: ConfirmKind::DeleteHotword {
                    group: id.to_owned(),
                },
                title: crate::i18n::t(L::HW_DELETE_TITLE).to_owned(),
                body: crate::i18n::hotword_delete_body(&name, words),
                primary: crate::i18n::t(L::HW_DELETE_OK).to_owned(),
                secondary: None,
                cancel: crate::i18n::t(L::HISTORY_EXPORT_CANCEL).to_owned(),
                primary_danger: true,
                secondary_danger: false,
            },
        );
    }

    fn remove_hotword_group_now(&mut self, id: &str, cx: &mut Context<Self>) {
        self.hotwords.remove_group(id);
        self.hotword_group = self.hotwords.groups.first().map(|g| g.id.clone());
        self.refresh_hotword_dirty();
        self.notice = Some(Notice::info(crate::i18n::t(L::HW_GROUP_DELETED)));
        cx.notify();
    }

    pub(crate) fn ensure_hotword_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hotword_new_word.is_some() {
            return;
        }
        let state = cx.new(|cx| {
            gpui_kit::component::input::InputState::new(window, cx)
                .placeholder(crate::i18n::t(L::HW_ADD_WORD_PLACEHOLDER))
        });
        let sub = cx.subscribe_in(&state, window, |this, _, event, window, cx| {
            use gpui_kit::component::input::InputEvent;
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.commit_new_hotword_word(window, cx);
            }
        });
        self.word_sub = Some(sub);
        self.hotword_new_word = Some(state);
        cx.notify();
    }

    fn merge_hotwords(existing: &str, raw: &str) -> (String, usize, bool) {
        let mut words: Vec<String> = existing
            .split([',', '，', '\n'])
            .map(str::trim)
            .filter(|w| !w.is_empty())
            .map(str::to_owned)
            .collect();
        let mut added = 0usize;
        let mut duplicate = false;
        for word in raw
            .split([',', '，', '\n'])
            .map(str::trim)
            .filter(|w| !w.is_empty())
        {
            if words.iter().any(|w| w == word) {
                duplicate = true;
                continue;
            }
            words.push(word.to_owned());
            added += 1;
        }
        (words.join("\n"), added, duplicate)
    }

    pub(crate) fn commit_new_hotword_word(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = self.hotword_new_word.clone() else {
            return;
        };
        let raw = state.read(cx).value().to_string();
        let Some(id) = self.hotword_current() else {
            return;
        };
        let Some(group) = self.hotwords.groups.iter_mut().find(|g| g.id == id) else {
            return;
        };
        let (merged, added, duplicate) = Self::merge_hotwords(&group.words, &raw);
        group.words = merged;
        if added > 0 {
            self.refresh_hotword_dirty();
        }

        state.update(cx, |input, cx| input.set_value("", window, cx));
        self.notice = Some(if added > 0 {
            Notice::info(crate::i18n::t(L::HW_WORD_ADDED))
        } else if duplicate {
            Notice::warn(crate::i18n::t(L::HW_WORD_DUPLICATE))
        } else {
            Notice::info(crate::i18n::t(L::HW_ADD_WORD_PLACEHOLDER))
        });
        cx.notify();
    }

    pub(crate) fn remove_hotword(&mut self, word: &str, cx: &mut Context<Self>) {
        let Some(id) = self.hotword_current() else {
            return;
        };
        if let Some(group) = self.hotwords.groups.iter_mut().find(|g| g.id == id) {
            let kept: Vec<&str> = group
                .words
                .split([',', '，', '\n'])
                .map(|w| w.trim())
                .filter(|w| !w.is_empty() && *w != word)
                .collect();
            group.words = kept.join("\n");
        }
        self.refresh_hotword_dirty();
        cx.notify();
    }

    fn refresh_hotword_dirty(&mut self) {
        self.hotword_dirty = hotwords_need_save(&self.hotwords_saved, &self.hotwords);
    }

    pub(crate) fn save_hotwords(&mut self, cx: &mut Context<Self>) {
        match self.hotwords.save() {
            Ok(_) => {
                self.hotwords_saved = self.hotwords.clone();
                self.hotword_dirty = false;
                self.beep(crate::sfx::Sfx::Click);
                self.notice = Some(Notice::ok(crate::i18n::t(L::HW_SAVED)));
            }
            Err(err) => self.notice = Some(Notice::error(err)),
        }
        cx.notify();
    }
}

impl OneAsrApp {
    pub(crate) fn ensure_history_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.history_search.is_some() {
            return;
        }
        let state = cx.new(|cx| {
            gpui_kit::component::input::InputState::new(window, cx)
                .placeholder(crate::i18n::t(L::HISTORY_SEARCH))
        });
        let sub = cx.subscribe_in(&state, window, |this, state, event, _, cx| {
            use gpui_kit::component::input::InputEvent;
            if matches!(event, InputEvent::Change) {
                this.history_query = state.read(cx).value().to_string();
                cx.notify();
            }
        });
        self.history_sub = Some(sub);
        self.history_search = Some(state);
        cx.notify();
    }

    pub(crate) fn history_search_active(&self) -> bool {
        history_query_active(&self.history_query)
    }

    pub(crate) fn clear_history_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.history_query.clear();
        if let Some(state) = self.history_search.as_ref() {
            state.update(cx, |input, cx| input.set_value("", window, cx));
        }
        cx.notify();
    }

    pub(crate) fn filtered_history(&self) -> Vec<&crate::history::HistoryEntry> {
        let query = self.history_query.trim().to_lowercase();
        self.history
            .iter()
            .filter(|entry| {
                query.is_empty()
                    || entry.name.to_lowercase().contains(&query)
                    || entry
                        .source
                        .to_string_lossy()
                        .to_lowercase()
                        .contains(&query)
                    || entry.day.contains(&query)
                    || entry.created_at.to_lowercase().contains(&query)
            })
            .collect()
    }

    pub(crate) fn toggle_history_checked(&mut self, id: &str, on: bool, cx: &mut Context<Self>) {
        if on {
            self.history_checked.insert(id.to_owned());
        } else {
            self.history_checked.remove(id);
        }
        cx.notify();
    }

    pub(crate) fn toggle_all_history(&mut self, on: bool, cx: &mut Context<Self>) {
        let ids: Vec<String> = self
            .filtered_history()
            .into_iter()
            .map(|entry| entry.id.clone())
            .collect();
        if on {
            self.history_checked.extend(ids);
        } else {
            for id in ids {
                self.history_checked.remove(&id);
            }
        }
        cx.notify();
    }

    pub(crate) fn selected_history_entries(&self) -> Vec<&crate::history::HistoryEntry> {
        self.history
            .iter()
            .filter(|entry| self.history_checked.contains(&entry.id))
            .collect()
    }

    pub(crate) fn delete_history_entry(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.history_checked.clear();
        self.history_checked.insert(id.to_owned());
        self.confirm_delete_history(window, cx);
    }

    pub(crate) fn begin_history_export(&mut self, cx: &mut Context<Self>) {
        let available = crate::history::available_formats(&self.selected_history_entries());
        if available.is_empty() {
            self.notice = Some(Notice::warn(crate::i18n::t(L::HISTORY_NO_FORMATS)));
            cx.notify();
            return;
        }
        self.history_export = Some(HistoryExport {
            formats: available.clone(),
            available,
        });
        cx.notify();
    }

    pub(crate) fn toggle_history_export_format(
        &mut self,
        format: &str,
        on: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(export) = self.history_export.as_mut() {
            if on {
                export.formats.insert(format.to_owned());
            } else {
                export.formats.remove(format);
            }
        }
        cx.notify();
    }

    pub(crate) fn pick_history_export_dir(&mut self, cx: &mut Context<Self>) {
        if self
            .history_export
            .as_ref()
            .is_none_or(|e| e.formats.is_empty())
        {
            self.notice = Some(Notice::warn(crate::i18n::t(L::HISTORY_NO_FORMATS)));
            cx.notify();
            return;
        }
        if self.picking {
            return;
        }
        self.picking = true;

        let formats = self
            .history_export
            .as_ref()
            .map(|e| e.formats.clone())
            .unwrap_or_default();
        let tx = self.tx.clone();
        cx.background_executor()
            .spawn(async move {
                let path = rfd::FileDialog::new()
                    .set_title(crate::i18n::t(L::HISTORY_EXPORT_PICK))
                    .pick_folder();
                let _ = tx.send(Msg::HistoryDirPicked { path, formats });
            })
            .detach();
        cx.notify();
    }

    fn export_history_to(
        &mut self,
        dest: &std::path::Path,
        formats: std::collections::BTreeSet<String>,
        cx: &mut Context<Self>,
    ) {
        self.history_export = None;
        if formats.is_empty() {
            self.notice = Some(Notice::warn(crate::i18n::t(L::HISTORY_NO_FORMATS)));
            cx.notify();
            return;
        }
        let entries: Vec<crate::history::HistoryEntry> = self
            .selected_history_entries()
            .into_iter()
            .cloned()
            .collect();
        match crate::history::export(&entries, &formats, dest) {
            Ok(report) => {
                self.notice = Some(Notice::ok_sticky(crate::i18n::history_exported(
                    report.written,
                    report.skipped,
                )));
                self.history_checked.clear();
            }
            Err(err) => self.notice = Some(Notice::error(err)),
        }
        cx.notify();
    }

    pub(crate) fn confirm_delete_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.history_checked.is_empty() {
            return;
        }
        let count = self.history_checked.len();
        let weak = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let weak = weak.clone();
            alert
                .confirm()
                .title(crate::i18n::history_delete_title(count))
                .description(crate::i18n::t(L::HISTORY_DELETE_DESC))
                .ok_text(crate::i18n::t(L::HISTORY_DELETE))
                .ok_variant(gpui_kit::component::button::ButtonVariant::Danger)
                .cancel_text(crate::i18n::t(L::HISTORY_EXPORT_CANCEL))
                .on_ok(move |_, _, cx| {
                    let _ = weak.update(cx, |this, cx| this.delete_history_now(cx));
                    true
                })
        });
    }

    fn delete_history_now(&mut self, cx: &mut Context<Self>) {
        let ids = self.history_checked.clone();
        let mut kept = Vec::new();
        let mut removed = 0usize;
        for entry in std::mem::take(&mut self.history) {
            if ids.contains(&entry.id) {
                match crate::history::delete(&entry) {
                    Ok(()) => removed += 1,
                    Err(err) => {
                        crate::crashlog::log_warn(format!("history delete: {err}"));
                        kept.push(entry);
                    }
                }
            } else {
                kept.push(entry);
            }
        }
        self.history = kept;
        self.history_checked.clear();
        self.notice = Some(Notice::info(crate::i18n::history_deleted(removed)));
        cx.notify();
    }

    fn record_history(&mut self, id: &str, output: Option<&std::path::Path>, process_sec: f64) {
        let (Some(task), Some(output)) = (
            self.tasks.iter().find(|task| task.id == id).cloned(),
            output,
        ) else {
            return;
        };
        let row = settings_for_row(
            &self.settings,
            &self.hotwords,
            &task,
            oneasr_core::i18n::ui_lang(),
        );
        match crate::history::record_success(
            &task,
            output,
            process_sec,
            &row,
            &crate::history::root_dir(),
        ) {
            Ok(entry) => self.history.insert(0, entry),
            Err(err) => crate::crashlog::log_warn(format!("history: {err}")),
        }
    }
}

impl OneAsrApp {
    fn beep(&self, kind: crate::sfx::Sfx) {
        if self.settings.sound {
            crate::sfx::play(kind);
        }
    }
}

pub(crate) fn hotwords_need_save(
    saved: &oneasr_core::HotwordStore,
    current: &oneasr_core::HotwordStore,
) -> bool {
    saved != current
}

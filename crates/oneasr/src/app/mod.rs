use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use gpui_kit::base::VirtualListScrollHandle;
use gpui_kit::component::WindowExt as _;
use gpui_kit::*;

use crate::i18n::L;

pub mod confirm;
mod download;
pub(crate) mod effects;
mod feedback;
mod history;
mod hotwords;
mod queue;
mod runner;
pub mod session;
mod settings;
mod setup;
mod stats;
pub mod task;
mod transcript;
pub mod worker;

use confirm::{Confirm, ConfirmKind};
pub(crate) use download::DownloadState;
pub use download::{DownloadTarget, EngineStatus};
use effects::{AppCommand, AppEffects};
pub(crate) use history::{HistoryEvent, HistoryView};
pub(crate) use hotwords::{HotwordState, hotword_group_is_default};
pub(crate) use queue::{QueueState, UndoKind, UndoState};
pub(crate) use runner::RunnerState;
pub use settings::DirTarget;
pub(crate) use settings::{SettingsState, UpdateState};
pub(crate) use stats::{StatsHover, StatsState};
use transcript::GuideDrag;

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
    /// 持续刷新类通知（例如下载进度）的稳定频道名：
    /// 状态栏动画用它作 `ElementId`，每次刷新百分比时不再重新触发淡入（防止一闪一闪）。
    pub(crate) channel: Option<&'static str>,
    pub(crate) detail: Option<String>,
    /// 门禁类通知（模型缺失 / 未就绪）存的是**原因原文**，短句在显示时现算。
    ///
    /// 之前这里存的是渲染好的短句：中文下点「全部开始」→ 底栏提示「模型缺失」→
    /// 切成英文，那条通知还是中文（Warn 不超时），底栏就成了双语现场。
    reason: Option<String>,
}

impl Notice {
    pub(crate) fn info(text: impl Into<String>) -> Self {
        Self {
            kind: NoticeKind::Info,
            text: text.into(),
            at: Instant::now(),
            sticky: false,
            channel: None,
            detail: None,
            reason: None,
        }
    }

    /// 持续刷新的进度通知：常驻不因 3 秒超时消失，并用稳定频道避免每次更新闪烁。
    pub(crate) fn live(channel: &'static str, text: impl Into<String>) -> Self {
        Self {
            kind: NoticeKind::Info,
            text: text.into(),
            at: Instant::now(),
            sticky: true,
            channel: Some(channel),
            detail: None,
            reason: None,
        }
    }

    pub(crate) fn ok(text: impl Into<String>) -> Self {
        Self {
            kind: NoticeKind::Ok,
            text: text.into(),
            at: Instant::now(),
            sticky: false,
            channel: None,
            detail: None,
            reason: None,
        }
    }

    pub(crate) fn ok_sticky(text: impl Into<String>) -> Self {
        Self {
            kind: NoticeKind::Ok,
            text: text.into(),
            at: Instant::now(),
            sticky: true,
            channel: None,
            detail: None,
            reason: None,
        }
    }

    pub(crate) fn warn(text: impl Into<String>) -> Self {
        Self {
            kind: NoticeKind::Warn,
            text: text.into(),
            at: Instant::now(),
            sticky: false,
            channel: None,
            detail: None,
            reason: None,
        }
    }

    pub(crate) fn error(text: impl Into<String>) -> Self {
        Self {
            kind: NoticeKind::Error,
            text: text.into(),
            at: Instant::now(),
            sticky: false,
            channel: None,
            detail: None,
            reason: None,
        }
    }

    pub(crate) fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// 门禁通知：文案由原因现算，切界面语言后重画就是新语言，不存在快照。
    pub(crate) fn blocked(reason: impl Into<String>) -> Self {
        let reason = reason.into();
        Self {
            kind: NoticeKind::Warn,
            text: String::new(),
            at: Instant::now(),
            sticky: false,
            channel: None,
            detail: Some(reason.clone()),
            reason: Some(reason),
        }
    }

    /// 要显示的那一句。门禁通知每次按**调用方给的界面语言**重算，其余通知是
    /// 创建时的快照。
    ///
    /// 语言由界面层传进来（App 自己的设置），不在这里查全局：渲染路径读全局是
    /// 「切了语言但底栏还是旧语言」的经典来源。
    pub(crate) fn message(&self, lang: oneasr_core::i18n::UiLang) -> String {
        match self.reason.as_deref() {
            Some(reason) => crate::i18n::short_reason_in(lang, reason),
            None => self.text.clone(),
        }
    }

    fn transient(self_kind: NoticeKind, sticky: bool) -> bool {
        !sticky && matches!(self_kind, NoticeKind::Info | NoticeKind::Ok)
    }
}

/// 就绪门禁的通知：只存原因，短句与详情在显示时现算（见 `Notice::message`）。
pub(crate) fn blocked_notice(reason: String) -> Notice {
    Notice::blocked(reason)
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
        ids: Vec<String>,
        clear_selection: bool,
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

pub(crate) struct OneAsrApp {
    pub(crate) focus: FocusHandle,
    pub(crate) queue_focus: FocusHandle,
    pub(crate) queue_scroll: VirtualListScrollHandle,
    pub(crate) transcript_scroll: VirtualListScrollHandle,
    pub(crate) settings_scroll: ScrollHandle,
    pub(crate) models_scroll: ScrollHandle,
    pub(crate) manual_scroll: ScrollHandle,

    pub(crate) screen: crate::ui::Screen,
    /// 首启向导处于激活态时持有草稿；None 表示在工作台。
    pub(crate) setup: Option<crate::ui::setup::SetupState>,
    /// 说明书当前 tab（指南页只展示说明书）。
    pub(crate) manual_tab: crate::ui::manual::ManualTab,
    pub(crate) picking: bool,
    pub(crate) notice: Option<Notice>,

    queue: QueueState,
    runner: RunnerState,
    settings: SettingsState,
    hotwords: HotwordState,
    downloads: DownloadState,
    stats: StatsState,
    history: Entity<HistoryView>,

    pub(crate) hotword_rename: Option<(String, Entity<gpui_kit::component::input::InputState>)>,
    rename_sub: Option<Subscription>,
    pub(crate) hotword_new_word: Option<Entity<gpui_kit::component::input::InputState>>,
    word_sub: Option<Subscription>,
    pub(crate) transcript_edit: Option<(
        String,
        usize,
        Entity<gpui_kit::component::input::InputState>,
    )>,
    /// 外部文件拖进窗口时遮罩是否出现；只驱动颜色与透明度，不参与布局。
    pub(crate) external_drag_over: bool,
    edit_sub: Option<Subscription>,
    transcript_guide: Option<f32>,
    /// 指针停在参考线的抓取区上：与拖动一样显示读数（悬停就能看到当前长度）。
    transcript_guide_hover: bool,
    transcript_guide_drag: Option<GuideDrag>,
    /// 当前打开的语言选择浮层：`(key, expanded)`，关闭后自动复位回前 5 项折叠态。
    pub(crate) lang_picker: Option<(String, bool)>,

    /// 底栏当前打开的模型切换浮层："asr" / "align"。
    pub(crate) engine_menu: Option<String>,

    /// 进度条显示值：目标来自 runner，实际值由 Tween 平滑跟随。
    pub(crate) progress_tween: Option<crate::design::motion::Tween>,
    /// 该补间所跟随的目标比例，None 表示这一趟还没有已知进度。
    pub(crate) progress_target: Option<f32>,
    /// 该补间归属的任务 ID：换到下一条任务时直接清零重起，绝不倒退动画
    /// （TLA+ `HistoryMotionLifecycle::InvNoBackwardsProgressOnNewJob`）。
    pub(crate) progress_task_id: Option<String>,

    /// 上一次算给 `motion::set_reduce_motion` 的输入 `(settings.motion, 系统偏好)`。
    /// `apply_effects` 每轮都会调 `apply_motion_preference`，设置没变就不必再归一、
    /// 也不必再写一遍 gpui 的开关。
    motion_applied: Option<(String, Option<bool>)>,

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

impl OneAsrApp {
    pub(crate) fn new(cx: &mut Context<Self>, initial: Vec<PathBuf>) -> Self {
        let (settings, settings_notice) = SettingsState::load();
        crate::design::theme::apply_by_id(&settings.current().selected_theme, cx);
        let (hotwords, hotword_notice) = HotwordState::load();
        let startup_notice = settings_notice.or(hotword_notice);
        let (tx, rx) = mpsc::channel();

        let in_setup = setup::first_setup(settings.current().welcome_done, !initial.is_empty());
        let mut queue = QueueState::default();
        let restore_fx = queue.restore(settings.current());

        let history = cx.new(|_| HistoryView::new());
        cx.subscribe(&history, |this, _, event: &HistoryEvent, cx| {
            this.on_history_event(event, cx);
        })
        .detach();

        let mut app = Self {
            focus: cx.focus_handle(),
            queue_focus: cx.focus_handle(),
            queue_scroll: VirtualListScrollHandle::new(),
            transcript_scroll: VirtualListScrollHandle::new(),
            settings_scroll: ScrollHandle::new(),
            models_scroll: ScrollHandle::new(),
            manual_scroll: ScrollHandle::new(),
            screen: crate::ui::Screen::Queue,
            setup: in_setup
                .then(|| crate::ui::setup::SetupState::from_settings(settings.current())),
            manual_tab: crate::ui::manual::ManualTab::Features,
            picking: false,
            notice: startup_notice,
            queue,
            runner: RunnerState::default(),
            settings,
            hotwords,
            downloads: DownloadState::default(),
            stats: StatsState::load(),
            history,
            hotword_rename: None,
            rename_sub: None,
            hotword_new_word: None,
            word_sub: None,
            transcript_edit: None,
            external_drag_over: false,
            edit_sub: None,
            transcript_guide: None,
            transcript_guide_hover: false,
            transcript_guide_drag: None,
            lang_picker: None,
            engine_menu: None,
            progress_tween: None,
            progress_target: None,
            progress_task_id: None,
            motion_applied: None,
            tx,
            rx,
        };

        if app.notice.is_none()
            && let Err(reason) = app.settings.current().can_start()
        {
            app.notice = Some(blocked_notice(reason));
        }
        app.start_pump(cx);
        app.apply_effects(restore_fx, cx);
        app.apply_motion_preference(cx);
        app.sample_system_motion_preference(cx);
        if !initial.is_empty() {
            app.add_paths(initial, cx);
        }
        app
    }

    pub(crate) fn init_cli_overrides(
        &mut self,
        force_setup: bool,
        screen: Option<crate::ui::Screen>,
    ) {
        if force_setup {
            self.setup = Some(crate::ui::setup::SetupState::from_settings(
                self.settings.current(),
            ));
        }
        if let Some(screen) = screen {
            self.screen = screen;
        }
    }

    pub(crate) fn in_setup(&self) -> bool {
        self.setup.is_some()
    }

    pub(crate) fn engine_menu_open(&self, key: &str) -> bool {
        self.engine_menu.as_deref() == Some(key)
    }

    pub(crate) fn set_engine_menu(&mut self, key: &str, open: bool, cx: &mut Context<Self>) {
        if open {
            self.engine_menu = Some(key.to_owned());
        } else if self.engine_menu_open(key) {
            self.engine_menu = None;
        }
        cx.notify();
    }

    pub(crate) fn close_engine_menu(&mut self, cx: &mut Context<Self>) {
        if self.engine_menu.take().is_some() {
            cx.notify();
        }
    }

    pub(crate) fn lang_picker_open(&self, key: &str) -> (bool, bool) {
        match self.lang_picker.as_ref() {
            Some((active, expanded)) if active == key => (true, *expanded),
            _ => (false, false),
        }
    }

    pub(crate) fn set_lang_picker_open(&mut self, key: String, open: bool, cx: &mut Context<Self>) {
        if open {
            self.lang_picker = Some((key, false));
        } else if self
            .lang_picker
            .as_ref()
            .is_some_and(|(active, _)| active == &key)
        {
            self.lang_picker = None;
        }
        cx.notify();
    }

    pub(crate) fn toggle_lang_picker_expanded(&mut self, key: &str, cx: &mut Context<Self>) {
        if let Some((active, expanded)) = self.lang_picker.as_mut()
            && active == key
        {
            *expanded = !*expanded;
            cx.notify();
        }
    }

    pub(crate) fn close_lang_picker(&mut self, cx: &mut Context<Self>) {
        if self.lang_picker.take().is_some() {
            cx.notify();
        }
    }

    pub(crate) fn apply_effects(&mut self, effects: AppEffects, cx: &mut Context<Self>) {
        // 动的开关很便宜（静态写入 + `App::reduce_motion`），而且保存、放弃改动、
        // 重设为默认值都可能改到它，所以不做成 `AppEffects` 的一个位，每次统一对齐。
        self.apply_motion_preference(cx);
        if effects.sync_ui_lang {
            oneasr_core::i18n::set_ui_lang(self.settings.current().resolved_ui_language());
        }
        if let Some(id) = &effects.sync_theme {
            crate::design::theme::apply_by_id(id, cx);
        }
        if effects.sync_worker {
            self.runner.sync_settings(self.settings.current());
        }
        if effects.jump_to_queue {
            self.screen = crate::ui::Screen::Queue;
        }
        if let Some((ix, strategy)) = effects.scroll_queue_to {
            self.queue_scroll.scroll_to_item(ix, strategy);
        }
        if effects.save_queue {
            self.queue.save_index();
        }
        if let Some(beep) = effects.beep {
            self.beep(beep);
        }
        if let Some(notice) = effects.notice {
            self.notice = Some(notice);
        }
        for cmd in effects.commands {
            self.execute_command(cmd, cx);
        }
        if effects.quit {
            cx.quit();
        }
        if effects.notify {
            cx.notify();
        }
    }

    /// 把三态偏好 + 系统偏好算成生效值，写进 `motion`（以及 gpui 自己的
    /// `reduce_motion`）。
    ///
    /// 每轮 `apply_effects` 都会调到这里，而设置大多数时候没变：输入跟上次一样
    /// 就直接返回，不重算也不重写（只比一个 `&str` 和一个 `Option<bool>`）。
    pub(crate) fn apply_motion_preference(&mut self, cx: &mut App) {
        let system = crate::design::motion_pref::system_animations_enabled();
        let settings = self.settings.current();
        if self
            .motion_applied
            .as_ref()
            .is_some_and(|(applied, seen)| applied == &settings.motion && *seen == system)
        {
            return;
        }
        let enabled = settings.motion_enabled(system);
        self.motion_applied = Some((settings.motion.clone(), system));
        crate::design::motion::set_reduce_motion(cx, !enabled);
    }

    /// 系统偏好的后台采样（只有 Linux 会真的起任务）。
    ///
    /// Linux 上读它要起 `gsettings` 子进程，不能拦着启动那一帧：先按「未知」
    /// 跑起来，采到之后把结果应用一次。Windows / macOS 是进程内查询，
    /// 上面的 `apply_motion_preference` 当场就有值，这里什么也不做。
    fn sample_system_motion_preference(&mut self, cx: &mut Context<Self>) {
        if !crate::design::motion_pref::claim_background_probe() {
            return;
        }
        let app = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let sampled = cx
                .background_executor()
                .spawn(async { crate::design::motion_pref::probe_in_background() })
                .await;
            // 读不到（没有 GNOME / `gsettings`）就保持“动效开着”，不必再算一遍。
            if sampled.is_some() {
                app.update(cx, |app, cx| app.apply_motion_preference(cx))
                    .ok();
            }
        })
        .detach();
    }

    fn execute_command(&mut self, cmd: AppCommand, cx: &mut Context<Self>) {
        match cmd {
            AppCommand::ProbeDuration { id, path } => {
                let tx = self.tx.clone();
                oneasr_core::probe_duration_async(path, move |secs| {
                    let _ = tx.send(Msg::Duration { id, secs });
                });
            }
            AppCommand::StopTask(id) => {
                let fx = self.runner.stop_task(&mut self.queue, &id);
                if fx.save_queue {
                    self.queue.save_index();
                }
                if let Some(notice) = fx.notice {
                    self.notice = Some(notice);
                }
            }
            AppCommand::HaltRun => {
                self.runner.halt_run(&mut self.queue);
                self.queue.save_index();
            }
            AppCommand::StartDownload {
                model_id,
                label,
                handle,
            } => {
                let key = model_id.as_str().to_owned();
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
                                message: format!("{label} · {percent}%"),
                            });
                        });
                        let (ok, cancelled, message) = match outcome {
                            oneasr_core::DownloadOutcome::Completed { .. } => {
                                (true, false, crate::i18n::model_download_done(&label))
                            }
                            oneasr_core::DownloadOutcome::Cancelled { .. } => (
                                false,
                                true,
                                crate::i18n::t(L::DOWNLOAD_CANCELLED).to_owned(),
                            ),
                            oneasr_core::DownloadOutcome::Failed { message, .. } => {
                                (false, false, message)
                            }
                        };
                        let _ = tx.send(Msg::DownloadDone {
                            key,
                            ok,
                            cancelled,
                            message,
                        });
                    })
                    .detach();
            }
            AppCommand::CheckUpdate => {
                let tx = self.tx.clone();
                cx.background_executor()
                    .spawn(async move {
                        let result = oneasr_core::update::check_latest(env!("CARGO_PKG_VERSION"));
                        let _ = tx.send(Msg::UpdateChecked(result));
                    })
                    .detach();
            }
            AppCommand::SmartBreak {
                id,
                input,
                lang,
                preset,
            } => {
                let tx = self.tx.clone();
                cx.background_executor()
                    .spawn(async move {
                        let text = transcript::broken_text(&input, &lang, &preset);
                        let _ = tx.send(Msg::TranscriptBroken { id, input, text });
                    })
                    .detach();
            }
            AppCommand::PickFiles => {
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
            }
            AppCommand::PickDir(target) => {
                let tx = self.tx.clone();
                cx.background_executor()
                    .spawn(async move {
                        let path = rfd::FileDialog::new()
                            .set_title(target.label())
                            .pick_folder();
                        let _ = tx.send(Msg::DirPicked { target, path });
                    })
                    .detach();
            }
            AppCommand::PickTranscript { id } => {
                let tx = self.tx.clone();
                let exts = oneasr_core::transcript::TRANSCRIPT_EXTS;
                cx.background_executor()
                    .spawn(async move {
                        let path = rfd::FileDialog::new()
                            .add_filter("Transcript", exts)
                            .pick_file();
                        let _ = tx.send(Msg::TranscriptPicked { id, path });
                    })
                    .detach();
            }
            AppCommand::PickHistoryExportDir {
                formats,
                ids,
                clear_selection,
            } => {
                let tx = self.tx.clone();
                cx.background_executor()
                    .spawn(async move {
                        let path = rfd::FileDialog::new()
                            .set_title(crate::i18n::t(L::HISTORY_EXPORT_PICK))
                            .pick_folder();
                        let _ = tx.send(Msg::HistoryDirPicked {
                            path,
                            formats,
                            ids,
                            clear_selection,
                        });
                    })
                    .detach();
            }
            AppCommand::CopyClipboard(text) => {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
            }
            AppCommand::OpenUrl(url) => {
                if let Err(err) = crate::shell::open_url(&url) {
                    self.notice = Some(Notice::error(err));
                }
            }
            AppCommand::OpenPath(path) => {
                if let Err(err) = crate::shell::open_path(&path) {
                    self.notice = Some(Notice::error(err));
                }
            }
            AppCommand::RevealPath(path) => {
                if let Err(err) = crate::shell::open_containing_folder(&path) {
                    self.notice = Some(Notice::error(err));
                }
            }
            AppCommand::OpenDir(dir) => {
                if let Err(err) = crate::shell::open_dir(&dir) {
                    self.notice = Some(Notice::error(err));
                }
            }
        }
    }

    fn start_pump(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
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
                    let tooltip = match this.runner.progress() {
                        Some(stage) if !stage.is_empty() => format!("OneAsr · {stage}"),
                        _ => "OneAsr".to_owned(),
                    };
                    crate::tray::set_tooltip(&tooltip);
                });

                let Ok(messages) = this.update(cx, |this, _| this.drain()) else {
                    break;
                };

                let _ = this.update(cx, |this, cx| {
                    let now = Instant::now();
                    let mut changed = this.queue.expire_undo(now);
                    if this.queue.expire_clear_confirm(now) {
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
                self.settings.apply_update_result(result);
                cx.notify();
            }
            Msg::Worker(msg) => self.apply_worker(msg, cx),
            Msg::DownloadProgress {
                key,
                percent,
                message,
            } => {
                let fx = self.downloads.on_progress(&key, percent, message);
                self.apply_effects(fx, cx);
            }
            Msg::DownloadDone {
                key,
                ok,
                cancelled,
                message,
            } => {
                // 取消不该标红，也不该留在 Setup 的错误表里。
                if let Some(setup) = self.setup.as_mut() {
                    if ok || cancelled {
                        setup.errors.remove(&key);
                    } else {
                        setup.errors.insert(key.clone(), message.clone());
                    }
                }
                let fx = self.downloads.on_done(&key, ok, cancelled, message);
                self.apply_effects(fx, cx);
            }
            Msg::DirPicked { target, path } => {
                self.picking = false;
                let Some(path) = path else {
                    cx.notify();
                    return;
                };
                if let DirTarget::Model(id) = target
                    && let Some(setup) = self.setup.as_mut()
                {
                    setup.errors.remove(id.as_str());
                }
                let fx = self.settings.apply_dir_pick(target, path);
                self.apply_effects(fx, cx);
            }
            Msg::HistoryDirPicked {
                path,
                formats,
                ids,
                clear_selection,
            } => {
                self.picking = false;
                if let Some(dest) = path {
                    self.export_history_to(&dest, formats, &ids, clear_selection, cx);
                } else {
                    cx.notify();
                }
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
                let fx = self.queue.apply_broken_transcript(&id, &input, text);
                self.apply_effects(fx, cx);
            }
            Msg::Duration { id, secs } => {
                self.queue.set_duration(&id, secs);
                cx.notify();
            }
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
                self.hotwords.ensure_selected_group();
                self.ensure_hotword_input(window, cx);
            }
            crate::ui::Screen::History => self.ensure_history_search(window, cx),
            _ => {}
        }
        cx.notify();
    }

    pub(crate) fn go_to_queue(&mut self, cx: &mut Context<Self>) {
        self.screen = crate::ui::Screen::Queue;
        cx.notify();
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

    pub(crate) fn dismiss_overlays(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let mut changed = self.history.update(cx, |view, cx| view.dismiss_export(cx));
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

    fn unsaved_parts(&self) -> Vec<String> {
        let mut parts = Vec::new();
        if self.settings.is_dirty() {
            parts.push(crate::i18n::t(L::NAV_SETTINGS).to_owned());
        }
        if self.hotwords.is_dirty() {
            parts.push(crate::i18n::t(L::NAV_HOTWORDS).to_owned());
        }
        for name in self.queue.dirty_script_names() {
            parts.push(crate::i18n::dirty_script_of(&name));
        }
        parts
    }

    pub(crate) fn has_unsaved(&self) -> bool {
        self.settings.is_dirty() || self.hotwords.is_dirty() || self.queue.has_dirty_script()
    }

    /// 底栏「未保存」胶囊要说的那一句。
    ///
    /// 两条不变量：
    /// - **不被另一处脏态吞掉**：当前页自己的改动在它自己的工具条上已经写着了，
    ///   但那不代表别处也干净；只有「脏的就只有当前页那一处」才不重复报。
    /// - **只报数量**：一处时给名字（设置 / 热词 / 文稿名），多处时给条数，
    ///   不再「取第一条就算结论」。
    pub(crate) fn dirty_hint_text(&self, lang: oneasr_core::i18n::UiLang) -> Option<String> {
        let parts = self.unsaved_parts();
        if parts.is_empty() {
            return None;
        }
        let owned_here = match self.screen {
            crate::ui::Screen::Settings => self.settings.is_dirty(),
            crate::ui::Screen::Hotwords => self.hotwords.is_dirty(),
            crate::ui::Screen::Transcript => self
                .queue
                .selected_task()
                .and_then(|t| t.script())
                .is_some_and(|s| s.dirty()),
            _ => false,
        };
        if owned_here && parts.len() <= 1 {
            return None;
        }
        if parts.len() > 1 {
            return Some(crate::i18n::dirty_count_in(lang, parts.len()));
        }
        if self.settings.is_dirty() {
            return Some(crate::i18n::dirty_settings_in(lang));
        }
        if self.hotwords.is_dirty() {
            return Some(crate::i18n::dirty_hotwords_in(lang));
        }
        self.queue
            .dirty_script_names()
            .first()
            .map(|name| crate::i18n::dirty_script_in(lang, name))
    }

    /// App 自己的界面语言：设置是唯一来源。
    ///
    /// 底栏这类**派生**文案走它，而不是渲染时去读全局 `ui_lang()`：全局是
    /// 「已经生效的语言」，设置是「现在该用哪种语言」，两者在同一帧里不一致
    /// 时，读全局的那部分就会留在旧语言里。
    pub(crate) fn ui_lang(&self) -> oneasr_core::i18n::UiLang {
        self.settings.current().resolved_ui_language()
    }

    pub(crate) fn go_dirty_target(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // 优先跳往「不是当前所在页」的脏目标，避免用户在设置页且热词也未保存时点「去处理」原地空转
        // （TLA+ `DownloadSettingsSetup::InvGoDirtyTargetAlwaysNavigates`）。
        if self.settings.is_dirty() && self.screen != crate::ui::Screen::Settings {
            self.go_screen(crate::ui::Screen::Settings, window, cx);
        } else if self.hotwords.is_dirty() && self.screen != crate::ui::Screen::Hotwords {
            self.go_screen(crate::ui::Screen::Hotwords, window, cx);
        } else if let Some((id, _)) = self.queue.first_dirty_script()
            && (self.screen != crate::ui::Screen::Transcript
                || self.queue.selected_id() != Some(id))
        {
            let id = id.to_owned();
            self.queue.set_selected(Some(id));
            self.go_screen(crate::ui::Screen::Transcript, window, cx);
        } else if self.settings.is_dirty() {
            self.go_screen(crate::ui::Screen::Settings, window, cx);
        } else if self.hotwords.is_dirty() {
            self.go_screen(crate::ui::Screen::Hotwords, window, cx);
        } else if let Some((id, _)) = self.queue.first_dirty_script() {
            let id = id.to_owned();
            self.queue.set_selected(Some(id));
            self.go_screen(crate::ui::Screen::Transcript, window, cx);
        }
    }

    pub(crate) fn save_all_dirty(&mut self, cx: &mut Context<Self>) -> Result<usize, String> {
        self.commit_transcript_line(cx);
        let mut saved = 0usize;
        let mut errors: Vec<String> = Vec::new();
        let mut sync_worker = false;
        if self.settings.is_dirty() {
            match self.settings.save_raw() {
                Ok(()) => {
                    saved += 1;
                    sync_worker = true;
                }
                Err(err) => errors.push(format!("{}：{err}", crate::i18n::t(L::NAV_SETTINGS))),
            }
        }
        if self.hotwords.is_dirty() {
            match self.hotwords.save_raw() {
                Ok(()) => saved += 1,
                Err(err) => errors.push(format!("{}：{err}", crate::i18n::t(L::NAV_HOTWORDS))),
            }
        }
        let (scripts_saved, script_errors) = self.queue.save_dirty_scripts();
        saved += scripts_saved;
        errors.extend(script_errors);
        if sync_worker {
            self.runner.sync_settings(self.settings.current());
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
        let running = self.runner.in_flight() || self.queue.has_running_or_queued();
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

    pub(crate) fn cancel_downloads_on_quit(&mut self) {
        self.downloads.cancel_all();
    }

    fn apply_confirm(&mut self, window: &mut Window, cx: &mut Context<Self>, kind: ConfirmKind) {
        match kind {
            ConfirmKind::Quit { running: _ } => {
                // 确认时重查当前运行态，不信弹窗打开时的旧快照，并统一清理下载与托盘图标
                // （TLA+ `DownloadSettingsSetup::InvQuitCleansTrayAndDownloads`）。
                let running_now = self.runner.in_flight() || self.queue.has_running_or_queued();
                if self.has_unsaved() {
                    match self.save_all_dirty(cx) {
                        Ok(_) => {
                            if running_now {
                                self.runner.halt_run(&mut self.queue);
                                self.queue.save_index();
                            }
                            self.downloads.cancel_all();
                            crate::tray::shutdown();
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
                    if running_now {
                        self.runner.halt_run(&mut self.queue);
                        self.queue.save_index();
                    }
                    self.downloads.cancel_all();
                    crate::tray::shutdown();
                    cx.quit();
                }
            }
            ConfirmKind::Polish { task } => self.polish_now(&task, cx),
            ConfirmKind::RereadTranscript { task } => self.reread_transcript_now(&task, cx),
            ConfirmKind::DeleteHotword { group } => self.remove_hotword_group_now(&group, cx),
            ConfirmKind::ResetSettings => self.settings_reset_default(window, cx),
            ConfirmKind::ClearTaskLog => self.clear_task_log(cx),
            ConfirmKind::DeleteHistory => self.delete_history_now(cx),
        }
    }

    fn quit_discard(&mut self, cx: &mut Context<Self>) {
        self.runner.halt_run(&mut self.queue);
        self.queue.save_index();
        self.downloads.cancel_all();
        crate::tray::shutdown();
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

    fn beep(&self, kind: crate::sfx::Sfx) {
        if self.settings.current().sound {
            crate::sfx::play(kind);
        }
    }

    #[cfg(test)]
    pub(crate) fn clear_queue_for_test(&mut self) {
        self.queue.clear_for_test();
    }

    #[cfg(test)]
    pub(crate) fn settings_snapshot(&self) -> &oneasr_core::settings::Settings {
        self.settings.snapshot()
    }

    #[cfg(test)]
    pub(crate) fn enter_setup_for_test(&mut self) {
        self.settings.mutate(|s| s.welcome_done = false);
        self.setup = Some(crate::ui::setup::SetupState::from_settings(
            self.settings.current(),
        ));
    }

    #[cfg(test)]
    pub(crate) fn set_history_query_for_test(&mut self, query: &str, cx: &mut Context<Self>) {
        self.history
            .update(cx, |view, cx| view.set_query_for_test(query, cx));
    }
}

#[cfg(test)]
pub(crate) fn pin_test_data_root() -> PathBuf {
    static DATA_ROOT: std::sync::Once = std::sync::Once::new();
    let dir = std::env::temp_dir().join("oneasr-ui-tests");
    DATA_ROOT.call_once(|| {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).ok();
        // 放一份空 settings.json，阻止 Settings::load_with_report 退回读取
        // 仓库根目录（install_settings_path）里的真实用户配置。
        let _ = std::fs::write(dir.join("settings.json"), b"{}");
        oneasr_core::set_data_root_override(dir.clone());
    });
    assert_eq!(
        oneasr_core::paths::data_dir(),
        dir,
        "测试必须固定在临时数据目录，绝不能落到仓库根目录"
    );
    dir
}

#[cfg(test)]
mod tests_ui;

#[cfg(test)]
mod tests {
    use super::{Notice, NoticeKind};

    #[test]
    fn export_notice_stays_until_the_next_one() {
        assert!(!Notice::transient(NoticeKind::Ok, true));
        assert!(Notice::transient(NoticeKind::Ok, false));
        assert!(!Notice::transient(NoticeKind::Warn, false));
    }
}

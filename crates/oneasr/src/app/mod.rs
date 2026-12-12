use std::path::PathBuf;
use std::rc::Rc;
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
pub(crate) mod score_tip;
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
use score_tip::ScoreTipState;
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

/// 通知自带的跳转动作：提示不只是说说，它还能把人带到该去的地方。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NoticeAction {
    /// 跳到还有未保存改动的那一处（设置 / 热词 / 文稿）。
    GoUnsaved,
}

#[derive(Debug, Clone)]
pub(crate) struct Notice {
    pub(crate) kind: NoticeKind,
    pub(crate) text: String,
    pub(crate) at: Instant,
    sticky: bool,
    pub(crate) channel: Option<&'static str>,
    pub(crate) detail: Option<String>,
    pub(crate) action: Option<NoticeAction>,
    reason: Option<String>,
}

impl Notice {
    fn build(
        kind: NoticeKind,
        text: impl Into<String>,
        sticky: bool,
        channel: Option<&'static str>,
    ) -> Self {
        Self {
            kind,
            text: text.into(),
            at: Instant::now(),
            sticky,
            channel,
            detail: None,
            action: None,
            reason: None,
        }
    }

    pub(crate) fn info(text: impl Into<String>) -> Self {
        Self::build(NoticeKind::Info, text, false, None)
    }

    pub(crate) fn live(channel: &'static str, text: impl Into<String>) -> Self {
        Self::build(NoticeKind::Info, text, true, Some(channel))
    }

    pub(crate) fn ok(text: impl Into<String>) -> Self {
        Self::build(NoticeKind::Ok, text, false, None)
    }

    pub(crate) fn ok_sticky(text: impl Into<String>) -> Self {
        Self::build(NoticeKind::Ok, text, true, None)
    }

    pub(crate) fn warn(text: impl Into<String>) -> Self {
        Self::build(NoticeKind::Warn, text, false, None)
    }

    /// 带跳转动作的警告：提示自己就是入口，点了能到该去的地方。
    pub(crate) fn warn_go_unsaved(text: impl Into<String>) -> Self {
        let mut notice = Self::build(NoticeKind::Warn, text, false, None);
        notice.action = Some(NoticeAction::GoUnsaved);
        notice
    }

    /// 被未保存的改动挡住时的统一提示。
    ///
    /// 底栏的未保存提示与这条通知说的是同一件事，所以它们共用一个位置、
    /// 一个外观和一个跳转入口——不再并排出现两遍。
    pub(crate) fn save_first() -> Self {
        Self::warn_go_unsaved(crate::i18n::t(L::SAVE_FIRST))
    }

    pub(crate) fn error(text: impl Into<String>) -> Self {
        Self::build(NoticeKind::Error, text, false, None)
    }

    pub(crate) fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub(crate) fn blocked(reason: impl Into<String>) -> Self {
        let reason = reason.into();
        Self {
            kind: NoticeKind::Warn,
            text: String::new(),
            at: Instant::now(),
            sticky: false,
            channel: None,
            detail: Some(reason.clone()),
            action: None,
            reason: Some(reason),
        }
    }

    pub(crate) fn is_blocked(&self) -> bool {
        self.reason.is_some()
    }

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

pub(crate) fn blocked_notice(reason: String) -> Notice {
    Notice::blocked(reason)
}

fn startup_blocked_notice(
    in_setup: bool,
    has_notice: bool,
    can_start: Result<(), String>,
) -> Option<Notice> {
    if in_setup || has_notice {
        return None;
    }
    can_start.err().map(blocked_notice)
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
    pub(crate) stats_scroll: ScrollHandle,

    pub(crate) screen: crate::ui::Screen,
    pub(crate) setup: Option<crate::ui::setup::SetupState>,
    pub(crate) manual_tab: crate::ui::manual::ManualTab,
    /// 说明书「参数」页签当前讲的分区。
    pub(crate) manual_section: crate::ui::manual::ManualSection,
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
    pub(crate) external_drag_over: bool,
    /// 外部拖拽的最新光标位置（窗口坐标）：`on_drop` 的监听拿不到
    /// 坐标，只能在 drag_move 时 latch，松手时作落位飞行起点。
    pub(crate) last_drop_pos: Option<Point<Pixels>>,
    /// 拖入落位飞行的共享状态（登记/量测/渲染三方共用同一份 Rc）。
    pub(crate) drop_fly: crate::ui::motion::drop_fly::DropFlyShared,
    edit_sub: Option<Subscription>,
    transcript_guide: Option<f32>,
    transcript_guide_hover: bool,
    transcript_guide_drag: Option<GuideDrag>,
    pub(crate) lang_picker: Option<(String, bool)>,

    pub(crate) engine_menu: Option<String>,

    /// 跟着光标走的评分明细浮层。
    pub(crate) score_tip: ScoreTipState,

    motion_applied: Option<Option<bool>>,

    tx: Sender<Msg>,
    rx: Receiver<Msg>,
}

/// 退出流程：把窗口真正关掉，进程退出跟着窗口关闭一起来。
///
/// 为什么不能直接 `cx.quit()`：Windows 上原生窗口的销毁是延后的（gpui-fast 把
/// `DestroyWindow` 挂在执行器上），弹层宿主（popup host）又挂在线程局部量里，
/// 只有主窗口的销毁在进程还活着时发生过，那个线程局部量才会被清空。直接退出的
/// 话，弹层宿主活到进程退出那一刻：线程局部量析构 → 销毁弹层 → WM_DESTROY →
/// 回调又去访问正在析构的线程局部量 → `AccessError`；而析构里不能展开 panic，
/// 进程直接 abort（`0xc0000409` STATUS_STACK_BUFFER_OVERRUN）。
///
/// 所以退出只有一个动作：关窗口。窗口一关，弹层宿主随窗口一起清掉，
/// 「最后一个窗口关闭」再把进程带走。
pub(crate) fn request_quit(handle: Option<AnyWindowHandle>, cx: &mut Context<OneAsrApp>) {
    match handle {
        Some(handle) => {
            // 移除标记要在一次窗口更新里写：gpui 在窗口更新结束时才检查它，
            // 并在那时真正把窗口摘掉——弹层宿主就是跟着这一步被清掉的。
            // 推到下一次 effect 再做：此刻调用方可能还握着窗口的借用。
            cx.defer(move |cx| {
                let mut closed = false;
                let _ = handle.update(cx, |_root, window, _| {
                    closed = true;
                    window.remove_window();
                });
                if !closed {
                    // 窗口已经不在了：没有窗口就没有弹层宿主，直接退出即可。
                    cx.quit();
                }
            });
        }
        // 没有窗口可关：没有窗口就没有弹层宿主，直接退出即可。
        None => cx.quit(),
    }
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
                        let app = discard_app.clone();
                        window.defer(cx, move |window, cx| {
                            // 退出前先把窗口摘掉：原生窗口的销毁必须在进程还活着时发生，
                            // 否则弹层宿主会活到进程退出那一刻，在线程局部量析构里
                            // 回调进自己，进程直接 abort（0xc0000409）。
                            let handle = window.window_handle();
                            let _ = app.update(cx, |this, cx| this.quit_discard(handle, cx));
                            window.close_dialog(cx);
                        });
                    }))
                    .child(commit.on_click(move |_, window, cx| {
                        let app = commit_app.clone();
                        let kind = commit_kind.clone();
                        window.defer(cx, move |window, cx| {
                            let _ = app.update(cx, |this, cx| {
                                this.apply_confirm(window, cx, kind);
                            });
                            window.close_dialog(cx);
                        });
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
        // 用例作用域要在读任何落盘状态之前就位：设置、热词、队列都从数据根读。
        #[cfg(test)]
        crate::app::pin_test_data_root();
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
            stats_scroll: ScrollHandle::new(),
            screen: crate::ui::Screen::Queue,
            setup: in_setup
                .then(|| crate::ui::setup::SetupState::from_settings(settings.current())),
            manual_tab: crate::ui::manual::ManualTab::Features,
            manual_section: crate::ui::manual::ManualSection::General,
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
            last_drop_pos: None,
            drop_fly: Rc::new(std::cell::RefCell::new(
                crate::ui::motion::drop_fly::DropFlyStore::default(),
            )),
            edit_sub: None,
            transcript_guide: None,
            transcript_guide_hover: false,
            transcript_guide_drag: None,
            lang_picker: None,
            engine_menu: None,
            score_tip: ScoreTipState::default(),
            motion_applied: None,
            tx,
            rx,
        };

        if let Some(notice) = startup_blocked_notice(
            app.setup.is_some(),
            app.notice.is_some(),
            app.settings.current().can_start(),
        ) {
            app.notice = Some(notice);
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
            request_quit(crate::tray::window_handle(), cx);
        }
        if effects.notify {
            cx.notify();
        }
    }

    pub(crate) fn apply_motion_preference(&mut self, cx: &mut App) {
        // 动效没有用户开关：一律跟随系统（读不到系统偏好时默认开着）。
        let system = crate::design::motion_pref::system_animations_enabled();
        if self.motion_applied == Some(system) {
            return;
        }
        let enabled = system.unwrap_or(true);
        self.motion_applied = Some(system);
        crate::design::motion::set_reduce_motion(cx, !enabled);
    }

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
                                    request_quit(crate::tray::window_handle(), cx);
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

    /// 一键送达：设置页的某个分区 → 说明书里同名的那一节。
    ///
    /// 「界面给不了的那部分」放在说明书里，但说明书不该是另一条路——
    /// 想知道这个分区到底怎么用，在原地一键就能到。
    pub(crate) fn open_manual_section(
        &mut self,
        section: crate::ui::manual::ManualSection,
        cx: &mut Context<Self>,
    ) {
        self.screen = crate::ui::Screen::Guide;
        self.manual_tab = crate::ui::manual::ManualTab::Settings;
        self.set_manual_section(section, cx);
    }

    pub(crate) fn set_manual_section(
        &mut self,
        section: crate::ui::manual::ManualSection,
        cx: &mut Context<Self>,
    ) {
        self.manual_section = section;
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

    pub(crate) fn ui_lang(&self) -> oneasr_core::i18n::UiLang {
        self.settings.current().resolved_ui_language()
    }

    pub(crate) fn go_dirty_target(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
                            request_quit(Some(window.window_handle()), cx);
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
                    request_quit(Some(window.window_handle()), cx);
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

    fn quit_discard(&mut self, handle: AnyWindowHandle, cx: &mut Context<Self>) {
        self.runner.halt_run(&mut self.queue);
        self.queue.save_index();
        self.downloads.cancel_all();
        crate::tray::shutdown();
        request_quit(Some(handle), cx);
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
    // 每个用例一个独立的数据根：settings.json / hotword.json / tasks/ 全部
    // 互不可见。落盘状态不再跨用例共享，用例之间就不用再靠执行顺序互相让路，
    // 也不用再靠「谁先跑」来猜结果。
    let scope = std::thread::current()
        .name()
        .map(test_scope_name)
        .unwrap_or_else(|| "unnamed".to_owned());
    let base = std::env::temp_dir().join("oneasr-ui-tests");
    // 进程级数据根仍然指向 base：GPUI 的后台线程没有用例作用域可用，
    // 至少别让它们落到仓库根目录。
    static DATA_ROOT: std::sync::Once = std::sync::Once::new();
    DATA_ROOT.call_once(|| {
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).ok();
        oneasr_core::set_data_root_override(base.clone());
    });
    let dir = base.join(&scope);
    // 同一个用例只初始化一次：初始化清掉上次的残留，但不能清掉本用例已经
    // 写进去的状态。
    static SCOPES: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> =
        std::sync::OnceLock::new();
    let scopes = SCOPES.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()));
    let fresh = scopes
        .lock()
        .map(|mut seen| seen.insert(scope.clone()))
        .unwrap_or(false);
    if fresh {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).ok();
        let _ = std::fs::write(dir.join("settings.json"), b"{}");
    }
    oneasr_core::paths::set_scoped_data_root(Some(dir.clone()));
    assert_eq!(
        oneasr_core::paths::data_dir(),
        dir,
        "测试必须固定在自己的临时数据目录，绝不能落到仓库根目录"
    );
    dir
}

/// 用例名当作用域名：路径里不能有分隔符，Windows 也不能有冒号这类保留字符。
#[cfg(test)]
fn test_scope_name(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

#[cfg(test)]
mod tests_ui;

#[cfg(test)]
mod tests {
    use super::{Notice, NoticeKind, startup_blocked_notice};

    #[test]
    fn export_notice_stays_until_the_next_one() {
        assert!(!Notice::transient(NoticeKind::Ok, true));
        assert!(Notice::transient(NoticeKind::Ok, false));
        assert!(!Notice::transient(NoticeKind::Warn, false));
    }

    #[test]
    fn startup_blocked_notice_is_suppressed_during_setup() {
        assert!(startup_blocked_notice(true, false, Err("model missing".into())).is_none());
        assert!(startup_blocked_notice(false, true, Err("model missing".into())).is_none());
        let shown = startup_blocked_notice(false, false, Err("model missing".into()));
        assert!(shown.as_ref().is_some_and(Notice::is_blocked));
        assert!(startup_blocked_notice(false, false, Ok(())).is_none());
    }
}

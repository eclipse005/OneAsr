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
pub(crate) mod score_tip;
pub mod session;
mod settings;
mod setup;
mod stats;
pub(crate) mod subtitle_audio;
pub(crate) mod subtitle_edit;
mod subtitle_player;
pub(crate) mod subtitle_style;
pub(crate) mod subtitle_timeline;
pub(crate) mod subtitle_waveform;
pub mod task;
pub(crate) mod transcript;
pub mod worker;

use confirm::{Confirm, ConfirmKind};
pub(crate) use download::{DownloadState, settings_want_timed_output};
use effects::{AppCommand, AppEffects};
pub(crate) use history::{HistoryEvent, HistoryView};
pub(crate) use hotwords::{HotwordState, hotword_group_is_default};
pub(crate) use queue::{BATCH_BAR_CLEARANCE, PageTaskSummary, QueueState, UndoKind, UndoState};
pub(crate) use runner::RunnerState;
use score_tip::ScoreTipState;
pub use settings::DirTarget;
pub(crate) use settings::{KeybindingFeedback, SettingsState, UpdateState};
pub(crate) use stats::{StatsHover, StatsState};

/// 测试里数「一次按键触发了几次动作」。生产构建里函数体是空的。
#[cfg(test)]
pub(crate) mod activation_probe {
    use std::cell::Cell;

    thread_local! {
        static HITS: Cell<u32> = const { Cell::new(0) };
    }

    pub(crate) fn reset() {
        HITS.set(0);
    }

    pub(crate) fn hit() {
        HITS.set(HITS.get().saturating_add(1));
    }

    pub(crate) fn get() -> u32 {
        HITS.get()
    }
}

pub(crate) fn note_activation() {
    #[cfg(test)]
    activation_probe::hit();
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NoticeKind {
    Info,
    Ok,
    Warn,
    Error,
}

/// 通知自带的跳转动作：提示不只是说说，它还能把人带到该去的地方。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NoticeAction {
    /// 跳到还有未保存改动的那一处（设置 / 热词 / 文稿）。
    GoUnsaved,
    /// 打开输出文件所在的文件夹（`Box<PathBuf>` 原样保存路径，配合 `detail` 装箱不撑大 `Notice`）。
    OpenContainingFolder(Box<PathBuf>),
}

#[derive(Debug, Clone)]
pub(crate) struct Notice {
    pub(crate) kind: NoticeKind,
    pub(crate) text: String,
    pub(crate) at: Instant,
    sticky: bool,
    pub(crate) channel: Option<&'static str>,
    /// 装箱使 `Notice` 保持原体积（`Result<_, Notice>` 有 `result_large_err` 门禁）。
    pub(crate) detail: Option<Box<str>>,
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

    /// 带「打开所在文件夹」动作的成功通知：绑定本次成功的实际输出路径。
    /// sticky 保留入口，避免 3 秒瞬时消退让用户来不及点。
    pub(crate) fn ok_open_folder(text: impl Into<String>, output: PathBuf) -> Self {
        let mut notice = Self::build(NoticeKind::Ok, text, true, None);
        notice.action = Some(NoticeAction::OpenContainingFolder(Box::new(output)));
        notice
    }

    /// 打开所在文件夹的目标路径：只有显式带该动作的通知才返回，
    /// 失败通知即使有 `detail` 错误详情也不会误出打开入口。
    pub(crate) fn open_folder_path(&self) -> Option<PathBuf> {
        match &self.action {
            Some(NoticeAction::OpenContainingFolder(path)) => Some(path.as_ref().clone()),
            _ => None,
        }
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
        self.detail = Some(detail.into().into_boxed_str());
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
            detail: Some(reason.clone().into_boxed_str()),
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

    FontDownloadProgress {
        id: &'static str,
        downloaded: u64,
        total: u64,
    },

    FontDownloadDone {
        id: &'static str,
        outcome: oneasr_core::subtitle::fonts::FontDownloadOutcome,
    },

    DirPicked {
        target: DirTarget,
        path: Option<PathBuf>,
    },

    TranscriptPicked {
        id: String,
        path: Option<PathBuf>,
    },

    SubtitlePicked(Option<PathBuf>),

    StyleVideoPicked(Option<PathBuf>),

    StyleBurnPicked(Option<PathBuf>),

    StyleAssExportPicked(Option<PathBuf>),

    StyleFrame {
        frame_gen: u64,
        frame: Result<oneasr_core::subtitle::video_stream::DecodedVideoFrame, String>,
    },

    StyleVideoReady {
        path: PathBuf,
        info: oneasr_core::media::VideoProbeInfo,
        ffmpeg: Option<PathBuf>,
        caps: Option<oneasr_core::subtitle::burn::BurnCaps>,
    },

    StyleBurnProgress {
        job_id: u64,
        progress: oneasr_core::subtitle::burn::BurnProgress,
    },

    StyleBurnDone {
        job_id: u64,
        output: PathBuf,
        result: Result<oneasr_core::subtitle::burn::BurnOutcome, String>,
    },

    SubtitleSavePicked(Option<PathBuf>),

    SubtitleExportPicked {
        path: Option<PathBuf>,
        format: oneasr_core::subtitle::finished::FinishedFormat,
        selected_only: bool,
    },

    SubtitleLocalDone {
        job_id: u64,
        kind: subtitle_edit::SubtitleLocalKind,
        doc_id: u64,
        range: (usize, usize),
        original: Vec<oneasr_core::Cue>,
        result: Result<
            Vec<(
                oneasr_core::Cue,
                Vec<oneasr_core::subtitle::finished::KaraokeSegment>,
            )>,
            String,
        >,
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

/// 壳层切页首次进场：每个页面每次应用会话只首次进入播放一次 `0→1` 淡入。
/// `visited` 在首次进入当帧登记，但播放中的序列由 `playing` 决定——下一帧 render
/// 命中 `visited` 也不能把进行中的淡入提前掐成 1.0；回访才直接落位 1.0。
/// 统计页由自身 `EntranceMemo` 与错峰独立管理，不走壳层淡入。
#[derive(Default)]
pub(crate) struct ScreenEntrance {
    visited: std::collections::HashSet<crate::ui::Screen>,
    playing: Option<(crate::ui::Screen, Instant, Duration)>,
}

impl ScreenEntrance {
    pub(crate) fn should_animate(
        &mut self,
        screen: crate::ui::Screen,
        now: Instant,
        duration: Duration,
        reduce_motion: bool,
    ) -> bool {
        if reduce_motion || screen == crate::ui::Screen::Stats {
            self.visited.insert(screen);
            self.playing = None;
            return false;
        }
        if let Some((active, started, span)) = self.playing {
            if active == screen && now.saturating_duration_since(started) < span {
                return true;
            }
            self.playing = None;
        }
        if self.visited.insert(screen) {
            self.playing = Some((screen, now, duration));
            return true;
        }
        false
    }
}

pub(crate) struct OneAsrApp {
    pub(crate) focus: FocusHandle,
    pub(crate) sidebar_focus: FocusHandle,
    pub(crate) titlebar_logo_focus: FocusHandle,
    pub(crate) queue_focus: FocusHandle,
    pub(crate) queue_scroll: VirtualListScrollHandle,
    pub(crate) match_borders: std::cell::RefCell<
        std::collections::HashMap<String, gpui_kit::base::motion::TransitionState<f32>>,
    >,
    pub(crate) match_focus: FocusHandle,
    pub(crate) match_scroll: VirtualListScrollHandle,
    pub(crate) subtitle_focus: FocusHandle,
    pub(crate) settings_scroll: ScrollHandle,
    /// 设置页「默认字幕样式 → 编辑」按钮的焦点句柄：弹窗关闭后归还给它。
    pub(crate) settings_style_edit_focus: FocusHandle,
    pub(crate) models_scroll: ScrollHandle,
    pub(crate) stats_scroll: ScrollHandle,
    pub(crate) subtitle_scroll: VirtualListScrollHandle,
    pub(crate) subtitle: Option<subtitle_edit::SubtitleDocState>,
    pub(crate) subtitle_style: subtitle_style::SubtitleStyleState,
    /// 设置页「默认字幕样式」独立编辑弹窗：open 驱动 Presence 开合，draft 在退场期间保留绘制。
    pub(crate) default_style_modal_open: bool,
    pub(crate) default_style_draft: Option<subtitle_style::DefaultStyleDraft>,
    pub(crate) subtitle_edit: Option<subtitle_edit::SubtitleEditState>,
    subtitle_edit_subs: Vec<Subscription>,
    /// 活动编辑输入是否偏离条目原文（还没回车也算未保存）；由输入的
    /// Change 事件维护，让无 cx 的守卫（has_unsaved/close_guard）也能读。
    pub(crate) subtitle_edit_dirty: bool,
    /// 文件选择回调在脏文档时暂存的打开请求：消息泵拿到窗口句柄后
    /// 经 present_pending_subtitle_open 走放弃确认。
    pub(crate) subtitle_pending_open: Option<subtitle_edit::SubtitleOpenRequest>,
    pub(crate) subtitle_find: Option<subtitle_edit::SubtitleFindState>,
    pub(crate) subtitle_offset_open: bool,
    pub(crate) subtitle_offset_input: Option<Entity<gpui_kit::component::input::InputState>>,
    subtitle_offset_subs: Vec<Subscription>,
    pub(crate) subtitle_quality_open: bool,
    pub(crate) shortcut_sheet_open: bool,
    pub(crate) shortcut_sheet_draft: Option<std::collections::BTreeMap<String, String>>,
    pub(crate) shortcut_sheet_tab: crate::ui::shortcuts::ShortcutSheetTab,
    pub(crate) shortcut_sheet_key_filter: Option<String>,
    pub(crate) shortcut_sheet_hover: Option<&'static str>,
    pub(crate) shortcut_sheet_search_query: String,
    pub(crate) shortcut_sheet_search_input: Option<Entity<gpui_kit::component::input::InputState>>,
    shortcut_sheet_search_sub: Option<Subscription>,
    pub(crate) shortcut_sheet_scroll: ScrollHandle,
    pub(crate) keybinding_recording: Option<&'static str>,
    pub(crate) keybinding_feedback: Option<KeybindingFeedback>,
    pub(crate) subtitle_local_job: Option<subtitle_edit::SubtitleLocalJob>,
    pub(crate) subtitle_local_preview: Option<subtitle_edit::SubtitleLocalPreview>,
    pub(crate) subtitle_local_gen: u64,

    pub(crate) screen: crate::ui::Screen,
    /// 壳层切页首次进场记录（每个页面每次应用会话只淡入一次）。
    pub(crate) screen_entrance: ScreenEntrance,
    /// 测试观察壳层切页透明度用（生产不额外存状态读数）。
    #[cfg(test)]
    pub(crate) last_screen_shell_opacity: f32,
    #[cfg(test)]
    pub(crate) last_sidebar_label_opacity: std::cell::Cell<f32>,
    /// 左栏收起的手动覆盖：None 跟随窗宽自动收起（窄窗图标轨），
    /// Some(true/false) 是用户点过切换按钮后的选择，本次会话内记住，
    /// 不落盘（设置文件不跟着变）。
    pub(crate) sidebar_collapsed: Option<bool>,
    /// 标题栏标志的悬停/按住态（只驱动底色淡入与按压回弹，不改布局）。
    pub(crate) titlebar_logo_hovered: bool,
    pub(crate) titlebar_logo_pressed: bool,
    /// 测试里最近一次要打开的外部地址。生产构建不记这一项，直接拉起浏览器。
    #[cfg(test)]
    pub(crate) last_opened_url: Option<String>,
    /// 测试里最近一次请求在文件管理器中定位的路径。生产构建直接调系统打开。
    #[cfg(test)]
    pub(crate) last_revealed_path: Option<PathBuf>,
    pub(crate) setup: Option<crate::ui::setup::SetupState>,
    pub(crate) picking: bool,
    #[cfg(test)]
    transcript_picker_target: Option<String>,
    #[cfg(test)]
    subtitle_picker_name: Option<String>,
    pub(crate) notice: Option<Notice>,

    queue: QueueState,
    runner: RunnerState,
    settings: SettingsState,
    hotwords: HotwordState,
    downloads: DownloadState,
    stats: StatsState,
    history: Entity<HistoryView>,
    history_sub: Option<Subscription>,

    pub(crate) hotword_rename: Option<(String, Entity<gpui_kit::component::input::InputState>)>,
    rename_sub: Option<Subscription>,
    pub(crate) hotword_new_word: Option<Entity<gpui_kit::component::input::InputState>>,
    word_sub: Option<Subscription>,
    /// 热词组分名行的焦点句柄表（按组 id）。
    /// 不能用 window.use_keyed_state 在事件回调里取：它只能在渲染阶段调用。
    hotword_group_focus: std::cell::RefCell<std::collections::HashMap<String, FocusHandle>>,
    pub(crate) transcript_char_rule: transcript::TranscriptLengthRule,
    pub(crate) transcript_word_rule: transcript::TranscriptLengthRule,
    pub(crate) transcript_editor: Option<transcript::TranscriptEditorState>,
    transcript_editor_preserve_undo: bool,
    pub(crate) external_drag_over: bool,
    pub(crate) lang_picker: Option<(String, bool)>,

    pub(crate) engine_menu: Option<String>,

    /// 跟着光标走的评分明细浮层。
    pub(crate) score_tip: ScoreTipState,
    /// 模型页各源卡的实时窗口矩形（量测于卡片 prepaint），供评分浮层在源卡内避让。
    pub(crate) score_tip_card_rects: crate::ui::score_tip::CardRectMap,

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
        use crate::ui::btn;
        use gpui_kit::component::button::ButtonVariant;
        use gpui_kit::component::dialog::{DialogEntrance, DialogFooter};
        use gpui_kit::prelude::FluentBuilder as _;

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
            // 右对齐页脚的阅读顺序：安静的取消、危险的放弃、主提交。
            // 与两按钮 `.confirm()` 一样，取消只关对话框，不走放弃也不走提交。
            let stay = btn::ghost("confirm-cancel").label(cancel.clone());
            let commit = btn::primary("confirm-commit")
                .label(primary.clone())
                .when(primary_danger, |b| b.danger());
            let discard = btn::secondary("confirm-discard")
                .label(secondary_label)
                .when(secondary_danger, |b| b.danger());
            alert.close_button(true).footer(
                DialogFooter::new()
                    .child(stay.on_click(|_, window, cx| {
                        window.close_dialog(cx);
                    }))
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
        let (user_presets, preset_error) =
            oneasr_core::subtitle::presets::UserStylePresetStore::load();
        if let Some(err) = preset_error {
            eprintln!("subtitle_presets.json: {err}");
        }
        let mut subtitle_style = subtitle_style::SubtitleStyleState::default();
        subtitle_style.user_presets = user_presets;
        subtitle_style.prefs = oneasr_core::subtitle::ui_prefs::PresetUiPrefs::load();
        let (fonts_dir, loaded_fonts) = subtitle_style::load_subtitle_fonts_into_text_system(
            subtitle_style::font_app_root().as_deref(),
            &oneasr_core::data_dir(),
            cx.text_system().as_ref(),
        );
        subtitle_style.fonts_dir = fonts_dir;
        subtitle_style.loaded_fonts = loaded_fonts;
        subtitle_style.system_fonts = cx.text_system().all_font_names();
        let startup_notice = settings_notice.or(hotword_notice);
        let (tx, rx) = mpsc::channel();

        let in_setup = setup::first_setup(settings.current().welcome_done, !initial.is_empty());
        let mut queue = QueueState::default();
        let restore_fx = queue.restore(settings.current());

        let history = cx.new(HistoryView::new);
        let mut app = Self {
            focus: cx.focus_handle(),
            sidebar_focus: cx.focus_handle(),
            titlebar_logo_focus: cx.focus_handle(),
            queue_focus: cx.focus_handle(),
            queue_scroll: VirtualListScrollHandle::new(),
            match_borders: Default::default(),
            match_focus: cx.focus_handle(),
            match_scroll: VirtualListScrollHandle::new(),
            subtitle_focus: cx.focus_handle(),
            settings_scroll: ScrollHandle::new(),
            settings_style_edit_focus: cx.focus_handle(),
            models_scroll: ScrollHandle::new(),
            stats_scroll: ScrollHandle::new(),
            subtitle_scroll: VirtualListScrollHandle::new(),
            subtitle: None,
            subtitle_style,
            default_style_modal_open: false,
            default_style_draft: None,
            subtitle_edit: None,
            subtitle_edit_subs: Vec::new(),
            subtitle_edit_dirty: false,
            subtitle_pending_open: None,
            subtitle_find: None,
            subtitle_offset_open: false,
            subtitle_offset_input: None,
            subtitle_offset_subs: Vec::new(),
            subtitle_quality_open: false,
            shortcut_sheet_open: false,
            shortcut_sheet_draft: None,
            shortcut_sheet_tab: crate::ui::shortcuts::ShortcutSheetTab::All,
            shortcut_sheet_key_filter: None,
            shortcut_sheet_hover: None,
            shortcut_sheet_search_query: String::new(),
            shortcut_sheet_search_input: None,
            shortcut_sheet_search_sub: None,
            shortcut_sheet_scroll: ScrollHandle::new(),
            keybinding_recording: None,
            keybinding_feedback: None,
            subtitle_local_job: None,
            subtitle_local_preview: None,
            subtitle_local_gen: 0,
            screen: crate::ui::Screen::Queue,
            screen_entrance: ScreenEntrance::default(),
            #[cfg(test)]
            last_screen_shell_opacity: 1.0,
            #[cfg(test)]
            last_sidebar_label_opacity: std::cell::Cell::new(1.0),
            sidebar_collapsed: None,
            titlebar_logo_hovered: false,
            titlebar_logo_pressed: false,
            #[cfg(test)]
            last_opened_url: None,
            #[cfg(test)]
            last_revealed_path: None,
            setup: in_setup
                .then(|| crate::ui::setup::SetupState::from_settings(settings.current())),
            picking: false,
            #[cfg(test)]
            transcript_picker_target: None,
            #[cfg(test)]
            subtitle_picker_name: None,
            notice: startup_notice,
            queue,
            runner: RunnerState::default(),
            settings,
            hotwords,
            downloads: DownloadState::default(),
            stats: StatsState::load(),
            history,
            history_sub: None,
            hotword_rename: None,
            rename_sub: None,
            hotword_new_word: None,
            word_sub: None,
            hotword_group_focus: Default::default(),
            transcript_char_rule: Default::default(),
            transcript_word_rule: Default::default(),
            transcript_editor: None,
            transcript_editor_preserve_undo: false,
            external_drag_over: false,
            lang_picker: None,
            engine_menu: None,
            score_tip: ScoreTipState::default(),
            score_tip_card_rects: Default::default(),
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
            crate::ui::menu::close_all(cx);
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
            crate::ui::menu::close_all(cx);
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
            self.leave_preview_page();
            self.screen = crate::ui::Screen::Queue;
        }
        if effects.jump_to_transcript {
            self.leave_preview_page();
            self.screen = crate::ui::Screen::Transcript;
        }
        if let Some((ix, strategy)) = effects.scroll_queue_to {
            self.queue_scroll.scroll_to_item(ix, strategy);
        }
        if let Some(ix) = effects.scroll_match_to {
            self.match_scroll.scroll_to_item(ix, ScrollStrategy::Center);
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
                limit,
            } => {
                let tx = self.tx.clone();
                cx.background_executor()
                    .spawn(async move {
                        let text = transcript::broken_text(&input, &lang, limit);
                        let _ = tx.send(Msg::TranscriptBroken { id, input, text });
                    })
                    .detach();
            }
            AppCommand::PickFiles { include_scripts } => {
                let tx = self.tx.clone();
                let mut exts = oneasr_core::media::supported_exts();
                let (title, filter) = if include_scripts {
                    exts.extend_from_slice(oneasr_core::transcript::TRANSCRIPT_EXTS);
                    (L::ADD_FILE_TITLE, L::ADD_FILE_FILTER)
                } else {
                    (L::QUEUE_ADD_MEDIA, L::ADD_MEDIA_FILTER)
                };
                let title = crate::i18n::t(title);
                let filter = crate::i18n::t(filter);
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
            // 测试只记录请求对象，避免原生对话框阻塞无人值守的测试；
            // 同时按「取消选择」投递消息，让处理分支在测试里同样被走到。
            #[cfg(test)]
            AppCommand::PickTranscript { id } => {
                self.transcript_picker_target = Some(id.clone());
                let _ = self.tx.send(Msg::TranscriptPicked { id, path: None });
            }
            #[cfg(not(test))]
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
            #[cfg(test)]
            AppCommand::PickSubtitleOpen => {
                let _ = self.tx.send(Msg::SubtitlePicked(None));
            }
            #[cfg(not(test))]
            AppCommand::PickSubtitleOpen => {
                let tx = self.tx.clone();
                cx.background_executor()
                    .spawn(async move {
                        let path = rfd::FileDialog::new()
                            .set_title(crate::i18n::t(L::SE_IMPORT_SUBTITLES))
                            .add_filter("Subtitles", &["srt", "vtt", "ass", "lrc"])
                            .pick_file();
                        let _ = tx.send(Msg::SubtitlePicked(path));
                    })
                    .detach();
            }
            #[cfg(test)]
            AppCommand::PickSubtitleSaveAs { name } => {
                self.subtitle_picker_name = Some(name.clone());
                let _ = self.tx.send(Msg::SubtitleSavePicked(None));
            }
            #[cfg(not(test))]
            AppCommand::PickSubtitleSaveAs { name } => {
                let tx = self.tx.clone();
                cx.background_executor()
                    .spawn(async move {
                        // 默认名是 .ass（样式未存时）就先选 ASS 过滤器，
                        // 让对话框一打开就对着 ASS，别让用户顺手存成 SRT 丢样式。
                        let mut dialog = rfd::FileDialog::new()
                            .set_title(crate::i18n::t(L::SE_SAVE_AS))
                            .set_file_name(name.clone());
                        dialog = if name.to_ascii_lowercase().ends_with(".ass") {
                            dialog
                                .add_filter("ASS", &["ass"])
                                .add_filter("SRT", &["srt"])
                                .add_filter("VTT", &["vtt"])
                                .add_filter("LRC", &["lrc"])
                        } else {
                            dialog
                                .add_filter("SRT", &["srt"])
                                .add_filter("VTT", &["vtt"])
                                .add_filter("ASS", &["ass"])
                                .add_filter("LRC", &["lrc"])
                        };
                        let path = dialog.save_file();
                        let _ = tx.send(Msg::SubtitleSavePicked(path));
                    })
                    .detach();
            }
            #[cfg(test)]
            AppCommand::PickSubtitleExport {
                name,
                format,
                selected_only,
            } => {
                self.subtitle_picker_name = Some(name);
                let _ = self.tx.send(Msg::SubtitleExportPicked {
                    path: None,
                    format,
                    selected_only,
                });
            }
            #[cfg(not(test))]
            AppCommand::PickSubtitleExport {
                name,
                format,
                selected_only,
            } => {
                let tx = self.tx.clone();
                cx.background_executor()
                    .spawn(async move {
                        let title = if selected_only {
                            match format {
                                oneasr_core::subtitle::finished::FinishedFormat::Srt => {
                                    crate::i18n::t(L::SE_EXPORT_SELECTED_SRT)
                                }
                                oneasr_core::subtitle::finished::FinishedFormat::Vtt => {
                                    crate::i18n::t(L::SE_EXPORT_SELECTED_VTT)
                                }
                                oneasr_core::subtitle::finished::FinishedFormat::Ass => {
                                    crate::i18n::t(L::SE_EXPORT_SELECTED_ASS)
                                }
                                oneasr_core::subtitle::finished::FinishedFormat::Lrc => {
                                    crate::i18n::t(L::SE_EXPORT_SELECTED_LRC)
                                }
                            }
                        } else {
                            match format {
                                oneasr_core::subtitle::finished::FinishedFormat::Srt => {
                                    crate::i18n::t(L::SE_EXPORT_SRT)
                                }
                                oneasr_core::subtitle::finished::FinishedFormat::Vtt => {
                                    crate::i18n::t(L::SE_EXPORT_VTT)
                                }
                                oneasr_core::subtitle::finished::FinishedFormat::Ass => {
                                    crate::i18n::t(L::SE_EXPORT_ASS)
                                }
                                oneasr_core::subtitle::finished::FinishedFormat::Lrc => {
                                    crate::i18n::t(L::SE_EXPORT_LRC)
                                }
                            }
                        };
                        let path = rfd::FileDialog::new()
                            .set_title(title)
                            .set_file_name(name)
                            .add_filter(format.extension(), &[format.extension()])
                            .save_file();
                        let _ = tx.send(Msg::SubtitleExportPicked {
                            path,
                            format,
                            selected_only,
                        });
                    })
                    .detach();
            }
            AppCommand::PickLinkVideo => {
                let tx = self.tx.clone();
                cx.background_executor()
                    .spawn(async move {
                        let path = rfd::FileDialog::new()
                            .set_title(crate::i18n::t(L::SE_VIDEO_PICK))
                            .add_filter(
                                crate::i18n::t(L::SE_VIDEO_PICK),
                                &[
                                    oneasr_core::media::VIDEO_EXTS,
                                    oneasr_core::media::AUDIO_EXTS,
                                ]
                                .concat(),
                            )
                            .pick_file();
                        let _ = tx.send(Msg::StyleVideoPicked(path));
                    })
                    .detach();
            }
            AppCommand::PickBurnOutput { name } => {
                let tx = self.tx.clone();
                cx.background_executor()
                    .spawn(async move {
                        let path = rfd::FileDialog::new()
                            .set_title(crate::i18n::t(L::SE_BURN))
                            .set_file_name(name)
                            .add_filter("MP4", &["mp4"])
                            .save_file();
                        let _ = tx.send(Msg::StyleBurnPicked(path));
                    })
                    .detach();
            }
            AppCommand::PickStyledAssExport { name } => {
                let tx = self.tx.clone();
                cx.background_executor()
                    .spawn(async move {
                        let path = rfd::FileDialog::new()
                            .set_title(crate::i18n::t(L::SE_EXPORT_STYLED))
                            .set_file_name(name)
                            .add_filter("ASS", &["ass"])
                            .save_file();
                        let _ = tx.send(Msg::StyleAssExportPicked(path));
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
                // 界面测试不能拉起系统浏览器。地址记在应用上，断言读它。
                #[cfg(test)]
                {
                    self.last_opened_url = Some(url);
                }
                #[cfg(not(test))]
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
                // 测试里只记目标路径，不拉起系统文件管理器（同 OpenUrl 的处理）。
                #[cfg(test)]
                {
                    self.last_revealed_path = Some(path.clone());
                }
                if !cfg!(test)
                    && let Err(err) = crate::shell::open_containing_folder(&path)
                {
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
                    // 文件选择回调在脏文档时把打开请求暂存了（apply 无窗口
                    // 上下文），现在经窗口句柄回头走 request_open_subtitle
                    // 的放弃确认，与托盘退出确认同一条路。
                    let pending = this.update(cx, |this, _cx| this.subtitle_pending_open.is_some());
                    if matches!(pending, Ok(true))
                        && let Some(handle) = crate::tray::window_handle()
                    {
                        let app = this.clone();
                        let _ = handle.update(cx, move |_root, window, cx| {
                            let _ = app.update(cx, |app, cx| {
                                app.present_pending_subtitle_open(window, cx);
                            });
                        });
                    }
                }
                // 样式控件滞后刷新：撤销/重做/载入时 sync_style_from_doc 无
                // Window 只标 stale；检查器开着时在此借窗口句柄把值刷到控件
                // 实体（约 100ms 内，滑块拇指不再长时间对着旧值）。
                let stale_style = this.update(cx, |this, _cx| {
                    this.subtitle_style.inspector_open && this.subtitle_style.style_controls_stale
                });
                if matches!(stale_style, Ok(true))
                    && let Some(handle) = crate::tray::window_handle()
                {
                    let app = this.clone();
                    let _ = handle.update(cx, move |_root, window, cx| {
                        let _ = app.update(cx, |app, cx| {
                            app.flush_stale_style_controls(window, cx);
                        });
                    });
                }
                let pending_font_reload = this
                    .update(cx, |this, _cx| this.subtitle_style.pending_font_reload)
                    .unwrap_or(false);
                if pending_font_reload && let Some(handle) = crate::tray::window_handle() {
                    let app = this.clone();
                    let _ = handle.update(cx, move |_root, window, cx| {
                        let _ = app.update(cx, |app, cx| {
                            app.flush_pending_font_reload(window, cx);
                        });
                    });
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
            Msg::FontDownloadProgress {
                id,
                downloaded,
                total,
            } => {
                self.on_font_download_progress(id, downloaded, total, cx);
            }
            Msg::FontDownloadDone { id, outcome } => {
                self.on_font_download_done(id, outcome, cx);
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
            Msg::SubtitlePicked(path) => {
                self.subtitle_picked(path, cx);
            }
            Msg::SubtitleSavePicked(path) => {
                self.subtitle_save_as_picked(path, cx);
            }
            Msg::SubtitleExportPicked {
                path,
                format,
                selected_only,
            } => {
                self.subtitle_export_picked(path, format, selected_only, cx);
            }
            Msg::SubtitleLocalDone {
                job_id,
                kind,
                doc_id,
                range,
                original,
                result,
            } => {
                self.on_subtitle_local_done(job_id, kind, doc_id, range, original, result, cx);
            }
            Msg::StyleVideoPicked(path) => {
                // 先清真正在跑的播放循环再换视频（link_video_picked 里也会兜）。
                self.link_video_picked(path, cx);
            }
            Msg::StyleBurnPicked(path) => {
                self.burn_output_picked(path, cx);
            }
            Msg::StyleAssExportPicked(path) => {
                self.styled_ass_export_picked(path, cx);
            }
            Msg::StyleFrame { frame_gen, frame } => {
                self.on_style_frame(frame_gen, frame, cx);
            }
            Msg::StyleVideoReady {
                path,
                info,
                ffmpeg,
                caps,
            } => {
                if self
                    .subtitle_style
                    .video
                    .as_ref()
                    .is_some_and(|v| v.path == path)
                {
                    self.style_video_ready(info, ffmpeg, caps, cx);
                }
            }
            Msg::StyleBurnProgress { job_id, progress } => {
                self.on_burn_progress(job_id, progress, cx);
            }
            Msg::StyleBurnDone {
                job_id,
                output,
                result,
            } => {
                self.on_burn_done(job_id, output, result, cx);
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
                if fx.notice.is_some() && self.match_selected_id() == Some(&id) {
                    self.transcript_editor_preserve_undo = true;
                }
                self.apply_effects(fx, cx);
            }
            Msg::Duration { id, secs } => {
                self.queue.set_duration(&id, secs);
                cx.notify();
            }
        }
    }

    /// 左栏收起/展开切换：按当前实际收起状态取反，记为手动覆盖。
    pub(crate) fn toggle_sidebar(&mut self, collapsed: bool, cx: &mut Context<Self>) {
        self.sidebar_collapsed = Some(!collapsed);
        cx.notify();
    }

    pub(crate) fn go_screen(
        &mut self,
        screen: crate::ui::Screen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // 早退之前计数：已经在这一页时第二次触发也要能被测试看见。
        note_activation();
        // 切页先把挂在根上的浮层/悬停读数收掉，不跟着跑到其他页。
        self.dismiss_history_export(cx);
        self.score_tip_close(cx);
        self.stats.clear_hover();
        if self.screen == screen {
            return;
        }
        if self.screen == crate::ui::Screen::SubtitleEdit {
            self.exit_preview_fullscreen(window, cx);
            self.stop_preview();
        }
        // 仅丢弃上一页的即时操作提示，下载进度、未保存警告和错误独立保留。
        if matches!(
            self.notice.as_ref().and_then(|n| n.channel),
            Some("queue-media-only" | "queue-import" | "subtitle-delete")
        ) {
            self.notice = None;
        }
        self.screen = screen;
        self.keybinding_recording = None;
        self.keybinding_feedback = None;
        if screen == crate::ui::Screen::Queue {
            self.queue_focus.focus(window, cx);
        }
        if screen == crate::ui::Screen::Transcript {
            self.match_focus.focus(window, cx);
        }
        if screen == crate::ui::Screen::SubtitleEdit {
            self.subtitle_focus.focus(window, cx);
        }
        match screen {
            crate::ui::Screen::Hotwords => {
                self.hotwords.ensure_selected_group();
                self.ensure_hotword_input(window, cx);
            }
            // 搜索框只建输入，不拿焦点。列表句柄必须排在它后面，
            // 进历史页就能用方向键，不必先点一行。
            crate::ui::Screen::History => {
                self.ensure_history_search(window, cx);
                let focus = self.history.read(cx).focus().clone();
                focus.focus(window, cx);
            }
            _ => {}
        }
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn go_to_queue(&mut self, cx: &mut Context<Self>) {
        self.leave_preview_page();
        self.screen = crate::ui::Screen::Queue;
        cx.notify();
    }

    pub(crate) fn dismiss_overlays(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.close_default_style_modal(window, cx) {
            return;
        }
        self.score_tip_close(cx);
        if self.close_shortcut_sheet(cx) {
            return;
        }
        if self.screen == crate::ui::Screen::Transcript && self.is_transcript_search_open() {
            self.close_transcript_search(window, cx);
            return;
        }
        if self.preview_fullscreen() {
            self.exit_preview_fullscreen(window, cx);
            return;
        }
        if self.subtitle_style.renaming_preset_id.is_some() {
            self.cancel_rename_user_preset(cx);
            self.subtitle_focus.focus(window, cx);
            return;
        }
        let mut changed = self.history.update(cx, |view, cx| view.dismiss_export(cx));
        if self.hotword_rename.is_some() {
            // 与行内 Esc 同一口径：Esc 取消重命名，不提交。
            self.cancel_rename_hotword_group(window, cx);
            changed = true;
        }
        if self.subtitle_edit.is_some() {
            // 与行内 Esc 同一口径：取消活动编辑并回焦列表。
            self.cancel_subtitle_edit(cx);
            self.subtitle_focus.focus(window, cx);
            changed = true;
        }
        if !changed
            && self.screen == crate::ui::Screen::History
            && self.history.read(cx).search_is_focused(window, cx)
        {
            // 搜索框上的 Esc：先清查询，没查询就把焦点还给列表；
            // 绝不能跳到清勾选。
            self.history
                .update(cx, |view, cx| view.on_search_escape(window, cx));
            return;
        }
        if !changed && self.screen == crate::ui::Screen::History {
            changed = self.history.update(cx, |view, cx| view.clear_checked(cx));
        }
        if !changed && self.collapse_multi_selection_on_current_page() {
            changed = true;
        }
        if changed {
            cx.notify();
        }
    }

    fn unsaved_parts(&self, lang: oneasr_core::i18n::UiLang) -> Vec<String> {
        let mut parts = Vec::new();
        if self.settings.is_dirty() {
            parts.push(L::NAV_SETTINGS.get(lang).to_owned());
        }
        if self.hotwords.is_dirty() {
            parts.push(L::NAV_HOTWORDS.get(lang).to_owned());
        }
        for name in self.queue.dirty_script_names() {
            parts.push(crate::i18n::dirty_script_object_in(lang, &name));
        }
        if self.subtitle_dirty()
            && let Some(state) = self.subtitle.as_ref()
        {
            parts.push(crate::i18n::se_dirty_object_in(lang, &state.title));
        }
        parts
    }

    /// 只有当前字幕文档脏（设置/热词/文稿都没脏）：此时底栏「去处理」无处可去。
    pub(crate) fn only_current_subtitle_dirty(&self) -> bool {
        self.subtitle_dirty()
            && !self.settings.is_dirty()
            && !self.hotwords.is_dirty()
            && !self.queue.has_dirty_script()
    }

    pub(crate) fn has_unsaved(&self) -> bool {
        self.settings.is_dirty()
            || self.hotwords.is_dirty()
            || self.queue.has_dirty_script()
            || self.subtitle_dirty()
    }

    pub(crate) fn dirty_hint_text(&self, lang: oneasr_core::i18n::UiLang) -> Option<String> {
        let parts = self.unsaved_parts(lang);
        if parts.is_empty() {
            return None;
        }
        let owned_here = match self.screen {
            crate::ui::Screen::Settings => self.settings.is_dirty(),
            crate::ui::Screen::Hotwords => self.hotwords.is_dirty(),
            crate::ui::Screen::Transcript => self
                .queue
                .match_selected_task()
                .and_then(|t| t.script())
                .is_some_and(|s| s.dirty()),
            crate::ui::Screen::SubtitleEdit => self.subtitle_dirty(),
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
        if self.subtitle_dirty()
            && let Some(state) = self.subtitle.as_ref()
        {
            return Some(crate::i18n::se_dirty_status_in(lang, &state.title));
        }
        self.queue
            .dirty_script_names()
            .first()
            .map(|name| crate::i18n::dirty_script_status_in(lang, name))
    }

    pub(crate) fn ui_lang(&self) -> oneasr_core::i18n::UiLang {
        self.settings.current().resolved_ui_language()
    }

    pub(crate) fn go_dirty_target(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.is_dirty() && self.screen != crate::ui::Screen::Settings {
            self.go_screen(crate::ui::Screen::Settings, window, cx);
        } else if self.hotwords.is_dirty() && self.screen != crate::ui::Screen::Hotwords {
            self.go_screen(crate::ui::Screen::Hotwords, window, cx);
        } else if self.subtitle_dirty() && self.screen != crate::ui::Screen::SubtitleEdit {
            self.go_screen(crate::ui::Screen::SubtitleEdit, window, cx);
        } else if let Some((id, _)) = self.queue.first_dirty_script()
            && (self.screen != crate::ui::Screen::Transcript
                || self.queue.match_selected_id() != Some(id))
        {
            let id = id.to_owned();
            self.queue.set_match_selected(Some(id));
            self.go_screen(crate::ui::Screen::Transcript, window, cx);
        } else if self.settings.is_dirty() {
            self.go_screen(crate::ui::Screen::Settings, window, cx);
        } else if self.hotwords.is_dirty() {
            self.go_screen(crate::ui::Screen::Hotwords, window, cx);
        } else if self.subtitle_dirty() {
            self.go_screen(crate::ui::Screen::SubtitleEdit, window, cx);
        } else if let Some((id, _)) = self.queue.first_dirty_script() {
            let id = id.to_owned();
            self.queue.set_match_selected(Some(id));
            self.go_screen(crate::ui::Screen::Transcript, window, cx);
        }
    }

    pub(crate) fn save_all_dirty(&mut self, cx: &mut Context<Self>) -> Result<usize, String> {
        self.save_all_dirty_inner(cx, false)
    }

    /// route_subtitle_save_as=true（Ctrl+S）时，满足 subtitle_save_as_needed
    /// 的字幕脏文档（无回写来源，或已关联 SRT 但样式未存）不报错误，而在
    /// 其它部分存好后走另存为（样式未存时默认名给 ASS）；退出路径传 false，
    /// 保持「存不下就别退」不误丢。
    fn save_all_dirty_inner(
        &mut self,
        cx: &mut Context<Self>,
        route_subtitle_save_as: bool,
    ) -> Result<usize, String> {
        self.sync_from_transcript_editor(cx);
        // 正在行内重命名词组时先提交，否则新名字既不在 store 里也不脏，
        // 保存会静默丢掉刚敲的名字。
        self.commit_rename_hotword_group_no_focus(cx);
        let mut saved = 0usize;
        let mut subtitle_save_as = false;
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
        if self.subtitle_edit.is_some() {
            self.commit_subtitle_edit(cx);
        }
        if self.subtitle_edit.is_some() {
            // 编辑行还没提交成功（时间格式不对）时不谎称已保存。
            errors.push(crate::i18n::t(L::SE_BAD_TIME).to_owned());
        } else if self.subtitle_dirty() {
            match self.save_subtitle_now() {
                Ok(()) => saved += 1,
                Err(_err) if route_subtitle_save_as && self.subtitle_save_as_needed() => {
                    subtitle_save_as = true;
                }
                Err(err) => errors.push(format!("{}：{err}", crate::i18n::t(L::NAV_SUBTITLE_EDIT))),
            }
        }
        if sync_worker {
            self.runner.sync_settings(self.settings.current());
        }
        if subtitle_save_as && errors.is_empty() {
            self.pick_subtitle_save_as(cx);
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

    #[cfg(test)]
    pub(crate) fn save_shortcut(&mut self, cx: &mut Context<Self>) {
        self.save_shortcut_inner(None, cx);
    }

    pub(crate) fn save_shortcut_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_shortcut_inner(Some(window), cx);
    }

    fn save_shortcut_inner(&mut self, window: Option<&mut Window>, cx: &mut Context<Self>) {
        // 默认样式弹窗在最上层时，Ctrl+S 不提交后台设置草稿或后台脏字幕，也不碰行内未提交编辑。
        if self.default_style_modal_open {
            self.hint_default_style_ctrl_s(cx);
            return;
        }
        // 同步刷新未回车输入的 dirty 标记（Change 事件正常已维护，
        // 这里兜底任何未发事件的输入变化），再走统一保存。
        self.refresh_subtitle_edit_dirty(cx);
        self.sync_from_transcript_editor(cx);
        // Ctrl+S 也要把正在行内改名的词组名落进 store 并标脏。
        self.commit_rename_hotword_group_in(window, cx);
        if !self.has_unsaved() {
            return;
        }
        // Ctrl+S：无回写来源的字幕走另存为（退出路径不走，见 save_all_dirty）。
        if let Err(err) = self.save_all_dirty_inner(cx, true) {
            self.notice = Some(Notice::error(err));
            cx.notify();
        }
    }

    pub(crate) fn close_guard(&self) -> Option<Confirm> {
        let lang = self.ui_lang();
        let parts = self.unsaved_parts(lang);
        let running = self.runner.in_flight()
            || self.queue.has_running_or_queued()
            || self.subtitle_style.burn.is_some();
        if parts.is_empty() && !running {
            return None;
        }
        let unsaved = !parts.is_empty();
        let title = if unsaved {
            L::QUIT_UNSAVED_TITLE.get(lang)
        } else {
            L::QUIT_RUNNING_TITLE.get(lang)
        };
        Some(Confirm {
            kind: ConfirmKind::Quit { running },
            title: title.to_owned(),
            body: crate::i18n::quit_body_in(lang, &parts, running),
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
                let running_now = self.runner.in_flight()
                    || self.queue.has_running_or_queued()
                    || self.subtitle_style.burn.is_some();
                if self.has_unsaved() {
                    match self.save_all_dirty(cx) {
                        Ok(_) => {
                            if running_now {
                                self.runner.halt_run(&mut self.queue);
                                self.queue.save_index();
                                self.cancel_burn(cx);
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
                        self.cancel_burn(cx);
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
            ConfirmKind::ResetModelDir { id } => self.reset_model_dir(id, cx),
            ConfirmKind::DeleteUserPreset { id } => self.delete_user_style_preset(&id, cx),
            ConfirmKind::ClearTaskLog => self.clear_task_log(cx),
            ConfirmKind::DeleteHistory => self.delete_history_now(cx),
            ConfirmKind::DiscardSubtitle { open } => {
                // 确认后真正开始加载时才切到字幕页（取消则留在原页、预览不动）。
                self.go_screen(crate::ui::Screen::SubtitleEdit, window, cx);
                self.load_subtitle(open, cx);
            }
            ConfirmKind::CloseSubtitle => self.close_subtitle_now(window, cx),
            ConfirmKind::RegenerateSubtitle => self.do_regenerate_subtitle(cx),
            ConfirmKind::ReplaceTranscript { task, path } => match path {
                Some(path) => self.attach_transcript(&task, path, cx),
                None => self.pick_transcript(&task, cx),
            },
        }
    }

    fn quit_discard(&mut self, handle: AnyWindowHandle, cx: &mut Context<Self>) {
        self.runner.halt_run(&mut self.queue);
        self.queue.save_index();
        self.cancel_burn(cx);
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
    // 语言隔离随数据根一起就位：任何用例随后改界面语言都只落在自己的线程里。
    oneasr_core::i18n::enable_scoped_ui_lang();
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

    #[test]
    fn open_folder_action_keeps_exact_typed_path_and_small_notice() {
        assert!(
            std::mem::size_of::<Notice>() < 128,
            "Notice 不能涨到触发 result_large_err 的尺寸"
        );
        let path = std::path::PathBuf::from("folder").join("actual output.mp4");
        let notice = Notice::ok_open_folder("done", path.clone());
        assert_eq!(notice.open_folder_path(), Some(path));
        // 失败/普通通知即使带 detail 详情也不出打开目录动作。
        let failed = Notice::error("boom").with_detail("/some/path.mp4");
        assert_eq!(failed.open_folder_path(), None);
    }

    #[test]
    fn screen_entrance_plays_first_visit_only_and_survives_same_frame_rerender() {
        use super::ScreenEntrance;
        use crate::ui::Screen;
        use std::time::{Duration, Instant};

        let mut memo = ScreenEntrance::default();
        let t0 = Instant::now();
        let span = Duration::from_millis(120);
        assert!(memo.should_animate(Screen::Models, t0, span, false));
        assert!(memo.should_animate(Screen::Models, t0 + Duration::from_millis(30), span, false));
        assert!(memo.should_animate(Screen::Models, t0 + Duration::from_millis(110), span, false));
        assert!(!memo.should_animate(Screen::Models, t0 + Duration::from_millis(120), span, false));
        assert!(!memo.should_animate(Screen::Models, t0 + Duration::from_secs(5), span, false));
        assert!(memo.should_animate(Screen::History, t0, span, false));
        assert!(!memo.should_animate(Screen::Models, t0 + Duration::from_millis(10), span, false));
        assert!(!memo.should_animate(Screen::Stats, t0, span, false));
        assert!(!memo.should_animate(Screen::Queue, t0, span, true));
        assert!(!memo.should_animate(Screen::Queue, t0, span, false));
    }

    #[cfg(unix)]
    #[test]
    fn open_folder_action_preserves_non_utf8_path_bytes() {
        use std::os::unix::ffi::OsStrExt as _;
        let raw = std::ffi::OsStr::from_bytes(b"out-\xff\xfe.mp4");
        let path = std::path::PathBuf::from("/tmp").join(raw);
        let notice = Notice::ok_open_folder("done", path.clone());
        assert_eq!(notice.open_folder_path(), Some(path));
    }
}

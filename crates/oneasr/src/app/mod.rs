//! 应用状态：队列、设置、当前屏幕。
//!
//! 这一层只有**数据与动作**，不认识任何视觉（颜色/间距/组件都在 `ui/`）。
//! 所有跨线程回来的结果都走一条 [`Msg`] 通道，由 [`OneAsrApp::start_pump`] 每 100ms
//! 排空一次——同一条通道后面接 ASR worker 的进度消息。

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use gpui_kit::*;
use oneasr_core::settings::Settings;

use crate::app::task::{Task, TaskStatus, accept_input_path};
use crate::i18n::L;

pub mod runner;
pub mod task;

/// 状态栏一条消息的性质。颜色与图标都由它决定，界面层不再自己猜。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NoticeKind {
    /// 普通事实（加入了几个任务、已取消）。
    Info,
    /// 成功（转写完成、设置已保存）。
    Ok,
    /// 需要人处理但不阻断（模型未就绪、可以重试）。
    Warn,
    /// 失败（任务报错、进程异常退出）。
    Error,
}

#[derive(Debug, Clone)]
pub(crate) struct Notice {
    pub(crate) kind: NoticeKind,
    pub(crate) text: String,
    /// 一次性提示（Info / Ok）3 秒后自动消失；Warn / Error 要等人处理，常驻。
    pub(crate) at: Instant,
}

impl Notice {
    pub(crate) fn info(text: impl Into<String>) -> Self {
        Self {
            kind: NoticeKind::Info,
            text: text.into(),
            at: Instant::now(),
        }
    }
    pub(crate) fn ok(text: impl Into<String>) -> Self {
        Self {
            kind: NoticeKind::Ok,
            text: text.into(),
            at: Instant::now(),
        }
    }
    pub(crate) fn warn(text: impl Into<String>) -> Self {
        Self {
            kind: NoticeKind::Warn,
            text: text.into(),
            at: Instant::now(),
        }
    }
    pub(crate) fn error(text: impl Into<String>) -> Self {
        Self {
            kind: NoticeKind::Error,
            text: text.into(),
            at: Instant::now(),
        }
    }

    /// 会不会自己消失（规范：一次性提示 3 秒，警告与错误不自动消失）。
    fn transient(self_kind: NoticeKind) -> bool {
        matches!(self_kind, NoticeKind::Info | NoticeKind::Ok)
    }
}

/// 清空 / 删行之后还能反悔多久。队列是用户的劳动成果，误点一次不该清零。
pub(crate) const UNDO_WINDOW: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UndoKind {
    Clear,
    Remove,
    /// 移除文稿也是破坏性操作：整份队列（含文稿暂存）一起快照，撤销能原样还原。
    Script,
}

/// 一次破坏性操作之前的整份队列快照。
///
/// 存整份而不是只存被删的那一行：撤销要连**顺序**和**选中行**一起还原，
/// 只记一行就得在界面层再写一份插入规则，两份规则迟早对不上。
pub(crate) struct UndoState {
    tasks: Vec<Task>,
    selected: Option<String>,
    /// 这次拿掉了多少行（状态栏写事实，不写"操作已完成"这种空话）。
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

/// 破坏性操作前的快照（纯函数，单测直接走这条路径）。
///
/// 返回「剩下的行 / 新的选中 / 撤销快照」。`remove = None` 是清空。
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
            tasks,
            selected,
            removed,
            kind,
            at: now,
        },
    )
}

/// 后台线程回到 UI 的消息。
pub enum Msg {
    /// 用户选完文件（对话框在后台线程里跑）。
    Picked(Vec<PathBuf>),
    /// 模型下载进度（百分比 0..=100 + 说明）。
    DownloadProgress { percent: u32, message: String },
    /// 模型下载结束（成功与否）。
    DownloadDone { ok: bool, message: String },
    /// 导入的词表文本（追加到某个组）。
    HotwordsImported { id: String, text: String },
    /// 设置屏里选好的目录（哪个用途 + 路径）。
    DirPicked {
        target: DirTarget,
        path: Option<PathBuf>,
    },
    /// 某一行选好的文稿文件。
    TranscriptPicked { id: String, path: Option<PathBuf> },
    /// 时长探针回来了。
    Duration { id: String, secs: Option<f64> },
    /// 智能断句在后台线程跑完，回来的整段文本。
    TranscriptBroken {
        id: String,
        input: String,
        text: String,
    },
    /// 转写进程的事件。
    Run {
        id: String,
        event: crate::app::runner::RunEvent,
    },
}

/// 本次会话里完成的一条任务（统计屏「本次会话」列表）。
///
/// 账本只按天聚合、不存文件名，所以"刚跑过哪几个文件"只能由壳在运行时记。
/// 与 Electron 线的 `recentSession` 同义，重启即清空。
#[derive(Debug, Clone)]
pub(crate) struct RecentTask {
    pub(crate) name: String,
    pub(crate) ok: bool,
    pub(crate) secs: f64,
}

/// 一批任务的成败计数（整批只在结束时汇总一次，不按行反复提示）。
#[derive(Debug, Clone, Copy, Default)]
struct BatchState {
    ok: usize,
    err: usize,
}

/// 一个引擎（转写 / 对齐）当前的状态，给状态栏用。
pub struct EngineStatus {
    pub label: String,
    pub ready: bool,
    /// 不参与本次运行的原因（例如纯文本输出时对齐器不需要）。
    pub skipped: Option<String>,
    /// 没就绪时的原因。
    pub reason: Option<String>,
}

pub(crate) struct OneAsrApp {
    pub(crate) focus: FocusHandle,
    pub(crate) screen: crate::ui::Screen,
    pub(crate) tasks: Vec<Task>,
    pub(crate) settings: Settings,
    /// 右栏跟随的行。
    pub(crate) selected: Option<String>,
    /// 文件对话框正在开着（防重复点）。
    pub(crate) picking: bool,
    /// 状态栏一句话（成功/失败的即时反馈）。
    pub(crate) notice: Option<Notice>,
    /// 最近一次清空 / 删行的快照（5 秒内可撤销，过期由消息泵清掉）。
    pub(crate) undo: Option<UndoState>,
    /// 正在跑的转写进程（同一时刻只有一个）。
    child: Option<std::process::Child>,
    /// 当前进度：百分比 + 阶段标签。
    pub(crate) progress: Option<(u32, String)>,
    /// 设置屏打开时拍下的快照：放弃 = 回到它（不是回到"打开抽屉那一刻"，
    /// 而是最近一次成功落盘的那一份）。
    settings_snapshot: Option<Settings>,
    /// 有未保存改动。
    pub(crate) settings_dirty: bool,
    /// 设置屏当前的分区（顶部分页）：0 通用 / 1 输出 / 2 模型 / 3 推理 / 4 系统。
    pub(crate) settings_tab: usize,
    /// 热词库（热词屏编辑的就是它）。
    pub(crate) hotwords: oneasr_core::HotwordStore,
    /// 热词有未保存改动。
    pub(crate) hotword_dirty: bool,
    /// 热词屏当前编辑的组。
    pub(crate) hotword_group: Option<String>,
    /// 正在改名的组 + 它的输入框。
    pub(crate) hotword_rename: Option<(String, Entity<gpui_kit::component::input::InputState>)>,
    /// 改名输入框的订阅（Enter 提交 / 失焦提交）。丢掉它订阅就失效了。
    rename_sub: Option<Subscription>,
    /// 「加词」输入框（Enter 提交，提交后收起）。
    pub(crate) hotword_new_word: Option<Entity<gpui_kit::component::input::InputState>>,
    word_sub: Option<Subscription>,
    /// 正在下载的模型（模型 id）与其百分比；None = 没在下。
    pub(crate) downloading: Option<(String, u32)>,
    /// 下载取消句柄（点取消时置位）。
    download_cancel: Option<oneasr_core::DownloadHandle>,
    /// 账本汇总（统计屏）。启动读一次，每完成一个任务重算。
    pub(crate) stats: oneasr_core::stats::StatsSummary,
    /// 本次会话完成的任务（最多 6 条，新的在前）。
    pub(crate) recent: Vec<RecentTask>,
    /// 当前这一批的成败计数（None = 没在跑一批）。
    batch: Option<BatchState>,
    /// 上一个 Done/Failed 之后是否已经推进过队列（防 Exited 重复推进）。
    advanced: bool,
    /// 当前这条任务的墙钟开始时间（账本要记处理耗时）。
    run_started: Option<std::time::Instant>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
}

/// 把某一行的逐行参数套到其它行；**运行中的行跳过**（契约 #15）。
///
/// 抽成纯函数是为了让"跳过 running"这条规则能被单测直接验到，而不是靠真机点一次。
pub(crate) fn apply_row_params(source: &Task, rows: &mut [Task]) -> usize {
    let mut changed = 0usize;
    for row in rows {
        if row.id == source.id || row.status.locks_row_actions() {
            continue;
        }
        row.language = source.language.clone();
        row.vocal_separation = source.vocal_separation;
        row.hotword_group = source.hotword_group.clone();
        changed += 1;
    }
    changed
}

/// 拖入的一批路径分成「媒体」与「文稿」两类（纯函数，单测覆盖）。
///
/// 只看文件名主干与扩展名，不碰磁盘：判据是"用户拖了什么"，不是"目录里有什么"。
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

/// 一份文稿配给队列里的哪一行：**同名（主干）且还没挂文稿**。
///
/// 入参是队列的 `(路径, 已挂文稿)`，出参是行下标 —— 规则不碰目录，
/// 所以"目录里恰好有个同名 txt"永远不会把文稿塞给谁。
pub(crate) fn script_target(rows: &[(PathBuf, bool)], script: &std::path::Path) -> Option<usize> {
    let stem = stem_key(script)?;
    rows.iter()
        .position(|(path, attached)| !attached && stem_key(path).as_deref() == Some(stem.as_str()))
}

/// 文件名主干（小写），配对只认这个。
pub(crate) fn stem_key(path: &std::path::Path) -> Option<String> {
    path.file_stem().map(|s| s.to_string_lossy().to_lowercase())
}

/// 账本里的「条数」：产物到底有多少条字幕 / 多少句。
///
/// 直接数非空行会把一条 SRT 字幕算成 3 条（序号 / 时间码 / 正文各一行），
/// 统计屏上就是三倍虚高。按格式分别数：字幕数时间码行，ASS 数 `Dialogue:`，
/// 其余（纯文本）一行一句。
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

impl OneAsrApp {
    pub(crate) fn new(cx: &mut Context<Self>, initial: Vec<PathBuf>) -> Self {
        let settings = Settings::load();
        // 界面语言先于任何窗口内容生效。
        oneasr_core::i18n::set_ui_lang(settings.resolved_ui_language());
        let (tx, rx) = mpsc::channel();

        let mut app = Self {
            focus: cx.focus_handle(),
            screen: crate::ui::Screen::Queue,
            tasks: Vec::new(),
            settings,
            selected: None,
            picking: false,
            notice: None,
            undo: None,
            child: None,
            progress: None,
            settings_snapshot: None,
            settings_dirty: false,
            settings_tab: 0,
            hotwords: oneasr_core::HotwordStore::load().0,
            hotword_dirty: false,
            hotword_group: None,
            hotword_rename: None,
            rename_sub: None,
            hotword_new_word: None,
            word_sub: None,
            downloading: None,
            download_cancel: None,
            stats: oneasr_core::stats::summarize(&oneasr_core::stats::load(
                &oneasr_core::paths::data_dir(),
            )),
            recent: Vec::new(),
            batch: None,
            advanced: false,
            run_started: None,
            tx,
            rx,
        };
        // 启动即把能不能开跑的结论说出来：禁用按钮不该让人猜原因。
        if let Err(reason) = app.settings.can_start() {
            app.notice = Some(Notice::warn(reason));
        }
        app.start_pump(cx);
        if !initial.is_empty() {
            app.add_paths(initial, cx);
        }
        app
    }

    /// 每 100ms 排空一次后台消息。
    fn start_pump(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(100))
                    .await;
                // 托盘菜单不经过 gpui，是独立事件源：一拍里先收它。
                match crate::tray::poll() {
                    Some(crate::tray::TrayCommand::Show) => {
                        let _ = this.update(cx, |_, cx| crate::tray::show_window(cx));
                    }
                    Some(crate::tray::TrayCommand::Quit) => {
                        crate::tray::shutdown();
                        let _ = this.update(cx, |_, cx| cx.quit());
                        break;
                    }
                    None => {}
                }

                let Ok(messages) = this.update(cx, |this, _| this.drain()) else {
                    break;
                };
                // 撤销窗口过了就把快照丢掉；一次性提示 3 秒后消失。
                // 警告/错误要等人处理，不能自动清掉。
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
                        .is_some_and(|n| Notice::transient(n.kind));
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
            Msg::Run { id, event } => self.apply_run(id, event, cx),
            Msg::DownloadProgress { percent, message } => {
                if let Some((_, pct)) = self.downloading.as_mut() {
                    *pct = percent;
                }
                self.notice = Some(Notice::info(message));
                cx.notify();
            }
            Msg::DownloadDone { ok, message } => {
                self.downloading = None;
                self.download_cancel = None;
                self.notice = Some(if ok {
                    Notice::ok(message)
                } else {
                    Notice::error(message)
                });
                cx.notify();
            }
            Msg::HotwordsImported { id, text } => {
                self.picking = false;
                let add: Vec<String> = text
                    .lines()
                    .map(|l| l.trim().to_owned())
                    .filter(|l| !l.is_empty())
                    .collect();
                if let Some(group) = self.hotwords.groups.iter_mut().find(|g| g.id == id) {
                    let mut words: Vec<String> = group
                        .words
                        .split([',', '，', '\n'])
                        .map(|w| w.trim().to_owned())
                        .filter(|w| !w.is_empty())
                        .collect();
                    for w in add {
                        if !words.contains(&w) {
                            words.push(w);
                        }
                    }
                    group.words = words.join("\n");
                    self.hotword_dirty = true;
                    self.notice = Some(Notice::info(crate::i18n::t(L::HW_IMPORTED)));
                }
                cx.notify();
            }
            Msg::DirPicked { target, path } => {
                self.picking = false;
                let Some(path) = path else {
                    cx.notify();
                    return;
                };
                if let Some(field) = target.field() {
                    self.settings
                        .asr_dirs
                        .insert(field.to_owned(), path.clone());
                }
                match target {
                    DirTarget::Asr => self.settings.asr_model_dir = path,
                    DirTarget::Aligner => self.settings.aligner_model_dir = path,
                    DirTarget::Demucs => self.settings.demucs_model_dir = path,
                    DirTarget::SenseVoice => self.settings.sensevoice_model_dir = path,
                    DirTarget::Output => {
                        self.settings.output_dir = path;
                        self.settings.save_next_to_source = false;
                    }
                }
                self.settings_dirty = true;
                self.notice = Some(Notice::info(crate::i18n::t(L::PATH_UPDATED)));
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
                // 只在这一版正文没被换过时才落盘（断句是秒级的，期间可能重新读取）。
                if let Some(st) = self
                    .tasks
                    .iter_mut()
                    .find(|t| {
                        t.id == id
                            && t.transcript.as_ref().map(|s| s.text()) == Some(input.as_str())
                    })
                    .and_then(|t| t.transcript.as_mut())
                {
                    st.set_text(text);
                    self.notice = Some(Notice::ok(crate::i18n::t(L::SPLIT_DONE)));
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

    /// 打开文件对话框（后台线程，rfd 会阻塞）。
    pub(crate) fn pick_files(&mut self, cx: &mut Context<Self>) {
        if self.picking {
            return;
        }
        self.picking = true;
        let tx = self.tx.clone();
        let exts = oneasr_core::media::supported_exts();
        // `.detach()`：Task 掉进 `let _ =` 就被取消，对话框根本不会出现
        // （这正是「点添加没反应」的成因）。取消时也回一条空结果，
        // 让 `picking` 归位，不然第一次点过之后就再也打不开任何对话框。
        cx.background_executor()
            .spawn(async move {
                let picked = rfd::FileDialog::new()
                    .add_filter("Audio / Video", &exts)
                    .pick_files();
                let _ = tx.send(Msg::Picked(picked.unwrap_or_default()));
            })
            .detach();
        cx.notify();
    }

    /// 把一批路径并进队列：媒体成行，**只有同一次拖入的文稿才配对**。
    ///
    /// 以前这里会去媒体所在目录里找同名 .txt / .srt 自动挂上 —— 用户拖一个
    /// 视频进来，旁边的草稿就被悄悄挂成了"文稿匹配"，那不是他要的结果。
    /// 现在配对只发生在两种显式情形：同一次拖入里同时有媒体与文稿（按文件名
    /// 主干配对），或者在某一行上点「加文稿」自己选。目录扫描不再做。
    pub(crate) fn add_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let (media, scripts) = split_dropped(&paths);
        let mut added = 0usize;
        for path in media.iter().cloned() {
            if !accept_input_path(&path) {
                continue;
            }
            if self.tasks.iter().any(|t| t.path == path) {
                continue;
            }
            let task = Task::from_path(
                path,
                self.settings.language.clone(),
                self.settings.vocal_separation,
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
        // 同一次拖入里的文稿：按主干配给刚进来的那一行。
        let mut paired = 0usize;
        for script in scripts {
            let rows: Vec<(PathBuf, bool)> = self
                .tasks
                .iter()
                .map(|t| (t.path.clone(), t.transcript.is_some()))
                .collect();
            let target = script_target(&rows, &script);
            match target {
                Some(ix) => {
                    if let Ok(t) = oneasr_core::transcript::read_transcript(&script) {
                        self.tasks[ix].transcript = Some(
                            crate::app::task::StagedTranscript::from_core(&t, Some(script.clone())),
                        );
                        paired += 1;
                    }
                }
                None => {
                    // 没有同名媒体：挂到当前选中的那一行（用户自己选过，是显式动作）。
                    match self.selected.clone() {
                        Some(id) => self.attach_transcript(&id, script.clone(), cx),
                        None => {
                            self.notice = Some(Notice::error(crate::i18n::t(L::SCRIPT_NO_MEDIA)));
                        }
                    }
                }
            }
        }
        if added > 0 {
            self.selected = self.tasks.last().map(|t| t.id.clone());
            self.notice = Some(Notice::info(if paired > 0 {
                crate::i18n::script_paired(paired)
            } else {
                crate::i18n::tasks_added(added)
            }));
        }
        cx.notify();
    }

    /// 删一行：先整份拍下来，5 秒内「撤销」能连顺序与选中行一起还原。
    pub(crate) fn remove_task(&mut self, id: &str, cx: &mut Context<Self>) {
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
        cx.notify();
    }

    /// 清空整个队列：同样可撤销。运行中的进程由调用方各自停，这里只管队列这份数据。
    pub(crate) fn clear_all(&mut self, cx: &mut Context<Self>) {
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
        cx.notify();
    }

    /// 还处在窗口里的撤销快照（状态栏据此决定要不要显示「撤销」）。
    pub(crate) fn undo_live(&self) -> Option<&UndoState> {
        self.undo.as_ref().filter(|u| u.live(Instant::now()))
    }

    /// 把最近一次清空 / 删行整个还原。过期快照直接丢弃，不做半截恢复。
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

    /// 转写引擎与对齐引擎的状态（状态栏右下角）。
    ///
    /// 判据全部来自 core 的两个 check_*_model_dir，界面**不**自己判断目录里有什么。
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

    /// 当前选中的那一行（右栏与文稿屏共用）。
    pub(crate) fn selected_task(&self) -> Option<&Task> {
        let id = self.selected.as_deref()?;
        self.tasks.iter().find(|t| t.id == id)
    }

    /// 队列行上的文稿入口：有文稿就进文稿屏看它，没有就选一份挂上。
    pub(crate) fn open_transcript_for(&mut self, id: &str, cx: &mut Context<Self>) {
        let attached = self
            .tasks
            .iter()
            .find(|t| t.id == id)
            .map(|t| t.transcript.is_some())
            .unwrap_or(false);
        self.selected = Some(id.to_owned());
        if attached {
            self.screen = crate::ui::Screen::Transcript;
            cx.notify();
        } else {
            self.pick_transcript(id, cx);
        }
    }

    /// 回队列（文稿屏的返回）。
    pub(crate) fn go_to_queue(&mut self, cx: &mut Context<Self>) {
        self.screen = crate::ui::Screen::Queue;
        cx.notify();
    }

    /// 在文稿屏里切上一条 / 下一条（不用回队列再点一次）。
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

    /// 队列副行用的一句话事实。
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
    /// 全部开始：按入队顺序把待处理的行排上去（当前空闲就立刻起第一条）。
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
        for id in ids {
            self.start_task(&id, cx);
        }
    }

    /// 改某一行的语言（每行独立，之后新任务仍用设置里的默认值）。
    pub(crate) fn set_language(&mut self, id: &str, lang: &str, cx: &mut Context<Self>) {
        if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
            t.language = lang.to_owned();
        }
        cx.notify();
    }

    /// 把这一行的语言 / 人声分离 / 热词组套到其它行（跳过运行中的行）。
    pub(crate) fn apply_task_to_all(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(source) = self.tasks.iter().find(|t| t.id == id).cloned() else {
            return;
        };
        let n = apply_row_params(&source, &mut self.tasks);
        self.notice = Some(Notice::info(crate::i18n::applied_to_all(n)));
        cx.notify();
    }

    /// 在文件夹里显示这一行的产物；没有产物就直说，不静默失败。
    pub(crate) fn open_task_output(&mut self, id: &str, cx: &mut Context<Self>) {
        let target = self
            .tasks
            .iter()
            .find(|t| t.id == id)
            .and_then(|t| t.output_file.clone());
        match target {
            Some(path) => {
                let _ = crate::shell::open_containing_folder(&path);
            }
            None => self.notice = Some(Notice::warn(crate::i18n::t(L::TASK_NO_OUTPUT))),
        }
        cx.notify();
    }

    /// 改某一行的人声分离开关。
    pub(crate) fn set_vocal_separation(&mut self, id: &str, on: bool, cx: &mut Context<Self>) {
        if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
            t.vocal_separation = on;
        }
        cx.notify();
    }

    /// 给某一行挂文稿（读文件 → 解析成一行一条字幕 → 存进暂存）。
    pub(crate) fn attach_transcript(&mut self, id: &str, path: PathBuf, cx: &mut Context<Self>) {
        match oneasr_core::transcript::read_transcript(&path) {
            Ok(t) => {
                let staged = crate::app::task::StagedTranscript::from_core(&t, Some(path));
                if let Some(task) = self.tasks.iter_mut().find(|t| t.id == id) {
                    task.transcript = Some(staged);
                }
                self.notice = Some(Notice::ok(crate::i18n::t(L::SCRIPT_ATTACHED_OK)));
            }
            Err(err) => self.notice = Some(Notice::error(err)),
        }
        cx.notify();
    }

    /// 选一份文稿挂到某一行（后台线程开对话框）。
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

    /// 移除文稿（文件本身不动，只解除绑定），和清空 / 删行一样 5 秒内可撤销。
    ///
    /// 快照的是**整份队列**而不是那一行的文稿：撤销要把文稿暂存、行状态、
    /// 选中行一起还原，只记一份 staged 就得在别处再写一次插入规则。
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

    /// 智能断句：只拆过长的行，一个字都不动；jieba + 排版 DP 放后台线程。
    pub(crate) fn smart_break(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some((input, lang)) = self.tasks.iter().find(|t| t.id == id).and_then(|t| {
            t.transcript
                .as_ref()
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

    /// 整稿美化：标点、全半角、中英之间加空格，不改行。
    pub(crate) fn polish(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(st) = self
            .tasks
            .iter_mut()
            .find(|t| t.id == id)
            .and_then(|t| t.transcript.as_mut())
        {
            let out = oneasr_core::subtitle::polish::polish_text(st.text());
            st.set_text(out);
        }
        self.notice = Some(Notice::ok(crate::i18n::t(L::POLISHED)));
        cx.notify();
    }

    /// 重新读取：丢掉暂存改动，回到文件里的样子。
    pub(crate) fn reread_transcript(&mut self, id: &str, cx: &mut Context<Self>) {
        let path = self
            .tasks
            .iter()
            .find(|t| t.id == id)
            .and_then(|t| t.transcript.as_ref())
            .and_then(|s| s.path.clone());
        if let Some(path) = path {
            self.attach_transcript(id, path, cx);
        }
    }

    /// 启动即跑第一条（--run）。
    pub(crate) fn run_first(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.tasks.first().map(|t| t.id.clone()) {
            self.start_task(&id, cx);
        }
    }

    /// 这一行现在能不能点"开始"——门禁只有 core 一处判据。
    pub(crate) fn start_blocker(&self) -> Option<String> {
        self.settings.can_start().err()
    }

    /// 开始一行：空闲就直接起进程，已经有任务在跑就排队。
    pub(crate) fn start_task(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(reason) = self.start_blocker() {
            self.notice = Some(Notice::warn(reason));
            cx.notify();
            return;
        }
        // 一批从第一条开始算；start_all 连续调用时只开一次。
        self.batch.get_or_insert(BatchState::default());
        if self.child.is_some() {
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
        let app_root = oneasr_core::resolve_app_root_dir();
        let Some(cli) = crate::app::runner::cli_path(&app_root) else {
            self.notice = Some(Notice::error(crate::i18n::t(L::CLI_MISSING)));
            cx.notify();
            return;
        };
        match crate::app::runner::spawn(&cli, &self.settings, &task, &app_root, self.tx.clone()) {
            Ok(child) => {
                self.child = Some(child);
                self.advanced = false;
                self.run_started = Some(std::time::Instant::now());
                self.progress = Some((0, crate::i18n::t(L::TASK_PREPARING).into()));
                self.tasks[index].status = TaskStatus::Processing;
                self.tasks[index].error = None;
                self.tasks[index].queue_seq = None;
                self.selected = Some(id.to_owned());
            }
            Err(err) => {
                self.tasks[index].status = TaskStatus::Error;
                self.tasks[index].error = Some(err.to_string());
                self.notice = Some(Notice::error(crate::i18n::start_failed(&err.to_string())));
            }
        }
        cx.notify();
    }

    /// 停掉当前这一行：杀进程，行回到待处理。
    pub(crate) fn stop_task(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        // 停一行 = 停整轮：当前行与排队行都回到待处理（同一时刻只有一条在跑）。
        for t in &mut self.tasks {
            if t.id == id || t.status == TaskStatus::Queued {
                t.status = TaskStatus::Pending;
                t.queue_seq = None;
            }
        }
        self.progress = None;
        self.notice = Some(Notice::info(crate::i18n::t(L::TASK_CANCELLED)));
        self.advanced = true;
        cx.notify();
    }

    fn apply_run(
        &mut self,
        id: String,
        event: crate::app::runner::RunEvent,
        cx: &mut Context<Self>,
    ) {
        use crate::app::runner::RunEvent;
        match event {
            RunEvent::Stage { pct, label } => {
                self.progress = Some((pct, label));
            }
            RunEvent::Done { output } => {
                if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
                    t.status = TaskStatus::Done;
                    t.output_file = output.clone();
                }
                self.beep(crate::sfx::Sfx::Reminder);
                self.notice = Some(Notice::ok(crate::i18n::t(L::TASK_DONE)));
                if let Some(batch) = self.batch.as_mut() {
                    batch.ok += 1;
                }
                self.record_stats(&id, true, output.as_deref());
                self.reload_stats();
                self.finish_child(cx);
            }
            RunEvent::Failed { message } => {
                if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
                    t.status = TaskStatus::Error;
                    t.error = Some(message.clone());
                }
                self.beep(crate::sfx::Sfx::Reminder);
                self.notice = Some(Notice::error(message));
                if let Some(batch) = self.batch.as_mut() {
                    batch.err += 1;
                }
                self.record_stats(&id, false, None);
                self.reload_stats();
                self.finish_child(cx);
            }
            RunEvent::Exited => {
                // 没有 done / error 就退出 = 进程异常结束。
                if let Some(t) = self
                    .tasks
                    .iter_mut()
                    .find(|t| t.id == id && t.status == TaskStatus::Processing)
                {
                    t.status = TaskStatus::Error;
                    t.error = Some(crate::i18n::t(L::WORKER_EXITED).into());
                    self.notice = Some(Notice::error(crate::i18n::t(L::WORKER_EXITED)));
                }
                self.finish_child(cx);
            }
        }
        cx.notify();
    }

    /// 收尾：清进程、清进度，然后启动队列里的下一个。
    fn finish_child(&mut self, cx: &mut Context<Self>) {
        if let Some(mut child) = self.child.take() {
            let _ = child.wait();
        }
        self.progress = None;
        let next = self
            .tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Queued)
            .min_by_key(|t| t.queue_seq.unwrap_or(u64::MAX))
            .map(|t| t.id.clone());
        if let Some(next) = next {
            self.spawn_task(&next, cx);
        } else if let Some(batch) = self.batch.take() {
            // 整批跑完才给一句汇总，不按行各提示一次（旧版 Electron 的 batch_summary）。
            if batch.ok + batch.err > 0 {
                let took: f64 = self
                    .recent
                    .iter()
                    .take(batch.ok + batch.err)
                    .map(|r| r.secs)
                    .sum();
                self.notice = Some(Notice::ok(crate::i18n::stats_head(
                    &crate::i18n::duration_s(took.round() as u64),
                    batch.ok + batch.err,
                    batch.ok,
                    batch.err,
                )));
            }
        }
    }
}

/// 智能断句的唯一实现：只拆过长的行，一个字都不动。
///
/// 抽成纯函数是为了让单测走的是界面真正调用的那一条路（而不是另写一份）。
pub(crate) fn broken_text(input: &str, lang: &str, preset: &str) -> String {
    oneasr_core::sentence_boundary::break_long_lines(input, lang, preset)
}

#[cfg(test)]
mod tests {
    use super::{
        UNDO_WINDOW, UndoKind, apply_row_params, broken_text, script_target,
        snapshot_before_destructive, split_dropped, stem_key,
    };
    use crate::app::task::{Task, TaskStatus};
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    fn task(name: &str) -> Task {
        let mut task = Task::from_path(PathBuf::from(name), "zh", false);
        task.id = name.to_owned();
        task
    }

    /// 应用到全部必须跳过运行中的行，且不改源行自己。
    /// 断骨：把 apply_row_params 里的 locks_row_actions 判断去掉，第二个断言会红。
    #[test]
    fn apply_row_params_skips_running_rows() {
        let mut source = task("a.wav");
        source.language = "en".into();
        let mut running = task("b.wav");
        running.status = TaskStatus::Processing;
        let other = task("c.wav");
        let mut rows = vec![task("a.wav"), running, other];
        let n = apply_row_params(&source, &mut rows);
        assert_eq!(n, 1);
        assert_eq!(rows[1].language, "zh", "运行中的行被改了");
        assert_eq!(rows[2].language, "en");
        assert_eq!(rows[2].vocal_separation, source.vocal_separation);
    }

    /// 删中间一行不打乱其余顺序；撤销要把整份队列与选中行一起还原。
    /// 断骨：把 `snapshot_before_destructive` 的 `kept` 改成 `tasks.clone()`
    /// （等于没删），这条会在第一个断言上变红。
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

    /// 清空是同一条路径；窗口边界必须真的会关（否则「撤销」会永久挂着）。
    /// 断骨：把 `live` 改成恒 `true`，第二个断言变红。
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

    /// 只拖音频时**不许**把目录里同名 .txt 拉进来：这是用户报的「拖视频却带进文稿」。
    /// 旧实现走目录扫描，这个用例在它上面会拿到 1 份文稿而失败。
    #[test]
    fn media_alone_brings_no_script() {
        let (media, scripts) = split_dropped(&[PathBuf::from("/m/会议录音.wav")]);
        assert_eq!(media.len(), 1);
        assert!(scripts.is_empty(), "只拖媒体时不该有文稿入列");
    }

    /// 同一次拖入里两份都要，各进各的桶（配对按文件名主干，见 add_paths）。
    #[test]
    fn media_and_script_dropped_together_are_separated() {
        let (media, scripts) =
            split_dropped(&[PathBuf::from("/m/a.wav"), PathBuf::from("/m/a.txt")]);
        assert_eq!(media, vec![PathBuf::from("/m/a.wav")]);
        assert_eq!(scripts, vec![PathBuf::from("/m/a.txt")]);
    }

    /// 配对只在**本批拖入的媒体**里找：目录里躺着的同名文件不算。
    /// 这条断言就是「拖视频却带进 txt」那个 bug 的守门人。
    #[test]
    fn script_pairs_only_with_a_queue_row() {
        let rows = vec![(PathBuf::from("/m/a.wav"), false)];
        assert_eq!(
            script_target(&rows, std::path::Path::new("/m/a.txt")),
            Some(0)
        );
        // 队列里没有同名的那一行：目录里就算有 a.txt 也不许塞给人。
        let other = vec![(PathBuf::from("/m/b.wav"), false)];
        assert_eq!(
            script_target(&other, std::path::Path::new("/m/a.txt")),
            None
        );
        // 已经挂了文稿的行不再被覆盖。
        let taken = vec![(PathBuf::from("/m/a.wav"), true)];
        assert_eq!(
            script_target(&taken, std::path::Path::new("/m/a.txt")),
            None
        );
    }

    /// 主干比较不区分大小写：Windows 上 A.TXT 与 a.txt 是同一个名字。
    #[test]
    fn stem_key_ignores_case() {
        assert_eq!(
            stem_key(std::path::Path::new("/m/A.TXT")).as_deref(),
            Some("a")
        );
    }

    /// 字幕条数按「条」算，不按行算：一条 SRT 占 3 行，别把统计屏虚高成三倍。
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
        // 纯文本就是一行一句，空行不算。
        assert_eq!(super::deliverable_count("一\n二\n\n三\n", "txt"), 3);
    }

    /// 过长的一行必须被拆开，而短行一个字都不能动。
    #[test]
    fn smart_break_splits_only_long_lines() {
        let input = "大家好，今天我想聊聊我们团队最近在做的一个事情，就是把整个音频转写流程从原来的方案迁移到全新的架构上，中间踩了不少坑\n第三行：短句。";
        let out = broken_text(input, "zh", "standard");
        assert!(
            out.lines().count() > input.lines().count(),
            "长行没有被拆开: {out}"
        );
        assert!(out.contains("第三行：短句。"), "短行被改动了: {out}");
        // 只动换行，不动字符：把换行去掉后必须与原文字符一致。
        let strip = |s: &str| s.chars().filter(|c| *c != '\n').collect::<String>();
        assert_eq!(strip(&out), strip(input), "断句改动了正文内容");
    }

    /// 已经够短的一篇不该被改动（幂等：再跑一次结果不变）。
    #[test]
    fn smart_break_is_idempotent() {
        let input = "第一句很短。\n第二句也很短。";
        let once = broken_text(input, "zh", "standard");
        assert_eq!(once, input);
        assert_eq!(broken_text(&once, "zh", "standard"), once);
    }
}

/// 能下载的模型角色。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadTarget {
    Asr,
    Aligner,
}

/// 设置屏里能选目录的五个位置。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirTarget {
    Asr,
    Aligner,
    Demucs,
    SenseVoice,
    Output,
}

impl DirTarget {
    /// ASR / 对齐器要按模型 id 记进 asr_dirs / aligner_dirs。
    fn field(self) -> Option<&'static str> {
        None
    }

    pub fn label(self) -> &'static str {
        match self {
            DirTarget::Asr => crate::i18n::t(L::S_ASR_DIR),
            DirTarget::Aligner => crate::i18n::t(L::S_ALIGN_DIR),
            DirTarget::Demucs => crate::i18n::t(L::S_DEMUCS),
            DirTarget::SenseVoice => crate::i18n::t(L::S_SENSEVOICE_DIR),
            DirTarget::Output => crate::i18n::t(L::S_OUTPUT_DIR),
        }
    }
}

impl OneAsrApp {
    /// 在已安装的 ASR 尺寸之间轮换（0.6B ↔ 1.7B）。
    pub(crate) fn cycle_asr_model(&mut self, cx: &mut Context<Self>) {
        let mut ids: Vec<String> = [
            oneasr_core::ModelId::Qwen3Asr06B,
            oneasr_core::ModelId::Qwen3Asr17B,
        ]
        .into_iter()
        .map(|m| m.as_str().to_owned())
        .collect();
        if ids.is_empty() {
            return;
        }
        let current = ids.iter().position(|id| *id == self.settings.asr_model);
        let next = match current {
            Some(ix) => ids.swap_remove((ix + 1) % ids.len()),
            None => ids.swap_remove(0),
        };
        self.update_settings(cx, |s| s.asr_model = next.clone());
        self.settings.asr_model_dir = self
            .settings
            .asr_dirs
            .get(&next)
            .cloned()
            .unwrap_or_else(|| oneasr_core::model::resolve_model_dir(&next));
    }

    /// 在对齐器之间轮换（CTC ↔ Qwen）。
    pub(crate) fn cycle_aligner(&mut self, cx: &mut Context<Self>) {
        let mut ids: Vec<String> = [
            oneasr_core::ModelId::default_aligner(),
            oneasr_core::ModelId::QwenAlign06B,
        ]
        .into_iter()
        .map(|m| m.as_str().to_owned())
        .collect();
        if ids.is_empty() {
            return;
        }
        let current = ids.iter().position(|id| *id == self.settings.aligner_model);
        let next = match current {
            Some(ix) => ids.swap_remove((ix + 1) % ids.len()),
            None => ids.swap_remove(0),
        };
        self.update_settings(cx, |s| s.aligner_model = next.clone());
        self.settings.aligner_model_dir = self
            .settings
            .aligner_dirs
            .get(&next)
            .cloned()
            .unwrap_or_else(|| oneasr_core::model::resolve_model_dir(&next));
    }

    /// 复制配置文件路径到剪贴板。
    pub(crate) fn copy_config_path(&mut self, cx: &mut Context<Self>) {
        let path = oneasr_core::paths::settings_path().display().to_string();
        cx.write_to_clipboard(ClipboardItem::new_string(path));
        self.notice = Some(Notice::ok(crate::i18n::t(L::PATH_COPIED)));
        cx.notify();
    }

    /// 往账本里写一条记录（成功的任务带上媒体时长与产出）。
    ///
    /// 账本是统计屏的唯一来源；写失败只记日志，不打扰用户——统计写不进去
    /// 不该让一次成功的转写变成失败。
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
            day: today(),
            media_sec: task.duration_seconds(),
            process_ms: self
                .run_started
                .map(|t| t.elapsed().as_millis() as u64)
                .unwrap_or(0),
            lang: task.language.clone(),
            sep: task.vocal_separation,
            transcript: task.transcript.is_some(),
            ok,
            cues,
        };
        if let Err(err) = oneasr_core::stats::append(&oneasr_core::paths::data_dir(), &record) {
            crate::crashlog::log_warn(format!("stats append failed: {err}"));
        }
        // 统计屏「本次会话」：账本按天聚合、不存文件名，只能在这里记一条。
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

    /// 重读账本（统计屏的唯一数据来源）。
    pub(crate) fn reload_stats(&mut self) {
        self.stats = oneasr_core::stats::summarize(&oneasr_core::stats::load(
            &oneasr_core::paths::data_dir(),
        ));
    }

    /// 下载当前选中的转写模型（或对齐器）到它自己的目录。
    ///
    /// 下载在后台线程跑，进度通过 Msg 回传；取消就是把 handle 的原子位置位。
    pub(crate) fn download_model(
        &mut self,
        which: crate::app::DownloadTarget,
        cx: &mut Context<Self>,
    ) {
        if self.downloading.is_some() {
            return;
        }
        let (model_id, dir, label) = match which {
            DownloadTarget::Asr => (
                oneasr_core::ModelId::parse_asr(&self.settings.asr_model),
                self.settings.asr_model_dir.clone(),
                self.settings.asr_model.clone(),
            ),
            DownloadTarget::Aligner => (
                oneasr_core::ModelId::parse_aligner(&self.settings.aligner_model),
                self.settings.aligner_model_dir.clone(),
                self.settings.aligner_model.clone(),
            ),
        };
        let handle = oneasr_core::DownloadHandle::new(model_id, dir);
        self.download_cancel = Some(handle.clone());
        self.downloading = Some((label.clone(), 0));
        let label_for_task = label.clone();
        let tx = self.tx.clone();
        cx.background_executor()
            .spawn(async move {
                let label = label_for_task;
                let outcome = oneasr_core::download_model(&handle, |p| {
                    let percent = p
                        .downloaded_bytes
                        .min(p.total_bytes)
                        .checked_mul(100)
                        .and_then(|v| v.checked_div(p.total_bytes))
                        .unwrap_or(0) as u32;
                    let _ = tx.send(Msg::DownloadProgress {
                        percent,
                        message: format!("{label} · {percent}%"),
                    });
                });
                let (ok, message) = match outcome {
                    oneasr_core::DownloadOutcome::Completed { .. } => {
                        (true, crate::i18n::model_download_done(&label))
                    }
                    oneasr_core::DownloadOutcome::Cancelled { .. } => {
                        (false, crate::i18n::t(L::DOWNLOAD_CANCELLED).to_owned())
                    }
                    oneasr_core::DownloadOutcome::Failed { message, .. } => (false, message),
                };
                let _ = tx.send(Msg::DownloadDone { ok, message });
            })
            .detach();
        self.beep(crate::sfx::Sfx::Click);
        self.notice = Some(Notice::info(crate::i18n::model_download_start(&label)));
        cx.notify();
    }

    /// 取消进行中的下载。
    pub(crate) fn cancel_download(&mut self, cx: &mut Context<Self>) {
        if let Some(handle) = self.download_cancel.take() {
            handle.cancel();
        }
        cx.notify();
    }
    /// 从指南跳到设置屏的「模型」分区（0 通用 / 1 输出 / 2 模型 / 3 推理 / 4 系统）。
    pub(crate) fn open_settings_models(&mut self, cx: &mut Context<Self>) {
        self.screen = crate::ui::Screen::Settings;
        self.settings_begin();
        self.settings_tab = 2;
        cx.notify();
    }

    /// 从指南跳到设置屏的「输出」分区。
    pub(crate) fn open_settings_output(&mut self, cx: &mut Context<Self>) {
        self.screen = crate::ui::Screen::Settings;
        self.settings_begin();
        self.settings_tab = 1;
        cx.notify();
    }

    /// 切换设置屏的分区。
    pub(crate) fn set_settings_tab(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.settings_tab = ix;
        cx.notify();
    }

    /// 进设置屏时拍快照（已有快照就不动：一次会话一次快照）。
    pub(crate) fn settings_begin(&mut self) {
        if self.settings_snapshot.is_none() {
            self.settings_snapshot = Some(self.settings.clone());
        }
    }

    /// 改一个设置项：统一在这里标脏 + 重绘，避免十几个 setter 各写一遍。
    pub(crate) fn update_settings(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Settings),
    ) {
        f(&mut self.settings);
        self.settings_dirty = true;
        cx.notify();
    }

    /// 保存：落盘（core 负责 normalize），成功后刷界面语言、清脏、更新快照。
    pub(crate) fn settings_save(&mut self, cx: &mut Context<Self>) {
        match self.settings.save() {
            Ok(_) => {
                oneasr_core::i18n::set_ui_lang(self.settings.resolved_ui_language());
                self.settings_snapshot = Some(self.settings.clone());
                self.settings_dirty = false;
                self.beep(crate::sfx::Sfx::Click);
                self.notice = Some(Notice::ok(crate::i18n::t(L::SETTINGS_SAVED_OK)));
            }
            Err(err) => self.notice = Some(Notice::error(err)),
        }
        cx.notify();
    }

    /// 放弃：回到最近一次成功落盘的那一份。
    pub(crate) fn settings_discard(&mut self, cx: &mut Context<Self>) {
        if let Some(snapshot) = self.settings_snapshot.take() {
            self.settings = snapshot;
        }
        self.settings_dirty = false;
        self.notice = Some(Notice::info(crate::i18n::t(L::SETTINGS_DISCARDED)));
        cx.notify();
    }

    /// 恢复默认：只改内存，保存才落盘（与其它字段一致）。
    pub(crate) fn settings_reset_default(&mut self, cx: &mut Context<Self>) {
        let keep_ui = self.settings.ui_language.clone();
        self.settings = Settings::default();
        self.settings.ui_language = keep_ui;
        self.settings.normalize();
        self.settings_dirty = true;
        self.notice = Some(Notice::info(crate::i18n::t(L::DEFAULTS_RESTORED)));
        cx.notify();
    }

    /// 选目录（后台线程开对话框）。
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
    /// 热词屏当前组 id（没选就退回默认组）。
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

    /// 进入改名：为这一组建一个输入框，初值是现在的名字。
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
        // 没有确定/取消按钮：Enter 或失焦即提交，Esc 由输入框自己处理。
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

    /// 提交改名（空名 = 回到未命名）。
    pub(crate) fn commit_rename_hotword_group(&mut self, cx: &mut Context<Self>) {
        let Some((id, state)) = self.hotword_rename.take() else {
            return;
        };
        self.rename_sub = None;
        let name = state.read(cx).value().trim().to_owned();
        let mut changed = false;
        if let Some(group) = self.hotwords.groups.iter_mut().find(|g| g.id == id) {
            // 只是点进来又点出去、名字没动，就不该算改动（也就不该点亮"保存"）。
            if group.name != name {
                group.name = name;
                changed = true;
            }
        }
        if changed {
            self.hotword_dirty = true;
        }
        cx.notify();
    }

    pub(crate) fn select_hotword_group(&mut self, id: &str, cx: &mut Context<Self>) {
        self.hotword_group = Some(id.to_owned());
        cx.notify();
    }

    pub(crate) fn add_hotword_group(&mut self, cx: &mut Context<Self>) {
        let name = crate::i18n::hotword_default_group(self.hotwords.groups.len() + 1);
        let id = self.hotwords.add_group(&name);
        self.hotword_group = Some(id);
        self.hotword_dirty = true;
        cx.notify();
    }

    pub(crate) fn remove_hotword_group_of(&mut self, id: &str, cx: &mut Context<Self>) {
        self.hotwords.remove_group(id);
        self.hotword_group = self.hotwords.groups.first().map(|g| g.id.clone());
        self.hotword_dirty = true;
        self.notice = Some(Notice::info(crate::i18n::t(L::HW_GROUP_DELETED)));
        cx.notify();
    }

    /// 从当前组里去掉一个词（按行/逗号切分后精确匹配）。
    /// 进入「加词」：建一个输入框，Enter 提交。提交后输入框收起，避免同一个词被
    /// 连按 Enter 加两遍；想连续加词就再点一次「加词」。
    pub(crate) fn begin_add_hotword_word(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = cx.new(|cx| {
            gpui_kit::component::input::InputState::new(window, cx)
                .placeholder(crate::i18n::t(L::HW_ADD_WORD_PLACEHOLDER))
        });
        let sub = cx.subscribe_in(&state, window, |this, _, event, _, cx| {
            use gpui_kit::component::input::InputEvent;
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.commit_new_hotword_word(cx);
            }
        });
        self.word_sub = Some(sub);
        self.hotword_new_word = Some(state);
        cx.notify();
    }

    /// 提交新词：一行一个或逗号分隔，去重后追加到当前组（与「导入词表」同一条规则）。
    pub(crate) fn commit_new_hotword_word(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.hotword_new_word.take() else {
            return;
        };
        self.word_sub = None;
        let raw = state.read(cx).value().to_string();
        let Some(id) = self.hotword_current() else {
            return;
        };
        let Some(group) = self.hotwords.groups.iter_mut().find(|g| g.id == id) else {
            return;
        };
        let mut words: Vec<String> = group
            .words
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
        group.words = words.join("\n");
        if added > 0 {
            self.hotword_dirty = true;
        }
        self.notice = Some(if added > 0 {
            Notice::info(crate::i18n::t(L::HW_WORD_ADDED))
        } else if duplicate {
            Notice::warn(crate::i18n::t(L::HW_WORD_DUPLICATE))
        } else {
            Notice::info(crate::i18n::t(L::HW_ADD_WORD_TIP))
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
        self.hotword_dirty = true;
        cx.notify();
    }

    /// 导入一份词表（每行一个词，追加到当前组）。
    pub(crate) fn import_hotwords(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.hotword_current() else {
            return;
        };
        if self.picking {
            return;
        }
        self.picking = true;
        let tx = self.tx.clone();
        cx.background_executor()
            .spawn(async move {
                if let Some(text) = rfd::FileDialog::new()
                    .add_filter("Words", &["txt"])
                    .pick_file()
                    .and_then(|path| std::fs::read_to_string(path).ok())
                {
                    let _ = tx.send(Msg::HotwordsImported { id, text });
                }
            })
            .detach();
        cx.notify();
    }

    pub(crate) fn save_hotwords(&mut self, cx: &mut Context<Self>) {
        match self.hotwords.save() {
            Ok(_) => {
                self.hotword_dirty = false;
                self.beep(crate::sfx::Sfx::Click);
                self.notice = Some(Notice::ok(crate::i18n::t(L::HW_SAVED)));
            }
            Err(err) => self.notice = Some(Notice::error(err)),
        }
        cx.notify();
    }
}

/// 本地日历日（账本的键，YYYY-MM-DD）。
///
/// 不引第三方日期库：从 UNIX 天数按格里高利历换算（UTC+8 近似），
/// 账本按天聚合，这一档误差不影响结论。
fn today() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    civil_from_days((secs + 8 * 3600) / 86_400)
}

/// Howard Hinnant 的 civil_from_days：日数 → yyyy-mm-dd。
fn civil_from_days(z: i64) -> String {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

impl OneAsrApp {
    /// 播一个音效（设置里关掉提示音时静默）。
    fn beep(&self, kind: crate::sfx::Sfx) {
        if self.settings.sound {
            crate::sfx::play(kind);
        }
    }
}

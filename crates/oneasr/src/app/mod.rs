//! 应用状态：队列、设置、当前屏幕。
//!
//! 这一层只有**数据与动作**，不认识任何视觉（颜色/间距/组件都在 `ui/`）。
//! 所有跨线程回来的结果都走一条 [`Msg`] 通道，由 [`OneAsrApp::start_pump`] 每 100ms
//! 排空一次——同一条通道后面接 ASR worker 的进度消息。

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use gpui_kit::base::VirtualListScrollHandle;
use gpui_kit::component::WindowExt as _;
use gpui_kit::*;
use oneasr_core::settings::Settings;

use crate::app::task::{Task, TaskStatus, accept_input_path};
use crate::i18n::L;

pub mod confirm;
pub mod runner;
pub mod task;

use confirm::{Confirm, ConfirmKind};

/// 文稿参考线一次拖动过程中的状态。
pub(crate) struct GuideDrag {
    /// 按下时参考线的偏移（正文列内 px）。
    pub start_offset: f32,
    /// 按下时的指针 x（与 move 事件同一套窗口坐标）；增量都相对它算。
    pub start_x: f32,
    /// 一个字符的实测宽度（吸附步长）。
    pub unit: f32,
}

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
    /// 结果类提示（导出完成）不自动消失：用户要看到“导出了几个文件”。
    sticky: bool,
    /// 给“复制”用的完整原文：状态栏只展示短句，日志/工单要的是完整路径与缺了哪些文件。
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

    /// 导出完成这类“结果”：绿色、常驻到下一条提示。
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

    /// 完整细节只给“复制”，不拿它撑满状态栏。
    pub(crate) fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub(crate) fn copy_text(&self) -> &str {
        self.detail.as_deref().unwrap_or(&self.text)
    }

    /// 会不会自己消失（规范：一次性提示 3 秒，警告与错误不自动消失）。
    fn transient(self_kind: NoticeKind, sticky: bool) -> bool {
        !sticky && matches!(self_kind, NoticeKind::Info | NoticeKind::Ok)
    }
}

/// 清空 / 删行之后还能反悔多久。队列是用户的劳动成果，误点一次不该清零。
pub(crate) const UNDO_WINDOW: Duration = Duration::from_secs(10);

/// 有任务在跑时，「清空」要点两次（契约 #14：需确认，确认后先停再清）。
/// 不用模态弹窗：第二声点就是确认，误点第一次不会丢东西。
pub(crate) const CLEAR_CONFIRM_WINDOW: Duration = Duration::from_secs(4);

/// 清空前要不要先问一声：只要有任务在跑或在排队，就有东西会被中断。
pub(crate) fn clear_needs_confirm(tasks: &[Task]) -> bool {
    tasks
        .iter()
        .any(|t| matches!(t.status, TaskStatus::Processing | TaskStatus::Queued))
}

/// 模型类阻断的提示：状态栏只放短句，完整文件名/路径进“复制”。
/// 热词组为空之类的短原因原样保留。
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

/// 一次检查结果落进界面后的状态机（就一个按钮，按状态换文案与动作）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum UpdateState {
    /// 还没查过（或刚重开设置屏）：按钮 = 「检查更新」。
    Idle,
    /// 请求在路上：按钮禁用，文案「检查中…」。
    Checking,
    /// 已是最新：按钮 = 「重新检查」，旁边灰字显示本地版本。
    UpToDate,
    /// 有新版本：按钮变主按钮「下载 vX」，点击在浏览器里打开 release 页。
    Available { tag: String, url: String },
    /// 查不到：按钮 = 「重试」，旁边灰字带原因。
    Failed(oneasr_core::update::UpdateError),
}

/// 队列跑空之后，常驻模型再留多久（期间来了新任务就继续用）。
const RESIDENT_IDLE: std::time::Duration = std::time::Duration::from_secs(60);

/// 后台线程回到 UI 的消息。
pub enum Msg {
    /// 用户选完文件（对话框在后台线程里跑）。
    Picked(Vec<PathBuf>),
    /// 模型下载进度（模型 key + 百分比 0..=100 + 说明）。
    DownloadProgress {
        key: String,
        percent: u32,
        message: String,
    },
    /// 模型下载结束（成功与否）。
    DownloadDone {
        key: String,
        ok: bool,
        message: String,
    },
    /// 设置屏里选好的目录（哪个用途 + 路径）。
    DirPicked {
        target: DirTarget,
        path: Option<PathBuf>,
    },
    /// 某一行选好的文稿文件。
    TranscriptPicked { id: String, path: Option<PathBuf> },
    /// 历史导出选好的目标目录（格式随消息带走：对话框期间菜单可能被关掉）。
    HistoryDirPicked {
        path: Option<PathBuf>,
        formats: std::collections::BTreeSet<String>,
    },
    /// 常驻引擎的事件（`serve` 的 stdout）：不属于某一行的显式 id，
    /// 由界面按"当前在跑的那一行"认领。
    Serve {
        /// 哪个 serve 进程：旧代号的事件一律忽略。
        generation: u64,
        event: crate::app::runner::RunEvent,
    },
    /// 时长探针回来了。
    Duration { id: String, secs: Option<f64> },
    /// 智能断句在后台线程跑完，回来的整段文本。
    TranscriptBroken {
        id: String,
        input: String,
        text: String,
    },
    /// 更新检查回来了（`Result` 原样带回来，失败原因在 `Err` 里）。
    UpdateChecked(Result<oneasr_core::update::UpdateStatus, oneasr_core::update::UpdateError>),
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

/// 一批任务的成败计数与耗时（整批只在结束时汇总一次，不按行反复提示）。
#[derive(Debug, Clone, Copy, Default)]
struct BatchState {
    ok: usize,
    err: usize,
    /// 这批里成功的媒体总时长（秒），用来算“节省时间”。
    media_sec: f64,
    /// 这批实际花掉的处理时间（秒）。
    process_sec: f64,
}

/// 这批省下的墙钟时间：媒体时长 − 处理时间，负数按 0 算（跑得比实时慢时不吹牛）。
fn batch_saved_sec(media_sec: f64, process_sec: f64) -> f64 {
    (media_sec - process_sec).max(0.0)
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

/// 统计屏被悬停的柱子：哪张图 + 读什么。
#[derive(Clone)]
pub(crate) struct StatsHover {
    /// `trend` / `stats-month` / `stats-weekday`。
    pub(crate) chart: &'static str,
    /// 读数正文，`11-07 · 1 小时 15 分`。
    pub(crate) text: String,
}

pub(crate) struct OneAsrApp {
    pub(crate) focus: FocusHandle,
    /// 队列内容区的焦点：Queue 键盘动作只在队列画布里有上下文，
    /// 侧栏导航的 Enter 才不会被「开始选中行」抢走。
    pub(crate) queue_focus: FocusHandle,
    /// 确认层的焦点陷阱容器；打开时把焦点移进来，关闭时还给原来的控件。
    pub(crate) confirm_focus: FocusHandle,
    /// 打开确认层之前焦点在哪儿（关闭后归还）。
    pub(crate) confirm_return: Option<FocusHandle>,
    /// 队列虚拟列表的滚动位置：切屏回来时不回到顶部。
    pub(crate) queue_scroll: VirtualListScrollHandle,
    /// 文稿虚拟列表的滚动位置。
    pub(crate) transcript_scroll: VirtualListScrollHandle,
    /// 历史列表的滚动位置：按天分组后行数可能上千，同样走虚拟列表。
    pub(crate) history_scroll: VirtualListScrollHandle,
    pub(crate) screen: crate::ui::Screen,
    /// 指南内部：首页 / 说明书。
    pub(crate) guide_page: crate::ui::guide::Page,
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
    /// 最近一次点「清空」的时间：有任务在跑时第二次点才真的清（≤ 4 秒内）。
    clear_confirm: Option<Instant>,
    /// 正在跑的转写进程（同一时刻只有一个）。
    /// 常驻模式（`serve`）：一条进程服务整个队列，模型留在显存里。
    serve: Option<crate::app::runner::ServeChild>,
    /// serve 进程的代号：每次起新进程 +1。旧进程晚到的 `ServeExited` 靠它丢掉。
    serve_gen: u64,
    /// 常驻进程里还驻留着哪些模型：`(asr, aligner)`（状态栏据此显示）。
    pub(crate) resident: (bool, bool),
    /// 队列跑空的时刻：满 [`RESIDENT_IDLE`] 就释放模型。
    serve_idle: Option<std::time::Instant>,
    /// `child` 属于哪一行。旧进程的 `Exited` 晚到时靠它识别并忽略。
    running_id: Option<String>,
    /// 当前进度：百分比 + 阶段标签。
    /// 正在跑的这一行该显示什么（`转写 3/12`、`打轴`、`准备中`）。
    ///
    /// 只存**现成的文字**：百分比是阶段计划里的位置，跟这一趟真正跑到哪
    /// 没有关系，界面上不再出现。
    pub(crate) progress: Option<String>,
    /// 最近一次成功落盘的那一份设置：放弃 = 回到它。
    ///
    /// 构造时直接取载入的那一份，保存成功后刷新；放弃只读取、不消费，
    /// 所以连续放弃多次仍然回到同一个基线（曾经用 `Option::take`，第二次
    /// 放弃就悄悄什么都没做）。
    settings_snapshot: Settings,
    /// 更新检查的当前状态（设置 → 系统 那个单按钮靠它决定文案与动作）。
    pub(crate) update: UpdateState,
    /// 有未保存改动。
    pub(crate) settings_dirty: bool,
    /// 设置屏单页滚动的拥有者；指南/说明书跳到某个设置块时用。
    pub(crate) settings_scroll: ScrollHandle,
    /// 说明书正文的滚动位置；左侧目录用它跳转。
    pub(crate) manual_scroll: ScrollHandle,
    /// 说明书「在设置中打开」的目标块（0 通用 / 1 输出 / 2 模型 / 3 系统）。
    pub(crate) settings_section: usize,
    /// 热词库（热词屏编辑的就是它）。
    pub(crate) hotwords: oneasr_core::HotwordStore,
    /// 热词有未保存改动。
    /// 热词是否有未保存改动。**由「当前库」与「最近一次成功落盘的那份」比较得出**，
    /// 不是「动过就为真」——只加又删、改了又改回原样，都不该点亮保存按钮。
    pub(crate) hotword_dirty: bool,
    /// 最近一次成功落盘（或启动时读到）的热词库，用来算 [`Self::hotword_dirty`]。
    hotwords_saved: oneasr_core::HotwordStore,
    /// 热词屏当前编辑的组。
    pub(crate) hotword_group: Option<String>,
    /// 正在改名的组 + 它的输入框。
    pub(crate) hotword_rename: Option<(String, Entity<gpui_kit::component::input::InputState>)>,
    /// 改名输入框的订阅（Enter 提交 / 失焦提交）。丢掉它订阅就失效了。
    rename_sub: Option<Subscription>,
    /// 「加词」输入框（Enter 提交，提交后收起）。
    pub(crate) hotword_new_word: Option<Entity<gpui_kit::component::input::InputState>>,
    word_sub: Option<Subscription>,
    /// 文稿屏里正在行内编辑的那一行：`(任务 id, 行下标, 输入框)`。
    pub(crate) transcript_edit: Option<(
        String,
        usize,
        Entity<gpui_kit::component::input::InputState>,
    )>,
    edit_sub: Option<Subscription>,
    /// 文稿屏竖向参考线：`None` = 跟随「字幕长度」设置，`Some(px)` = 本次会话
    /// 拖到的位置（不落盘：用户要的是「临时拖一下」，不是又一个配置项）。
    pub(crate) transcript_guide: Option<f32>,
    /// 一次拖动过程中的状态；`None` = 没在拖。
    pub(crate) transcript_guide_drag: Option<GuideDrag>,
    /// 正在下载的模型：key = 模型 id，值 = 百分比。
    ///
    /// 用 map 而不是单个 Option：契约 #45 要求**不同模型可并行**，同一个
    /// 模型重复点开始是幂等的（key 已在就不重复起）。
    pub(crate) downloading: std::collections::BTreeMap<String, u32>,
    /// 每个下载自己的取消句柄。
    download_cancel: std::collections::BTreeMap<String, oneasr_core::DownloadHandle>,
    /// 账本汇总（统计屏）。启动读一次，每完成一个任务重算。
    pub(crate) stats: oneasr_core::stats::StatsSummary,
    /// 统计屏上正被悬停的那一根柱子的读数（卡片右上角固定显示）。
    ///
    /// 放在 App 里而不是局部状态：读数在卡片标题行，柱子的 `on_hover`
    /// 回调与标题行不在同一个渲染闭包里。
    pub(crate) stats_hover: Option<StatsHover>,
    /// 本次会话完成的任务（最多 6 条，新的在前）。
    pub(crate) recent: Vec<RecentTask>,
    /// 统计屏：低数据时全年热力图默认折叠，用户点了才展开。
    /// 成功任务的本地历史（`{app_root}/history/*`，启动时扫一次）。
    pub(crate) history: Vec<crate::history::HistoryEntry>,
    /// 历史屏勾选的条目 id。
    pub(crate) history_checked: std::collections::BTreeSet<String>,
    /// 历史搜索框 + 当前查询串。
    pub(crate) history_search: Option<Entity<gpui_kit::component::input::InputState>>,
    history_sub: Option<Subscription>,
    history_query: String,
    /// 导出面板（None = 没在导出）。
    pub(crate) history_export: Option<HistoryExport>,
    /// 当前这一批的成败计数（None = 没在跑一批）。
    batch: Option<BatchState>,
    /// 需要用户明确回答一次的破坏性动作（退出守卫 / 美化 / 删热词组）。
    pub(crate) confirm: Option<Confirm>,
    /// 上一个 Done/Failed 之后是否已经推进过队列（防 Exited 重复推进）。
    advanced: bool,
    /// 当前这条任务的墙钟开始时间（账本要记处理耗时）。
    run_started: Option<std::time::Instant>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
}

/// 热词只接中文（core 的 `supports_hotwords` 是唯一判据）。
///
/// 换到别的语言时，原来绑的组必须自动解绑——否则行上会挂着一个“永远不生效”
/// 的热词组（契约 #10）。`bound` 按值传，调用方不用先 clone。
pub(crate) fn reconcile_hotword_group(
    hotwords: &oneasr_core::HotwordStore,
    language: &str,
    bound: Option<String>,
) -> Option<String> {
    if !oneasr_core::lang::supports_hotwords(language) {
        return None;
    }
    // 组带语言标签（#39）时，换到别的语言必须解绑；空标签 = 不限。
    bound.filter(|id| hotwords.group_matches_language(id, language))
}

/// 键盘行列导航：在当前队列里按 `delta` 移动选中行，两端回绕。
///
/// 纯函数，单测直接验；`None` 表示还没选中，按方向落到首行 / 末行。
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

/// 启动时落在哪一屏：首启且没带文件 → 指南；其余 → 队列。
/// 抽成纯函数，单测不用建窗口（契约 #79）。
/// 新文件进来后该不该把用户带回队列屏。
///
/// 在统计 / 设置 / 指南屏拖入（或“添加”）文件时，只有状态栏会多一句
/// “2 个任务 · 2 待处理”，屏幕还停在原地——用户会以为文件根本没进去
/// （2026-11-07 真机复现：停在统计屏，底部写着 2 个任务）。
/// 队列屏自己不需要跳（本来就在看队列）；一个都没加进来也别跳。
fn jumps_to_queue(screen: crate::ui::Screen, added: usize) -> bool {
    added > 0 && screen != crate::ui::Screen::Queue
}

fn first_screen(welcome_done: bool, opening_with_media: bool) -> crate::ui::Screen {
    if !welcome_done && !opening_with_media {
        crate::ui::Screen::Guide
    } else {
        crate::ui::Screen::Queue
    }
}

/// 某一行的**完整**门禁输入：全局设置 + 这一行绑定的热词组。
///
/// `Settings::can_start` 是 core 里唯一的判据；壳只负责把“这一行到底带不带热词”
/// 告诉它（契约 #25）。不带这一步，选了空词组的行会静默开跑，再在 CLI 里失败。
fn settings_for_row(
    settings: &Settings,
    hotwords: &oneasr_core::HotwordStore,
    task: &Task,
    lang: oneasr_core::i18n::UiLang,
) -> Settings {
    let mut row = settings.clone();
    // 语言也是行级参数：core 的 `check_hotword_ready` / 语言门禁都看 `settings.language`。
    row.language = task.language.clone();
    row.hotword_run = hotwords.resolve_run(task.hotword_group.as_deref(), &task.language, lang);
    row
}

/// 拖入的文件夹展开成文件（递归，深度上限 [`MAX_DROP_DEPTH`]）。
///
/// 只收 core 认得的媒体 / 文稿扩展名：不可接受的文件直接忽略，不报错（契约 #6）。
/// 目录项先按文件名排序，同一批导入的顺序不随文件系统变化（队列顺序 = 加入顺序）。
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

/// 设置读取的**失败**（不是自愈/迁移）：只有这两种情况才配一条常驻提示。
/// `normalize` 修了一个旧目录属于“修好了”，进日志即可，不该在启动时报警。
fn settings_load_failed(report: &oneasr_core::SettingsLoadReport) -> bool {
    report.read_error.is_some() || report.parse_error.is_some()
}

/// 热词库读取的失败；自愈/迁移同样只进日志。
fn hotword_load_failed(report: &oneasr_core::hotword::HotwordLoadReport) -> bool {
    report.read_error.is_some() || report.parse_error.is_some()
}

/// 把设置读取报告写成一行可贴进日志的事实（路径、是否读到、错在哪、修了什么）。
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

/// 热词库报告自带一行摘要（含迁移 / 读失败 / 解析失败 / 落盘失败 / 自愈）。
fn log_hotword_report(report: &oneasr_core::hotword::HotwordLoadReport) {
    if report.is_notable() {
        crate::crashlog::log_warn(format!("hotword load report: {}", report.summary()));
    }
}

/// 历史搜索词是否有效：空白不算，避免用户按了空格就看到“没有匹配”。
fn history_query_active(query: &str) -> bool {
    !query.trim().is_empty()
}

/// 放弃设置时把当前值恢复成基线。
///
/// 基线是 `&Settings`，只读不消费：调用方可以在同一个会话里连续放弃多次。
fn restore_saved_settings(current: &mut Settings, saved: &Settings) {
    *current = saved.clone();
}

impl OneAsrApp {
    pub(crate) fn new(cx: &mut Context<Self>, initial: Vec<PathBuf>) -> Self {
        let (settings, settings_report) = Settings::load_with_report();
        log_settings_report(&settings_report);
        // 界面语言先于任何窗口内容生效。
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
        let manual_scroll = ScrollHandle::new();

        // 首启（且不是带文件启动）：直接落在指南屏，而不是一个空队列（契约 #78）。
        let screen = first_screen(settings.welcome_done, !initial.is_empty());
        let mut app = Self {
            focus: cx.focus_handle(),
            queue_focus: cx.focus_handle(),
            confirm_focus: cx.focus_handle(),
            confirm_return: None,
            queue_scroll: VirtualListScrollHandle::new(),
            transcript_scroll: VirtualListScrollHandle::new(),
            history_scroll: VirtualListScrollHandle::new(),
            screen,
            guide_page: crate::ui::guide::Page::Home,
            tasks: Vec::new(),
            settings: settings.clone(),
            selected: None,
            picking: false,
            notice: startup_notice,
            undo: None,
            clear_confirm: None,
            running_id: None,
            serve: None,
            serve_gen: 0,
            resident: (false, false),
            serve_idle: None,
            progress: None,
            settings_snapshot: settings,
            update: UpdateState::Idle,
            settings_dirty: false,
            settings_scroll,
            manual_scroll,
            settings_section: 0,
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
            confirm: None,
            advanced: false,
            run_started: None,
            tx,
            rx,
        };
        // 启动即把能不能开跑的结论说出来：禁用按钮不该让人猜原因。
        // 设置读取失败的提示优先级更高——那是“配置去哪了”的答案，不能被
        // “模型未就绪”顶掉（模型状态在底栏已经说了一次）。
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

    /// 中断行的续跑点：读断点里的账本，不启动任务。
    fn resume_hint_for(task: &Task, settings: &Settings) -> Option<String> {
        let kind = if task.transcript.is_some() {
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
            // 只有母带：下一步是分段规划，报一个 0/0 没意义，就说"已转码"。
            return Some(crate::i18n::t(L::TASK_RESUME_CONVERTED).to_owned());
        }
        None
    }

    /// 队列落盘：只存未完成的行（已完成的在历史里，不从队列恢复）。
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

    /// 队列有结构性变化（增删、改语言/热词）或状态变化时落盘。
    fn save_queue(&self) {
        oneasr_core::task::save_index(&oneasr_core::paths::data_dir(), &self.queue_records());
    }

    /// 启动恢复：`running` 的行标成「中断」（可续跑），`queued` 退回待处理。
    ///
    /// 不做迁移、不自动开跑：只把列表放回来，用户自己点「继续」。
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
                // 不写 error：状态位已经写着「中断」，再往事实行塞一句就重复了。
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
                        // 托盘退出也是退出：有未保存/运行中时把窗口叫回来问一声。
                        let quit_now = this.update(cx, |this, cx| match this.close_guard() {
                            Some(confirm) => {
                                this.confirm = Some(confirm);
                                crate::tray::show_window(cx);
                                cx.notify();
                                false
                            }
                            None => {
                                crate::tray::shutdown();
                                cx.quit();
                                true
                            }
                        });
                        if quit_now.unwrap_or(true) {
                            break;
                        }
                    }
                    None => {}
                }

                // 托盘 tooltip 跟随当前阶段；内容没变时 tray 自己跳过。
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
                    // 常驻模型：队列空满 60 秒就卸载（期间来新任务会清掉这个时刻）。
                    if this.serve.is_some()
                        && this.running_id.is_none()
                        && this
                            .serve_idle
                            .is_some_and(|at| at.elapsed() >= RESIDENT_IDLE)
                    {
                        if let Some(serve) = this.serve.as_mut() {
                            serve.release();
                        }
                        this.serve_idle = None;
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
            Msg::Serve { generation, event } => self.apply_serve(generation, event, cx),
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
            Msg::DownloadDone { key, ok, message } => {
                self.downloading.remove(&key);
                self.download_cancel.remove(&key);
                self.notice = Some(if ok {
                    Notice::ok(message)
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
                // 目录归属交给 core：`set_asr_dir` / `set_aligner_dir` 会按
                // **当前激活的模型 id** 记账（契约 #43：每个尺寸各记一个），
                // 壳层只决定“这一下是给谁的”，不再自己拼 map。
                apply_dir_pick(&mut self.settings, target, path);
                self.settings_dirty = true;
                self.notice = Some(Notice::info(crate::i18n::t(L::PATH_UPDATED)));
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
                // 只在这一版正文没被换过时才落盘（断句是秒级的，期间可能重新读取）。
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

    /// 打开文件对话框（后台线程，rfd 会阻塞）。
    pub(crate) fn pick_files(&mut self, cx: &mut Context<Self>) {
        if self.picking {
            return;
        }
        self.picking = true;
        let tx = self.tx.clone();
        // 媒体与文稿同一个筛选器：用户一次多选同名媒体 + .txt/.srt，
        // `add_paths` 会按文件名主干自动配对，不用再点一步「文稿匹配」。
        let mut exts = oneasr_core::media::supported_exts();
        exts.extend_from_slice(oneasr_core::transcript::TRANSCRIPT_EXTS);
        let title = crate::i18n::t(L::ADD_FILE_TITLE);
        let filter = crate::i18n::t(L::ADD_FILE_FILTER);
        // `.detach()`：Task 掉进 `let _ =` 就被取消，对话框根本不会出现
        // （这正是「点添加没反应」的成因）。取消时也回一条空结果，
        // 让 `picking` 归位，不然第一次点过之后就再也打不开任何对话框。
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

    /// 把一批路径并进队列：媒体成行，**只有同一次拖入的文稿才配对**。
    ///
    /// 以前这里会去媒体所在目录里找同名 .txt / .srt 自动挂上 —— 用户拖一个
    /// 视频进来，旁边的草稿就被悄悄挂成了"文稿匹配"，那不是他要的结果。
    /// 现在配对只发生在两种显式情形：同一次拖入里同时有媒体与文稿（按文件名
    /// 主干配对），或者在某一行上点「加文稿」自己选。目录扫描不再做。
    pub(crate) fn add_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        // 文件夹先展开；只留下 core 认识的媒体 / 文稿（契约 #2 / #6）。
        let paths = expand_dropped_dirs(paths);
        let (media, scripts) = split_dropped(&paths);
        // 只跟**这一批**新加进来的行配对：队列里早就有同名媒体，也不该被
        // 单独拖进来的文稿静默挂上（HANDOFF 的“同一次拖入”规则）。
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
            // 新任务默认绑设置里的那个热词组（core 的 `new_task_group`）；
            // 语言不支持热词时不绑，免得挂一个永远不生效的绑定。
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
        // 同一次拖入里的文稿：按主干配给刚进来的那一行。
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
            // 不自动选中新行：选中只是高亮 + 文稿屏的当前对象，
            // 没点就不该替用户选（点空白处还能取消）。
            self.notice = Some(Notice::info(if paired > 0 {
                crate::i18n::script_paired(paired)
            } else {
                crate::i18n::tasks_added(added)
            }));
            // 但**必须让用户看见刚给的文件**（见 `jumps_to_queue`）。
            if jumps_to_queue(self.screen, added) {
                self.screen = crate::ui::Screen::Queue;
            }
            // 新加的行在列表末尾：滚过去，别让用户自己找。
            self.queue_scroll
                .scroll_to_item(self.tasks.len().saturating_sub(1), ScrollStrategy::Bottom);
        }
        self.save_queue();
        cx.notify();
    }

    /// 删一行：先整份拍下来，5 秒内「撤销」能连顺序与选中行一起还原。
    /// 运行中的行**先停后删**（契约 #13）：直接抽走数据会让子进程继续写产物，
    /// 下一次启动时产物和账本对不上。
    pub(crate) fn remove_task(&mut self, id: &str, cx: &mut Context<Self>) {
        let running = self
            .tasks
            .iter()
            .any(|t| t.id == id && t.status == TaskStatus::Processing);
        if running {
            // 先停这一行（队列里的下一条继续），快照记的是“未跑”状态。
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

    /// 有运行中任务时「清空」已经进入第二次确认窗口。
    pub(crate) fn clear_armed(&self) -> bool {
        self.clear_confirm
            .is_some_and(|at| at.elapsed() < CLEAR_CONFIRM_WINDOW)
    }

    /// 清空整个队列：有任务在跑时第一次点只是确认，第二次才真清（先停再清）。
    /// 两种情况都留 5 秒撤销，运行中的行先回待处理再快照（见 `halt_run`）。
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

    /// 杀掉当前进程、把所有在跑/排队的行收回待处理。不动 notice：调用方
    /// （停止 / 删行 / 清空）各自决定要说哪句事实。
    /// 有没有任务在跑。
    ///
    /// **只能看 `running_id`**：常驻模式下子进程是整批共用的，`child` 一直是
    /// `None`；拿它当闸门会让第二条任务直接开跑（2026-11-18 用户撞到：点了
    /// 开始，两条同时变成"处理中"）。
    fn run_in_flight(&self) -> bool {
        self.running_id.is_some()
    }

    fn halt_run(&mut self) {
        // 立即停：杀掉引擎进程，当前分块丢弃（与单行「停止」同一语义）。
        if let Some(mut serve) = self.serve.take() {
            self.serve_gen += 1;
            serve.kill();
        }
        self.running_id = None;
        self.resident = (false, false);
        self.serve_idle = None;
        for t in &mut self.tasks {
            if matches!(t.status, TaskStatus::Processing | TaskStatus::Queued) {
                t.status = TaskStatus::Pending;
                t.queue_seq = None;
            }
        }
        self.progress = None;
        // 停下来的这一轮不再累计汇总：下一次开始是一批新的。
        self.batch = None;
        self.advanced = true;
        self.save_queue();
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

    /// 点列表空白处：取消选中。选中只是文稿屏的当前对象，不是“必须有一个”。
    pub(crate) fn clear_selection(&mut self, cx: &mut Context<Self>) {
        if self.selected.is_some() {
            self.selected = None;
            cx.notify();
        }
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

    /// 热词粗转模型（SenseVoiceSmall）的就绪状态：热词屏的提示条与设置屏的下载行共用。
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

    /// 统一切屏：侧栏点击与全局快捷键走同一条路，屏幕自己的“进入准备”只写一份。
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
                // 常驻输入框：进屏就准备好，不用先点「加词」。
                self.ensure_hotword_input(window, cx);
            }
            crate::ui::Screen::History => self.ensure_history_search(window, cx),
            _ => {}
        }
        cx.notify();
    }

    /// 指南子页返回上一层；首页再返回就什么都不做。
    pub(crate) fn guide_back(&mut self, cx: &mut Context<Self>) {
        let parent = self.guide_page.parent();
        if parent != self.guide_page {
            self.guide_page = parent;
            cx.notify();
        }
    }

    /// 回队列（文稿屏的返回）。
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

    /// Enter：选中行在跑 / 排队 → 停止；其余 → 开始。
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

    /// 首启引导完成 / 跳过：`welcome_done` 落盘后不再自动出现（契约 #79）。
    /// 落盘失败就把内存里的标记改回去——否则这次进来不再弹，下次重启又弹，
    /// 用户会以为“跳过没生效”。
    pub(crate) fn finish_welcome(&mut self, cx: &mut Context<Self>) {
        self.settings.welcome_done = true;
        match self.settings.save() {
            Ok(_) => {
                self.screen = crate::ui::Screen::Queue;
                self.notice = Some(Notice::ok(crate::i18n::t(L::WELCOME_DONE)));
            }
            Err(err) => {
                self.settings.welcome_done = false;
                self.notice = Some(Notice::error(err));
            }
        }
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
        // 「全部开始」的语义是**按列表顺序**跑：先把所有待处理 + 排队中的行
        // 按列表顺序重新编号（之前手动排队的行也一起重排），再启动最上面那条。
        // 「全部开始」= 把待处理行全部站进队列（按列表顺序编号），再开队头。
        assign_queue_positions(&mut self.tasks, true);
        if !self.run_in_flight()
            && let Some(first) = self
                .tasks
                .iter()
                .filter(|t| t.status == TaskStatus::Queued)
                .min_by_key(|t| t.queue_seq.unwrap_or(u64::MAX))
                .map(|t| t.id.clone())
        {
            // 直接开跑：跳过 `start_task` 的"有排队就排队"判断，否则队头
            // 又会被塞回队尾（它此刻本身就是 Queued）。
            self.spawn_task(&first, cx);
        }
        self.save_queue();
        cx.notify();
    }

    /// 在系统文件管理器里打开某个角色的模型目录（契约 #47）。
    pub(crate) fn open_model_folder(&mut self, target: DirTarget, cx: &mut Context<Self>) {
        let dir = match target {
            DirTarget::Asr => self.settings.asr_model_dir.clone(),
            DirTarget::Aligner => self.settings.aligner_model_dir.clone(),
            DirTarget::SenseVoice => self.settings.resolved_sensevoice_model_dir(),
            DirTarget::Output => self.settings.resolved_output_dir(),
        };
        if let Err(err) = crate::shell::open_dir(&dir) {
            self.notice = Some(Notice::error(err));
        }
        cx.notify();
    }

    /// 改某一行的语言（每行独立，之后新任务仍用设置里的默认值）。
    pub(crate) fn set_language(&mut self, id: &str, lang: &str, cx: &mut Context<Self>) {
        if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
            t.language = lang.to_owned();
            // 换到不支持热词的语言：失效的绑定自动清掉（契约 #10）。
            t.hotword_group =
                reconcile_hotword_group(&self.hotwords, &t.language, t.hotword_group.clone());
        }
        self.save_queue();
        cx.notify();
    }

    /// 改某一行绑定的热词组（`None` = 这一行不用热词）。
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

    /// 把这一行的语言 / 热词组套到其它行（跳过运行中的行）。
    /// 把这一行的语言套到其它行（语言菜单最后一项）。
    ///
    /// 只套语言：菜单里的「应用整行参数」其实只有语言这一项，套完再按新语言
    /// 重新绑定或解绑热词组，免得别的语言上挂着一个永不生效的组。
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

    /// 给某一行挂文稿（读文件 → 解析成一行一条字幕 → 存进暂存）。
    /// 挂文稿会替换整份暂存：正在编辑的那一行坐标已失效，先收起来。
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

    /// 「美化」会改写用户手上的正文：先问一次，再说怎么改。
    ///
    /// 这不是多余的一步——它会吃掉逗号/句号，点保存就写回源文件。
    pub(crate) fn request_polish(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.confirm.is_some() {
            return;
        }
        if self
            .tasks
            .iter()
            .find(|t| t.id == id)
            .and_then(|t| t.script())
            .is_none()
        {
            return;
        }
        self.confirm = Some(Confirm {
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
        });
        cx.notify();
    }

    /// 整稿美化：标点、全半角、中英之间加空格，不改行。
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

    /// 重新读取：丢掉暂存改动，回到文件里的样子。
    ///
    /// 有未保存的编辑时先确认——这个动作会直接丢掉用户刚改的内容，
    /// 不能只靠一个没有文案的刷新图标就静默执行。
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

    /// 实际重读；确认弹窗和「没有改动」两条路共用。
    fn reread_transcript_now(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some((path, is_output)) = self.tasks.iter().find(|t| t.id == id).and_then(|t| {
            let path = t.script()?.path.clone()?;
            Some((
                path.clone(),
                t.output_file.as_deref() == Some(path.as_path()),
            ))
        }) else {
            return;
        };
        match oneasr_core::transcript::read_transcript(&path) {
            Ok(parsed) => {
                let staged = crate::app::task::StagedTranscript::from_core(&parsed, Some(path));
                if let Some(task) = self.tasks.iter_mut().find(|t| t.id == id) {
                    if is_output {
                        task.output_transcript = Some(staged);
                    } else {
                        task.transcript = Some(staged);
                    }
                }
            }
            Err(err) => self.notice = Some(Notice::error(err.to_string())),
        }
        cx.notify();
    }

    /// 开始行内编辑某一行（契约 #34）：排队/运行中的文稿直接拒，理由说清楚。
    pub(crate) fn begin_edit_transcript_line(
        &mut self,
        id: &str,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // 切到另一行前先把上一行提交掉。旧实现直接换掉 `transcript_edit`，
        // 输入框里的文字随旧 state 一起被丢掉（2026-11-14 复现）。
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

    /// 提交行内编辑：空字符串也算一次真实的修改（清空这一行），不偷偷删行。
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

    /// 把文稿写回源文件（锁定态拒绝）：`.txt` 直写，`.srt` 保留原时间码。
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

    /// 启动即跑第一条（--run）。
    pub(crate) fn run_first(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.tasks.first().map(|t| t.id.clone()) {
            self.start_task(&id, cx);
        }
    }

    /// 全局门禁（不看某一行的热词绑定）：用在“全部开始”前的快速预检。
    pub(crate) fn start_blocker(&self) -> Option<String> {
        self.settings.can_start().err()
    }

    /// 这一行现在能不能开始：先叠上它自己的热词组，再问 core 的同一个判据。
    pub(crate) fn start_blocker_for(&self, task: &Task) -> Option<String> {
        let mut row = settings_for_row(
            &self.settings,
            &self.hotwords,
            task,
            oneasr_core::i18n::ui_lang(),
        );
        if task.transcript.is_some() {
            // 文稿模式走 align，固定 CTC；与 CLI 的门禁同一条判据。
            row.select_aligner_model(oneasr_core::ModelId::OmniAsrCtc300M);
            row.can_start_transcript().err()
        } else {
            row.can_start().err()
        }
    }

    /// 开始一行：空闲就直接起进程，已经有任务在跑就排队。
    pub(crate) fn start_task(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(row) = self.tasks.iter().find(|t| t.id == id).cloned() else {
            return;
        };
        // 跑的就是屏幕上这一份：文稿有未保存编辑时先落盘。
        // 写不进去就不开始——静默用旧稿比报错更难发现（走查 P1-1）。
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
        // 一批从第一条开始算；start_all 连续调用时只开一次。
        self.batch.get_or_insert(BatchState::default());
        // 已经有任务在跑、或已经有人在排队：新点的一律排到队尾，
        // 不能因为"此刻没有运行"就插队到先前排好的行前面。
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

    /// 把一行交给引擎：进程不在就起一个，在就直接下发任务。
    ///
    /// **模型生命周期与任务执行分开**：这里只负责"把任务送进去"，加载/复用
    /// 由 `serve` 里的 provider 决定（有就用、没有就加载）；卸载由释放策略决定
    /// （见 `release_after_task`），不写在任务流程里。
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
        if self.serve.is_none() {
            self.serve_gen += 1;
            match crate::app::runner::spawn_serve(&cli, self.serve_gen, self.tx.clone()) {
                Ok(serve) => self.serve = Some(serve),
                Err(err) => {
                    self.running_id = None;
                    self.tasks[index].status = TaskStatus::Error;
                    self.tasks[index].error = Some(err.to_string());
                    self.notice = Some(Notice::error(crate::i18n::start_failed(&err.to_string())));
                    cx.notify();
                    return;
                }
            }
        }
        let Some(serve) = self.serve.as_mut() else {
            return;
        };
        let args = crate::app::runner::build_args(&self.settings, &task, &app_root);
        serve.run(&args);
        self.running_id = Some(id.to_owned());
        self.advanced = false;
        self.run_started = Some(std::time::Instant::now());
        self.progress = Some(crate::i18n::t(L::TASK_PREPARING).to_owned());
        self.serve_idle = None;
        self.tasks[index].status = TaskStatus::Processing;
        // 一旦真的开跑，中断提示就该让位给真实进度（否则行上一直挂着
        // 「中断 · 转写 1/27」，而状态栏已经在 13/27）。
        self.tasks[index].interrupted = false;
        self.tasks[index].resume_hint = None;
        self.tasks[index].error = None;
        self.tasks[index].timing = None;
        self.tasks[index].output_transcript = None;
        self.tasks[index].queue_seq = None;
        self.save_queue();
        cx.notify();
    }

    /// 释放策略——**唯一**决定"什么时候卸载模型"的地方。
    ///
    /// - 常驻关：每跑完一条就释放（等价于以前的"一条任务一个进程"，但不再
    ///   反复起进程）；
    /// - 常驻开：什么都不做，交给队列空 + 60 秒的空闲计时。
    fn release_after_task(&mut self) {
        if self.settings.resident_models {
            return;
        }
        if let Some(serve) = self.serve.as_mut() {
            serve.release();
        }
        self.resident = (false, false);
    }

    /// 取消全部：把所有在跑/排队的行收回待处理，一句通知收尾（契约 #22）。
    pub(crate) fn stop_all(&mut self, cx: &mut Context<Self>) {
        self.halt_run();
        self.notice = Some(Notice::info(crate::i18n::t(L::TASK_CANCELLED)));
        cx.notify();
    }

    /// 停掉**这一行**：运行中只杀自己的进程，排队中的只撤下自己的排队。
    ///
    /// 排队行不能跟着一起停（用户 2026-11-07 明确要求）；要停全部用「全部停止」。
    pub(crate) fn stop_task(&mut self, id: &str, cx: &mut Context<Self>) {
        let status = self.tasks.iter().find(|t| t.id == id).map(|t| t.status);
        match status {
            Some(TaskStatus::Processing) => {
                // 立即停：杀掉引擎进程，正在算的那一块直接丢弃（已提交的块留在
                // 断点里，下次续跑从下一个缺口开始）。协作式取消要等当前分块
                // 算完（4–5 s），用户点停止时不该等——2026-11-18 明确要求。
                //
                // 代价说清楚：进程一死，常驻的模型也没了，下一条任务要重新加载。
                if let Some(mut serve) = self.serve.take() {
                    self.serve_gen += 1; // 作废旧进程：它晚到的 Exited 不算数
                    serve.kill();
                }
                self.running_id = None;
                self.progress = None;
                self.resident = (false, false);
                self.serve_idle = None;
                if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
                    t.status = TaskStatus::Pending;
                    t.queue_seq = None;
                }
                self.finish_child(cx);
                self.notice = Some(Notice::info(crate::i18n::t(L::TASK_CANCELLED)));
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
        event: crate::app::runner::RunEvent,
        cx: &mut Context<Self>,
    ) {
        use crate::app::runner::RunEvent;
        // 旧进程的事件可能在新进程启动后才到：只认“当前这一行”的事件，
        // 否则一个晚到的 Exited 会把刚起的下一个任务等死/跳掉。
        if !is_current_run(self.running_id.as_deref(), &id) {
            return;
        }
        match event {
            RunEvent::Stage { label, chunk } => {
                self.progress = Some(crate::app::runner::stage_text(&label, chunk));
            }
            // `timing` / `total` 在 `done` 之前到达：先累进任务，完成时行上就能
            // 直接显示总用时，悬停看每阶段（契约 #17）。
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
                let elapsed = self
                    .run_started
                    .map(|t| t.elapsed().as_secs_f64())
                    .unwrap_or(0.0);
                if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
                    t.status = TaskStatus::Done;
                    t.output_file = output.clone();
                }
                // 产物读回文稿屏：转完就能看到内容，不用再“导入”一次。
                if let Some(path) = output.as_deref()
                    && let Ok(parsed) = oneasr_core::transcript::read_transcript(path)
                    && let Some(task) = self.tasks.iter_mut().find(|t| t.id == id)
                {
                    task.output_transcript = Some(crate::app::task::StagedTranscript::from_core(
                        &parsed,
                        Some(path.to_path_buf()),
                    ));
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
                    // 用户按的取消：行退回「待处理」，不是失败（也不进统计）。
                    if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
                        t.status = TaskStatus::Pending;
                        t.queue_seq = None;
                        t.error = None;
                    }
                    self.notice = Some(Notice::info(crate::i18n::t(L::TASK_CANCELLED)));
                    self.finish_child(cx);
                    return;
                }
                if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
                    t.status = TaskStatus::Error;
                    t.error = Some(message.clone());
                }
                self.beep(crate::sfx::Sfx::Reminder);
                self.notice = Some(Notice::error(message));
                let elapsed = self
                    .run_started
                    .map(|t| t.elapsed().as_secs_f64())
                    .unwrap_or(0.0);
                if let Some(batch) = self.batch.as_mut() {
                    batch.err += 1;
                    batch.process_sec += elapsed;
                }
                self.record_stats(&id, false, None);
                self.reload_stats();
                self.finish_child(cx);
            }
            RunEvent::Resident { .. } | RunEvent::Ready | RunEvent::ServeExited => {}
        }
        cx.notify();
    }

    /// 常驻引擎的事件：驻留状态自己留，其余转给"当前在跑的那一行"。
    fn apply_serve(
        &mut self,
        generation: u64,
        event: crate::app::runner::RunEvent,
        cx: &mut Context<Self>,
    ) {
        use crate::app::runner::RunEvent;
        // 旧 serve 进程的"尾巴"：它已经被停止/替换，这些事件不属于当前任务。
        if generation != self.serve_gen {
            return;
        }
        match event {
            RunEvent::Resident { asr, aligner } => {
                self.resident = (asr, aligner);
                cx.notify();
            }
            RunEvent::Ready => {}
            RunEvent::ServeExited => {
                let was_running = self.running_id.clone();
                self.serve = None;
                self.resident = (false, false);
                self.serve_idle = None;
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
            other => {
                if let Some(id) = self.running_id.clone() {
                    self.apply_run(id, other, cx);
                }
            }
        }
    }

    /// 收尾：清进程、清进度，然后启动队列里的下一个。
    fn finish_child(&mut self, cx: &mut Context<Self>) {
        // 常驻进程不收：模型还在显存里，下一条任务直接复用。
        self.running_id = None;
        self.progress = None;
        let next = self
            .tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Queued)
            .min_by_key(|t| t.queue_seq.unwrap_or(u64::MAX))
            .map(|t| t.id.clone());
        // 释放策略：非常驻模式在这里把模型放掉，下一条任务重新加载
        // （与"一条任务一个进程"的旧行为等价，但不再反复起进程）。
        self.release_after_task();
        if let Some(next) = next {
            self.spawn_task(&next, cx);
        } else if let Some(batch) = self.batch.take() {
            // 整批跑完才给一句汇总，不按行各提示一次（旧版 Electron 的 batch_summary）。
            if batch.ok + batch.err > 0 {
                let saved = batch_saved_sec(batch.media_sec, batch.process_sec);
                self.notice = Some(Notice::ok(crate::i18n::batch_summary(
                    &crate::i18n::duration_s(saved.round() as u64),
                    batch.ok + batch.err,
                    batch.ok,
                    batch.err,
                )));
            }
        }
        // 队列空了：常驻模型开始倒计时（60 秒内来新任务就接着用）。
        if self.running_id.is_none() && self.serve.is_some() {
            self.serve_idle.get_or_insert_with(std::time::Instant::now);
        }
        self.save_queue();
    }
}

impl Drop for OneAsrApp {
    /// 退出时把常驻进程带走：模型在显存里，不关就留到下次开机。
    fn drop(&mut self) {
        if let Some(serve) = self.serve.as_mut() {
            serve.kill();
        }
    }
}

/// 按**列表顺序**重排待处理 / 排队中的行：`队列 0,1,2…`。
///
/// 「全部开始」按下时用它，保证跑的顺序和眼睛看到的顺序一致——否则先前
/// 手动点过「开始」的行会带着旧序号排在前面，列表上却看着在后面。
fn assign_queue_positions(tasks: &mut [crate::app::task::Task], mark_queued: bool) {
    let mut next = 0u64;
    for task in tasks.iter_mut() {
        if matches!(task.status, TaskStatus::Pending | TaskStatus::Queued) {
            task.queue_seq = Some(next);
            if mark_queued {
                // 已经有任务在跑：这些行先站进队列（`finish_child` 只挑 Queued），
                // 否则它们会带着序号停在「待处理」，永远轮不到。
                task.status = TaskStatus::Queued;
            }
            next += 1;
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
    use super::OneAsrApp;
    use super::model_download_key;
    use super::settings_for_row;
    use super::{Notice, NoticeKind};
    use super::{
        UNDO_WINDOW, UndoKind, broken_text, expand_dropped_dirs, first_screen,
        history_query_active, hotword_load_failed, hotwords_need_save, is_current_run,
        jumps_to_queue, next_selection, reconcile_hotword_group, restore_saved_settings,
        script_target, settings_load_failed, snapshot_before_destructive, split_dropped, stem_key,
    };
    use crate::app::task::{Task, TaskStatus};
    use crate::ui::Screen;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    /// 「全部开始」按列表顺序重排：先前手动排队的行也跟着列表位置走。
    #[test]
    fn assign_queue_positions_follows_the_list_order() {
        use super::assign_queue_positions;
        let mut tasks = vec![task("a.wav"), task("b.wav"), task("c.wav")];
        // 中间那行先前被手动排过队（旧序号最大），列表顺序仍是 a,b,c。
        tasks[1].status = TaskStatus::Queued;
        tasks[1].queue_seq = Some(9);
        assign_queue_positions(&mut tasks, false);
        assert_eq!(
            tasks.iter().map(|t| t.queue_seq).collect::<Vec<_>>(),
            vec![Some(0), Some(1), Some(2)]
        );
        // 运行中按「全部开始」：待处理的行必须一起站进队列，否则轮不到。
        tasks[0].queue_seq = None;
        assign_queue_positions(&mut tasks, true);
        assert!(tasks.iter().all(|t| t.status == TaskStatus::Queued));
    }

    fn task(name: &str) -> Task {
        let mut task = Task::from_path(PathBuf::from(name), "zh");
        task.id = name.to_owned();
        task
    }

    /// 在别的屏拖入文件必须跳回队列，否则用户看不见自己刚给的文件。
    /// 断骨：把 `jumps_to_queue` 的 `screen != Queue` 改成 `true`，
    /// 第二个断言（队列屏不该跳）会红。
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

    /// 选目录要按“当前激活的模型”记账：每个 ASR 尺寸各记一个，换回来要恢复。
    /// 断骨：把 `apply_dir_pick` 的 Asr 分支改回只写 `asr_model_dir`（旧实现），
    /// 第二段里「切回 0.6B 目录还在」的断言会变红。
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

        // 换到另一个尺寸：它还没被挑过，所以仍是安装布局；再挑一个，两份都得在。
        s.select_asr_model(large);
        let large_dir = PathBuf::from("D:/models/asr-1.7b");
        apply_dir_pick(&mut s, DirTarget::Asr, large_dir.clone());
        assert_eq!(
            s.asr_dir_for(small),
            small_dir,
            "换尺寸后上一个尺寸的目录丢了"
        );
        assert_eq!(s.asr_dir_for(large), large_dir);
        // 切回去必须恢复该尺寸自己的选择，而不是布局默认。
        s.select_asr_model(small);
        assert_eq!(s.asr_model_dir, small_dir);

        // 对齐器是同一条规则（两处都修，不留一半）。
        let align = oneasr_core::ModelId::QwenAlignUltra;
        s.select_aligner_model(align);
        let align_dir = PathBuf::from("D:/models/align");
        apply_dir_pick(&mut s, DirTarget::Aligner, align_dir.clone());
        assert_eq!(s.aligner_dir_for(align), align_dir);
    }

    /// 清空只在“会中断正在跑的东西”时才要第二声点（契约 #14）。
    /// 断骨：把 `clear_needs_confirm` 改成只看 Processing（漏掉 Queued），
    /// 第二段断言会红——排队中的行也是用户的期待，不能悄悄清掉。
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

    /// 换语言后失效的热词绑定必须自动清掉；带语言标签的组按标签过滤，
    /// 而**非中文行一律清空**（热词只服务中文，2026-11-14）。
    /// 断骨：把 `reconcile_hotword_group` 里的 `supports_hotwords` 门禁去掉，
    /// 「英文行不该保留任何热词绑定」那条变红。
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
        // 英文行一律不保留热词绑定（热词只服务中文，2026-11-14）：连「不限」组也清掉，
        // 否则界面上会挂着一个永远不会生效的 chip。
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

    /// 拖文件夹要递归展开，只留媒体与文稿；别的扩展名静静忽略（契约 #2 / #6）。
    /// 断骨：把 `expand_dropped_dirs` 改成直接返回入参，嵌套的 `a.txt` 就不会出现。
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

    /// 首启落指南屏、且只自动落一次；带文件启动不被引导挡住（契约 #78 / #79）。
    /// 断骨：把 `first_screen` 改成恒 `Queue`，第一条断言变红。
    #[test]
    fn first_launch_opens_the_guide_once() {
        use crate::ui::Screen;
        assert_eq!(first_screen(false, false), Screen::Guide);
        assert_eq!(first_screen(true, false), Screen::Queue);
        assert_eq!(
            first_screen(false, true),
            Screen::Queue,
            "带文件启动不该被引导挡住"
        );
    }

    /// 行级门禁要把这一行绑的热词组交给 core：空词组必须挡开始，非热词语言不挡。
    /// 断骨：把 `settings_for_row` 改成直接返回 `settings.clone()`，第一条断言变红。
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

    /// 下载键按模型而不是按角色：换尺寸后旧的下载不会被误认为“这个角色在忙”。
    /// 断骨：把 `model_download_key` 改成返回角色名（"asr"），第二条断言变红。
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

    /// 批量粘贴：中英文逗号 + 换行都切；重复词跳过；空输入不动词表。
    /// 断骨：把分隔符里的 `'，'` 删掉，中文逗号那段会变成一个词而不是两个。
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

    /// 状态栏只放短句；“复制”要拿到完整原文（路径、缺了哪些文件）。
    #[test]
    fn notice_copy_uses_the_full_detail() {
        let notice = Notice::warn("模型不完整").with_detail("语音识别模型文件不完整：D:/m");
        assert_eq!(notice.copy_text(), "语音识别模型文件不完整：D:/m");
        let plain = Notice::warn("热词组还没有词");
        assert_eq!(plain.copy_text(), "热词组还没有词");
    }

    /// 导出结果提示要常驻：3 秒就消失会让用户以为没导出成功。
    #[test]
    fn export_notice_stays_until_the_next_one() {
        assert!(!Notice::transient(NoticeKind::Ok, true));
        assert!(Notice::transient(NoticeKind::Ok, false));
        assert!(!Notice::transient(NoticeKind::Warn, false));
    }

    /// 旧进程晚到的 Exited 必须被忽略；当前进程的事件才推进队列。
    /// 断骨：把 `is_current_run` 改成恒 true，第一条断言变红。
    #[test]
    fn stale_run_events_are_ignored() {
        assert!(!is_current_run(None, "t1"));
        assert!(
            !is_current_run(Some("t2"), "t1"),
            "旧进程的事件不能推进新任务"
        );
        assert!(is_current_run(Some("t1"), "t1"));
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

    /// 键盘行列导航：首尾回绕；空队列没有选中。
    #[test]
    fn keyboard_selection_wraps_and_handles_empty() {
        assert_eq!(next_selection(None, 3, 1), Some(0));
        assert_eq!(next_selection(None, 3, -1), Some(2));
        assert_eq!(next_selection(Some(0), 3, 1), Some(1));
        assert_eq!(next_selection(Some(2), 3, 1), Some(0));
        assert_eq!(next_selection(Some(0), 3, -1), Some(2));
        assert_eq!(next_selection(Some(1), 0, 1), None);
    }

    /// #64：只有“读不了 / 解析不了”才在启动时报警；normalize 的目录自愈与
    /// 旧配置迁移只是日志事实，不能把设置屏变成常驻错误。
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

    /// 热词的「未保存」要按**内容**算，不按「动过」算。
    ///
    /// 断骨：把 `hotwords_need_save` 改成 `true`，前四条全红——状态栏会一直挂着
    /// 「有未保存的改动」，哪怕用户只是加了个词又删掉。
    #[test]
    fn hotword_dirty_follows_content_not_history() {
        use oneasr_core::HotwordStore;
        let saved = HotwordStore::default();

        // 1) 加一个词 → 脏
        let mut added = saved.clone();
        added.groups[0].words = "北京".to_string();
        assert!(hotwords_need_save(&saved, &added), "加了词就该提示保存");

        // 2) 再加一个又删掉，回到原样 → 不脏
        let mut round_trip = saved.clone();
        round_trip.groups[0].words = "北京".to_string();
        round_trip.groups[0].words = String::new();
        assert!(
            !hotwords_need_save(&saved, &round_trip),
            "只加又删，内容没变，不该提示保存"
        );

        // 3) 改名又改回来 → 不脏
        let mut renamed = saved.clone();
        renamed.groups[0].name = "临时".to_string();
        renamed.groups[0].name = String::new();
        assert!(
            !hotwords_need_save(&saved, &renamed),
            "改名又改回，不该提示保存"
        );

        // 4) 切适用语言又切回、开默认组开关又关回 → 不脏
        let mut toggled = saved.clone();
        toggled.groups[0].language = "zh".to_string();
        toggled.groups[0].language = String::new();
        toggled.default_group_enabled = true;
        toggled.default_group_enabled = false;
        assert!(
            !hotwords_need_save(&saved, &toggled),
            "开关来回切回原样，不该提示保存"
        );

        // 5) 真的改了（词条不同）→ 脏
        let mut real = saved.clone();
        real.groups[0].words = "上海".to_string();
        assert!(hotwords_need_save(&saved, &real));
    }

    /// 放弃设置的基线不能消费：连续两次「改 → 放弃」都要回到同一份。
    /// 断骨：把 `restore_saved_settings` 改成 take/消费语义，第二次断言变红。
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

    /// 纯空白不是搜索词：否则只按一个空格就会看到“没有匹配”。
    #[test]
    fn blank_history_search_is_not_an_active_query() {
        assert!(!history_query_active(""));
        assert!(!history_query_active("   	"));
        assert!(history_query_active("sample"));
    }
}

/// 这条事件是不是当前这个进程发出的。
///
/// 停止/完成后紧接着启动下一个时，旧进程的 `Exited` 可能晚到；靠 `running_id`
/// 分辨，晚到的旧事件不能再去推进队列（否则会把新任务等死或跳掉）。
fn is_current_run(running: Option<&str>, id: &str) -> bool {
    running == Some(id)
}

/// 能下载的模型角色。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadTarget {
    Asr,
    Aligner,
    SenseVoice,
}

/// 历史导出面板：可选格式（并集）与当前勾选的格式。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HistoryExport {
    pub(crate) formats: std::collections::BTreeSet<String>,
    pub(crate) available: std::collections::BTreeSet<String>,
}

/// 设置屏里能选目录的四个位置。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirTarget {
    Asr,
    Aligner,
    SenseVoice,
    Output,
}

impl DirTarget {
    pub fn label(self) -> &'static str {
        match self {
            DirTarget::Asr => crate::i18n::t(L::S_ASR_DIR),
            DirTarget::Aligner => crate::i18n::t(L::S_ALIGN_DIR),
            DirTarget::SenseVoice => crate::i18n::t(L::S_SENSEVOICE_DIR),
            DirTarget::Output => crate::i18n::t(L::S_OUTPUT_DIR),
        }
    }
}

/// 把一个“选目录”的结果落进设置（纯函数，单测直接走这条路径）。
///
/// ASR / 对齐器用 core 的 `set_*_dir`：它们按**当前激活的模型 id** 记进
/// `asr_dirs` / `aligner_dirs`，并把“布局默认目录”从表里删掉（默认值每次从数据目录
/// 重算，存进去反而把本机绝对路径钉死）。壳层以前自己 insert，key 拿不到就整条丢掉，
/// 换尺寸后用户挑的目录会静默消失。
fn apply_dir_pick(settings: &mut Settings, target: DirTarget, path: PathBuf) {
    match target {
        DirTarget::Asr => {
            settings.set_asr_dir(path);
        }
        DirTarget::Aligner => {
            settings.set_aligner_dir(path);
        }
        DirTarget::SenseVoice => settings.sensevoice_model_dir = path,
        DirTarget::Output => {
            settings.output_dir = path;
            settings.save_next_to_source = false;
        }
    }
}

/// 下载的幂等键 = **模型 id**，不是角色：不同模型可并行、同模型重复点无效（契约 #45）。
fn model_download_key(settings: &Settings, which: DownloadTarget) -> String {
    match which {
        DownloadTarget::Asr => settings.asr_model.clone(),
        DownloadTarget::Aligner => settings.aligner_model.clone(),
        DownloadTarget::SenseVoice => oneasr_core::ModelId::SenseVoiceSmall.as_str().to_owned(),
    }
}

impl OneAsrApp {
    /// 复制配置文件路径到剪贴板。
    pub(crate) fn copy_config_path(&mut self, cx: &mut Context<Self>) {
        let path = oneasr_core::paths::settings_path().display().to_string();
        cx.write_to_clipboard(ClipboardItem::new_string(path));
        self.notice = Some(Notice::ok(crate::i18n::t(L::PATH_COPIED)));
        cx.notify();
    }

    /// 检查更新：后台问一次 GitHub，结果走 [`Msg::UpdateChecked`] 回来。
    ///
    /// 产品口径：**只检查**，不下载、不安装；发现新版本也只是把用户引到
    /// release 页。点击是唯一的触发点（启动时不联网），所以这里不排队、
    /// 不缓存：正在查的时候再点直接忽略（按钮此时也是禁用的）。
    pub(crate) fn check_update(&mut self, cx: &mut Context<Self>) {
        if self.update == UpdateState::Checking {
            return;
        }
        self.update = UpdateState::Checking;
        cx.notify();
        let tx = self.tx.clone();
        // `.detach()`：Task 掉进 `let _ =` 就等于取消（与 pick_files 同一个坑）。
        cx.background_executor()
            .spawn(async move {
                let result = oneasr_core::update::check_latest(env!("CARGO_PKG_VERSION"));
                let _ = tx.send(Msg::UpdateChecked(result));
            })
            .detach();
    }

    /// 打开 release 页（「下载」按钮）：不在应用里下载，交给默认浏览器。
    pub(crate) fn open_release_page(&mut self, url: &str, cx: &mut Context<Self>) {
        if let Err(err) = crate::shell::open_url(url) {
            self.notice = Some(Notice::error(err));
        }
        cx.notify();
    }

    /// 任务日志的三个动作（契约 #74）：打开、定位、清空。
    ///
    /// 日志就是那份 `oneasr-error.log`（任务失败与崩溃都并进来），路径只有一个出处，
    /// 界面不自己拼 `/logs` 目录。
    pub(crate) fn open_task_log(&mut self, cx: &mut Context<Self>) {
        let path = crate::crashlog::log_path();
        if let Err(err) = crate::shell::open_path(&path) {
            self.notice = Some(Notice::error(err));
        }
        cx.notify();
    }

    pub(crate) fn reveal_task_log(&mut self, cx: &mut Context<Self>) {
        let path = crate::crashlog::log_path();
        let _ = crate::shell::open_containing_folder(&path);
        cx.notify();
    }

    /// 清空日志前问一次：这是本地排障记录，截断就回不来了。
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

    /// 复制某一行的错误原因（契约 #75：路径之外的文本也要能复制）。
    pub(crate) fn copy_task_error(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(error) = self
            .tasks
            .iter()
            .find(|t| t.id == id)
            .and_then(|t| t.error.clone())
        else {
            self.notice = Some(Notice::warn(crate::i18n::t(L::TASK_NO_ERROR)));
            cx.notify();
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(error));
        self.notice = Some(Notice::ok(crate::i18n::t(L::ERROR_COPIED)));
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

    /// 下载一个模型 key：`asr_model` / `aligner_model` 的原值（稳定的模型 id）。
    pub(crate) fn download_key(&self, which: DownloadTarget) -> String {
        model_download_key(&self.settings, which)
    }

    /// 下载当前选中的转写模型（或对齐器）到它自己的目录。
    ///
    /// 下载在后台线程跑，进度通过 Msg 回传；取消就是把 handle 的原子位置位。
    /// 不同模型各自一份（可并行），同一个模型重复点开始直接忽略（契约 #45）。
    pub(crate) fn download_model(
        &mut self,
        which: crate::app::DownloadTarget,
        cx: &mut Context<Self>,
    ) {
        let key = self.download_key(which);
        if self.downloading.contains_key(&key) {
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
            DownloadTarget::SenseVoice => (
                oneasr_core::ModelId::SenseVoiceSmall,
                self.settings.resolved_sensevoice_model_dir(),
                oneasr_core::ModelId::SenseVoiceSmall.as_str().to_owned(),
            ),
        };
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
                let (ok, message) = match outcome {
                    oneasr_core::DownloadOutcome::Completed { .. } => {
                        (true, crate::i18n::model_download_done(&label_for_task))
                    }
                    oneasr_core::DownloadOutcome::Cancelled { .. } => {
                        (false, crate::i18n::t(L::DOWNLOAD_CANCELLED).to_owned())
                    }
                    oneasr_core::DownloadOutcome::Failed { message, .. } => (false, message),
                };
                let _ = tx.send(Msg::DownloadDone { key, ok, message });
            })
            .detach();
        self.beep(crate::sfx::Sfx::Click);
        self.notice = Some(Notice::info(crate::i18n::model_download_start(&label)));
        cx.notify();
    }

    /// 取消某一个模型的下载（另一个模型的下载不受影响）。
    pub(crate) fn cancel_download(&mut self, which: DownloadTarget, cx: &mut Context<Self>) {
        let key = self.download_key(which);
        if let Some(handle) = self.download_cancel.remove(&key) {
            handle.cancel();
        }
        cx.notify();
    }
    /// 从指南跳到设置屏的「模型」块（0 通用 / 1 输出 / 2 模型 / 3 系统）。
    pub(crate) fn open_settings_models(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_section(2, window, cx);
    }

    /// 从指南跳到设置屏的「输出」块。
    pub(crate) fn open_settings_output(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_section(1, window, cx);
    }

    /// 从说明书跳到设置屏的指定块并滚过去。
    pub(crate) fn open_settings_section(
        &mut self,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.screen = crate::ui::Screen::Settings;
        self.settings_section = ix.min(3);
        let scroll = self.settings_scroll.clone();
        let section = self.settings_section;
        cx.notify();
        // 设置块这一次才首次渲染；先等它画出，再等一帧让子元素位置进 ScrollHandle。
        window.on_next_frame(move |window, _| {
            let scroll = scroll.clone();
            window.on_next_frame(move |_, _| scroll.scroll_to_top_of_item(section));
        });
    }

    /// 从设置屏的「说明书」按钮或指南首页进入说明书。
    pub(crate) fn open_manual(
        &mut self,
        tab: crate::ui::manual::ManualTab,
        cx: &mut Context<Self>,
    ) {
        self.screen = crate::ui::Screen::Guide;
        self.guide_page = crate::ui::guide::Page::Manual(tab);
        // 换章回到顶部：上一章的滚动位置对新一章没有意义。
        self.manual_scroll.set_offset(point(px(0.0), px(0.0)));
        cx.notify();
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
    ///
    /// 热词有未保存改动时**一起提交**（契约 #40）：两半各自成功与否都要说清楚，
    /// 尤其“热词写进去了、设置没写进去”不能笼统报一句保存失败。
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
            // 设置变了：已加载的模型可能不再对应（模型/后端/语言都可能变）。
            // 卸载是零成本的，下一次任务需要时按新设置重新加载。
            if let Some(serve) = self.serve.as_mut() {
                serve.release();
            }
            self.resident = (false, false);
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

    /// 放弃：回到最近一次成功落盘的那一份。
    ///
    /// 基线不消费，所以第二次、第三次放弃仍然有效；界面语言是即时生效的
    /// 全局状态，恢复设置后必须一并切回去，否则会出现「界面是中文、分段控件
    /// 显示 English」这种自相矛盾的状态。
    pub(crate) fn settings_discard(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        restore_saved_settings(&mut self.settings, &self.settings_snapshot);
        oneasr_core::i18n::set_ui_lang(self.settings.resolved_ui_language());
        self.settings_dirty = false;
        self.notice = Some(Notice::info(crate::i18n::t(L::SETTINGS_DISCARDED)));
        cx.notify();
    }

    /// 「恢复默认」是全量改动：先确认，再走可放弃的内存修改。
    pub(crate) fn request_reset_default(&mut self, cx: &mut Context<Self>) {
        if self.confirm.is_some() {
            return;
        }
        self.confirm = Some(Confirm {
            kind: ConfirmKind::ResetSettings,
            title: crate::i18n::t(L::RESET_SETTINGS_TITLE).to_owned(),
            body: crate::i18n::t(L::RESET_SETTINGS_BODY).to_owned(),
            primary: crate::i18n::t(L::RESET_SETTINGS_OK).to_owned(),
            secondary: None,
            cancel: crate::i18n::t(L::HISTORY_EXPORT_CANCEL).to_owned(),
            primary_danger: true,
            secondary_danger: false,
        });
        cx.notify();
    }

    /// 恢复默认：只改内存，保存才落盘（与其它字段一致）。
    pub(crate) fn settings_reset_default(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let keep_ui = self.settings.ui_language.clone();
        self.settings = Settings::default();
        self.settings.ui_language = keep_ui;
        self.settings.normalize();
        self.settings_dirty = true;
        self.notice = Some(Notice::info(crate::i18n::t(L::DEFAULTS_RESTORED)));
        cx.notify();
    }

    /// 未保存的来源：设置 / 热词 / 某一行文稿。三个屏幕各管一半，
    /// 但退出与「全部保存」需要一份统一的清单。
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

    /// 状态栏的未保存提示：**只在不拥有这份保存按钮的屏幕上出现**。
    ///
    /// 设置/热词/文稿三个屏各自有明确的保存入口；在队列/历史再挂
    /// 「有未保存的改动」只会让人找不到改的是哪一份（走查 P1-5）。
    /// 这里给出的永远是“有归属 + 可跳转”的一句。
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

    /// 点状态栏的「去保存」：落到真正能保存的那一屏（文稿还要选中那一行）。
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

    /// 保存全部未保存：设置、热词、每一条脏文稿。成功返回条数；
    /// 失败把「哪一份 + 为什么」一起返回，成功的部分已经落盘。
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

    /// Ctrl+S：只做「保存全部」，不猜用户想保存哪一份。
    pub(crate) fn save_shortcut(&mut self, cx: &mut Context<Self>) {
        if !self.has_unsaved() {
            return;
        }
        if let Err(err) = self.save_all_dirty(cx) {
            self.notice = Some(Notice::error(err));
            cx.notify();
        }
    }

    /// 关窗前的守卫：有未保存或还有任务在跑时，交给确认层。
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

    pub(crate) fn confirm_cancel(&mut self, cx: &mut Context<Self>) {
        if self.confirm.take().is_some() {
            cx.notify();
        }
    }

    pub(crate) fn confirm_primary(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(confirm) = self.confirm.take() else {
            return;
        };
        match confirm.kind {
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

    /// 退出确认里的第二个动作：不保存，直接退出（运行中的先停）。
    pub(crate) fn confirm_secondary(&mut self, cx: &mut Context<Self>) {
        let Some(confirm) = self.confirm.take() else {
            return;
        };
        if matches!(confirm.kind, ConfirmKind::Quit { .. }) {
            self.halt_run();
            cx.quit();
        } else {
            cx.notify();
        }
    }

    /// 取消行内编辑：Esc 该走的路。与提交不同，不写回任何一行。
    pub(crate) fn cancel_transcript_line(&mut self, cx: &mut Context<Self>) {
        if self.transcript_edit.take().is_some() {
            self.edit_sub = None;
            cx.notify();
        }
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
    /// Esc 放弃改名：回到打开浮层前的组名。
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
        if let Some(group) = self.hotwords.groups.iter_mut().find(|g| g.id == id) {
            // 只是点进来又点出去、名字没动，就不该算改动（也就不该点亮"保存"）。
            if group.name != name {
                group.name = name;
                changed = true;
            }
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

    /// 把当前组设为 / 取消默认组。只改内存，保存热词才落盘。
    pub(crate) fn toggle_default_hotword_group(&mut self, cx: &mut Context<Self>) {
        let current = self.hotword_current();
        let is_default = self.hotwords.default_group_id() == current;
        let next = if is_default { None } else { current.as_deref() };
        self.hotwords.set_default_group(next);
        // 标为默认就同时打开「新任务默认用热词」：否则用户点完星标还得再开
        // 一个开关，两个控件表达同一件事（走查 P3-8）。
        if next.is_some() {
            self.hotwords.set_default_group_enabled(true, next);
        }
        self.refresh_hotword_dirty();
        cx.notify();
    }

    /// 「新任务默认用热词」开关；开启时若还没有默认组，就把当前组作为默认。
    pub(crate) fn set_default_hotword_enabled(&mut self, on: bool, cx: &mut Context<Self>) {
        let current = self.hotword_current();
        self.hotwords
            .set_default_group_enabled(on, current.as_deref());
        self.refresh_hotword_dirty();
        cx.notify();
    }

    /// Esc：关掉应用级浮层 / 取消行内编辑。热词改名按既有约定提交（不是丢弃）。
    pub(crate) fn dismiss_overlays(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let mut changed = false;
        if self.confirm.take().is_some() {
            changed = true;
        }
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

    /// 删组前确认：先把组名与词数摆出来，避免一个红色图标就把词清掉。
    pub(crate) fn request_remove_hotword_group_of(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.confirm.is_some() {
            return;
        }
        let Some(group) = self.hotwords.groups.iter().find(|g| g.id == id) else {
            return;
        };
        let name = if group.name.is_empty() {
            crate::i18n::t(L::HW_UNNAMED).to_owned()
        } else {
            group.name.clone()
        };
        let words = oneasr_core::hotword::count_group_words(&group.words);
        self.confirm = Some(Confirm {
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
        });
        cx.notify();
    }

    fn remove_hotword_group_now(&mut self, id: &str, cx: &mut Context<Self>) {
        self.hotwords.remove_group(id);
        self.hotword_group = self.hotwords.groups.first().map(|g| g.id.clone());
        self.refresh_hotword_dirty();
        self.notice = Some(Notice::info(crate::i18n::t(L::HW_GROUP_DELETED)));
        cx.notify();
    }

    /// 页面进来时准备常驻输入框（幂等）：Enter 提交，提交后清空、不收起。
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

    /// 合并词表：中英文逗号与换行都切，去重，返回（新词表, 新增数, 是否遇到重复）。
    /// 抽成纯函数：批量粘贴（一整列词）的规则要能被单测直接验到。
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

    /// 提交输入框里的词：中英文逗号与换行都切，批量添加、去重，提交后清空输入框。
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
        // 提交后清空，焦点留在框里：下一批可以直接粘贴。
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

    /// 重新计算热词的「未保存」标记：拿当前库与**最近一次成功落盘的那份**比。
    ///
    /// 任何一次 mutation（改词表、改组名、切默认组、改适用语言、开开关、增删组）之后
    /// 都必须走这里，而不是直接置 `true`：只加又删、改名又改回，内容其实没变，
    /// 就不该点亮「保存热词」，也不该在状态栏挂「有未保存的改动」。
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
    /// 历史搜索框：进屏时准备一次（幂等）；输入即过滤。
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

    /// 搜索框里有没有有效关键词（空串 / 纯空白不算）。
    pub(crate) fn history_search_active(&self) -> bool {
        history_query_active(&self.history_query)
    }

    /// 清空历史搜索：输入框和过滤串一起回到空，列表立即恢复全部。
    pub(crate) fn clear_history_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.history_query.clear();
        if let Some(state) = self.history_search.as_ref() {
            state.update(cx, |input, cx| input.set_value("", window, cx));
        }
        cx.notify();
    }

    /// 搜索串过滤：文件名 / 日期（`2026-11-06`）。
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

    /// 勾选 / 取消一条历史。
    pub(crate) fn toggle_history_checked(&mut self, id: &str, on: bool, cx: &mut Context<Self>) {
        if on {
            self.history_checked.insert(id.to_owned());
        } else {
            self.history_checked.remove(id);
        }
        cx.notify();
    }

    /// 全选 / 取消全选：只作用于当前筛选结果。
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

    /// 当前勾选且仍存在的记录（按列表顺序）。
    pub(crate) fn selected_history_entries(&self) -> Vec<&crate::history::HistoryEntry> {
        self.history
            .iter()
            .filter(|entry| self.history_checked.contains(&entry.id))
            .collect()
    }

    /// 行内「删除」：同样走确认层，只是勾选被收敛到这一条。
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

    /// 打开导出面板：默认勾上选中记录里出现过的所有格式。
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

    /// 选导出目录（后台线程开对话框，取消也回一条消息让 picking 归位）。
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
        // 先把格式拷出来再开对话框：系统对话框关闭时可能先关掉菜单，
        // 不能等到消息回来才去 `history_export` 里取。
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

    /// 删除确认走官方 `AlertDialog`：说清对象与不可撤销，确认后才删。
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

    /// 真正删除勾选的历史（连磁盘目录一起删，不可撤销）。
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

    /// 成功收尾时留一份历史。写失败只记日志：历史不该让一次成功转写变成失败。
    fn record_history(&mut self, id: &str, output: Option<&std::path::Path>, process_sec: f64) {
        let (Some(task), Some(output)) = (
            self.tasks.iter().find(|task| task.id == id).cloned(),
            output,
        ) else {
            return;
        };
        match crate::history::record_success(
            &task,
            output,
            process_sec,
            &self.settings,
            &crate::history::root_dir(),
        ) {
            Ok(entry) => self.history.insert(0, entry),
            Err(err) => crate::crashlog::log_warn(format!("history: {err}")),
        }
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

/// 热词是否需要保存：**内容是否与已落盘的那份不同**。
///
/// 与「动过就脏」的区别就是这条规则的全部意义：只加又删、改名又改回，
/// 内容没变就不该点亮保存按钮。抽成纯函数，单测直接比较两个库。
pub(crate) fn hotwords_need_save(
    saved: &oneasr_core::HotwordStore,
    current: &oneasr_core::HotwordStore,
) -> bool {
    saved != current
}

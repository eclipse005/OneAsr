use std::collections::{BTreeSet, HashMap};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use gpui_kit::component::WindowExt as _;
use gpui_kit::*;
use oneasr_core::subtitle::finished::{
    FinishedDoc, FinishedFormat, KaraokeSegment, SplitTarget, cues_and_karaoke_from_timeline,
    format_srt_timestamp, parse_ass_karaoke, parse_finished, parse_timestamp,
    srt_safe_to_overwrite,
};
use oneasr_core::subtitle::quality::{QualityIssue, check_cues};
use oneasr_core::subtitle::search::{
    FindMatch, FindOptions, find_matches, replace_all_text, replace_one, step_match,
};

use crate::app::confirm::Confirm;
use crate::app::effects::AppCommand;
use crate::app::task::{Task, TaskStatus};
use crate::app::{AppEffects, Msg, Notice, OneAsrApp};
use crate::history::HistoryEntry;
use crate::i18n::L;
use crate::ui::Screen;

/// 这份成品字幕的来历（界面只展示，不参与编辑逻辑）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SubtitleSourceKind {
    External,
    Task,
    History,
}

/// 打开一份成品字幕的请求：外部文件、队列完成任务、历史结果三条路。
/// 放在独立枚举里是因为「有未保存修改」时要先弹确认、确认后还要原样执行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SubtitleOpenRequest {
    External(PathBuf),
    TaskDone(String),
    HistoryDone(String),
}

/// 一条历史成功记录能否打开成带时间的字幕：有原始时间轴（可由时间轴 +
/// 转录文稿重新生成，见 `doc_from_history_entry`）或有现成 SRT/VTT/ASS/LRC 成品。
pub(crate) fn entry_has_timed_subtitle(entry: &HistoryEntry) -> bool {
    entry.has_timeline
        || entry
            .formats
            .iter()
            .any(|format| format == "srt" || format == "vtt" || format == "ass" || format == "lrc")
}

/// 空态「最近完成」：取历史成功记录（启动时由 `HistoryState::load` 载入、
/// 新任务完成时 `push_entry` 前插到最前，均已是新→旧序）中能打开字幕的
/// 前 `limit` 条，按条目 id 去重。纯函数，只读传入切片，不做 IO。
pub(crate) fn recent_timed_history(entries: &[HistoryEntry], limit: usize) -> Vec<&HistoryEntry> {
    let mut seen: Vec<&str> = Vec::new();
    let mut out: Vec<&HistoryEntry> = Vec::new();
    for entry in entries {
        if out.len() >= limit {
            break;
        }
        if !entry_has_timed_subtitle(entry) || seen.contains(&entry.id.as_str()) {
            continue;
        }
        seen.push(&entry.id);
        out.push(entry);
    }
    out
}

/// 完成任务与历史记录是否同源：判据与 `doc_from_task` 找历史副本时一致
/// （绝对路径 + 是否挂文稿）。同一媒体多次转录会产生多条同源历史，
/// 它们靠 id 区分，不能用这个判据反查——反查只能命中首条（最新）。
fn task_matches_history(task: &Task, entry: &HistoryEntry) -> bool {
    std::path::absolute(&task.path).unwrap_or_else(|_| task.path.clone()) == entry.source
        && task.has_script() == entry.alignment
}

/// 空态「最近完成」每行打开的请求：历史行一律按确切历史 id 走 `HistoryDone`；
/// 只有历史行凑不满 `limit` 时，才用没有对应历史记录的已完成任务以
/// `TaskDone` 补足（任务行排在历史行之后，任务本身无完成时刻串可显示）。
/// 纯函数，只读传入切片，不做文件 IO。
pub(crate) fn recent_open_requests(
    entries: &[HistoryEntry],
    tasks: &[Task],
    limit: usize,
) -> Vec<(SubtitleOpenRequest, String, String)> {
    let mut out: Vec<(SubtitleOpenRequest, String, String)> = recent_timed_history(entries, limit)
        .into_iter()
        .map(|entry| {
            (
                SubtitleOpenRequest::HistoryDone(entry.id.clone()),
                entry.name.clone(),
                entry.created_at.clone(),
            )
        })
        .collect();
    if out.len() >= limit {
        return out;
    }
    let mut seen: Vec<&str> = Vec::new();
    for task in tasks.iter().rev() {
        if out.len() >= limit {
            break;
        }
        if task.status != TaskStatus::Done || seen.contains(&task.id.as_str()) {
            continue;
        }
        if entries
            .iter()
            .any(|entry| task_matches_history(task, entry))
        {
            continue;
        }
        seen.push(&task.id);
        out.push((
            SubtitleOpenRequest::TaskDone(task.id.clone()),
            task.name.clone(),
            String::new(),
        ));
    }
    out
}

#[derive(Debug, Clone)]
pub(crate) struct SubtitleRegenInfo {
    pub(crate) timeline_path: PathBuf,
    pub(crate) preset: Option<String>,
    pub(crate) script: oneasr_core::TextScript,
    pub(crate) transcript_path: Option<PathBuf>,
    pub(crate) beautify: bool,
}

/// 卡拉OK计时表：条目精确键 → 逐字段。
pub(crate) type KaraokeMap = HashMap<(u64, u64, String), Arc<[KaraokeSegment]>>;

/// 一次算清整份成品字幕的计量口径与逐条单位数：与文稿匹配页共享 core 的
/// `measure_text` + `count_text_units`（单行/多行条目均同口径），只在打开与
/// 条目变动时刷新，渲染热路径 O(1) 借读。
fn compute_cue_measurement(
    cues: &[oneasr_core::Cue],
    fallback_language: &str,
) -> (
    oneasr_core::sentence_boundary::TextMeasure,
    Vec<usize>,
    usize,
    bool,
) {
    let mut joined = String::new();
    for (ix, cue) in cues.iter().enumerate() {
        if ix > 0 {
            joined.push('\n');
        }
        joined.push_str(&cue.text);
    }
    let measure = oneasr_core::sentence_boundary::measure_text(&joined, fallback_language);
    let mut cue_units = Vec::with_capacity(cues.len());
    let mut total_units = 0usize;
    for cue in cues {
        let units = oneasr_core::sentence_boundary::count_text_units(&cue.text, &measure.language);
        total_units += units;
        cue_units.push(units);
    }
    let cues_monotonic = cues
        .windows(2)
        .all(|w| w[0].start_ms <= w[1].start_ms && w[0].end_ms <= w[1].end_ms);
    (measure, cue_units, total_units, cues_monotonic)
}

static NEXT_DOC_ID: AtomicU64 = AtomicU64::new(1);

fn next_doc_id() -> u64 {
    NEXT_DOC_ID.fetch_add(1, Ordering::Relaxed)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SubtitleLocalKind {
    SmartSegment,
    #[cfg(test)]
    Retranscribe,
    #[cfg(test)]
    RegenerateTimeline,
}

impl SubtitleLocalKind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::SmartSegment => crate::i18n::t(L::SE_LOCAL_SMART),
            #[cfg(test)]
            Self::Retranscribe | Self::RegenerateTimeline => "",
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct SubtitleLocalJob {
    pub(crate) job_id: u64,
    pub(crate) kind: SubtitleLocalKind,
    pub(crate) doc_id: u64,
    pub(crate) range: (usize, usize),
    pub(crate) original: Vec<oneasr_core::Cue>,
    pub(crate) media_path: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub(crate) struct SubtitleLocalPreview {
    pub(crate) kind: SubtitleLocalKind,
    pub(crate) doc_id: u64,
    pub(crate) range: (usize, usize),
    pub(crate) timing_at_risk: bool,
    pub(crate) changes: Vec<(Range<usize>, Range<usize>)>,
    pub(crate) current: usize,
    pub(crate) original: Vec<oneasr_core::Cue>,
    pub(crate) new_cues: Vec<oneasr_core::Cue>,
    pub(crate) karaoke: Vec<(oneasr_core::Cue, Vec<KaraokeSegment>)>,
    pub(crate) media_path: Option<PathBuf>,
}

/// 以两侧累计正文重新对齐的位置分组，避免一次合并让后面所有序号都被误报。
pub(crate) fn review_changes(
    old: &[oneasr_core::Cue],
    new: &[oneasr_core::Cue],
) -> Vec<(Range<usize>, Range<usize>)> {
    let mut groups = Vec::new();
    let plain = |c: &oneasr_core::Cue| {
        c.text
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
    };
    let (mut a, mut b) = (0, 0);
    while a < old.len() && b < new.len() {
        let (start, end) = (a, b);
        let (mut left, mut right) = (plain(&old[a]), plain(&new[b]));
        a += 1;
        b += 1;
        while left.len() != right.len() {
            if left.len() < right.len() && a < old.len() && right.starts_with(&left) {
                left.push_str(&plain(&old[a]));
                a += 1;
            } else if right.len() < left.len() && b < new.len() && left.starts_with(&right) {
                right.push_str(&plain(&new[b]));
                b += 1;
            } else {
                break;
            }
        }
        if a - start != 1
            || b - end != 1
            || old[start].text != new[end].text
            || old[start].start_ms != new[end].start_ms
            || old[start].end_ms != new[end].end_ms
        {
            groups.push((start..a, end..b));
        }
    }
    if a < old.len() || b < new.len() {
        groups.push((a..old.len(), b..new.len()));
    }
    groups
}

/// 组合输入（IME）期间不提交、不切换行，也不改文档。
fn subtitle_edit_is_composing(
    edit: &(
        usize,
        Entity<gpui_kit::component::input::InputState>,
        Entity<gpui_kit::component::input::InputState>,
        Entity<gpui_kit::component::input::TextareaState>,
    ),
    cx: &App,
) -> bool {
    edit.1.read(cx).is_composing()
        || edit.2.read(cx).is_composing()
        || edit.3.read(cx).is_composing()
}

pub(crate) struct SubtitleFindState {
    pub(crate) open: bool,
    pub(crate) replace: bool,
    pub(crate) case_sensitive: bool,
    pub(crate) selection_only: bool,
    pub(crate) current: usize,
    pub(crate) query: Entity<gpui_kit::component::input::InputState>,
    pub(crate) replacement: Entity<gpui_kit::component::input::InputState>,
    _subs: Vec<Subscription>,
}

/// 一次性滚动锚点：上一份已排版条目的 cue 顶边（含质检附加行偏移）与高度前缀。
pub(crate) struct CueScrollSnapshot {
    pub doc_id: u64,
    pub panel_key: u64,
    pub sizes_rc: std::rc::Rc<Vec<gpui_kit::Size<gpui_kit::Pixels>>>,
    pub row_heights: std::rc::Rc<Vec<f32>>,
    pub cue_tops: Vec<f32>,
    pub total_h: f32,
    pub viewport_h: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum CueAnchorPlan {
    Zero,
    Bottom,
    Keep(f32),
}

pub(crate) struct PendingCueAnchor {
    pub plan: CueAnchorPlan,
    pub new_total_h: f32,
}

impl PendingCueAnchor {
    pub fn resolve_y(&self, viewport_h: f32) -> f32 {
        let min_off = (viewport_h - self.new_total_h).min(0.0);
        match self.plan {
            CueAnchorPlan::Zero => 0.0_f32.clamp(min_off, 0.0),
            CueAnchorPlan::Bottom => min_off,
            CueAnchorPlan::Keep(y) => y.clamp(min_off, 0.0),
        }
    }
}

#[derive(Default)]
pub(crate) struct SubtitleScrollAnchorState {
    pub last: std::cell::RefCell<Option<CueScrollSnapshot>>,
    pub pending: std::rc::Rc<std::cell::RefCell<Option<PendingCueAnchor>>>,
}

impl SubtitleScrollAnchorState {
    pub fn reset(&self) {
        self.last.borrow_mut().take();
        self.pending.borrow_mut().take();
    }

    /// 仅当面板挂载状态或行高测高前缀变化时登记一次性修正；同一帧的
    /// `scroll_to_item`（查找导航、播放跟随、主动跳转）在 VirtualList prepaint
    /// 内晚于本修正执行，自然覆盖本修正的 offset。
    /// 不走 `scroll_to_item(Top)`：锁定 gpui-kit 的 `scroll_to_deferred_item` 对
    /// Top 分支做的是“最小可见修正”而非强制贴顶，且只在面板/测高变化时一次性算前缀。
    /// 测高 Rc 未变且面板未变时只做 O(1) 指针比对，不重建前缀向量。
    pub fn note_rendered_metrics(
        &self,
        m: CueMetricInputs<'_>,
        measure: impl FnOnce() -> (Vec<f32>, f32),
    ) {
        let mut last = self.last.borrow_mut();
        if let Some(old) = last.as_mut()
            && old.doc_id == m.doc_id
            && old.panel_key == m.panel_key
            && std::rc::Rc::ptr_eq(&old.sizes_rc, m.sizes)
            && std::rc::Rc::ptr_eq(&old.row_heights, m.row_heights)
        {
            old.viewport_h = m.viewport_h;
            return;
        }

        let (new_cue_tops, total_h) = measure();
        self.pending.borrow_mut().take();
        if let Some(old) = last.as_ref()
            && old.doc_id == m.doc_id
        {
            let plan = plan_cue_anchor(old, m.current_off, &new_cue_tops);
            let need = match plan {
                CueAnchorPlan::Zero => m.current_off.abs() > 0.05,
                CueAnchorPlan::Bottom => true,
                CueAnchorPlan::Keep(y) => (y - m.current_off).abs() > 0.05,
            };
            if need {
                *self.pending.borrow_mut() = Some(PendingCueAnchor {
                    plan,
                    new_total_h: total_h,
                });
            }
        }

        *last = Some(CueScrollSnapshot {
            doc_id: m.doc_id,
            panel_key: m.panel_key,
            sizes_rc: m.sizes.clone(),
            row_heights: m.row_heights.clone(),
            cue_tops: new_cue_tops,
            total_h,
            viewport_h: m.viewport_h,
        });
    }
}

pub(crate) struct CueMetricInputs<'a> {
    pub doc_id: u64,
    pub panel_key: u64,
    pub current_off: f32,
    pub sizes: &'a std::rc::Rc<Vec<gpui_kit::Size<gpui_kit::Pixels>>>,
    pub row_heights: &'a std::rc::Rc<Vec<f32>>,
    pub viewport_h: f32,
}

/// 依据首个可见 cue 身份与其在旧视口中的相对位置，计算新行高前缀下的一次性目标 offset。
/// 顶部零滚动优先于底部贴底（旧内容刚好一屏时不因新增附加行跳到末尾）；
/// 中间保持该 cue 的相对顶边像素不变；底部贴住新视口底边。均交由 `resolve_y` 做最终 clamp。
pub(crate) fn plan_cue_anchor(
    old: &CueScrollSnapshot,
    current_off: f32,
    new_cue_tops: &[f32],
) -> CueAnchorPlan {
    let min_old_off = (old.viewport_h - old.total_h).min(0.0);
    if current_off >= -0.5 {
        return CueAnchorPlan::Zero;
    }
    if current_off <= min_old_off + 2.0 {
        return CueAnchorPlan::Bottom;
    }
    if old.row_heights.is_empty() || new_cue_tops.is_empty() {
        return CueAnchorPlan::Zero;
    }
    let mut anchor = old.row_heights.len() - 1;
    for (i, (&top, &h)) in old.cue_tops.iter().zip(old.row_heights.iter()).enumerate() {
        if top + h + current_off > 0.0 {
            anchor = i;
            break;
        }
    }
    let Some(new_top) = new_cue_tops.get(anchor) else {
        return CueAnchorPlan::Zero;
    };
    let old_cue_rel = old.cue_tops[anchor] + current_off;
    CueAnchorPlan::Keep(old_cue_rel - new_top)
}

pub(crate) struct SubtitleDocState {
    pub(crate) doc: FinishedDoc,
    pub(crate) title: String,
    pub(crate) kind: SubtitleSourceKind,
    /// 可回写的文件（仅外部打开 / 另存为之后有；任务与历史来源没有，
    /// 走「另存为」落盘，不直接覆写任务输出或历史副本）。
    pub(crate) source_path: Option<PathBuf>,
    /// 有损 SRT 的原文件路径：只用来提示另存、并让另存默认名避开原件
    /// （加 `-edited` 后缀），不做回写。往返无损的 SRT 与其它来源为 None。
    pub(crate) blocked_source_path: Option<PathBuf>,
    pub(crate) source_format: FinishedFormat,
    /// 原始 timeline 的再生成凭据；没有就不能「重新生成」。
    pub(crate) regen: Option<SubtitleRegenInfo>,
    /// 本次载入的唯一编号：异步局部结果靠它判断是否还属于同一份文档。
    pub(crate) doc_id: u64,
    /// 任务/历史来源的媒体路径（外部打开时可能为空，靠关联音视频补）。
    pub(crate) media_path: Option<PathBuf>,
    /// 主选中条（焦点/当前条目）；多选集合见 `selection`。
    pub(crate) selected: Option<usize>,
    /// 多选集合（与任务列表一致：主选中始终在集合内）。
    pub(crate) selection: BTreeSet<usize>,
    /// Shift 范围选择的锚点。
    pub(crate) selection_anchor: Option<usize>,
    /// ASS 卡拉OK逐字计时：按条目的 `(起, 止, 正文)` 精确键存放，与条目文本
    /// 分开。改掉任一条的文字/时间后键自然不命中（只失效受影响条目），
    /// 撤销恢复原文后又重新命中；查表是哈希命中，不按下标串行、不是 O(n²)。
    pub(crate) karaoke: Arc<KaraokeMap>,
    /// 来源任务或历史的语言兜底（外部打开为空）；无字母信号时用于定字/词。
    fallback_language: String,
    measure: oneasr_core::sentence_boundary::TextMeasure,
    cue_units: Vec<usize>,
    total_units: usize,
    /// 条目起止时间是否均非递减：渲染热路径据此选 O(log N) 裁剪或保底线性
    /// 筛选（乱序或嵌套条目退回线性）。与计量表一起在每次载入/改动时刷新。
    cues_monotonic: bool,
    /// 虚拟列表行高缓存：按文档修订号、正文列宽与质检标条下标失效，
    /// 避免固定几何下的每帧全表折行重算。
    cue_sizes_cache: std::cell::RefCell<Option<CueSizesCache>>,
    pub(crate) scroll_anchor: SubtitleScrollAnchorState,
}

struct CueSizesCache {
    doc_rev: u64,
    text_w_bits: u32,
    base_row_h_bits: u32,
    issue_indices: Vec<usize>,
    sizes: std::rc::Rc<Vec<gpui_kit::Size<gpui_kit::Pixels>>>,
    row_heights: std::rc::Rc<Vec<f32>>,
}

/// 逐字高亮进度：`(已唱字节区间, 当前段区间)`。没有真实计时（普通条目）
/// 返回 `None`；播放头不在条目时间窗内（间隙、未开始、已结束）也返回 `None`，
/// 绝不按字数估算进度。零时长段（首标签前的文字）开始瞬间即唱完。
pub(crate) fn karaoke_ranges(
    segments: &[KaraokeSegment],
    cue_start: u64,
    cue_end: u64,
    now: u64,
) -> Option<(Range<usize>, Option<Range<usize>>)> {
    if segments.is_empty() || now < cue_start || now >= cue_end {
        return None;
    }
    let mut sung_end = 0usize;
    let mut current = None;
    let mut at = cue_start;
    let mut offset = 0usize;
    for seg in segments {
        let seg_end = at.saturating_add(seg.duration_ms);
        let range = offset..offset + seg.text.len();
        if seg.duration_ms > 0 && current.is_none() && now >= at && now < seg_end {
            current = Some(range.clone());
        }
        if now >= seg_end {
            sung_end = range.end;
        }
        at = seg_end;
        offset = range.end;
    }
    Some((0..sung_end, current))
}

/// 编辑中的一条：(条目下标, 开始输入, 结束输入, 正文输入)。
/// 正文是多行输入：Enter 拆分、Shift+Enter 换行，原文换行原样保留。
pub(crate) type SubtitleEditState = (
    usize,
    Entity<gpui_kit::component::input::InputState>,
    Entity<gpui_kit::component::input::InputState>,
    Entity<gpui_kit::component::input::TextareaState>,
);

// 工具栏导出、保存与样式页输出共用全局样式，不写逐条覆盖。
fn render_document(
    state: &SubtitleDocState,
    format: FinishedFormat,
    style: &oneasr_core::subtitle::styled::AssStyle,
    dimensions: Option<(u32, u32)>,
) -> String {
    if format == FinishedFormat::Ass {
        oneasr_core::subtitle::styled::render_styled_ass_for_video(
            state.doc.cues(),
            style,
            state.doc.cue_styles(),
            &|cue| state.karaoke_for(cue),
            dimensions,
        )
    } else {
        state.doc.export(format)
    }
}

fn file_name_of(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// 拖入的字幕/媒体分类：字幕、音视频、其余不支持的文件。
pub(crate) fn classify_subtitle_drop(
    paths: &[PathBuf],
) -> (Vec<PathBuf>, Vec<PathBuf>, Vec<PathBuf>) {
    let mut subtitles = Vec::new();
    let mut media = Vec::new();
    let mut unsupported = Vec::new();
    for path in paths {
        if is_subtitle_path(path) {
            subtitles.push(path.clone());
        } else if crate::app::task::is_media_path(path) {
            media.push(path.clone());
        } else {
            unsupported.push(path.clone());
        }
    }
    (subtitles, media, unsupported)
}

pub(crate) fn is_subtitle_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .and_then(FinishedFormat::from_extension)
        .is_some()
}

fn is_subtitle_drop_file(path: &Path) -> bool {
    is_subtitle_path(path) || crate::app::task::is_media_path(path)
}

/// 字幕编辑页的目录拖入：递归展开到支持的媒体/字幕文件，忽略其它文件。
pub(crate) fn expand_subtitle_drop_dirs(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    fn collect(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        if depth >= crate::app::queue::MAX_DROP_DEPTH {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut children: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        children.sort();
        for path in children {
            if path.is_dir() {
                collect(&path, depth + 1, out);
            } else if is_subtitle_drop_file(&path) {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    for path in paths {
        if path.is_dir() {
            collect(&path, 0, &mut out);
        } else {
            out.push(path);
        }
    }
    out
}

/// 保证输出路径带当前格式的扩展名：缺扩展名时补上，未知/不匹配扩展名时
/// 追加（不替换），避免把 SRT 文本写进 `.v1` 这类打不开的文件里。
fn ensure_subtitle_extension(path: &Path, format: FinishedFormat) -> PathBuf {
    let matches = path
        .extension()
        .and_then(|ext| ext.to_str())
        .and_then(FinishedFormat::from_extension)
        .is_some_and(|ext_format| ext_format == format);
    if matches {
        return path.to_path_buf();
    }
    if path.extension().is_some() {
        let mut name = path.as_os_str().to_os_string();
        name.push(".");
        name.push(format.extension());
        PathBuf::from(name)
    } else {
        path.with_extension(format.extension())
    }
}

fn stem_of(path: &Path) -> String {
    path.file_stem()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| file_name_of(path))
}

fn write_subtitle_file(path: &Path, text: &str) -> Result<(), String> {
    oneasr_core::media::write_atomic(path, text.as_bytes()).map_err(|err| err.to_string())
}

fn doc_from_parsed_text(
    text: &str,
    format: FinishedFormat,
    title: String,
    kind: SubtitleSourceKind,
    source_path: Option<PathBuf>,
) -> Result<SubtitleDocState, String> {
    doc_from_parsed_text_with_language(text, format, title, kind, source_path, "")
}

fn doc_from_parsed_text_with_language(
    text: &str,
    format: FinishedFormat,
    title: String,
    kind: SubtitleSourceKind,
    source_path: Option<PathBuf>,
    fallback_language: &str,
) -> Result<SubtitleDocState, String> {
    let (cues, karaoke) = if format == FinishedFormat::Ass {
        let parsed = parse_ass_karaoke(text);
        if parsed.is_empty() {
            return Err("no cues found in subtitle text".to_string());
        }
        let mut map: KaraokeMap = HashMap::new();
        let cues = parsed
            .into_iter()
            .map(|(cue, segments)| {
                if !segments.is_empty() {
                    map.insert(
                        (cue.start_ms, cue.end_ms, cue.text.clone()),
                        Arc::from(segments),
                    );
                }
                cue
            })
            .collect();
        (cues, Arc::new(map))
    } else {
        (parse_finished(text, format)?, Arc::new(HashMap::new()))
    };
    let selected = (!cues.is_empty()).then_some(0);
    let mut selection = BTreeSet::new();
    if let Some(ix) = selected {
        selection.insert(ix);
    }
    // VTT 的注释、定位，LRC 的元数据/缺省终点，以及 ASS 的样式、特效不在条目中，只允许另存；
    // SRT 只有往返无损（srt_safe_to_overwrite）才可原地回写，有损的
    // 原件路径只留作 blocked 提示与另存默认名避让，强制走另存为。
    let (writable_source, blocked_source) = match (format, &source_path) {
        (FinishedFormat::Srt, Some(path)) if srt_safe_to_overwrite(text) => {
            (Some(path.clone()), None)
        }
        (FinishedFormat::Srt, Some(path)) => (None, Some(path.clone())),
        _ => (None, None),
    };
    // ASS 导入：本应用的 ASS 带 OneAsrStyle 专有注释，恢复完整样式并记为
    // 保存基线（new_with_style）；没有标记的外部 ASS 不猜样式。恢复样式不改变
    // 回写判定：ASS 原件仍不可覆写（见上方 writable_source），只能另存。
    let doc = if format == FinishedFormat::Ass {
        use oneasr_core::subtitle::styled::parse_oneasr_style;
        FinishedDoc::new_with_style(cues, parse_oneasr_style(text).unwrap_or_default())
    } else {
        FinishedDoc::new(cues)
    };
    let (measure, cue_units, total_units, cues_monotonic) =
        compute_cue_measurement(doc.cues(), fallback_language);
    Ok(SubtitleDocState {
        doc,
        karaoke,
        title,
        kind,
        source_path: writable_source,
        blocked_source_path: blocked_source,
        source_format: format,
        regen: None,
        doc_id: next_doc_id(),
        media_path: None,
        selected,
        selection,
        selection_anchor: selected,
        fallback_language: fallback_language.to_owned(),
        measure,
        cue_units,
        total_units,
        cues_monotonic,
        cue_sizes_cache: std::cell::RefCell::new(None),
        scroll_anchor: SubtitleScrollAnchorState::default(),
    })
}

fn doc_from_history_entry(
    entry: &HistoryEntry,
    kind: SubtitleSourceKind,
    title: String,
) -> Result<SubtitleDocState, String> {
    let timeline_path = entry.dir.join(format!("{}.timeline.json", entry.stem));
    let regen = (entry.has_timeline && timeline_path.is_file()).then(|| SubtitleRegenInfo {
        timeline_path,
        preset: (!entry.preset.is_empty()).then(|| entry.preset.clone()),
        script: oneasr_core::TextScript::from_id(&entry.script),
        transcript_path: entry
            .has_transcript
            .then(|| entry.dir.join("transcript.txt")),
        beautify: entry.beautify,
    });
    // 打开时以归档成品为准。只有缺少成品或用户请求重新生成才运行断句；
    // 若归档成品是 SRT/VTT（不含 \k 标记），顺带从同目录 timeline.json 补齐逐字卡拉OK计时。
    // LRC 的厘秒舍入与推算终点无法匹配精确 `(起, 止, 正文)` 键，不回填避免出现假开关
    // （用户需要逐字计时可点「重新生成」）。
    let mut state = match doc_from_history_files(entry, kind, title.clone()) {
        Ok(mut state) => {
            if state.karaoke.is_empty()
                && state.source_format != FinishedFormat::Lrc
                && let Some(info) = regen.as_ref()
                && let Ok((_, karaoke)) = info.generate_with_karaoke()
                && !karaoke.is_empty()
            {
                state.karaoke = Arc::new(karaoke);
            }
            state
        }
        Err(err) => {
            let (cues, karaoke) = regen.as_ref().ok_or(err)?.generate_with_karaoke()?;
            if cues.is_empty() {
                return Err(crate::i18n::t(L::SE_OPEN_FAILED).to_owned());
            }
            let doc = FinishedDoc::new(cues);
            let (measure, cue_units, total_units, cues_monotonic) =
                compute_cue_measurement(doc.cues(), &entry.language);
            SubtitleDocState {
                doc,
                title,
                kind,
                source_path: None,
                blocked_source_path: None,
                source_format: FinishedFormat::Srt,
                regen: None,
                doc_id: next_doc_id(),
                media_path: None,
                selected: Some(0),
                selection: BTreeSet::from([0]),
                selection_anchor: Some(0),
                karaoke: Arc::new(karaoke),
                fallback_language: entry.language.clone(),
                measure,
                cue_units,
                total_units,
                cues_monotonic,
                cue_sizes_cache: std::cell::RefCell::new(None),
                scroll_anchor: SubtitleScrollAnchorState::default(),
            }
        }
    };
    state.regen = regen;
    Ok(state)
}

impl SubtitleRegenInfo {
    fn generate_with_karaoke(&self) -> Result<(Vec<oneasr_core::Cue>, KaraokeMap), String> {
        let timeline = oneasr_core::read_timeline(&self.timeline_path)?;
        let transcript = match &self.transcript_path {
            Some(path) => Some(
                std::fs::read_to_string(path)
                    .map_err(|err| format!("{}: {err}", path.display()))?,
            ),
            None => None,
        };
        let pairs = cues_and_karaoke_from_timeline(
            &timeline,
            self.preset.as_deref(),
            self.script,
            transcript.as_deref(),
            self.beautify,
        )?;
        let mut map: KaraokeMap = HashMap::new();
        let cues = pairs
            .into_iter()
            .map(|(cue, segments)| {
                if !segments.is_empty() {
                    map.insert(
                        (cue.start_ms, cue.end_ms, cue.text.clone()),
                        Arc::from(segments),
                    );
                }
                cue
            })
            .collect();
        Ok((cues, map))
    }
}

/// 打开成品字幕与任务回退查找共用的带时间格式优先级列表（单一出处）。
const TIMED_FINISHED_FORMATS: [FinishedFormat; 4] = [
    FinishedFormat::Srt,
    FinishedFormat::Vtt,
    FinishedFormat::Ass,
    FinishedFormat::Lrc,
];

/// 按 `TIMED_FINISHED_FORMATS` 优先级在输出文件旁找首个真实存在的带时间成品。
fn first_existing_timed_file(output: &Path) -> Option<PathBuf> {
    TIMED_FINISHED_FORMATS
        .into_iter()
        .map(|format| output.with_extension(format.extension()))
        .find(|candidate| candidate.is_file())
}

fn doc_from_history_files(
    entry: &HistoryEntry,
    kind: SubtitleSourceKind,
    title: String,
) -> Result<SubtitleDocState, String> {
    // 解析历史里存下的带时间成品文件（SRT 优先）。
    for format in TIMED_FINISHED_FORMATS {
        let candidate = entry
            .dir
            .join(format!("{}.{}", entry.stem, format.extension()));
        if candidate.is_file() {
            let bytes = std::fs::read(&candidate)
                .map_err(|err| format!("{}: {err}", candidate.display()))?;
            let decoded =
                oneasr_core::text_decode::decode(&bytes).map_err(|err| format!("{err:?}"))?;
            return doc_from_parsed_text_with_language(
                &decoded.text,
                format,
                title,
                kind,
                None,
                &entry.language,
            );
        }
    }
    Err("no timed subtitle file in this history entry".to_string())
}

/// 放弃未保存字幕修改、打开另一份的确认框（request_open 与拾取回调共用）。
pub(crate) fn discard_subtitle_confirm(request: SubtitleOpenRequest) -> Confirm {
    Confirm {
        kind: crate::app::confirm::ConfirmKind::DiscardSubtitle { open: request },
        title: crate::i18n::t(L::SE_DISCARD_TITLE).to_owned(),
        body: crate::i18n::t(L::SE_DISCARD_DESC).to_owned(),
        primary: crate::i18n::t(L::SE_DISCARD_OK).to_owned(),
        secondary: None,
        cancel: crate::i18n::t(L::HISTORY_EXPORT_CANCEL).to_owned(),
        primary_danger: true,
        secondary_danger: false,
    }
}

/// 另存建议文件名：以标题词干派生；有损 SRT 的原件在 blocked 里时加
/// `-edited` 后缀，避免用户顺手接受默认名就覆写原件。
fn suggested_name_for(
    title: Option<&str>,
    blocked_source: Option<&Path>,
    extension: &str,
) -> String {
    let stem = title
        .map(|title| stem_of(Path::new(title)))
        .filter(|stem| !stem.is_empty())
        .unwrap_or_else(|| "subtitles".to_owned());
    if blocked_source.is_some() {
        format!("{stem}-edited.{extension}")
    } else {
        format!("{stem}.{extension}")
    }
}

/// 导出所选默认名：在扩展名前插 `-selection`，不覆盖整份导出文件。
fn selected_export_name(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => {
            format!("{stem}-selection.{ext}")
        }
        _ => format!("{name}-selection"),
    }
}

/// 这份文档当前是否可原地覆写 ASS（只有另存为 ASS 之后成立）：
/// 只有它装得下未保存样式，保存时才能标记全保存。
fn can_overwrite_ass(state: &SubtitleDocState) -> bool {
    state.source_format == FinishedFormat::Ass && state.source_path.is_some()
}

impl OneAsrApp {
    pub(crate) fn subtitle_state(&self) -> Option<&SubtitleDocState> {
        self.subtitle.as_ref()
    }

    /// 空态「最近完成」的行与打开请求：只读内存中的历史/队列状态，不做 IO。
    /// 历史行按确切 id 打开（见 `recent_open_requests`），绝不按路径反查任务——
    /// 同一媒体转录多次时反查只会命中最新一条，旧行会打开错版本。
    pub(crate) fn subtitle_recent_opens(
        &self,
        cx: &mut Context<Self>,
    ) -> Vec<(SubtitleOpenRequest, String, String)> {
        let entries = self.history.read(cx).state().all_entries();
        recent_open_requests(entries, self.tasks(), 3)
    }

    pub(crate) fn subtitle_dirty(&self) -> bool {
        // 未回车的活动编辑输入也算未保存（subtitle_edit_dirty 由输入
        // Change 事件实时维护，见 begin_subtitle_edit 的订阅）。
        self.subtitle_edit_dirty
            || self
                .subtitle
                .as_ref()
                .is_some_and(|state| state.doc.is_dirty())
    }

    /// 活动编辑输入是否已偏离条目原文（比较原样值：正文不 trim，
    /// 时间与编辑框展示格式比较）。无编辑时为 false。
    pub(crate) fn refresh_subtitle_edit_dirty(&mut self, cx: &mut Context<Self>) {
        let Some((ix, start_state, end_state, text_state)) = self.subtitle_edit.as_ref() else {
            self.subtitle_edit_dirty = false;
            return;
        };
        let (ix, start_state, end_state, text_state) = (
            *ix,
            start_state.clone(),
            end_state.clone(),
            text_state.clone(),
        );
        let Some(cue) = self
            .subtitle_state()
            .and_then(|state| state.doc.get(ix).cloned())
        else {
            self.subtitle_edit_dirty = false;
            return;
        };
        self.subtitle_edit_dirty = start_state.read(cx).value().trim()
            != format_srt_timestamp(cue.start_ms)
            || end_state.read(cx).value().trim() != format_srt_timestamp(cue.end_ms)
            || text_state.read(cx).value() != cue.text;
    }

    /// 先校验提交活动编辑行：通过返回 true；校验失败保持编辑态并报错
    /// （commit_subtitle_edit 已置 notice），调用方停在原地保留输入，
    /// 不许静默取消或覆盖。
    pub(crate) fn try_commit_subtitle_edit(&mut self, cx: &mut Context<Self>) -> bool {
        if self.subtitle_edit.is_none() {
            return true;
        }
        self.commit_subtitle_edit(cx);
        self.subtitle_edit.is_none()
    }

    /// 文件选择回调在脏文档时把打开请求暂存（subtitle_picked）；
    /// 泵循环拿到窗口句柄后调这里，统一走 request_open_subtitle 的确认。
    pub(crate) fn present_pending_subtitle_open(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(request) = self.subtitle_pending_open.take() {
            self.request_open_subtitle(request, window, cx);
        }
    }

    pub(crate) fn subtitle_editing_ix(&self) -> Option<usize> {
        self.subtitle_edit.as_ref().map(|(ix, _, _, _)| *ix)
    }

    /// 字幕页工具栏的「关闭字幕」入口：先校验提交活动编辑；有未保存修改
    /// 时走确认，确认后清空文档与关联媒体，回到干净的空态。
    pub(crate) fn request_close_subtitle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.subtitle.is_none() {
            return;
        }
        if !self.try_commit_subtitle_edit(cx) {
            return;
        }
        if self.subtitle_dirty() {
            let title = self
                .subtitle
                .as_ref()
                .map(|state| state.title.clone())
                .unwrap_or_default();
            self.present_confirm(
                window,
                cx,
                Confirm {
                    kind: crate::app::confirm::ConfirmKind::CloseSubtitle,
                    title: crate::i18n::se_close_title(&title),
                    body: crate::i18n::t(L::SE_CLOSE_DESC).to_owned(),
                    primary: crate::i18n::t(L::SE_CLOSE_OK).to_owned(),
                    secondary: None,
                    cancel: crate::i18n::t(L::HISTORY_EXPORT_CANCEL).to_owned(),
                    primary_danger: true,
                    secondary_danger: false,
                },
            );
            return;
        }
        self.close_subtitle_now(window, cx);
    }

    pub(super) fn close_subtitle_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.preview_fullscreen() {
            self.exit_preview_fullscreen(window, cx);
        }
        self.cancel_subtitle_edit(cx);
        self.subtitle_style.close_scenes();
        self.subtitle = None;
        self.subtitle_style.suppress_karaoke = false;
        self.subtitle_edit_dirty = false;
        self.subtitle_pending_open = None;
        if let Some(find) = self.subtitle_find.as_mut() {
            find.open = false;
        }
        self.subtitle_offset_open = false;
        self.subtitle_quality_open = false;
        self.invalidate_subtitle_local_result(false, cx);
        self.subtitle_local_job = None;
        self.subtitle_local_preview = None;
        self.reset_preview(None, cx);
        self.subtitle_focus.focus(window, cx);
        cx.notify();
    }

    /// 解除预览关联的音视频（预览头与检查器视频卡共用）。
    pub(crate) fn unlink_video(&mut self, cx: &mut Context<Self>) {
        if self.subtitle_style.video.is_none() && self.subtitle_style.frame_image.is_none() {
            return;
        }
        self.invalidate_subtitle_local_result(true, cx);
        self.reset_preview(None, cx);
        cx.notify();
    }

    /// 拖放与 CLI 初始参数的统一入口：引导期间只提示、不吞文件也不跳页；
    /// 字幕编辑页走专用路由，其余页沿用队列添加。
    pub(crate) fn handle_dropped_paths(
        &mut self,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.setup.is_some() {
            self.notice = Some(Notice::warn(crate::i18n::t(L::SETUP_DROP_BLOCKED)));
            cx.notify();
            return;
        }
        if self.screen == Screen::SubtitleEdit {
            self.handle_subtitle_edit_drop(paths, window, cx);
            return;
        }
        self.add_paths(paths, cx);
    }

    pub(crate) fn apply_initial_paths(
        &mut self,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if paths.is_empty() {
            return;
        }
        self.handle_dropped_paths(paths, window, cx);
    }

    fn handle_subtitle_edit_drop(
        &mut self,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = expand_subtitle_drop_dirs(paths);
        let (subtitles, media, unsupported) = classify_subtitle_drop(&paths);
        let extra_subtitles = subtitles.len().saturating_sub(1);
        if let Some(subtitle) = subtitles.first().cloned() {
            self.request_open_subtitle(SubtitleOpenRequest::External(subtitle), window, cx);
        }
        if let Some(media) = media.first().cloned() {
            self.link_video_picked(Some(media), cx);
        }
        // 打开字幕失败/编辑校验失败留下的错误提示优先于“忽略多余文件”警告。
        let open_error = self
            .notice
            .as_ref()
            .is_some_and(|notice| notice.kind == crate::app::NoticeKind::Error);
        if !open_error {
            if extra_subtitles > 0 {
                self.notice = Some(Notice::warn(crate::i18n::se_drop_extra_subtitles(
                    extra_subtitles,
                )));
            } else if !unsupported.is_empty() {
                self.notice = Some(Notice::warn(crate::i18n::t(L::SE_DROP_UNSUPPORTED)));
            }
        }
        cx.notify();
    }

    pub(crate) fn clamp_playhead_to_duration(&mut self) {
        let duration = self.transport_duration();
        if self.subtitle_style.position_ms > duration {
            self.subtitle_style.position_ms = duration;
        }
    }

    /// 打开入口：当前文档有未保存修改时先确认，确认后原请求继续执行。
    pub(crate) fn request_open_subtitle(
        &mut self,
        request: SubtitleOpenRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // 未回车的输入先校验提交：不合法就停在原地保留输入，不弹确认。
        if !self.try_commit_subtitle_edit(cx) {
            return;
        }
        if self.subtitle_dirty() {
            self.present_confirm(window, cx, discard_subtitle_confirm(request));
            return;
        }
        self.load_subtitle(request, cx);
    }

    pub(crate) fn load_subtitle(&mut self, request: SubtitleOpenRequest, cx: &mut Context<Self>) {
        let outcome = match &request {
            SubtitleOpenRequest::External(path) => self.doc_from_external(path),
            SubtitleOpenRequest::TaskDone(id) => self.doc_from_task(id, cx),
            SubtitleOpenRequest::HistoryDone(id) => self.doc_from_history(id, cx),
        };
        match outcome {
            Ok(state) => {
                let title = state.title.clone();
                let blocked = state.blocked_source_path.clone();
                let has_cues = !state.doc.is_empty();
                self.invalidate_subtitle_local_result(false, cx);
                self.cancel_subtitle_edit(cx);
                let keep_media = matches!(request, SubtitleOpenRequest::External(_));
                self.subtitle_style.close_scenes();
                self.subtitle = Some(state);
                self.subtitle_style.suppress_karaoke = false;
                #[cfg(test)]
                {
                    self.subtitle_style.local_style_scope = false;
                }
                // 成功载入（含换文档）后把文档样式同步回界面镜像。
                self.sync_style_from_doc(cx);
                let media = match &request {
                    SubtitleOpenRequest::External(_) => None,
                    SubtitleOpenRequest::TaskDone(id) => {
                        self.queue.find_task(id).map(|task| task.path.clone())
                    }
                    SubtitleOpenRequest::HistoryDone(id) => self
                        .history
                        .read(cx)
                        .state()
                        .all_entries()
                        .iter()
                        .find(|entry| entry.id == *id)
                        .map(|entry| entry.source.clone()),
                };
                if let Some(state) = self.subtitle.as_mut() {
                    state.media_path = media.clone();
                }
                if !keep_media {
                    self.reset_preview(media, cx);
                }
                self.subtitle_local_job = None;
                self.subtitle_local_preview = None;
                self.subtitle_offset_open = false;
                if let Some(find) = self.subtitle_find.as_mut() {
                    find.current = 0;
                }
                if has_cues {
                    self.subtitle_scroll
                        .scroll_to_item(0, ScrollStrategy::Center);
                }
                self.notice = Some(if let Some(blocked) = &blocked {
                    Notice::warn(crate::i18n::t(L::SE_SRT_SAVE_AS_ONLY))
                        .with_detail(blocked.display().to_string())
                } else {
                    Notice::ok(crate::i18n::se_opened(&title))
                });
            }
            Err(err) => {
                self.notice =
                    Some(Notice::error(crate::i18n::t(L::SE_OPEN_FAILED)).with_detail(err));
            }
        }
        cx.notify();
    }

    fn doc_from_external(&self, path: &Path) -> Result<SubtitleDocState, String> {
        let format = path
            .extension()
            .and_then(|ext| ext.to_str())
            .and_then(FinishedFormat::from_extension)
            .ok_or_else(|| format!("{}: unsupported subtitle extension", path.display()))?;
        let bytes = std::fs::read(path).map_err(|err| format!("{}: {err}", path.display()))?;
        let decoded = oneasr_core::text_decode::decode(&bytes).map_err(|err| format!("{err:?}"))?;
        doc_from_parsed_text(
            &decoded.text,
            format,
            file_name_of(path),
            SubtitleSourceKind::External,
            Some(path.to_path_buf()),
        )
    }

    fn doc_from_history(
        &self,
        id: &str,
        cx: &mut Context<Self>,
    ) -> Result<SubtitleDocState, String> {
        let entries = self.history.read(cx).state().all_entries();
        let entry = entries
            .iter()
            .find(|entry| entry.id == id)
            .cloned()
            .ok_or_else(|| "history entry not found".to_string())?;
        let title = entry.stem.clone();
        doc_from_history_entry(&entry, SubtitleSourceKind::History, title)
    }

    fn doc_from_task(&self, id: &str, cx: &mut Context<Self>) -> Result<SubtitleDocState, String> {
        let task = self
            .queue
            .find_task(id)
            .cloned()
            .ok_or_else(|| "task not found".to_string())?;
        // 完成的任务在历史里有同一跑的副本（含原始时间轴）：优先用它，
        // 与历史打开同一条路；找不到副本再解析任务输出旁的带时间文件。
        let absolute = std::path::absolute(&task.path).unwrap_or_else(|_| task.path.clone());
        let entries = self.history.read(cx).state().all_entries();
        let matched = entries
            .iter()
            .find(|entry| entry.source == absolute && entry.alignment == task.has_script());
        if let Some(entry) = matched {
            let entry = entry.clone();
            if let Ok(mut state) =
                doc_from_history_entry(&entry, SubtitleSourceKind::Task, task.name.clone())
            {
                if state.fallback_language.trim().is_empty() && !task.language.trim().is_empty() {
                    state.set_fallback_language(&task.language);
                }
                return Ok(state);
            }
            // 历史副本不可用时继续往下，用任务输出旁的成品文件。
        }
        if let Some(output) = &task.output_file
            && let Some(candidate) = first_existing_timed_file(output)
        {
            return self.doc_from_external(&candidate).map(|mut state| {
                state.kind = SubtitleSourceKind::Task;
                // 任务输出的原地只读引用：保存走另存为，不覆写跑批产物。
                state.source_path = None;
                state.set_fallback_language(&task.language);
                state
            });
        }
        Err("no timed subtitle output for this task".to_string())
    }

    /// 「重新生成」：脏文档先确认（确认后仍可撤销），干净时直接按原始
    /// 时间轴整表替换条目。替换只经 `replace_all`，留一步撤销。
    pub(crate) fn regenerate_subtitle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.subtitle.is_none() {
            return;
        }
        // 未回车输入先校验提交；不合法保留输入并停下，不进入重新生成。
        if !self.try_commit_subtitle_edit(cx) {
            return;
        }
        let Some(state) = self.subtitle.as_ref() else {
            return;
        };
        if state.regen.is_none() {
            self.notice = Some(Notice::warn(crate::i18n::t(L::SE_NO_TIMELINE_TIP)));
            cx.notify();
            return;
        }
        if state.doc.is_dirty() {
            self.present_confirm(
                window,
                cx,
                Confirm {
                    kind: crate::app::confirm::ConfirmKind::RegenerateSubtitle,
                    title: crate::i18n::t(L::SE_REGEN_TITLE).to_owned(),
                    body: crate::i18n::t(L::SE_REGEN_DESC).to_owned(),
                    primary: crate::i18n::t(L::SE_REGENERATE).to_owned(),
                    secondary: None,
                    cancel: crate::i18n::t(L::HISTORY_EXPORT_CANCEL).to_owned(),
                    primary_danger: false,
                    secondary_danger: false,
                },
            );
            return;
        }
        self.do_regenerate_subtitle(cx);
    }

    pub(super) fn do_regenerate_subtitle(&mut self, cx: &mut Context<Self>) {
        if !self.try_commit_subtitle_edit(cx) {
            return;
        }
        let Some(info) = self.subtitle.as_ref().and_then(|state| state.regen.clone()) else {
            return;
        };
        let outcome = info.generate_with_karaoke();
        match outcome {
            Ok((cues, karaoke)) if !cues.is_empty() => {
                self.cancel_subtitle_edit(cx);
                if let Some(state) = self.subtitle.as_mut() {
                    state.doc.replace_all(cues);
                    state.karaoke = Arc::new(karaoke);
                    state.refresh_measurement();
                    state.select_single(0);
                    self.sync_style_from_doc(cx);
                }
                self.clamp_playhead_to_duration();
                self.subtitle_scroll
                    .scroll_to_item(0, ScrollStrategy::Center);
                self.notice = Some(Notice::info(crate::i18n::t(L::SE_REGENERATE)));
            }
            Ok(_) => {
                self.notice = Some(Notice::error(crate::i18n::t(L::SE_OPEN_FAILED)));
            }
            Err(err) => {
                self.notice =
                    Some(Notice::error(crate::i18n::t(L::SE_OPEN_FAILED)).with_detail(err));
            }
        }
        cx.notify();
    }

    pub(crate) fn select_subtitle_cue(&mut self, ix: usize, cx: &mut Context<Self>) {
        // 选中别的条目前先校验提交正在编辑的那条；不通过就停在原地。
        if self
            .subtitle_editing_ix()
            .is_some_and(|editing| editing != ix)
            && !self.try_commit_subtitle_edit(cx)
        {
            cx.notify();
            return;
        }
        if let Some(state) = self.subtitle.as_mut()
            && ix < state.doc.len()
        {
            state.select_single(ix);
            self.sync_style_from_doc(cx);
        }
        cx.notify();
    }

    /// 列表/时间轴行点击的统一选择入口：与任务列表一致的修饰键契约。
    /// 返回 true 表示这次是普通点击（调用方可以 seek）；带修饰键不 seek。
    pub(crate) fn click_subtitle_cue(
        &mut self,
        ix: usize,
        shift: bool,
        ctrl_or_cmd: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        if self
            .subtitle_editing_ix()
            .is_some_and(|editing| editing != ix)
            && !self.try_commit_subtitle_edit(cx)
        {
            cx.notify();
            return false;
        }
        if let Some(state) = self.subtitle.as_mut()
            && ix < state.doc.len()
        {
            if shift {
                state.range_select(ix, ctrl_or_cmd);
            } else if ctrl_or_cmd {
                state.toggle_select(ix);
            } else {
                state.select_single(ix);
            }
            self.sync_style_from_doc(cx);
        }
        cx.notify();
        !shift && !ctrl_or_cmd
    }

    pub(crate) fn move_subtitle_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        // 键盘上下移动选条：先提交正在编辑的那条，提交不通过就停在原地。
        if self.subtitle_edit.is_some() {
            self.commit_subtitle_edit(cx);
            if self.subtitle_edit.is_some() {
                return;
            }
        }
        let Some(state) = self.subtitle.as_mut() else {
            return;
        };
        if state.doc.is_empty() {
            return;
        }
        let current = state.selected.unwrap_or(0) as isize;
        let next = (current + delta).clamp(0, state.doc.len() as isize - 1) as usize;
        state.select_single(next);
        self.sync_style_from_doc(cx);
        self.subtitle_scroll
            .scroll_to_item(next, ScrollStrategy::Center);
        cx.notify();
    }

    /// 键盘上下移动选条并 seek 到新条起点（列表与行焦点共用）。
    pub(crate) fn select_subtitle_relative(
        &mut self,
        delta: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.move_subtitle_selection(delta, cx);
        if let Some(ms) = self.subtitle_state().and_then(|state| {
            state
                .selected
                .and_then(|ix| state.doc.get(ix))
                .map(|cue| cue.start_ms)
        }) {
            self.seek_to_cue_selection(ms as i64, window, cx);
        }
    }

    /// R：从当前选中条（没有选中时取播放头所在条）重播。
    pub(crate) fn replay_current_cue(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let target = self.subtitle.as_ref().and_then(|state| {
            let selected = state
                .selected
                .and_then(|ix| state.doc.get(ix))
                .map(|cue| cue.start_ms);
            let now = self.subtitle_style.position_ms;
            let active = state
                .doc
                .cues()
                .iter()
                .find(|cue| cue.start_ms <= now && now < cue.end_ms)
                .map(|cue| cue.start_ms);
            selected.or(active)
        });
        let Some(start) = target else {
            return false;
        };
        if self.subtitle_style.playing {
            self.stop_preview();
        }
        self.seek_to_cue_selection(start as i64, window, cx);
        self.toggle_play(cx);
        self.subtitle_style.suppress_karaoke = false;
        cx.notify();
        true
    }

    /// Shift+↑/↓：从锚点扩选到新位置，不 seek（修饰键不改变播放头）。
    pub(crate) fn extend_subtitle_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.subtitle_edit.is_some() {
            self.commit_subtitle_edit(cx);
            if self.subtitle_edit.is_some() {
                return;
            }
        }
        let Some(state) = self.subtitle.as_mut() else {
            return;
        };
        if let Some(next) = state.extend_selection(delta) {
            self.sync_style_from_doc(cx);
            self.subtitle_scroll
                .scroll_to_item(next, ScrollStrategy::Center);
            cx.notify();
        }
    }

    /// Shift+Home/End：从锚点选到首条/末条，不 seek。
    pub(crate) fn select_subtitle_to_edge(&mut self, to_end: bool, cx: &mut Context<Self>) {
        if !self.try_commit_subtitle_edit(cx) {
            cx.notify();
            return;
        }
        let Some(state) = self.subtitle.as_mut() else {
            return;
        };
        let Some(last) = state.doc.len().checked_sub(1) else {
            return;
        };
        let target = if to_end { last } else { 0 };
        state.range_select(target, false);
        self.sync_style_from_doc(cx);
        self.subtitle_scroll
            .scroll_to_item(target, ScrollStrategy::Center);
        cx.notify();
    }

    pub(crate) fn subtitle_select_all(&mut self, cx: &mut Context<Self>) {
        if self.subtitle_edit.is_some() {
            self.commit_subtitle_edit(cx);
            if self.subtitle_edit.is_some() {
                return;
            }
        }
        if let Some(state) = self.subtitle.as_mut() {
            state.select_all();
        }
        cx.notify();
    }

    /// Esc 退出多选：只保留主选中条目。
    pub(crate) fn collapse_subtitle_selection(&mut self, cx: &mut Context<Self>) -> bool {
        let collapsed = self
            .subtitle
            .as_mut()
            .is_some_and(|state| state.collapse_selection());
        if collapsed {
            cx.notify();
        }
        collapsed
    }

    /// 右键命中行：该行已在多选集合里就保留多选，否则单选该行。
    pub(crate) fn prepare_subtitle_context_selection(&mut self, ix: usize, cx: &mut Context<Self>) {
        if let Some(state) = self.subtitle.as_mut()
            && ix < state.doc.len()
        {
            if state.selection_count() >= 2 && state.is_selected(ix) {
                return;
            }
            state.select_single(ix);
        }
        cx.notify();
    }

    pub(crate) fn subtitle_copy_text(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.subtitle.as_ref() else {
            return;
        };
        let idxs = state.selected_indices();
        let Some(last) = idxs.last().copied() else {
            return;
        };
        let _ = last;
        let text = idxs
            .iter()
            .filter_map(|&ix| state.doc.get(ix))
            .map(|cue| cue.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        if text.is_empty() {
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.notice = Some(Notice::ok(crate::i18n::se_copied(idxs.len())));
        cx.notify();
    }

    pub(crate) fn begin_subtitle_edit(
        &mut self,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.subtitle_editing_ix() == Some(ix) {
            if let Some(state) = self.subtitle.as_mut() {
                state.select_single(ix);
                self.sync_style_from_doc(cx);
            }
            cx.notify();
            return;
        }
        if self.subtitle_edit.is_some() {
            self.commit_subtitle_edit(cx);
            if self.subtitle_edit.is_some() {
                return;
            }
        }
        let Some(cue) = self
            .subtitle_state()
            .and_then(|state| state.doc.get(ix))
            .cloned()
        else {
            return;
        };
        if let Some(state) = self.subtitle.as_mut() {
            state.select_single(ix);
            self.sync_style_from_doc(cx);
        }
        let mut make_input = |value: String, cx: &mut Context<Self>| {
            cx.new(|cx| {
                gpui_kit::component::input::InputState::new(window, cx).default_value(value)
            })
        };
        let start_state = make_input(format_srt_timestamp(cue.start_ms), cx);
        let end_state = make_input(format_srt_timestamp(cue.end_ms), cx);
        // 正文是多行输入（submit_on_enter：Enter 交给订阅处理、Shift+Enter 换行），
        // cue.text 原样带入不压换行；时间仍是单行输入。
        let text_state = cx.new(|cx| {
            gpui_kit::component::input::TextareaState::new(window, cx)
                .default_value(cue.text.clone())
                .submit_on_enter(true)
        });
        let mut subs = Vec::new();
        subs.push(
            cx.subscribe_in(&start_state, window, |this, _, event, window, cx| {
                use gpui_kit::component::input::InputEvent;
                match event {
                    InputEvent::Change => this.refresh_subtitle_edit_dirty(cx),
                    InputEvent::PressEnter { shift: false, .. } => {
                        this.commit_and_focus_subtitles(window, cx);
                    }
                    _ => {}
                }
            }),
        );
        subs.push(
            cx.subscribe_in(&end_state, window, |this, _, event, window, cx| {
                use gpui_kit::component::input::InputEvent;
                match event {
                    InputEvent::Change => this.refresh_subtitle_edit_dirty(cx),
                    InputEvent::PressEnter { shift: false, .. } => {
                        this.commit_and_focus_subtitles(window, cx);
                    }
                    _ => {}
                }
            }),
        );
        subs.push(
            cx.subscribe_in(&text_state, window, |this, input, event, window, cx| {
                use gpui_kit::component::input::InputEvent;
                match event {
                    InputEvent::Change => this.refresh_subtitle_edit_dirty(cx),
                    InputEvent::PressEnter {
                        shift: false,
                        secondary,
                    } => {
                        let field = input.read(cx);
                        if field.is_composing() {
                            return;
                        }
                        let value = field.value();
                        let (left, right) = value.split_at(field.cursor());
                        if crate::keymap::split_on_enter(&this.settings().keybindings, *secondary)
                            && !left.trim().is_empty()
                            && !right.trim().is_empty()
                        {
                            this.subtitle_split_edit_at_cursor(window, cx);
                        } else {
                            this.commit_and_focus_subtitles(window, cx);
                        }
                    }
                    _ => {}
                }
            }),
        );
        self.subtitle_edit_subs = subs;
        self.subtitle_edit_dirty = false;
        self.subtitle_edit = Some((ix, start_state.clone(), end_state, text_state.clone()));
        text_state.read(cx).focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    /// 校验失败时保留输入，阻止切换到其他行或播放控件。
    pub(crate) fn commit_and_focus_subtitles(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.try_commit_subtitle_edit(cx) {
            return false;
        }
        self.subtitle_focus.focus(window, cx);
        true
    }

    /// 提交编辑行：时间解析不过或结束早于开始时保持编辑态并报错，
    /// 不把半成品写进文档；通过才一次写入文字与时间。
    pub(crate) fn commit_subtitle_edit(&mut self, cx: &mut Context<Self>) {
        let Some(edit) = self.subtitle_edit.take() else {
            return;
        };
        let subs = std::mem::take(&mut self.subtitle_edit_subs);
        let (ix, start_state, end_state, text_state) = edit;
        let start_raw = start_state.read(cx).value().trim().to_owned();
        let end_raw = end_state.read(cx).value().trim().to_owned();
        // 正文原样提交（不 trim）：只调时间时输入值与原文逐字相同，
        // set_cue 不会顺带改掉正文（多行、首尾空白都保留）。
        let text = text_state.read(cx).value().to_string();
        let restore = |this: &mut Self| {
            this.subtitle_edit = Some((ix, start_state, end_state, text_state));
            this.subtitle_edit_subs = subs;
        };
        let Some(start_ms) = parse_timestamp(&start_raw) else {
            restore(self);
            self.refresh_subtitle_edit_dirty(cx);
            self.notice = Some(Notice::error(crate::i18n::se_bad_time(&start_raw)));
            cx.notify();
            return;
        };
        let Some(end_ms) = parse_timestamp(&end_raw) else {
            restore(self);
            self.refresh_subtitle_edit_dirty(cx);
            self.notice = Some(Notice::error(crate::i18n::se_bad_time(&end_raw)));
            cx.notify();
            return;
        };
        let outcome = self
            .subtitle
            .as_mut()
            .map(|state| state.doc.set_cue(ix, text, start_ms, end_ms));
        match outcome {
            Some(Ok(())) => {
                if let Some(state) = self.subtitle.as_mut() {
                    state.refresh_measurement();
                }
                self.clamp_playhead_to_duration();
                self.subtitle_edit_dirty = false;
            }
            Some(Err(_)) => {
                restore(self);
                self.refresh_subtitle_edit_dirty(cx);
                self.notice = Some(Notice::error(crate::i18n::t(L::SE_TIME_ORDER)));
            }
            None => {}
        }
        cx.notify();
    }

    pub(crate) fn cancel_subtitle_edit(&mut self, cx: &mut Context<Self>) {
        if self.subtitle_edit.take().is_some() {
            self.subtitle_edit_subs.clear();
            self.subtitle_edit_dirty = false;
            cx.notify();
        }
    }

    /// 连续校对：校验提交当前行后，直接进入下/上一条的正文编辑。
    /// 时间不合法、首尾无相邻行时停在原地保留输入，不覆盖也不回绕。
    pub(crate) fn continue_subtitle_edit(
        &mut self,
        delta: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(edit) = self.subtitle_edit.clone() else {
            return;
        };
        let ix = edit.0;
        // IME 组合中按键属于输入法，不提交也不切行。
        if subtitle_edit_is_composing(&edit, cx) {
            return;
        }
        // 首尾没有相邻行时先返回：输入框和草稿原样保留，连当前行也不提交。
        let total = self
            .subtitle_state()
            .map(|state| state.doc.len())
            .unwrap_or(0);
        let Some(next) = ix.checked_add_signed(delta).filter(|&n| n < total) else {
            self.notice = Some(Notice::info(if delta > 0 {
                crate::i18n::t(L::SE_CONTINUE_EDIT_LAST)
            } else {
                crate::i18n::t(L::SE_CONTINUE_EDIT_FIRST)
            }));
            cx.notify();
            return;
        };
        if !self.try_commit_subtitle_edit(cx) {
            cx.notify();
            return;
        }
        self.begin_subtitle_edit(next, window, cx);
        if self.subtitle_editing_ix() != Some(next) {
            return;
        }
        self.subtitle_scroll
            .scroll_to_item(next, ScrollStrategy::Center);
        let Some(cue) = self
            .subtitle_state()
            .and_then(|state| state.doc.get(next))
            .cloned()
        else {
            return;
        };
        self.seek_to_cue_selection(cue.start_ms as i64, window, cx);
        let has_media = self.subtitle_style.video.is_some()
            || self
                .subtitle
                .as_ref()
                .is_some_and(|state| state.media_path.is_some());
        if has_media {
            // 与 play_subtitle_selection 同序：先启动播放并确认 playing，
            // 再写入目标条边界；toggle_play 会把 selection_playback 清为 None。
            self.stop_preview();
            self.subtitle_style.selection_playback = None;
            self.toggle_play(cx);
            if self.subtitle_style.playing {
                self.subtitle_style.selection_playback = Some((cue.start_ms, cue.end_ms));
            }
        }
        cx.notify();
    }

    fn clamp_subtitle_selection(&mut self, cx: &mut Context<Self>) {
        if let Some(state) = self.subtitle.as_mut() {
            state.clamp_selection();
        }
        self.sync_style_from_doc(cx);
    }

    pub(crate) fn subtitle_add_cue(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.subtitle_edit.is_some() {
            self.commit_subtitle_edit(cx);
            if self.subtitle_edit.is_some() {
                return;
            }
        }
        let inserted = self
            .subtitle
            .as_mut()
            .and_then(|state| state.doc.insert_after(state.selected));
        if let Some(ix) = inserted {
            if let Some(state) = self.subtitle.as_mut() {
                state.refresh_measurement();
                state.select_single(ix);
                self.sync_style_from_doc(cx);
            }
            self.subtitle_scroll
                .scroll_to_item(ix, ScrollStrategy::Center);
            self.begin_subtitle_edit(ix, window, cx);
        }
        cx.notify();
    }

    pub(crate) fn subtitle_delete_cue(&mut self, cx: &mut Context<Self>) {
        // 先校验提交活动编辑：不合法就保留输入停下，不静默丢弃后删除。
        if !self.try_commit_subtitle_edit(cx) {
            cx.notify();
            return;
        }
        let Some(state) = self.subtitle.as_ref() else {
            return;
        };
        let mut idxs = state.selected_indices();
        if idxs.is_empty()
            && let Some(ix) = state.selected
        {
            idxs.push(ix);
        }
        if idxs.is_empty() {
            return;
        }
        let count = idxs.len();
        let first_ix = idxs[0];
        let deleted = self
            .subtitle
            .as_mut()
            .is_some_and(|state| state.doc.delete_many(&idxs));
        if deleted {
            if let Some(state) = self.subtitle.as_mut() {
                state.refresh_measurement();
                let next = first_ix.min(state.doc.len().saturating_sub(1));
                if state.doc.is_empty() {
                    state.selected = None;
                    state.selection.clear();
                    state.selection_anchor = None;
                } else {
                    state.select_single(next);
                }
            }
            self.clamp_subtitle_selection(cx);
            self.clamp_playhead_to_duration();
            let mut notice = Notice::info(if count == 1 {
                crate::i18n::t(L::SE_CUE_DELETED).to_owned()
            } else {
                crate::i18n::se_cues_deleted(count)
            });
            notice.channel = Some("subtitle-delete");
            self.notice = Some(notice);
        }
        cx.notify();
    }

    /// 只改时间不改正文后，把原键上的逐字计时复制到新时间键；旧键保留，
    /// 所以撤销回原时间后逐字高亮仍能命中。
    pub(crate) fn remap_karaoke_times(&mut self, before: &[(usize, oneasr_core::Cue)]) {
        let Some(state) = self.subtitle.as_mut() else {
            return;
        };
        type KaraokeKey = (u64, u64, String);
        let mut added: Vec<(KaraokeKey, Arc<[KaraokeSegment]>)> = Vec::new();
        for (ix, old) in before {
            let Some(new) = state.doc.get(*ix) else {
                continue;
            };
            if old.text != new.text || (old.start_ms == new.start_ms && old.end_ms == new.end_ms) {
                continue;
            }
            let old_key = (old.start_ms, old.end_ms, old.text.clone());
            if let Some(segments) = state.karaoke.get(&old_key) {
                let new_key = (new.start_ms, new.end_ms, new.text.clone());
                if !state.karaoke.contains_key(&new_key) {
                    added.push((new_key, segments.clone()));
                }
            }
        }
        if !added.is_empty() {
            let mut map = (*state.karaoke).clone();
            for (key, segments) in added {
                map.insert(key, segments);
            }
            state.karaoke = Arc::new(map);
        }
    }

    /// 批量时间偏移（毫秒）：按边界钳制，避免负时间与相邻未选条目重叠；
    /// 整批只记一步撤销。
    pub(crate) fn subtitle_shift_selected_times(
        &mut self,
        delta_ms: i64,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.try_commit_subtitle_edit(cx) {
            cx.notify();
            return false;
        }
        let Some(state) = self.subtitle.as_ref() else {
            return false;
        };
        let idxs = state.selected_indices();
        if idxs.is_empty() {
            return false;
        }
        let requested = delta_ms;
        let before: Vec<(usize, oneasr_core::Cue)> = self
            .subtitle
            .as_ref()
            .map(|state| {
                idxs.iter()
                    .filter_map(|&ix| state.doc.get(ix).map(|c| (ix, c.clone())))
                    .collect()
            })
            .unwrap_or_default();
        let applied = self.subtitle.as_mut().and_then(|state| {
            let applied = state.doc.shift_times(&idxs, requested);
            if applied.is_some() {
                state.refresh_measurement();
            }
            applied
        });
        if applied.is_some() {
            self.remap_karaoke_times(&before);
        }
        if let Some(applied) = applied {
            self.clamp_playhead_to_duration();
            let mut text = crate::i18n::t(L::SE_OFFSET_APPLIED).to_owned();
            if applied != requested {
                text.push_str(" · ");
                text.push_str(crate::i18n::t(L::SE_OFFSET_BLOCKED));
            }
            self.notice = Some(Notice::info(text));
            cx.notify();
            true
        } else {
            self.notice = Some(Notice::warn(crate::i18n::t(L::SE_OFFSET_BLOCKED)));
            cx.notify();
            false
        }
    }

    pub(crate) fn subtitle_split_cue(&mut self, cx: &mut Context<Self>) {
        if self
            .subtitle
            .as_ref()
            .is_some_and(|state| state.selection_count() >= 2)
        {
            self.notice = Some(Notice::warn(crate::i18n::t(L::SE_SPLIT_SINGLE_ONLY)));
            cx.notify();
            return;
        }
        self.split_subtitle(true, cx);
    }

    pub(crate) fn subtitle_split_at_playhead(&mut self, cx: &mut Context<Self>) -> bool {
        if self
            .subtitle
            .as_ref()
            .is_some_and(|state| state.selection_count() >= 2)
        {
            self.notice = Some(Notice::warn(crate::i18n::t(L::SE_SPLIT_SINGLE_ONLY)));
            cx.notify();
            return false;
        }
        self.split_subtitle(false, cx)
    }

    fn split_subtitle(&mut self, use_selection: bool, cx: &mut Context<Self>) -> bool {
        if !self.try_commit_subtitle_edit(cx) {
            return false;
        }
        self.cancel_cue_drag(cx);
        let now = self.subtitle_style.position_ms;
        let Some(state) = self.subtitle.as_mut() else {
            return false;
        };
        let inside = |c: &oneasr_core::Cue| c.start_ms < now && now < c.end_ms;
        // 工具栏只处理选中行，快捷键只处理播放头所在行。
        let selected = state.selected;
        let ix = if use_selection {
            selected
        } else {
            selected
                .filter(|&ix| state.doc.get(ix).is_some_and(inside))
                .or_else(|| state.doc.cues().iter().position(inside))
        };
        let Some(ix) = ix else {
            return false;
        };
        let Some(cue) = state.doc.get(ix).cloned() else {
            return false;
        };
        let target = if inside(&cue) {
            SplitTarget::Playhead(now)
        } else {
            SplitTarget::Smart
        };
        if state.split_cue(ix, cue, target).is_none() {
            self.notice = Some(Notice::warn(crate::i18n::t(L::SE_NO_SPLIT_POINT)));
            cx.notify();
            return false;
        }
        state.refresh_measurement();
        state.select_single(ix);
        self.sync_style_from_doc(cx);
        self.clamp_playhead_to_duration();
        cx.notify();
        true
    }

    pub(crate) fn subtitle_align_cue_edge_to_playhead(
        &mut self,
        align_start: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.try_commit_subtitle_edit(cx) {
            return false;
        }
        self.cancel_cue_drag(cx);
        let duration = self.transport_duration();
        let Some(state) = self.subtitle.as_mut() else {
            return false;
        };
        let Some(ix) = state.selected else {
            return false;
        };
        let Some((start, end)) = super::subtitle_timeline::aligned_cue_edge(
            state.doc.cues(),
            ix,
            align_start,
            self.subtitle_style.position_ms,
            duration,
        ) else {
            return false;
        };
        let before = state.doc.get(ix).cloned().map(|c| (ix, c));
        if state.doc.set_times(ix, start, end).is_err() {
            return false;
        }
        state.refresh_measurement();
        if let Some(before) = before {
            self.remap_karaoke_times(&[before]);
        }
        self.clamp_playhead_to_duration();
        cx.notify();
        true
    }

    pub(crate) fn subtitle_merge_cue(&mut self, cx: &mut Context<Self>) {
        if self.subtitle_edit.is_some() {
            self.commit_subtitle_edit(cx);
            if self.subtitle_edit.is_some() {
                return;
            }
        }
        let Some(state) = self.subtitle.as_ref() else {
            return;
        };
        if state.selection_count() >= 2 && state.contiguous_selection().is_none() {
            self.notice = Some(Notice::warn(crate::i18n::t(L::SE_MERGE_CONTIGUOUS)));
            cx.notify();
            return;
        }
        let contiguous = state.contiguous_selection();
        let merged = match contiguous {
            Some((start, end)) if end > start => self
                .subtitle
                .as_mut()
                .is_some_and(|state| state.doc.merge_range(start, end))
                .then_some(start),
            _ => {
                let selected = state.selected;
                selected.filter(|&ix| {
                    self.subtitle
                        .as_mut()
                        .is_some_and(|state| state.doc.merge_with_next(ix))
                })
            }
        };
        if let Some(ix) = merged {
            if let Some(state) = self.subtitle.as_mut() {
                state.refresh_measurement();
                state.select_single(ix);
            }
            self.sync_style_from_doc(cx);
            self.clamp_playhead_to_duration();
        }
        cx.notify();
    }

    /// 按正文光标拆分当前编辑条目：读取编辑框正文、时间与光标字节偏移，
    /// 一次补丁拆成两段并退出编辑；时间/正文非法时保留编辑并报错。
    pub(crate) fn subtitle_split_edit_at_cursor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self
            .subtitle
            .as_ref()
            .is_some_and(|state| state.selection_count() >= 2)
        {
            self.notice = Some(Notice::warn(crate::i18n::t(L::SE_SPLIT_SINGLE_ONLY)));
            cx.notify();
            return false;
        }
        let Some((ix, start_state, end_state, text_state)) = self.subtitle_edit.as_ref() else {
            return false;
        };
        let (ix, start_state, end_state, text_state) = (
            *ix,
            start_state.clone(),
            end_state.clone(),
            text_state.clone(),
        );
        let start_raw = start_state.read(cx).value().trim().to_owned();
        let end_raw = end_state.read(cx).value().trim().to_owned();
        let Some(start_ms) = parse_timestamp(&start_raw) else {
            self.notice = Some(Notice::error(crate::i18n::se_bad_time(&start_raw)));
            cx.notify();
            return false;
        };
        let Some(end_ms) = parse_timestamp(&end_raw) else {
            self.notice = Some(Notice::error(crate::i18n::se_bad_time(&end_raw)));
            cx.notify();
            return false;
        };
        if end_ms < start_ms {
            self.notice = Some(Notice::error(crate::i18n::t(L::SE_TIME_ORDER)));
            cx.notify();
            return false;
        }
        let text = text_state.read(cx).value().to_string();
        let offset = text_state.read(cx).cursor();
        let Some(state) = self.subtitle.as_mut() else {
            return false;
        };
        let cue = oneasr_core::Cue {
            index: ix + 1,
            start_ms,
            end_ms,
            text,
        };
        let Some(new_ix) = state.split_cue(ix, cue, SplitTarget::Cursor(offset)) else {
            self.notice = Some(Notice::warn(crate::i18n::t(L::SE_NO_SPLIT_POINT)));
            cx.notify();
            return false;
        };
        state.refresh_measurement();
        state.select_single(ix);
        self.subtitle_edit = None;
        self.subtitle_edit_subs.clear();
        self.subtitle_edit_dirty = false;
        self.sync_style_from_doc(cx);
        self.clamp_playhead_to_duration();
        self.subtitle_scroll
            .scroll_to_item(new_ix, ScrollStrategy::Center);
        self.subtitle_focus.focus(window, cx);
        cx.notify();
        true
    }

    pub(crate) fn subtitle_undo(&mut self, cx: &mut Context<Self>) {
        // 先校验提交活动编辑：不合法就保留输入停下，不静默丢弃后撤销。
        if !self.try_commit_subtitle_edit(cx) {
            cx.notify();
            return;
        }
        if let Some(state) = self.subtitle.as_mut()
            && state.doc.undo()
        {
            state.refresh_measurement();
            if self
                .notice
                .as_ref()
                .is_some_and(|n| n.channel == Some("subtitle-delete"))
            {
                self.notice = None;
            }
        }
        // 撤销可能回退样式：同步镜像，预览/检查器立刻跟上文档。
        self.clamp_subtitle_selection(cx);
        self.clamp_playhead_to_duration();
        cx.notify();
    }

    /// 全局重做（Ctrl+Shift+Z）：只在字幕编辑页有对象；队列没有重做栈。
    pub(crate) fn redo_last(&mut self, cx: &mut Context<Self>) {
        if self.screen == Screen::SubtitleEdit {
            self.subtitle_redo(cx);
        }
    }

    pub(crate) fn subtitle_redo(&mut self, cx: &mut Context<Self>) {
        if !self.try_commit_subtitle_edit(cx) {
            cx.notify();
            return;
        }
        if let Some(state) = self.subtitle.as_mut()
            && state.doc.redo()
        {
            state.refresh_measurement();
        }
        // 重做可能恢复样式：同步镜像（同撤销）。
        self.clamp_subtitle_selection(cx);
        self.clamp_playhead_to_duration();
        cx.notify();
    }

    /// 需走另存为的统一条件（工具栏保存与 Ctrl+S 全局保存共用）：
    /// 无回写来源，或样式未存且当前来源装不下样式（非可覆写 ASS）。
    /// 已关联 SRT 但样式未存时为 true；另存默认名由 pick_subtitle_save_as
    /// 在样式未存时给 .ass。退出路径不经此路由，仍靠 save_subtitle_now
    /// 的 Err 拦下不误退。
    pub(crate) fn subtitle_save_as_needed(&self) -> bool {
        self.subtitle.as_ref().is_some_and(|state| {
            state.source_path.is_none() || (state.doc.style_dirty() && !can_overwrite_ass(state))
        })
    }

    /// 写回可回写文件并清脏（保存按钮与全局保存共用）。返回错误详情。
    pub(crate) fn save_subtitle_now(&mut self) -> Result<(), String> {
        let Some(state) = self.subtitle.as_mut() else {
            return Ok(());
        };
        if !state.doc.is_dirty() {
            return Ok(());
        }
        let Some(path) = state.source_path.clone() else {
            return Err(crate::i18n::t(L::SE_NO_SOURCE_TIP).to_owned());
        };
        // 样式还没进任何文件、原地目标又不是可覆写 ASS 时，写下去会丢样式
        // 还误清脏：拒绝写入并双语提示另存 ASS。退出保存靠这条 Err 停留
        // 在编辑页；Ctrl+S 无来源时由上层路由到另存（默认名给 .ass）。
        if state.doc.style_dirty() && state.source_format != FinishedFormat::Ass {
            return Err(crate::i18n::t(L::SE_STYLE_NOT_SAVED_SAVE_AS_ASS).to_owned());
        }
        let style = state.doc.style().clone();
        let text = render_document(
            state,
            state.source_format,
            &style,
            self.subtitle_style.dimensions(),
        );
        write_subtitle_file(&path, &text)?;
        state.doc.mark_saved();
        Ok(())
    }

    pub(crate) fn save_subtitle(&mut self, cx: &mut Context<Self>) {
        self.commit_subtitle_edit(cx);
        if self.subtitle_edit.is_some() || !self.subtitle_dirty() {
            cx.notify();
            return;
        }
        // 无回写来源，或样式未存且当前来源装不下样式（非可覆写 ASS）：
        // 都走另存为；样式未存时另存默认名/无扩展名都落到 ASS。
        if self.subtitle_save_as_needed() {
            self.pick_subtitle_save_as(cx);
            return;
        }
        match self.save_subtitle_now() {
            Ok(()) => {
                self.beep(crate::sfx::Sfx::Click);
                self.notice = Some(Notice::ok(crate::i18n::t(L::SE_SAVED)));
            }
            Err(err) => {
                self.notice = Some(Notice::error(err));
            }
        }
        cx.notify();
    }

    pub(crate) fn subtitle_picked(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        self.picking = false;
        let Some(path) = path else {
            cx.notify();
            return;
        };
        let request = SubtitleOpenRequest::External(path);
        // 先校验提交未回车输入：失败保留输入，不打开。
        if !self.try_commit_subtitle_edit(cx) {
            cx.notify();
            return;
        }
        if self.subtitle_dirty() {
            // 有未保存修改：不在这里径直 load。暂存请求，泵循环拿到
            // 窗口句柄后 present_pending_subtitle_open 会走
            // request_open_subtitle 的放弃确认（见 app/mod.rs start_pump）。
            self.subtitle_pending_open = Some(request);
            cx.notify();
            return;
        }
        self.load_subtitle(request, cx);
    }

    pub(crate) fn subtitle_save_as_picked(
        &mut self,
        path: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        self.picking = false;
        let Some(path) = path else {
            cx.notify();
            return;
        };
        // 统一先校验提交活动编辑：失败保留输入，本次另存不执行。
        if !self.try_commit_subtitle_edit(cx) {
            cx.notify();
            return;
        }
        // 无扩展名时：样式还没存进文件就默认 ASS（唯一装得下样式的格式），
        // 否则维持原来的默认 SRT；未知扩展名维持原行为（默认 SRT）。
        let style_dirty = self
            .subtitle
            .as_ref()
            .is_some_and(|state| state.doc.style_dirty());
        let format = path
            .extension()
            .and_then(|ext| ext.to_str())
            .and_then(FinishedFormat::from_extension)
            .unwrap_or(if style_dirty && path.extension().is_none() {
                FinishedFormat::Ass
            } else {
                FinishedFormat::Srt
            });
        let target = ensure_subtitle_extension(&path, format);
        // 回报「样式仍未存」给外层的提示判定：只有 ASS 写回了样式元数据。
        let outcome = self.subtitle.as_mut().map(|state| {
            let style_pending = state.doc.style_dirty() && format != FinishedFormat::Ass;
            let style = state.doc.style().clone();
            let text = render_document(state, format, &style, self.subtitle_style.dimensions());
            write_subtitle_file(&target, &text)?;
            state.title = file_name_of(&target);
            state.source_path = Some(target.clone());
            state.blocked_source_path = None;
            state.source_format = format;
            if format == FinishedFormat::Ass {
                state.doc.mark_saved();
            } else {
                // SRT/VTT/LRC 不写样式：只清条目脏，样式脏如实保留。
                state.doc.mark_cues_saved();
            }
            Ok::<bool, String>(style_pending)
        });
        match outcome {
            Some(Ok(true)) => {
                self.notice = Some(Notice::warn(crate::i18n::t(
                    L::SE_STYLE_NOT_SAVED_AFTER_SAVE_AS,
                )));
            }
            Some(Ok(false)) => {
                self.notice = Some(Notice::ok(crate::i18n::t(L::SE_SAVED)));
            }
            Some(Err(err)) => {
                self.notice = Some(Notice::error(err));
            }
            None => {}
        }
        cx.notify();
    }

    pub(crate) fn subtitle_export_picked(
        &mut self,
        path: Option<PathBuf>,
        format: FinishedFormat,
        selected_only: bool,
        cx: &mut Context<Self>,
    ) {
        self.picking = false;
        let Some(path) = path else {
            cx.notify();
            return;
        };
        // 统一先校验提交活动编辑：失败保留输入，本次导出不执行。
        if !self.try_commit_subtitle_edit(cx) {
            cx.notify();
            return;
        }
        let Some(state) = self.subtitle.as_ref() else {
            return;
        };
        // 导出用文档样式（镜像可能还没同步到），且不改变当前文档的
        // 来源、格式与脏状态——导出只是写一份副本。
        let style = state.doc.style().clone();
        let (text, style_dropped) = if selected_only {
            let idxs = state.selected_indices();
            if idxs.is_empty() {
                self.notice = Some(Notice::warn(crate::i18n::t(L::SE_NO_CUE)));
                cx.notify();
                return;
            }
            let cues: Vec<oneasr_core::Cue> = idxs
                .iter()
                .filter_map(|&ix| state.doc.get(ix).cloned())
                .collect();
            let styles: Vec<Option<oneasr_core::subtitle::styled::AssStyle>> = idxs
                .iter()
                .map(|&ix| state.doc.cue_style(ix).cloned())
                .collect();
            let dropped = format != FinishedFormat::Ass && styles.iter().any(Option::is_some);
            let text = if format == FinishedFormat::Ass {
                oneasr_core::subtitle::styled::render_styled_ass_for_video(
                    &cues,
                    &style,
                    &styles,
                    &|cue| state.karaoke_for(cue),
                    self.subtitle_style.dimensions(),
                )
            } else {
                oneasr_core::subtitle::finished::render_finished(&cues, format)
            };
            (text, dropped)
        } else {
            (
                render_document(state, format, &style, self.subtitle_style.dimensions()),
                false,
            )
        };
        let target = ensure_subtitle_extension(&path, format);
        match write_subtitle_file(&target, &text) {
            Ok(()) => {
                self.notice = Some(if style_dropped {
                    Notice::warn(crate::i18n::t(L::SE_STYLE_NOT_IN_FORMAT))
                } else {
                    Notice::ok(crate::i18n::se_exported(&file_name_of(&target)))
                });
            }
            Err(err) => {
                self.notice = Some(Notice::error(err));
            }
        }
        cx.notify();
    }

    fn suggested_subtitle_name(&self, extension: &str) -> String {
        let state = self.subtitle_state();
        suggested_name_for(
            state.map(|state| state.title.as_str()),
            state.and_then(|state| state.blocked_source_path.as_deref()),
            extension,
        )
    }

    pub(crate) fn pick_subtitle_open(&mut self, cx: &mut Context<Self>) {
        if self.picking {
            return;
        }
        self.picking = true;
        self.apply_effects(AppEffects::command(AppCommand::PickSubtitleOpen), cx);
    }

    pub(crate) fn pick_subtitle_save_as(&mut self, cx: &mut Context<Self>) {
        if self.picking || self.subtitle.is_none() {
            return;
        }
        self.commit_subtitle_edit(cx);
        if self.subtitle_edit.is_some() {
            self.picking = false;
            return;
        }
        self.picking = true;
        // 样式还没存进任何文件时默认名给 ASS：SRT 默认名会让用户顺手接受
        // 一个装不下样式的副本；样式干净时维持原来的 SRT 默认。
        let extension = if self
            .subtitle
            .as_ref()
            .is_some_and(|state| state.doc.style_dirty())
        {
            FinishedFormat::Ass.extension()
        } else {
            FinishedFormat::Srt.extension()
        };
        let name = self.suggested_subtitle_name(extension);
        self.apply_effects(
            AppEffects::command(AppCommand::PickSubtitleSaveAs { name }),
            cx,
        );
    }

    pub(crate) fn pick_subtitle_export(&mut self, format: FinishedFormat, cx: &mut Context<Self>) {
        self.pick_subtitle_export_with(format, false, cx);
    }

    pub(crate) fn pick_subtitle_export_selected(
        &mut self,
        format: FinishedFormat,
        cx: &mut Context<Self>,
    ) {
        self.pick_subtitle_export_with(format, true, cx);
    }

    fn pick_subtitle_export_with(
        &mut self,
        format: FinishedFormat,
        selected_only: bool,
        cx: &mut Context<Self>,
    ) {
        if self.picking || self.subtitle.is_none() {
            return;
        }
        self.commit_subtitle_edit(cx);
        if self.subtitle_edit.is_some() {
            self.picking = false;
            return;
        }
        self.picking = true;
        let base = self.suggested_subtitle_name(format.extension());
        let name = if selected_only {
            selected_export_name(&base)
        } else {
            base
        };
        self.apply_effects(
            AppEffects::command(AppCommand::PickSubtitleExport {
                name,
                format,
                selected_only,
            }),
            cx,
        );
    }

    // ---- 查找替换 ----

    pub(crate) fn subtitle_find_input_focused(&self, window: &Window, cx: &App) -> bool {
        self.subtitle_find.as_ref().is_some_and(|find| {
            find.query.read(cx).focus_handle(cx).is_focused(window)
                || find
                    .replacement
                    .read(cx)
                    .focus_handle(cx)
                    .is_focused(window)
        })
    }

    pub(crate) fn open_subtitle_find(
        &mut self,
        replace: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let blocked = self.subtitle_edit.is_some()
            || self
                .subtitle_offset_input
                .as_ref()
                .is_some_and(|input| input.read(cx).focus_handle(cx).is_focused(window))
            || self
                .subtitle_style
                .controls()
                .is_some_and(|c| c.text_input_focused(window, cx))
            || window.has_active_dialog(cx);
        if self.subtitle.is_none() || blocked {
            return;
        }
        if self.subtitle_find.is_none() {
            use gpui_kit::component::input::InputEvent;
            let query = cx.new(|cx| {
                gpui_kit::component::input::InputState::new(window, cx)
                    .placeholder(crate::i18n::t(L::SE_FIND_PLACEHOLDER))
            });
            let replacement = cx.new(|cx| {
                gpui_kit::component::input::InputState::new(window, cx)
                    .placeholder(crate::i18n::t(L::SE_REPLACE_PLACEHOLDER))
            });
            let query_sub =
                cx.subscribe_in(&query, window, |this, _, event: &InputEvent, window, cx| {
                    match event {
                        InputEvent::Change => {
                            if let Some(find) = this.subtitle_find.as_mut() {
                                find.current = 0;
                            }
                            this.locate_subtitle_find_first(window, cx);
                        }
                        InputEvent::PressEnter { shift, .. } => {
                            this.navigate_subtitle_find(*shift, window, cx);
                        }
                        InputEvent::Focus | InputEvent::Blur => cx.notify(),
                    }
                });
            let replacement_sub = cx.subscribe_in(
                &replacement,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => {
                        this.replace_subtitle_matches(false, window, cx);
                    }
                    InputEvent::Focus | InputEvent::Blur => cx.notify(),
                    InputEvent::Change => {}
                },
            );
            self.subtitle_find = Some(SubtitleFindState {
                open: true,
                replace,
                case_sensitive: false,
                selection_only: false,
                current: 0,
                query,
                replacement,
                _subs: vec![query_sub, replacement_sub],
            });
        } else if let Some(find) = self.subtitle_find.as_mut() {
            find.open = true;
            if replace {
                find.replace = true;
            }
            find.current = 0;
        }
        if let Some(find) = self.subtitle_find.as_ref() {
            let target = if replace && !find.query.read(cx).value().is_empty() {
                &find.replacement
            } else {
                &find.query
            };
            target.update(cx, |state, cx| {
                state.focus(window, cx);
                state.select_all(window, cx);
            });
        }
        self.subtitle_offset_open = false;
        self.subtitle_quality_open = false;
        self.locate_subtitle_find_first(window, cx);
        cx.notify();
    }

    pub(crate) fn locate_subtitle_find_first(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_subtitle_find_at(0, false, window, cx);
    }

    /// 把查找游标定位到第 `index` 个匹配并滚动到该条（不改选区，保持
    /// 选择范围稳定，仅选区模式下也不会越界/漂移）。
    pub(crate) fn focus_subtitle_find_at(
        &mut self,
        index: usize,
        seek: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let matches = self.subtitle_find_matches(cx);
        let Some(state) = self.subtitle.as_ref() else {
            return;
        };
        if matches.is_empty() {
            if let Some(find) = self.subtitle_find.as_mut() {
                find.current = 0;
            }
            cx.notify();
            return;
        }
        let clamped = index.min(matches.len() - 1);
        let cue_ix = matches[clamped].cue_ix;
        if cue_ix >= state.doc.len() {
            return;
        }
        if let Some(find) = self.subtitle_find.as_mut() {
            find.current = clamped;
        }
        self.subtitle_scroll
            .scroll_to_item(cue_ix, ScrollStrategy::Center);
        if seek
            && let Some(start) = self
                .subtitle_state()
                .and_then(|state| state.doc.get(cue_ix).map(|c| c.start_ms))
        {
            self.seek_to_cue_selection(start as i64, window, cx);
        }
        cx.notify();
    }

    pub(crate) fn close_subtitle_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(find) = self.subtitle_find.as_mut() {
            find.open = false;
        }
        self.subtitle_focus.focus(window, cx);
        cx.notify();
    }

    pub(crate) fn subtitle_find_matches(&self, cx: &App) -> Vec<FindMatch> {
        let Some(find) = self.subtitle_find.as_ref() else {
            return Vec::new();
        };
        let Some(state) = self.subtitle.as_ref() else {
            return Vec::new();
        };
        let query = find.query.read(cx).value().to_string();
        let options = FindOptions {
            case_sensitive: find.case_sensitive,
            selection_only: find.selection_only,
        };
        let selected = state.selected_indices();
        find_matches(state.doc.cues(), &query, options, Some(&selected))
    }

    #[cfg(test)]
    pub(crate) fn subtitle_find_current_match(&self, cx: &App) -> Option<FindMatch> {
        let find = self.subtitle_find.as_ref()?;
        if !find.open {
            return None;
        }
        let matches = self.subtitle_find_matches(cx);
        if matches.is_empty() {
            return None;
        }
        let current = find.current.min(matches.len() - 1);
        matches.get(current).cloned()
    }

    pub(crate) fn navigate_subtitle_find(
        &mut self,
        previous: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.try_commit_subtitle_edit(cx) {
            cx.notify();
            return;
        }
        let matches = self.subtitle_find_matches(cx);
        if matches.is_empty() {
            if let Some(find) = self.subtitle_find.as_mut() {
                find.current = 0;
            }
            cx.notify();
            return;
        }
        let current = self
            .subtitle_find
            .as_ref()
            .map(|find| find.current)
            .unwrap_or(0);
        let next = step_match(Some(current), matches.len(), !previous).unwrap_or(0);
        self.focus_subtitle_find_at(next, true, window, cx);
    }

    pub(crate) fn replace_subtitle_matches(
        &mut self,
        all: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.try_commit_subtitle_edit(cx) {
            cx.notify();
            return;
        }
        let Some(find) = self.subtitle_find.as_ref() else {
            return;
        };
        if !find.open || !find.replace {
            return;
        }
        let query = find.query.read(cx).value().to_string();
        let replacement = find.replacement.read(cx).value().to_string();
        let options = FindOptions {
            case_sensitive: find.case_sensitive,
            selection_only: find.selection_only,
        };
        if query.is_empty() {
            return;
        }
        let Some(state) = self.subtitle.as_ref() else {
            return;
        };
        let selected = state.selected_indices();
        let count = if all {
            let (edits, count) = replace_all_text(
                state.doc.cues(),
                &query,
                &replacement,
                options,
                Some(&selected),
            );
            if count > 0
                && let Some(state) = self.subtitle.as_mut()
                && state.doc.set_texts(&edits)
            {
                state.refresh_measurement();
            }
            count
        } else {
            let matches = find_matches(state.doc.cues(), &query, options, Some(&selected));
            let current = self
                .subtitle_find
                .as_ref()
                .map(|find| find.current)
                .unwrap_or(0);
            if let Some(m) = matches.get(current).cloned()
                && let Some(cue) = state.doc.get(m.cue_ix)
                && let Some(text) = replace_one(cue, &m, &replacement)
            {
                if let Some(state) = self.subtitle.as_mut()
                    && state.doc.set_texts(&[(m.cue_ix, text)])
                {
                    state.refresh_measurement();
                }
                1
            } else {
                0
            }
        };
        if count > 0 {
            self.clamp_playhead_to_duration();
            self.notice = Some(Notice::info(crate::i18n::se_replaced(count)));
        }
        let total = self.subtitle_find_matches(cx).len();
        let current = self
            .subtitle_find
            .as_ref()
            .map(|find| find.current)
            .unwrap_or(0);
        if total == 0 {
            if let Some(find) = self.subtitle_find.as_mut() {
                find.current = 0;
            }
        } else {
            self.focus_subtitle_find_at(current.min(total - 1), false, window, cx);
        }
        cx.notify();
    }

    // ---- 局部处理（异步 + 预览确认 + 过期保护） ----

    pub(crate) fn subtitle_current_media_path(&self) -> Option<PathBuf> {
        self.subtitle_style
            .video
            .as_ref()
            .map(|v| v.path.clone())
            .or_else(|| {
                self.subtitle
                    .as_ref()
                    .and_then(|state| state.media_path.clone())
            })
    }

    /// 关联媒体变化/文档关闭时让在途或待确认的局部结果失效。
    pub(crate) fn invalidate_subtitle_local_result(
        &mut self,
        notify_stale: bool,
        cx: &mut Context<Self>,
    ) {
        if self.subtitle_local_job.take().is_none() && self.subtitle_local_preview.take().is_none()
        {
            return;
        }
        self.subtitle_local_gen = self.subtitle_local_gen.wrapping_add(1);
        if notify_stale {
            self.notice = Some(Notice::warn(crate::i18n::t(L::SE_LOCAL_STALE)));
        }
        cx.notify();
    }

    pub(crate) fn subtitle_local_start(&mut self, kind: SubtitleLocalKind, cx: &mut Context<Self>) {
        if !self.try_commit_subtitle_edit(cx) {
            cx.notify();
            return;
        }
        let Some(state) = self.subtitle.as_ref() else {
            return;
        };
        let Some((start, end)) = state.contiguous_selection() else {
            self.notice = Some(Notice::warn(crate::i18n::t(L::SE_LOCAL_NO_SELECTION)));
            cx.notify();
            return;
        };
        let original: Vec<oneasr_core::Cue> = state.doc.cues()[start..=end].to_vec();
        #[cfg(test)]
        let from_ms = original.first().map(|c| c.start_ms).unwrap_or(0);
        #[cfg(test)]
        let to_ms = original.iter().map(|c| c.end_ms).max().unwrap_or(0);
        let media = self.subtitle_current_media_path();
        #[cfg(test)]
        if matches!(
            kind,
            SubtitleLocalKind::Retranscribe | SubtitleLocalKind::RegenerateTimeline
        ) && media.is_none()
        {
            self.notice = Some(Notice::warn(crate::i18n::t(L::SE_LOCAL_NO_MEDIA)));
            cx.notify();
            return;
        }
        let doc_id = state.doc_id;
        let language = state.language().to_owned();
        let job_id = self.subtitle_local_gen.wrapping_add(1);
        self.subtitle_local_gen = job_id;
        self.subtitle_local_job = Some(SubtitleLocalJob {
            job_id,
            kind,
            doc_id,
            range: (start, end),
            original: original.clone(),
            media_path: media.clone(),
        });
        self.subtitle_local_preview = None;
        self.notice = Some(Notice::info(crate::i18n::t(L::SE_LOCAL_RUNNING)));
        let tx = self.tx.clone();
        let settings = self.settings.current().clone();
        #[cfg(test)]
        let data_root = oneasr_core::data_dir();
        let original_for_msg = original.clone();
        std::thread::spawn(move || {
            let result = match kind {
                SubtitleLocalKind::SmartSegment => {
                    oneasr_core::subtitle::local::resegment_cues_smart(
                        &original,
                        &language,
                        Some(&settings.subtitle_length_preset),
                    )
                    .map(|cues| cues.into_iter().map(|cue| (cue, Vec::new())).collect())
                }
                #[cfg(test)]
                SubtitleLocalKind::Retranscribe => match media {
                    Some(path) => {
                        let mut row = settings.clone();
                        if !language.trim().is_empty() {
                            row.language = language.clone();
                        }
                        oneasr_core::subtitle::local::retranscribe_range(
                            &path, from_ms, to_ms, &row, &data_root,
                        )
                    }
                    None => Err("no media".to_string()),
                },
                #[cfg(test)]
                SubtitleLocalKind::RegenerateTimeline => match media {
                    Some(path) => {
                        let mut row = settings.clone();
                        if !language.trim().is_empty() {
                            row.language = language.clone();
                        }
                        oneasr_core::subtitle::local::realign_range(
                            &path, from_ms, to_ms, &original, &row, &data_root,
                        )
                    }
                    None => Err(crate::i18n::t(L::SE_LOCAL_NO_MEDIA).to_string()),
                },
            };
            let _ = tx.send(Msg::SubtitleLocalDone {
                job_id,
                kind,
                doc_id,
                range: (start, end),
                original: original_for_msg,
                result,
            });
        });
        cx.notify();
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn on_subtitle_local_done(
        &mut self,
        job_id: u64,
        kind: SubtitleLocalKind,
        doc_id: u64,
        range: (usize, usize),
        original: Vec<oneasr_core::Cue>,
        result: Result<Vec<(oneasr_core::Cue, Vec<KaraokeSegment>)>, String>,
        cx: &mut Context<Self>,
    ) {
        let Some(job) = self.subtitle_local_job.as_ref() else {
            return;
        };
        let media_now = self.subtitle_current_media_path();
        if job.job_id != job_id
            || job.doc_id != doc_id
            || job.kind != kind
            || job.range != range
            || job.original != original
        {
            return;
        }
        if job.media_path != media_now {
            self.subtitle_local_job = None;
            self.notice = Some(Notice::warn(crate::i18n::t(L::SE_LOCAL_STALE)));
            cx.notify();
            return;
        }
        let job_media = job.media_path.clone();
        self.subtitle_local_job = None;
        let still_valid = self.subtitle.as_ref().is_some_and(|state| {
            state.doc_id == doc_id
                && range.1 < state.doc.len()
                && state.doc.cues()[range.0..=range.1] == original[..]
        });
        if !still_valid {
            self.notice = Some(Notice::warn(crate::i18n::t(L::SE_LOCAL_STALE)));
            cx.notify();
            return;
        }
        match result {
            Ok(pairs) => {
                let new_cues: Vec<_> = pairs.iter().map(|(cue, _)| cue.clone()).collect();
                let changes = review_changes(&original, &new_cues);
                if changes.is_empty() {
                    self.notice = Some(Notice::info(crate::i18n::t(L::SE_LOCAL_UNCHANGED)));
                    cx.notify();
                    return;
                }
                self.subtitle_quality_open = false;
                self.subtitle_offset_open = false;
                self.notice = None;
                // 计时按时间和正文精确匹配。仅在原有高亮会失配时提醒，不打扰普通 SRT。
                let timing_at_risk = self.subtitle.as_ref().is_some_and(|state| {
                    !state.karaoke.is_empty()
                        && changes.iter().any(|(before, after)| {
                            original[before.clone()]
                                .iter()
                                .any(|cue| state.karaoke_for(cue).is_some())
                                && pairs[after.clone()].iter().any(|(cue, segments)| {
                                    segments.is_empty() && state.karaoke_for(cue).is_none()
                                })
                        })
                });
                self.subtitle_local_preview = Some(SubtitleLocalPreview {
                    timing_at_risk,
                    changes,
                    current: 0,
                    kind,
                    doc_id,
                    range,
                    original,
                    new_cues,
                    karaoke: pairs,
                    media_path: job_media,
                });
            }
            Err(err) => {
                self.notice =
                    Some(Notice::error(crate::i18n::t(L::SE_LOCAL_FAILED)).with_detail(err));
            }
        }
        cx.notify();
    }

    pub(crate) fn confirm_subtitle_local(&mut self, cx: &mut Context<Self>) {
        // 先校验提交活动编辑：不合法保留输入并中止，绝不用预览覆盖未提交输入。
        if !self.try_commit_subtitle_edit(cx) {
            cx.notify();
            return;
        }
        let Some(preview) = self.subtitle_local_preview.take() else {
            return;
        };
        let media_now = self.subtitle_current_media_path();
        let still_valid = preview.media_path == media_now
            && self.subtitle.as_ref().is_some_and(|state| {
                state.doc_id == preview.doc_id
                    && preview.range.1 < state.doc.len()
                    && state.doc.cues()[preview.range.0..=preview.range.1] == preview.original[..]
            });
        if !still_valid {
            self.notice = Some(Notice::warn(crate::i18n::t(L::SE_LOCAL_STALE)));
            cx.notify();
            return;
        }
        let Some(state) = self.subtitle.as_mut() else {
            return;
        };
        let (start, end) = preview.range;
        let new_len = preview.new_cues.len();
        let unchanged = state.doc.cues()[start..=end] == preview.new_cues[..];
        if !unchanged
            && !state
                .doc
                .replace_range(start, end, preview.new_cues.clone())
        {
            self.notice = Some(Notice::warn(crate::i18n::t(L::SE_LOCAL_STALE)));
            cx.notify();
            return;
        }
        let mut map = (*state.karaoke).clone();
        for (cue, segments) in preview.karaoke {
            if !segments.is_empty() {
                map.insert((cue.start_ms, cue.end_ms, cue.text), Arc::from(segments));
            }
        }
        state.karaoke = Arc::new(map);
        state.refresh_measurement();
        state.selection = (start..start + new_len).collect();
        state.selected = Some(start);
        state.selection_anchor = Some(start);
        self.sync_style_from_doc(cx);
        self.clamp_playhead_to_duration();
        self.notice = Some(Notice::ok(crate::i18n::t(L::SE_LOCAL_APPLIED)));
        cx.notify();
    }

    pub(crate) fn cancel_subtitle_local(&mut self, cx: &mut Context<Self>) {
        self.subtitle_local_preview = None;
        self.subtitle_local_job = None;
        cx.notify();
    }

    // ---- 质量检查 / 局部样式 / 导出所选 ----

    pub(crate) fn subtitle_quality_issues(&self) -> Vec<QualityIssue> {
        self.subtitle
            .as_ref()
            .map(|state| check_cues(state.doc.cues(), state.language()))
            .unwrap_or_default()
    }

    pub(crate) fn toggle_subtitle_quality(&mut self, cx: &mut Context<Self>) {
        self.subtitle_quality_open = !self.subtitle_quality_open;
        if self.subtitle_quality_open {
            self.subtitle_offset_open = false;
        }
        cx.notify();
    }

    /// Ctrl/Cmd+E：面板未开先打开，然后跳到下一条质量问题（到末尾回绕）。
    pub(crate) fn jump_to_next_subtitle_issue(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.subtitle_quality_open {
            self.toggle_subtitle_quality(cx);
        }
        let issues = self.subtitle_quality_issues();
        let current = self.subtitle.as_ref().and_then(|state| state.selected);
        let Some(issue) = issues
            .iter()
            .find(|issue| current.is_none_or(|cur| issue.cue_ix > cur))
            .or_else(|| issues.first())
        else {
            cx.notify();
            return;
        };
        let ix = issue.cue_ix;
        self.jump_to_subtitle_issue(ix, window, cx);
    }

    pub(crate) fn jump_to_subtitle_issue(
        &mut self,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.try_commit_subtitle_edit(cx) {
            cx.notify();
            return;
        }
        let Some(state) = self.subtitle.as_mut() else {
            return;
        };
        if ix >= state.doc.len() {
            return;
        }
        state.select_single(ix);
        let start = state.doc.get(ix).map(|c| c.start_ms).unwrap_or(0);
        self.sync_style_from_doc(cx);
        self.subtitle_scroll
            .scroll_to_item(ix, ScrollStrategy::Center);
        self.seek_to_cue_selection(start as i64, window, cx);
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn subtitle_clear_selected_style(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(state) = self.subtitle.as_ref() else {
            return false;
        };
        let idxs = state.selected_indices();
        if idxs.is_empty() {
            return false;
        }
        let changed = self
            .subtitle
            .as_mut()
            .is_some_and(|state| state.doc.set_cue_styles(&idxs, None));
        self.notice = Some(Notice::ok(crate::i18n::t(L::SE_STYLE_LOCAL_CLEARED)));
        self.sync_style_from_doc(cx);
        cx.notify();
        changed
    }

    pub(crate) fn pick_offset_panel(
        &mut self,
        open: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.subtitle_offset_open = open;
        if !open {
            self.subtitle_focus.focus(window, cx);
        }
        if open {
            self.subtitle_quality_open = false;
            if self.subtitle_offset_input.is_none() {
                let input = cx.new(|cx| {
                    gpui_kit::component::input::InputState::new(window, cx)
                        .placeholder(crate::i18n::t(L::SE_OFFSET_PLACEHOLDER))
                });
                use gpui_kit::component::input::InputEvent;
                let sub =
                    cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
                        match event {
                            InputEvent::PressEnter { .. } => {
                                this.apply_subtitle_offset_input(window, cx);
                            }
                            InputEvent::Focus | InputEvent::Blur => cx.notify(),
                            _ => {}
                        }
                    });
                self.subtitle_offset_input = Some(input);
                self.subtitle_offset_subs = vec![sub];
            }
            if let Some(input) = self.subtitle_offset_input.as_ref() {
                input.update(cx, |state, cx| {
                    // 每次打开都从空值开始，避免沿用上次未应用/已取消的输入。
                    state.set_value("", window, cx);
                    state.focus(window, cx);
                    state.select_all(window, cx);
                });
            }
        }
        cx.notify();
    }

    /// 微调偏移输入框的数值（只改输入框，不碰文档；应用/回车才真正偏移）。
    pub(crate) fn step_subtitle_offset_input(
        &mut self,
        delta: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(input) = self.subtitle_offset_input.as_ref() else {
            return;
        };
        let current = input.read(cx).value().trim().parse::<i64>().unwrap_or(0);
        let next = current.saturating_add(delta);
        input.update(cx, |state, cx| {
            state.set_value(next.to_string(), window, cx);
            state.focus(window, cx);
        });
        cx.notify();
    }

    pub(crate) fn apply_subtitle_offset_input(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let raw = self
            .subtitle_offset_input
            .as_ref()
            .map(|input| input.read(cx).value().trim().to_owned())
            .unwrap_or_default();
        let Some(delta) = raw.parse::<i64>().ok() else {
            self.notice = Some(Notice::error(crate::i18n::t(L::SE_OFFSET_BAD)));
            cx.notify();
            return;
        };
        if self.subtitle_shift_selected_times(delta, cx) {
            self.subtitle_offset_open = false;
            self.subtitle_focus.focus(window, cx);
        }
    }

    // ---- 局部样式范围 ----
}

impl SubtitleDocState {
    fn split_cue(
        &mut self,
        ix: usize,
        cue: oneasr_core::Cue,
        target: SplitTarget,
    ) -> Option<usize> {
        let segments = self.karaoke_for(&cue);
        let split =
            self.doc
                .split_with_timing(ix, cue, target, segments.as_deref().unwrap_or_default())?;
        // 原键留给撤销，两段另存新键，重做和继续拆分时都能找到逐词计时。
        if let Some(parts) = split.timing {
            let map = Arc::make_mut(&mut self.karaoke);
            for (cue, part) in self.doc.cues()[ix..=split.next].iter().zip(parts) {
                map.entry((cue.start_ms, cue.end_ms, cue.text.clone()))
                    .or_insert_with(|| part.into());
            }
        }
        Some(split.next)
    }

    pub(crate) fn language(&self) -> &str {
        &self.fallback_language
    }

    pub(crate) fn selected_indices(&self) -> Vec<usize> {
        self.selection
            .iter()
            .copied()
            .filter(|&ix| ix < self.doc.len())
            .collect()
    }

    pub(crate) fn selection_count(&self) -> usize {
        self.selection
            .iter()
            .filter(|&&ix| ix < self.doc.len())
            .count()
    }

    pub(crate) fn is_selected(&self, ix: usize) -> bool {
        self.selection.contains(&ix) || (self.selection.is_empty() && self.selected == Some(ix))
    }

    /// 选区恰好连续时返回 `(start, end)`（含端点），否则 None。
    pub(crate) fn contiguous_selection(&self) -> Option<(usize, usize)> {
        let idxs = self.selected_indices();
        let start = *idxs.first()?;
        let end = *idxs.last()?;
        (idxs.len() == end - start + 1).then_some((start, end))
    }

    pub(crate) fn select_single(&mut self, ix: usize) {
        if ix >= self.doc.len() {
            return;
        }
        self.selection.clear();
        self.selection.insert(ix);
        self.selected = Some(ix);
        self.selection_anchor = Some(ix);
    }

    pub(crate) fn toggle_select(&mut self, ix: usize) {
        if ix >= self.doc.len() {
            return;
        }
        if self.selection.remove(&ix) {
            if self.selected == Some(ix) {
                self.selected = self
                    .selection
                    .iter()
                    .find(|&&candidate| candidate > ix)
                    .or_else(|| self.selection.iter().next_back())
                    .copied();
            }
            if self.selection_anchor == Some(ix) {
                self.selection_anchor = self.selected;
            }
        } else {
            self.selection.insert(ix);
            self.selected = Some(ix);
            self.selection_anchor = Some(ix);
        }
    }

    /// Shift 范围选择：从锚点铺到 `ix`；`additive` 时把范围追加进原选区
    /// （Ctrl/Cmd+Shift 组合追加），否则替换原选区。锚点保留。
    pub(crate) fn range_select(&mut self, ix: usize, additive: bool) {
        if ix >= self.doc.len() {
            return;
        }
        let anchor = self
            .selection_anchor
            .filter(|&a| a < self.doc.len())
            .or(self.selected)
            .unwrap_or(ix);
        if self.selection_anchor.is_none() {
            self.selection_anchor = Some(anchor);
        }
        let lo = anchor.min(ix);
        let hi = anchor.max(ix);
        if !additive {
            self.selection.clear();
        }
        for candidate in lo..=hi {
            self.selection.insert(candidate);
        }
        self.selected = Some(ix);
    }

    pub(crate) fn select_all(&mut self) {
        self.selection = (0..self.doc.len()).collect();
        if self.selected.is_none_or(|ix| ix >= self.doc.len()) {
            self.selected = (!self.doc.is_empty()).then_some(0);
        }
        if self.selection_anchor.is_none_or(|ix| ix >= self.doc.len()) {
            self.selection_anchor = self.selected;
        }
    }

    /// Shift+↑/↓ 扩选：锚点不动，主选中向方向移动并重铺范围；夹到首尾不回绕。
    pub(crate) fn extend_selection(&mut self, delta: isize) -> Option<usize> {
        if self.doc.is_empty() {
            return None;
        }
        let len = self.doc.len();
        let current = self.selected.unwrap_or(if delta < 0 { len - 1 } else { 0 });
        if self.selection_anchor.is_none() {
            self.selection_anchor = Some(current);
        }
        let next = (current as isize + delta).clamp(0, len as isize - 1) as usize;
        self.range_select(next, false);
        Some(next)
    }

    /// Esc 退出多选：保留主选中一条。
    pub(crate) fn collapse_selection(&mut self) -> bool {
        if self.selection_count() <= 1 {
            return false;
        }
        let keep = self
            .selected
            .or_else(|| self.selection.iter().next().copied());
        if let Some(ix) = keep {
            self.select_single(ix);
            true
        } else {
            false
        }
    }

    pub(crate) fn clamp_selection(&mut self) {
        let len = self.doc.len();
        if len == 0 {
            self.selected = None;
            self.selection.clear();
            self.selection_anchor = None;
            return;
        }
        self.selection.retain(|&ix| ix < len);
        if self.selection.is_empty() {
            let keep = self.selected.map(|ix| ix.min(len - 1)).unwrap_or(0);
            self.selection.insert(keep);
            self.selected = Some(keep);
            self.selection_anchor = Some(keep);
        } else {
            if let Some(ix) = self.selected {
                self.selected = Some(ix.min(len - 1));
            } else {
                self.selected = self.selection.iter().next().copied();
            }
            if let Some(anchor) = self.selection_anchor {
                self.selection_anchor = Some(anchor.min(len - 1));
            } else {
                self.selection_anchor = self.selected;
            }
        }
    }

    pub(crate) fn selection_time_bounds(&self) -> Option<(u64, u64)> {
        let idxs = self.selected_indices();
        let first = idxs
            .iter()
            .filter_map(|&ix| self.doc.get(ix))
            .map(|c| c.start_ms)
            .min()?;
        let last = idxs
            .iter()
            .filter_map(|&ix| self.doc.get(ix))
            .map(|c| c.end_ms)
            .max()?;
        Some((first, last))
    }

    /// 按 `(起, 止, 正文)` 精确键查这条的卡拉OK计时；文字或时间被改过就查不到。
    pub(crate) fn karaoke_for(&self, cue: &oneasr_core::Cue) -> Option<Arc<[KaraokeSegment]>> {
        self.karaoke
            .get(&(cue.start_ms, cue.end_ms, cue.text.clone()))
            .cloned()
    }

    /// 这条在 `now` 时刻的逐字高亮范围；普通条目或播放头不在条目内时为 `None`。
    pub(crate) fn highlight_ranges(
        &self,
        cue: &oneasr_core::Cue,
        now: u64,
    ) -> Option<(Range<usize>, Option<Range<usize>>)> {
        let segments = self.karaoke_for(cue)?;
        karaoke_ranges(&segments, cue.start_ms, cue.end_ms, now)
    }

    /// 同色高亮的单一区间：已唱与当前段合并为 `0..当前段尾`，界面只给这段
    /// 文字变色（不加粗、词不设背景）。段开始瞬间即包含该段（与 ASS 普通
    /// `\k` 在音节开始点亮同步）；无词级计时或播放头不在窗内时为 `None`。
    pub(crate) fn highlight_range(&self, cue: &oneasr_core::Cue, now: u64) -> Option<Range<usize>> {
        let (sung, current) = self.highlight_ranges(cue, now)?;
        let end = current.map(|current| current.end).unwrap_or(sung.end);
        (end > 0).then_some(0..end)
    }

    pub(crate) fn source_kind_label(&self) -> &'static str {
        match self.kind {
            SubtitleSourceKind::External => crate::i18n::t(L::SE_FROM_FILE),
            SubtitleSourceKind::Task => crate::i18n::t(L::SE_FROM_TASK),
            SubtitleSourceKind::History => crate::i18n::t(L::SE_FROM_HISTORY),
        }
    }

    pub(crate) fn refresh_measurement(&mut self) {
        let (measure, cue_units, total_units, cues_monotonic) =
            compute_cue_measurement(self.doc.cues(), &self.fallback_language);
        self.measure = measure;
        self.cue_units = cue_units;
        self.total_units = total_units;
        self.cues_monotonic = cues_monotonic;
    }

    pub(crate) fn cues_monotonic(&self) -> bool {
        self.cues_monotonic
    }

    pub(crate) fn cached_cue_sizes(
        &self,
        text_w: f32,
        issues: &std::collections::BTreeMap<
            usize,
            Vec<oneasr_core::subtitle::quality::QualityIssueKind>,
        >,
        issue_height: f32,
        base_row_h: f32,
        measure_row_height: impl Fn(&str, f32) -> f32,
    ) -> (
        std::rc::Rc<Vec<gpui_kit::Size<gpui_kit::Pixels>>>,
        std::rc::Rc<Vec<f32>>,
    ) {
        let doc_rev = self.doc.revision();
        let text_w_bits = text_w.to_bits();
        if let Some(cache) = self.cue_sizes_cache.borrow().as_ref()
            && cache.doc_rev == doc_rev
            && cache.text_w_bits == text_w_bits
            && cache.base_row_h_bits == base_row_h.to_bits()
            && cache
                .issue_indices
                .iter()
                .copied()
                .eq(issues.keys().copied())
        {
            return (cache.sizes.clone(), cache.row_heights.clone());
        }
        let cues = self.doc.cues();
        let mut sizes = Vec::with_capacity(cues.len());
        let mut row_heights = Vec::with_capacity(cues.len());
        for (ix, cue) in cues.iter().enumerate() {
            let h = measure_row_height(&cue.text, text_w);
            row_heights.push(h);
            sizes.push(gpui_kit::size(
                gpui_kit::px(0.0),
                gpui_kit::px(
                    h + if issues.contains_key(&ix) {
                        issue_height
                    } else {
                        0.0
                    },
                ),
            ));
        }
        let sizes = std::rc::Rc::new(sizes);
        let row_heights = std::rc::Rc::new(row_heights);
        *self.cue_sizes_cache.borrow_mut() = Some(CueSizesCache {
            doc_rev,
            text_w_bits,
            base_row_h_bits: base_row_h.to_bits(),
            issue_indices: issues.keys().copied().collect(),
            sizes: sizes.clone(),
            row_heights: row_heights.clone(),
        });
        (sizes, row_heights)
    }

    pub(crate) fn set_fallback_language(&mut self, language: &str) {
        if self.fallback_language == language {
            return;
        }
        self.fallback_language = language.to_owned();
        self.refresh_measurement();
    }

    pub(crate) fn is_char_based(&self) -> bool {
        self.measure.char_based
    }

    #[cfg(test)]
    pub(crate) fn measure_language(&self) -> &str {
        &self.measure.language
    }

    pub(crate) fn total_units(&self) -> usize {
        self.total_units
    }

    pub(crate) fn cue_units(&self, ix: usize) -> usize {
        self.cue_units.get(ix).copied().unwrap_or_else(|| {
            self.doc
                .get(ix)
                .map(|cue| {
                    oneasr_core::sentence_boundary::count_text_units(
                        &cue.text,
                        &self.measure.language,
                    )
                })
                .unwrap_or(0)
        })
    }
}

#[cfg(test)]
mod safety_tests {
    use super::{
        FinishedFormat, HistoryEntry, KaraokeSegment, PathBuf, SubtitleOpenRequest,
        SubtitleSourceKind, Task, TaskStatus, doc_from_parsed_text, entry_has_timed_subtitle,
        karaoke_ranges, recent_open_requests, recent_timed_history, render_document,
        suggested_name_for,
    };

    fn seg(duration_ms: u64, text: &str) -> KaraokeSegment {
        KaraokeSegment {
            duration_ms,
            text: text.to_string(),
        }
    }

    #[test]
    fn karaoke_ranges_follow_real_nonuniform_segments_and_gaps() {
        let segments = [seg(470, "Hello "), seg(170, "there "), seg(920, "now.")];
        let (start, end) = (1_000, 2_560);
        // 间隙与条目外：不亮任何段。
        assert_eq!(karaoke_ranges(&segments, start, end, 900), None);
        assert_eq!(karaoke_ranges(&segments, start, end, 2_560), None);
        // 普通条目（无计时）中途也无高亮，绝不按字数估算。
        assert_eq!(karaoke_ranges(&[], start, end, 1_500), None);
        // 起点：当前第一段，已唱为空。
        assert_eq!(
            karaoke_ranges(&segments, start, end, 1_000),
            Some((0..0, Some(0..6)))
        );
        // 段内（非匀速第一段 470ms 内任意点都还在第一段）。
        assert_eq!(
            karaoke_ranges(&segments, start, end, 1_469),
            Some((0..0, Some(0..6)))
        );
        // 恰在段界：第一段已唱完、第二段成为当前段。
        assert_eq!(
            karaoke_ranges(&segments, start, end, 1_470),
            Some((0..6, Some(6..12)))
        );
        // 跨段定位：直接跳到第三段，前两段全唱、第三段为当前段。
        assert_eq!(
            karaoke_ranges(&segments, start, end, 2_000),
            Some((0..12, Some(12..16)))
        );
        assert_eq!(
            karaoke_ranges(&segments, start, end, 2_559),
            Some((0..12, Some(12..16)))
        );
    }

    #[test]
    fn karaoke_ranges_use_byte_offsets_for_cjk_and_spaces() {
        let segments = [seg(300, "你好 "), seg(200, "world")];
        let text = "你好 world";
        let (sung, current) = karaoke_ranges(&segments, 0, 500, 300).expect("boundary");
        assert_eq!(&text[sung], "你好 ", "已唱字节区间须落在字符边界上");
        assert_eq!(&text[current.expect("current")], "world");
        let (early_sung, early_current) = karaoke_ranges(&segments, 0, 500, 100).expect("early");
        assert!(early_sung.is_empty());
        assert_eq!(&text[early_current.expect("current")], "你好 ");
    }

    const KARAOKE_ASS: &str = "[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:01.00,0:00:02.56,Default,,0,0,0,,{\\k47}Hello {\\k17}there {\\k92}now.\nDialogue: 0,0:00:03.00,0:00:04.00,Default,,0,0,0,,{\\k50}台词行\n";

    #[test]
    fn plain_formats_have_no_karaoke_timing() {
        for (text, format) in [
            (
                "1\n00:00:01,000 --> 00:00:02,000\n普通行\n",
                FinishedFormat::Srt,
            ),
            (
                "WEBVTT\n\n00:01.000 --> 00:02.000\n普通行\n",
                FinishedFormat::Vtt,
            ),
            (
                "[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,没有卡拉OK标签的ASS行\n",
                FinishedFormat::Ass,
            ),
        ] {
            let state = doc_from_parsed_text(
                text,
                format,
                "plain".into(),
                SubtitleSourceKind::External,
                None,
            )
            .expect("plain doc");
            let cue = state.doc.get(0).expect("cue").clone();
            assert!(state.karaoke_for(&cue).is_none(), "{format:?} 不应有时机");
            assert_eq!(
                state.highlight_ranges(&cue, 1_500),
                None,
                "{format:?} 普通行无逐字高亮"
            );
        }
    }

    #[test]
    fn review_groups_resync_after_merges_and_retain_late_timing_changes() {
        use super::review_changes;
        let mut original: Vec<_> = (0..18)
            .map(|i| oneasr_core::Cue {
                index: i + 1,
                start_ms: i as u64 * 1000,
                end_ms: i as u64 * 1000 + 900,
                text: format!("word {i}"),
            })
            .collect();
        let mut proposed = original.clone();
        proposed[0].text = "word 0 word 1".into();
        proposed[0].end_ms = 1900;
        proposed.remove(1);
        for (i, cue) in proposed.iter_mut().enumerate() {
            cue.index = i + 1;
        }
        proposed[16].start_ms += 25;
        assert_eq!(
            review_changes(&original, &proposed),
            vec![(0..2, 0..1), (17..18, 16..17)]
        );
        assert_eq!(
            review_changes(&proposed, &original),
            vec![(0..1, 0..2), (16..17, 17..18)]
        );
        assert!(review_changes(&original, &original).is_empty());
        original[0].text = "word\n0".to_string();
        let mut other = original.clone();
        other[0].text = "word 0".into();
        assert_eq!(review_changes(&original, &other), vec![(0..1, 0..1)]);
    }

    #[test]
    fn editing_text_invalidates_only_that_cue_and_undo_restores_timing() {
        let mut state = doc_from_parsed_text(
            KARAOKE_ASS,
            FinishedFormat::Ass,
            "k.ass".into(),
            SubtitleSourceKind::External,
            None,
        )
        .expect("karaoke doc");
        let cue0 = state.doc.get(0).expect("cue0").clone();
        let cue1 = state.doc.get(1).expect("cue1").clone();
        assert!(state.karaoke_for(&cue0).is_some(), "打开时计时在");
        assert!(state.karaoke_for(&cue1).is_some());

        // 改掉第一条文字：只它失效，邻条计时不受影响（精确键，不按下标串行）。
        state
            .doc
            .set_cue(0, "改掉的文字", cue0.start_ms, cue0.end_ms)
            .expect("set cue");
        let edited = state.doc.get(0).expect("edited").clone();
        assert!(state.karaoke_for(&edited).is_none(), "改字后该条失效");
        assert!(state.karaoke_for(&cue1).is_some(), "邻条不受影响");

        // 撤销恢复原文后，精确键重新命中，计时回来。
        assert!(state.doc.undo());
        let restored = state.doc.get(0).expect("restored").clone();
        assert_eq!(restored.text, cue0.text);
        assert!(state.karaoke_for(&restored).is_some(), "撤销后计时恢复");

        // 只改时间（文字不变）：三元键不命中，同样失效。
        state
            .doc
            .set_cue(0, cue0.text.clone(), cue0.start_ms + 10, cue0.end_ms)
            .expect("set times");
        assert!(
            state
                .karaoke_for(state.doc.get(0).expect("shifted"))
                .is_none()
        );
    }

    #[test]
    fn ass_export_through_render_document_keeps_karaoke_tags() {
        let state = doc_from_parsed_text(
            KARAOKE_ASS,
            FinishedFormat::Ass,
            "k.ass".into(),
            SubtitleSourceKind::External,
            None,
        )
        .expect("karaoke doc");
        let out = render_document(
            &state,
            FinishedFormat::Ass,
            &oneasr_core::subtitle::styled::AssStyle::default(),
            None,
        );
        assert!(
            out.contains("{\\1c&H0000FFFF&\\2c&H00FFFFFF&}"),
            "导出应保留事件内双色标签: {out}"
        );
        assert!(
            out.contains("{\\k47}Hello {\\k17}there {\\k92}now."),
            "导出逐字标签应写每段自身时长（不前移、不丢末段）: {out}"
        );
        assert!(
            out.contains("{\\k50}台词行"),
            "第二条标签应为自身时长: {out}"
        );
    }

    fn hist_entry(
        id: &str,
        formats: &[&str],
        has_timeline: bool,
        has_transcript: bool,
    ) -> HistoryEntry {
        HistoryEntry {
            id: id.into(),
            created_at: "2026-11-25 10:00:00".into(),
            day: "2026-11-25".into(),
            name: id.into(),
            stem: id.into(),
            source: PathBuf::from(format!("/media/{id}.wav")),
            language: "zh".into(),
            media_sec: 12.0,
            process_sec: 3.0,
            formats: formats.iter().map(|s| (*s).to_owned()).collect(),
            dir: PathBuf::from(format!("/history/{id}")),
            has_timeline,
            preset: "standard".into(),
            script: String::new(),
            beautify: false,
            has_transcript,
            alignment: false,
            asr_model: "0.6b".into(),
            aligner_model: "ultra".into(),
            size_bytes: 1024,
            stages: Vec::new(),
        }
    }

    #[test]
    fn recent_timed_history_filters_ineligible_caps_and_dedups() {
        // 新→旧序：纯文稿（无时间轴、无成品）不能打开成字幕，必须被过滤掉；
        // 有时间轴+转录文稿的记录可重新生成，算合格。
        let entries = vec![
            hist_entry("txt-only", &["txt"], false, true),
            hist_entry("timeline", &[], true, true),
            hist_entry("srt-a", &["srt"], false, false),
            hist_entry("srt-a", &["srt"], false, false),
            hist_entry("ass-b", &["ass"], false, false),
            hist_entry("vtt-c", &["vtt"], false, false),
        ];
        let ids: Vec<&str> = recent_timed_history(&entries, 3)
            .iter()
            .map(|e| e.id.as_str())
            .collect();
        assert_eq!(
            ids,
            ["timeline", "srt-a", "ass-b"],
            "只留可打开字幕的至多 3 条、按原顺序、id 不重复"
        );
        assert!(
            recent_timed_history(&entries, 0).is_empty(),
            "limit 0 应为空"
        );
        assert!(
            !entry_has_timed_subtitle(&hist_entry("x", &["txt"], false, true)),
            "只有转录文稿、没有时间轴与成品时不可打开为带时间字幕"
        );
        assert!(
            entry_has_timed_subtitle(&hist_entry("y", &[], true, true)),
            "有时间轴与转录文稿时可重新生成字幕"
        );
    }

    #[test]
    fn recent_open_requests_open_same_source_by_exact_history_id() {
        // 同一媒体转过两次：两条历史同源、不同 id。按路径反查任务再打开只会
        // 命中最新一条，旧行必须按自己的确切 id 打开；已覆盖的任务也不能
        // 再以 TaskDone 补一行重复行，无对应历史时才补足到上限。
        let source = std::path::absolute("/media/same.wav").expect("absolute source");
        let mut newer = hist_entry("ep-new", &["srt"], false, false);
        newer.source = source.clone();
        newer.name = "same-new".into();
        let mut older = hist_entry("ep-old", &["srt"], false, false);
        older.source = source.clone();
        older.name = "same-old".into();
        let entries = vec![newer, older];

        let mut covered = Task::from_path("/media/same.wav", "zh");
        covered.id = "task-covered".into();
        covered.path = PathBuf::from("/media/same.wav");
        covered.status = TaskStatus::Done;
        let mut orphan = Task::from_path("/media/orphan.wav", "zh");
        orphan.id = "task-orphan".into();
        orphan.path = PathBuf::from("/media/orphan.wav");
        orphan.status = TaskStatus::Done;
        let mut pending = Task::from_path("/media/pending.wav", "zh");
        pending.id = "task-pending".into();
        pending.path = PathBuf::from("/media/pending.wav");
        let tasks = vec![covered, orphan, pending];

        let requests = recent_open_requests(&entries, &tasks, 3);
        assert_eq!(
            requests,
            [
                (
                    SubtitleOpenRequest::HistoryDone("ep-new".into()),
                    "same-new".to_owned(),
                    "2026-11-25 10:00:00".to_owned(),
                ),
                (
                    SubtitleOpenRequest::HistoryDone("ep-old".into()),
                    "same-old".to_owned(),
                    "2026-11-25 10:00:00".to_owned(),
                ),
                (
                    SubtitleOpenRequest::TaskDone("task-orphan".into()),
                    "orphan.wav".to_owned(),
                    String::new(),
                ),
            ],
            "历史行按确切 id、覆盖任务不重复占位、无历史的完成任务才补足、未完成不补"
        );
        let capped = recent_open_requests(&entries, &tasks, 2);
        assert_eq!(capped.len(), 2, "历史已满上限时不留补足行");
        assert!(
            capped
                .iter()
                .all(|(request, _, _)| matches!(request, SubtitleOpenRequest::HistoryDone(_))),
            "满上限的两行都应是按 id 打开的历史行"
        );
    }

    #[test]
    fn lossy_ass_import_requires_save_as() {
        let state = doc_from_parsed_text(
            "[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,{\\b1}Title",
            FinishedFormat::Ass, "title.ass".into(), SubtitleSourceKind::External,
            Some(PathBuf::from("title.ass")),
        ).unwrap();
        assert!(
            state.source_path.is_none(),
            "不能用已去除标签的对白覆盖原始 ASS"
        );
    }

    #[test]
    fn lossy_srt_import_requires_save_as_and_plain_srt_may_overwrite() {
        // 时间行带定位参数：宽容解析能打开，但重渲染会丢掉参数，
        // 原地覆写有损，必须强制另存（source_path 置空）。
        let lossy = "1\n00:00:00,000 --> 00:00:01,000 align:center\n定位行\n\n";
        let state = doc_from_parsed_text(
            lossy,
            FinishedFormat::Srt,
            "定位.srt".into(),
            SubtitleSourceKind::External,
            Some(PathBuf::from("定位.srt")),
        )
        .expect("lossy srt still opens");
        assert!(
            state.source_path.is_none(),
            "有损 SRT 不得原地覆写原件: {:?}",
            state.source_path
        );
        assert_eq!(state.doc.get(0).expect("cue").text, "定位行");
        // 规范 SRT 往返无损：保留回写路径。
        let plain = "1\n00:00:00,000 --> 00:00:01,000\n普通行\n\n";
        let state = doc_from_parsed_text(
            plain,
            FinishedFormat::Srt,
            "普通.srt".into(),
            SubtitleSourceKind::External,
            Some(PathBuf::from("普通.srt")),
        )
        .expect("plain srt");
        assert_eq!(
            state.source_path,
            Some(PathBuf::from("普通.srt")),
            "往返无损的 SRT 应可原地保存"
        );
    }

    #[test]
    fn suggested_save_as_name_avoids_blocked_original() {
        let blocked = PathBuf::from("原片.srt");
        assert_eq!(
            suggested_name_for(Some("原片.srt"), Some(&blocked), "srt"),
            "原片-edited.srt",
            "有损 SRT 另存默认名不该指向原件"
        );
        assert_eq!(
            suggested_name_for(Some("原片.srt"), None, "srt"),
            "原片.srt",
            "无阻挡来源时默认名照常派生"
        );
        assert_eq!(
            suggested_name_for(None, None, "vtt"),
            "subtitles.vtt",
            "无标题时回退到通用名"
        );
    }

    #[test]
    fn batch_edits_keep_untouched_karaoke_and_styles() {
        let mut state = doc_from_parsed_text(
            KARAOKE_ASS,
            FinishedFormat::Ass,
            "k.ass".into(),
            SubtitleSourceKind::External,
            None,
        )
        .expect("karaoke doc");
        let style = oneasr_core::subtitle::styled::AssStyle {
            bold: true,
            ..Default::default()
        };
        state.doc.set_cue_styles(&[0], Some(style.clone()));
        let cue0 = state.doc.get(0).expect("cue0").clone();
        let cue1 = state.doc.get(1).expect("cue1").clone();
        // 改邻条正文只让邻条逐字计时失效，第一条与样式仍在。
        assert!(state.doc.set_texts(&[(1, "改过的第二条".into())]));
        assert!(state.karaoke_for(&cue0).is_some(), "未改条目逐字计时保留");
        let edited1 = state.doc.get(1).expect("edited").clone();
        assert!(state.karaoke_for(&edited1).is_none());
        assert_eq!(state.doc.cue_style(0), Some(&style));
        assert!(state.doc.undo());
        // 连续合并 0..=1 会改掉两条的键，但撤销后第一条逐字计时回来。
        assert!(state.doc.merge_range(0, 1));
        assert_eq!(state.doc.len(), 1);
        assert!(state.doc.undo());
        let restored0 = state.doc.get(0).expect("restored0").clone();
        let restored1 = state.doc.get(1).expect("restored1").clone();
        assert_eq!(restored0.text, cue0.text);
        assert_eq!(restored1.text, cue1.text);
        assert!(state.karaoke_for(&restored0).is_some());
        assert!(state.karaoke_for(&restored1).is_some());
        assert_eq!(state.doc.cue_style(0), Some(&style));
    }

    #[test]
    fn highlight_range_merges_sung_and_current_and_lights_at_segment_start() {
        let state = doc_from_parsed_text(
            KARAOKE_ASS,
            FinishedFormat::Ass,
            "k.ass".into(),
            SubtitleSourceKind::External,
            None,
        )
        .expect("karaoke doc");
        let cue = state.doc.get(0).expect("cue").clone();
        // 音节开始即亮：now==条目起点时第一段整段已在单一高亮区间内。
        assert_eq!(state.highlight_range(&cue, 1_000), Some(0..6));
        assert_eq!(state.highlight_range(&cue, 1_469), Some(0..6));
        // 段界：第二段开始瞬间即亮，已唱与当前词合成一整段（同色渲染用，
        // 不再区分已唱/当前两段样式）。
        assert_eq!(state.highlight_range(&cue, 1_470), Some(0..12));
        assert_eq!(state.highlight_range(&cue, 2_000), Some(0..16));
        // 窗口外没有高亮区间。
        assert_eq!(state.highlight_range(&cue, 900), None);
        assert_eq!(state.highlight_range(&cue, 2_560), None);
        // 无词时间（SRT）恒无区间：靠整行活动底色提示，不按字数猜进度。
        let plain = doc_from_parsed_text(
            "1\n00:00:01,000 --> 00:00:02,000\n普通行\n",
            FinishedFormat::Srt,
            "p.srt".into(),
            SubtitleSourceKind::External,
            None,
        )
        .expect("plain doc");
        let plain_cue = plain.doc.get(0).expect("plain cue").clone();
        assert_eq!(plain.highlight_range(&plain_cue, 1_500), None);
    }

    #[test]
    fn english_and_chinese_subtitles_measure_words_and_chars_including_multiline_cues() {
        let en_srt = "\
1
00:00:00,000 --> 00:00:02,000
Everybody has problems, even you.

2
00:00:02,000 --> 00:00:04,000
But you have nice ocean and don't feel now.

3
00:00:04,000 --> 00:00:06,000
But you will feel it in the future.
God bless.
";
        let en = doc_from_parsed_text(
            en_srt,
            FinishedFormat::Srt,
            "en.srt".into(),
            SubtitleSourceKind::External,
            None,
        )
        .expect("en srt");
        assert!(!en.is_char_based(), "英文字幕必须按词计");
        assert_eq!(en.measure_language(), "en");
        assert_eq!(en.cue_units(0), 5);
        assert_eq!(en.cue_units(1), 9, "don't 计 1 词，标点不计");
        assert_eq!(en.cue_units(2), 10, "多行条目逐行累加且不计换行/标点");
        assert_eq!(en.total_units(), 24);

        let zh_srt = "\
1
00:00:00,000 --> 00:00:02,000
你好世界，这是一个测试。

2
00:00:02,000 --> 00:00:04,000
第二行继续
补充测试内容呀！
";
        let zh = doc_from_parsed_text(
            zh_srt,
            FinishedFormat::Srt,
            "zh.srt".into(),
            SubtitleSourceKind::External,
            None,
        )
        .expect("zh srt");
        assert!(zh.is_char_based(), "中文字幕必须按字计");
        assert_eq!(zh.measure_language(), "zh");
        assert_eq!(zh.cue_units(0), 10, "标点不计，与文稿匹配页同口径");
        assert_eq!(zh.cue_units(1), 12, "多行条目不计换行与标点");
        assert_eq!(zh.total_units(), 22);
    }

    #[test]
    fn letterless_subtitles_fall_back_to_source_language() {
        let numeric_srt = "1\n00:00:00,000 --> 00:00:01,000\n2025 1500\n";
        let zh = super::doc_from_parsed_text_with_language(
            numeric_srt,
            FinishedFormat::Srt,
            "num.srt".into(),
            SubtitleSourceKind::History,
            None,
            "zh",
        )
        .expect("zh fallback");
        assert!(zh.is_char_based());
        assert_eq!(zh.measure_language(), "zh");
        assert_eq!(zh.cue_units(0), 2);
        assert_eq!(zh.total_units(), 2);

        let mut en = zh;
        en.set_fallback_language("en");
        assert!(!en.is_char_based());
        assert_eq!(en.measure_language(), "en");
        assert_eq!(en.cue_units(0), 2);
        assert_eq!(en.total_units(), 2);
    }

    #[test]
    fn cue_mutations_keep_cached_measurement_in_sync() {
        let srt = "\
1
00:00:00,000 --> 00:00:02,000
你好世界

2
00:00:02,000 --> 00:00:04,000
继续测试
";
        let mut state = doc_from_parsed_text(
            srt,
            FinishedFormat::Srt,
            "mut.srt".into(),
            SubtitleSourceKind::External,
            None,
        )
        .expect("doc");
        assert!(state.is_char_based());
        assert_eq!(
            (state.cue_units(0), state.cue_units(1), state.total_units()),
            (4, 4, 8)
        );

        // 合并后条数变 1，总数不变。
        assert!(state.doc.merge_with_next(0));
        state.refresh_measurement();
        assert_eq!(state.doc.len(), 1);
        assert_eq!((state.cue_units(0), state.total_units()), (8, 8));

        // 改写成英文：量尺自动翻成按词计。
        state
            .doc
            .set_cue(0, "Hello world from subtitles", 0, 4_000)
            .expect("set cue");
        state.refresh_measurement();
        assert!(!state.is_char_based());
        assert_eq!(state.measure_language(), "en");
        assert_eq!((state.cue_units(0), state.total_units()), (4, 4));

        // 拆分后各条与总词数同步。
        assert!(state.doc.split(0).is_some());
        state.refresh_measurement();
        assert_eq!(state.doc.len(), 2);
        assert_eq!(state.cue_units(0) + state.cue_units(1), state.total_units());

        // 连续撤销回到英文单条、再回到中文合并前，量尺与总数跟着还原。
        assert!(state.doc.undo());
        state.refresh_measurement();
        assert!(!state.is_char_based());
        assert_eq!(state.total_units(), 4);

        assert!(state.doc.undo());
        state.refresh_measurement();
        assert!(state.is_char_based());
        assert_eq!(state.total_units(), 8);

        // 重做再翻回英文。
        assert!(state.doc.redo());
        state.refresh_measurement();
        assert!(!state.is_char_based());
        assert_eq!(state.total_units(), 4);
    }

    #[test]
    fn cached_cue_sizes_reuses_rc_until_revision_width_or_issues_change() {
        use oneasr_core::subtitle::quality::QualityIssueKind;
        use std::collections::BTreeMap;
        use std::rc::Rc;

        let mut state = doc_from_parsed_text(
            "1\n00:00:00,000 --> 00:00:01,000\nHello world\n",
            FinishedFormat::Srt,
            "cache.srt".into(),
            SubtitleSourceKind::External,
            None,
        )
        .expect("open doc");
        let empty = BTreeMap::<usize, Vec<QualityIssueKind>>::new();
        let (s1, h1) = state.cached_cue_sizes(200.0, &empty, 24.0, 40.0, |_, _| 40.0);
        let (s2, h2) =
            state.cached_cue_sizes(200.0, &empty, 24.0, 40.0, |_, _| panic!("must hit cache"));
        assert!(Rc::ptr_eq(&s1, &s2));
        assert!(Rc::ptr_eq(&h1, &h2));

        // 宽度变化必须失效。
        let (s_w, _) = state.cached_cue_sizes(120.0, &empty, 24.0, 40.0, |_, _| 56.0);
        assert!(!Rc::ptr_eq(&s1, &s_w));
        assert_eq!(s_w[0].height, gpui_kit::px(56.0));

        // 质检标条下标变化必须失效并加上提示条高度。
        let mut issues = BTreeMap::new();
        issues.insert(0, vec![QualityIssueKind::TooLong]);
        let (s_i, h_i) = state.cached_cue_sizes(120.0, &issues, 24.0, 40.0, |_, _| 56.0);
        assert!(!Rc::ptr_eq(&s_w, &s_i));
        assert_eq!(h_i[0], 56.0);
        assert_eq!(s_i[0].height, gpui_kit::px(80.0));

        // 文档修订号变化必须失效。
        assert!(state.doc.set_text(0, "Updated text"));
        let (s_r, _) = state.cached_cue_sizes(120.0, &issues, 24.0, 40.0, |_, _| 72.0);
        assert!(!Rc::ptr_eq(&s_i, &s_r));
        assert_eq!(s_r[0].height, gpui_kit::px(96.0));

        // 列表档位基础行高变化也必须使测高缓存失效（精简档基础行高 52 vs 40）。
        let (s_base, h_base) = state.cached_cue_sizes(120.0, &issues, 24.0, 52.0, |_, _| 52.0);
        assert!(!Rc::ptr_eq(&s_r, &s_base));
        assert_eq!(h_base[0], 52.0);
    }
}

#[cfg(test)]
mod cue_anchor_tests {
    use super::{CueAnchorPlan, CueScrollSnapshot, PendingCueAnchor, plan_cue_anchor};

    fn snap(tops: Vec<f32>, h: f32, total: f32, view: f32) -> CueScrollSnapshot {
        let len = tops.len();
        let row_heights = std::rc::Rc::new(vec![h; len]);
        let sizes_rc = std::rc::Rc::new(vec![
            gpui_kit::size(gpui_kit::px(0.0), gpui_kit::px(h));
            len
        ]);
        CueScrollSnapshot {
            doc_id: 1,
            panel_key: 0,
            cue_tops: tops,
            sizes_rc,
            row_heights,
            total_h: total,
            viewport_h: view,
        }
    }

    #[test]
    fn zero_scroll_wins_over_bottom_when_old_content_fits() {
        let old = snap(vec![0.0, 40.0, 80.0], 40.0, 120.0, 300.0);
        let plan = plan_cue_anchor(&old, 0.0, &[0.0, 66.0, 106.0, 146.0]);
        assert_eq!(plan, CueAnchorPlan::Zero);
        let pending = PendingCueAnchor {
            plan,
            new_total_h: 500.0,
        };
        assert_eq!(pending.resolve_y(250.0), 0.0);
    }

    #[test]
    fn middle_keeps_cue_relative_top_across_prefix_growth_and_clamps() {
        // cue 2（顶边 80、高 40）在 off=-100 时底边相对视口顶剩 20px → 首个可见 cue 为 cue 2。
        let old = snap(
            (0..20).map(|i| i as f32 * 40.0).collect(),
            40.0,
            800.0,
            200.0,
        );
        // 上方两条目各新增 26px 附加行（前缀共 +52，cue 0 自身标条也影响其新起点，这里给非累计简化表）。
        let new_tops = vec![26.0, 66.0, 106.0, 146.0, 186.0];
        let plan = plan_cue_anchor(&old, -100.0, &new_tops);
        // 旧 cue 2 相对顶边 = 80 - 100 = -20；新 cue 2 top = 106 → 新 off = -20 - 106 = -126。
        assert_eq!(plan, CueAnchorPlan::Keep(-126.0));
        let pending = PendingCueAnchor {
            plan,
            new_total_h: 500.0,
        };
        assert_eq!(pending.resolve_y(200.0), -126.0);
        // 接近底部导致目标越过新 max_offset 时按新前缀正确 clamp。
        let clamped = PendingCueAnchor {
            plan: CueAnchorPlan::Keep(-480.0),
            new_total_h: 500.0,
        };
        assert_eq!(clamped.resolve_y(200.0), -300.0);
    }

    #[test]
    fn bottom_plan_sticks_to_new_bottom() {
        let old = snap(
            (0..20).map(|i| i as f32 * 40.0).collect(),
            40.0,
            800.0,
            200.0,
        );
        let plan = plan_cue_anchor(&old, -600.0, &[0.0]);
        assert_eq!(plan, CueAnchorPlan::Bottom);
        let pending = PendingCueAnchor {
            plan,
            new_total_h: 900.0,
        };
        assert_eq!(pending.resolve_y(170.0), -730.0);
        // 新内容比视口短时 clamp 到 0。
        let short = PendingCueAnchor {
            plan: CueAnchorPlan::Keep(-50.0),
            new_total_h: 120.0,
        };
        assert_eq!(short.resolve_y(300.0), 0.0);
    }

    #[test]
    fn lrc_drag_save_as_fallback_and_no_fake_karaoke() {
        assert!(super::is_subtitle_path(std::path::Path::new("song.lrc")));
        assert!(super::is_subtitle_path(std::path::Path::new("SONG.LRC")));
        assert!(super::TIMED_FINISHED_FORMATS.contains(&super::FinishedFormat::Lrc));

        let dir = std::env::temp_dir().join(format!("oneasr-se-lrc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let lrc_path = dir.join("song.lrc");
        let lrc_text = "[by:OneAsr]\n[00:01.23]你好世界\n";
        std::fs::write(&lrc_path, lrc_text).unwrap();

        // 外部拖入/打开的 LRC 只允许另存为，不记录可覆写或阻塞的原件路径。
        let ext_state = super::doc_from_parsed_text_with_language(
            lrc_text,
            super::FinishedFormat::Lrc,
            "song.lrc".to_string(),
            super::SubtitleSourceKind::External,
            Some(lrc_path.clone()),
            "zh",
        )
        .unwrap();
        assert_eq!(ext_state.source_path, None);
        assert_eq!(ext_state.blocked_source_path, None);

        // 任务回退查找在仅存在 .lrc 时仍能命中。
        assert_eq!(
            super::first_existing_timed_file(&dir.join("song.txt")).as_deref(),
            Some(lrc_path.as_path())
        );

        // 仅含 LRC 成品但带 timeline.json 的历史项，不得回填无法匹配精确键的 karaoke 映射。
        let timeline = oneasr_core::Timeline {
            version: oneasr_core::Timeline::VERSION,
            media: "song.wav".into(),
            lang: "zh".into(),
            preset: "standard".into(),
            vad_speech_segments: vec![(1.234, 2.5)],
            vad_refine: false,
            words: vec![
                oneasr_core::TimelineWord {
                    text: "你好".into(),
                    start: 1.234,
                    end: 1.8,
                },
                oneasr_core::TimelineWord {
                    text: "世界".into(),
                    start: 1.8,
                    end: 2.5,
                },
            ],
        };
        std::fs::write(
            dir.join("song.timeline.json"),
            serde_json::to_vec(&timeline).unwrap(),
        )
        .unwrap();
        let entry = crate::history::HistoryEntry {
            id: "song".into(),
            created_at: String::new(),
            day: String::new(),
            name: "song".into(),
            stem: "song".into(),
            source: dir.join("song.wav"),
            language: "zh".into(),
            media_sec: 10.0,
            process_sec: 1.0,
            formats: vec!["lrc".into()],
            dir: dir.clone(),
            has_timeline: true,
            preset: "standard".into(),
            script: "original".into(),
            beautify: false,
            has_transcript: false,
            alignment: false,
            asr_model: String::new(),
            aligner_model: String::new(),
            size_bytes: 0,
            stages: Vec::new(),
        };
        let state = super::doc_from_history_entry(
            &entry,
            super::SubtitleSourceKind::History,
            "song".to_string(),
        )
        .unwrap();
        assert_eq!(state.source_format, super::FinishedFormat::Lrc);
        assert!(
            state.karaoke.is_empty(),
            "LRC 成品不应回填无法匹配的逐字 karaoke 映射"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}

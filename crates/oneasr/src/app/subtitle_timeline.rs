//! 字幕页时间轴的可见时间窗：与播放头解耦的平移/缩放，以及可见条目裁剪。
//!
//! 视口只保存 `view_start_ms` 与 `view_len_ms`，不跟着播放头自动跑：播放、
//! 定位与滚轮操作各走自己的入口，手动平移后播放不会再抢回镜头。默认视口
//! 长度取 `min(总时长, 30s)`；短片与 3ms 级极小片段各有自己的缩放下限。

use std::ops::Range;

/// 修边时条目最短时长：常规条目不能压到 100ms 以下；既有极短导入条目
/// 按下限 `orig_len` 处理，不强行拉长。
pub(crate) const MIN_CUE_DURATION_MS: u64 = 100;
/// 磁吸判定半径（屏幕像素）。
pub(crate) const SNAP_THRESHOLD_PX: f32 = 8.0;
/// 波形高度默认、紧凑与动态上下界（逻辑像素）。
pub(crate) const WAVEFORM_HEIGHT_DEFAULT_PX: f32 = 74.0;
pub(crate) const WAVEFORM_HEIGHT_COMPACT_PX: f32 = 44.0;
pub(crate) const WAVEFORM_HEIGHT_MIN_PX: f32 = 44.0;
pub(crate) const WAVEFORM_HEIGHT_HARD_MAX_PX: f32 = 260.0;
/// 窗口中除波形外至少保留的固定高度（标题栏、工具栏、底栏、表头、5 行字幕、标尺/块/概览条）。
pub(crate) const WAVEFORM_RESERVED_OUTSIDE_PX: f32 = 452.0;
/// 中键拖动越过此像素阈值后锁定主方向，避免平移时微抖触发误缩放。
pub(crate) const MIDDLE_DRAG_DEADZONE_PX: f32 = 4.0;
/// 中键纵向拖动缩放灵敏度：每移动该像素数按 e 倍缩放。
pub(crate) const MIDDLE_ZOOM_PX_PER_E: f32 = 140.0;

/// 字幕块的拖拽种类：整块平移 / 左端修边 / 右端修边。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CueDragKind {
    Move,
    TrimStart,
    TrimEnd,
}

/// 磁吸命中的来源，决定同距时的确定性优先级。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SnapSource {
    Playhead,
    NeighborCue,
    SpeechBoundary,
}

/// 一次磁吸命中：目标时刻与来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SnapHit {
    pub ms: u64,
    pub source: SnapSource,
}

/// 一次字幕块拖拽的全过程状态：按下时抓原始时间，过程中只改预览，
/// 松手才由 App 层一次写回文档。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct CueDragState {
    pub ix: usize,
    pub kind: CueDragKind,
    pub anchor_x: f32,
    pub orig_start_ms: u64,
    pub orig_end_ms: u64,
    pub preview_start_ms: u64,
    pub preview_end_ms: u64,
    pub moved: bool,
    pub snap: Option<SnapHit>,
    /// 整组拖动时的已钳制位移（单条拖动为 0）。
    pub group_delta_ms: i64,
}

/// 一段左闭右闭的可见时间范围（毫秒）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TimelineSpan {
    pub from: u64,
    pub len: u64,
}

impl TimelineSpan {
    pub(crate) fn end(self) -> u64 {
        self.from.saturating_add(self.len)
    }

    pub(crate) fn contains(self, ms: u64) -> bool {
        ms >= self.from && ms <= self.end()
    }

    /// 时间 → 视口内比例，夹在 `[0, 1]`（零长度视口也安全）。
    pub(crate) fn fraction(self, ms: u64) -> f32 {
        if self.len == 0 {
            return 0.0;
        }
        (ms.saturating_sub(self.from) as f32 / self.len as f32).clamp(0.0, 1.0)
    }

    /// 视口比例 → 时间。
    pub(crate) fn time(self, x: f32) -> u64 {
        self.from + (x.clamp(0.0, 1.0) * self.len as f32).round() as u64
    }
}

/// 概览条一次按下锁住的基准。`bar_width` 是按下时的轨道宽度，
/// 移动中优先读持续测量的实时宽度，它只在测量还没就绪时兜底。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PanDragState {
    pub(crate) anchor_x: f32,
    pub(crate) anchor_start_ms: u64,
    pub(crate) bar_width: f32,
}

/// 波形高度拖拽的按下快照：以初始高度为基准算绝对目标，避免累加漂移。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct WaveResizeDragState {
    pub(crate) anchor_y: f32,
    pub(crate) anchor_height_px: f32,
}

/// 中键拖动时间轴/波形锁定的单一方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MiddleDragAxis {
    Horizontal,
    Vertical,
}

/// 中键（滚轮按下）拖动时间轴/波形的按下快照。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct MiddleDragState {
    pub(crate) anchor_x: f32,
    pub(crate) anchor_y: f32,
    pub(crate) anchor_start_ms: u64,
    pub(crate) anchor_len_ms: u64,
    pub(crate) anchor_fraction: f32,
    pub(crate) track_width: f32,
    pub(crate) axis: Option<MiddleDragAxis>,
}

/// 时间轴视口：起点、长度、跟随开关、平移条、波形高度与各类拖拽状态。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TimelineViewport {
    pub(crate) view_start_ms: u64,
    pub(crate) view_len_ms: Option<u64>,
    pub(crate) follow_playhead: bool,
    pub(crate) pan_drag: Option<PanDragState>,
    pub(crate) cue_drag: Option<CueDragState>,
    pub(crate) wave_resize_drag: Option<WaveResizeDragState>,
    pub(crate) middle_drag: Option<MiddleDragState>,
    /// 用户拖过的波形高度（像素）；`None` 随窗口高度取默认档。切文件不重置。
    pub(crate) waveform_height_px: Option<f32>,
    /// 磁吸开关：用户偏好，reset() 切文件时不重置，避免开关被悄悄改掉。
    pub(crate) snap_enabled: bool,
    pub(crate) loop_cue: bool,
}

impl Default for TimelineViewport {
    fn default() -> Self {
        Self {
            view_start_ms: 0,
            view_len_ms: None,
            follow_playhead: true,
            pan_drag: None,
            cue_drag: None,
            wave_resize_drag: None,
            middle_drag: None,
            waveform_height_px: None,
            snap_enabled: true,
            loop_cue: false,
        }
    }
}

impl TimelineViewport {
    /// 最小可见时长：正常/长片至少 500ms，3ms / 800ms 级片段按 `total/16`
    /// 同比缩小，最短 1ms（保证每次缩放步长都真的改变可见范围）。
    pub fn min_len_ms(total_ms: u64) -> u64 {
        500.min((total_ms / 16).max(1)).max(1)
    }

    /// 解析出实际可见窗口；`view_len_ms == None` 时用默认长度（随片长走）。
    pub fn resolved_span(&self, duration_ms: u64) -> TimelineSpan {
        if duration_ms == 0 {
            return TimelineSpan {
                from: 0,
                len: 30_000,
            };
        }
        let len = self
            .view_len_ms
            .unwrap_or_else(|| duration_ms.min(30_000))
            .clamp(Self::min_len_ms(duration_ms), duration_ms);
        let from = self.view_start_ms.min(duration_ms.saturating_sub(len));
        TimelineSpan { from, len }
    }

    pub fn reset(&mut self) {
        self.view_start_ms = 0;
        self.view_len_ms = None;
        self.follow_playhead = true;
        self.loop_cue = false;
        self.pan_drag = None;
        self.cue_drag = None;
        self.wave_resize_drag = None;
        self.middle_drag = None;
        // snap_enabled 与 waveform_height_px 是有意保留的用户偏好，不是单文件视口状态。
    }

    pub fn default_waveform_height_px(viewport_h: f32) -> f32 {
        if viewport_h < 690.0 {
            WAVEFORM_HEIGHT_COMPACT_PX
        } else {
            WAVEFORM_HEIGHT_DEFAULT_PX
        }
    }

    pub fn max_waveform_height_px(viewport_h: f32) -> f32 {
        (viewport_h - WAVEFORM_RESERVED_OUTSIDE_PX)
            .clamp(WAVEFORM_HEIGHT_MIN_PX, WAVEFORM_HEIGHT_HARD_MAX_PX)
    }

    pub fn clamp_waveform_height_px(height_px: f32, viewport_h: f32) -> f32 {
        height_px.clamp(
            WAVEFORM_HEIGHT_MIN_PX,
            Self::max_waveform_height_px(viewport_h),
        )
    }

    pub fn resolved_waveform_height(&self, viewport_h: f32) -> f32 {
        let raw = self
            .waveform_height_px
            .unwrap_or_else(|| Self::default_waveform_height_px(viewport_h));
        Self::clamp_waveform_height_px(raw, viewport_h)
    }

    pub fn wave_resize_target_px(anchor_height_px: f32, dy_px: f32, viewport_h: f32) -> f32 {
        Self::clamp_waveform_height_px(anchor_height_px - dy_px, viewport_h)
    }

    /// 按中键拖动快照计算并应用平移或锚点缩放；返回 `(轴向变化或视口变化, 是否发生了水平平移)`。
    pub fn apply_middle_drag(
        &mut self,
        pointer_x: f32,
        pointer_y: f32,
        live_track_width: f32,
        duration_ms: u64,
    ) -> (bool, bool) {
        let Some(mut drag) = self.middle_drag else {
            return (false, false);
        };
        let dx = pointer_x - drag.anchor_x;
        let dy = pointer_y - drag.anchor_y;
        let axis_just_locked = if drag.axis.is_none() {
            if dx.abs().max(dy.abs()) < MIDDLE_DRAG_DEADZONE_PX {
                return (false, false);
            }
            drag.axis = Some(if dx.abs() >= dy.abs() {
                MiddleDragAxis::Horizontal
            } else {
                MiddleDragAxis::Vertical
            });
            self.middle_drag = Some(drag);
            true
        } else {
            false
        };
        if duration_ms == 0 {
            return (axis_just_locked, false);
        }
        let Some(axis) = drag.axis else {
            return (axis_just_locked, false);
        };
        match axis {
            MiddleDragAxis::Horizontal => {
                let width = if live_track_width > 1.0 {
                    live_track_width
                } else {
                    drag.track_width.max(1.0)
                };
                let delta_ms =
                    (-(dx as f64 / width as f64) * drag.anchor_len_ms as f64).round() as i64;
                let max_start = duration_ms.saturating_sub(drag.anchor_len_ms.min(duration_ms));
                let new_start = if delta_ms >= 0 {
                    drag.anchor_start_ms
                        .saturating_add(delta_ms as u64)
                        .min(max_start)
                } else {
                    drag.anchor_start_ms.saturating_sub(delta_ms.unsigned_abs())
                };
                let changed = new_start != self.view_start_ms;
                self.view_start_ms = new_start;
                (axis_just_locked || changed, changed)
            }
            MiddleDragAxis::Vertical => {
                let factor = (dy as f64 / MIDDLE_ZOOM_PX_PER_E as f64).exp();
                let min_len = Self::min_len_ms(duration_ms);
                let anchor_len = drag.anchor_len_ms.clamp(min_len, duration_ms);
                let new_len = ((anchor_len as f64) * factor)
                    .round()
                    .max(min_len as f64)
                    .min(duration_ms as f64) as u64;
                let anchor_f = drag.anchor_fraction.clamp(0.0, 1.0);
                let anchor_ms = drag
                    .anchor_start_ms
                    .saturating_add((anchor_f * anchor_len as f32).round() as u64);
                let new_start = anchor_ms
                    .saturating_sub((anchor_f * new_len as f32).round() as u64)
                    .min(duration_ms.saturating_sub(new_len));
                let changed = self.view_len_ms != Some(new_len) || self.view_start_ms != new_start;
                self.view_len_ms = Some(new_len);
                self.view_start_ms = new_start;
                (axis_just_locked || changed, false)
            }
        }
    }

    pub fn can_zoom_in(&self, duration_ms: u64) -> bool {
        duration_ms > 0 && self.resolved_span(duration_ms).len > Self::min_len_ms(duration_ms)
    }

    pub fn can_zoom_out(&self, duration_ms: u64) -> bool {
        duration_ms > 0 && self.resolved_span(duration_ms).len < duration_ms
    }

    /// 以视口内的 `anchor_fraction` 处为锚点缩放：锚点对应的时刻在缩放前后
    /// 保持同一屏幕位置（光标/播放头不跳）。
    pub fn zoom_around(&mut self, anchor_fraction: f32, factor: f64, duration_ms: u64) -> bool {
        if duration_ms == 0 || !factor.is_finite() || factor <= 0.0 {
            return false;
        }
        let span = self.resolved_span(duration_ms);
        let anchor_f = anchor_fraction.clamp(0.0, 1.0);
        let anchor_ms = span.time(anchor_f);
        let min_len = Self::min_len_ms(duration_ms);
        let mut new_len = ((span.len as f64) * factor).round() as u64;
        // 极小片段的 0.5×/2× 可能因取整原地不动，强制走一格。
        if factor < 1.0 && new_len >= span.len {
            new_len = span.len.saturating_sub(1);
        } else if factor > 1.0 && new_len <= span.len {
            new_len = span.len.saturating_add(1);
        }
        new_len = new_len.clamp(min_len, duration_ms);
        if new_len == span.len {
            return false;
        }
        let new_start = anchor_ms
            .saturating_sub((anchor_f * new_len as f32).round() as u64)
            .min(duration_ms.saturating_sub(new_len));
        self.view_len_ms = Some(new_len);
        self.view_start_ms = new_start;
        true
    }

    /// 工具栏的 ± 一档缩放：播放头可见时钉住它在屏幕上的位置，不可见时以
    /// 视口中心为锚点。
    pub fn zoom_step(&mut self, zoom_in: bool, playhead_ms: u64, duration_ms: u64) -> bool {
        let span = self.resolved_span(duration_ms);
        let anchor = if span.contains(playhead_ms) {
            span.fraction(playhead_ms)
        } else {
            0.5
        };
        self.zoom_around(anchor, if zoom_in { 0.5 } else { 2.0 }, duration_ms)
    }

    /// 按毫秒平移视口；正数向时间后方，负数向时间前方。
    pub fn pan_by_ms(&mut self, delta_ms: i64, duration_ms: u64) -> bool {
        if duration_ms == 0 {
            return false;
        }
        let span = self.resolved_span(duration_ms);
        let max_start = duration_ms.saturating_sub(span.len);
        let new_start = if delta_ms >= 0 {
            span.from.saturating_add(delta_ms as u64).min(max_start)
        } else {
            span.from.saturating_sub(delta_ms.unsigned_abs())
        };
        if new_start == span.from {
            return false;
        }
        self.view_start_ms = new_start;
        true
    }

    /// 平移条拖到绝对起点。
    pub fn pan_to_start_ms(&mut self, start_ms: u64, duration_ms: u64) -> bool {
        if duration_ms == 0 {
            return false;
        }
        let span = self.resolved_span(duration_ms);
        let new_start = start_ms.min(duration_ms.saturating_sub(span.len));
        if new_start == span.from {
            return false;
        }
        self.view_start_ms = new_start;
        true
    }

    /// 跟随播放头：翻页式播放推进到视口 90% 处才翻页，把播放头摆回左侧 15% 处；
    /// 离散定位或重新打开跟随时，把播放头直接摆到视口中央。
    pub fn ensure_playhead_visible(
        &mut self,
        playhead_ms: u64,
        duration_ms: u64,
        page_turn: bool,
    ) -> bool {
        if !self.follow_playhead || duration_ms == 0 {
            return false;
        }
        let span = self.resolved_span(duration_ms);
        if span.len >= duration_ms {
            return false;
        }
        let max_start = duration_ms.saturating_sub(span.len);
        let new_start = if page_turn {
            let threshold = span
                .from
                .saturating_add((span.len * 9) / 10)
                .max(span.from.saturating_add(1));
            if playhead_ms < span.from
                || (playhead_ms >= threshold
                    && playhead_ms < duration_ms
                    && span.end() < duration_ms)
            {
                playhead_ms
                    .saturating_sub((span.len * 15) / 100)
                    .min(max_start)
            } else {
                return false;
            }
        } else if span.contains(playhead_ms) {
            return false;
        } else {
            playhead_ms.saturating_sub(span.len / 2).min(max_start)
        };
        if new_start == span.from {
            return false;
        }
        self.view_start_ms = new_start;
        true
    }
}

/// 8px 磁吸半径换算成毫秒：视口越窄（每像素代表的时间越多），
/// 阈值越大，用户手感始终保持约 8 像素的吸附距离。
pub(crate) fn snap_threshold_ms(span: TimelineSpan, track_width: f32) -> u64 {
    ((SNAP_THRESHOLD_PX / track_width.max(1.0)) as f64 * span.len as f64)
        .round()
        .max(1.0) as u64
}

/// `solve_cue_drag` 的入参打包：参数多但各司其职，打包成一个只读视图
/// 既守住 clippy 的参数上限，也让调用方一眼看出「纯函数只读这些状态」。
pub(crate) struct CueDragSolveParams<'a> {
    pub drag: &'a CueDragState,
    pub delta_ms: i64,
    pub cues: &'a [oneasr_core::Cue],
    pub duration_ms: u64,
    pub playhead_ms: u64,
    pub threshold_ms: u64,
    pub speech_boundaries: &'a [u64],
    pub allow_snap: bool,
}

/// 把带符号位移加到时间基点，饱和钳到 0/u64::MAX，不绕回。
fn shifted(base: u64, delta_ms: i64) -> u64 {
    if delta_ms >= 0 {
        base.saturating_add(delta_ms as u64)
    } else {
        base.saturating_sub(delta_ms.unsigned_abs())
    }
}

/// 磁吸来源的确定性优先级：同距时播放头 > 邻块 > 语音边界。
fn snap_rank(source: SnapSource) -> u8 {
    match source {
        SnapSource::Playhead => 0,
        SnapSource::NeighborCue => 1,
        SnapSource::SpeechBoundary => 2,
    }
}

/// 在所有磁吸候选中取离 `target` 最近的一枚；距离相同按
/// `snap_rank` 的固定优先级。`valid` 负责过滤落点不合法（越界、重叠）的候选。
fn best_snap(
    target: u64,
    params: &CueDragSolveParams<'_>,
    valid: impl Fn(u64) -> bool,
) -> Option<SnapHit> {
    if !params.allow_snap {
        return None;
    }
    let mut best: Option<SnapHit> = None;
    let mut consider = |ms: u64, source: SnapSource| {
        if !valid(ms) {
            return;
        }
        let dist = ms.abs_diff(target);
        if dist > params.threshold_ms {
            return;
        }
        let replace = best.is_none_or(|hit| {
            (dist, snap_rank(source)) < (hit.ms.abs_diff(target), snap_rank(hit.source))
        });
        if replace {
            best = Some(SnapHit { ms, source });
        }
    };
    consider(params.playhead_ms, SnapSource::Playhead);
    for (ix, cue) in params.cues.iter().enumerate() {
        if ix == params.drag.ix {
            continue;
        }
        consider(cue.end_ms, SnapSource::NeighborCue);
        consider(cue.start_ms, SnapSource::NeighborCue);
    }
    for &ms in params.speech_boundaries {
        consider(ms, SnapSource::SpeechBoundary);
    }
    best
}

fn cue_bounds(
    cues: &[oneasr_core::Cue],
    ix: usize,
    start: u64,
    end: u64,
    duration_ms: u64,
) -> (u64, u64) {
    // 只认「本来就排在两侧、且不反向交叠」的邻块；外部字幕原本重叠时
    // 不强按它跳位，仍以媒体边界为限。
    let min_bound = cues
        .get(ix.wrapping_sub(1))
        .filter(|prev| ix > 0 && prev.end_ms <= start)
        .map_or(0, |prev| prev.end_ms);
    let cap = if duration_ms > 0 {
        duration_ms.max(end)
    } else {
        u64::MAX
    };
    let max_bound = cues
        .get(ix.saturating_add(1))
        .filter(|next| next.start_ms >= end)
        .map_or(cap, |next| next.start_ms.min(cap));

    (min_bound, max_bound)
}

pub(crate) fn aligned_cue_edge(
    cues: &[oneasr_core::Cue],
    ix: usize,
    align_start: bool,
    playhead_ms: u64,
    duration_ms: u64,
) -> Option<(u64, u64)> {
    let cue = cues.get(ix)?;
    let (start, end) = (cue.start_ms, cue.end_ms);
    let min_len = end.saturating_sub(start).clamp(1, MIN_CUE_DURATION_MS);
    let (lo, hi) = cue_bounds(cues, ix, start, end, duration_ms);
    if align_start {
        if playhead_ms > end.saturating_sub(min_len) {
            return None;
        }
        let new_start = playhead_ms.max(lo);
        (new_start != start).then_some((new_start, end))
    } else {
        if playhead_ms < start.saturating_add(min_len) {
            return None;
        }
        let new_end = playhead_ms.min(hi);
        (new_end != end).then_some((start, new_end))
    }
}

pub(crate) fn loop_cue_bounds(
    cues: &[oneasr_core::Cue],
    selected: Option<usize>,
    position_ms: u64,
) -> Option<(u64, u64)> {
    let cue = match selected {
        Some(ix) => cues.get(ix)?,
        None => cues
            .iter()
            .find(|c| c.start_ms <= position_ms && position_ms < c.end_ms)?,
    };
    (cue.end_ms > cue.start_ms).then_some((cue.start_ms, cue.end_ms))
}

pub(crate) fn loop_wrap_target(now_ms: u64, bounds: (u64, u64)) -> Option<u64> {
    (bounds.1 > bounds.0 && now_ms >= bounds.1).then_some(bounds.0)
}

/// 字幕块拖拽的纯算法：给定原始时间、位移与邻块/媒体边界，算出预览
/// 起止时间与磁吸命中。全程无副作用，预览态不碰文档。
pub(crate) fn solve_cue_drag(params: CueDragSolveParams<'_>) -> (u64, u64, Option<SnapHit>) {
    let drag = params.drag;
    let orig_len = drag.orig_end_ms.saturating_sub(drag.orig_start_ms);
    // 常规条目修边下限 100ms；极短导入条目维持原长，不强行拉长也不塌成 0。
    let min_len = orig_len.clamp(1, MIN_CUE_DURATION_MS);

    let (min_bound, max_bound) = cue_bounds(
        params.cues,
        drag.ix,
        drag.orig_start_ms,
        drag.orig_end_ms,
        params.duration_ms,
    );
    match drag.kind {
        CueDragKind::Move => {
            let high = max_bound.saturating_sub(orig_len);
            let raw_start = if high < min_bound {
                min_bound
            } else {
                shifted(drag.orig_start_ms, params.delta_ms).clamp(min_bound, high)
            };
            // 左右两条边各自就近尝试磁吸，落点必须仍能装下整条且不越界。
            let left_hit = best_snap(raw_start, &params, |ms| {
                ms >= min_bound && ms.saturating_add(orig_len) <= max_bound
            });
            let right_hit = best_snap(raw_start.saturating_add(orig_len), &params, |ms| {
                ms >= min_bound.saturating_add(orig_len) && ms <= max_bound
            });
            let pick = match (left_hit, right_hit) {
                (Some(left), Some(right)) => {
                    let left_dist = left.ms.abs_diff(raw_start);
                    let right_dist = right.ms.abs_diff(raw_start.saturating_add(orig_len));
                    Some(
                        if (right_dist, snap_rank(right.source))
                            < (left_dist, snap_rank(left.source))
                        {
                            (right.ms.saturating_sub(orig_len), right)
                        } else {
                            (left.ms, left)
                        },
                    )
                }
                (Some(left), None) => Some((left.ms, left)),
                (None, Some(right)) => Some((right.ms.saturating_sub(orig_len), right)),
                (None, None) => None,
            };
            match pick {
                Some((start, hit))
                    if start >= min_bound && start.saturating_add(orig_len) <= max_bound =>
                {
                    (start, start.saturating_add(orig_len), Some(hit))
                }
                _ => (raw_start, raw_start.saturating_add(orig_len), None),
            }
        }
        CueDragKind::TrimStart => {
            let high = drag.orig_end_ms.saturating_sub(min_len);
            let raw_start = if high < min_bound {
                min_bound
            } else {
                shifted(drag.orig_start_ms, params.delta_ms).clamp(min_bound, high)
            };
            let hit = best_snap(raw_start, &params, |ms| ms >= min_bound && ms <= high);
            match hit {
                Some(hit) if hit.ms <= high => (hit.ms, drag.orig_end_ms, Some(hit)),
                _ => (raw_start, drag.orig_end_ms, None),
            }
        }
        CueDragKind::TrimEnd => {
            let low = drag.orig_start_ms.saturating_add(min_len);
            let raw_end = if low > max_bound {
                max_bound
            } else {
                shifted(drag.orig_end_ms, params.delta_ms).clamp(low, max_bound)
            };
            let hit = best_snap(raw_end, &params, |ms| ms >= low && ms <= max_bound);
            match hit {
                Some(hit) if hit.ms >= low => (drag.orig_start_ms, hit.ms, Some(hit)),
                _ => (drag.orig_start_ms, raw_end, None),
            }
        }
    }
}

/// 字幕块拖动时只读反馈给 UI 的边界状态（不参与位移求解、不碰文档）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CueDragBoundaryHint {
    /// 预览已贴住上一条相邻字幕（剩余间隔 0 ms）。
    PrevAdjacent,
    /// 预览已贴住下一条相邻字幕（剩余间隔 0 ms）。
    NextAdjacent,
    /// 正在往上一条方向拖，实际剩余间隔（毫秒）。
    GapPrev(u64),
    /// 正在往下一条方向拖，实际剩余间隔（毫秒）。
    GapNext(u64),
    /// 已到媒体起点且前方无相邻字幕。
    MediaStart,
    /// 已到媒体末尾且后方无相邻字幕。
    MediaEnd,
}

/// 只读计算当前拖拽预览相对相邻非拖拽条目的剩余间隔与边界提示。
/// `delta_ms` 是本次请求的未钳制位移：负值表示继续往左/上一条推，正值表示往右/下一条推。
/// 邻块资格与 `cue_bounds` 一致（不按索引之外的远邻凑数）；分组多选拖动不套用单条邻块提示。
pub(crate) fn cue_drag_boundary_hint(
    cues: &[oneasr_core::Cue],
    drag: &CueDragState,
    group: &[usize],
    duration_ms: u64,
    delta_ms: i64,
) -> Option<CueDragBoundaryHint> {
    if !group.is_empty() || drag.ix >= cues.len() {
        return None;
    }
    let prev_end = drag.ix.checked_sub(1).and_then(|prev_ix| {
        cues.get(prev_ix)
            .filter(|prev| prev.end_ms <= drag.orig_start_ms)
            .map(|prev| prev.end_ms)
    });
    let next_start = cues
        .get(drag.ix.saturating_add(1))
        .filter(|next| next.start_ms >= drag.orig_end_ms)
        .map(|next| next.start_ms);
    let gap_prev = prev_end.map(|end| drag.preview_start_ms.saturating_sub(end));
    let gap_next = next_start.map(|start| start.saturating_sub(drag.preview_end_ms));

    let push_prev = drag.kind != CueDragKind::TrimEnd && delta_ms < 0;
    let push_next = drag.kind != CueDragKind::TrimStart && delta_ms > 0;
    if push_prev {
        if let Some(gap) = gap_prev {
            return Some(if gap == 0 {
                CueDragBoundaryHint::PrevAdjacent
            } else {
                CueDragBoundaryHint::GapPrev(gap)
            });
        }
        return (drag.preview_start_ms == 0).then_some(CueDragBoundaryHint::MediaStart);
    }
    if push_next {
        if let Some(gap) = gap_next {
            return Some(if gap == 0 {
                CueDragBoundaryHint::NextAdjacent
            } else {
                CueDragBoundaryHint::GapNext(gap)
            });
        }
        return (duration_ms > 0 && drag.preview_end_ms >= duration_ms)
            .then_some(CueDragBoundaryHint::MediaEnd);
    }
    None
}

/// 可见条目集合：起止时间均非递减的字幕用 `Range` 二分定位，零分配；
/// 外来源乱序或嵌套（后条结束早于前条）时退化成线性筛选，结果一条不漏。
pub(crate) enum VisibleCues {
    Range(Range<usize>),
    Indices(Vec<usize>),
}

impl IntoIterator for VisibleCues {
    type Item = usize;
    type IntoIter = std::iter::Chain<std::ops::Range<usize>, std::vec::IntoIter<usize>>;

    fn into_iter(self) -> Self::IntoIter {
        match self {
            Self::Range(range) => range.chain(Vec::new()),
            Self::Indices(indices) => (0..0).chain(indices),
        }
    }
}

/// 求与 `[span.from, span.end()]` 相交的条目下标。
pub(crate) fn visible_cue_indices(
    cues: &[oneasr_core::Cue],
    span: TimelineSpan,
    monotonic_non_overlapping: bool,
) -> VisibleCues {
    if monotonic_non_overlapping {
        let end = cues.partition_point(|cue| cue.start_ms < span.end());
        let start = cues[..end].partition_point(|cue| cue.end_ms <= span.from);
        VisibleCues::Range(start..end)
    } else {
        VisibleCues::Indices(
            cues.iter()
                .enumerate()
                .filter_map(|(ix, cue)| {
                    (cue.end_ms > span.from && cue.start_ms < span.end()).then_some(ix)
                })
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cue(start_ms: u64, end_ms: u64) -> oneasr_core::Cue {
        oneasr_core::Cue {
            index: 0,
            start_ms,
            end_ms,
            text: String::new(),
        }
    }

    fn monotonic(cues: &[oneasr_core::Cue]) -> bool {
        cues.windows(2)
            .all(|w| w[0].start_ms <= w[1].start_ms && w[0].end_ms <= w[1].end_ms)
    }

    #[test]
    fn cursor_anchored_zoom_pins_the_anchor_time_at_every_fraction() {
        for duration in [8_000_u64, 100_000] {
            for anchor in [0.0_f32, 0.25, 0.5, 0.8, 1.0] {
                for (factor, label) in [(0.8_f64, "in"), (1.25, "out")] {
                    let mut viewport = TimelineViewport::default();
                    // 先放大一档，保证缩小时还有余量；否则 8s 片段的 1.25×
                    // 会被全长上限夹回原值，属于边界的合法 no-op。
                    assert!(viewport.zoom_around(0.5, 0.5, duration));
                    let anchor_ms = viewport.resolved_span(duration).time(anchor);
                    assert!(
                        viewport.zoom_around(anchor, factor, duration),
                        "{duration}ms {label}@{anchor} 应真的缩放"
                    );
                    let zoomed = viewport.resolved_span(duration);
                    let drift = zoomed.fraction(anchor_ms) - anchor;
                    let tolerance = 1.0 / zoomed.len.max(1) as f32 + f32::EPSILON;
                    assert!(
                        drift.abs() <= tolerance,
                        "{duration}ms {label}@{anchor}: 锚点漂移 {drift:.6}"
                    );
                }
            }
        }
    }

    #[test]
    fn zoom_bounds_cover_empty_tiny_short_and_long_media() {
        assert_eq!(TimelineViewport::min_len_ms(3), 1);
        assert_eq!(TimelineViewport::min_len_ms(800), 50);
        assert_eq!(TimelineViewport::min_len_ms(8_000), 500);
        assert_eq!(TimelineViewport::min_len_ms(100_000), 500);

        let mut empty = TimelineViewport::default();
        assert_eq!(empty.resolved_span(0).len, 30_000);
        assert!(!empty.can_zoom_in(0));
        assert!(!empty.can_zoom_out(0));
        assert!(!empty.zoom_around(0.5, 0.5, 0));

        let mut tiny = TimelineViewport::default();
        let mut steps = 0;
        while tiny.can_zoom_in(3) {
            assert!(tiny.zoom_step(true, 2, 3));
            steps += 1;
            assert!(steps < 10, "3ms 片段应能收敛到 1ms");
        }
        assert_eq!(tiny.resolved_span(3).len, 1);
        assert!(!tiny.can_zoom_in(3));
        assert!(tiny.can_zoom_out(3));
        while tiny.can_zoom_out(3) {
            assert!(tiny.zoom_step(false, 2, 3));
        }
        assert_eq!(tiny.resolved_span(3).len, 3);
        assert!(!tiny.can_zoom_out(3));

        let mut short = TimelineViewport::default();
        assert_eq!(short.resolved_span(8_000).len, 8_000);
        assert!(!short.can_zoom_out(8_000));
        assert!(short.zoom_step(true, 5_000, 8_000));
        // 播放头在右端 1.0 处（5000ms）：缩短视口时锚点仍钉在右端，
        // 即新视口 [2500, 6500]，不是把右端贴到媒体末尾。
        assert_eq!(
            short.resolved_span(8_000),
            TimelineSpan {
                from: 2_500,
                len: 4_000
            }
        );

        let mut long = TimelineViewport::default();
        assert_eq!(long.resolved_span(100_000).len, 30_000);
        assert!(long.can_zoom_in(100_000) && long.can_zoom_out(100_000));
        assert!(!long.zoom_around(0.5, f64::NAN, 100_000));
        assert!(!long.zoom_around(0.5, 0.0, 100_000));
        assert!(long.zoom_around(0.5, 4.0, 100_000));
        assert_eq!(long.resolved_span(100_000).len, 100_000);
        assert!(!long.can_zoom_out(100_000));
    }

    #[test]
    fn pan_is_clamped_and_independent_of_the_playhead() {
        let mut viewport = TimelineViewport::default();
        let duration = 100_000;
        let playhead = 50_000;
        assert!(viewport.zoom_step(true, playhead, duration));
        let before = viewport.resolved_span(duration);
        assert_eq!(before.fraction(playhead), 1.);
        assert!(viewport.pan_by_ms(-5_000, duration));
        let after = viewport.resolved_span(duration);
        assert_eq!(after.from, before.from.saturating_sub(5_000));
        assert_eq!(after.len, before.len);
        assert!(after.fraction(playhead) > 0.5, "向左平移后播放头应偏右");

        assert!(viewport.pan_by_ms(i64::MAX, duration));
        let span = viewport.resolved_span(duration);
        assert_eq!(span.from, duration - span.len, "右移应夹到末尾");
        assert!(!viewport.pan_by_ms(1, duration), "已到边界应无变化");

        assert!(viewport.pan_to_start_ms(1_000, duration));
        assert_eq!(viewport.resolved_span(duration).from, 1_000);
        assert!(!viewport.pan_to_start_ms(1_000, duration));
        assert!(!viewport.pan_by_ms(1, 0));
    }

    #[test]
    fn follow_playhead_page_turn_centers_on_discrete_seek_and_respects_toggle() {
        let mut viewport = TimelineViewport::default();
        let duration = 100_000;
        assert!(viewport.zoom_step(true, 10_000, duration));
        assert_eq!(viewport.resolved_span(duration).len, 15_000);

        assert!(!viewport.ensure_playhead_visible(10_000, duration, false));
        assert_eq!(viewport.resolved_span(duration).from, 5_000);

        assert!(!viewport.ensure_playhead_visible(10_000, duration, false));
        assert!(viewport.ensure_playhead_visible(40_000, duration, false));
        let span = viewport.resolved_span(duration);
        assert!(span.contains(40_000));
        assert!((span.fraction(40_000) - 0.5).abs() <= 1.0 / span.len as f32);

        let before_page = viewport.resolved_span(duration);
        assert!(!viewport.ensure_playhead_visible(41_000, duration, true));
        assert_eq!(viewport.resolved_span(duration), before_page);
        assert!(viewport.ensure_playhead_visible(50_000, duration, true));
        let after_page = viewport.resolved_span(duration);
        assert!(after_page.from > before_page.from && after_page.contains(50_000));

        viewport.follow_playhead = false;
        assert!(!viewport.ensure_playhead_visible(95_000, duration, false));
        assert!(!viewport.ensure_playhead_visible(95_000, duration, true));
        assert_eq!(viewport.resolved_span(duration), after_page);
    }

    #[test]
    fn visible_cue_fast_path_matches_bruteforce_over_two_thousand_cues() {
        let cues: Vec<_> = (0..2_000).map(|i| cue(i * 50, i * 50 + 40)).collect();
        assert!(monotonic(&cues));
        for (from, len) in [
            (0, 1),
            (0, 30_000),
            (99_950, 30_000),
            (1_000, 500),
            (100_000, 10_000),
            (19_999, 1),
        ] {
            let span = TimelineSpan { from, len };
            let expected: Vec<usize> = cues
                .iter()
                .enumerate()
                .filter_map(|(ix, c)| {
                    (c.end_ms > span.from && c.start_ms < span.end()).then_some(ix)
                })
                .collect();
            let actual: Vec<usize> = visible_cue_indices(&cues, span, true).into_iter().collect();
            assert_eq!(actual, expected, "span={from}+{len}");
        }
    }

    #[test]
    fn visible_cue_fallback_is_lossless_for_straddling_and_unsorted_cues() {
        let cues = vec![
            cue(950, 1_050),
            cue(0, 100),
            cue(2_000, 2_100),
            cue(0, 0),
            cue(1_010, 1_020),
        ];
        assert!(!monotonic(&cues));
        let span = TimelineSpan {
            from: 1_000,
            len: 100,
        };
        let expected: Vec<usize> = cues
            .iter()
            .enumerate()
            .filter_map(|(ix, c)| (c.end_ms > span.from && c.start_ms < span.end()).then_some(ix))
            .collect();
        assert_eq!(expected, vec![0, 4]);
        let actual: Vec<usize> = visible_cue_indices(&cues, span, false)
            .into_iter()
            .collect();
        assert_eq!(actual, expected, "乱序交叠条目走线性路径也不漏");
    }

    fn dragging(ix: usize, kind: CueDragKind, start: u64, end: u64) -> CueDragState {
        CueDragState {
            ix,
            kind,
            anchor_x: 0.0,
            orig_start_ms: start,
            orig_end_ms: end,
            preview_start_ms: start,
            preview_end_ms: end,
            moved: true,
            snap: None,
            group_delta_ms: 0,
        }
    }

    fn solve(
        drag: &CueDragState,
        cues: &[oneasr_core::Cue],
        delta_ms: i64,
        playhead_ms: u64,
        threshold_ms: u64,
        speech: &[u64],
        allow_snap: bool,
    ) -> (u64, u64, Option<SnapHit>) {
        solve_cue_drag(CueDragSolveParams {
            drag,
            delta_ms,
            cues,
            duration_ms: 10_000,
            playhead_ms,
            threshold_ms,
            speech_boundaries: speech,
            allow_snap,
        })
    }

    #[test]
    fn cue_drag_boundary_reports_three_ms_gap_and_zero_adjacency_both_sides() {
        use super::CueDragBoundaryHint as H;
        let cues = vec![cue(0, 1_000), cue(1_003, 2_000), cue(2_003, 3_000)];

        // 第二条往前推到还剩 3 ms 间隙：如实报 3 ms 剩余间隔。
        let mut left_drag = dragging(1, CueDragKind::Move, 1_003, 2_000);
        left_drag.preview_start_ms = 1_003;
        assert_eq!(
            super::cue_drag_boundary_hint(&cues, &left_drag, &[], 10_000, -1),
            Some(H::GapPrev(3))
        );
        // 再推 3 ms 贴上上一条（或原本就紧邻继续左推拖不动）：报已紧邻上一条。
        left_drag.preview_start_ms = 1_000;
        assert_eq!(
            super::cue_drag_boundary_hint(&cues, &left_drag, &[], 10_000, -3),
            Some(H::PrevAdjacent)
        );
        // 远离上一条（往右拖）时不报左侧提示。
        left_drag.preview_start_ms = 1_010;
        left_drag.preview_end_ms = 2_007;
        assert_eq!(
            super::cue_drag_boundary_hint(&cues, &left_drag, &[], 10_000, 0),
            None
        );

        // 第二条往后推到下一条还剩 3 ms，再贴住下一条。
        let mut right_drag = dragging(1, CueDragKind::Move, 1_003, 2_000);
        right_drag.preview_end_ms = 2_000;
        assert_eq!(
            super::cue_drag_boundary_hint(&cues, &right_drag, &[], 10_000, 5),
            Some(H::GapNext(3))
        );
        right_drag.preview_end_ms = 2_003;
        assert_eq!(
            super::cue_drag_boundary_hint(&cues, &right_drag, &[], 10_000, 3),
            Some(H::NextAdjacent)
        );
    }

    #[test]
    fn cue_drag_boundary_respects_trim_side_media_edges_and_groups() {
        use super::CueDragBoundaryHint as H;
        let cues = vec![cue(0, 1_000), cue(1_003, 2_000), cue(2_003, 3_000)];
        // 右修边（TrimEnd）往左收不触发上一条提示；左修边（TrimStart）往右收不触发下一条提示。
        let mut trim_end = dragging(1, CueDragKind::TrimEnd, 1_003, 2_000);
        trim_end.preview_end_ms = 1_500;
        assert_eq!(
            super::cue_drag_boundary_hint(&cues, &trim_end, &[], 10_000, -100),
            None
        );
        trim_end.preview_end_ms = 2_003;
        assert_eq!(
            super::cue_drag_boundary_hint(&cues, &trim_end, &[], 10_000, 500),
            Some(H::NextAdjacent)
        );
        let mut trim_start = dragging(1, CueDragKind::TrimStart, 1_003, 2_000);
        trim_start.preview_start_ms = 1_003;
        assert_eq!(
            super::cue_drag_boundary_hint(&cues, &trim_start, &[], 10_000, 5),
            None
        );

        // 首尾贴媒体边界。
        let head = vec![cue(0, 500)];
        let mut first = dragging(0, CueDragKind::Move, 0, 500);
        assert_eq!(
            super::cue_drag_boundary_hint(&head, &first, &[], 10_000, -20),
            Some(H::MediaStart)
        );
        first.preview_start_ms = 1_000;
        first.preview_end_ms = 1_500;
        let _ = first;
        let mut last = dragging(0, CueDragKind::Move, 0, 500);
        last.preview_start_ms = 9_500;
        last.preview_end_ms = 10_000;
        assert_eq!(
            super::cue_drag_boundary_hint(&head, &last, &[], 10_000, 20),
            Some(H::MediaEnd)
        );

        // 分组拖动：不返回单条邻块提示，预览与分组计算本身不变。
        let gdrag = dragging(1, CueDragKind::Move, 1_003, 2_000);
        assert_eq!(
            super::cue_drag_boundary_hint(&cues, &gdrag, &[1, 2], 10_000, -100),
            None
        );
    }

    #[test]
    fn snap_threshold_scales_pixels_to_time_and_defaults_keep_user_preference() {
        let span = TimelineSpan {
            from: 0,
            len: 10_000,
        };
        assert_eq!(snap_threshold_ms(span, 1_000.0), 80);
        assert_eq!(snap_threshold_ms(span, 0.0), 80_000);
        // NaN 经 f32::max 忽略后同样收敛到 1px 分母 → 8px = 80_000ms。
        assert_eq!(snap_threshold_ms(span, f32::NAN), 80_000);
        let mut viewport = TimelineViewport::default();
        assert!(viewport.snap_enabled && viewport.cue_drag.is_none());
        viewport.snap_enabled = false;
        viewport.pan_drag = Some(PanDragState {
            anchor_x: 1.0,
            anchor_start_ms: 2,
            bar_width: 1.0,
        });
        viewport.reset();
        assert!(!viewport.snap_enabled, "切文件不该重置用户的磁吸开关");
        assert!(viewport.pan_drag.is_none() && viewport.cue_drag.is_none());
    }

    #[test]
    fn move_keeps_duration_clamps_to_neighbors_and_snaps_to_closest_edge() {
        let cues = vec![cue(0, 1_000), cue(2_000, 3_000), cue(5_000, 6_000)];
        let drag = dragging(1, CueDragKind::Move, 2_000, 3_000);

        // 无磁吸：保持 1000ms 时长，精确落在 raw 位置。
        let (s, e, hit) = solve(&drag, &cues, 500, 9_999, 50, &[], false);
        assert_eq!((s, e, hit), (2_500, 3_500, None));
        // 左邻封住：不能拖到前一条内部（下界 = 前条结束 1000ms）。
        let (s, e, _) = solve(&drag, &cues, -2_000, 9_999, 50, &[], false);
        assert_eq!((s, e), (1_000, 2_000));
        // 右邻封住：整条右端不能越过下一条开始 5000ms。
        let (s, e, _) = solve(&drag, &cues, 5_000, 9_999, 50, &[], false);
        assert_eq!((s, e), (4_000, 5_000));

        // 左边缘离播放头更近：整条左端吸附到播放头。
        let (s, e, hit) = solve(&drag, &cues, 450, 2_480, 50, &[], true);
        assert_eq!(s, 2_480, "左边缘应吸附到播放头");
        assert_eq!(e, 3_480, "整块平移保持原时长");
        assert_eq!(
            hit,
            Some(SnapHit {
                ms: 2_480,
                source: SnapSource::Playhead
            })
        );
        // 右边缘离语音边界更近：整条右端吸附，起点相应回退。
        let (s, e, hit) = solve(&drag, &cues, 450, 9_999, 50, &[3_480], true);
        assert_eq!((s, e), (2_480, 3_480));
        assert_eq!(
            hit,
            Some(SnapHit {
                ms: 3_480,
                source: SnapSource::SpeechBoundary
            })
        );
        // 距播放头与语音边界完全相等：无论哪侧命中，播放头优先级高于语音边界。
        let (s, _, hit) = solve(&drag, &cues, 480, 2_480, 50, &[3_480], true);
        assert_eq!(s, 2_480);
        assert_eq!(hit.expect("应命中").source, SnapSource::Playhead);
        let (s, e, hit) = solve(&drag, &cues, 480, 3_490, 50, &[2_470], true);
        assert_eq!((s, e), (2_490, 3_490));
        assert_eq!(
            hit,
            Some(SnapHit {
                ms: 3_490,
                source: SnapSource::Playhead
            }),
            "左右同距 10ms 时，右侧播放头应胜过左侧语音边界"
        );
        // 磁吸落点若越界，必须放弃磁吸，退回合法自由位置。此处用一条
        // 无邻块的短媒体（媒体上限 2500ms 小于原右端，按原右端 3000ms 兜底），
        // 播放头 2050 距左边缘仅 50ms 但会把整条推出上限。
        let no_cues: Vec<oneasr_core::Cue> = Vec::new();
        let (s, e, hit) = solve_cue_drag(CueDragSolveParams {
            drag: &drag,
            delta_ms: 2_000,
            cues: &no_cues,
            duration_ms: 2_500,
            playhead_ms: 2_050,
            threshold_ms: 100,
            speech_boundaries: &[],
            allow_snap: true,
        });
        assert_eq!((s, e), (2_000, 3_000), "越界磁吸应退回钳制后的自由位置");
        assert_eq!(hit, None, "唯一候选会把整条推出媒体上限，必须否决");
    }

    #[test]
    fn trim_start_and_end_hold_the_other_edge_and_minimum_duration() {
        let cues = vec![cue(0, 1_000), cue(1_000, 4_000), cue(6_000, 7_000)];
        let head = dragging(1, CueDragKind::TrimStart, 1_000, 4_000);
        let (s, e, _) = solve(&head, &cues, 500, 9_999, 50, &[], false);
        assert_eq!((s, e), (1_500, 4_000), "修左边时右端不动");
        let (s, _, _) = solve(&head, &cues, 5_000, 9_999, 50, &[], false);
        assert_eq!(s, 3_900, "左修边要留 100ms 最小时长");
        let (s, _, hit) = solve(&head, &cues, 520, 1_480, 50, &[], true);
        assert_eq!(s, 1_480);
        assert_eq!(
            hit,
            Some(SnapHit {
                ms: 1_480,
                source: SnapSource::Playhead
            })
        );

        let tail = dragging(1, CueDragKind::TrimEnd, 1_000, 4_000);
        let (s, e, _) = solve(&tail, &cues, -500, 9_999, 50, &[], false);
        assert_eq!((s, e), (1_000, 3_500), "修右边时左端不动");
        let (_, e, _) = solve(&tail, &cues, -5_000, 9_999, 50, &[], false);
        assert_eq!(e, 1_100, "右修边要留 100ms 最小时长");
        // 让 raw 末端落在播放头 3480 附近（原末端 4000 - 520）才会触发吸附。
        let (_, e, hit) = solve(&tail, &cues, -520, 3_480, 50, &[], true);
        assert_eq!(e, 3_480);
        assert_eq!(
            hit,
            Some(SnapHit {
                ms: 3_480,
                source: SnapSource::Playhead
            })
        );

        // 极短导入条目：下限按原长算，不强行拉长到 100ms，也不塌成 0。
        let tiny = [cue(0, 20)];
        let short_tail = dragging(0, CueDragKind::TrimEnd, 0, 20);
        let (s, e, _) = solve(&short_tail, &tiny, -5_000, 9_999, 10, &[], false);
        assert_eq!((s, e), (0, 20), "20ms 条目修边后仍是 20ms，不塌成 0");
        let short_head = dragging(0, CueDragKind::TrimStart, 0, 20);
        let (s, e, _) = solve(&short_head, &tiny, 5_000, 9_999, 10, &[], false);
        assert_eq!((s, e), (0, 20));

        // 同距时邻块边界优先于语音边界。
        let (_, e, hit) = solve(&tail, &cues, 1_980, 9_999, 50, &[6_000], true);
        assert_eq!(e, 6_000);
        assert_eq!(hit.expect("应命中").source, SnapSource::NeighborCue);
    }

    #[test]
    fn bypass_snap_lands_exactly_and_overlapping_neighbors_do_not_jump() {
        let cues = vec![cue(0, 1_000), cue(2_000, 3_000), cue(5_000, 6_000)];
        let drag = dragging(1, CueDragKind::Move, 2_000, 3_000);
        let (s, _, hit) = solve(&drag, &cues, 487, 2_490, 50, &[3_490], false);
        assert_eq!(s, 2_487, "Alt 绕过磁吸后应精确落在自由位置");
        assert_eq!(hit, None);

        // 外部字幕本来就重叠：不强行跳到邻块边界，只受媒体时长约束。
        let overlapping = vec![cue(0, 2_500), cue(2_000, 3_000)];
        let (s, e, _) = solve(&drag, &overlapping, -1_500, 9_999, 50, &[], false);
        assert_eq!((s, e), (500, 1_500), "交叠邻块不该把条目硬推到 2500ms");
    }

    #[test]
    fn precise_edge_limits() {
        let cues = [cue(0, 500), cue(600, 1000), cue(1200, 1230)];
        let edge = |start, ms| aligned_cue_edge(&cues, 1, start, ms, 1500);
        assert_eq!(edge(true, 750), Some((750, 1000)));
        assert_eq!(edge(false, 850), Some((600, 850)));
        assert_eq!(edge(true, 0), Some((500, 1000)));
        assert_eq!(edge(false, 1400), Some((600, 1200)));
        for ms in [600, 901, 1100] {
            assert_eq!(edge(true, ms), None);
        }
        for ms in [1000, 699, 400] {
            assert_eq!(edge(false, ms), None);
        }
        assert_eq!(aligned_cue_edge(&cues, 2, true, 1201, 0), None);
        assert_eq!(
            aligned_cue_edge(&cues, 2, false, 1500, 1300),
            Some((1200, 1300))
        );
    }
    #[test]
    fn precise_loop_bounds_and_wrap() {
        let cues = [cue(10, 20), cue(30, 40), cue(50, 50)];
        assert_eq!(loop_cue_bounds(&cues, Some(0), 32), Some((10, 20)));
        assert_eq!(loop_cue_bounds(&cues, None, 30), Some((30, 40)));
        assert_eq!(loop_cue_bounds(&cues, None, 40), None);
        assert_eq!(loop_cue_bounds(&cues, Some(2), 32), None);
        assert_eq!(loop_wrap_target(19, (10, 20)), None);
        assert_eq!(loop_wrap_target(20, (10, 20)), Some(10));
        assert_eq!(loop_wrap_target(21, (10, 20)), Some(10));
        assert_eq!(loop_wrap_target(50, (50, 50)), None);
    }

    #[test]
    fn waveform_height_defaults_clamps_and_survives_reset() {
        let mut vp = TimelineViewport::default();
        assert_eq!(
            vp.resolved_waveform_height(760.0),
            WAVEFORM_HEIGHT_DEFAULT_PX
        );
        assert_eq!(
            vp.resolved_waveform_height(680.0),
            WAVEFORM_HEIGHT_COMPACT_PX
        );
        assert_eq!(
            TimelineViewport::max_waveform_height_px(760.0),
            WAVEFORM_HEIGHT_HARD_MAX_PX
        );
        assert_eq!(TimelineViewport::max_waveform_height_px(600.0), 148.0);
        assert_eq!(
            TimelineViewport::max_waveform_height_px(480.0),
            WAVEFORM_HEIGHT_MIN_PX
        );

        assert_eq!(
            TimelineViewport::wave_resize_target_px(74.0, -50.0, 760.0),
            124.0
        );
        assert_eq!(
            TimelineViewport::wave_resize_target_px(74.0, 120.0, 760.0),
            WAVEFORM_HEIGHT_MIN_PX
        );
        assert_eq!(
            TimelineViewport::wave_resize_target_px(74.0, -500.0, 600.0),
            148.0
        );

        vp.waveform_height_px = Some(132.0);
        vp.snap_enabled = false;
        vp.wave_resize_drag = Some(WaveResizeDragState {
            anchor_y: 500.0,
            anchor_height_px: 132.0,
        });
        vp.middle_drag = Some(MiddleDragState {
            anchor_x: 200.0,
            anchor_y: 600.0,
            anchor_start_ms: 1_000,
            anchor_len_ms: 10_000,
            anchor_fraction: 0.5,
            track_width: 800.0,
            axis: Some(MiddleDragAxis::Horizontal),
        });
        vp.reset();
        assert_eq!(vp.wave_resize_drag, None);
        assert_eq!(vp.middle_drag, None);
        assert_eq!(vp.waveform_height_px, Some(132.0));
        assert!(!vp.snap_enabled);
    }

    #[test]
    fn middle_drag_locks_axis_pans_and_zooms_without_drift() {
        let mut vp = TimelineViewport {
            view_start_ms: 20_000,
            view_len_ms: Some(20_000),
            ..Default::default()
        };
        let duration = 120_000;
        vp.middle_drag = Some(MiddleDragState {
            anchor_x: 500.0,
            anchor_y: 600.0,
            anchor_start_ms: 20_000,
            anchor_len_ms: 20_000,
            anchor_fraction: 0.5,
            track_width: 1_000.0,
            axis: None,
        });
        // 死区内不锁轴也不改变视口。
        assert_eq!(
            vp.apply_middle_drag(503.0, 602.0, 1_000.0, duration),
            (false, false)
        );
        assert_eq!(vp.middle_drag.unwrap().axis, None);
        assert_eq!(vp.view_start_ms, 20_000);
        assert_eq!(vp.view_len_ms, Some(20_000));

        // 水平拖拽（含纵向微抖）：锁到 Horizontal，向右拖 250px -> 视口提前 5000ms，长度不变。
        assert_eq!(
            vp.apply_middle_drag(750.0, 640.0, 1_000.0, duration),
            (true, true)
        );
        assert_eq!(
            vp.middle_drag.unwrap().axis,
            Some(MiddleDragAxis::Horizontal)
        );
        assert_eq!(vp.view_start_ms, 15_000);
        assert_eq!(vp.view_len_ms, Some(20_000));
        // 回到起点恢复精确原值。
        let _ = vp.apply_middle_drag(500.0, 720.0, 1_000.0, duration);
        assert_eq!(vp.view_start_ms, 20_000);
        assert_eq!(vp.view_len_ms, Some(20_000));

        // 纵向拖拽（含横向抖动）：锁到 Vertical，上拖放大、下拖缩小，锚点时刻固定且可逆。
        vp.middle_drag = Some(MiddleDragState {
            anchor_x: 500.0,
            anchor_y: 600.0,
            anchor_start_ms: 20_000,
            anchor_len_ms: 20_000,
            anchor_fraction: 0.4,
            track_width: 1_000.0,
            axis: None,
        });
        let anchor_ms = 20_000 + (0.4 * 20_000.0_f32).round() as u64;
        let (changed, panned) =
            vp.apply_middle_drag(540.0, 600.0 - MIDDLE_ZOOM_PX_PER_E, 1_000.0, duration);
        assert!(changed);
        assert!(!panned);
        assert_eq!(vp.middle_drag.unwrap().axis, Some(MiddleDragAxis::Vertical));
        let zoomed_in = vp.resolved_span(duration);
        assert!(zoomed_in.len < 10_000, "上拖应放大缩短视口：{zoomed_in:?}");
        assert!(
            (zoomed_in.fraction(anchor_ms) - 0.4).abs() <= 2.0 / zoomed_in.len as f32,
            "缩放锚点应钉在 0.4：{zoomed_in:?}"
        );
        let _ = vp.apply_middle_drag(420.0, 600.0 + MIDDLE_ZOOM_PX_PER_E, 1_000.0, duration);
        let zoomed_out = vp.resolved_span(duration);
        assert!(
            zoomed_out.len > 40_000,
            "下拖应缩小拉长视口：{zoomed_out:?}"
        );
        let _ = vp.apply_middle_drag(650.0, 600.0, 1_000.0, duration);
        assert_eq!(vp.view_len_ms, Some(20_000));
        assert_eq!(vp.view_start_ms, 20_000);
    }
}

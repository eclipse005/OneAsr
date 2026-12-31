//! 标尺、字幕块、音频波形与播放头共用同一段可平移/缩放的可见时间。
use super::btn;
use super::menu::ContextMenuExt as _;
use crate::app::subtitle_timeline::{
    CueDragKind, MiddleDragAxis, PanDragState, TimelineSpan, cue_drag_boundary_hint,
    visible_cue_indices,
};
use crate::app::subtitle_waveform::WaveSample;
use crate::app::{
    OneAsrApp,
    subtitle_style::{ScrubSession, ScrubSource, format_clock},
};
use crate::design::{
    ink,
    tokens::{fs, radius, space},
};
use crate::i18n::{L, t};
use gpui_kit::assets::IconName;
use gpui_kit::component::{Disableable, Icon, Selectable as _, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

/// 概览条恒占位：缩放只改变滑块宽度，绝不改变轨道总高度。
/// 14px 是这条概览的物理点按高度（滑块上下各留 2px，拇指 10px），
/// 不跟界面缩放走，才能和左侧 120px 栏的等高占位保持同一条边。
const PAN_BAR_HEIGHT: f32 = 14.;
/// 全览时滑块缩到最小可见宽度，避免深度放大后窄到看不见。
const MIN_THUMB_FRACTION: f32 = 0.06;

/// 时间轴拖拽跨帧保留的几何与「这一帧已经要过重绘」门闩。
/// 每帧新建 `Cell` 会在 prepaint 之前读到 1px 宽，快速移动把视口甩到两端。
#[derive(Clone, Default)]
struct TimelineInteractionState {
    pan_bounds: Rc<Cell<Bounds<Pixels>>>,
    track_bounds: Rc<Cell<Bounds<Pixels>>>,
    drag_repaint_pending: Rc<Cell<bool>>,
}

/// 已唱词跟块底至少要拉开的对比。正文小字用 3:1，再低就看不清。
const MIN_KARAOKE_CONTRAST: f32 = 3.0;

/// 标尺主刻度候选步长（毫秒），从细到粗。
const RULER_MAJOR_STEPS_MS: [u64; 13] = [
    100, 200, 500, 1_000, 2_000, 5_000, 10_000, 15_000, 30_000, 60_000, 120_000, 300_000, 600_000,
];
/// 主刻度最小像素间距：再密就只留次刻度。
const RULER_MIN_MAJOR_PX: f32 = 56.0;
/// 主刻度间细分 5 份画次刻度。
const RULER_MINOR_DIVISIONS: u64 = 5;
/// 标尺右侧剩余宽度不足一个标签宽时改为右对齐，避免最末整秒（如 0:12）被右缘裁掉。
const RULER_LABEL_END_PAD_PX: f32 = 38.0;
/// 标签相对刻度线的水平内缩：刻度画在标签下方（y 不重叠），只需 2px 呼吸位。
const RULER_LABEL_INSET_PX: f32 = 2.0;
/// 左侧固定轨道头栏宽（tools/字幕/音频标签那一列）。
const TRACK_HEADER_W: f32 = 120.0;

/// 胶囊文字分级：`<22px` 纯色条（不画字），`22..48px` 实测字素前缀（无省略号），`>=48px` 正常省略号文本。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PillTextTier {
    Bar,
    Glyphs,
    Full,
}

const PILL_GAP_PX: f32 = 2.0;
const PILL_BORDER_PX: f32 = 1.0;
const PILL_HANDLE_PX: f32 = 6.0;
const PILL_TEXT_MIN_PX: f32 = 22.0;
const PILL_TEXT_FULL_MIN_PX: f32 = 48.0;

fn pill_has_handles(left_frac: f32, right_frac: f32) -> bool {
    right_frac - left_frac >= 0.025
}

fn pill_text_side_inset_px(has_handles: bool) -> f32 {
    // 有手柄时让开 6px 手柄再留 1px 呼吸位；无手柄只留 1px 避开圆角。
    if has_handles {
        PILL_HANDLE_PX + 1.0
    } else {
        1.0
    }
}

/// 胶囊外层 slot 宽（含右侧 2px 间隔）换算成文字实际可用的绘制宽度。
pub(crate) fn pill_content_width_px(slot_w_px: f32, has_handles: bool) -> f32 {
    let slot = if slot_w_px.is_finite() && slot_w_px > 0.0 {
        slot_w_px
    } else {
        0.0
    };
    let pill_border_box = (slot - PILL_GAP_PX).max(0.0);
    let side_inset = pill_text_side_inset_px(has_handles);
    (pill_border_box - 2.0 * PILL_BORDER_PX - 2.0 * side_inset).max(0.0)
}

fn pill_text_tier(content_w_px: f32) -> PillTextTier {
    if !content_w_px.is_finite() || content_w_px < PILL_TEXT_MIN_PX {
        PillTextTier::Bar
    } else if content_w_px < PILL_TEXT_FULL_MIN_PX {
        PillTextTier::Glyphs
    } else {
        PillTextTier::Full
    }
}

/// 用字体排版的真实字宽 + GPUI 内建 UAX #29 分词截断（空后缀、不加省略号），只切在字素边界上。
pub(crate) fn pill_fitted_text(
    text: &str,
    budget_px: f32,
    font: Font,
    text_system: &std::sync::Arc<gpui_kit::TextSystem>,
) -> String {
    if text.is_empty() || budget_px <= 0.0 {
        return String::new();
    }
    // 若首字素本身放不下（或前缀全被 trim）返回空串，由纯色胶囊底色承载：
    // 不硬塞超宽字素、不切碎组合字符，也不画被截半的字。
    let mut wrapper = text_system.line_wrapper(font, px(fs::BODY));
    match wrapper.truncation_range(text, px(budget_px), "", TruncateFrom::End) {
        None => text.to_owned(),
        Some(removed) => text[..removed.start].to_owned(),
    }
}

/// 截短后已唱词高亮区间同步夹到可见前缀内，越界区间丢弃。
fn clamp_highlights(
    highlights: Vec<(Range<usize>, HighlightStyle)>,
    text: &str,
) -> Vec<(Range<usize>, HighlightStyle)> {
    highlights
        .into_iter()
        .filter_map(|(range, style)| {
            let start = range.start.min(text.len());
            let end = range.end.min(text.len());
            (start < end && text.is_char_boundary(start) && text.is_char_boundary(end))
                .then_some((start..end, style))
        })
        .collect()
}

fn cue_timecode_ms(ms: u64) -> String {
    let secs = ms / 1_000;
    format!("{:02}:{:02}.{:03}", secs / 60, secs % 60, ms % 1_000)
}

fn cue_pill_tooltip_text(start_ms: u64, end_ms: u64, body: &str) -> String {
    format!(
        "{} – {}\n{}",
        cue_timecode_ms(start_ms),
        cue_timecode_ms(end_ms),
        body
    )
}

fn ruler_label_aligns_right(fraction: f32, width_px: f32) -> bool {
    let width = if width_px.is_finite() && width_px > 0. {
        width_px
    } else {
        1.
    };
    width * (1.0 - fraction) < RULER_LABEL_END_PAD_PX
}

fn ruler_label_width_px(label: &str) -> f32 {
    // fs::META(12px) tabular 实测 "0:06.5" 字面宽 34px：数字约 6.5px、冒号/点约 3.5px。
    // 旧估算给 41px，把本放得下的 0:06.5 误判成与末端右对齐标签重叠。
    label
        .chars()
        .map(|ch| if ch.is_ascii_digit() { 6.5 } else { 3.5 })
        .sum::<f32>()
        + 2.0
}

/// 标尺可用像素宽：优先用已量到的轨道宽，首帧未量到时按「窗口宽 − 侧栏落定宽 − 轨道头栏宽」
/// 精确推算，不再用 `viewport - 200`（英文侧栏 196px 时差 116px，会算错主刻度步长与标签冲突）。
fn timeline_track_width(live_w: f32, viewport_w: f32, sidebar_w: f32) -> f32 {
    if live_w > 1. {
        live_w
    } else {
        (viewport_w - sidebar_w - TRACK_HEADER_W).max(120.0)
    }
}

/// 计算可见标尺标签并消除相邻重叠：末端右对齐标签会向左回收，窄窗下
/// 可能压到前一标签（如 0:28 与 0:30），此时优先保留末端标签、丢掉被压住的。
fn ruler_visible_labels(ticks: &[RulerTick], width_px: f32) -> Vec<(String, f32, bool)> {
    let width = if width_px.is_finite() && width_px > 0. {
        width_px
    } else {
        1.
    };
    let mut boxes: Vec<(String, f32, bool, f32, f32)> = Vec::new();
    for tick in ticks {
        let Some(label) = tick.label.as_ref() else {
            continue;
        };
        let right = ruler_label_aligns_right(tick.fraction, width);
        let tick_x = width * tick.fraction.clamp(0.0, 1.0);
        let (x0, x1) = ruler_label_box(label, tick_x, right);
        let overlaps =
            |last: &(String, f32, bool, f32, f32)| x0 < last.4 + 4.0 && x1 > last.3 - 4.0;
        if boxes.last().is_some_and(overlaps) {
            if right {
                while boxes.last().is_some_and(overlaps) {
                    boxes.pop();
                }
            } else {
                continue;
            }
        }
        boxes.push((label.clone(), tick.fraction, right, x0, x1));
    }
    boxes
        .into_iter()
        .map(|(label, fraction, right, _, _)| (label, fraction, right))
        .collect()
}

fn ruler_label_box(label: &str, tick_x: f32, right: bool) -> (f32, f32) {
    let w = ruler_label_width_px(label);
    if right {
        (
            tick_x - RULER_LABEL_INSET_PX - w,
            tick_x - RULER_LABEL_INSET_PX,
        )
    } else {
        (
            tick_x + RULER_LABEL_INSET_PX,
            tick_x + RULER_LABEL_INSET_PX + w,
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RulerTick {
    pub(crate) ms: u64,
    pub(crate) fraction: f32,
    pub(crate) major: bool,
    pub(crate) label: Option<String>,
}

pub(crate) fn ruler_major_step_ms(span_len: u64, width_px: f32) -> u64 {
    let width = if width_px.is_finite() && width_px > 0. {
        width_px
    } else {
        1.
    };
    let len = span_len.max(1) as f32;
    for step in RULER_MAJOR_STEPS_MS {
        if width * step as f32 / len >= RULER_MIN_MAJOR_PX {
            return step;
        }
    }
    *RULER_MAJOR_STEPS_MS.last().unwrap_or(&600_000)
}

pub(crate) fn format_ruler_label(ms: u64, step_ms: u64) -> String {
    if step_ms >= 1_000 {
        format_clock(ms)
    } else if step_ms == 500 {
        format!("{}.{}", format_clock(ms), (ms % 1_000) / 100)
    } else {
        format!("{}.{:02}", format_clock(ms), (ms % 1_000) / 10)
    }
}

/// 按视口时间与像素宽度生成标尺刻度：主刻度落在步长的整数倍上（不丢秒、
/// 不与真实时间错位），次刻度按 1/5 均分。
pub(crate) fn ruler_ticks(span: TimelineSpan, width_px: f32) -> Vec<RulerTick> {
    if span.len == 0 {
        return Vec::new();
    }
    let major_step = ruler_major_step_ms(span.len, width_px);
    let minor_step = (major_step / RULER_MINOR_DIVISIONS).max(1);
    let end = span.end();
    let Some(mut ms) = span.from.div_ceil(minor_step).checked_mul(minor_step) else {
        return Vec::new();
    };
    let mut ticks = Vec::new();
    while ms <= end {
        let major = ms % major_step == 0;
        ticks.push(RulerTick {
            ms,
            fraction: span.fraction(ms),
            major,
            label: major.then(|| format_ruler_label(ms, major_step)),
        });
        match ms.checked_add(minor_step) {
            Some(next) => ms = next,
            None => break,
        }
    }
    ticks
}

/// 时间轴上的已唱词颜色。优先用样式里的卡拉 OK 色（与浮层同一字段）；
/// 跟当前块底对比不够时，沿色相把亮度往反方向推，仍不够再退到块上的前景色。
fn timeline_block_highlights(
    enabled: bool,
    range: Option<Range<usize>>,
    sung: Hsla,
    background: Hsla,
    fallback: Hsla,
) -> Vec<(Range<usize>, HighlightStyle)> {
    if !enabled {
        return Vec::new();
    }
    range
        .map(|range| {
            vec![(
                range,
                HighlightStyle {
                    color: Some(karaoke_timeline_color(sung, background, fallback)),
                    ..Default::default()
                },
            )]
        })
        .unwrap_or_default()
}

fn karaoke_timeline_color(sung: Hsla, background: Hsla, fallback: Hsla) -> Hsla {
    if contrast_ratio(sung, background) >= MIN_KARAOKE_CONTRAST {
        return sung;
    }
    let nudged = nudge_for_background(sung, background);
    if contrast_ratio(nudged, background) >= MIN_KARAOKE_CONTRAST {
        return nudged;
    }
    if contrast_ratio(fallback, background) >= contrast_ratio(nudged, background) {
        fallback
    } else {
        nudged
    }
}

fn nudge_for_background(color: Hsla, background: Hsla) -> Hsla {
    let toward_dark = relative_luminance(background) > relative_luminance(color);
    let (mut lo, mut hi) = if toward_dark {
        (0.05, color.l.max(0.05))
    } else {
        (color.l.min(0.96), 0.96)
    };
    let mut best = color;
    for _ in 0..10 {
        let mid = (lo + hi) * 0.5;
        let candidate = Hsla {
            h: color.h,
            s: color.s,
            l: mid,
            a: color.a,
        };
        let passes = contrast_ratio(candidate, background) >= MIN_KARAOKE_CONTRAST;
        if toward_dark {
            if passes {
                best = candidate;
                lo = mid;
            } else {
                hi = mid;
            }
        } else if passes {
            best = candidate;
            hi = mid;
        } else {
            lo = mid;
        }
    }
    best
}

fn relative_luminance(color: Hsla) -> f32 {
    let rgba: Rgba = color.into();
    fn channel(v: f32) -> f32 {
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel(rgba.r) + 0.7152 * channel(rgba.g) + 0.0722 * channel(rgba.b)
}

fn contrast_ratio(a: Hsla, b: Hsla) -> f32 {
    let (la, lb) = (relative_luminance(a), relative_luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// 单列波形的两层半高：外层 Peak 包络、内层 RMS 能量核。
fn wave_bar_half_heights(sample: WaveSample, half_h: f32) -> (f32, Option<f32>) {
    let peak = sample.peak.clamp(0.0, 1.0);
    let rms = sample.rms.clamp(0.0, 1.0);
    let peak_amp = (peak.sqrt() * half_h).max(0.65);
    let rms_amp = if rms > 0.0 {
        Some((rms.sqrt() * half_h).max(0.65).min(peak_amp))
    } else {
        None
    };
    (peak_amp, rms_amp)
}

/// 概览条滑块的归一化位置与宽度 `(left, width)`，均在 `[0, 1]` 内。
/// 极长媒体深度放大时滑块保底 `MIN_THUMB_FRACTION`，且在右端保持恒宽不压扁。
fn pan_thumb_layout(duration: u64, span: TimelineSpan) -> Option<(f32, f32)> {
    if duration == 0 {
        return None;
    }
    let total = duration as f64;
    let width = ((span.len as f64 / total) as f32).clamp(MIN_THUMB_FRACTION, 1.);
    let max_start = duration.saturating_sub(span.len);
    let left = if max_start == 0 {
        0.
    } else {
        ((span.from as f64 / max_start as f64) * (1. - width as f64)) as f32
    };
    Some((left.clamp(0., 1. - width), width))
}

/// 概览条水平拖拽位移 `dx_px` 对应的视口新起点：以按下瞬间记录的
/// `drag_start_view_ms` 为基准算绝对落点，多次 `mouse_move` 不会累加漂移。
fn pan_drag_target_ms(
    drag_start_view_ms: u64,
    dx_px: f32,
    bar_width: f32,
    duration: u64,
    span_len: u64,
) -> u64 {
    let max_start = duration.saturating_sub(span_len);
    if duration == 0 || max_start == 0 {
        return 0;
    }
    let thumb_width = ((span_len as f64 / duration as f64) as f32).clamp(MIN_THUMB_FRACTION, 1.);
    let travel_px = (bar_width * (1. - thumb_width)).max(1.);
    let delta_ms = (dx_px as f64 / travel_px as f64 * max_start as f64).round() as i64;
    if delta_ms >= 0 {
        drag_start_view_ms
            .saturating_add(delta_ms as u64)
            .min(max_start)
    } else {
        drag_start_view_ms.saturating_sub(delta_ms.unsigned_abs())
    }
}

/// 点击概览条空白轨道时，把滑块中心对准点击比例 `fraction` 对应的视口起点。
fn pan_click_start_ms(fraction: f32, duration: u64, span_len: u64) -> u64 {
    let max_start = duration.saturating_sub(span_len);
    if duration == 0 || max_start == 0 {
        return 0;
    }
    let thumb_width = ((span_len as f64 / duration as f64) as f32).clamp(MIN_THUMB_FRACTION, 1.);
    let usable = (1. - thumb_width).max(f32::EPSILON);
    let desired_left = (fraction.clamp(0., 1.) - thumb_width * 0.5).clamp(0., usable);
    ((desired_left as f64 / usable as f64) * max_start as f64).round() as u64
}

/// 概览条：整段媒体做底，当前视口做滑块。点击/拖动都只改视口，
/// 按下在此截断，移动与松开交给窗口级捕获，避免指针离开 14px 细条就停住。
fn build_pan_bar(
    ink: crate::design::Ink,
    duration: u64,
    span: TimelineSpan,
    dragging: bool,
    pan_bounds: Rc<Cell<Bounds<Pixels>>>,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let measured = pan_bounds.clone();
    let pannable = duration > 0 && span.len < duration;
    let bar = div()
        .id("se-timeline-pan")
        .test_support()
        .relative()
        .w_full()
        .h(px(PAN_BAR_HEIGHT))
        .bg(ink.raised)
        .border_t_1()
        .border_color(ink.border)
        .when(dragging, |el| el.cursor_grabbing())
        .when(!dragging && pannable, |el| el.cursor_grab())
        .child(
            canvas(
                move |bounds, _, _| {
                    measured.set(bounds);
                },
                |_, _, _, _| {},
            )
            .size_full(),
        );
    let bar = if let Some((left, width)) = pan_thumb_layout(duration, span) {
        let thumb_bg = if dragging {
            ink.accent
        } else if pannable {
            ink.accent.alpha(0.72)
        } else {
            ink.control.alpha(0.55)
        };
        bar.child(
            div()
                .id("se-timeline-pan-thumb")
                .test_support()
                .absolute()
                .top(px(2.))
                .bottom(px(2.))
                .left(relative(left))
                .w(relative(width.max(0.001)))
                .rounded(px(radius::PILL))
                .bg(thumb_bg)
                .when(pannable && !dragging, |el| el.hover(|s| s.bg(ink.accent))),
        )
    } else {
        bar
    };
    let down_bounds = pan_bounds;
    bar.on_mouse_down(
        MouseButton::Left,
        cx.listener(move |this, e: &MouseDownEvent, window, cx| {
            if !this.commit_and_focus_subtitles(window, cx) {
                cx.stop_propagation();
                return;
            }
            cx.stop_propagation();
            if !pannable {
                return;
            }
            if this.subtitle_style.playing {
                this.subtitle_style.timeline.follow_playhead = false;
            }
            let bounds = down_bounds.get();
            let origin = f32::from(bounds.origin.x);
            let bar_width = f32::from(bounds.size.width).max(1.);
            let fraction = ((f32::from(e.position.x) - origin) / bar_width).clamp(0., 1.);
            let current = this.subtitle_style.timeline.resolved_span(duration);
            let hit_thumb = pan_thumb_layout(duration, current)
                .is_some_and(|(left, thumb_w)| fraction >= left && fraction <= left + thumb_w);
            let anchor_start = if hit_thumb {
                current.from
            } else {
                let target = pan_click_start_ms(fraction, duration, current.len);
                let _ = this.timeline_pan_to_start_ms(target);
                this.subtitle_style.timeline.resolved_span(duration).from
            };
            this.subtitle_style.timeline.pan_drag = Some(PanDragState {
                anchor_x: f32::from(e.position.x),
                anchor_start_ms: anchor_start,
                bar_width,
            });
            cx.notify();
        }),
    )
    .aria_label(t(L::SE_TIMELINE_PAN))
    .into_any_element()
}

/// 窗口级捕获必须在 paint 里登记：监听只活到下一帧，且 MouseDown 后
/// 紧接着的 MouseMove 不会再等一次绘制。没在拖的时候不截断事件。
fn register_timeline_pointer_capture(
    window: &mut Window,
    view: Entity<OneAsrApp>,
    interaction: TimelineInteractionState,
) {
    window.on_mouse_event({
        let view = view.clone();
        let interaction = interaction.clone();
        move |event: &MouseMoveEvent, phase, window, cx| {
            if !phase.capture() {
                return;
            }
            view.update(cx, |this, cx| {
                on_timeline_drag_move(this, event, window, cx, &interaction);
            });
        }
    });
    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
        if !phase.capture() {
            return;
        }
        if event.button == MouseButton::Middle {
            view.update(cx, |this, cx| {
                if this.subtitle_style.timeline.middle_drag.is_some() {
                    interaction.drag_repaint_pending.set(false);
                    this.finish_middle_drag(cx);
                    cx.stop_propagation();
                }
            });
            return;
        }
        if event.button != MouseButton::Left {
            return;
        }
        view.update(cx, |this, cx| {
            on_timeline_drag_up(this, event, window, cx, &interaction);
        });
    });
}

fn live_bar_width(bounds: Bounds<Pixels>, fallback: f32) -> f32 {
    let live = f32::from(bounds.size.width);
    if live > 0. { live } else { fallback }
}

fn request_drag_repaint(pending: &Cell<bool>, changed: bool, cx: &mut Context<OneAsrApp>) {
    if changed && !pending.replace(true) {
        cx.notify();
    }
}

fn on_timeline_drag_move(
    this: &mut OneAsrApp,
    event: &MouseMoveEvent,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
    interaction: &TimelineInteractionState,
) {
    if this.subtitle_style.timeline.middle_drag.is_some() {
        on_middle_drag_move(this, event, cx, interaction);
        return;
    }
    if this.subtitle_style.timeline.wave_resize_drag.is_some() {
        on_wave_resize_move(this, event, window, cx, interaction);
        return;
    }
    if this.subtitle_style.timeline.pan_drag.is_some() {
        on_pan_drag_move(this, event, cx, interaction);
        return;
    }
    if this.subtitle_style.timeline.cue_drag.is_some() {
        on_cue_drag_move(this, event, cx, interaction);
        return;
    }
    if this.subtitle_style.is_timeline_scrubbing() {
        on_scrub_drag_move(this, event, window, cx, interaction);
    }
}

fn on_middle_drag_move(
    this: &mut OneAsrApp,
    event: &MouseMoveEvent,
    cx: &mut Context<OneAsrApp>,
    interaction: &TimelineInteractionState,
) {
    if event.pressed_button != Some(MouseButton::Middle) {
        interaction.drag_repaint_pending.set(false);
        this.finish_middle_drag(cx);
        cx.stop_propagation();
        return;
    }
    cx.stop_propagation();
    let width = f32::from(interaction.track_bounds.get().size.width);
    let changed = this.update_middle_drag(
        f32::from(event.position.x),
        f32::from(event.position.y),
        width,
    );
    request_drag_repaint(&interaction.drag_repaint_pending, changed, cx);
}

fn on_wave_resize_move(
    this: &mut OneAsrApp,
    event: &MouseMoveEvent,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
    interaction: &TimelineInteractionState,
) {
    if event.pressed_button != Some(MouseButton::Left) {
        interaction.drag_repaint_pending.set(false);
        this.finish_wave_resize(cx);
        cx.stop_propagation();
        return;
    }
    cx.stop_propagation();
    let viewport_h = f32::from(window.viewport_size().height);
    let changed = this.update_wave_resize(f32::from(event.position.y), viewport_h);
    request_drag_repaint(&interaction.drag_repaint_pending, changed, cx);
}

fn on_pan_drag_move(
    this: &mut OneAsrApp,
    event: &MouseMoveEvent,
    cx: &mut Context<OneAsrApp>,
    interaction: &TimelineInteractionState,
) {
    let Some(drag) = this.subtitle_style.timeline.pan_drag else {
        return;
    };
    if event.pressed_button != Some(MouseButton::Left) {
        this.subtitle_style.timeline.pan_drag = None;
        interaction.drag_repaint_pending.set(false);
        cx.notify();
        cx.stop_propagation();
        return;
    }
    cx.stop_propagation();
    let bar_width = live_bar_width(interaction.pan_bounds.get(), drag.bar_width);
    let duration = this.transport_duration();
    let span_len = this.subtitle_style.timeline.resolved_span(duration).len;
    let target = pan_drag_target_ms(
        drag.anchor_start_ms,
        f32::from(event.position.x) - drag.anchor_x,
        bar_width,
        duration,
        span_len,
    );
    let changed = this.timeline_pan_to_start_ms(target);
    request_drag_repaint(&interaction.drag_repaint_pending, changed, cx);
}

fn on_cue_drag_move(
    this: &mut OneAsrApp,
    event: &MouseMoveEvent,
    cx: &mut Context<OneAsrApp>,
    interaction: &TimelineInteractionState,
) {
    if event.pressed_button != Some(MouseButton::Left) {
        interaction.drag_repaint_pending.set(false);
        this.cancel_cue_drag(cx);
        cx.stop_propagation();
        return;
    }
    cx.stop_propagation();
    let width = f32::from(interaction.track_bounds.get().size.width);
    let changed = this.update_cue_drag(f32::from(event.position.x), width, event.modifiers.alt);
    request_drag_repaint(&interaction.drag_repaint_pending, changed, cx);
}

fn on_scrub_drag_move(
    this: &mut OneAsrApp,
    event: &MouseMoveEvent,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
    interaction: &TimelineInteractionState,
) {
    if event.pressed_button != Some(MouseButton::Left) {
        interaction.drag_repaint_pending.set(false);
        this.finish_scrub(window, cx);
        cx.stop_propagation();
        return;
    }
    cx.stop_propagation();
    let bounds = interaction.track_bounds.get();
    let origin = f32::from(bounds.origin.x);
    let width = f32::from(bounds.size.width).max(1.);
    let duration = this.transport_duration();
    let span = this.subtitle_style.timeline.resolved_span(duration);
    let next = span.time((f32::from(event.position.x) - origin) / width);
    let changed = this.subtitle_style.position_ms != next;
    this.subtitle_style.suppress_karaoke = false;
    this.subtitle_style.position_ms = next;
    this.schedule_frame(cx);
    request_drag_repaint(&interaction.drag_repaint_pending, changed, cx);
}

fn on_timeline_drag_up(
    this: &mut OneAsrApp,
    event: &MouseUpEvent,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
    interaction: &TimelineInteractionState,
) {
    if this.subtitle_style.timeline.wave_resize_drag.is_some() {
        interaction.drag_repaint_pending.set(false);
        this.finish_wave_resize(cx);
        cx.stop_propagation();
        return;
    }
    if let Some(drag) = this.subtitle_style.timeline.pan_drag.take() {
        let bar_width = live_bar_width(interaction.pan_bounds.get(), drag.bar_width);
        let duration = this.transport_duration();
        let span_len = this.subtitle_style.timeline.resolved_span(duration).len;
        let target = pan_drag_target_ms(
            drag.anchor_start_ms,
            f32::from(event.position.x) - drag.anchor_x,
            bar_width,
            duration,
            span_len,
        );
        let _ = this.timeline_pan_to_start_ms(target);
        interaction.drag_repaint_pending.set(false);
        cx.notify();
        cx.stop_propagation();
        return;
    }
    if this.subtitle_style.timeline.cue_drag.is_some() {
        interaction.drag_repaint_pending.set(false);
        this.finish_cue_drag(window, cx);
        cx.stop_propagation();
        return;
    }
    if this.subtitle_style.is_timeline_scrubbing() {
        interaction.drag_repaint_pending.set(false);
        this.finish_scrub(window, cx);
        cx.stop_propagation();
    }
}

fn build_wave_resize_handle(
    ink: crate::design::Ink,
    height_px: f32,
    dragging: bool,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let tip = t(L::SE_WAVE_RESIZE);
    div()
        .id("se-wave-resize-handle")
        .test_support()
        .absolute()
        .top(px(-4.))
        .left_0()
        .right_0()
        .h(px(8.))
        .flex()
        .items_center()
        .justify_center()
        .cursor(CursorStyle::ResizeUpDown)
        .aria_label(tip)
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(tip).build(window, cx)
        })
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(3.))
                .h(px(2.))
                .bg(if dragging {
                    ink.accent
                } else {
                    ink.accent.alpha(0.0)
                }),
        )
        .child(div().w(px(32.)).h(px(2.)).rounded_full().bg(if dragging {
            ink.accent
        } else {
            ink.faint.alpha(0.45)
        }))
        .hover(|el| el.bg(ink.accent.alpha(0.14)))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                if e.click_count >= 2 {
                    this.reset_waveform_height(cx);
                    return;
                }
                this.begin_wave_resize(f32::from(e.position.y), height_px, cx);
            }),
        )
        .into_any_element()
}

pub(super) fn tracks(
    app: &OneAsrApp,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let interaction = window
        .use_keyed_state("se-timeline-interaction", cx, |_, _| {
            TimelineInteractionState::default()
        })
        .read(cx)
        .clone();
    // 这一帧开始画了：上一帧合并掉的重绘名额放开，下一次指针事件才能再要一帧。
    interaction.drag_repaint_pending.set(false);
    let ink = ink(cx);
    let state = app.style_state();
    let now = state.position_ms;
    let duration = app.transport_duration();
    // 视口由 TimelineViewport 独占：scrub 时 seek/播放时钟都不改 view_start_ms，
    // 所以这里只需读当前视口，不用在拖动中重算中心。
    let span = state.timeline.resolved_span(duration);
    let viewport_h = f32::from(window.viewport_size().height);
    let h = state.timeline.resolved_waveform_height(viewport_h);
    let waveform = state.audio.waveform();
    let empty = waveform.is_empty();
    let peak_color = ink.accent.alpha(0.32);
    let peak_played = ink.accent.alpha(0.50);
    let rms_color = ink.accent.alpha(0.72);
    let rms_played = ink.accent;
    let track_bounds = interaction.track_bounds.clone();
    let view = cx.entity();
    let capture = interaction.clone();
    let wave = canvas(
        move |bounds, _, _| {
            track_bounds.set(bounds);
        },
        move |bounds, _, window, _| {
            // 每帧都登记，拖拽还没开始时也在：否则按下后的第一下移动赶在重绘之前就丢了。
            register_timeline_pointer_capture(window, view, capture);
            if waveform.is_empty() {
                return;
            }
            let w = f32::from(bounds.size.width).max(1.);
            let mid = bounds.origin.y + bounds.size.height * 0.5;
            let half_h = (h - 8.) * 0.5;
            let ms_per_col = (span.len as f64) * 2.0 / w as f64;
            let level = waveform.select_level(ms_per_col);
            for i in (0..w as usize).step_by(2) {
                let f = i as f32 / w;
                let t0 = span.time(f);
                let t1 = span.time((i + 2) as f32 / w);
                let Some(sample) = level.sample(t0, t1) else {
                    continue;
                };
                let (peak_amp, rms_amp) = wave_bar_half_heights(sample, half_h);
                let x = bounds.origin.x + px(i as f32);
                let played = t0 < now;
                // 外层 Peak 半透明包络，内层 RMS 实心能量核；两层共用同一轴与列宽。
                window.paint_quad(fill(
                    Bounds::new(
                        point(x, mid - px(peak_amp)),
                        size(px(1.5), px(peak_amp) * 2.),
                    ),
                    if played { peak_played } else { peak_color },
                ));
                if let Some(rms_amp) = rms_amp {
                    window.paint_quad(fill(
                        Bounds::new(point(x, mid - px(rms_amp)), size(px(1.5), px(rms_amp) * 2.)),
                        if played { rms_played } else { rms_color },
                    ));
                }
            }
        },
    )
    .size_full();
    let mut ruler = div()
        .relative()
        .w_full()
        .h(px(26.))
        .border_b_1()
        .border_color(ink.border);
    if let Some((ls, le)) = app.active_loop_bounds()
        && ls < span.end()
        && le > span.from
    {
        ruler = ruler.child(
            div()
                .id("se-loop-region")
                .test_support()
                .absolute()
                .top_0()
                .bottom_0()
                .left(relative(span.fraction(ls)))
                .w(relative(span.fraction(le) - span.fraction(ls)))
                .bg(ink.accent.alpha(0.14))
                .border_t_2()
                .border_color(ink.accent),
        );
    }
    let viewport_w = f32::from(window.viewport_size().width);
    let track_w = timeline_track_width(
        f32::from(interaction.track_bounds.get().size.width),
        viewport_w,
        super::chrome::settled_sidebar_width(
            viewport_w,
            app.sidebar_collapsed,
            oneasr_core::i18n::ui_lang(),
        ),
    );
    let ticks = ruler_ticks(span, track_w);
    for tick in &ticks {
        let at_end = tick.fraction >= 0.999;
        ruler = ruler.child(
            div()
                .absolute()
                .when_else(
                    at_end,
                    |el| el.right_0(),
                    |el| el.left(relative(tick.fraction)),
                )
                .bottom_0()
                .w(px(1.))
                .h(px(if tick.major { 9. } else { 4. }))
                .bg(ink.faint.alpha(0.6)),
        );
    }
    for (label, fraction, label_right) in ruler_visible_labels(&ticks, track_w) {
        ruler = ruler.child(
            div()
                .absolute()
                .when_else(
                    label_right,
                    |el| {
                        el.right(relative(1.0 - fraction))
                            .pr(px(RULER_LABEL_INSET_PX))
                    },
                    |el| el.left(relative(fraction)).pl(px(RULER_LABEL_INSET_PX)),
                )
                .top(px(1.))
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .font_features(crate::design::tabular())
                .child(label),
        );
    }
    let font = window.text_style().font();
    let text_system = cx.text_system().clone();
    let mut blocks = div().relative().h(px(38.)).w_full().overflow_hidden();
    if let Some(doc) = app.subtitle_state() {
        let style = app.effective_style();
        let karaoke_enabled = style.karaoke_enabled;
        let sung = crate::app::subtitle_style::hsla_of(style.karaoke_color);
        let cues = doc.doc.cues();
        let drag_group = &app.style_state().drag_group;
        let shift_preview = |ms: u64, delta: i64| -> u64 {
            if delta >= 0 {
                ms.saturating_add(delta as u64)
            } else {
                ms.saturating_sub(delta.unsigned_abs())
            }
        };
        let preview_times = |ix: usize, cue: &oneasr_core::Cue| -> (u64, u64) {
            if let Some(drag) = state.timeline.cue_drag {
                if drag.ix == ix {
                    return (drag.preview_start_ms, drag.preview_end_ms);
                }
                if drag_group.contains(&ix) {
                    return (
                        shift_preview(cue.start_ms, drag.group_delta_ms),
                        shift_preview(cue.end_ms, drag.group_delta_ms),
                    );
                }
            }
            (cue.start_ms, cue.end_ms)
        };
        let mut indices: Vec<usize> = visible_cue_indices(cues, span, doc.cues_monotonic())
            .into_iter()
            .collect();
        // 被拖的块即使预览区间已不在原可见集合里（或乱序），也要保持渲染。
        if let Some(drag) = state.timeline.cue_drag {
            for ix in std::iter::once(drag.ix).chain(drag_group.iter().copied()) {
                if ix < cues.len() && !indices.contains(&ix) {
                    let (ps, pe) = preview_times(ix, &cues[ix]);
                    if pe > span.from && ps < span.end() {
                        indices.push(ix);
                    }
                }
            }
        }
        indices.sort_unstable();
        for ix in indices {
            let cue = &cues[ix];
            let drag = state.timeline.cue_drag.filter(|drag| drag.ix == ix);
            let is_dragging =
                drag.is_some() || (state.timeline.cue_drag.is_some() && drag_group.contains(&ix));
            // 拖拽期间一律按预览时间画；预览态不碰文档。
            let (cue_start, cue_end) = preview_times(ix, cue);
            let left = span.fraction(cue_start);
            let edge_inset = (2.0 / track_w.max(1.0)).min(0.05);
            let right = span.fraction(cue_end).min(1.0 - edge_inset);
            if right <= left {
                continue;
            }
            let active = cue_start <= now && now < cue_end;
            let selected = doc.is_selected(ix);
            let primary = doc.selected == Some(ix);
            // 卡拉OK块与列表同节奏：已唱与当前词同色、只文字变色（不加粗、
            // 词不设背景）；普通块无逐字（空表）。选中统一浅青底，焦点条目描边，
            // 播放中另用实色强调并保留小标记，不改块尺寸。
            let block_bg = if active {
                ink.accent
            } else if selected {
                ink.accent_soft
            } else {
                ink.raised
            };
            let block_fg = if active {
                ink.on_accent
            } else if selected {
                ink.accent_fg
            } else {
                ink.fg
            };
            let block_highlights = timeline_block_highlights(
                karaoke_enabled,
                app.karaoke_highlight_range(cue, now),
                sung,
                block_bg,
                block_fg,
            );
            let full_text = cue.text.replace('\n', " ");
            // 实际内容宽：扣掉块间 2px 间隔、两侧 1px 边框与可见手柄，再扣文字区左右留白。
            let slot_w_px = (right - left) * track_w;
            let has_handles = pill_has_handles(left, right);
            let side_inset = pill_text_side_inset_px(has_handles);
            let content_w_px = pill_content_width_px(slot_w_px, has_handles);
            let tier = pill_text_tier(content_w_px);
            let tip_text = cue_pill_tooltip_text(cue_start, cue_end, &cue.text);
            // layout 只取实际挂进树的 label；纯色条不画文字，也不构造会被误读的未排版 layout。
            let text_id = ElementId::Name(format!("se-block-text-{ix}").into());
            let fitted_text = match tier {
                PillTextTier::Glyphs => {
                    pill_fitted_text(&full_text, content_w_px, font.clone(), &text_system)
                }
                _ => String::new(),
            };
            let (text_child, edit_layout): (Option<AnyElement>, Option<TextLayout>) = match tier {
                PillTextTier::Bar => (None, None),
                PillTextTier::Glyphs if !fitted_text.is_empty() => {
                    let fitted = fitted_text;
                    let highlights = clamp_highlights(block_highlights, &fitted);
                    let label = StyledText::new(fitted.clone()).with_highlights(highlights);
                    let layout = label.layout().clone();
                    (
                        Some(
                            div()
                                .id(text_id)
                                .test_support()
                                .aria_label(fitted)
                                .absolute()
                                .left(px(side_inset))
                                .right(px(side_inset))
                                .top_0()
                                .bottom_0()
                                .justify_center()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .child(label)
                                .into_any_element(),
                        ),
                        Some(layout),
                    )
                }
                PillTextTier::Glyphs => (None, None),
                PillTextTier::Full => {
                    let label =
                        StyledText::new(full_text.clone()).with_highlights(block_highlights);
                    let layout = label.layout().clone();
                    (
                        Some(
                            div()
                                .id(text_id)
                                .test_support()
                                .aria_label(full_text.clone())
                                .size_full()
                                .px(px(space::S2))
                                .justify_center()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(label)
                                .into_any_element(),
                        ),
                        Some(layout),
                    )
                }
            };
            let mut pill = div()
                .id(ElementId::Name(format!("se-block-{ix}").into()))
                .test_support()
                .relative()
                .when_else(
                    is_dragging,
                    |el| el.cursor_grabbing(),
                    |el| el.cursor_grab(),
                )
                .size_full()
                .rounded(px(radius::CONTROL))
                .bg(block_bg)
                .border_1()
                .border_color(if primary && !active {
                    ink.accent
                } else if selected {
                    ink.accent.alpha(0.35)
                } else {
                    ink.border
                })
                .hover(|el| el.border_color(ink.accent))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_color(block_fg)
                .text_size(px(fs::BODY))
                .line_height(px(30.))
                .children(text_child)
                .when(state.timeline.cue_drag.is_none(), |el| {
                    let tip = tip_text.clone();
                    el.tooltip(move |window, cx| {
                        let tip_for_view = tip.clone();
                        gpui_kit::component::tooltip::Tooltip::element(move |_, _| {
                            let text = tip_for_view.clone();
                            div()
                                .id("se-pill-tooltip")
                                .test_support()
                                .aria_label(text.clone())
                                .child(text)
                                .into_any_element()
                        })
                        .build(window, cx)
                    })
                })
                .when(active, |el| {
                    el.child(
                        div()
                            .absolute()
                            .left(px(3.))
                            .top(px(3.))
                            .w(px(4.))
                            .h(px(4.))
                            .rounded_full()
                            .bg(ink.on_accent),
                    )
                });
            // 修边手柄放在圆角块内部（紧贴内容边缘并随圆角裁切，不伸进块间 2px 缝隙），
            // 只在块足够宽（占视口 2.5% 以上）时出现；悬停仅改透明度，不改边框/尺寸。
            if has_handles {
                for (kind, id, side) in [
                    (
                        CueDragKind::TrimStart,
                        ElementId::Name(format!("se-block-{ix}-trim-start").into()),
                        true,
                    ),
                    (
                        CueDragKind::TrimEnd,
                        ElementId::Name(format!("se-block-{ix}-trim-end").into()),
                        false,
                    ),
                ] {
                    let grip = div()
                        .id(id)
                        .test_support()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .when(side, |el| el.left_0())
                        .when(!side, |el| el.right_0())
                        .w(px(6.))
                        .cursor_ew_resize()
                        .hover(|el| el.bg(ink.accent.alpha(0.35)))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                                if !this.commit_and_focus_subtitles(window, cx) {
                                    cx.stop_propagation();
                                    return;
                                }
                                cx.stop_propagation();
                                this.begin_cue_drag(ix, kind, f32::from(e.position.x), cx);
                            }),
                        );
                    pill = pill.child(grip);
                }
            }
            // 手柄的 stop_propagation 保证按下左右边缘不会冒泡到块体平移。
            let app_entity = cx.entity();
            pill = pill
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                        if !this.commit_and_focus_subtitles(window, cx) {
                            cx.stop_propagation();
                            return;
                        }
                        cx.stop_propagation();
                        let shift = e.modifiers.shift;
                        let ctrl = e.modifiers.control || e.modifiers.platform;
                        if shift || ctrl {
                            this.click_subtitle_cue(ix, shift, ctrl, cx);
                            return;
                        }
                        if e.click_count >= 2 {
                            this.cancel_cue_drag(cx);
                            this.select_subtitle_cue(ix, cx);
                            this.subtitle_scroll
                                .scroll_to_item(ix, ScrollStrategy::Center);
                            this.seek_to_cue_selection(cue_start as i64, window, cx);
                            super::subtitle_edit::edit_at_pointer(
                                this,
                                ix,
                                edit_layout.as_ref(),
                                e.position,
                                window,
                                cx,
                            );
                            return;
                        }
                        this.begin_cue_drag(ix, CueDragKind::Move, f32::from(e.position.x), cx);
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.prepare_subtitle_context_selection(ix, cx);
                    }),
                )
                .context_menu(move |menu, _, cx| {
                    super::subtitle_edit::cue_context_menu(app_entity.clone(), ix, menu, cx)
                });
            let block = div()
                .absolute()
                .left(relative(left))
                .w(relative(right - left))
                .top(px(3.))
                .h(px(32.))
                .pr(px(2.))
                .child(pill);
            blocks = blocks.child(block);
        }
    }
    let waveform = div()
        .relative()
        .w_full()
        .h(px(h))
        .border_t_1()
        .border_color(ink.border)
        .child(
            div()
                .absolute()
                .top(relative(0.5))
                .w_full()
                .h(px(1.))
                .bg(ink.border),
        )
        .child(wave)
        .when(empty && state.video.is_some(), |el| {
            el.child(
                div()
                    .id("se-wave-empty")
                    .test_support()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .bg(ink.surface)
                            .px(px(space::S2))
                            .text_color(ink.muted)
                            .text_size(px(fs::META))
                            .child(if state.audio.loading() && !state.audio.failed() {
                                t(L::SE_WAVE_LOADING)
                            } else {
                                t(L::SE_WAVE_MISSING)
                            }),
                    ),
            )
        });
    let scroll_bounds = interaction.track_bounds.clone();
    let scrub_bounds = interaction.track_bounds.clone();
    let middle_bounds = interaction.track_bounds.clone();
    let middle_cursor = state.timeline.middle_drag.map(|drag| match drag.axis {
        Some(MiddleDragAxis::Horizontal) => CursorStyle::ResizeLeftRight,
        Some(MiddleDragAxis::Vertical) => CursorStyle::ResizeUpDown,
        None => CursorStyle::ClosedHand,
    });
    let drag_feedback: Option<AnyElement> =
        state
            .timeline
            .cue_drag
            .filter(|drag| drag.moved)
            .map(|drag| {
                let live_w = f32::from(interaction.track_bounds.get().size.width);
                let width = if live_w > 1. { live_w } else { track_w };
                let dx_px = f32::from(window.mouse_position().x) - drag.anchor_x;
                let delta_ms =
                    (dx_px as f64 / width.max(1.0) as f64 * span.len as f64).round() as i64;
                let cues = app.subtitle_state().map(|s| s.doc.cues()).unwrap_or(&[]);
                let hint = cue_drag_boundary_hint(
                    cues,
                    &drag,
                    &app.style_state().drag_group,
                    duration,
                    delta_ms,
                )
                .and_then(|h| crate::i18n::cue_drag_boundary_text(h, app.ui_lang()));
                let label = match hint {
                    Some(h) => format!(
                        "{} – {}  ·  {}",
                        cue_timecode_ms(drag.preview_start_ms),
                        cue_timecode_ms(drag.preview_end_ms),
                        h
                    ),
                    None => format!(
                        "{} – {}",
                        cue_timecode_ms(drag.preview_start_ms),
                        cue_timecode_ms(drag.preview_end_ms)
                    ),
                };
                div()
                    .id("se-drag-feedback")
                    .test_support()
                    .absolute()
                    .bottom(px(PAN_BAR_HEIGHT + 6.))
                    .left(px(space::S3))
                    .max_w(relative(0.9))
                    .px(px(space::S2))
                    .py(px(2.))
                    .rounded(px(radius::CONTROL))
                    .bg(ink.surface)
                    .border_1()
                    .border_color(ink.accent.alpha(0.5))
                    .text_size(px(fs::META))
                    .text_color(ink.fg)
                    .font_features(crate::design::tabular())
                    .aria_label(label.clone())
                    .child(label)
                    .into_any_element()
            });
    let track = div()
        .id("se-timeline")
        .test_support()
        .relative()
        .overflow_hidden()
        .flex_1()
        .min_w_0()
        .when_some(middle_cursor, |el, cursor| el.cursor(cursor))
        .child(ruler)
        .child(blocks)
        .child(waveform)
        .children(drag_feedback)
        .child(build_pan_bar(
            ink,
            duration,
            span,
            state.timeline.pan_drag.is_some(),
            interaction.pan_bounds.clone(),
            cx,
        ))
        .when(span.contains(now), |el| {
            el.child(
                div()
                    .id("se-playhead")
                    .test_support()
                    .absolute()
                    // 播放头从标尺底缘刻度区向下贯通字幕块与波形，完全避开顶部时间戳文字。
                    .top(px(18.))
                    .bottom(px(PAN_BAR_HEIGHT))
                    .left(relative(span.fraction(now)))
                    .w(px(2.))
                    .bg(ink.warn)
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left(px(-4.))
                            .w(px(10.))
                            .h(px(8.))
                            .rounded(px(2.))
                            .bg(ink.warn),
                    ),
            )
        })
        .on_scroll(cx.listener(move |this, e: &ScrollEvent, _, cx| {
            if duration == 0 {
                return;
            }
            let delta = e.delta.pixel_delta(px(24.));
            let bounds = scroll_bounds.get();
            let origin = f32::from(bounds.origin.x);
            let w = f32::from(bounds.size.width);
            if e.modifiers.control || e.modifiers.platform {
                let anchor = ((f32::from(e.position.x) - origin) / w.max(1.)).clamp(0., 1.);
                let dy = f32::from(delta.y);
                let factor = if dy.abs() <= 0.01 {
                    return;
                } else if dy > 0. {
                    0.8
                } else {
                    1.25
                };
                this.timeline_zoom_at(anchor, factor, cx);
            } else {
                let dx = f32::from(delta.x);
                let dy = f32::from(delta.y);
                let px_delta = if dx.abs() >= dy.abs() { dx } else { dy };
                let delta_ms = (-(px_delta / w.max(1.)) as f64 * span.len as f64).round() as i64;
                this.timeline_pan_by_ms(delta_ms, cx);
            }
            cx.stop_propagation();
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                if !this.commit_and_focus_subtitles(window, cx) {
                    cx.stop_propagation();
                    return;
                }
                if duration == 0 {
                    return;
                }
                let resume = this.subtitle_style.playing;
                this.stop_preview();
                let bounds = scrub_bounds.get();
                let origin = f32::from(bounds.origin.x);
                let w = f32::from(bounds.size.width).max(1.);
                let span = this.subtitle_style.timeline.resolved_span(duration);
                this.subtitle_style.scrub = Some(ScrubSession {
                    source: ScrubSource::Timeline,
                    resume,
                });
                this.subtitle_style.suppress_karaoke = false;
                this.subtitle_style.position_ms = span.time((f32::from(e.position.x) - origin) / w);
                this.schedule_frame(cx);
                cx.notify();
            }),
        )
        .on_mouse_down(
            MouseButton::Middle,
            cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                if !this.commit_and_focus_subtitles(window, cx) {
                    cx.stop_propagation();
                    return;
                }
                if duration == 0 {
                    return;
                }
                cx.stop_propagation();
                let bounds = middle_bounds.get();
                let origin = f32::from(bounds.origin.x);
                let w = f32::from(bounds.size.width).max(1.);
                let anchor = ((f32::from(e.position.x) - origin) / w).clamp(0., 1.);
                this.begin_middle_drag(
                    f32::from(e.position.x),
                    f32::from(e.position.y),
                    anchor,
                    w,
                    cx,
                );
            }),
        )
        .when(
            state.timeline.cue_drag.is_some_and(|drag| {
                drag.moved && drag.snap.is_some_and(|hit| span.contains(hit.ms))
            }),
            |el| {
                let Some(hit) = state.timeline.cue_drag.and_then(|drag| drag.snap) else {
                    return el;
                };
                el.child(
                    div()
                        .id("se-snap-guide")
                        .test_support()
                        .absolute()
                        .top_0()
                        .bottom(px(PAN_BAR_HEIGHT))
                        .left(relative(span.fraction(hit.ms)))
                        .w(px(1.))
                        .bg(ink.warn),
                )
            },
        );
    let mut tools = div()
        .h(px(26.))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(space::S1));
    let follow_tip = t(L::SE_FOLLOW_PLAYHEAD);
    let zoom_out_tip = crate::i18n::shortcut(t(L::SE_ZOOM_OUT_TIP));
    let zoom_in_tip = crate::i18n::shortcut(t(L::SE_ZOOM_IN_TIP));
    for (id, label, a11y, tip, zoom_in) in [
        ("se-zoom-out", "−", t(L::SE_ZOOM_OUT), zoom_out_tip, false),
        ("se-zoom-in", "+", t(L::SE_ZOOM_IN), zoom_in_tip, true),
    ] {
        let enabled = if zoom_in {
            state.timeline.can_zoom_in(duration)
        } else {
            state.timeline.can_zoom_out(duration)
        };
        tools = tools.child(
            btn::ghost(id)
                .small()
                .label(label)
                .accessibility_label(a11y)
                .tooltip(tip)
                .disabled(!enabled)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.timeline_zoom_step(zoom_in, cx);
                })),
        );
    }
    tools = tools.child(
        btn::icon("se-follow", IconName::LocateFixed, follow_tip)
            .small()
            .toggled(state.timeline.follow_playhead)
            .selected(state.timeline.follow_playhead)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.toggle_timeline_follow(cx);
            })),
    );
    let snap_tip = t(L::SE_SNAP_TOGGLE);
    tools = tools.child(
        btn::icon("se-snap", IconName::Magnet, snap_tip)
            .small()
            .toggled(state.timeline.snap_enabled)
            .selected(state.timeline.snap_enabled)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.toggle_timeline_snap(cx);
            })),
    );
    let label = |icon, text: &'static str, height| {
        div()
            .flex()
            .items_center()
            .gap(px(space::S2))
            .pl(px(space::S3))
            .h(px(height))
            .text_size(px(fs::META))
            .text_color(ink.muted)
            .child(Icon::new(icon).small())
            .child(text)
    };
    div()
        .relative()
        .flex()
        .w_full()
        .flex_shrink_0()
        .border_t_1()
        .border_color(ink.border)
        .bg(ink.surface)
        .child(
            div()
                .flex_shrink_0()
                .w(px(TRACK_HEADER_W))
                .bg(ink.raised)
                .border_r_1()
                .border_color(ink.border)
                .child(tools)
                .child(label(IconName::Captions, t(L::NAV_SUBTITLE_EDIT), 38.))
                .child(label(IconName::AudioLines, t(L::SE_AUDIO_TRACK), h))
                // 与右侧概览条等高：两端共用固定的底栏高度，缩放不改布局高度。
                .child(div().h(px(PAN_BAR_HEIGHT)).w_full()),
        )
        .child(track)
        .child(build_wave_resize_handle(
            ink,
            h,
            state.timeline.wave_resize_drag.is_some(),
            cx,
        ))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{
        MIN_THUMB_FRACTION, PAN_BAR_HEIGHT, PillTextTier, clamp_highlights, cue_pill_tooltip_text,
        cue_timecode_ms, format_ruler_label, pan_click_start_ms, pan_drag_target_ms,
        pan_thumb_layout, pill_content_width_px, pill_has_handles, pill_text_tier,
        ruler_label_aligns_right, ruler_major_step_ms, ruler_ticks, ruler_visible_labels,
        timeline_block_highlights, wave_bar_half_heights,
    };
    use crate::app::subtitle_timeline::{TimelineSpan, TimelineViewport};
    use crate::app::subtitle_waveform::WaveSample;

    #[test]
    fn pill_text_tiers_cut_at_22_and_48_on_content_width() {
        assert_eq!(pill_text_tier(0.0), PillTextTier::Bar);
        assert_eq!(pill_text_tier(21.0), PillTextTier::Bar);
        assert_eq!(pill_text_tier(21.99), PillTextTier::Bar);
        assert_eq!(pill_text_tier(22.0), PillTextTier::Glyphs);
        assert_eq!(pill_text_tier(47.0), PillTextTier::Glyphs);
        assert_eq!(pill_text_tier(47.99), PillTextTier::Glyphs);
        assert_eq!(pill_text_tier(48.0), PillTextTier::Full);
        assert_eq!(pill_text_tier(f32::NAN), PillTextTier::Bar);

        // slot 宽扣 2px 间隔 + 2px 边框 + 两侧留白/手柄后才参与分级。
        // 无手柄：slot = content + 2 + 2 + 2 = content + 6；有手柄：两侧各 7px 留白 → content + 18。
        assert_eq!(pill_content_width_px(27.0, false), 21.0);
        assert_eq!(
            pill_text_tier(pill_content_width_px(27.0, false)),
            PillTextTier::Bar
        );
        assert_eq!(pill_content_width_px(28.0, false), 22.0);
        assert_eq!(pill_content_width_px(46.0, false), 40.0);
        assert_eq!(
            pill_text_tier(pill_content_width_px(48.0 + 18.0, true)),
            PillTextTier::Full,
            "48px 内容 + 18px 间隔边框手柄 = 66px slot 进 Full"
        );
        assert_eq!(pill_content_width_px(40.0 + 18.0, true), 40.0);
        assert_eq!(pill_content_width_px(0.0, true), 0.0);
        assert!(!pill_has_handles(0.0, 0.024));
        assert!(pill_has_handles(0.0, 0.025));
    }

    #[gpui_kit::test]
    fn pill_fitted_text_never_splits_graphemes_at_any_budget(cx: &mut gpui_kit::TestAppContext) {
        let (font, ts) = cx.update(|cx| {
            let font = gpui_kit::TextStyle::default().font();
            (font, cx.text_system().clone())
        });
        for probe in ["e\u{0301}中👨‍👩‍👧‍👦ab", "👨‍👩‍👧‍👦xyz", "ab\u{301}cd"]
        {
            for budget in 1..=64u32 {
                let out = super::pill_fitted_text(probe, budget as f32, font.clone(), &ts);
                assert!(
                    probe.starts_with(&out),
                    "budget={budget} 非原文前缀：{out:?}"
                );
                let tail = &probe[out.len()..];
                assert!(
                    !tail.starts_with('\u{0301}') && !tail.starts_with('\u{200d}'),
                    "budget={budget} 切碎组合字符/ZWJ：{out:?}"
                );
                assert!(
                    !out.ends_with('\u{200d}'),
                    "budget={budget} 尾部悬空 ZWJ：{out:?}"
                );
            }
        }
        let prefixes: std::collections::HashSet<String> = (22..48u32)
            .map(|b| super::pill_fitted_text("e\u{0301}中文字幕", b as f32, font.clone(), &ts))
            .filter(|s| !s.is_empty())
            .collect();
        assert!(
            prefixes.len() >= 2,
            "22..48px 预算内应有不同字素前缀：{prefixes:?}"
        );
    }

    #[test]
    fn pill_timecode_and_tooltip_show_milliseconds_and_full_body() {
        assert_eq!(cue_timecode_ms(1_687), "00:01.687");
        assert_eq!(cue_timecode_ms(63_180), "01:03.180");
        assert_eq!(cue_timecode_ms(0), "00:00.000");
        assert_eq!(
            cue_pill_tooltip_text(1_687, 3_180, "完整正文\n第二行"),
            "00:01.687 – 00:03.180\n完整正文\n第二行"
        );
    }

    #[test]
    fn clamp_highlights_drops_ranges_past_truncated_prefix() {
        let out = clamp_highlights(
            vec![
                (0..4, gpui_kit::HighlightStyle::default()),
                (4..8, gpui_kit::HighlightStyle::default()),
                (2..6, gpui_kit::HighlightStyle::default()),
            ],
            "abcd",
        );
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].0, 0..4);
        assert_eq!(out[1].0, 2..4);

        // 窄胶囊分级截断后，未越界的已唱词高亮仍保留并传给 StyledText。
        let sung = gpui_kit::yellow();
        let bg = gpui_kit::hsla(0.08, 0.55, 0.18, 1.0);
        let fg = gpui_kit::white();
        let base = super::timeline_block_highlights(true, Some(0..3), sung, bg, fg);
        assert_eq!(base.len(), 1);
        let kept = clamp_highlights(base.clone(), "ab");
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].0, 0..2);
        assert_eq!(
            clamp_highlights(base, "ab中").len(),
            0,
            "落在多字节字素中间的尾端不是字素边界，丢弃而不越界"
        );
    }

    #[test]
    fn ruler_ticks_keep_every_second_and_align_to_real_time() {
        let span = TimelineSpan {
            from: 0,
            len: 12_000,
        };
        assert_eq!(ruler_major_step_ms(span.len, 900.), 1_000);
        let ticks = ruler_ticks(span, 900.);
        let labels: Vec<String> = ticks.iter().filter_map(|tick| tick.label.clone()).collect();
        assert_eq!(
            labels,
            [
                "0:00", "0:01", "0:02", "0:03", "0:04", "0:05", "0:06", "0:07", "0:08", "0:09",
                "0:10", "0:11", "0:12"
            ],
            "12 秒视口不能跳过 0:05，也不能把整秒标签错位"
        );
        for tick in ticks.iter().filter(|tick| tick.major) {
            assert_eq!(tick.ms % 1_000, 0);
            let expected = tick.ms as f32 / span.len as f32;
            assert!((tick.fraction - expected).abs() < 1e-6, "{tick:?}");
        }
        assert!(ticks.iter().any(|tick| !tick.major), "主刻度之间应有次刻度");
        assert_eq!(format_ruler_label(500, 500), "0:00.5");
        assert_eq!(format_ruler_label(200, 200), "0:00.20");
        assert_eq!(format_ruler_label(65_000, 5_000), "1:05");
        // 非零起点的视口也从步长整数倍开始。
        let shifted = ruler_ticks(
            TimelineSpan {
                from: 3_300,
                len: 12_000,
            },
            900.,
        );
        assert!(shifted.iter().all(|tick| tick.ms >= 3_300));
        assert_eq!(shifted.first().map(|tick| tick.ms), Some(3_400));
    }

    #[test]
    fn ruler_labels_never_overlap_near_the_end_edge() {
        let span = TimelineSpan {
            from: 0,
            len: 30_000,
        };
        let ticks = ruler_ticks(span, 840.);
        let labels = ruler_visible_labels(&ticks, 840.);
        assert!(
            labels.iter().any(|(label, _, _)| label == "0:30"),
            "末端 0:30 必须保留"
        );
        assert!(
            !labels.iter().any(|(label, _, _)| label == "0:28"),
            "会与右对齐的 0:30 重叠的 0:28 应让位，而不是叠字"
        );
        let mut last_right: Option<f32> = None;
        for (label, fraction, right) in &labels {
            let tick_x = 840.0 * fraction;
            let (x0, x1) = super::ruler_label_box(label, tick_x, *right);
            if let Some(prev) = last_right {
                assert!(x0 >= prev, "{label} 与前一标签重叠：{x0} < {prev}");
            }
            last_right = Some(x1);
        }
    }

    #[test]
    fn ruler_keeps_half_second_label_before_end_tick_at_default_window() {
        use super::timeline_track_width;
        // 1360×760 中文侧栏（124px）落定后轨道宽 = 1360 − 124 − 120 = 1116。
        let track_w = timeline_track_width(0.0, 1360.0, 124.0);
        assert!(
            (track_w - 1116.0).abs() < 1e-3,
            "首帧推算轨道宽应等于落定轨道宽 1116，实际 {track_w}"
        );
        assert_eq!(timeline_track_width(1100.0, 1360.0, 124.0), 1100.0);

        let span = TimelineSpan {
            from: 0,
            len: 7_000,
        };
        let ticks = ruler_ticks(span, track_w);
        let labels = ruler_visible_labels(&ticks, track_w);
        assert!(
            labels.iter().any(|(label, _, _)| label == "0:06.5"),
            "标签实际不重叠时不应丢掉 0:06.5：{labels:?}"
        );
        assert!(labels.iter().any(|(label, _, _)| label == "0:07.0"));
        let (first_x0, _) = super::ruler_label_box("0:03.5", 400.0, false);
        assert!(
            (first_x0 - 400.0).abs() <= 2.0,
            "标签偏移刻度过大会造成块缘视觉漂移：{first_x0}"
        );

        // 标签框必须与渲染出来的 pl/pr 几何一致，且相邻标签互不相交。
        let mut last_right: Option<f32> = None;
        for (label, fraction, right) in &labels {
            let tick_x = track_w * fraction;
            let (x0, x1) = super::ruler_label_box(label, tick_x, *right);
            if let Some(prev) = last_right {
                assert!(x0 > prev, "{label} 与前一标签间距不足：{x0} <= {prev}");
            }
            last_right = Some(x1);
        }
    }

    #[test]
    fn ruler_label_aligns_right_near_the_end_edge() {
        assert!(
            ruler_label_aligns_right(1.0, 1115.),
            "最末刻度（如 0:12）必须右对齐贴住容器右缘，避免文字跑到屏外"
        );
        assert!(
            ruler_label_aligns_right(0.98, 1115.),
            "右侧剩余 ~22px 放不下标签时也应右对齐"
        );
        assert!(
            !ruler_label_aligns_right(11.0 / 12.0, 1115.),
            "倒数第二个整秒 0:11 距右缘 ~93px，仍应正常向左贴刻度"
        );
        assert!(ruler_label_aligns_right(1.0, 0.));
    }

    #[test]
    fn timeline_highlights_honor_karaoke_switch() {
        let sung = gpui_kit::yellow();
        let bg = gpui_kit::hsla(0.08, 0.55, 0.18, 1.0);
        let fg = gpui_kit::white();
        assert!(timeline_block_highlights(false, Some(0..4), sung, bg, fg).is_empty());
        assert_eq!(
            timeline_block_highlights(true, Some(0..4), sung, bg, fg).len(),
            1
        );
        assert!(timeline_block_highlights(true, None, sung, bg, fg).is_empty());
    }

    #[test]
    fn pan_bar_layout_reserves_a_constant_height() {
        assert_eq!(PAN_BAR_HEIGHT, 14.);
        assert_eq!(MIN_THUMB_FRACTION, 0.06);
    }

    #[test]
    fn pan_thumb_keeps_min_width_at_end_and_drag_tracks_linearly() {
        // 极长片深度放大到 1% 视口时滑块保底 6%，移到右端仍保持完整宽度不压扁。
        let span = TimelineSpan {
            from: 99_000,
            len: 1_000,
        };
        let (left, width) = pan_thumb_layout(100_000, span).expect("non-empty duration");
        assert!((width - MIN_THUMB_FRACTION).abs() < 1e-6);
        assert!((left + width - 1.).abs() < 1e-6);

        // 连续多步拖拽以按下起点算绝对目标，100px 总位移在 1000px 轨道上
        // 对应精确的 10s 增量（无累加漂移）。
        assert_eq!(
            pan_drag_target_ms(20_000, 100., 1_000., 100_000, 20_000),
            30_000
        );
        assert_eq!(
            pan_drag_target_ms(20_000, -100., 1_000., 100_000, 20_000),
            10_000
        );
        assert_eq!(
            pan_drag_target_ms(20_000, -9_000., 1_000., 100_000, 20_000),
            0
        );
        assert_eq!(
            pan_drag_target_ms(20_000, 9_000., 1_000., 100_000, 20_000),
            80_000
        );

        // 点击空白轨道 0.7 处应把 20% 宽的滑块居中在 [0.6, 0.8] -> 起点 60_000ms。
        assert_eq!(pan_click_start_ms(0.7, 100_000, 20_000), 60_000);
        assert_eq!(pan_thumb_layout(0, span), None);
    }

    #[test]
    fn wave_bar_clamps_rms_within_peak_and_hides_silence_core() {
        let (peak, rms) = wave_bar_half_heights(
            WaveSample {
                peak: 0.0,
                rms: 0.0,
            },
            33.0,
        );
        assert_eq!(peak, 0.65);
        assert_eq!(rms, None, "纯静音不该画内层实心条");

        let (peak, rms) = wave_bar_half_heights(
            WaveSample {
                peak: 0.25,
                rms: 0.09,
            },
            40.0,
        );
        let rms = rms.expect("非静音应有 RMS 核");
        assert!(rms <= peak, "RMS 半高必须不超过 Peak 半高");
        assert!(rms > 0.65, "非静音 RMS 应高于最小可见半高");

        let (peak, rms) = wave_bar_half_heights(
            WaveSample {
                peak: 1.0,
                rms: 1.0,
            },
            40.0,
        );
        assert_eq!(peak, 40.0, "满幅 Peak 不应超出 half_h");
        assert_eq!(rms, Some(40.0), "满幅 RMS 不应超出 half_h");
    }

    #[test]
    fn zoom_step_pins_a_visible_playhead_and_centers_when_offscreen() {
        let mut viewport = TimelineViewport::default();
        let duration = 100_000;
        assert!(viewport.zoom_step(true, 10_000, duration));
        assert_eq!(
            viewport.resolved_span(duration),
            TimelineSpan {
                from: 5_000,
                len: 15_000
            }
        );

        // 视口右端 20000 可见；以该处为播放头放大，应把它钉在右端。
        assert!(viewport.zoom_step(true, 20_000, duration));
        let span = viewport.resolved_span(duration);
        assert!((span.fraction(20_000) - 1.).abs() <= 1. / span.len as f32);

        // 平移到视口末端，播放头 0 已不可见；缩小应以视口中心为锚点。
        assert!(viewport.pan_by_ms(100_000, duration));
        let before = viewport.resolved_span(duration);
        assert!(viewport.zoom_step(false, 0, duration));
        let span = viewport.resolved_span(duration);
        // 播放头不可见时锚点取 0.5；末尾夹紧后中心点会落在右侧 0.75 处，
        // 但镜头仍停在原地而不是跳回播放头。
        let anchor_ms = before.time(0.5);
        assert!((span.fraction(anchor_ms) - 0.75).abs() <= 2. / span.len as f32);
    }

    #[test]
    fn karaoke_keeps_saturated_yellow_on_a_dark_block() {
        let dark = gpui_kit::hsla(0.08, 0.55, 0.18, 1.0);
        let sung = gpui_kit::yellow();
        assert!(
            super::contrast_ratio(sung, dark) >= super::MIN_KARAOKE_CONTRAST,
            "用例前提：亮黄在深色块上本来就看得清"
        );
        assert_eq!(
            super::karaoke_timeline_color(sung, dark, gpui_kit::white()),
            sung
        );
    }

    #[test]
    fn karaoke_does_not_leave_pale_colors_on_a_light_block() {
        let light = gpui_kit::hsla(0.08, 0.45, 0.93, 1.0);
        let fallback = gpui_kit::hsla(0.05, 0.6, 0.22, 1.0);
        for sung in [gpui_kit::white(), gpui_kit::yellow()] {
            let out = super::karaoke_timeline_color(sung, light, fallback);
            let ratio = super::contrast_ratio(out, light);
            assert!(
                ratio >= super::MIN_KARAOKE_CONTRAST,
                "浅底上的已唱词对比只有 {ratio:.2}:1"
            );
            assert!(out.l < sung.l, "浅底上必须压暗，不能仍是原来的浅色");
            assert_ne!(out, sung);
        }
    }
}

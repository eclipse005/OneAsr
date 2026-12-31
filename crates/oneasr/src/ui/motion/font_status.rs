//! 内置字体下载状态徽章：同一固定槽位内完成「下载图标 → 圆圈进度环 → 闭合变对勾」的连续过渡。
//!
//! 几何与配色全部走令牌；动画参数统一经 `crate::design::motion` 采样，遵守 `cx.reduce_motion()`。

use std::f32::consts::{FRAC_PI_2, TAU};
use std::time::Instant;

use gpui_kit::assets::IconName;
use gpui_kit::base::motion::spring;
use gpui_kit::component::Icon;
use gpui_kit::{
    App, Bounds, Hsla, PathBuilder, Pixels, Point, Window, canvas, div, fill, point, px, size,
};

use crate::design::{Ink, motion};

/// 状态槽位固定尺寸（所有内置字体行共用同一列，避免图标切换造成文字或边缘抖动）。
pub(crate) const BADGE_SLOT_PX: f32 = 22.0;
const RING_DIAMETER_PX: f32 = 16.0;
const STROKE_PX: f32 = 1.75;
const INDETERMINATE_SWEEP: f32 = 0.30;

/// 单个内置字体家族在下拉列表右侧的视觉状态。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum FontBadgeVisual {
    Missing,
    Downloading {
        ratio: f32,
        indeterminate: bool,
    },
    Completing {
        started_at: Instant,
        start_ratio: f32,
    },
    Ready,
    Failed,
}

/// 完成过渡的两阶段采样结果（纯函数，便于单测）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct CompletePhase {
    /// 圆环补齐进度（0..=1），前半程合拢至整圆。
    pub(crate) ring_fill: f32,
    /// 圆环透明度（1..=0），后半程随对勾出现柔和淡出。
    pub(crate) ring_alpha: f32,
    /// 色彩从 accent 过渡到 ready(ok) 的混合系数。
    pub(crate) ok_mix: f32,
    /// 对勾路径描绘进度（0..=1）。
    pub(crate) check_draw: f32,
    /// 对勾轻微缩放落位系数（0.88..=1.0）。
    pub(crate) check_scale: f32,
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// 把 `0.0..=1.0` 的完成总进度拆成连贯的圆环闭合 → 退隐 → 对勾绘出相位。
pub(crate) fn complete_phase(t: f32, start_ratio: f32) -> CompletePhase {
    let t = t.clamp(0.0, 1.0);
    let close = smoothstep(0.0, 0.36, t);
    let start = start_ratio.clamp(0.0, 1.0);
    let ring_fill = start + (1.0 - start) * close;
    let ring_alpha = 1.0 - smoothstep(0.32, 0.90, t);
    let ok_mix = smoothstep(0.10, 0.45, t);
    let check_draw = smoothstep(0.28, 0.96, t);
    let check_scale = 0.88 + 0.12 * smoothstep(0.28, 0.90, t);
    CompletePhase {
        ring_fill,
        ring_alpha,
        ok_mix,
        check_draw,
        check_scale,
    }
}

/// 顺时针采样圆弧折线点（12 点钟方向为 `start_turns = 0.0`）。
pub(crate) fn arc_points(
    center: Point<Pixels>,
    radius: f32,
    start_turns: f32,
    sweep_turns: f32,
) -> Vec<Point<Pixels>> {
    let sweep = sweep_turns.clamp(0.0, 1.0);
    if sweep <= 0.001 {
        return Vec::new();
    }
    let segments = ((sweep * 48.0).ceil() as usize).max(4);
    let mut pts = Vec::with_capacity(segments + 1);
    for i in 0..=segments {
        let u = i as f32 / segments as f32;
        let angle = -FRAC_PI_2 + (start_turns + sweep * u) * TAU;
        pts.push(point(
            center.x + px(angle.cos() * radius),
            center.y + px(angle.sin() * radius),
        ));
    }
    pts
}

/// 按 `progress (0..=1)` 截断的标准对勾三点折线（居中于 `center`，边长 `box_px`）。
pub(crate) fn checkmark_polyline(
    center: Point<Pixels>,
    box_px: f32,
    progress: f32,
) -> Vec<Point<Pixels>> {
    let p = progress.clamp(0.0, 1.0);
    if p <= 0.001 {
        return Vec::new();
    }
    let half = box_px * 0.5;
    let cx_px = f32::from(center.x);
    let cy_px = f32::from(center.y);
    let p0 = (cx_px - half + box_px * 0.22, cy_px - half + box_px * 0.53);
    let p1 = (cx_px - half + box_px * 0.42, cy_px - half + box_px * 0.72);
    let p2 = (cx_px - half + box_px * 0.78, cy_px - half + box_px * 0.32);

    let len1 = ((p1.0 - p0.0).powi(2) + (p1.1 - p0.1).powi(2)).sqrt();
    let len2 = ((p2.0 - p1.0).powi(2) + (p2.1 - p1.1).powi(2)).sqrt();
    let target = (len1 + len2) * p;
    if target <= len1 {
        let u = (target / len1.max(0.001)).clamp(0.0, 1.0);
        let mid = (p0.0 + (p1.0 - p0.0) * u, p0.1 + (p1.1 - p0.1) * u);
        vec![point(px(p0.0), px(p0.1)), point(px(mid.0), px(mid.1))]
    } else {
        let u = ((target - len1) / len2.max(0.001)).clamp(0.0, 1.0);
        let end = (p1.0 + (p2.0 - p1.0) * u, p1.1 + (p2.1 - p1.1) * u);
        vec![
            point(px(p0.0), px(p0.1)),
            point(px(p1.0), px(p1.1)),
            point(px(end.0), px(end.1)),
        ]
    }
}

fn lerp_hsla(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let t = t.clamp(0.0, 1.0);
    Hsla {
        h: a.h + (b.h - a.h) * t,
        s: a.s + (b.s - a.s) * t,
        l: a.l + (b.l - a.l) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

fn paint_round_cap(window: &mut Window, pt: Point<Pixels>, diameter: f32, color: Hsla) {
    if color.a <= 0.005 {
        return;
    }
    let r = diameter * 0.5;
    window.paint_quad(
        fill(
            Bounds::new(
                point(pt.x - px(r), pt.y - px(r)),
                size(px(diameter), px(diameter)),
            ),
            color,
        )
        .corner_radii(px(r)),
    );
}

fn paint_polyline(window: &mut Window, pts: &[Point<Pixels>], stroke_w: f32, color: Hsla) {
    if pts.len() < 2 || color.a <= 0.005 {
        return;
    }
    let mut builder = PathBuilder::stroke(px(stroke_w));
    builder.move_to(pts[0]);
    for pt in &pts[1..] {
        builder.line_to(*pt);
    }
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
    for &pt in &[pts[0], pts[pts.len() - 1]] {
        paint_round_cap(window, pt, stroke_w, color);
    }
}

/// 渲染内置字体行右侧固定槽位：下载图标 / 圆圈进度环 / 闭合→对勾动画 / 就绪对勾 / 重试图标。
pub(crate) fn render_font_status_badge(
    font_id: &'static str,
    visual: FontBadgeVisual,
    selected: bool,
    ink: &Ink,
    window: &mut Window,
    cx: &mut App,
) -> gpui_kit::AnyElement {
    use gpui_kit::IntoElement as _;
    use gpui_kit::ParentElement as _;
    use gpui_kit::Styled as _;

    match visual {
        FontBadgeVisual::Missing => div()
            .size(px(BADGE_SLOT_PX))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .child(
                Icon::new(IconName::Download)
                    .size(px(14.))
                    .text_color(ink.muted),
            )
            .into_any_element(),
        FontBadgeVisual::Failed => div()
            .size(px(BADGE_SLOT_PX))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .child(
                Icon::new(IconName::RotateCw)
                    .size(px(13.5))
                    .text_color(ink.danger),
            )
            .into_any_element(),
        FontBadgeVisual::Downloading {
            ratio,
            indeterminate,
        } => {
            let target = ratio.clamp(0.0, 1.0);
            let smoothed = spring(
                (font_id, "font-dl-ratio"),
                target,
                motion::spring_control(cx),
                window,
                cx,
            )
            .clamp(0.0, 1.0);
            let spinner = indeterminate
                .then(|| motion::equalizer_phase((font_id, "font-dl-spin"), window, cx))
                .flatten();
            let track_color = ink.muted.alpha(0.32);
            let arc_color = ink.accent;
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let center = bounds.center();
                    let radius = (RING_DIAMETER_PX - STROKE_PX) * 0.5;
                    let track = arc_points(center, radius, 0.0, 1.0);
                    paint_polyline(window, &track, STROKE_PX, track_color);
                    let (start, sweep) = if indeterminate {
                        (spinner.unwrap_or(0.0), INDETERMINATE_SWEEP)
                    } else {
                        (0.0, smoothed.max(0.06))
                    };
                    let fg = arc_points(center, radius, start, sweep);
                    paint_polyline(window, &fg, STROKE_PX, arc_color);
                },
            )
            .size(px(BADGE_SLOT_PX))
            .flex_none()
            .into_any_element()
        }
        FontBadgeVisual::Completing {
            started_at,
            start_ratio,
        } => {
            let t = motion::font_ring_complete_progress(started_at.elapsed(), cx);
            if t < 1.0 {
                window.request_animation_frame();
            }
            let phase = complete_phase(t, start_ratio.clamp(0.0, 0.95));
            let track_color = ink.muted.alpha(0.32 * phase.ring_alpha);
            let ring_color =
                lerp_hsla(ink.accent, ink.success, phase.ok_mix).alpha(phase.ring_alpha);
            let check_color = if selected {
                ink.accent
            } else {
                lerp_hsla(ink.success, ink.muted, ((t - 0.85) / 0.15).clamp(0.0, 1.0))
            };
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let center = bounds.center();
                    let radius = (RING_DIAMETER_PX - STROKE_PX) * 0.5;
                    if phase.ring_alpha > 0.01 {
                        let track = arc_points(center, radius, 0.0, 1.0);
                        paint_polyline(window, &track, STROKE_PX, track_color);
                        let fg = arc_points(center, radius, 0.0, phase.ring_fill);
                        paint_polyline(window, &fg, STROKE_PX, ring_color);
                    }
                    if phase.check_draw > 0.01 {
                        let pts = checkmark_polyline(
                            center,
                            RING_DIAMETER_PX * phase.check_scale,
                            phase.check_draw,
                        );
                        paint_polyline(window, &pts, STROKE_PX, check_color);
                    }
                },
            )
            .size(px(BADGE_SLOT_PX))
            .flex_none()
            .into_any_element()
        }
        FontBadgeVisual::Ready => {
            let color = if selected { ink.accent } else { ink.muted };
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let pts = checkmark_polyline(bounds.center(), RING_DIAMETER_PX, 1.0);
                    paint_polyline(window, &pts, STROKE_PX, color);
                },
            )
            .size(px(BADGE_SLOT_PX))
            .flex_none()
            .into_any_element()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn complete_phase_closes_ring_then_draws_check_monotonically() {
        let p0 = complete_phase(0.0, 0.6);
        let pm = complete_phase(0.5, 0.6);
        let p1 = complete_phase(1.0, 0.6);
        assert!((p0.ring_fill - 0.6).abs() < 1e-4);
        assert_eq!(p0.check_draw, 0.0);
        assert_eq!(p0.ring_alpha, 1.0);
        assert_eq!(pm.ring_fill, 1.0, "半程时圆环必须已经闭合");
        assert!(pm.check_draw > 0.0 && pm.check_draw < 1.0);
        assert!(pm.ring_alpha < 1.0 && pm.ring_alpha > 0.0);
        assert_eq!(p1.ring_fill, 1.0);
        assert_eq!(p1.ring_alpha, 0.0);
        assert_eq!(p1.check_draw, 1.0);
        assert_eq!(p1.check_scale, 1.0);
    }

    #[test]
    fn checkmark_and_arc_geometry_grow_continuously() {
        let c = point(px(11.0), px(11.0));
        assert!(checkmark_polyline(c, 16.0, 0.0).is_empty());
        assert_eq!(checkmark_polyline(c, 16.0, 0.3).len(), 2);
        assert_eq!(checkmark_polyline(c, 16.0, 1.0).len(), 3);
        assert!(arc_points(c, 7.0, 0.0, 0.0).is_empty());
        let quarter = arc_points(c, 7.0, 0.0, 0.25);
        assert!(quarter.len() >= 5);
        // 12 点钟方向起点应位于中心正上方。
        assert!((f32::from(quarter[0].x) - 11.0).abs() < 1e-3);
        assert!((f32::from(quarter[0].y) - 4.0).abs() < 1e-3);
    }
}

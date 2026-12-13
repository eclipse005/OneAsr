//! 字幕与视频共用内接矩形，尺寸按 ASS 脚本高度换算成逻辑像素。
use crate::app::subtitle_style::hsla_of;
use gpui_kit::{prelude::FluentBuilder as _, *};
use oneasr_core::{
    Cue,
    subtitle::styled::{AssStyle, PLAY_RES_Y, animation_sample},
};
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct VideoViewportRect {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}
pub(crate) fn contained_video_rect(
    stage_w: f32,
    stage_h: f32,
    video_dims: Option<(u32, u32)>,
) -> VideoViewportRect {
    if stage_w <= 0. || stage_h <= 0. || !stage_w.is_finite() || !stage_h.is_finite() {
        return VideoViewportRect::default();
    }
    let (w, h) = video_dims
        .filter(|&(w, h)| w > 0 && h > 0)
        .unwrap_or((16, 9));
    let ratio = w as f32 / h as f32;
    let width = stage_w.min(stage_h * ratio);
    let height = stage_h.min(stage_w / ratio);
    VideoViewportRect {
        left: (stage_w - width) / 2.,
        top: (stage_h - height) / 2.,
        width,
        height,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct OverlayMetrics {
    pub scale: f32,
    pub font_size: f32,
    pub margin_h: f32,
    pub margin_v: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    pub radius: f32,
    pub outline_px: f32,
    pub shadow_px: f32,
}
pub(crate) fn overlay_metrics(style: &AssStyle, rect: VideoViewportRect) -> OverlayMetrics {
    let scale = (rect.height / PLAY_RES_Y as f32).max(0.);
    scaled_metrics(style, scale)
}

pub(super) fn scaled_metrics(style: &AssStyle, scale: f32) -> OverlayMetrics {
    let (outline, shadow) = style.visible_outline_and_shadow();
    OverlayMetrics {
        scale,
        font_size: (style.font_size * scale).clamp(8., 220.),
        margin_h: style.margin_h * scale,
        margin_v: style.margin_v * scale,
        padding_x: style.background.padding_x * scale,
        padding_y: style.background.padding_y * scale,
        radius: style.background.radius * scale,
        outline_px: (outline * scale).clamp(0., 12.),
        shadow_px: (shadow * scale).clamp(0., 12.),
    }
}

/// 全屏悬浮顶栏/底栏可见且压到视频画面内接矩形时，抬高字幕上下边距避免遮挡；
/// 浮层隐藏或画幅留黑足够容纳浮层时返回 `(0., 0.)`，字幕严格回到 ASS 原位。
pub(crate) fn hud_overlay_insets(
    stage_h: f32,
    rect: VideoViewportRect,
    hud_visible: bool,
) -> (f32, f32) {
    if !hud_visible
        || !stage_h.is_finite()
        || stage_h <= 0.
        || rect.height <= 0.
        || !rect.top.is_finite()
        || !rect.height.is_finite()
    {
        return (0., 0.);
    }
    const TOP_HUD_CLEARANCE: f32 = 62.;
    const BOTTOM_HUD_CLEARANCE: f32 = 88.;
    let top_inset = (TOP_HUD_CLEARANCE - rect.top.max(0.)).max(0.);
    let bottom_letterbox = (stage_h - (rect.top + rect.height)).max(0.);
    let bottom_inset = (BOTTOM_HUD_CLEARANCE - bottom_letterbox).max(0.);
    (top_inset, bottom_inset)
}

/// 样例与视频共用文字层，前景由调用方追加（视频还要标记卡拉 OK 进度）。
pub(super) fn styled_text_layers(style: &AssStyle, content: &str, m: OverlayMetrics) -> Div {
    let mut text = div()
        .relative()
        .text_size(px(m.font_size))
        .line_height(px(m.font_size * 1.2))
        .font_family(style.font_name.clone())
        .font_weight(if style.bold {
            FontWeight::BOLD
        } else {
            FontWeight::NORMAL
        })
        .when(style.italic, |el| el.italic())
        .when(style.underline, |el| el.underline())
        .text_color(hsla_of(style.primary));
    let copy = |x: f32, y: f32, color: Hsla| {
        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w_full()
            .text_color(color)
            .child(content.to_owned())
    };
    let outline = hsla_of(style.outline_color);
    if m.shadow_px > 0. {
        text = text.child(copy(m.shadow_px, m.shadow_px, hsla_of(style.shadow_color)));
    }
    if m.outline_px > 0. {
        for i in 0..8 {
            let (y, x) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
            text = text.child(copy(x * m.outline_px, y * m.outline_px, outline));
        }
    }
    text
}

/// 暂停定位到条目精确起点时（点字幕行 / 块 / 上一条下一条）保持全可见，
/// 避免用户选条调样式时字幕因入场动效第 0ms 透明而看不见；
/// 播放中或暂停步进到条目内部时仍按真实动效曲线采样，方便逐帧检查。
pub(crate) fn overlay_animation_sample(
    style: &AssStyle,
    cue: &Cue,
    now_ms: u64,
    playing: bool,
) -> (f32, f32) {
    if !playing && now_ms == cue.start_ms {
        return (1.0, 1.0);
    }
    animation_sample(
        style.animation,
        style.animation_ms,
        cue.start_ms,
        cue.end_ms,
        now_ms,
    )
}

pub(crate) fn render_subtitle_overlay(
    style: &AssStyle,
    rect: VideoViewportRect,
    insets: (f32, f32),
    cue: &Cue,
    now_ms: u64,
    playing: bool,
    ranges: Option<(Range<usize>, Option<Range<usize>>)>,
) -> AnyElement {
    let (opacity, scale) = overlay_animation_sample(style, cue, now_ms, playing);
    let base = overlay_metrics(style, rect);
    // 留白由画布决定，轻弹时保持锚点固定。
    let m = OverlayMetrics {
        margin_h: base.margin_h,
        margin_v: base.margin_v,
        ..scaled_metrics(style, base.scale * scale)
    };
    let layer = div()
        .id("se-subtitle-overlay")
        .test_support()
        .absolute()
        .left(px(rect.left))
        .top(px(rect.top))
        .w(px(rect.width))
        .h(px(rect.height))
        .overflow_hidden()
        .flex()
        .flex_col()
        .px(px(m.margin_h))
        .pt(px(m.margin_v.max(insets.0)))
        .pb(px(m.margin_v.max(insets.1)));
    let layer = match style.alignment.vertical() {
        0 => layer.justify_start(),
        1 => layer.justify_center(),
        _ => layer.justify_end(),
    };
    let layer = match style.alignment.horizontal() {
        0 => layer.items_start().text_left(),
        1 => layer.items_center().text_center(),
        _ => layer.items_end().text_right(),
    };
    let mut highlights = Vec::new();
    if let Some((sung, current)) = ranges.filter(|_| style.karaoke_enabled) {
        let highlight = hsla_of(style.karaoke_color);
        if !sung.is_empty() {
            highlights.push((
                sung,
                HighlightStyle {
                    color: Some(highlight),
                    ..Default::default()
                },
            ));
        }
        if let Some(current) = current {
            highlights.push((
                current,
                HighlightStyle {
                    background_color: Some(highlight.alpha(0.25)),
                    ..Default::default()
                },
            ));
        }
    }
    let text = styled_text_layers(style, &cue.text, m);
    let foreground = div()
        .id("se-subtitle-overlay-text")
        .test_support()
        .aria_label(cue.text.clone())
        .relative()
        .child(StyledText::new(cue.text.clone()).with_highlights(highlights));
    let panel = div()
        .when(opacity < 1., |panel| panel.opacity(opacity))
        .max_w_full()
        .flex_shrink_0()
        .when(style.background_visible(), |el| {
            el.px(px(m.padding_x))
                .py(px(m.padding_y))
                .rounded(px(m.radius))
                .bg(hsla_of(style.background.color))
        });
    layer
        .child(panel.child(text.child(foreground)))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{
        AssStyle, OverlayMetrics, VideoViewportRect, contained_video_rect, overlay_metrics,
    };
    #[test]
    fn contained_landscape() {
        let fit = contained_video_rect(1600., 900., Some((1920, 1080)));
        assert_eq!(
            fit,
            VideoViewportRect {
                left: 0.,
                top: 0.,
                width: 1600.,
                height: 900.
            }
        );
        for dims in [None, Some((0, 1)), Some((16, 9))] {
            assert_eq!(
                contained_video_rect(1600., 1200., dims),
                VideoViewportRect { top: 150., ..fit }
            );
        }
        assert_eq!(
            contained_video_rect(2000., 900., Some((16, 9))),
            VideoViewportRect { left: 200., ..fit }
        );
    }
    #[test]
    fn contained_portrait() {
        assert_eq!(
            contained_video_rect(1600., 1600., Some((9, 16))),
            VideoViewportRect {
                left: 350.,
                top: 0.,
                width: 900.,
                height: 1600.
            }
        );
    }
    #[test]
    fn empty_stage() {
        for (w, h) in [(0., 10.), (1., 0.), (-1., 10.)] {
            assert_eq!(
                contained_video_rect(w, h, None),
                VideoViewportRect::default()
            );
        }
    }
    #[test]
    fn scales_all_metrics() {
        let mut style = AssStyle {
            font_size: 60.,
            margin_h: 36.,
            margin_v: 70.,
            outline_width: 4.,
            shadow: 6.,
            ..Default::default()
        };
        style.background.padding_x = 20.;
        style.background.padding_y = 10.;
        style.background.radius = 8.;
        let metrics = |height| {
            overlay_metrics(
                &style,
                VideoViewportRect {
                    height,
                    ..Default::default()
                },
            )
        };
        assert_eq!(
            metrics(540.),
            OverlayMetrics {
                scale: 0.5,
                font_size: 30.,
                margin_h: 18.,
                margin_v: 35.,
                padding_x: 10.,
                padding_y: 5.,
                radius: 4.,
                outline_px: 2.,
                shadow_px: 3.
            }
        );
        assert_eq!(metrics(0.).font_size, 8.);
        let large = metrics(5400.);
        assert_eq!(
            (large.font_size, large.outline_px, large.shadow_px),
            (220., 12., 12.)
        );
    }

    #[test]
    fn visible_box_suppresses_text_effects() {
        let mut style = AssStyle::default();
        style.background.enabled = true;
        let boxed = super::scaled_metrics(&style, 1.);
        assert_eq!((boxed.outline_px, boxed.shadow_px), (0., 0.));
        style.background.color[3] = 0;
        let clear = super::scaled_metrics(&style, 1.);
        assert_eq!(
            (clear.outline_px, clear.shadow_px),
            (style.outline_width, style.shadow)
        );
    }

    #[test]
    fn hud_insets_clear_fullbleed_and_ignore_letterbox() {
        let full = contained_video_rect(1920., 1080., Some((1920, 1080)));
        assert_eq!(super::hud_overlay_insets(1080., full, true), (62., 88.));
        assert_eq!(super::hud_overlay_insets(1080., full, false), (0., 0.));
        // 全屏展开 300px 样式栏后舞台剩 1620x1080，16:9 画面上下各留 ~84.375px 黑边。
        let with_panel = contained_video_rect(1620., 1080., Some((1920, 1080)));
        let (top, bottom) = super::hud_overlay_insets(1080., with_panel, true);
        assert_eq!(top, 0.);
        assert!(
            bottom < 4.,
            "黑边已容纳大部分底栏，额外退让应很小：{bottom}"
        );
        assert_eq!(
            super::hud_overlay_insets(0., VideoViewportRect::default(), true),
            (0., 0.)
        );
    }

    #[test]
    fn paused_cue_start_stays_visible_with_enter_animation() {
        use oneasr_core::Cue;
        use oneasr_core::subtitle::styled::AssAnimation;
        let cue = Cue {
            index: 1,
            start_ms: 6_450,
            end_ms: 9_000,
            text: "hello".into(),
        };
        let style = AssStyle {
            animation: AssAnimation::Pop,
            animation_ms: 180,
            ..Default::default()
        };
        assert_eq!(
            super::overlay_animation_sample(&style, &cue, 6_450, false),
            (1.0, 1.0),
            "暂停停在条目起点时必须保持可见以便预览样式"
        );
        let (op_play, sc_play) = super::overlay_animation_sample(&style, &cue, 6_450, true);
        assert_eq!(op_play, 0.0);
        assert!((sc_play - 0.88).abs() < 1e-4);
        let (op_mid, sc_mid) = super::overlay_animation_sample(&style, &cue, 6_540, false);
        assert!((op_mid - 0.5).abs() < 1e-4);
        assert!((sc_mid - 0.94).abs() < 1e-4);
    }
}

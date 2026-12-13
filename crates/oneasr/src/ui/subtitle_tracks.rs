//! 播放头、标尺、字幕块与音频峰值共用同一段可见时间。
use super::btn;
use crate::app::{OneAsrApp, subtitle_style::format_clock};
use crate::design::{
    ink,
    tokens::{fs, radius, space},
};
use crate::i18n::{L, t};
use gpui_kit::assets::IconName;
use gpui_kit::component::{Disableable, Icon, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

/// 某档缩放下的可见时长：基数是 `min(总时长, 30s)`，每放大一档减半、
/// 每缩小一档翻倍，结果夹在 `[1, 总时长]`。短片（不足 30s）的第一档放大
/// 因此真的减半，而不是先被总长截断成不变。
fn zoom_len(total_ms: u64, zoom: i32) -> u64 {
    let total = total_ms.max(1);
    let base = total.min(30_000) as f64;
    ((base * 2_f64.powi(-zoom)) as u64).clamp(1, total)
}

/// 放大是否真改可见范围（无媒体/无文档时恒禁用，点了不变的档位也禁用）。
fn zoom_in_enabled(total_ms: u64, zoom: i32) -> bool {
    total_ms > 0 && zoom < 4 && zoom_len(total_ms, zoom + 1) < zoom_len(total_ms, zoom)
}

/// 缩小是否真改可见范围（无媒体/无文档时恒禁用，点了不变的档位也禁用）。
fn zoom_out_enabled(total_ms: u64, zoom: i32) -> bool {
    total_ms > 0 && zoom > -10 && zoom_len(total_ms, zoom - 1) > zoom_len(total_ms, zoom)
}

#[derive(Clone, Copy)]
struct Span {
    from: u64,
    len: u64,
}
impl Span {
    fn new(now: u64, duration: u64, zoom: i32) -> Self {
        let total = if duration == 0 { 30_000 } else { duration };
        let len = zoom_len(total, zoom);
        let from = now.saturating_sub(len / 2).min(total - len);
        Self { from, len }
    }
    fn fraction(self, ms: u64) -> f32 {
        (ms.saturating_sub(self.from) as f32 / self.len as f32).min(1.)
    }
    fn time(self, x: f32) -> u64 {
        self.from + (x.clamp(0., 1.) * self.len as f32).round() as u64
    }
}

pub(super) fn tracks(app: &OneAsrApp, window: &Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let state = app.style_state();
    let now = state.position_ms;
    let duration = app.transport_duration();
    let span = Span::new(state.scrub.map_or(now, |(at, _)| at), duration, state.zoom);
    let x = span.fraction(now);
    let compact = f32::from(window.viewport_size().height) < 690.;
    let h = if compact { 44. } else { 74. };
    let peaks = state.audio.peaks();
    let empty = peaks.is_empty();
    let wave_color = ink.accent.alpha(0.66);
    let wave_played = ink.accent;
    let geometry = Rc::new(Cell::new((0f32, 1f32)));
    let measured = geometry.clone();
    let wave = canvas(
        move |bounds, _, _| {
            measured.set((bounds.origin.x.into(), bounds.size.width.into()));
        },
        move |bounds, _, window, _| {
            let w = f32::from(bounds.size.width).max(1.);
            let mid = bounds.origin.y + bounds.size.height * 0.5;
            for i in (0..w as usize).step_by(2) {
                let f = i as f32 / w;
                let a = (span.time(f) / 10) as usize;
                let b = ((span.time((i + 2) as f32 / w) / 10) as usize)
                    .max(a + 1)
                    .min(peaks.len());
                if a >= b {
                    continue;
                }
                let level = peaks[a..b].iter().copied().fold(0f32, f32::max);
                let amp = px((level.sqrt() * (h - 8.) * 0.5).max(0.65));
                let rect = Bounds::new(
                    point(bounds.origin.x + px(i as f32), mid - amp),
                    size(px(1.5), amp * 2.),
                );
                window.paint_quad(fill(rect, if f < x { wave_played } else { wave_color }));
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
    for i in 0..50 {
        let pos = i as f32 / 50.;
        let major = i % 5 == 0;
        ruler = ruler.child(
            div()
                .absolute()
                .left(relative(pos))
                .bottom_0()
                .w(px(1.))
                .h(px(if major { 9. } else { 4. }))
                .bg(ink.faint.alpha(0.6)),
        );
        if major {
            let ms = span.time(pos);
            let label = if span.len < 10_000 {
                format!("{}.{:02}", format_clock(ms), (ms % 1000) / 10)
            } else {
                format_clock(ms)
            };
            ruler = ruler.child(
                div()
                    .absolute()
                    .left(relative(pos))
                    .top(px(1.))
                    .pl(px(4.))
                    .text_size(px(fs::META))
                    .text_color(ink.muted)
                    .font_features(crate::design::tabular())
                    .child(label),
            );
        }
    }
    let mut blocks = div().relative().h(px(38.)).w_full().overflow_hidden();
    if let Some(doc) = app.subtitle_state() {
        for (ix, cue) in doc.doc.cues().iter().enumerate() {
            let left = span.fraction(cue.start_ms);
            let right = span.fraction(cue.end_ms);
            if right <= left {
                continue;
            }
            let active = cue.start_ms <= now && now < cue.end_ms;
            // 卡拉OK块与列表同节奏：已唱与当前词同色、只文字变色（不加粗、
            // 词不设背景）；普通块无逐字（空表）。整块活动底色保持不变。
            let block_highlights: Vec<(Range<usize>, HighlightStyle)> = doc
                .highlight_range(cue, now)
                .map(|range| {
                    vec![(
                        range,
                        HighlightStyle {
                            // 深色块底上 warn 太暗看不清：用亮黄。
                            color: Some(yellow()),
                            ..Default::default()
                        },
                    )]
                })
                .unwrap_or_default();
            let start = cue.start_ms;
            blocks = blocks.child(
                div()
                    .absolute()
                    .left(relative(left))
                    .w(relative(right - left))
                    .top(px(3.))
                    .h(px(32.))
                    .pr(px(2.))
                    .child(
                        div()
                            .id(ElementId::Name(format!("se-block-{ix}").into()))
                            .test_support()
                            .cursor_pointer()
                            .size_full()
                            .rounded(px(radius::CONTROL))
                            .bg(if active { ink.accent } else { ink.accent_soft })
                            .border_1()
                            .border_color(if active || doc.selected == Some(ix) {
                                ink.accent
                            } else {
                                ink.accent.alpha(0.25)
                            })
                            .hover(|el| el.border_color(ink.accent))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_color(if active { ink.on_accent } else { ink.accent_fg })
                            .text_size(px(fs::BODY))
                            .line_height(px(30.))
                            .px(px(space::S2))
                            .child(
                                StyledText::new(cue.text.replace('\n', " "))
                                    .with_highlights(block_highlights),
                            )
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                cx.stop_propagation();
                                this.commit_subtitle_edit(cx);
                                if this.subtitle_editing_ix().is_some() {
                                    return;
                                }
                                this.select_subtitle_cue(ix, cx);
                                this.subtitle_scroll
                                    .scroll_to_item(ix, ScrollStrategy::Center);
                                this.seek_to_ms(start as i64, window, cx);
                            })),
                    ),
            );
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
    let scrub_time = {
        let geometry = geometry.clone();
        move |x: Pixels| {
            let (origin, w) = geometry.get();
            span.time((f32::from(x) - origin) / w.max(1.))
        }
    };
    let scrub_time_move = {
        let geometry = geometry.clone();
        move |x: Pixels| {
            let (origin, w) = geometry.get();
            span.time((f32::from(x) - origin) / w.max(1.))
        }
    };
    let track = div()
        .id("se-timeline")
        .test_support()
        .relative()
        .overflow_hidden()
        .flex_1()
        .min_w_0()
        .cursor_pointer()
        .child(ruler)
        .child(blocks)
        .child(waveform)
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(relative(x))
                .w(px(2.))
                .bg(ink.accent)
                .child(
                    div()
                        .absolute()
                        .left(px(-4.))
                        .w(px(10.))
                        .h(px(9.))
                        .rounded(px(2.))
                        .bg(ink.accent),
                ),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                if duration == 0 {
                    return;
                }
                let resume = this.subtitle_style.playing;
                this.stop_preview();
                this.subtitle_style.scrub = Some((now, resume));
                this.subtitle_style.position_ms = scrub_time(e.position.x);
                this.schedule_frame(cx);
                cx.notify();
            }),
        )
        .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _, cx| {
            if this.subtitle_style.scrub.is_some() && e.pressed_button == Some(MouseButton::Left) {
                this.subtitle_style.position_ms = scrub_time_move(e.position.x);
                this.schedule_frame(cx);
                cx.notify();
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _: &MouseUpEvent, window, cx| this.finish_scrub(window, cx)),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(|this, _: &MouseUpEvent, window, cx| this.finish_scrub(window, cx)),
        );
    let mut tools = div()
        .h(px(26.))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(space::S1));
    for (id, label, tip, step) in [
        ("se-zoom-out", "−", t(L::SE_ZOOM_OUT), -1),
        ("se-zoom-in", "+", t(L::SE_ZOOM_IN), 1),
    ] {
        tools = tools.child(
            btn::ghost(id)
                .small()
                .label(label)
                .accessibility_label(tip)
                .tooltip(tip)
                .disabled(if step > 0 {
                    !zoom_in_enabled(duration, state.zoom)
                } else {
                    !zoom_out_enabled(duration, state.zoom)
                })
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.subtitle_style.zoom = (this.subtitle_style.zoom + step).clamp(-10, 4);
                    cx.notify();
                })),
        );
    }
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
        .flex()
        .w_full()
        .flex_shrink_0()
        .border_t_1()
        .border_color(ink.border)
        .bg(ink.surface)
        .child(
            div()
                .flex_shrink_0()
                .w(px(100.))
                .bg(ink.raised)
                .border_r_1()
                .border_color(ink.border)
                .child(tools)
                .child(label(IconName::Captions, t(L::NAV_SUBTITLE_EDIT), 38.))
                .child(label(IconName::AudioLines, t(L::SE_AUDIO_TRACK), h)),
        )
        .child(track)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{Span, zoom_in_enabled, zoom_len, zoom_out_enabled};
    #[test]
    fn empty_media_span_falls_back_to_a_usable_ruler() {
        let span = Span::new(0, 0, 0);
        assert_eq!(span.len, 30_000);
        assert_eq!(span.time(0.), 0);
        assert_eq!(span.time(1.), 30_000);
    }
    #[test]
    fn short_media_first_zoom_in_halves_span_around_playhead() {
        let whole = Span::new(5_000, 8_000, 0);
        assert_eq!(whole.len, 8_000);
        assert_eq!(whole.from, 0);

        let zoomed = Span::new(5_000, 8_000, 1);
        assert_eq!(zoomed.len, 4_000);
        assert_eq!(zoomed.from + zoomed.len / 2, 5_000, "5 秒处应居中");
        assert_eq!(zoomed.fraction(5_000), 0.5);

        let restored = Span::new(5_000, 8_000, 0);
        assert_eq!((restored.from, restored.len), (whole.from, whole.len));
    }

    #[test]
    fn very_short_media_span_stays_usable_when_zoomed() {
        let span = Span::new(400, 800, 2);
        assert_eq!(span.len, 200);
        assert_eq!(span.time(span.fraction(400)), 400);
    }

    #[test]
    fn zoom_len_scales_from_short_media_base() {
        assert_eq!(zoom_len(8_000, 0), 8_000);
        assert_eq!(zoom_len(8_000, 1), 4_000);
        assert_eq!(zoom_len(8_000, 2), 2_000);
        assert_eq!(zoom_len(8_000, -1), 8_000, "放大回来应还原到全长");
        // 长片仍以 30s 为基数，范围不回归。
        assert_eq!(zoom_len(100_000, 0), 30_000);
        assert_eq!(zoom_len(100_000, 1), 15_000);
        assert_eq!(zoom_len(100_000, -1), 60_000);
        assert_eq!(zoom_len(100_000, -2), 100_000);
    }

    #[test]
    fn zoom_buttons_disable_when_the_step_would_not_change_anything() {
        // 无文档无媒体：两头都禁。
        assert!(!zoom_in_enabled(0, 0));
        assert!(!zoom_out_enabled(0, 0));
        // 短片在最外档缩小无变化、放大有变化；放大回全长后恢复。
        assert!(zoom_in_enabled(8_000, 0));
        assert!(!zoom_out_enabled(8_000, 0));
        assert!(zoom_out_enabled(8_000, 1));
        // 长片缩小时可见范围真的变长，直到顶到全长为止；顶满后是无变化档。
        assert!(zoom_out_enabled(100_000, 0));
        assert!(zoom_out_enabled(100_000, 1));
        assert!(!zoom_out_enabled(100_000, -2));
        // 已到缩放上限：即便长度还能变，也停在边界。
        assert!(!zoom_in_enabled(100_000, 4));
        assert!(!zoom_out_enabled(100_000, -10));
    }

    #[test]
    fn zoom_len_never_collapses_on_tiny_totals() {
        assert_eq!(zoom_len(3, 0), 3);
        assert_eq!(zoom_len(3, 1), 1);
        assert_eq!(zoom_len(3, 4), 1);
        // 长度已到底时再放大是无变化档，应禁用。
        assert!(!zoom_in_enabled(3, 1));
        assert!(zoom_out_enabled(3, 1));
    }

    #[test]
    fn zoomed_tracks_share_clock_at_both_ends() {
        let s = Span::new(97_000, 100_000, 1);
        assert_eq!(s.time(0.), 85_000);
        assert_eq!(s.time(s.fraction(97_000)), 97_000);
        assert_eq!(s.time(1.), 100_000);
    }
}

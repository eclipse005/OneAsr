//! 字幕页右侧检查器：样式编辑 + 视频预览/压制。
//!
//! 布局是纯加法：`subtitle_edit::render` 在条目表右边多挂这一列，开关收起
//! 时整列不在场（列表恢复全宽）。控件实体与状态推进都在
//! `app::subtitle_style`，本文件只画：取值从状态读，动作经 `cx.listener`
//! 调状态层的方法，不在这里复制规则。

use std::rc::Rc;

use crate::ui::menu::{DropdownMenuExt, OneAsrMenuItem};
use gpui_kit::assets::IconName;
use gpui_kit::base::Scrollbar;
use gpui_kit::component::color_picker::ColorPicker;
use gpui_kit::component::input::Input;
use gpui_kit::component::slider::Slider;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme as _, Disableable, Icon, Selectable as _, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::app::subtitle_style::{
    CapsState, StyleColorKind, StyleEditScope, StyleSliderKind, StyleToggleKind, cue_ix_at,
    format_clock, fullscreen_scrub_ms,
};
use crate::design::tokens::{fs, radius, size, space};
use crate::design::{ink, motion};
use crate::i18n::{self, L, t};
use crate::ui::MenuHandler;
use crate::ui::btn;

pub(crate) const PANEL_W: f32 = 300.0;

pub fn inspector(app: &OneAsrApp, window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let state = app.style_state();
    let Some(controls) = state.controls() else {
        return div().into_any_element();
    };
    let has_doc = app.subtitle_state().is_some();
    let burn_reason = app.burn_block_reason();

    let header = div()
        .id("se-inspector-header")
        .test_support()
        .w_full()
        .h(px(34.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_between()
        .px(px(space::S3))
        .border_b_1()
        .border_color(ink.border)
        .child(
            div()
                .text_size(px(fs::BODY))
                .font_weight(FontWeight(600.0))
                .text_color(ink.fg)
                .child(t(L::SE_STYLE_TOGGLE)),
        )
        .child(
            btn::icon("se-inspector-close", IconName::X, t(L::SE_STYLE_TOGGLE))
                .small()
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.toggle_style_inspector(window, cx);
                })),
        );

    let body = div()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .child(
            div()
                .id("se-inspector-scroll")
                .test_support()
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(space::S3))
                .pl(px(space::S3))
                .py(px(space::S3))
                .pr(px(size::SCROLLBAR_GUTTER + space::S1))
                .track_scroll(&state.scroll)
                .overflow_y_scroll()
                .when(state.video.is_some(), |el| el.child(video_card(app, cx)))
                .child(style_card(app, cx))
                .child(sample_card(app, cx))
                .child(output_card(app, has_doc, burn_reason, cx)),
        )
        .child(Scrollbar::vertical(&state.scroll));

    let fixed = state.fullscreen_preview || f32::from(window.viewport_size().width) >= 1430.;
    div()
        .id("se-inspector")
        .track_focus(&controls.focus)
        .test_support()
        .when(fixed, |el| el.w(px(PANEL_W)))
        .when(!fixed, |el| el.flex_1())
        .flex_shrink_0()
        .h_full()
        .flex()
        .flex_col()
        .border_l_1()
        .border_color(ink.border)
        .bg(ink.raised)
        .child(header)
        .child(body)
        .into_any_element()
}

fn card(
    id: &'static str,
    title: &'static str,
    ink: &crate::design::Ink,
    children: Vec<AnyElement>,
) -> AnyElement {
    div()
        .id(ElementId::Name(id.into()))
        .test_support()
        .w_full()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(space::S2))
        .p(px(space::S3))
        .rounded(px(radius::CARD))
        .border_1()
        .border_color(ink.border)
        .bg(ink.surface)
        .child(
            div()
                .text_size(px(fs::META))
                .font_weight(FontWeight(600.0))
                .text_color(ink.muted)
                .child(title.to_owned()),
        )
        .children(children)
        .into_any_element()
}

pub(super) fn preview(
    app: &OneAsrApp,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let name = video_name(app);
    div()
        .id("se-preview-card")
        .test_support()
        .h_full()
        .min_w_0()
        .flex()
        .flex_col()
        .bg(ink.surface)
        .border_r_1()
        .border_color(ink.border)
        .child(
            div()
                .flex()
                .items_center()
                .flex_shrink_0()
                .gap(px(space::S2))
                .h(px(34.))
                .px(px(space::S3))
                .child(Icon::new(IconName::Video).small().text_color(ink.muted))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .child(name.unwrap_or_else(|| t(L::SE_PREVIEW_TITLE).to_owned())),
                )
                .child(
                    btn::ghost("se-preview-pick-video")
                        .small()
                        .icon(IconName::FolderOpen)
                        .label(t(L::SE_VIDEO_PICK))
                        .tooltip(t(L::SE_VIDEO_PICK))
                        .on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.pick_link_video(cx)),
                        ),
                ),
        )
        .child(preview_stage(app, cx))
        .child(transport_controls(app, false, window, cx))
        .into_any_element()
}

fn video_name(app: &OneAsrApp) -> Option<String> {
    app.style_state()
        .video
        .as_ref()
        .and_then(|v| v.path.file_name())
        .map(|n| n.to_string_lossy().into_owned())
}

fn preview_stage(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let state = app.style_state();
    let ink = ink(cx);
    let now = state.position_ms;
    let active = app.subtitle_state().and_then(|doc| {
        doc.doc
            .cues()
            .iter()
            .enumerate()
            .find(|(_, c)| c.start_ms <= now && now < c.end_ms)
    });
    let stage = div()
        .id("se-preview-frame")
        .on_click(cx.listener(|this, ev: &ClickEvent, window, cx| {
            if ev.click_count() == 2 {
                this.toggle_preview_fullscreen(window, cx);
            } else if ev.click_count() == 1 {
                this.commit_and_focus_subtitles(window, cx);
                if this.preview_fullscreen() {
                    this.bump_fullscreen_hud(cx);
                }
            }
        }))
        .test_support()
        .relative()
        .w_full()
        .flex_1()
        .min_h_0()
        .overflow_hidden()
        .bg(if state.video.is_some() || active.is_some() {
            black()
        } else {
            ink.raised
        })
        .flex()
        .items_center()
        .justify_center();
    let hint_color = if state.video.is_some() || active.is_some() {
        white().alpha(0.75)
    } else {
        ink.muted
    };
    let stage = if let Some(frame) = state.frame_image.clone() {
        stage.child(
            img(ImageSource::Render(frame))
                .object_fit(ObjectFit::Contain)
                .size_full(),
        )
    } else {
        let hint = if state.audio_only() {
            t(L::SE_AUDIO_TRACK)
        } else if state.video.is_none() {
            t(L::SE_VIDEO_HINT)
        } else if state.frame_error
            || app
                .burn_caps()
                .is_some_and(|caps| !caps.can_preview_plain())
        {
            t(L::SE_FRAME_FAILED)
        } else {
            t(L::SE_FRAME_LOADING)
        };
        stage
            .flex_col()
            .gap(px(space::S3))
            .child(
                Icon::new(if state.audio_only() {
                    IconName::AudioLines
                } else {
                    IconName::Clapperboard
                })
                .text_color(hint_color),
            )
            // 空态（还没打开字幕）只留图标，提示文案等打开文档后再出现。
            .when(app.subtitle_state().is_some(), |el| {
                el.child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(hint_color)
                        .child(hint),
                )
            })
    };
    let measured = state.preview_stage_size.clone();
    let entity = cx.entity_id();
    let stage = stage
        .child(
            canvas(
                move |bounds, _, cx| {
                    let size: (f32, f32) = (bounds.size.width.into(), bounds.size.height.into());
                    let old = measured.get();
                    if size.0 > 0.
                        && size.1 > 0.
                        && ((size.0 - old.0).abs() > 0.5 || (size.1 - old.1).abs() > 0.5)
                    {
                        measured.set(size);
                        cx.notify(entity);
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0()
            .size_full(),
        )
        .when_some(active, |el, (ix, cue)| {
            let (w, h) = state.preview_stage_size.get();
            let dims = state.video.as_ref().and_then(|v| v.dimensions).or_else(|| {
                state.frame_image.as_ref().map(|frame| {
                    let size = frame.size(0);
                    (size.width.0 as u32, size.height.0 as u32)
                })
            });
            let rect = super::subtitle_overlay::contained_video_rect(w, h, dims);
            let insets = super::subtitle_overlay::hud_overlay_insets(
                h,
                rect,
                app.preview_fullscreen() && app.fullscreen_hud_visible(),
            );
            let ranges = app
                .subtitle_state()
                .and_then(|doc| doc.highlight_ranges(cue, now));
            let style = app.effective_style_for_cue(ix);
            el.child(super::subtitle_overlay::render_subtitle_overlay(
                &style,
                rect,
                insets,
                cue,
                now,
                state.playing,
                ranges,
            ))
        });

    stage.into_any_element()
}
fn transport_controls(
    app: &OneAsrApp,
    fullscreen: bool,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let state = app.style_state();
    let duration_ms = app.transport_duration();
    let play_icon = if state.playing {
        IconName::Pause
    } else {
        IconName::Play
    };
    let play_label = if state.playing {
        t(L::SE_PAUSE)
    } else {
        t(L::SE_PLAY)
    };
    let loop_tip = t(L::SE_LOOP_CUE);
    let speed = state.audio.speed();
    let speed_label = crate::app::subtitle_audio::format_playback_speed(speed);
    let speed_aria = format!("{} {speed_label}", t(L::SE_PLAYBACK_SPEED));
    let speed_open = state.speed_popover_open && duration_ms > 0;
    let speed_modified = (speed - 1.0).abs() > 1e-4;
    let trigger_bounds = state.speed_trigger_bounds.clone();
    let popover = speed_popover(app, speed_open, window, cx);
    let muted = state.audio.muted();
    let mute_tip = t(if muted { L::SE_UNMUTE } else { L::SE_MUTE });
    let transport = div()
        .flex()
        .items_center()
        .flex_shrink_0()
        .h(px(42.))
        .px(px(space::S3))
        .gap(px(space::S1))
        .child(transport_btn(
            "se-seek-back",
            IconName::RotateCcw,
            t(L::SE_SEEK_BACK),
            duration_ms == 0,
            cx,
            |this, _w, cx| this.seek_by_ms(-5_000, _w, cx),
        ))
        .child(transport_btn(
            "se-prev-cue",
            IconName::SkipBack,
            t(L::SE_PREV_CUE),
            duration_ms == 0,
            cx,
            |this, _w, cx| this.seek_to_neighbor_cue(false, _w, cx),
        ))
        .when(fullscreen, |bar| {
            bar.child(transport_btn(
                "se-prev-frame",
                IconName::ChevronLeft,
                t(L::SE_PREV_FRAME),
                duration_ms == 0,
                cx,
                |this, w, cx| this.step_frame(false, w, cx),
            ))
        })
        .child(transport_btn(
            "se-play-toggle",
            play_icon,
            play_label,
            duration_ms == 0,
            cx,
            |this, _w, cx| {
                let _ = _w;
                this.toggle_play(cx);
            },
        ))
        .when(fullscreen, |bar| {
            bar.child(transport_btn(
                "se-next-frame",
                IconName::ChevronRight,
                t(L::SE_NEXT_FRAME),
                duration_ms == 0,
                cx,
                |this, w, cx| this.step_frame(true, w, cx),
            ))
        })
        .child(transport_btn(
            "se-next-cue",
            IconName::SkipForward,
            t(L::SE_NEXT_CUE),
            duration_ms == 0,
            cx,
            |this, _w, cx| this.seek_to_neighbor_cue(true, _w, cx),
        ))
        .child(transport_btn(
            "se-seek-fwd",
            IconName::RotateCw,
            t(L::SE_SEEK_FWD),
            duration_ms == 0,
            cx,
            |this, _w, cx| this.seek_by_ms(5_000, _w, cx),
        ))
        .child(
            btn::icon("se-loop-cue", IconName::Repeat1, loop_tip)
                .small()
                .disabled(duration_ms == 0)
                .toggled(state.timeline.loop_cue)
                .selected(state.timeline.loop_cue)
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    if this.commit_and_focus_subtitles(window, cx) {
                        this.toggle_loop_cue(cx);
                    }
                })),
        )
        .child(
            div()
                .relative()
                .on_scroll(cx.listener(move |this, e: &ScrollEvent, _, cx| {
                    let dy = f32::from(e.delta.pixel_delta(px(24.)).y);
                    if duration_ms > 0 && dy != 0. {
                        this.step_playback_speed_by(dy > 0., cx);
                        cx.stop_propagation();
                    }
                }))
                .child(
                    canvas(move |b, _, _| trigger_bounds.set(b), |_, _, _, _| {})
                        .absolute()
                        .inset_0()
                        .size_full(),
                )
                .child(
                    btn::ghost("se-speed-toggle")
                        .small()
                        .w(px(70.))
                        .px(px(space::S2))
                        .font_features(crate::design::tabular())
                        .label(speed_label)
                        .accessibility_label(speed_aria)
                        .tooltip(t(L::SE_PLAYBACK_SPEED))
                        .disabled(duration_ms == 0)
                        .open(speed_open)
                        .aria_expanded(speed_open)
                        .when(speed_modified && !speed_open, |b| b.text_color(ink.accent))
                        .child(
                            Icon::new(if speed_open {
                                IconName::ChevronUp
                            } else {
                                IconName::ChevronDown
                            })
                            .size(px(12.0))
                            .text_color(
                                if speed_open || speed_modified {
                                    ink.accent
                                } else {
                                    ink.faint
                                },
                            ),
                        )
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            cx.stop_propagation();
                            this.toggle_speed_popover(window, cx);
                        })),
                )
                .when_some(popover, |el, pop| el.child(pop)),
        )
        .child(
            div()
                .on_scroll(cx.listener(move |this, e: &ScrollEvent, _, cx| {
                    if duration_ms > 0 {
                        let dy = f32::from(e.delta.pixel_delta(px(24.)).y);
                        this.step_playback_volume_by(dy / 480., cx);
                        cx.stop_propagation();
                    }
                }))
                .child(
                    btn::icon(
                        "se-mute-toggle",
                        if muted {
                            IconName::VolumeX
                        } else {
                            IconName::Volume2
                        },
                        mute_tip,
                    )
                    .small()
                    .tooltip(i18n::se_volume_tooltip(
                        muted,
                        (state.audio.volume() * 100.).round() as u32,
                    ))
                    .disabled(duration_ms == 0)
                    .toggled(muted)
                    .selected(muted)
                    .on_click(cx.listener(
                        |this, _: &ClickEvent, window, cx| {
                            if this.commit_and_focus_subtitles(window, cx) {
                                this.toggle_playback_mute(cx);
                            }
                        },
                    )),
                ),
        )
        .child(
            div()
                .flex_1()
                .flex()
                .justify_end()
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .font_features(crate::design::tabular())
                .child(format!(
                    "{}.{:03} / {}",
                    format_clock(state.position_ms),
                    state.position_ms % 1000,
                    format_clock(duration_ms)
                )),
        );

    transport
        .child(transport_btn(
            "se-fullscreen-toggle",
            if fullscreen {
                IconName::Minimize2
            } else {
                IconName::Maximize2
            },
            t(if fullscreen {
                L::SE_EXIT_FULLSCREEN
            } else {
                L::SE_FULLSCREEN
            }),
            !fullscreen && app.subtitle_state().is_none() && state.video.is_none(),
            cx,
            OneAsrApp::toggle_preview_fullscreen,
        ))
        .into_any_element()
}

/// 贴着播控栏向上浮出的横向倍速胶囊：仅占一行高度，不遮挡视频与字幕，
/// 当前档位由弹簧滑块承载。
fn speed_popover(
    app: &OneAsrApp,
    open: bool,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Option<AnyElement> {
    const SEG_W: f32 = 46.0;
    const SEG_H: f32 = 26.0;
    const SEG_GAP: f32 = 2.0;
    const PAD: f32 = 4.0;
    const SPEEDS: [f32; 6] = crate::app::subtitle_audio::PLAYBACK_SPEEDS;
    const CAPSULE_W: f32 =
        SPEEDS.len() as f32 * SEG_W + (SPEEDS.len() - 1) as f32 * SEG_GAP + PAD * 2.0 + 2.0;

    let duration_fast = cx.theme().motion_tokens().duration_fast;
    let sample = motion::presence_sample("se-speed-popover", open, duration_fast, window, cx);
    let slide = motion::overlay_slide_offset(
        "se-speed-popover",
        open,
        sample.should_render(),
        px(6.),
        window,
        cx,
    );
    if !open && (!sample.should_render() || cx.reduce_motion()) {
        return None;
    }

    let ink = ink(cx);
    let state = app.style_state();
    let speed = state.audio.speed();
    let active_ix = SPEEDS
        .iter()
        .position(|s| (speed - s).abs() < 1e-4)
        .unwrap_or(2);
    let pill_x = gpui_kit::base::motion::spring(
        "se-speed-pill-x",
        px(active_ix as f32 * (SEG_W + SEG_GAP)),
        motion::spring_snappy_px(),
        window,
        cx,
    );

    let trigger_bounds = state.speed_trigger_bounds.clone();
    let trigger = trigger_bounds.get();
    let margin = px(8.);
    let max_x = (window.viewport_size().width - px(CAPSULE_W) - margin).max(margin);
    let x = (trigger.center().x - px(CAPSULE_W * 0.5)).clamp(margin, max_x);
    let attach = Bounds::new(point(x, trigger.top()), size(px(0.), px(0.)));

    let segments: Vec<AnyElement> = SPEEDS
        .into_iter()
        .enumerate()
        .map(|(ix, preset)| {
            let label = crate::app::subtitle_audio::format_playback_speed(preset);
            let is_current = ix == active_ix;
            div()
                .id(ElementId::Name(format!("se-speed-opt-{ix}").into()))
                .test_support()
                .role(Role::Button)
                .aria_label(label.clone())
                .aria_selected(is_current)
                .relative()
                .w(px(SEG_W))
                .h(px(SEG_H))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(fs::META))
                .font_features(crate::design::tabular())
                .font_weight(FontWeight(if is_current { 600.0 } else { 500.0 }))
                .text_color(if is_current { ink.accent } else { ink.muted })
                .when(!is_current && open, |el| {
                    el.hover(|s| s.bg(ink.hover).text_color(ink.fg))
                })
                .when(open, |el| {
                    el.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        this.pick_playback_speed(preset, window, cx);
                    }))
                })
                .child(label)
                .into_any_element()
        })
        .collect();

    let capsule = div()
        .id(if open {
            "se-speed-popover"
        } else {
            "se-speed-popover-exiting"
        })
        .test_support()
        .role(Role::Group)
        .aria_label(t(L::SE_PLAYBACK_SPEED))
        .occlude()
        .p(px(PAD))
        .rounded_full()
        .bg(ink.surface)
        .border_1()
        .border_color(ink.control)
        .shadow_lg()
        .opacity(sample.progress)
        .when(open, |el| {
            let trigger_bounds = trigger_bounds.clone();
            el.on_mouse_down_out(cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                if e.button != MouseButton::Left || !trigger_bounds.get().contains(&e.position) {
                    this.close_speed_popover(false, window, cx);
                }
            }))
        })
        .child(
            div()
                .relative()
                .flex()
                .items_center()
                .gap(px(SEG_GAP))
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left(pill_x)
                        .w(px(SEG_W))
                        .h(px(SEG_H))
                        .rounded_full()
                        .bg(ink.accent_soft)
                        .border_1()
                        .border_color(ink.accent.alpha(0.32)),
                )
                .children(segments),
        );

    Some(
        deferred(
            anchored()
                .anchor(Anchor::BottomLeft)
                .attach(attach, Anchor::TopLeft)
                .offset(point(px(0.), slide - px(6.)))
                .snap_to_window()
                .child(capsule),
        )
        .with_priority(1000)
        .into_any_element(),
    )
}

fn scrub_to(app: &mut OneAsrApp, x: Pixels, cx: &mut Context<OneAsrApp>) {
    let (left, width) = app.style_state().fs_scrub_bounds.get();
    app.subtitle_style.position_ms =
        fullscreen_scrub_ms(x.into(), left, width, app.transport_duration());
    app.schedule_frame(cx);
    app.bump_fullscreen_hud(cx);
    cx.notify();
    cx.stop_propagation();
}
fn end_scrub(
    app: &mut OneAsrApp,
    _: &MouseUpEvent,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) {
    if app.style_state().scrub.is_some() {
        app.finish_scrub(window, cx);
        app.bump_fullscreen_hud(cx);
        cx.stop_propagation();
    }
}
fn fullscreen_scrubber(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let bounds = app.style_state().fs_scrub_bounds.clone();
    let duration_ms = app.transport_duration();
    let fraction = (app.style_state().position_ms as f32 / duration_ms.max(1) as f32).min(1.);
    div()
        .id("se-fs-scrubber")
        .test_support()
        .aria_label(t(L::SE_FS_PROGRESS))
        .relative()
        .h(px(22.))
        .mx(px(space::S3))
        .when(duration_ms > 0, |el| el.cursor_pointer())
        .child(
            canvas(
                move |b, _, _| bounds.set((b.origin.x.into(), b.size.width.into())),
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0()
            .size_full(),
        )
        .child(
            div()
                .absolute()
                .top(px(9.))
                .w_full()
                .h(px(4.))
                .rounded_full()
                .bg(ink.fg.alpha(0.22))
                .child(
                    div()
                        .h_full()
                        .w(relative(fraction))
                        .rounded_full()
                        .bg(ink.accent),
                ),
        )
        .child(
            div()
                .absolute()
                .top(px(5.))
                .left(relative(fraction))
                .ml(px(-6.))
                .size(px(12.))
                .rounded_full()
                .bg(ink.accent),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, e: &MouseDownEvent, _, cx| {
                if this.transport_duration() == 0 {
                    return;
                }
                let resume = this.style_state().playing;
                this.stop_preview();
                this.subtitle_style.scrub = Some((this.style_state().position_ms, resume));
                scrub_to(this, e.position.x, cx);
            }),
        )
        .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
            if this.style_state().scrub.is_some() && e.pressed_button == Some(MouseButton::Left) {
                scrub_to(this, e.position.x, cx);
            }
        }))
        .on_mouse_up(MouseButton::Left, cx.listener(end_scrub))
        .on_mouse_up_out(MouseButton::Left, cx.listener(end_scrub))
        .into_any_element()
}

pub(crate) fn fullscreen_preview(
    app: &OneAsrApp,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let open = app.style_state().inspector_open;
    let bar = |id: &'static str| {
        div()
            .id(id)
            .test_support()
            .absolute()
            .left_0()
            .right_0()
            .m(px(space::S3))
            .flex()
            .bg(ink.surface.alpha(0.96))
            .border_1()
            .border_color(ink.border)
            .rounded(px(radius::CARD))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
    };
    let stage = div()
        .flex_1()
        .min_w_0()
        .h_full()
        .relative()
        .flex()
        .flex_col()
        .bg(black())
        .child(preview_stage(app, cx))
        .when(app.fullscreen_hud_visible(), |stage| {
            stage
                .child(
                    bar("se-fs-topbar")
                        .top_0()
                        .items_center()
                        .px(px(space::S3))
                        .gap(px(space::S2))
                        .h(px(40.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(fs::META))
                                .text_color(ink.fg)
                                .child(
                                    video_name(app)
                                        .unwrap_or_else(|| t(L::SE_PREVIEW_TITLE).to_owned()),
                                ),
                        )
                        .child(
                            btn::ghost("se-fs-style-toggle")
                                .small()
                                .icon(IconName::SlidersHorizontal)
                                .label(t(L::SE_STYLE_TOGGLE))
                                .accessibility_label(t(L::SE_STYLE_TOGGLE))
                                .tooltip(t(L::SE_STYLE_TOGGLE))
                                .selected(open)
                                .toggled(open)
                                .on_click(cx.listener(|this, _: &ClickEvent, w, cx| {
                                    this.toggle_style_inspector(w, cx)
                                })),
                        )
                        .child(
                            btn::ghost("se-fs-exit")
                                .small()
                                .icon(IconName::Minimize2)
                                .label(t(L::SE_EXIT_FULLSCREEN))
                                .accessibility_label(t(L::SE_EXIT_FULLSCREEN))
                                .tooltip(t(L::SE_EXIT_FULLSCREEN))
                                .on_click(cx.listener(|this, _: &ClickEvent, w, cx| {
                                    this.exit_preview_fullscreen(w, cx)
                                })),
                        ),
                )
                .child(
                    bar("se-fs-controls")
                        .bottom_0()
                        .flex_col()
                        .child(fullscreen_scrubber(app, cx))
                        .child(transport_controls(app, true, window, cx)),
                )
        });
    div()
        .id("se-fullscreen-view")
        .test_support()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .bg(black())
        .track_focus(&app.subtitle_focus)
        // 独立上下文，避免 main.rs 绑给 SubtitleEdit 的 Up/Down 行选择劫持全屏音量快捷键。
        .key_context("SubtitleFullscreen")
        .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, w, cx| {
            if this.style_state().scrub.is_some() {
                if e.pressed_button == Some(MouseButton::Left) {
                    scrub_to(this, e.position.x, cx);
                } else {
                    this.finish_scrub(w, cx);
                    this.bump_fullscreen_hud(cx);
                }
            } else {
                let viewport_h = f32::from(w.viewport_size().height);
                this.on_fullscreen_pointer_move(f32::from(e.position.y), viewport_h, cx);
            }
        }))
        .on_mouse_up(MouseButton::Left, cx.listener(end_scrub))
        .capture_key_down(cx.listener(|this, e: &KeyDownEvent, w, cx| {
            if this.subtitle_text_input_focused(w, cx) {
                return;
            }
            let k = &e.keystroke;
            if k.key.eq_ignore_ascii_case("escape") {
                this.exit_preview_fullscreen(w, cx);
                cx.stop_propagation();
                return;
            }
            if this.handle_player_key(&e.keystroke, w, cx) {
                cx.stop_propagation();
            }
        }))
        .child(stage)
        .when(open, |row| row.child(inspector(app, window, cx)))
        .into_any_element()
}
type TransportAction = fn(&mut OneAsrApp, &mut Window, &mut Context<OneAsrApp>);

fn transport_btn(
    id: &'static str,
    icon: IconName,
    label: &'static str,
    disabled: bool,
    cx: &mut Context<OneAsrApp>,
    action: TransportAction,
) -> AnyElement {
    btn::icon(id, icon, label)
        .small()
        .disabled(disabled)
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            if this.commit_and_focus_subtitles(window, cx) {
                action(this, window, cx);
            }
        }))
        .into_any_element()
}

fn video_card(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let state = app.style_state();
    let name_line: AnyElement = match state.video.as_ref() {
        Some(video) => {
            let name = video
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| video.path.display().to_string());
            let detail = video
                .duration_sec
                .map(|d| format_clock((d * 1_000.0) as u64))
                .unwrap_or_default();
            div()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .min_w_0()
                .text_size(px(fs::BODY))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_color(ink.fg)
                        .child(name),
                )
                .when(!detail.is_empty(), |el| {
                    el.child(
                        div()
                            .flex_shrink_0()
                            .text_color(ink.muted)
                            .font_features(crate::design::tabular())
                            .child(detail),
                    )
                })
                .into_any_element()
        }
        None => div()
            .text_size(px(fs::BODY))
            .text_color(ink.muted)
            .child(t(L::SE_VIDEO_NONE))
            .into_any_element(),
    };

    let (status_text, status_color) = caps_status_line(app, &ink);
    let status = div()
        .id("se-ffmpeg-status")
        .test_support()
        .flex()
        .items_center()
        .gap(px(space::S1))
        .text_size(px(fs::META))
        .text_color(status_color)
        .child(status_text.to_owned())
        .into_any_element();

    card(
        "se-video-card",
        t(L::SE_VIDEO_TITLE),
        &ink,
        vec![
            name_line,
            div()
                .flex()
                .child(
                    btn::secondary("se-pick-video")
                        .small()
                        .icon(IconName::FolderOpen)
                        .label(t(L::SE_VIDEO_PICK))
                        .accessibility_label(t(L::SE_VIDEO_PICK))
                        .tooltip(t(L::SE_VIDEO_PICK))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.pick_link_video(cx);
                        })),
                )
                .into_any_element(),
            status,
        ],
    )
}

fn caps_status_line(app: &OneAsrApp, ink: &crate::design::Ink) -> (&'static str, Hsla) {
    let ink_hint = ink.muted;
    let state = app.style_state();
    match state.caps {
        CapsState::Unknown => (t(L::SE_VIDEO_HINT), ink_hint),
        CapsState::Checking => (t(L::SE_FFMPEG_CHECKING), ink_hint),
        CapsState::Ready(caps) => {
            if state.ffmpeg_path.is_none() {
                (t(L::SE_FFMPEG_MISSING), ink_hint)
            } else if caps.ready() {
                (t(L::SE_FFMPEG_READY), ink.success)
            } else if !caps.has_ass_filter {
                (t(L::SE_FFMPEG_NO_ASS), ink.warn)
            } else {
                (t(L::SE_FFMPEG_NO_X264), ink.warn)
            }
        }
    }
}

fn preset_swatch(style: &oneasr_core::subtitle::styled::AssStyle) -> AnyElement {
    use crate::app::subtitle_style::hsla_of;
    let base = if style.background_visible() {
        hsla_of(style.background.color)
    } else {
        rgba(0x181c20ff).into()
    };
    let edge = if style.outline_width > 0. && style.outline_color[3] > 0 {
        hsla_of(style.outline_color)
    } else {
        rgba(0xbfc6ceaa).into()
    };
    div()
        .w(px(14.))
        .h(px(14.))
        .rounded(px(3.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(base)
        .border_1()
        .border_color(edge)
        .child(div().size(px(6.)).rounded_full().bg(hsla_of(style.primary)))
        .into_any_element()
}

fn user_preset_rows(
    state: &crate::app::subtitle_style::SubtitleStyleState,
    controls: &crate::app::subtitle_style::StyleControls,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let row = || {
        div()
            .flex()
            .items_center()
            .gap(px(space::S1))
            .h(px(30.))
            .flex_shrink_0()
    };
    let save = t(L::SE_PRESET_SAVE);
    let mut list = div()
        .flex()
        .flex_col()
        .gap(px(space::S1))
        .border_t_1()
        .border_color(ink.border)
        .pt(px(space::S2))
        .flex_shrink_0()
        .child(field_label(&ink, t(L::SE_USER_PRESETS)))
        .child(
            row()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Input::new(controls.preset_name_input()).small()),
                )
                .child(
                    btn::secondary("se-user-preset-save")
                        .small()
                        .icon(IconName::Plus)
                        .label(save)
                        .accessibility_label(save)
                        .tooltip(save)
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.save_current_as_user_preset(window, cx)
                        })),
                ),
        );
    let current = state.user_presets.matched_id(&state.style);
    for preset in state.user_presets.presets() {
        let id = &preset.id;
        let item = if state.renaming_preset_id.as_deref() == Some(id.as_str()) {
            row()
                .child(preset_swatch(&preset.style))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                            if ev.keystroke.key.eq_ignore_ascii_case("escape") {
                                cx.stop_propagation();
                                this.cancel_rename_user_preset(cx);
                                this.subtitle_focus.focus(window, cx);
                            }
                        }))
                        .child(Input::new(controls.preset_rename_input()).small()),
                )
                .child(
                    btn::icon(
                        "se-user-preset-rename-ok",
                        IconName::Check,
                        t(L::SE_PRESET_RENAME_OK),
                    )
                    .small()
                    .on_click(cx.listener(
                        |this, _: &ClickEvent, window, cx| {
                            this.commit_rename_user_preset(window, cx)
                        },
                    )),
                )
                .child(
                    btn::icon(
                        "se-user-preset-rename-cancel",
                        IconName::X,
                        t(L::SE_PRESET_RENAME_CANCEL),
                    )
                    .small()
                    .on_click(cx.listener(
                        |this, _: &ClickEvent, window, cx| {
                            this.cancel_rename_user_preset(cx);
                            this.subtitle_focus.focus(window, cx);
                        },
                    )),
                )
        } else {
            let apply = id.clone();
            let rename = id.clone();
            let delete = id.clone();
            let is_current = current == Some(id.as_str());
            row()
                .child(
                    btn::secondary(ElementId::Name(format!("se-user-preset-{id}").into()))
                        .small()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .child(preset_swatch(&preset.style))
                        .child(div().min_w_0().truncate().child(preset.name.clone()))
                        .accessibility_label(preset.name.clone())
                        .tooltip(preset.name.clone())
                        .selected(is_current)
                        .toggled(is_current)
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.apply_user_style_preset(&apply, window, cx)
                        })),
                )
                .child(
                    btn::icon(
                        ElementId::Name(format!("se-user-preset-rename-{id}").into()),
                        IconName::PenLine,
                        t(L::SE_PRESET_RENAME),
                    )
                    .small()
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, window, cx| {
                            this.begin_rename_user_preset(rename.clone(), window, cx)
                        },
                    )),
                )
                .child(
                    btn::danger_icon(
                        ElementId::Name(format!("se-user-preset-delete-{id}").into()),
                        IconName::Trash,
                        t(L::SE_PRESET_DELETE),
                    )
                    .small()
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            this.delete_user_style_preset(&delete, cx)
                        },
                    )),
                )
        };
        list = list.child(item);
    }
    list.into_any_element()
}

fn scope_bar(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let lang = oneasr_core::i18n::ui_lang();
    let doc = app.subtitle_state();
    let selected = doc.and_then(|s| s.selected);
    let local = app.style_state().edit_scope == StyleEditScope::SelectedCue;
    let label = selected.map_or_else(
        || t(L::SE_SCOPE_CUE).to_owned(),
        |ix| i18n::se_scope_cue(lang, ix + 1),
    );
    let chips = div()
        .flex()
        .gap(px(space::S1))
        .child(
            btn::secondary("se-scope-global")
                .small()
                .child(t(L::SE_SCOPE_GLOBAL))
                .accessibility_label(t(L::SE_SCOPE_GLOBAL))
                .selected(!local)
                .toggled(!local)
                .on_click(cx.listener(|this, _: &ClickEvent, w, cx| {
                    this.set_style_edit_scope(StyleEditScope::Global, w, cx)
                })),
        )
        .child(
            btn::secondary("se-scope-cue")
                .small()
                .child(label.clone())
                .accessibility_label(label)
                .disabled(selected.is_none())
                .selected(local)
                .toggled(local)
                .on_click(cx.listener(|this, _: &ClickEvent, w, cx| {
                    this.set_style_edit_scope(StyleEditScope::SelectedCue, w, cx)
                })),
        );
    let status = if local {
        if doc.and_then(|s| s.doc.cue_style(s.selected?)).is_some() {
            Some(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .min_h(px(26.))
                    .text_size(px(fs::META))
                    .text_color(ink.muted)
                    .child(t(L::SE_CUE_STYLE_CUSTOM))
                    .child(
                        btn::danger_ghost("se-cue-style-clear")
                            .text_color(ink.danger)
                            .small()
                            .icon(IconName::RotateCcw)
                            .label(t(L::SE_CUE_RESET))
                            .accessibility_label(t(L::SE_CUE_RESET))
                            .on_click(cx.listener(|this, _: &ClickEvent, w, cx| {
                                this.clear_selected_cue_style(w, cx)
                            })),
                    )
                    .into_any_element(),
            )
        } else {
            Some(hint_line(&ink, t(L::SE_CUE_INHERITS)))
        }
    } else {
        doc.map(|s| s.doc.cue_style_override_count())
            .filter(|&n| n > 0)
            .map(|n| {
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .min_h(px(26.))
                    .text_size(px(fs::META))
                    .text_color(ink.muted)
                    .child(i18n::se_custom_count(lang, n))
                    .child(
                        btn::danger_ghost("se-cue-style-clear-all")
                            .text_color(ink.danger)
                            .small()
                            .icon(IconName::X)
                            .label(t(L::SE_CUE_CLEAR_ALL))
                            .accessibility_label(t(L::SE_CUE_CLEAR_ALL))
                            .on_click(cx.listener(|this, _: &ClickEvent, w, cx| {
                                this.clear_all_cue_styles(w, cx)
                            })),
                    )
                    .into_any_element()
            })
    };
    div()
        .flex()
        .flex_col()
        .gap(px(space::S1))
        .flex_shrink_0()
        .child(chips)
        .when_some(status, |el, s| el.child(s))
        .into_any_element()
}

fn style_card(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let state = app.style_state();
    let style = &state.style;
    let Some(controls) = state.controls() else {
        return div().into_any_element();
    };

    let mut preset_row = div().flex().flex_wrap().gap(px(space::S1));
    let current = oneasr_core::subtitle::styled::matched_preset_id(style);
    for preset in oneasr_core::subtitle::styled::PRESETS {
        let is_current = current == Some(preset.id);
        let id = preset.id;
        preset_row = preset_row.child(
            btn::secondary(ElementId::Name(format!("se-preset-{id}").into()))
                .small()
                .child(preset_swatch(&(preset.style)()))
                .child(i18n::se_preset_label(id))
                .accessibility_label(i18n::se_preset_label(id))
                .tooltip(i18n::se_preset_label(id))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.apply_style_preset(id, window, cx);
                }))
                .selected(is_current)
                .toggled(is_current),
        );
    }

    let reset = t(L::SE_STYLE_RESET);
    let reset_disabled = style == &oneasr_core::subtitle::styled::AssStyle::default();
    preset_row = preset_row.child(
        btn::danger_ghost("se-style-reset")
            .small()
            .icon(IconName::RotateCcw)
            .label(reset)
            .accessibility_label(reset)
            .tooltip(reset)
            .disabled(reset_disabled)
            .when(!reset_disabled, |b| b.text_color(ink.danger))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.reset_style_to_default(window, cx);
            })),
    );

    let font_row = div()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(Input::new(controls.font_input())),
        )
        .child(font_menu_button(app, cx));

    let bg_on = style.background.enabled;
    let mut children: Vec<AnyElement> = vec![
        scope_bar(app, cx),
        preset_row.into_any_element(),
        user_preset_rows(state, controls, cx),
        field_label(&ink, t(L::SE_FONT)),
        font_row.into_any_element(),
        hint_line(&ink, t(L::SE_FONT_HINT)),
        slider_row(
            app,
            StyleSliderKind::FontSize,
            t(L::SE_FONT_SIZE),
            &format!("{}", style.font_size.round() as i64),
            false,
            cx,
        ),
        color_row(app, StyleColorKind::Primary, t(L::SE_TEXT_COLOR), cx),
        color_row(app, StyleColorKind::Outline, t(L::SE_OUTLINE_COLOR), cx),
        slider_row(
            app,
            StyleSliderKind::OutlineWidth,
            t(L::SE_OUTLINE_WIDTH),
            &format!("{:.1}", style.outline_width),
            false,
            cx,
        ),
        slider_row(
            app,
            StyleSliderKind::Shadow,
            t(L::SE_SHADOW),
            &format!("{:.1}", style.shadow),
            false,
            cx,
        ),
        color_row(app, StyleColorKind::Shadow, t(L::SE_SHADOW_COLOR), cx),
        toggle_row(app, StyleToggleKind::Bold, t(L::SE_BOLD), style.bold, cx),
        toggle_row(
            app,
            StyleToggleKind::Italic,
            t(L::SE_ITALIC),
            style.italic,
            cx,
        ),
        toggle_row(
            app,
            StyleToggleKind::Underline,
            t(L::SE_UNDERLINE),
            style.underline,
            cx,
        ),
        toggle_row(
            app,
            StyleToggleKind::Background,
            t(L::SE_BG_ENABLE),
            bg_on,
            cx,
        ),
    ];
    if bg_on {
        children.push(color_row(
            app,
            StyleColorKind::Background,
            t(L::SE_BG_COLOR),
            cx,
        ));
        children.push(slider_row(
            app,
            StyleSliderKind::Opacity,
            t(L::SE_BG_OPACITY),
            &format!(
                "{:.0}%",
                crate::app::subtitle_style::opacity_pct(style.background.color[3])
            ),
            false,
            cx,
        ));
        children.push(slider_row(
            app,
            StyleSliderKind::PaddingX,
            t(L::SE_PAD_X),
            &format!("{}", style.background.padding_x.round() as i64),
            false,
            cx,
        ));
        children.push(slider_row(
            app,
            StyleSliderKind::PaddingY,
            t(L::SE_PAD_Y),
            &format!("{}", style.background.padding_y.round() as i64),
            false,
            cx,
        ));
        children.push(slider_row(
            app,
            StyleSliderKind::Radius,
            t(L::SE_RADIUS),
            &format!("{}", style.background.radius.round() as i64),
            false,
            cx,
        ));
    }
    let divider = || {
        div()
            .w_full()
            .h(px(1.))
            .flex_shrink_0()
            .bg(ink.border)
            .into_any_element()
    };
    children.push(divider());
    children.push(toggle_row(
        app,
        StyleToggleKind::Karaoke,
        t(L::SE_KARAOKE_ENABLE),
        style.karaoke_enabled,
        cx,
    ));
    if style.karaoke_enabled {
        children.push(color_row(
            app,
            StyleColorKind::Karaoke,
            t(L::SE_KARAOKE_COLOR),
            cx,
        ));
    }
    children.push(divider());
    children.push(field_label(&ink, t(L::SE_ANIMATION)));
    let mut chips = div().flex().gap(px(space::S1));
    use oneasr_core::subtitle::styled::AssAnimation;
    for anim in AssAnimation::ALL {
        let label = t(match anim {
            AssAnimation::None => L::SE_ANIM_NONE,
            AssAnimation::Fade => L::SE_ANIM_FADE,
            AssAnimation::Pop => L::SE_ANIM_POP,
        });
        let is_cur = style.animation == anim;
        chips = chips.child(
            btn::secondary(ElementId::Name(format!("se-anim-{}", anim.id()).into()))
                .small()
                .child(label)
                .accessibility_label(label)
                .selected(is_cur)
                .toggled(is_cur)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.set_style_animation(anim, cx)
                })),
        );
    }
    children.push(chips.into_any_element());
    children.push(slider_row(
        app,
        StyleSliderKind::AnimationMs,
        t(L::SE_ANIM_DURATION),
        &format!("{} ms", style.animation_ms),
        style.animation == AssAnimation::None,
        cx,
    ));
    children.push(divider());
    children.push(field_label(&ink, t(L::SE_ALIGN)));
    children.push(alignment_grid(app, cx));
    for (kind, label, margin) in [
        (StyleSliderKind::MarginH, L::SE_MARGIN_H, style.margin_h),
        (StyleSliderKind::MarginV, L::SE_MARGIN_V, style.margin_v),
    ] {
        children.push(slider_row(
            app,
            kind,
            t(label),
            &format!("{margin:.0}"),
            false,
            cx,
        ));
    }
    card("se-style-card", t(L::SE_STYLE_TITLE), &ink, children)
}

fn font_menu_button(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let fonts: Vec<String> = app.style_state().system_fonts.clone();
    let needle = app
        .style_state()
        .style
        .font_name
        .trim()
        .to_ascii_lowercase();
    let filtered: Vec<String> = if needle.is_empty() {
        fonts
    } else {
        fonts
            .into_iter()
            .filter(|name| name.to_ascii_lowercase().contains(&needle))
            .collect()
    };
    let open_label = t(L::SE_OPEN_FONTS);
    // 处理器在菜单闭包外先建好（闭包里没有 app 的 cx，借不到监听器）。
    let items: Vec<(String, MenuHandler)> = filtered
        .into_iter()
        .map(|name| {
            let chosen = name.clone();
            let handler: MenuHandler =
                Rc::new(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.set_style_font(chosen.clone(), window, cx);
                }));
            (name, handler)
        })
        .collect();
    let button = btn::secondary("se-font-menu")
        .small()
        .accessibility_label(open_label)
        .tooltip(open_label);
    crate::ui::dropdown_button(&ink, button)
        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
            let mut menu = menu.max_h(px(360.)).min_w(px(200.));
            if items.is_empty() {
                return menu.item(OneAsrMenuItem::new(open_label).disabled(true));
            }
            for (name, handler) in &items {
                let handler = handler.clone();
                menu = menu.item(
                    OneAsrMenuItem::new(name.clone()).on_click(move |e, w, c| (*handler)(e, w, c)),
                );
            }
            menu
        })
        .into_any_element()
}

fn field_label(ink: &crate::design::Ink, text: &'static str) -> AnyElement {
    div()
        .text_size(px(fs::META))
        .text_color(ink.muted)
        .child(text.to_owned())
        .into_any_element()
}

fn hint_line(ink: &crate::design::Ink, text: &'static str) -> AnyElement {
    div()
        .text_size(px(fs::META))
        .text_color(ink.faint)
        .child(text.to_owned())
        .into_any_element()
}

fn slider_row(
    app: &OneAsrApp,
    kind: StyleSliderKind,
    label: &'static str,
    value_text: &str,
    disabled: bool,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let Some(controls) = app.style_state().controls() else {
        return div().into_any_element();
    };
    div()
        .id(ElementId::Name(
            format!("se-slider-{}", slider_name(kind)).into(),
        ))
        .test_support()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(1.0))
        .when(disabled, |el| el.opacity(0.45))
        .child(
            div()
                .flex()
                .items_baseline()
                .justify_between()
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .child(label.to_owned()),
                )
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.faint)
                        .font_features(crate::design::tabular())
                        .child(value_text.to_owned()),
                ),
        )
        .child(
            Slider::new(controls.slider(kind))
                .disabled(disabled)
                .accessibility_label(label),
        )
        .into_any_element()
}

fn slider_name(kind: StyleSliderKind) -> &'static str {
    match kind {
        StyleSliderKind::FontSize => "font-size",
        StyleSliderKind::OutlineWidth => "outline-width",
        StyleSliderKind::Shadow => "shadow",
        StyleSliderKind::MarginH => "margin-h",
        StyleSliderKind::MarginV => "margin-v",
        StyleSliderKind::PaddingX => "pad-x",
        StyleSliderKind::AnimationMs => "anim-ms",
        StyleSliderKind::PaddingY => "pad-y",
        StyleSliderKind::Radius => "radius",
        StyleSliderKind::Opacity => "opacity",
    }
}

fn color_row(
    app: &OneAsrApp,
    kind: StyleColorKind,
    label: &'static str,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let Some(controls) = app.style_state().controls() else {
        return div().into_any_element();
    };
    div()
        .id(match kind {
            StyleColorKind::Primary => "se-color-primary",
            StyleColorKind::Outline => "se-color-outline",
            StyleColorKind::Shadow => "se-color-shadow",
            StyleColorKind::Karaoke => "se-color-karaoke",
            StyleColorKind::Background => "se-color-background",
        })
        .test_support()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(space::S2))
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .child(label.to_owned()),
        )
        .child(
            ColorPicker::new(controls.picker(kind))
                .small()
                .accessibility_label(label),
        )
        .into_any_element()
}

fn toggle_row(
    app: &OneAsrApp,
    which: StyleToggleKind,
    label: &'static str,
    checked: bool,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let _ = app;
    let ink = ink(cx);
    let id = match which {
        StyleToggleKind::Karaoke => "se-toggle-karaoke",
        StyleToggleKind::Background => "se-toggle-bg",
        StyleToggleKind::Bold => "se-toggle-bold",
        StyleToggleKind::Italic => "se-toggle-italic",
        StyleToggleKind::Underline => "se-toggle-underline",
    };
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(space::S2))
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .child(label.to_owned()),
        )
        .child(
            Switch::new(ElementId::Name(id.into()))
                .checked(checked)
                .accessibility_label(label)
                .on_change(cx.listener(move |this, on: &bool, _, cx| {
                    this.set_style_toggle(which, *on, cx);
                })),
        )
        .into_any_element()
}

fn alignment_grid(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let current = app.style_state().style.alignment;
    let mut rows = Vec::new();
    for row in 0..3u8 {
        let mut cells = Vec::new();
        for col in 0..3u8 {
            // ALL 的顺序是上中下三行、每行左中右（见 core 的 ALL 定义）。
            let alignment =
                oneasr_core::subtitle::styled::AssAlignment::ALL[(row * 3 + col) as usize];
            let selected = alignment == current;
            let h = alignment.horizontal();
            let v = alignment.vertical();
            let cell = div()
                .id(ElementId::Name(
                    format!("se-align-{}", alignment.code()).into(),
                ))
                .test_support()
                .w(px(34.0))
                .h(px(26.0))
                .p(px(4.0))
                .flex()
                .map(|el| match v {
                    0 => el.items_start(),
                    1 => el.items_center(),
                    _ => el.items_end(),
                })
                .map(|el| match h {
                    0 => el.justify_start(),
                    1 => el.justify_center(),
                    _ => el.justify_end(),
                })
                .rounded(px(radius::CONTROL))
                .border_1()
                .border_color(if selected { ink.accent } else { ink.border })
                .bg(if selected {
                    ink.accent_soft
                } else {
                    ink.surface
                })
                .role(Role::Button)
                .aria_selected(selected)
                .when(!selected, |el| {
                    el.hover(|s| s.bg(ink.hover).border_color(ink.control))
                })
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.set_style_alignment(alignment, cx);
                }))
                .child(
                    div()
                        .w(px(10.0))
                        .h(px(4.0))
                        .rounded(px(2.0))
                        .bg(if selected { ink.accent } else { ink.faint }),
                );
            cells.push(cell.into_any_element());
        }
        rows.push(
            div()
                .flex()
                .gap(px(space::S1))
                .children(cells)
                .into_any_element(),
        );
    }
    let aria = t(L::SE_ALIGN);
    div()
        .id("se-align-grid")
        .test_support()
        .role(Role::Group)
        .aria_label(aria)
        .flex()
        .flex_col()
        .gap(px(space::S1))
        .children(rows)
        .into_any_element()
}

fn sample_card(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let state = app.style_state();
    let style = &state.style;
    let sample_text = sample_text_at(app);
    // 样例按面板尺度缩：字号/内边距/圆角同 AssStyle 的四分之一，
    // 盒子宽高由 GPUI 布局量文本真实测得（不是拿字符数冒充）。
    let metrics = super::subtitle_overlay::scaled_metrics(style, 0.25);
    let text_el = super::subtitle_overlay::styled_text_layers(style, &sample_text, metrics)
        .child(div().relative().child(sample_text));
    let sample_box = div()
        .id("se-sample-box")
        .test_support()
        .max_w(px(252.0))
        .when(style.background_visible(), |el| {
            el.px(px(metrics.padding_x))
                .py(px(metrics.padding_y))
                .rounded(px(metrics.radius))
                .bg(crate::app::subtitle_style::hsla_of(style.background.color))
        })
        .child(text_el);

    // 舞台层按横向对齐摆盒（左/中/右），盒子宽高由布局量文本得来。
    let stage = div()
        .id("se-sample-stage")
        .test_support()
        .w_full()
        .flex()
        .when(style.alignment.horizontal() == 0, |this| this.items_start())
        .when(style.alignment.horizontal() == 2, |this| this.items_end())
        .when(style.alignment.horizontal() == 1, |this| {
            this.items_center()
        })
        .child(sample_box)
        .into_any_element();

    card("se-sample-card", t(L::SE_SAMPLE), &ink, vec![stage])
}

fn sample_text_at(app: &OneAsrApp) -> String {
    let state = app.style_state();
    let position = state.position_ms;
    if let Some(doc) = app.subtitle_state() {
        if state.edit_scope == StyleEditScope::SelectedCue
            && let Some(cue) = doc.selected.and_then(|ix| doc.doc.get(ix))
            && !cue.text.trim().is_empty()
        {
            return cue.text.clone();
        }
        let ix = cue_ix_at(doc.doc.cues(), position).or(doc.selected);
        if let Some(ix) = ix
            && let Some(cue) = doc.doc.get(ix)
            && !cue.text.trim().is_empty()
        {
            return cue.text.clone();
        }
        if let Some(cue) = doc.doc.cues().iter().find(|c| !c.text.trim().is_empty()) {
            return cue.text.clone();
        }
    }
    t(L::SE_SAMPLE).to_owned()
}

fn output_card(
    app: &OneAsrApp,
    has_doc: bool,
    burn_reason: Option<&'static str>,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let state = app.style_state();
    let burning = state.burn.is_some();

    let styled_export = btn::secondary("se-export-styled")
        .small()
        .icon(IconName::Download)
        .label(t(L::SE_EXPORT_STYLED))
        .accessibility_label(t(L::SE_EXPORT_STYLED))
        .tooltip(t(L::SE_EXPORT_STYLED))
        .disabled(!has_doc)
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            this.pick_styled_ass_export(cx);
        }));

    let mut children: Vec<AnyElement> = vec![styled_export.into_any_element()];

    if burning {
        let out_name = state
            .burn
            .as_ref()
            .and_then(|run| run.output.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        children.push(
            div()
                .flex()
                .flex_col()
                .gap(px(space::S1))
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.warn)
                        .child(format!("{} · {}", t(L::SE_BURN_RUNNING), out_name)),
                )
                .child(
                    btn::danger_ghost("se-burn-cancel")
                        .small()
                        .icon(IconName::X)
                        .label(t(L::SE_BURN_CANCEL))
                        .accessibility_label(t(L::SE_BURN_CANCEL))
                        .tooltip(t(L::SE_BURN_CANCEL))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.cancel_burn(cx);
                        })),
                )
                .into_any_element(),
        );
    } else {
        let can_burn = burn_reason.is_none() && has_doc;
        let tooltip = burn_reason.unwrap_or(t(L::SE_BURN));
        children.push(
            btn::primary("se-burn")
                .small()
                .icon(IconName::Clapperboard)
                .label(t(L::SE_BURN))
                .accessibility_label(t(L::SE_BURN))
                .tooltip(tooltip)
                .disabled(!can_burn)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.pick_burn_output(cx);
                }))
                .into_any_element(),
        );
        if let Some(reason) = burn_reason {
            children.push(hint_line(&ink, reason));
        }
    }
    card("se-output-card", t(L::SE_EXPORT), &ink, children)
}

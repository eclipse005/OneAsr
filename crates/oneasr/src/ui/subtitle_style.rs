//! 字幕页右侧检查器：样式编辑 + 视频预览/压制。
//!
//! 布局是纯加法：`subtitle_edit::render` 在条目表右边多挂这一列，开关收起
//! 时整列不在场（列表恢复全宽）。控件实体与状态推进都在
//! `app::subtitle_style`，本文件只画：取值从状态读，动作经 `cx.listener`
//! 调状态层的方法，不在这里复制规则。

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::Scrollbar;
use gpui_kit::component::color_picker::ColorPicker;
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::slider::Slider;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable, Icon, Selectable as _, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::app::subtitle_style::{
    CapsState, StyleColorKind, StyleSliderKind, cue_ix_at, format_clock,
};
use crate::design::ink;
use crate::design::tokens::{fs, radius, space};
use crate::i18n::{self, L, t};
use crate::ui::MenuHandler;
use crate::ui::btn;

pub(crate) const PANEL_W: f32 = 300.0;

pub fn inspector(app: &OneAsrApp, window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let state = app.style_state();
    if state.controls().is_none() {
        return div().into_any_element();
    }
    let has_doc = app.subtitle_state().is_some();
    let burn_reason = app.burn_block_reason();

    let header = div()
        .id("se-inspector-header")
        .test_support()
        .w_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_between()
        .px(px(space::S3))
        .py(px(space::S2))
        .border_b_1()
        .border_color(ink.border)
        .child(
            div()
                .text_size(px(fs::BODY))
                .font_weight(FontWeight(600.0))
                .text_color(ink.fg)
                .child(t(L::SE_STYLE_TITLE)),
        )
        .child(
            btn::ghost("se-inspector-close")
                .small()
                .icon(IconName::X)
                .accessibility_label(t(L::SE_STYLE_TOGGLE))
                .tooltip(t(L::SE_STYLE_TOGGLE))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.toggle_style_inspector(window, cx);
                })),
        );

    let body = div()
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
                .p(px(space::S3))
                .track_scroll(&state.scroll)
                .overflow_y_scroll()
                .when(state.video.is_some(), |el| el.child(video_card(app, cx)))
                .child(style_card(app, cx))
                .child(sample_card(app, cx))
                .child(output_card(app, has_doc, burn_reason, cx)),
        )
        .child(Scrollbar::vertical(&state.scroll));

    div()
        .id("se-inspector")
        .test_support()
        .when(f32::from(window.viewport_size().width) >= 1430., |el| {
            el.w(px(PANEL_W))
        })
        .when(f32::from(window.viewport_size().width) < 1430., |el| {
            el.flex_1()
        })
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

pub(super) fn preview(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let state = app.style_state();
    let duration_ms = app.transport_duration();
    let name = state
        .video
        .as_ref()
        .and_then(|v| v.path.file_name())
        .map(|n| n.to_string_lossy().into_owned());
    let style = &state.style;
    let now = state.position_ms;
    let active = app.subtitle_state().and_then(|doc| {
        doc.doc
            .cues()
            .iter()
            .find(|c| c.start_ms <= now && now < c.end_ms)
    });
    let stage = div()
        .id("se-preview-frame")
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
    // 无 libass 只有普通帧时：画面照播，但必须明示是降级——样式没有被
    // 烧进帧里，不能让用户误以为预览即压制效果。absolute 角标不占布局。
    let plain_only = app
        .burn_caps()
        .is_some_and(|caps| caps.can_preview_plain() && !caps.has_ass_filter);
    let stage = if let Some(frame) = state.frame_image.clone() {
        stage
            .child(
                img(ImageSource::Render(frame))
                    .object_fit(ObjectFit::Contain)
                    .size_full(),
            )
            .when(plain_only, |el| {
                el.child(
                    div()
                        .id("se-preview-plain-note")
                        .test_support()
                        .absolute()
                        .top(px(space::S2))
                        .left(px(space::S2))
                        .px(px(space::S2))
                        .py(px(space::S1))
                        .rounded(px(radius::CONTROL))
                        .bg(black().alpha(0.65))
                        .text_size(px(fs::META))
                        .text_color(white().alpha(0.9))
                        .child(t(L::SE_FFMPEG_NO_ASS)),
                )
            })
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
        } else if app.burn_caps().is_some_and(|caps| !caps.has_ass_filter) {
            // 普通帧预览中：点名缺 libass，样式未渲染（见画面角标）。
            t(L::SE_FFMPEG_NO_ASS)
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
            .when_some(active, |el, cue| {
                el.child(
                    div()
                        .max_w(relative(0.94))
                        .px(px(style.background.padding_x * 0.3))
                        .py(px(style.background.padding_y * 0.3))
                        .rounded(px(style.background.radius * 0.3))
                        .when(style.background_visible(), |el| {
                            el.bg(crate::app::subtitle_style::hsla_of(style.background.color))
                        })
                        .text_size(px((style.font_size * 0.32).clamp(13., 38.)))
                        .text_color(crate::app::subtitle_style::hsla_of(style.primary))
                        .font_family(style.font_name.clone())
                        // 无视频时预览文本与有视频(libass)同规则：卡拉OK逐字高亮，
                        // 普通条目不估算进度。
                        .child(
                            StyledText::new(cue.text.clone()).with_highlights(
                                app.subtitle_state()
                                    .and_then(|doc| doc.highlight_ranges(cue, now))
                                    .map(|(sung, current)| {
                                        let mut out = Vec::new();
                                        if !sung.is_empty() {
                                            out.push((
                                                sung,
                                                HighlightStyle {
                                                    // 深色背景上 warn 太暗：亮黄与左侧 libass 已唱同色。
                                                    color: Some(yellow()),
                                                    font_weight: Some(FontWeight(700.)),
                                                    ..Default::default()
                                                },
                                            ));
                                        }
                                        if let Some(current) = current {
                                            out.push((
                                                current,
                                                HighlightStyle {
                                                    background_color: Some(white().alpha(0.25)),
                                                    ..Default::default()
                                                },
                                            ));
                                        }
                                        out
                                    })
                                    .unwrap_or_default(),
                            ),
                        ),
                )
            })
    };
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
            btn::ghost("se-loop-cue")
                .small()
                .icon(IconName::Repeat1)
                .accessibility_label(loop_tip)
                .tooltip(loop_tip)
                .disabled(duration_ms == 0)
                .toggled(state.timeline.loop_cue)
                .selected(state.timeline.loop_cue)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_loop_cue(cx))),
        )
        .child(
            btn::ghost("se-speed-toggle")
                .small()
                .w(px(48.))
                .font_features(crate::design::tabular())
                .label(speed_label)
                .accessibility_label(speed_aria)
                .tooltip(t(L::SE_PLAYBACK_SPEED))
                .disabled(duration_ms == 0)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.cycle_playback_speed(cx))),
        )
        .child(
            div()
                .on_scroll(cx.listener(move |this, e: &ScrollEvent, _, cx| {
                    if duration_ms > 0 {
                        let dy = f32::from(e.delta.pixel_delta(px(24.)).y);
                        this.set_playback_volume(
                            this.subtitle_style.audio.volume() + dy / 480.,
                            cx,
                        );
                        cx.stop_propagation();
                    }
                }))
                .child(
                    btn::ghost("se-mute-toggle")
                        .small()
                        .icon(if muted {
                            IconName::VolumeX
                        } else {
                            IconName::Volume2
                        })
                        .accessibility_label(mute_tip)
                        .tooltip(mute_tip)
                        .disabled(duration_ms == 0)
                        .toggled(muted)
                        .selected(muted)
                        .on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.toggle_playback_mute(cx)
                            }),
                        ),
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
        .child(stage)
        .child(transport)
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
    btn::ghost(id)
        .small()
        .icon(icon)
        .accessibility_label(label)
        .tooltip(label)
        .disabled(disabled)
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| action(this, window, cx)))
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
                .map(|d| format!(" · {}", format_clock((d * 1_000.0) as u64)))
                .unwrap_or_default();
            div()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(fs::BODY))
                .text_color(ink.fg)
                .child(format!("{name}{detail}"))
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

fn style_card(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let state = app.style_state();
    let style = &state.style;
    let Some(controls) = state.controls() else {
        return div().into_any_element();
    };

    let mut preset_row = div().flex().flex_wrap().gap(px(space::S1));
    for preset in oneasr_core::subtitle::styled::PRESETS {
        let is_current = preset_by_id_style(preset.id) == Some(style.clone());
        let id = preset.id;
        preset_row = preset_row.child(
            btn::secondary(ElementId::Name(format!("se-preset-{id}").into()))
                .small()
                .label(i18n::se_preset_label(id))
                .accessibility_label(i18n::se_preset_label(id))
                .tooltip(i18n::se_preset_label(id))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.apply_style_preset(id, window, cx);
                }))
                .when(is_current, |btn| btn),
        );
    }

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
        preset_row.into_any_element(),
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
        toggle_row(app, 1, t(L::SE_BOLD), style.bold, cx),
        toggle_row(app, 2, t(L::SE_ITALIC), style.italic, cx),
        toggle_row(app, 0, t(L::SE_BG_ENABLE), bg_on, cx),
    ];
    if bg_on {
        children.push(color_row(
            app,
            StyleColorKind::Background,
            t(L::SE_BG_COLOR),
            cx,
        ));
    }
    children.push(slider_row(
        app,
        StyleSliderKind::Opacity,
        t(L::SE_BG_OPACITY),
        &format!(
            "{:.0}%",
            crate::app::subtitle_style::opacity_pct(style.background.color[3])
        ),
        !bg_on,
        cx,
    ));
    children.push(slider_row(
        app,
        StyleSliderKind::PaddingX,
        t(L::SE_PAD_X),
        &format!("{}", style.background.padding_x.round() as i64),
        !bg_on,
        cx,
    ));
    children.push(slider_row(
        app,
        StyleSliderKind::PaddingY,
        t(L::SE_PAD_Y),
        &format!("{}", style.background.padding_y.round() as i64),
        !bg_on,
        cx,
    ));
    children.push(slider_row(
        app,
        StyleSliderKind::Radius,
        t(L::SE_RADIUS),
        &format!("{}", style.background.radius.round() as i64),
        !bg_on,
        cx,
    ));
    children.push(field_label(&ink, t(L::SE_ALIGN)));
    children.push(alignment_grid(app, cx));
    card("se-style-card", t(L::SE_STYLE_TITLE), &ink, children)
}

fn preset_by_id_style(id: &str) -> Option<oneasr_core::subtitle::styled::AssStyle> {
    oneasr_core::subtitle::styled::preset_by_id(id)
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
        .icon(IconName::ChevronDown)
        .accessibility_label(open_label)
        .tooltip(open_label);
    crate::ui::dropdown_button(&ink, button)
        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
            let mut menu = menu;
            if items.is_empty() {
                return menu.item(PopupMenuItem::new(open_label).disabled(true));
            }
            for (name, handler) in &items {
                let handler = handler.clone();
                menu = menu.item(
                    PopupMenuItem::new(name.clone()).on_click(move |e, w, c| (*handler)(e, w, c)),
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
        StyleSliderKind::PaddingX => "pad-x",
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
    which: u8,
    label: &'static str,
    checked: bool,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let _ = app;
    let ink = ink(cx);
    let id = match which {
        0 => "se-toggle-bg",
        1 => "se-toggle-bold",
        _ => "se-toggle-italic",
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
            let justify = match col {
                0 => "justify-start",
                1 => "justify-center",
                _ => "justify-end",
            };
            let _ = (h, v, justify);
            let cell = div()
                .id(ElementId::Name(
                    format!("se-align-{}", alignment.code()).into(),
                ))
                .test_support()
                .w(px(34.0))
                .h(px(26.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(radius::CONTROL))
                .border_1()
                .border_color(if selected { ink.accent } else { ink.border })
                .bg(if selected {
                    ink.accent_soft
                } else {
                    ink.surface
                })
                .cursor_pointer()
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
    let font_px = (style.font_size / 4.0).clamp(11.0, 40.0);
    let pad_x = (style.background.padding_x / 4.0).clamp(2.0, 24.0);
    let pad_y = (style.background.padding_y / 4.0).clamp(1.0, 12.0);
    let rad = (style.background.radius / 4.0).clamp(0.0, 12.0);
    let bg: Option<Hsla> = if style.background_visible() {
        Some(crate::app::subtitle_style::hsla_of(style.background.color))
    } else {
        None
    };
    let fg = crate::app::subtitle_style::hsla_of(style.primary);

    let mut text_el = div()
        .font_family(style.font_name.clone())
        .text_size(px(font_px))
        .text_color(fg)
        .child(sample_text);
    if style.bold {
        text_el = text_el.font_weight(FontWeight(700.0));
    }
    if style.italic {
        text_el = text_el.italic();
    }
    let mut sample_box = div()
        .id("se-sample-box")
        .test_support()
        .max_w(px(252.0))
        .px(px(pad_x))
        .py(px(pad_y))
        .rounded(px(rad))
        .child(text_el);
    if let Some(color) = bg {
        sample_box = sample_box.bg(color);
    }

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
                    btn::ghost("se-burn-cancel")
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

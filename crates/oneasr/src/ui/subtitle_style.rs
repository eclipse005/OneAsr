//! 字幕页右侧检查器：样式编辑 + 视频预览/压制。
//!
//! 布局是纯加法：`subtitle_edit::render` 在条目表右边多挂这一列，开关收起
//! 时整列不在场（列表恢复全宽）。控件实体与状态推进都在
//! `app::subtitle_style`，本文件只画：取值从状态读，动作经 `cx.listener`
//! 调状态层的方法，不在这里复制规则。

use std::collections::HashSet;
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
    CapsState, StyleColorKind, StyleSliderKind, StyleToggleKind, format_transport_clock,
    fullscreen_scrub_ms,
};
use crate::design::tokens::{fs, radius, size, space};
use crate::design::{ink, motion};
use crate::i18n::{self, L, t};
use crate::ui::MenuHandler;
use crate::ui::btn;
use oneasr_core::i18n::{UiLang, ui_lang};

pub(crate) const PANEL_W: f32 = 300.0;
/// 全屏预览底部进度条行高（倍速浮层要避开它）。
const FULLSCREEN_SCRUBBER_H: f32 = 22.0;
/// 播控栏行高（倍速浮层按控件垂直居中算抬升量）。
const TRANSPORT_ROW_H: f32 = 42.0;

/// 小图标按钮走 kit `Size::Small` 的 `size_6`（1.5rem）。默认 rem 16 → 24。
const TRANSPORT_ICON: f32 = 24.0;
/// `se-speed-toggle` 显式宽度。
const TRANSPORT_SPEED: f32 = 70.0;
/// Segoe UI 12px（META）GenericTypographic 实测后再留余量给 tabular 与整形：
/// `10:00.000 / 10:00` 实测 90.2，预算 100；
/// `120:00 / 120:00` 实测 81.1，预算 84（两位数 `10:00 / 10:00` 实测 68.2）。
const CLOCK_WITH_MILLIS: f32 = 100.0;
const CLOCK_SHORT: f32 = 84.0;
/// 检查器打开时预览列的下限。再窄，紧凑播控（去掉 ±5 秒、去掉毫秒）就贴不住。
const PREVIEW_FLOOR: f32 = 350.0;
/// 中文 1360（侧栏 124、内容 1236）扣掉检查器后的预览+列表预算。
/// 更宽时从这里把多出来的宽度按斜率分给预览：英文 1600 约 446，
/// 中文 1600 约落到内容宽的 1/3。
const PREVIEW_GROW_ORIGIN: f32 = 936.0;
const PREVIEW_GROW_NUM: f32 = 96.0;
const PREVIEW_GROW_DEN: f32 = 168.0;
/// 列表窄于这个值就收起「字数/词数」列，把宽度还给正文。
const LIST_FULL_MIN: f32 = 580.0;
/// 三栏还成立时，紧凑列表至少要留下约 230px 正文（固定列 284 + 230）。
const LIST_COMPACT_MIN: f32 = 514.0;
/// 检查器关掉时预览占内容宽的比例（原先的 `relative(0.44)`，只留这一处）。
const PREVIEW_SHARE: f32 = 0.44;

/// 播控栏在当前形态下的最小宽度：图标、倍速、内边距、间距，加上时钟预算。
/// `compact_transport` 去掉 ±5 秒；`compact_clock` 再去掉毫秒。
pub(crate) fn transport_min_px(compact_transport: bool, compact_clock: bool) -> f32 {
    let icons = if compact_transport { 6.0 } else { 8.0 };
    let children = icons + 2.0;
    let gaps = (children - 1.0) * space::S1;
    let clock = if compact_clock {
        CLOCK_SHORT
    } else {
        CLOCK_WITH_MILLIS
    };
    icons * TRANSPORT_ICON + TRANSPORT_SPEED + space::S3 * 2.0 + gaps + clock
}

/// 字幕编辑器正文那一行的几何。预览、条目表、检查器、播控和行高估算都读它。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SubtitleBodyLayout {
    pub content_w: f32,
    pub show_list: bool,
    pub inspector_fixed: bool,
    pub preview_w: f32,
    pub list_w: f32,
    pub compact_transport: bool,
    pub compact_clock: bool,
    pub compact_list: bool,
}

/// `sidebar_w` 用 `chrome::settled_sidebar_width`（与左栏同一条规则，含手动收起）。
/// 内容宽 = 窗口宽 − 侧栏。三栏要同时装下检查器、预览下限和紧凑列表，
/// 中英 1360 都过线，1024 及更窄退回「预览 + 检查器」。
pub(crate) fn body_layout(
    viewport_w: f32,
    sidebar_w: f32,
    inspector_open: bool,
    fullscreen_preview: bool,
) -> SubtitleBodyLayout {
    let content_w = (viewport_w - sidebar_w).max(0.0);
    let three_min = PANEL_W + PREVIEW_FLOOR + LIST_COMPACT_MIN;
    let three = inspector_open && content_w >= three_min;
    // 全屏预览盖住整窗，检查器仍钉在 300；普通窄窗才让检查器跟预览对半挤。
    let inspector_fixed = fullscreen_preview || three;
    let (preview_w, list_w, show_list) = if !inspector_open {
        let preview_w = content_w * PREVIEW_SHARE;
        (preview_w, (content_w - preview_w).max(0.0), true)
    } else if three {
        let pair = (content_w - PANEL_W).max(0.0);
        let grown = PREVIEW_FLOOR
            + (pair - PREVIEW_GROW_ORIGIN).max(0.0) * PREVIEW_GROW_NUM / PREVIEW_GROW_DEN;
        let cap = (pair - LIST_COMPACT_MIN).max(0.0);
        let preview_w = grown.min(cap).min(pair).max(0.0);
        (preview_w, (pair - preview_w).max(0.0), true)
    } else {
        (content_w * PREVIEW_SHARE, 0.0, false)
    };
    let full_min = transport_min_px(false, false);
    let millis_min = transport_min_px(true, false);
    let compact_transport = preview_w < full_min;
    let compact_clock = compact_transport && preview_w < millis_min;
    let compact_list = show_list && list_w < LIST_FULL_MIN;
    SubtitleBodyLayout {
        content_w,
        show_list,
        inspector_fixed,
        preview_w,
        list_w,
        compact_transport,
        compact_clock,
        compact_list,
    }
}

pub(crate) fn editor_body_layout(app: &OneAsrApp, window: &Window) -> SubtitleBodyLayout {
    settled_body_layout(app, window, app.style_state().inspector_open)
}

/// `inspector_open` 单独传入：空文档那一屏不挂检查器，宽度按关闭来算。
pub(crate) fn settled_body_layout(
    app: &OneAsrApp,
    window: &Window,
    inspector_open: bool,
) -> SubtitleBodyLayout {
    let viewport_w = f32::from(window.viewport_size().width);
    body_layout(
        viewport_w,
        super::chrome::settled_sidebar_width(viewport_w, app.sidebar_collapsed, ui_lang()),
        inspector_open,
        app.style_state().fullscreen_preview,
    )
}

/// 检查器开合的存在感采样：离场期间仍保持挂载（调用方用绝对定位覆盖层
/// 避免挤压布局），进度用于透明度。返回 `(should_render, opacity)`。
pub(crate) fn inspector_presence(
    app: &OneAsrApp,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> (bool, f32) {
    let sample = motion::presence_sample(
        "se-inspector-presence",
        app.style_state().inspector_open,
        cx.theme().motion_tokens().duration_fast,
        window,
        cx,
    );
    let enter = motion::inspector_opacity("se-inspector", 1, window, cx);
    (
        sample.should_render(),
        sample.progress.clamp(0.0, 1.0) * enter,
    )
}

pub fn inspector(
    app: &OneAsrApp,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
    fixed: bool,
    opacity: f32,
) -> AnyElement {
    let ink = ink(cx);
    let state = app.style_state();
    let Some(controls) = state.controls() else {
        return div().into_any_element();
    };
    let has_doc = app.subtitle_state().is_some();
    let burn_reason = app.burn_block_reason();
    let open = state.inspector_open;
    let slide_x =
        motion::overlay_slide_offset("se-inspector-presence", open, true, px(18.), window, cx);

    let header = div()
        .id("se-inspector-header")
        .test_support()
        .w_full()
        .h(px(40.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_between()
        .px(px(space::S3))
        .border_b_1()
        .border_color(ink.border)
        .bg(ink.surface.alpha(0.85))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .child(
                    div()
                        .size(px(22.))
                        .rounded(px(radius::CONTROL))
                        .bg(ink.accent_soft)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            Icon::new(IconName::SlidersHorizontal)
                                .size(px(12.))
                                .text_color(ink.accent_fg),
                        ),
                )
                .child(
                    div()
                        .text_size(px(fs::BODY))
                        .font_weight(FontWeight(600.0))
                        .text_color(ink.fg)
                        .child(t(L::SE_STYLE_TOGGLE)),
                ),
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
        .min_w_0()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .child(
            div()
                .id("se-inspector-scroll")
                .test_support()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(space::S2))
                .pl(px(space::S2))
                .py(px(space::S2))
                .pr(px(size::SCROLLBAR_GUTTER + space::S1))
                .track_scroll(&state.scroll)
                .overflow_y_scroll()
                .child(style_card(app, window, cx))
                .child(local_style_card(app, window, cx))
                .child(sample_card(app, cx))
                .child(output_card(app, has_doc, burn_reason, cx)),
        )
        .child(Scrollbar::vertical(&state.scroll));

    div()
        .id("se-inspector")
        .track_focus(&controls.focus)
        .test_support()
        .when(fixed, |el| el.w(px(PANEL_W)).flex_shrink_0())
        .when(!fixed, |el| el.flex_1().min_w_0())
        .h_full()
        .flex()
        .flex_col()
        .border_l_1()
        .border_color(ink.border)
        .bg(ink.raised)
        .shadow_lg()
        .relative()
        .left(slide_x)
        .opacity(opacity)
        .child(header)
        .child(body)
        .into_any_element()
}

fn section_card(
    id: &'static str,
    icon: IconName,
    title: &'static str,
    trailing: Option<AnyElement>,
    ink: &crate::design::Ink,
    children: Vec<AnyElement>,
) -> AnyElement {
    div()
        .id(ElementId::Name(id.into()))
        .test_support()
        .w_full()
        .min_w_0()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(space::S2))
        .px(px(space::S2))
        .py(px(space::S2))
        .rounded(px(radius::CARD))
        .border_1()
        .border_color(ink.border.alpha(0.85))
        .bg(ink.surface)
        .shadow_xs()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(space::S2))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::S1))
                        .min_w_0()
                        .child(Icon::new(icon).size(px(12.)).text_color(ink.muted))
                        .child(
                            div()
                                .text_size(px(fs::META))
                                .font_weight(FontWeight(600.0))
                                .text_color(ink.fg)
                                .truncate()
                                .child(title.to_owned()),
                        ),
                )
                .when_some(trailing, |row, el| row.child(el)),
        )
        .children(children)
        .into_any_element()
}

fn card(
    id: &'static str,
    title: &'static str,
    ink: &crate::design::Ink,
    children: Vec<AnyElement>,
) -> AnyElement {
    section_card(id, IconName::Layers, title, None, ink, children)
}

pub(super) fn preview(
    app: &OneAsrApp,
    layout: SubtitleBodyLayout,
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
                )
                .when(app.style_state().video.is_some(), |row| {
                    row.child(
                        btn::icon(
                            "se-preview-unlink-video",
                            IconName::X,
                            t(L::SE_UNLINK_VIDEO),
                        )
                        .small()
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.unlink_video(cx))),
                    )
                }),
        )
        .child(preview_stage(app, cx))
        .child(transport_controls(app, false, layout, window, cx))
        .into_any_element()
}

/// 预览舞台底色：有关联视频或已打开字幕时保持恒定深色，白色默认字幕始终
/// 可读，也消除无视频时暂停/到条之间的黑/浅底闪烁。
fn stage_is_dark(app: &OneAsrApp) -> bool {
    app.style_state().video.is_some() || app.subtitle_state().is_some()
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
        .bg(if stage_is_dark(app) {
            black()
        } else {
            ink.raised
        })
        .flex()
        .items_center()
        .justify_center();
    let hint_color = if stage_is_dark(app) {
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
        .when_some(active, |el, (active_ix, cue)| {
            let (w, h) = state.preview_stage_size.get();
            let dims = state.video.as_ref().and_then(|v| v.dimensions).or_else(|| {
                state.frame_image.as_ref().map(|frame| {
                    let size = frame.size(0);
                    (size.width.0 as u32, size.height.0 as u32)
                })
            });
            let rect = super::subtitle_overlay::contained_video_rect(w, h, dims);
            // 字幕与全屏悬浮控制栏相互独立，严格按字幕样式与视频画幅渲染，不随浮层显隐跳动。
            let highlight = app.karaoke_highlight_range(cue, now);
            let style = app
                .subtitle_state()
                .map(|doc| doc.doc.effective_style_for(active_ix).clone())
                .unwrap_or_else(|| app.effective_style());
            let preview_family = app.preview_font_family(&style.font_name);
            el.child(super::subtitle_overlay::render_subtitle_overlay(
                &style,
                rect,
                (0., 0.),
                cue,
                highlight,
                &preview_family,
            ))
        });

    stage.into_any_element()
}
fn transport_controls(
    app: &OneAsrApp,
    fullscreen: bool,
    layout: SubtitleBodyLayout,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let state = app.style_state();
    // 全屏铺满整窗，播控保持完整。预览列窄于完整栏时先藏 ±5 秒（键盘和时间轴仍可跳），
    // 再窄就去掉毫秒，让上一句/播放/下一句/循环/倍速/静音/全屏和 m:ss 不互相压住。
    let compact = !fullscreen && layout.compact_transport;
    let show_millis = fullscreen || !layout.compact_clock;
    let duration_ms = app.transport_duration();
    let clock = format_transport_clock(state.position_ms, duration_ms, show_millis);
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
    let popover = speed_popover(app, fullscreen, speed_open, window, cx);
    let muted = state.audio.muted();
    let mute_tip = t(if muted { L::SE_UNMUTE } else { L::SE_MUTE });
    let transport = div()
        .flex()
        .items_center()
        .flex_shrink_0()
        .h(px(TRANSPORT_ROW_H))
        .px(px(space::S3))
        .gap(px(space::S1))
        .when(!compact, |bar| {
            bar.child(transport_btn(
                "se-seek-back",
                IconName::RotateCcw,
                t(L::SE_SEEK_BACK),
                duration_ms == 0,
                cx,
                |this, _w, cx| this.seek_by_ms(-5_000, _w, cx),
            ))
        })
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
        .when(!compact, |bar| {
            bar.child(transport_btn(
                "se-seek-fwd",
                IconName::RotateCw,
                t(L::SE_SEEK_FWD),
                duration_ms == 0,
                cx,
                |this, _w, cx| this.seek_by_ms(5_000, _w, cx),
            ))
        })
        .child({
            let blocked = app.range_playback_blocked();
            let tip = if blocked {
                t(L::SE_RANGE_NEEDS_CONTIGUOUS)
            } else {
                loop_tip
            };
            btn::icon("se-loop-cue", IconName::Repeat1, tip)
                .small()
                .disabled(duration_ms == 0 || blocked)
                .toggled(state.timeline.loop_cue)
                .selected(state.timeline.loop_cue)
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    if this.commit_and_focus_subtitles(window, cx) {
                        this.toggle_loop_cue(cx);
                    }
                }))
        })
        .child(
            div()
                .relative()
                .flex_shrink_0()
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
                .flex_shrink_0()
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
                .id("se-transport-clock")
                .test_support()
                .aria_label(clock.clone())
                .when_else(
                    fullscreen,
                    |el| el.pl(px(space::S2)).justify_start(),
                    |el| el.flex_1().justify_end(),
                )
                .flex_shrink_0()
                .min_w(px(if show_millis {
                    CLOCK_WITH_MILLIS
                } else {
                    CLOCK_SHORT
                }))
                .h_full()
                .flex()
                .items_center()
                .whitespace_nowrap()
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .font_features(crate::design::tabular())
                .child(clock),
        )
        .when(fullscreen, |bar| {
            let hud_pinned = state.fullscreen_hud_pinned;
            let open = state.inspector_open;
            let pin_tip = t(if hud_pinned {
                L::SE_FS_UNPIN_HUD
            } else {
                L::SE_FS_PIN_HUD
            });
            bar.child(div().flex_1())
                .child(
                    btn::icon("se-fs-pin", IconName::Pin, pin_tip)
                        .small()
                        .selected(hud_pinned)
                        .toggled(hud_pinned)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.toggle_fullscreen_hud_pin(cx);
                        })),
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
        });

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

/// 倍速胶囊的透明度。减弱动效时开着就是 1、关掉立刻卸；
/// 正常退出仍跟 presence 进度走，卸完返回 None。
fn speed_capsule_opacity(
    open: bool,
    reduce_motion: bool,
    progress: f32,
    should_render: bool,
) -> Option<f32> {
    if !open && (reduce_motion || !should_render) {
        return None;
    }
    if reduce_motion {
        return Some(1.0);
    }
    Some(progress.clamp(0.0, 1.0))
}

/// 滑块左缘。减弱动效时钉在目标档，不吃弹簧过冲。
fn speed_thumb_left(reduce_motion: bool, target: f32, sprung: f32) -> f32 {
    if reduce_motion { target } else { sprung }
}

/// 贴着播控栏向上浮出的横向倍速胶囊：仅占一行高度，不遮挡视频与字幕，
/// 当前档位由弹簧滑块承载。
fn speed_popover(
    app: &OneAsrApp,
    fullscreen: bool,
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
    let reduce = cx.reduce_motion();
    let sample = motion::presence_sample("se-speed-popover", open, duration_fast, window, cx);
    let slide = motion::overlay_slide_offset(
        "se-speed-popover",
        open,
        sample.should_render(),
        px(6.),
        window,
        cx,
    );
    // 减弱动效：开着直接全显，关掉立刻卸，不做延迟退出。
    let opacity = speed_capsule_opacity(open, reduce, sample.progress, sample.should_render())?;

    let ink = ink(cx);
    let state = app.style_state();
    let speed = state.audio.speed();
    let active_ix = SPEEDS
        .iter()
        .position(|s| (speed - s).abs() < 1e-4)
        .unwrap_or(2);
    let target = active_ix as f32 * (SEG_W + SEG_GAP);
    // 减弱动效时弹簧不走行程，画出来的位置也钉在目标档，不吃过冲。
    let spring = if reduce {
        motion::spring_snappy_px().with_travel(false)
    } else {
        motion::spring_snappy_px()
    };
    let sprung = gpui_kit::base::motion::spring("se-speed-pill-x", px(target), spring, window, cx);
    let pill_x = px(speed_thumb_left(reduce, target, sprung.as_f32()));

    let trigger_bounds = state.speed_trigger_bounds.clone();
    let trigger = trigger_bounds.get();
    let margin = px(8.);
    let max_x = (window.viewport_size().width - px(CAPSULE_W) - margin).max(margin);
    let x = (trigger.center().x - px(CAPSULE_W * 0.5)).clamp(margin, max_x);
    // 全屏时播控条上方还有 22px 进度条，且倍速按钮在 42px 播控行里垂直居中：
    // 把胶囊抬过进度条整行，避免盖住可拖动的滑块轨道。
    let lift = if fullscreen {
        px(FULLSCREEN_SCRUBBER_H + (TRANSPORT_ROW_H - TRANSPORT_ICON) * 0.5)
    } else {
        px(0.)
    };
    let attach = Bounds::new(point(x, trigger.top() - lift), size(px(0.), px(0.)));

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
        .opacity(opacity)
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
                // 滑块弹簧约 9% 过冲，不裁切会画出胶囊圆角。
                .overflow_hidden()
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
    app.subtitle_style.suppress_karaoke = false;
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
        .h(px(FULLSCREEN_SCRUBBER_H))
        .mx(px(space::S3))
        .when(duration_ms > 0, |el| el.cursor_ew_resize())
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

/// 全屏进度条拖动时的窗口级捕获：指针拖出窗口、在外面松手也要收尾，
/// 不能把 `scrub` 留成 `Some(...)`。
fn register_fullscreen_scrub_capture(window: &mut Window, view: Entity<OneAsrApp>) {
    window.on_mouse_event({
        let view = view.clone();
        move |event: &MouseMoveEvent, phase, window, cx| {
            if !phase.capture() {
                return;
            }
            view.update(cx, |this, cx| {
                if this.style_state().scrub.is_none() {
                    return;
                }
                if event.pressed_button == Some(MouseButton::Left) {
                    scrub_to(this, event.position.x, cx);
                } else {
                    this.finish_scrub(window, cx);
                    this.bump_fullscreen_hud(cx);
                    cx.stop_propagation();
                }
            });
        }
    });
    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
        if !phase.capture() || event.button != MouseButton::Left {
            return;
        }
        view.update(cx, |this, cx| {
            if this.style_state().scrub.is_some() {
                this.finish_scrub(window, cx);
                this.bump_fullscreen_hud(cx);
                cx.stop_propagation();
            }
        });
    });
}

pub(crate) fn fullscreen_preview(
    app: &OneAsrApp,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let open = app.style_state().inspector_open;
    let hud_visible = app.fullscreen_hud_visible();
    let enter_duration = cx.theme().motion_tokens().duration_normal;
    let distance = cx
        .theme()
        .motion_tokens()
        .distance_medium
        .to_pixels(window.rem_size());
    let bottom_sample = motion::presence_sample(
        "se-fs-controls-presence",
        hud_visible,
        enter_duration,
        window,
        cx,
    );
    let bottom_offset = motion::overlay_slide_offset(
        "se-fs-controls-presence",
        hud_visible,
        bottom_sample.should_render(),
        -distance,
        window,
        cx,
    );
    let (inspector_visible, inspector_opacity) = inspector_presence(app, window, cx);
    let bar = |id: &'static str, interactive: bool| {
        div()
            .id(id)
            .test_support()
            .absolute()
            .left_0()
            .right_0()
            .m(px(space::S3))
            .flex()
            .bg(ink.surface.alpha(0.90))
            .border_1()
            .border_color(ink.border)
            .rounded(px(radius::CARD))
            .when(interactive, |el| {
                el.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(|_, _, cx| cx.stop_propagation())
            })
    };
    let block_pointer = |id: &'static str| {
        div()
            .id(id)
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
    };
    let mut stage = div()
        .flex_1()
        .min_w_0()
        .h_full()
        .relative()
        .flex()
        .flex_col()
        .bg(black())
        .child(preview_stage(app, cx));
    if bottom_sample.should_render() {
        stage = stage.child(
            bar("se-fs-controls", hud_visible)
                .bottom(bottom_offset)
                .opacity(bottom_sample.progress.clamp(0.0, 1.0))
                .flex_col()
                .child(fullscreen_scrubber(app, cx))
                .child(transport_controls(
                    app,
                    true,
                    editor_body_layout(app, window),
                    window,
                    cx,
                ))
                .when(!hud_visible, |el| {
                    el.child(block_pointer("se-fs-controls-block"))
                }),
        );
    }
    let capture_view = cx.entity();
    div()
        .id("se-fullscreen-view")
        .test_support()
        .relative()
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
            let k = &e.keystroke;
            if this.style_state().speed_popover_open && k.key.eq_ignore_ascii_case("escape") {
                this.close_speed_popover(true, w, cx);
                cx.stop_propagation();
                return;
            }
            if this.subtitle_text_input_focused(w, cx) {
                return;
            }
            if k.key.eq_ignore_ascii_case("escape") {
                this.exit_preview_fullscreen(w, cx);
                cx.stop_propagation();
                return;
            }
            if this.handle_player_key(&e.keystroke, w, cx) {
                cx.stop_propagation();
            }
        }))
        .child(
            canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    register_fullscreen_scrub_capture(window, capture_view.clone());
                },
            )
            .absolute()
            .inset_0()
            .size_full(),
        )
        .child(stage)
        .when(open || inspector_visible, |row| {
            let panel = inspector(app, window, cx, true, inspector_opacity);
            if open {
                row.child(panel)
            } else {
                row.child(div().absolute().right_0().top_0().bottom_0().child(panel))
            }
        })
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
        black().alpha(0.86)
    };
    let edge = if style.outline_width > 0. && style.outline_color[3] > 0 {
        hsla_of(style.outline_color)
    } else {
        white().alpha(0.24)
    };
    div()
        .w(px(24.))
        .h(px(18.))
        .rounded(px(4.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(base)
        .border_1()
        .border_color(edge)
        .text_size(px(10.))
        .font_weight(FontWeight(700.0))
        .text_color(hsla_of(style.primary))
        .child("Aa")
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
                        move |this, _: &ClickEvent, window, cx| {
                            if let Some(confirm) = this.request_delete_user_preset(&delete) {
                                this.present_confirm(window, cx, confirm);
                            }
                        },
                    )),
                )
        };
        list = list.child(item);
    }
    list.into_any_element()
}

fn style_card(app: &OneAsrApp, window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let state = app.style_state();
    let style = &state.style;
    let Some(controls) = state.controls() else {
        return div().into_any_element();
    };
    let reduce = cx.reduce_motion();
    let section_enter = |key: &'static str, step: u64, window: &mut Window, cx: &mut App| {
        let p = motion::enter_after_progress(
            key,
            cx.theme().motion_tokens().duration_fast,
            std::time::Duration::from_millis(step * 30),
            !reduce,
            window,
            cx,
        );
        0.65 + 0.35 * p.clamp(0.0, 1.0)
    };

    // 1. 预设网格：两列等宽缩略卡，选中态用主题淡底与细描边，不改尺寸避免抖动。
    let current = oneasr_core::subtitle::styled::matched_preset_id(style);
    let presets = oneasr_core::subtitle::styled::PRESETS;
    let mut preset_grid = div().w_full().flex().flex_col().gap(px(space::S1));
    for pair in presets.chunks(2) {
        let mut row = div().w_full().flex().gap(px(space::S1));
        for preset in pair {
            let is_current = current == Some(preset.id);
            let id = preset.id;
            let label = i18n::se_preset_label(id);
            row = row.child(
                btn::secondary(ElementId::Name(format!("se-preset-{id}").into()))
                    .small()
                    .flex_1()
                    .min_w_0()
                    .h(px(26.))
                    .px(px(space::S1))
                    .justify_start()
                    .gap(px(space::S1))
                    .accessibility_label(label)
                    .tooltip(label)
                    .selected(is_current)
                    .toggled(is_current)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.apply_style_preset(id, window, cx);
                    }))
                    .child(preset_swatch(&(preset.style)()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_left()
                            .text_size(px(fs::META))
                            .child(label),
                    ),
            );
        }
        if pair.len() == 1 {
            row = row.child(div().flex_1());
        }
        preset_grid = preset_grid.child(row);
    }
    let reset = t(L::SE_STYLE_RESET);
    let reset_disabled = style == &oneasr_core::subtitle::styled::AssStyle::default();
    let reset_btn = btn::danger_ghost("se-style-reset")
        .small()
        .icon(IconName::RotateCcw)
        .label(reset)
        .accessibility_label(reset)
        .tooltip(reset)
        .disabled(reset_disabled)
        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
            this.reset_style_to_default(window, cx);
        }))
        .into_any_element();
    let presets_alpha = section_enter("se-sec-presets", 0, window, cx);
    let presets_card = div().opacity(presets_alpha).child(section_card(
        "se-presets-section",
        IconName::Palette,
        t(L::SE_STYLE_TITLE),
        Some(reset_btn),
        &ink,
        vec![
            preset_grid.into_any_element(),
            user_preset_rows(state, controls, cx),
        ],
    ));

    // 2. 字体与字号：双列字体卡片（自带真实字体预览）+ 字体选择器 + 字号滑块。
    let open_tip = t(L::SE_FONT_OPEN_DIR);
    let refresh_tip = t(L::SE_FONT_REFRESH);
    let font_tools = div()
        .flex()
        .items_center()
        .gap(px(space::S1))
        .child(
            btn::icon("se-open-fonts-dir", IconName::FolderOpen, open_tip)
                .small()
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.open_fonts_dir(cx))),
        )
        .child(
            btn::icon("se-refresh-fonts", IconName::RefreshCw, refresh_tip)
                .small()
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.refresh_subtitle_fonts(window, cx);
                })),
        )
        .into_any_element();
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
    let mut font_children: Vec<AnyElement> = Vec::new();
    if has_builtin_fonts(app) {
        font_children.push(hint_line(&ink, t(L::SE_FONT_BUILTIN)));
        font_children.push(builtin_font_chips(app, &ink, cx));
    }
    font_children.push(font_row.into_any_element());
    font_children.push(slider_row(
        app,
        StyleSliderKind::FontSize,
        t(L::SE_FONT_SIZE),
        &format!("{}", style.font_size.round() as i64),
        false,
        cx,
    ));
    font_children.push(font_hint(&ink));
    let font_alpha = section_enter("se-sec-fonts", 1, window, cx);
    let font_card = div().opacity(font_alpha).child(section_card(
        "se-font-section",
        IconName::Type,
        t(L::SE_FONT),
        Some(font_tools),
        &ink,
        font_children,
    ));

    // 3. 外观与效果：色彩、描边/阴影、字形开关、可展开的背景框与卡拉 OK。
    let bg_on = style.background.enabled;
    let divider = || {
        div()
            .w_full()
            .h(px(1.))
            .flex_shrink_0()
            .bg(ink.border.alpha(0.75))
            .into_any_element()
    };
    let mut appearance_children: Vec<AnyElement> = vec![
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
        color_row(app, StyleColorKind::Shadow, t(L::SE_SHADOW_COLOR), cx),
        slider_row(
            app,
            StyleSliderKind::Shadow,
            t(L::SE_SHADOW),
            &format!("{:.1}", style.shadow),
            false,
            cx,
        ),
        divider(),
        toggle_row(
            app,
            StyleToggleKind::Bold,
            t(L::SE_BOLD),
            style.bold,
            false,
            cx,
        ),
        toggle_row(
            app,
            StyleToggleKind::Italic,
            t(L::SE_ITALIC),
            style.italic,
            false,
            cx,
        ),
        toggle_row(
            app,
            StyleToggleKind::Underline,
            t(L::SE_UNDERLINE),
            style.underline,
            false,
            cx,
        ),
        divider(),
        toggle_row(
            app,
            StyleToggleKind::Background,
            t(L::SE_BG_ENABLE),
            bg_on,
            false,
            cx,
        ),
    ];
    if bg_on {
        let bg_alpha = 0.65
            + 0.35
                * motion::enter_after_progress(
                    "se-bg-controls-reveal",
                    cx.theme().motion_tokens().duration_fast,
                    std::time::Duration::ZERO,
                    !reduce,
                    window,
                    cx,
                )
                .clamp(0.0, 1.0);
        appearance_children.push(
            div()
                .flex()
                .flex_col()
                .gap(px(space::S2))
                .pl(px(space::S2))
                .border_l_2()
                .border_color(ink.accent.alpha(0.35))
                .opacity(bg_alpha)
                .child(color_row(
                    app,
                    StyleColorKind::Background,
                    t(L::SE_BG_COLOR),
                    cx,
                ))
                .child(slider_row(
                    app,
                    StyleSliderKind::Opacity,
                    t(L::SE_BG_OPACITY),
                    &format!(
                        "{:.0}%",
                        crate::app::subtitle_style::opacity_pct(style.background.color[3])
                    ),
                    false,
                    cx,
                ))
                .child(slider_row(
                    app,
                    StyleSliderKind::PaddingX,
                    t(L::SE_PAD_X),
                    &format!("{}", style.background.padding_x.round() as i64),
                    false,
                    cx,
                ))
                .child(slider_row(
                    app,
                    StyleSliderKind::PaddingY,
                    t(L::SE_PAD_Y),
                    &format!("{}", style.background.padding_y.round() as i64),
                    false,
                    cx,
                ))
                .child(slider_row(
                    app,
                    StyleSliderKind::Radius,
                    t(L::SE_RADIUS),
                    &format!("{}", style.background.radius.round() as i64),
                    false,
                    cx,
                ))
                .into_any_element(),
        );
    }
    appearance_children.push(divider());
    let has_karaoke = app.subtitle_has_karaoke_words();
    appearance_children.push(toggle_row(
        app,
        StyleToggleKind::Karaoke,
        t(L::SE_KARAOKE_ENABLE),
        has_karaoke && style.karaoke_enabled,
        !has_karaoke,
        cx,
    ));
    if has_karaoke && style.karaoke_enabled {
        let k_alpha = 0.65
            + 0.35
                * motion::enter_after_progress(
                    "se-karaoke-controls-reveal",
                    cx.theme().motion_tokens().duration_fast,
                    std::time::Duration::ZERO,
                    !reduce,
                    window,
                    cx,
                )
                .clamp(0.0, 1.0);
        appearance_children.push(
            div()
                .pl(px(space::S2))
                .border_l_2()
                .border_color(ink.accent.alpha(0.35))
                .opacity(k_alpha)
                .child(color_row(
                    app,
                    StyleColorKind::Karaoke,
                    t(L::SE_KARAOKE_COLOR),
                    cx,
                ))
                .into_any_element(),
        );
    } else if !has_karaoke {
        appearance_children.push(
            div()
                .id("se-karaoke-hint")
                .test_support()
                .w_full()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .whitespace_normal()
                .child(t(L::SE_KARAOKE_NEEDS_TIMESTAMPS).to_owned())
                .into_any_element(),
        );
    }
    let appearance_alpha = section_enter("se-sec-appearance", 2, window, cx);
    let appearance_card = div().opacity(appearance_alpha).child(section_card(
        "se-appearance-section",
        IconName::Sparkles,
        t(L::SE_APPEARANCE),
        None,
        &ink,
        appearance_children,
    ));

    // 4. 位置与边距：九宫格与双边距滑块并排，紧凑直观。
    let layout_alpha = section_enter("se-sec-layout", 3, window, cx);
    let layout_card = div().opacity(layout_alpha).child(section_card(
        "se-layout-section",
        IconName::LayoutGrid,
        t(L::SE_LAYOUT),
        None,
        &ink,
        vec![
            div()
                .w_full()
                .flex()
                .items_center()
                .gap(px(space::S3))
                .child(alignment_grid(app, window, cx))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(space::S2))
                        .child(slider_row(
                            app,
                            StyleSliderKind::MarginH,
                            t(L::SE_MARGIN_H),
                            &format!("{:.0}", style.margin_h),
                            false,
                            cx,
                        ))
                        .child(slider_row(
                            app,
                            StyleSliderKind::MarginV,
                            t(L::SE_MARGIN_V),
                            &format!("{:.0}", style.margin_v),
                            false,
                            cx,
                        )),
                )
                .into_any_element(),
        ],
    ));

    div()
        .id("se-style-card")
        .test_support()
        .w_full()
        .min_w_0()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(space::S2))
        .child(presets_card)
        .child(font_card)
        .child(appearance_card)
        .child(layout_card)
        .into_any_element()
}

fn has_builtin_fonts(app: &OneAsrApp) -> bool {
    app.style_state()
        .loaded_fonts
        .iter()
        .any(|font| font.builtin_id.is_some())
}

fn font_hint(ink: &crate::design::Ink) -> AnyElement {
    div()
        .text_size(px(fs::META))
        .text_color(ink.faint)
        .whitespace_normal()
        .child(t(L::SE_FONT_HINT).to_owned())
        .into_any_element()
}

fn builtin_font_chips(
    app: &OneAsrApp,
    ink: &crate::design::Ink,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let loaded = app.style_state().loaded_fonts.clone();
    let current = app.style_state().style.font_name.clone();
    let zh = matches!(ui_lang(), UiLang::Zh);
    let fonts: Vec<_> = loaded
        .into_iter()
        .filter(|font| font.builtin_id.is_some())
        .filter_map(|font| {
            let spec = font
                .builtin_id
                .and_then(oneasr_core::subtitle::fonts::builtin_by_id)?;
            Some((font, spec))
        })
        .collect();
    let mut grid = div().w_full().flex().flex_col().gap(px(6.));
    for pair in fonts.chunks(2) {
        let solo = pair.len() == 1;
        let mut row = div().w_full().flex().gap(px(6.));
        for (font, spec) in pair {
            let name = if zh { spec.zh_name } else { spec.en_name };
            let tag = if zh {
                spec.lang_tag_zh
            } else {
                spec.lang_tag_en
            };
            let selected = font_is_current(&current, &font.ass_family, &font.preview_candidates);
            let preview = oneasr_core::subtitle::fonts::resolve_preview_family(
                &font.ass_family,
                &app.style_state().loaded_fonts,
                &app.style_state().system_fonts,
            );
            let ass = font.ass_family.clone();
            let tag_color = if selected {
                ink.accent_fg.alpha(0.78)
            } else {
                ink.muted
            };
            let content = if solo {
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(space::S2))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_family(preview)
                            .text_size(px(fs::BODY))
                            .line_height(px(18.))
                            .child(name.to_owned()),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(11.))
                            .line_height(px(14.))
                            .text_color(tag_color)
                            .child(tag.to_owned()),
                    )
            } else {
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .items_start()
                    .justify_center()
                    .gap(px(3.))
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_left()
                            .font_family(preview)
                            .text_size(px(fs::BODY))
                            .line_height(px(18.))
                            .child(name.to_owned()),
                    )
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_left()
                            .text_size(px(10.5))
                            .line_height(px(13.))
                            .text_color(tag_color)
                            .child(tag.to_owned()),
                    )
            };
            row = row.child(
                btn::secondary(ElementId::Name(format!("se-font-chip-{}", spec.id).into()))
                    .small()
                    .flex_1()
                    .min_w_0()
                    .h(px(if solo { 38. } else { 50. }))
                    .px(px(10.))
                    .py(px(if solo { 6. } else { 7. }))
                    .accessibility_label(name)
                    .tooltip(name)
                    .selected(selected)
                    .toggled(selected)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.set_style_font(ass.clone(), window, cx);
                    }))
                    .child(content),
            );
        }
        grid = grid.child(row);
    }
    grid.into_any_element()
}

struct FontMenuChoice {
    label: String,
    checked: bool,
    handler: MenuHandler,
}

struct FontMenuGroup {
    title: &'static str,
    items: Vec<FontMenuChoice>,
}

fn font_choice(
    cx: &mut Context<OneAsrApp>,
    label: String,
    family: String,
    checked: bool,
) -> FontMenuChoice {
    let handler: MenuHandler = Rc::new(cx.listener(move |this, _: &ClickEvent, window, cx| {
        this.set_style_font(family.clone(), window, cx);
    }));
    FontMenuChoice {
        label,
        checked,
        handler,
    }
}

fn font_is_current(current: &str, ass_family: &str, candidates: &[String]) -> bool {
    !current.is_empty()
        && (current.eq_ignore_ascii_case(ass_family)
            || candidates
                .iter()
                .any(|name| name.eq_ignore_ascii_case(current)))
}

fn matches_needle(needle: &str, parts: &[String]) -> bool {
    needle.is_empty()
        || parts
            .iter()
            .any(|part| part.to_ascii_lowercase().contains(needle))
}

fn font_menu_button(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let state = app.style_state();
    let raw_needle = state.style.font_name.trim().to_ascii_lowercase();
    let current = state.style.font_name.clone();
    let loaded = state.loaded_fonts.clone();
    let system = state.system_fonts.clone();
    // 输入框里正好是某个已选定的完整字体名时，点下拉应展开完整分组列表而不是只剩它自己；
    // 只有用户输入了搜索片段时才按关键词过滤。
    let exact_selected = !raw_needle.is_empty()
        && (loaded
            .iter()
            .any(|font| font_is_current(&current, &font.ass_family, &font.preview_candidates))
            || system
                .iter()
                .any(|name| name.eq_ignore_ascii_case(&current)));
    let needle = if exact_selected {
        String::new()
    } else {
        raw_needle
    };

    let mut taken = HashSet::new();
    for font in &loaded {
        taken.insert(font.ass_family.to_ascii_lowercase());
        for name in &font.preview_candidates {
            taken.insert(name.to_ascii_lowercase());
        }
    }

    let mut builtin_items = Vec::new();
    let mut custom_items = Vec::new();
    for font in &loaded {
        let mut parts = vec![font.ass_family.clone(), font.file_name.clone()];
        parts.extend(font.preview_candidates.iter().cloned());
        let label = if let Some(spec) = font
            .builtin_id
            .and_then(oneasr_core::subtitle::fonts::builtin_by_id)
        {
            let friendly = if matches!(ui_lang(), UiLang::Zh) {
                spec.zh_name
            } else {
                spec.en_name
            };
            parts.push(friendly.to_string());
            parts.push(spec.en_name.to_string());
            parts.push(spec.zh_name.to_string());
            friendly.to_string()
        } else {
            font.preview_candidates
                .first()
                .cloned()
                .unwrap_or_else(|| font.ass_family.clone())
        };
        if !matches_needle(&needle, &parts) {
            continue;
        }
        let choice = font_choice(
            cx,
            label,
            font.ass_family.clone(),
            font_is_current(&current, &font.ass_family, &font.preview_candidates),
        );
        if font.builtin_id.is_some() {
            builtin_items.push(choice);
        } else {
            custom_items.push(choice);
        }
    }
    let mut system_items = Vec::new();
    for name in system {
        if taken.contains(&name.to_ascii_lowercase()) {
            continue;
        }
        if !matches_needle(&needle, std::slice::from_ref(&name)) {
            continue;
        }
        let checked = current.eq_ignore_ascii_case(&name);
        system_items.push(font_choice(cx, name.clone(), name, checked));
    }

    let groups = [
        FontMenuGroup {
            title: t(L::SE_FONT_GROUP_BUILTIN),
            items: builtin_items,
        },
        FontMenuGroup {
            title: t(L::SE_FONT_GROUP_CUSTOM),
            items: custom_items,
        },
        FontMenuGroup {
            title: t(L::SE_FONT_GROUP_SYSTEM),
            items: system_items,
        },
    ];
    let open_label = t(L::SE_OPEN_FONTS);
    let empty_label = t(L::SE_FONT_NONE);
    let button = btn::secondary("se-font-menu")
        .small()
        .accessibility_label(open_label)
        .tooltip(open_label);
    crate::ui::dropdown_button(&ink, button)
        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
            let mut menu = menu.max_h(px(360.)).min_w(px(220.));
            let mut any = false;
            for group in &groups {
                if group.items.is_empty() {
                    continue;
                }
                if any {
                    menu = menu.item(OneAsrMenuItem::separator());
                }
                any = true;
                menu = menu.item(OneAsrMenuItem::new(group.title).disabled(true));
                for choice in &group.items {
                    let handler = choice.handler.clone();
                    menu = menu.item(
                        OneAsrMenuItem::new(choice.label.clone())
                            .checked(choice.checked)
                            .on_click(move |event, window, cx| (*handler)(event, window, cx)),
                    );
                }
            }
            if !any {
                menu = menu.item(OneAsrMenuItem::new(empty_label).disabled(true));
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
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .child(label.to_owned()),
                )
                .child(
                    div()
                        .px(px(6.0))
                        .py(px(1.0))
                        .rounded(px(radius::CONTROL))
                        .bg(ink.raised)
                        .border_1()
                        .border_color(ink.border.alpha(0.65))
                        .text_size(px(11.0))
                        .text_color(ink.fg)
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
    disabled: bool,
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
                .text_color(if disabled { ink.faint } else { ink.muted })
                .child(label.to_owned()),
        )
        .child(
            Switch::new(ElementId::Name(id.into()))
                .checked(checked)
                .disabled(disabled)
                .accessibility_label(label)
                .on_change(cx.listener(move |this, on: &bool, _, cx| {
                    this.set_style_toggle(which, *on, cx);
                })),
        )
        .into_any_element()
}

fn alignment_grid(app: &OneAsrApp, window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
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
            let label = t(crate::i18n::se_align_str(alignment)).to_owned();
            let tip = label.clone();
            let focus = crate::ui::keyed_tab_focus(
                window,
                cx,
                ElementId::Name(format!("se-align-focus-{}", alignment.code()).into()),
            );
            let cell = div()
                .id(ElementId::Name(
                    format!("se-align-{}", alignment.code()).into(),
                ))
                .test_support()
                .track_focus(&focus)
                .tab_index(0)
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
                .aria_label(label)
                .aria_selected(selected)
                .focus_visible(|style| style.border_color(ink.accent))
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                })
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

fn local_style_card(
    app: &OneAsrApp,
    _window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let Some(state) = app.subtitle_state() else {
        return div().into_any_element();
    };
    let selected = state.selection_count();
    let overrides = app.selected_style_override_count();
    let scope = app.style_state().local_style_scope;
    let lang = app.ui_lang();
    let count_text = if overrides == 0 {
        t(L::SE_STYLE_LOCAL_NONE).to_owned()
    } else {
        crate::i18n::se_style_local_count(selected, overrides, lang)
    };
    let disabled = selected == 0;
    card(
        "se-local-style-card",
        t(L::SE_STYLE_LOCAL_TITLE),
        &ink,
        vec![
            div()
                .id("se-local-style-count")
                .test_support()
                .aria_label(count_text.clone())
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .child(count_text)
                .into_any_element(),
            div()
                .flex()
                .items_center()
                .gap(px(space::S1))
                .flex_wrap()
                .child(
                    btn::secondary("se-local-style-scope")
                        .small()
                        .label(t(L::SE_STYLE_LOCAL_TITLE))
                        .toggled(scope)
                        .selected(scope)
                        .tooltip(t(L::SE_STYLE_LOCAL_TITLE))
                        .disabled(disabled)
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.toggle_local_style_scope(cx);
                            this.flush_stale_style_controls(window, cx);
                        })),
                )
                .child(
                    btn::ghost("se-local-style-apply")
                        .small()
                        .label(t(L::SE_STYLE_APPLY_SELECTED))
                        .disabled(disabled)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.subtitle_apply_style_to_selection(cx);
                        })),
                )
                .child(
                    btn::ghost("se-local-style-clear")
                        .small()
                        .label(t(L::SE_STYLE_CLEAR_SELECTED))
                        .disabled(disabled || overrides == 0)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.subtitle_clear_selected_style(cx);
                        })),
                )
                .child(
                    btn::ghost("se-local-style-preview")
                        .small()
                        .label(t(L::SE_STYLE_PREVIEW_SELECTED))
                        .disabled(disabled)
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.subtitle_preview_selected(window, cx);
                        })),
                )
                .into_any_element(),
            hint_line(&ink, t(L::SE_STYLE_NOT_IN_FORMAT)),
        ],
    )
}

fn sample_card(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let state = app.style_state();
    let style = &state.style;
    let sample_text = sample_text_at(app);
    // 样例按面板尺度缩：字号/内边距/圆角同 AssStyle 的四分之一，
    // 盒子宽高由 GPUI 布局量文本真实测得（不是拿字符数冒充）。
    let metrics = super::subtitle_overlay::scaled_metrics(style, 0.25);
    let preview_family = app.preview_font_family(&style.font_name);
    let text_el =
        super::subtitle_overlay::styled_text_layers(style, &sample_text, metrics, &preview_family)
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

    // 舞台给足高度，纵向（上/中/下）走主轴，横向（左/中/右）走交叉轴。
    // 默认底中才会真的落在卡片底部，而不是贴着被内容撑开的那一行。
    let vertical = style.alignment.vertical();
    let horizontal = style.alignment.horizontal();
    let stage = div()
        .id("se-sample-stage")
        .test_support()
        .w_full()
        .h(px(88.))
        .p(px(space::S2))
        .rounded(px(radius::CONTROL))
        .bg(black().alpha(0.90))
        .border_1()
        .border_color(ink.border.alpha(0.65))
        .overflow_hidden()
        .flex()
        .flex_col()
        .when(vertical == 0, |this| this.justify_start())
        .when(vertical == 1, |this| this.justify_center())
        .when(vertical == 2, |this| this.justify_end())
        .when(horizontal == 0, |this| this.items_start())
        .when(horizontal == 1, |this| this.items_center())
        .when(horizontal == 2, |this| this.items_end())
        .child(sample_box)
        .into_any_element();

    section_card(
        "se-sample-card",
        IconName::Eye,
        t(L::SE_SAMPLE),
        None,
        &ink,
        vec![stage],
    )
}

fn sample_text_at(app: &OneAsrApp) -> String {
    let position = app.style_state().position_ms;
    if let Some(doc) = app.subtitle_state() {
        let nonempty = |cue: &oneasr_core::Cue| !cue.text.trim().is_empty();
        if let Some(cue) = doc
            .doc
            .cues()
            .iter()
            .find(|cue| cue.start_ms <= position && position < cue.end_ms && nonempty(cue))
        {
            return cue.text.clone();
        }
        if let Some(cue) = doc
            .selected
            .and_then(|ix| doc.doc.get(ix))
            .filter(|cue| nonempty(cue))
        {
            return cue.text.clone();
        }
        if let Some(cue) = doc.doc.cues().iter().find(|cue| nonempty(cue)) {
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

    let (status_text, status_color) = caps_status_line(app, &ink);
    let status = div()
        .id("se-ffmpeg-status")
        .test_support()
        .flex()
        .items_center()
        .gap(px(space::S1))
        .text_size(px(fs::META))
        .text_color(status_color)
        .child(
            div()
                .size(px(6.))
                .rounded_full()
                .flex_shrink_0()
                .bg(status_color),
        )
        .child(status_text.to_owned())
        .into_any_element();

    let mut children: Vec<AnyElement> = vec![styled_export.into_any_element(), status];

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
    section_card(
        "se-output-card",
        IconName::Download,
        t(L::SE_EXPORT),
        None,
        &ink,
        children,
    )
}

#[cfg(test)]
mod tests {
    use super::{speed_capsule_opacity, speed_thumb_left};

    #[test]
    fn speed_capsule_snaps_when_motion_is_reduced() {
        assert_eq!(speed_capsule_opacity(false, true, 0.4, true), None);
        assert_eq!(speed_capsule_opacity(false, false, 0.4, false), None);
        assert_eq!(speed_capsule_opacity(false, false, 0.4, true), Some(0.4));
        assert_eq!(speed_capsule_opacity(true, true, 0.2, true), Some(1.0));
        assert_eq!(speed_capsule_opacity(true, false, 0.2, true), Some(0.2));
    }

    #[test]
    fn speed_thumb_ignores_overshoot_when_motion_is_reduced() {
        assert_eq!(speed_thumb_left(true, 48.0, 52.4), 48.0);
        assert_eq!(speed_thumb_left(true, 48.0, 40.0), 48.0);
        assert_eq!(speed_thumb_left(false, 48.0, 52.4), 52.4);
    }
}

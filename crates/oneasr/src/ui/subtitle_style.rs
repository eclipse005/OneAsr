//! 字幕页右侧检查器：样式编辑 + 视频预览/压制。
//!
//! 布局是纯加法：`subtitle_edit::render` 在条目表右边多挂这一列，开关收起
//! 时整列不在场（列表恢复全宽）。控件实体与状态推进都在
//! `app::subtitle_style`，本文件只画：取值从状态读，动作经 `cx.listener`
//! 调状态层的方法，不在这里复制规则。

use std::cell::Cell;
use std::rc::Rc;

use crate::ui::menu::{DropdownMenuExt, OneAsrMenuItem};
use gpui_kit::assets::IconName;
use gpui_kit::base::motion::{Transition, spring, transition};
use gpui_kit::base::{Scrollbar, ScrollbarMode};
use gpui_kit::component::color_picker::ColorPicker;
use gpui_kit::component::input::Input;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::slider::Slider;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme as _, Disableable, Icon, Selectable as _, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::app::subtitle_style::{
    CapsState, ScrubSession, ScrubSource, StyleColorKind, StyleEditTarget, StyleSliderKind,
    StyleToggleKind, cue_coverage_runs, format_scrub_tip, format_transport_clock,
    fullscreen_scrub_ms,
};
use crate::design::tokens::{fs, radius, size, space};
use crate::design::{ink, motion};
use crate::i18n::{self, L, t};
use crate::keymap;
use crate::ui::btn;
use oneasr_core::i18n::ui_lang;

pub(crate) const PANEL_W: f32 = 300.0;
/// 普通预览底部全局进度条行高（倍速浮层要避开它）。
const INLINE_SCRUBBER_H: f32 = 20.0;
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
/// 两侧都带毫秒的 `0:00.000 / 0:07.000` 字面实测约 115px。给时钟框至少 124px 宽时，
/// 右对齐文本左边至少留 8px 空白，再叠 4px 行距就不会溢出贴到静音图标上。
const CLOCK_DOUBLE_MILLIS_MIN: f32 = 124.0;
const CLOCK_WITH_MILLIS: f32 = 100.0;
const CLOCK_SHORT: f32 = 84.0;
/// 紧凑播控把低频操作收进「更多」后，时钟框的最小宽（`0:00 / 0:00` 实测约 60px）。
const CLOCK_COMPACT_SHORT: f32 = 70.0;
/// 精简列表档：序号 + 紧凑时间入口 + 正文。正文最小 184px 起步。
pub(crate) const LIST_MINIMAL_MIN: f32 = 360.0;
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
/// 紧凑列表档的下限（收起字数/词数列）；三栏下限改用精简列表的 360px。
const LIST_COMPACT_MIN: f32 = 514.0;
/// 检查器关掉时预览占内容宽的比例（原先的 `relative(0.44)`，只留这一处）。
const PREVIEW_SHARE: f32 = 0.44;
/// 对齐九宫格格子固定尺寸：格子宽 34、高 26，间距走 `space::S1`。
const ALIGN_CELL_W: f32 = 34.0;
const ALIGN_CELL_H: f32 = 26.0;

/// 播控栏在当前形态下的最小宽度：图标、倍速、内边距、间距，加上时钟预算。
/// `compact_transport` 去掉 ±5 秒；`compact_clock` 再去掉毫秒。
fn transport_fixed_px(compact_transport: bool) -> f32 {
    // 紧凑形态：上一句/播放/下一句/更多/全屏 5 个图标 + 倍速 + 时钟，
    // 低频的 ±5 秒、逐帧、循环、静音收进「更多」菜单，324px 预览宽也放得下。
    if compact_transport {
        return 5.0 * TRANSPORT_ICON + TRANSPORT_SPEED + space::S2 * 2.0 + 6.0 * space::S1;
    }
    let icons = 8.0;
    let children = icons + 2.0;
    let gaps = (children - 1.0) * space::S1;
    icons * TRANSPORT_ICON + TRANSPORT_SPEED + space::S3 * 2.0 + gaps
}

pub(crate) fn transport_min_px(compact_transport: bool, compact_clock: bool) -> f32 {
    let clock = if compact_clock {
        if compact_transport {
            CLOCK_COMPACT_SHORT
        } else {
            CLOCK_SHORT
        }
    } else {
        CLOCK_WITH_MILLIS
    };
    transport_fixed_px(compact_transport) + clock
}

/// 字幕编辑器正文那一行的几何。预览、条目表、检查器、播控和行高估算都读它。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CueListTier {
    /// 序号、开始、结束、正文、字数/词数（list_w >= 580）。
    Full,
    /// 收起统计列（514 <= list_w < 580）。
    Compact,
    /// 序号、紧凑时间入口、正文（list_w < 514，最低 360）。
    Minimal,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SubtitleBodyLayout {
    pub content_w: f32,
    pub show_list: bool,
    pub inspector_fixed: bool,
    /// 内容宽不足以并排三栏时，检查器以预览侧非模态抽屉挂载（绝不盖住列表）。
    pub inspector_drawer: bool,
    pub preview_w: f32,
    pub list_w: f32,
    pub compact_transport: bool,
    pub compact_clock: bool,
    pub list_tier: CueListTier,
}

/// `sidebar_w` 用 `chrome::settled_sidebar_width`（与左栏同一条规则，含手动收起）。
/// 内容宽 = 窗口宽 − 侧栏。三栏下限 = 检查器 300 + 预览 350 + 精简列表 360 = 1010。
/// 低于 1010 时列表与预览始终保留，检查器变成预览右侧的非模态抽屉。
pub(crate) fn body_layout(
    viewport_w: f32,
    sidebar_w: f32,
    inspector_open: bool,
    fullscreen_preview: bool,
) -> SubtitleBodyLayout {
    let content_w = (viewport_w - sidebar_w).max(0.0);
    let three_min = PANEL_W + PREVIEW_FLOOR + LIST_MINIMAL_MIN;
    let inspector_drawer = !fullscreen_preview && content_w < three_min;
    let three = inspector_open && !inspector_drawer;
    // 全屏预览盖住整窗，检查器仍钉在 300；非全屏正文行始终保留列表。
    let inspector_fixed = fullscreen_preview || three;
    let show_list = !fullscreen_preview;
    let (preview_w, list_w) = if fullscreen_preview {
        (content_w, 0.0)
    } else if inspector_drawer {
        // 抽屉宽度档与检查器开/关无关，抽屉开合不改变预览/列表槽位宽，列表状态原地保留。
        // 英文 880 强制展开侧栏时 content_w = 684：列表 360、预览最多 324。
        let preview_w = (content_w * 324.0 / 684.0)
            .min(content_w - LIST_MINIMAL_MIN)
            .max(0.0);
        (preview_w, (content_w - preview_w).max(0.0))
    } else if !inspector_open {
        let preview_w = content_w * PREVIEW_SHARE;
        (preview_w, (content_w - preview_w).max(0.0))
    } else {
        let pair = (content_w - PANEL_W).max(0.0);
        let grown = PREVIEW_FLOOR
            + (pair - PREVIEW_GROW_ORIGIN).max(0.0) * PREVIEW_GROW_NUM / PREVIEW_GROW_DEN;
        let cap = (pair - LIST_MINIMAL_MIN).max(0.0);
        let preview_w = grown.min(cap).min(pair).max(0.0);
        (preview_w, (pair - preview_w).max(0.0))
    };
    let full_min = transport_min_px(false, false);
    let compact_transport = !fullscreen_preview && preview_w < full_min;
    let compact_clock = preview_w < transport_fixed_px(compact_transport) + CLOCK_DOUBLE_MILLIS_MIN;
    let list_tier = if list_w >= LIST_FULL_MIN {
        CueListTier::Full
    } else if list_w >= LIST_COMPACT_MIN {
        CueListTier::Compact
    } else {
        CueListTier::Minimal
    };
    SubtitleBodyLayout {
        content_w,
        show_list,
        inspector_fixed,
        inspector_drawer,
        preview_w,
        list_w,
        compact_transport,
        compact_clock,
        list_tier,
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

/// 检查器开合的存在感与滑入位移：离场期间仍保持挂载（调用方用绝对定位覆盖层
/// 避免挤压布局），进度用于透明度。每帧在挂载判断前无条件采样两者，卸载期间
/// 滑入弹簧直接归位到关闭偏移，不再为不可见尾段请求帧。
/// 返回 `(should_render, opacity, slide_x)`。
pub(crate) fn inspector_presence(
    app: &OneAsrApp,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> (bool, f32, Pixels) {
    let open = app.style_state().inspector_open;
    let sample = motion::presence_sample(
        "se-inspector-presence",
        open,
        cx.theme().motion_tokens().duration_fast,
        window,
        cx,
    );
    let distance = cx
        .theme()
        .motion_tokens()
        .distance_medium
        .to_pixels(window.rem_size());
    let slide_x = motion::overlay_slide_offset(
        "se-inspector-presence",
        open,
        sample.should_render(),
        distance,
        window,
        cx,
    );
    (
        sample.should_render(),
        sample.progress.clamp(0.0, 1.0),
        slide_x,
    )
}

#[derive(Clone, Copy)]
pub(crate) struct InspectorFrame {
    pub fixed: bool,
    pub opacity: f32,
    pub slide_x: Pixels,
    pub interactive: bool,
    pub drawer_w: f32,
}

pub fn inspector(
    app: &OneAsrApp,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
    frame: InspectorFrame,
) -> AnyElement {
    let InspectorFrame {
        fixed,
        opacity,
        slide_x,
        interactive,
        drawer_w,
    } = frame;
    let is_drawer = drawer_w > 0.0;
    let ink = ink(cx);
    let state = app.style_state();
    let Some(controls) = state.controls() else {
        return div().into_any_element();
    };
    let has_doc = app.subtitle_state().is_some();
    let burn_reason = app.burn_block_reason();

    let close_btn: AnyElement = if interactive {
        btn::icon("se-inspector-close", IconName::X, t(L::SE_STYLE_TOGGLE))
            .small()
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.toggle_style_inspector(window, cx);
            }))
            .into_any_element()
    } else {
        div()
            .size(px(24.))
            .flex()
            .items_center()
            .justify_center()
            .child(Icon::new(IconName::X).size(px(14.)).text_color(ink.muted))
            .into_any_element()
    };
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
        .child(close_btn);

    let cards = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(space::S2))
        .pl(px(space::S2))
        .py(px(space::S2))
        .pr(px(size::SCROLLBAR_GUTTER + space::S1))
        .child(style_card(app, window, interactive, cx))
        .child(sample_card(app, cx))
        .child(output_card(
            app,
            has_doc,
            burn_reason,
            interactive,
            window,
            cx,
        ));
    let scroll_view: AnyElement = if interactive {
        div()
            .id("se-inspector-scroll")
            .test_support()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .w_full()
            .track_scroll(&state.scroll)
            .overflow_y_scroll()
            .child(cards)
            .into_any_element()
    } else {
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .child(cards.relative().top(state.scroll.offset().y))
            .into_any_element()
    };
    let body = div()
        .relative()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .child(scroll_view)
        .when(interactive, |el| {
            el.child(Scrollbar::vertical(&state.scroll).mode(ScrollbarMode::Always))
        });

    // 外层裁切框钉在最终布局槽位上（固定 PANEL_W），内层面板按弹簧位移左右滑动：
    // 弹簧过冲和阴影都被裁在外框内，不会越过上/下或左缘污染相邻列表与预览，
    // `se-inspector` 的外框宽度与位置在动画期间也保持稳定。
    div()
        .id(if interactive {
            "se-inspector"
        } else {
            "se-inspector-exiting"
        })
        .test_support()
        .when(interactive, |el| el.track_focus(&controls.focus))
        .when(fixed || is_drawer, |el| {
            el.w(px(if is_drawer { drawer_w } else { PANEL_W }))
                .flex_shrink_0()
        })
        .when(!fixed && !is_drawer, |el| el.flex_1().min_w_0())
        .h_full()
        .overflow_hidden()
        .child(
            div()
                .id("se-inspector-panel")
                .test_support()
                .relative()
                .left(slide_x)
                .w_full()
                .h_full()
                .flex()
                .flex_col()
                .border_l_1()
                .border_color(ink.border)
                .bg(ink.raised)
                .shadow_lg()
                .opacity(opacity)
                .child(header)
                .child(body)
                .when(is_drawer, |el| {
                    el.child(inspector_drawer_footer(app, ink, interactive, cx))
                }),
        )
        .into_any_element()
}

fn inspector_drawer_footer(
    _app: &OneAsrApp,
    ink: crate::design::Ink,
    interactive: bool,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let label = t(L::SE_COLLAPSE_INSPECTOR);
    let bar = div()
        .id("se-inspector-drawer-footer")
        .test_support()
        .w_full()
        .h(px(36.))
        .flex_shrink_0()
        .px(px(space::S3))
        .flex()
        .items_center()
        .border_t_1()
        .border_color(ink.border)
        .bg(ink.surface);
    if interactive {
        bar.child(
            btn::ghost("se-inspector-drawer-collapse")
                .small()
                .icon(IconName::ChevronRight)
                .label(label)
                .accessibility_label(label)
                .tooltip(label)
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.toggle_style_inspector(window, cx);
                })),
        )
        .into_any_element()
    } else {
        bar.child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S1))
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .child(Icon::new(IconName::ChevronRight).small())
                .child(label),
        )
        .into_any_element()
    }
}

fn section_card(
    id: impl Into<ElementId>,
    icon: IconName,
    title: &'static str,
    trailing: Option<AnyElement>,
    ink: &crate::design::Ink,
    children: Vec<AnyElement>,
) -> AnyElement {
    div()
        .id(id)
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

pub(super) fn preview(
    app: &OneAsrApp,
    layout: SubtitleBodyLayout,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let name = video_name(app);
    let narrow_header = layout.preview_w < 380.0;
    let pick_label = t(L::SE_VIDEO_PICK);
    let name_tip = name.clone().filter(|n| {
        preview_title_needs_tooltip(
            n,
            layout.preview_w,
            app.style_state().video.is_some(),
            narrow_header,
            pick_label,
        )
    });
    let pick_btn = if narrow_header {
        btn::icon("se-preview-pick-video", IconName::FolderOpen, pick_label)
            .small()
            .tooltip(pick_label)
    } else {
        btn::ghost("se-preview-pick-video")
            .small()
            .icon(IconName::FolderOpen)
            .label(pick_label)
            .tooltip(pick_label)
    }
    .accessibility_label(pick_label)
    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.pick_link_video(cx)));
    let capture_view = cx.entity();
    div()
        .id("se-preview-card")
        .test_support()
        .relative()
        .h_full()
        .min_w_0()
        .flex()
        .flex_col()
        .bg(ink.surface)
        .border_r_1()
        .border_color(ink.border)
        .child(
            canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    register_preview_scrub_capture(window, capture_view.clone());
                },
            )
            .absolute()
            .inset_0()
            .size_full(),
        )
        .child(
            div()
                .flex()
                .items_center()
                .flex_shrink_0()
                .gap(px(space::S2))
                .h(px(34.))
                .px(px(space::S3))
                .child(Icon::new(IconName::Video).small().text_color(ink.muted))
                .child({
                    let title_el = div()
                        .id("se-preview-name")
                        .test_support()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .child(name.unwrap_or_else(|| t(L::SE_PREVIEW_TITLE).to_owned()));
                    match name_tip {
                        Some(tip) => title_el.tooltip(move |window, cx| {
                            tooltip_view("se-preview-name-tooltip", tip.clone(), window, cx)
                        }),
                        None => title_el,
                    }
                })
                .child(pick_btn)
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
        .child(preview_stage(app, window, cx))
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .flex_col()
                .bg(ink.surface)
                .border_t_1()
                .border_color(ink.border)
                .child(preview_scrubber(
                    app,
                    ScrubberSurface::Inline,
                    true,
                    window,
                    cx,
                ))
                .child(transport_controls(app, false, layout, true, window, cx)),
        )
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

fn est_meta_text_px(text: &str) -> f32 {
    text.chars()
        .map(|c| match c {
            'W' | 'M' | '@' | '%' => 11.0,
            _ if c.is_ascii() => 6.8,
            _ => 12.0,
        })
        .sum()
}

fn tooltip_view(id: &'static str, text: String, window: &mut Window, cx: &mut App) -> AnyView {
    gpui_kit::component::tooltip::Tooltip::element(move |_, _| {
        div()
            .id(id)
            .test_support()
            .aria_label(text.clone())
            .max_w(px(480.0))
            .text_size(px(fs::META))
            .child(text.clone())
    })
    .build(window, cx)
}

/// 预览顶栏文件名是否会被省略号截断（用于只在截断时挂完整文件名 tooltip）。
pub(crate) fn preview_title_needs_tooltip(
    name: &str,
    preview_w: f32,
    has_video: bool,
    narrow_header: bool,
    pick_label: &str,
) -> bool {
    let pick_w = if narrow_header {
        24.0
    } else {
        est_meta_text_px(pick_label) + 16.0 + space::S2 * 2.0
    };
    let budget = preview_w
        - space::S3 * 2.0
        - 16.0
        - 3.0 * space::S2
        - pick_w
        - if has_video { 24.0 + space::S2 } else { 0.0 };
    est_meta_text_px(name) > budget.max(24.0)
}

fn preview_stage(app: &OneAsrApp, window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let state = app.style_state();
    let ink = ink(cx);
    let now = state.position_ms;
    let duration_fast = cx.theme().motion_tokens().duration_fast;
    let dark_t = transition(
        "se-preview-stage-tone",
        if stage_is_dark(app) { 1.0 } else { 0.0 },
        Transition::new(duration_fast),
        window,
        cx,
    );
    let picture_t = transition(
        "se-preview-picture-border",
        if state.frame_image.is_some() {
            1.0
        } else {
            0.0
        },
        Transition::new(duration_fast),
        window,
        cx,
    );
    let (stage_w, stage_h) = state.preview_stage_size.get();
    let dims = state.video.as_ref().and_then(|v| v.dimensions).or_else(|| {
        state.frame_image.as_ref().map(|frame| {
            let size = frame.size(0);
            (size.width.0 as u32, size.height.0 as u32)
        })
    });
    let picture_rect = super::subtitle_overlay::contained_video_rect(stage_w, stage_h, dims);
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
        .bg(btn::lerp_color(ink.raised, black(), dark_t))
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
    let picture_frame = div()
        .absolute()
        .left(px(picture_rect.left))
        .top(px(picture_rect.top))
        .w(px(picture_rect.width))
        .h(px(picture_rect.height))
        .border_1()
        .border_color(btn::lerp_color(
            ink.border.alpha(0.0),
            white().alpha(0.16),
            picture_t,
        ));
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
        .child(picture_frame)
        .when_some(active, |el, (active_ix, cue)| {
            let rect = picture_rect;
            // 字幕与全屏悬浮控制栏相互独立，严格按字幕样式与视频画幅渲染，不随浮层显隐跳动。
            let highlight = app.karaoke_highlight_range(cue, now);
            let style = state
                .hover_scene
                .and_then(oneasr_core::subtitle::styled::preset_by_id)
                .or_else(|| {
                    app.subtitle_state()
                        .map(|doc| doc.doc.effective_style_for(active_ix).clone())
                })
                .unwrap_or_else(|| app.effective_style());
            let preview_family = app.preview_font_family(&style.font_name);
            el.child(super::subtitle_overlay::render_subtitle_overlay(
                &style,
                rect,
                (0., 0.),
                cue,
                highlight,
                &preview_family,
                dims,
            ))
        });

    stage.into_any_element()
}
fn transport_menu_chord(
    id: &str,
    overrides: &std::collections::BTreeMap<String, String>,
) -> keymap::KeyChord {
    let platform = crate::i18n::ShortcutPlatform::current();
    keymap::command_by_id(id)
        .map(|spec| keymap::effective_chord(spec, overrides, platform))
        .unwrap_or_default()
}

fn transport_more_menu(_app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let more_label = t(L::SE_TRANSPORT_MORE);
    let app_entity = cx.entity();
    btn::icon("se-transport-more", IconName::Ellipsis, more_label)
        .small()
        .accessibility_label(more_label)
        .tooltip(more_label)
        .dropdown_menu_with_anchor(Anchor::BottomRight, move |menu, _w, cx| {
            let app = app_entity.read(cx);
            let duration_ms = app.transport_duration();
            let blocked = app.range_playback_blocked();
            let loop_on = app.style_state().timeline.loop_cue;
            let muted = app.style_state().audio.muted();
            let overrides = &app.settings().keybindings;
            menu.item(
                OneAsrMenuItem::new(t(L::SE_SEEK_BACK))
                    .icon(IconName::RotateCcw)
                    .shortcut_chord(transport_menu_chord("seek-back-5", overrides))
                    .disabled(duration_ms == 0)
                    .on_click({
                        let a = app_entity.clone();
                        move |_, w, cx| a.update(cx, |this, cx| this.seek_by_ms(-5_000, w, cx))
                    }),
            )
            .item(
                OneAsrMenuItem::new(t(L::SE_SEEK_FWD))
                    .icon(IconName::RotateCw)
                    .shortcut_chord(transport_menu_chord("seek-forward-5", overrides))
                    .disabled(duration_ms == 0)
                    .on_click({
                        let a = app_entity.clone();
                        move |_, w, cx| a.update(cx, |this, cx| this.seek_by_ms(5_000, w, cx))
                    }),
            )
            .item(
                OneAsrMenuItem::new(t(L::SE_PREV_FRAME))
                    .icon(IconName::ChevronLeft)
                    .shortcut_chord(transport_menu_chord("frame-prev", overrides))
                    .disabled(duration_ms == 0)
                    .on_click({
                        let a = app_entity.clone();
                        move |_, w, cx| a.update(cx, |this, cx| this.step_frame(false, w, cx))
                    }),
            )
            .item(
                OneAsrMenuItem::new(t(L::SE_NEXT_FRAME))
                    .icon(IconName::ChevronRight)
                    .shortcut_chord(transport_menu_chord("frame-next", overrides))
                    .disabled(duration_ms == 0)
                    .on_click({
                        let a = app_entity.clone();
                        move |_, w, cx| a.update(cx, |this, cx| this.step_frame(true, w, cx))
                    }),
            )
            .item(OneAsrMenuItem::separator())
            .item(
                OneAsrMenuItem::new(t(L::SE_LOOP_CUE))
                    .icon(IconName::Repeat1)
                    .shortcut_chord(transport_menu_chord("loop-cue", overrides))
                    .checked(loop_on)
                    .disabled(duration_ms == 0 || blocked)
                    .on_click({
                        let a = app_entity.clone();
                        move |_, w, cx| {
                            a.update(cx, |this, cx| {
                                if this.commit_and_focus_subtitles(w, cx) {
                                    this.toggle_loop_cue(cx);
                                }
                            })
                        }
                    }),
            )
            .item(
                OneAsrMenuItem::new(t(if muted { L::SE_UNMUTE } else { L::SE_MUTE }))
                    .icon(if muted {
                        IconName::VolumeX
                    } else {
                        IconName::Volume2
                    })
                    .shortcut_chord(transport_menu_chord("mute-toggle", overrides))
                    .checked(muted)
                    .disabled(duration_ms == 0)
                    .on_click({
                        let a = app_entity.clone();
                        move |_, w, cx| {
                            a.update(cx, |this, cx| {
                                if this.commit_and_focus_subtitles(w, cx) {
                                    this.toggle_playback_mute(cx);
                                }
                            })
                        }
                    }),
            )
        })
        .into_any_element()
}

fn transport_controls(
    app: &OneAsrApp,
    fullscreen: bool,
    layout: SubtitleBodyLayout,
    interactive: bool,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    if !interactive {
        return transport_controls_exiting(app, fullscreen, layout, cx);
    }
    let ink = ink(cx);
    let state = app.style_state();
    // 全屏铺满整窗，播控保持完整。预览列窄于完整栏时先藏 ±5 秒（键盘和时间轴仍可跳），
    // 再窄就去掉毫秒，让上一句/播放/下一句/循环/倍速/静音/全屏和 m:ss 不互相压住。
    let compact = !fullscreen && layout.compact_transport;
    let show_millis = fullscreen || !layout.compact_clock;
    let duration_ms = app.transport_duration();
    let clock = format_transport_clock(state.position_ms, duration_ms, show_millis);
    let clock_ms_tip = format_transport_clock(state.position_ms, duration_ms, true);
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
    let overrides = &app.settings().keybindings;
    let play_tip = format!(
        "{play_label} ({})",
        keymap::shortcut_hint("play-toggle", overrides)
    );
    let seek_back_tip = format!(
        "{} ({})",
        t(L::SE_SEEK_BACK),
        keymap::shortcut_hint("seek-back-5", overrides)
    );
    let seek_fwd_tip = format!(
        "{} ({})",
        t(L::SE_SEEK_FWD),
        keymap::shortcut_hint("seek-forward-5", overrides)
    );
    let loop_tip = format!(
        "{} ({})",
        t(L::SE_LOOP_CUE),
        keymap::shortcut_hint("loop-cue", overrides)
    );
    let prev_frame_tip = format!(
        "{} ({})",
        t(L::SE_PREV_FRAME),
        keymap::shortcut_hint("frame-prev", overrides)
    );
    let next_frame_tip = format!(
        "{} ({})",
        t(L::SE_NEXT_FRAME),
        keymap::shortcut_hint("frame-next", overrides)
    );
    let fullscreen_tip = if fullscreen {
        format!(
            "{} (Esc / {})",
            t(L::SE_EXIT_FULLSCREEN),
            keymap::shortcut_hint("fullscreen-toggle", overrides)
        )
    } else {
        format!(
            "{} ({})",
            t(L::SE_FULLSCREEN),
            keymap::shortcut_hint("fullscreen-toggle", overrides)
        )
    };
    let mute_shortcut = keymap::shortcut_hint("mute-toggle", overrides);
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
        .when_else(compact, |b| b.px(px(space::S2)), |b| b.px(px(space::S3)))
        .gap(px(space::S1))
        .when(!compact, |bar| {
            bar.child(transport_btn(
                "se-seek-back",
                IconName::RotateCcw,
                seek_back_tip,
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
                prev_frame_tip,
                duration_ms == 0,
                cx,
                |this, w, cx| this.step_frame(false, w, cx),
            ))
        })
        .child(transport_btn(
            "se-play-toggle",
            play_icon,
            play_tip,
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
                next_frame_tip,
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
                seek_fwd_tip,
                duration_ms == 0,
                cx,
                |this, _w, cx| this.seek_by_ms(5_000, _w, cx),
            ))
        })
        .when(!compact, |bar| {
            bar.child({
                let blocked = app.range_playback_blocked();
                let tip = if blocked {
                    t(L::SE_RANGE_NEEDS_CONTIGUOUS).to_owned()
                } else {
                    loop_tip.clone()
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
                        .tooltip(t(L::SE_SPEED_TIP))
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
        .when(!compact, |bar| {
            bar.child(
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
                            &mute_shortcut,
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
        })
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
                    CLOCK_DOUBLE_MILLIS_MIN
                } else if compact {
                    CLOCK_COMPACT_SHORT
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
                .when(!show_millis, |el| {
                    let tip = clock_ms_tip.clone();
                    el.tooltip(move |window, cx| {
                        tooltip_view("se-clock-ms-tooltip", tip.clone(), window, cx)
                    })
                })
                .child(clock),
        )
        .when(compact, |bar| bar.child(transport_more_menu(app, cx)))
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
            fullscreen_tip,
            !fullscreen && app.subtitle_state().is_none() && state.video.is_none(),
            cx,
            OneAsrApp::toggle_preview_fullscreen,
        ))
        .into_any_element()
}

/// 全屏底栏退场期的纯绘制播控快照：保留行高与视觉节奏，但不创建任何按钮、
/// 焦点句柄、事件监听或悬停态（不插命中框），让点击穿透到下层视频舞台。
fn transport_controls_exiting(
    app: &OneAsrApp,
    fullscreen: bool,
    layout: SubtitleBodyLayout,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let state = app.style_state();
    let compact = !fullscreen && layout.compact_transport;
    let show_millis = fullscreen || !layout.compact_clock;
    let clock = format_transport_clock(state.position_ms, app.transport_duration(), show_millis);
    let speed = state.audio.speed();
    let speed_label = crate::app::subtitle_audio::format_playback_speed(speed);
    let speed_modified = (speed - 1.0).abs() > 1e-4;
    let muted = state.audio.muted();
    let icon_box = |icon: IconName| {
        div()
            .size(px(TRANSPORT_ICON))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .child(Icon::new(icon).size(px(14.)).text_color(ink.muted))
    };
    let speed_box = div()
        .w(px(TRANSPORT_SPEED))
        .h(px(TRANSPORT_ICON))
        .px(px(space::S2))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(space::S1))
        .text_size(px(fs::META))
        .font_features(crate::design::tabular())
        .text_color(if speed_modified {
            ink.accent
        } else {
            ink.muted
        })
        .child(speed_label)
        .child(
            Icon::new(IconName::ChevronDown)
                .size(px(12.0))
                .text_color(if speed_modified {
                    ink.accent
                } else {
                    ink.faint
                }),
        );
    let clock_el = div()
        .when_else(
            fullscreen || !compact,
            |el| {
                el.when(fullscreen, |e| e.pl(px(space::S2)).justify_start())
                    .when(!fullscreen, |e| e.flex_1().justify_end())
            },
            |el| el.flex_1().justify_end(),
        )
        .flex_shrink_0()
        .min_w(px(if show_millis {
            CLOCK_DOUBLE_MILLIS_MIN
        } else if compact {
            CLOCK_COMPACT_SHORT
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
        .child(clock);
    let bar = div()
        .flex()
        .items_center()
        .flex_shrink_0()
        .h(px(TRANSPORT_ROW_H))
        .when_else(compact, |b| b.px(px(space::S2)), |b| b.px(px(space::S3)))
        .gap(px(space::S1))
        .when(!compact, |b| b.child(icon_box(IconName::RotateCcw)))
        .child(icon_box(IconName::SkipBack))
        .when(fullscreen, |b| b.child(icon_box(IconName::ChevronLeft)))
        .child(icon_box(if state.playing {
            IconName::Pause
        } else {
            IconName::Play
        }))
        .when(fullscreen, |b| b.child(icon_box(IconName::ChevronRight)))
        .child(icon_box(IconName::SkipForward))
        .when(!compact, |b| b.child(icon_box(IconName::RotateCw)))
        .when(!compact, |b| b.child(icon_box(IconName::Repeat1)))
        .child(speed_box)
        .when(!compact, |b| {
            b.child(icon_box(if muted {
                IconName::VolumeX
            } else {
                IconName::Volume2
            }))
        })
        .child(clock_el)
        .when(compact, |b| b.child(icon_box(IconName::Ellipsis)));
    let bar = if fullscreen {
        bar.child(div().flex_1())
            .child(icon_box(IconName::Pin))
            .child(
                div()
                    .h(px(TRANSPORT_ICON))
                    .px(px(space::S2))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(space::S1))
                    .text_size(px(fs::META))
                    .text_color(ink.muted)
                    .child(
                        Icon::new(IconName::SlidersHorizontal)
                            .size(px(14.))
                            .text_color(ink.muted),
                    )
                    .child(t(L::SE_STYLE_TOGGLE)),
            )
    } else {
        bar
    };
    bar.child(icon_box(if fullscreen {
        IconName::Minimize2
    } else {
        IconName::Maximize2
    }))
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
    // 播控条上方常驻进度条（普通 20px / 全屏 22px），且倍速按钮在 42px 播控行里垂直居中：
    // 把胶囊抬过进度条整行，避免盖住可拖动的滑块轨道。
    let scrubber_h = if fullscreen {
        FULLSCREEN_SCRUBBER_H
    } else {
        INLINE_SCRUBBER_H
    };
    let lift = px(scrubber_h + (TRANSPORT_ROW_H - TRANSPORT_ICON) * 0.5);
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
                    el.role(Role::Button).on_click(cx.listener(
                        move |this, _: &ClickEvent, window, cx| {
                            cx.stop_propagation();
                            this.pick_playback_speed(preset, window, cx);
                        },
                    ))
                })
                // 退场档位只留绘制与 disabled 标记，角色已卸载、不挂 hitbox。
                .when(!open, |el| el.aria_disabled(true))
                .child(label)
                .into_any_element()
        })
        .collect();

    // 逻辑关闭立即去掉 Role::Group 与 .occlude()：退场胶囊只做纯绘制淡入滑出，
    // 不再拦截或遮挡底下的预览画面点击；打开态才挂角色、遮罩和外部点击关闭。
    let capsule = div()
        .id(if open {
            "se-speed-popover"
        } else {
            "se-speed-popover-exiting"
        })
        .test_support()
        .p(px(PAD))
        .rounded_full()
        .bg(ink.surface)
        .border_1()
        .border_color(ink.control)
        .shadow_lg()
        .opacity(opacity)
        .when(open, |el| {
            let trigger_bounds = trigger_bounds.clone();
            el.role(Role::Group)
                .aria_label(t(L::SE_PLAYBACK_SPEED))
                .occlude()
                .on_mouse_down_out(cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    if e.button != MouseButton::Left || !trigger_bounds.get().contains(&e.position)
                    {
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum ScrubberSurface {
    Inline,
    Fullscreen,
}

fn scrub_to(app: &mut OneAsrApp, x: Pixels, cx: &mut Context<OneAsrApp>) {
    let (left, width) = app.style_state().preview_scrub_bounds.get();
    let rel_x = (f32::from(x) - left).clamp(0., width.max(0.));
    app.subtitle_style.preview_scrub_hover_x.set(Some(rel_x));
    app.subtitle_style.suppress_karaoke = false;
    app.subtitle_style.position_ms =
        fullscreen_scrub_ms(x.into(), left, width, app.transport_duration());
    app.schedule_frame(cx);
    if app.preview_fullscreen() {
        app.bump_fullscreen_hud(cx);
    }
    cx.notify();
    cx.stop_propagation();
}

fn end_scrub(
    app: &mut OneAsrApp,
    _: &MouseUpEvent,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) {
    if app.style_state().is_preview_scrubbing() {
        let was_fullscreen = app.preview_fullscreen();
        app.finish_scrub(window, cx);
        if was_fullscreen {
            app.bump_fullscreen_hud(cx);
        }
        cx.stop_propagation();
    }
}

fn preview_scrubber(
    app: &OneAsrApp,
    surface: ScrubberSurface,
    interactive: bool,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let state = app.style_state();
    let bounds = state.preview_scrub_bounds.clone();
    let duration_ms = app.transport_duration();
    let enabled = duration_ms > 0;
    let fraction = (state.position_ms as f32 / duration_ms.max(1) as f32).min(1.);
    let (el_id, spring_id, height) = match surface {
        ScrubberSurface::Inline => (
            "se-preview-scrubber",
            "se-preview-scrub-thumb",
            INLINE_SCRUBBER_H,
        ),
        ScrubberSurface::Fullscreen => {
            ("se-fs-scrubber", "se-fs-scrub-thumb", FULLSCREEN_SCRUBBER_H)
        }
    };
    let hover_x_state = state.preview_scrub_hover_x.clone();
    let hover_x = if interactive && enabled {
        hover_x_state.get()
    } else {
        None
    };
    let scrubbing = interactive && enabled && state.is_preview_scrubbing();
    let target_d = if hover_x.is_some() || scrubbing {
        14.0
    } else {
        10.0
    };
    // 官方 spring 自带 reduce-motion 落位与静止零帧；直径变化只改绝对定位绘制，不占布局。
    let thumb_d = spring(
        spring_id,
        px(target_d),
        motion::spring_control(cx),
        window,
        cx,
    );
    let d = f32::from(thumb_d);
    let track_h = 4.0;
    let track_top = (height - track_h) * 0.5;
    let track_center_y = height * 0.5;
    let coverage = if enabled {
        app.subtitle_state()
            .map(|doc| {
                cue_coverage_runs(
                    doc.doc.cues().iter().map(|c| (c.start_ms, c.end_ms)),
                    duration_ms,
                    160,
                )
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    let track_bg = if enabled {
        ink.fg.alpha(0.14)
    } else {
        ink.fg.alpha(0.08)
    };
    let mut track = div()
        .absolute()
        .top(px(track_top))
        .w_full()
        .h(px(track_h))
        .rounded_full()
        .overflow_hidden()
        .bg(track_bg);
    for (s, e) in coverage {
        track = track.child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(relative(s))
                .w(relative((e - s).max(0.002)))
                .bg(ink.fg.alpha(0.20)),
        );
    }
    if enabled {
        track = track.child(
            div()
                .relative()
                .h_full()
                .w(relative(fraction))
                .rounded_full()
                .bg(ink.accent),
        );
    }

    let (_, track_w) = bounds.get();
    let tip = if interactive
        && enabled
        && !state.speed_popover_open
        && (scrubbing || hover_x.is_some())
    {
        let (tip_ms, raw_x) = if scrubbing {
            (state.position_ms, fraction * track_w)
        } else {
            let hx = hover_x.unwrap_or(0.).clamp(0., track_w.max(0.));
            let ms = if track_w > 0. {
                fullscreen_scrub_ms(hx, 0., track_w, duration_ms)
            } else {
                state.position_ms
            };
            (ms, hx)
        };
        let text = format_scrub_tip(tip_ms, scrubbing);
        let est_w = (text.len() as f32 * 7.5 + 16.0).max(46.0);
        let left = (raw_x - est_w * 0.5).clamp(0., (track_w - est_w).max(0.));
        Some((text, left, est_w))
    } else {
        None
    };

    let mut base = div()
        .relative()
        .h(px(height))
        .mx(px(space::S3))
        .child(track);
    if interactive {
        base = base.child(
            canvas(
                move |b, _, _| bounds.set((b.origin.x.into(), b.size.width.into())),
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0()
            .size_full(),
        );
    }
    if enabled {
        base = base.child(
            div()
                .absolute()
                .top(px(track_center_y - d * 0.5))
                .left(relative(fraction))
                .ml(px(-d * 0.5))
                .size(px(d))
                .rounded_full()
                .bg(ink.accent),
        );
    }
    if let Some((text, left, est_w)) = tip {
        base = base.child(
            div()
                .absolute()
                .bottom(px(height + 2.))
                .left(px(left))
                .min_w(px(est_w))
                .h(px(22.))
                .px(px(space::S2))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(radius::CONTROL))
                .bg(ink.raised)
                .border_1()
                .border_color(ink.border)
                .shadow_sm()
                .text_size(px(fs::META))
                .text_color(ink.fg)
                .whitespace_nowrap()
                .font_features(crate::design::tabular())
                .child(text),
        );
    }

    if !interactive {
        return base.into_any_element();
    }

    let hover_for_cb = state.preview_scrub_hover_x.clone();
    let hover_for_move = state.preview_scrub_hover_x.clone();
    let bounds_for_move = state.preview_scrub_bounds.clone();
    let entity = cx.entity_id();
    let is_inline = surface == ScrubberSurface::Inline;
    base.id(el_id)
        .test_support()
        .aria_label(t(L::SE_FS_PROGRESS))
        .when(enabled, |el| el.cursor_ew_resize())
        .on_hover(move |is_hover, _, cx| {
            if !*is_hover && hover_for_cb.get().is_some() {
                hover_for_cb.set(None);
                cx.notify(entity);
            }
        })
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                if this.transport_duration() == 0 {
                    return;
                }
                if is_inline && !this.commit_and_focus_subtitles(window, cx) {
                    cx.stop_propagation();
                    return;
                }
                let resume = this.style_state().playing;
                this.stop_preview();
                this.subtitle_style.scrub = Some(ScrubSession {
                    source: ScrubSource::Preview,
                    resume,
                });
                scrub_to(this, e.position.x, cx);
            }),
        )
        .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _, cx| {
            let (left, width) = bounds_for_move.get();
            let rel_x = (f32::from(e.position.x) - left).clamp(0., width.max(0.));
            if this.style_state().is_preview_scrubbing()
                && e.pressed_button == Some(MouseButton::Left)
            {
                hover_for_move.set(Some(rel_x));
                scrub_to(this, e.position.x, cx);
            } else if this.transport_duration() > 0 {
                let prev = hover_for_move.get();
                if prev.is_none_or(|p| (p - rel_x).abs() > 0.5) {
                    hover_for_move.set(Some(rel_x));
                    cx.notify();
                }
            }
        }))
        .on_mouse_up(MouseButton::Left, cx.listener(end_scrub))
        .on_mouse_up_out(MouseButton::Left, cx.listener(end_scrub))
        .into_any_element()
}

/// 预览进度条拖动时的窗口级捕获：指针拖出控件或拖出窗口松手也要收尾，
/// 并且只处理 `ScrubSource::Preview`，绝不抢占底部局部波形时间轴的拖动。
fn register_preview_scrub_capture(window: &mut Window, view: Entity<OneAsrApp>) {
    window.on_mouse_event({
        let view = view.clone();
        move |event: &MouseMoveEvent, phase, window, cx| {
            if !phase.capture() {
                return;
            }
            view.update(cx, |this, cx| {
                if !this.style_state().is_preview_scrubbing() {
                    return;
                }
                if event.pressed_button == Some(MouseButton::Left) {
                    scrub_to(this, event.position.x, cx);
                } else {
                    let was_fullscreen = this.preview_fullscreen();
                    this.finish_scrub(window, cx);
                    if was_fullscreen {
                        this.bump_fullscreen_hud(cx);
                    }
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
            if this.style_state().is_preview_scrubbing() {
                let was_fullscreen = this.preview_fullscreen();
                this.finish_scrub(window, cx);
                if was_fullscreen {
                    this.bump_fullscreen_hud(cx);
                }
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
    let (inspector_visible, inspector_opacity, inspector_slide_x) =
        inspector_presence(app, window, cx);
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
    let mut stage = div()
        .flex_1()
        .min_w_0()
        .h_full()
        .relative()
        .flex()
        .flex_col()
        .overflow_hidden()
        .bg(black())
        .child(preview_stage(app, window, cx));
    if bottom_sample.should_render() {
        stage = stage.child(
            bar(
                if hud_visible {
                    "se-fs-controls"
                } else {
                    "se-fs-controls-exiting"
                },
                hud_visible,
            )
            .bottom(bottom_offset)
            .opacity(bottom_sample.progress.clamp(0.0, 1.0))
            .flex_col()
            .child(preview_scrubber(
                app,
                ScrubberSurface::Fullscreen,
                hud_visible,
                window,
                cx,
            ))
            .child(transport_controls(
                app,
                true,
                editor_body_layout(app, window),
                hud_visible,
                window,
                cx,
            )),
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
            if this.style_state().is_preview_scrubbing() {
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
            if k.key.eq_ignore_ascii_case("escape") && this.close_shortcut_sheet(cx) {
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
                    register_preview_scrub_capture(window, capture_view.clone());
                },
            )
            .absolute()
            .inset_0()
            .size_full(),
        )
        .child(stage)
        .when(open || inspector_visible, |row| {
            let panel = inspector(
                app,
                window,
                cx,
                InspectorFrame {
                    fixed: true,
                    opacity: inspector_opacity,
                    slide_x: inspector_slide_x,
                    interactive: open,
                    drawer_w: 0.0,
                },
            );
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
    label: impl Into<SharedString>,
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

pub(crate) fn preset_swatch(style: &oneasr_core::subtitle::styled::AssStyle) -> AnyElement {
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
    selected_ref: &str,
    state: &crate::app::subtitle_style::SubtitleStyleState,
    controls: &crate::app::subtitle_style::StyleControls,
    cx: &mut Context<OneAsrApp>,
    interactive: bool,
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
    if !interactive {
        let mut static_list = div()
            .flex()
            .flex_col()
            .gap(px(space::S1))
            .border_t_1()
            .border_color(ink.border)
            .pt(px(space::S2))
            .flex_shrink_0()
            .child(field_label(&ink, t(L::SE_USER_PRESETS)))
            .child(
                div()
                    .w_full()
                    .h(px(30.))
                    .px(px(space::S2))
                    .rounded(px(radius::CONTROL))
                    .border_1()
                    .border_color(ink.border)
                    .bg(ink.surface)
                    .flex()
                    .items_center()
                    .text_size(px(fs::META))
                    .text_color(ink.faint)
                    .child(save.to_owned()),
            );
        for preset in state.user_presets.presets() {
            static_list = static_list.child(
                row().child(preset_swatch(&preset.style)).child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .child(preset.name.clone()),
                ),
            );
        }
        return static_list.into_any_element();
    }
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
    let selected_user_id = match oneasr_core::subtitle::presets::parse_preset_ref(selected_ref) {
        Some(oneasr_core::subtitle::presets::PresetRef::User(id)) => Some(id),
        _ => None,
    };
    let current = selected_user_id.filter(|id| {
        state
            .user_presets
            .get(id)
            .is_some_and(|preset| preset.style == state.style.clone().clamped())
    });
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

fn english_subtitles(app: &OneAsrApp) -> bool {
    let Some(state) = app.subtitle_state() else {
        return false;
    };
    let mut letters = 0;
    let mut latin = 0;
    for ch in state
        .doc
        .cues()
        .iter()
        .take(12)
        .flat_map(|cue| cue.text.chars())
        .take(512)
        .filter(|ch| ch.is_alphabetic())
    {
        letters += 1;
        if ch.is_ascii_alphabetic() {
            latin += 1;
        }
    }
    letters > 0 && latin * 4 >= letters * 3
}

fn scene_example(app: &OneAsrApp, id: &str, cx: &App) -> AnyElement {
    let s = oneasr_core::subtitle::styled::preset_by_id(id).unwrap();
    let sample = t(L::SCENE_SAMPLE);
    let m = super::subtitle_overlay::scaled_metrics(&s, (0.21_f32).max(13. / s.font_size));
    let family = app.preview_font_family(&s.font_name);
    let highlight = s.karaoke_enabled.then(|| {
        0..sample
            .char_indices()
            .nth(2)
            .map_or(sample.len(), |(idx, _)| idx)
    });
    let text = super::subtitle_overlay::styled_text_layers(&s, sample, m, &family).child(
        div()
            .relative()
            .child(StyledText::new(sample).with_highlights(
                super::subtitle_overlay::karaoke_highlight_styles(&s, highlight),
            )),
    );
    let strip = div()
        .when(s.background_visible(), |el| {
            el.bg(crate::app::subtitle_style::hsla_of(s.background.color))
                .px(px(m.padding_x))
                .py(px(m.padding_y))
                .rounded(px(m.radius))
        })
        .child(text);
    div()
        .w_full()
        .h(px(29.))
        .flex()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .rounded(px(4.))
        .bg(ink(cx).muted)
        .child(strip)
        .into_any_element()
}

fn scene_grid(app: &OneAsrApp, interactive: bool, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let state = app.style_state();
    let style = &state.style;
    use oneasr_core::subtitle::{styled, ui_prefs::PresetCategory as Cat};
    let clamped = style.clone().clamped();
    let current = styled::matched_preset_id(&clamped)
        .filter(|id| styled::PRESETS.iter().any(|p| p.id == *id));
    let selected_user_name = state
        .user_presets
        .presets()
        .iter()
        .find(|preset| preset.style == clamped)
        .map(|preset| preset.name.as_str());
    let expanded = state.gallery;
    let category = state.prefs.category();
    let mut grid = div().w_full().flex().flex_col().gap(px(space::S1));
    let mut header = div().flex().items_center().gap(px(space::S1)).w_full();
    let default = style == &styled::preset_by_id("classic").unwrap_or_default()
        || style == &styled::AssStyle::default();
    let summary = if let Some(name) = selected_user_name {
        name
    } else if let Some(id) = current {
        i18n::se_preset_label(id)
    } else if default {
        t(L::SCENE_DEFAULT)
    } else {
        t(L::SCENE_CHANGED)
    };
    header = header.child(
        div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_size(px(fs::META))
            .text_color(ink.muted)
            .child(summary.to_string()),
    );
    let title = if expanded {
        t(L::SCENE_LESS)
    } else {
        t(L::SCENE_MORE)
    };
    header = header.child(
        btn::ghost("se-scenes")
            .small()
            .label(title)
            .accessibility_label(title)
            .icon(if expanded {
                IconName::ChevronUp
            } else {
                IconName::ChevronDown
            })
            .disabled(!interactive)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                let state = &mut this.subtitle_style;
                if state.gallery {
                    state.close_scenes()
                } else {
                    state.gallery = true;
                    state.hover_scene = None;
                }
                cx.notify();
            })),
    );
    grid = grid.child(header);
    if expanded {
        let mut tabs = div().flex().items_center().gap(px(2.)).w_full();
        for (cat, label) in [(Cat::All, L::SCENE_ALL), (Cat::Mine, L::SCENE_MINE)] {
            tabs = tabs.child(
                btn::ghost(ElementId::Name(format!("se-scenes-{}", cat.id()).into()))
                    .small()
                    .min_w_0()
                    .px(px(3.))
                    .flex_auto()
                    .label(t(label))
                    .accessibility_label(t(label))
                    .selected(category == cat)
                    .toggled(category == cat)
                    .disabled(!interactive)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.update_scene_prefs(|prefs| prefs.set_category(cat), cx)
                    })),
            );
        }
        grid = grid.child(tabs);
    }
    let mut ids = styled::recommended_preset_order(
        state.dimensions(),
        if english_subtitles(app) { "en" } else { "zh" },
    );
    if expanded {
        if category == Cat::Mine {
            ids.retain(|id| state.prefs.is_favorite(id));
        }
    } else {
        ids.sort_by_key(|id| !state.prefs.is_favorite(id));
        ids.truncate(4);
    }
    for pair in ids.chunks(2) {
        let mut row = div().w_full().flex().gap(px(space::S1));
        for &id in pair {
            let label = i18n::se_preset_label(id);
            let selected = current == Some(id);
            let example = scene_example(app, id, cx);
            let card = btn::secondary(ElementId::Name(format!("se-preset-{id}").into()))
                .small()
                .w_full()
                .min_w_0()
                .h(px(56.))
                .px(px(3.))
                .accessibility_label(label)
                .selected(selected)
                .toggled(selected)
                .disabled(!interactive)
                .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| {
                    this.apply_style_preset(id, w, cx)
                }))
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(2.))
                        .child(example)
                        .child(
                            div()
                                .w_full()
                                .truncate()
                                .text_size(px(fs::META))
                                .when(expanded, |el| el.pr(px(19.)))
                                .text_center()
                                .child(label),
                        ),
                );
            let mut cell = div()
                .relative()
                .min_w_0()
                .flex_1()
                .id(ElementId::Name(format!("se-scene-cell-{id}").into()))
                .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                    let state = &mut this.subtitle_style;
                    if interactive && *over && state.inspector_open {
                        state.hover_scene = Some(id);
                    } else if state.hover_scene == Some(id) {
                        state.hover_scene = None;
                    } else {
                        return;
                    }
                    cx.notify();
                }))
                .child(card);
            if expanded {
                let saved = state.prefs.is_favorite(id);
                let tip = t(if saved { L::SCENE_REMOVE } else { L::SCENE_ADD });
                cell = cell.child(
                    div().absolute().bottom(px(1.)).right(px(1.)).child(
                        btn::ghost(ElementId::Name(format!("se-favorite-{id}").into()))
                            .small()
                            .w(px(21.))
                            .h(px(21.))
                            .px(px(0.))
                            .icon(if saved {
                                IconName::StarFill
                            } else {
                                IconName::Star
                            })
                            .text_color(if saved { ink.accent } else { ink.muted })
                            .tooltip(tip)
                            .accessibility_label(tip)
                            .toggled(saved)
                            .disabled(!interactive)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.update_scene_prefs(
                                    |prefs| {
                                        prefs.toggle_favorite(id);
                                    },
                                    cx,
                                )
                            })),
                    ),
                );
            }
            row = row.child(cell);
        }
        if pair.len() == 1 {
            row = row.child(div().flex_1());
        }
        grid = grid.child(row);
    }
    grid.into_any_element()
}

fn style_card(
    app: &OneAsrApp,
    window: &mut Window,
    interactive: bool,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let state = app.style_state();
    let style = &state.style;
    let Some(controls) = state.controls() else {
        return div().into_any_element();
    };

    let mut content = vec![scene_grid(app, interactive, cx)];
    if state.gallery
        && state.prefs.category() == oneasr_core::subtitle::ui_prefs::PresetCategory::Mine
    {
        let matched_user_ref = {
            let clamped = style.clone().clamped();
            state
                .user_presets
                .presets()
                .iter()
                .find(|preset| preset.style == clamped)
                .map(|preset| oneasr_core::subtitle::presets::user_preset_ref(&preset.id))
                .unwrap_or_default()
        };
        content.push(user_preset_rows(
            &matched_user_ref,
            state,
            controls,
            cx,
            interactive,
        ));
    }
    let reset = t(L::SE_STYLE_RESET);
    let classic = oneasr_core::subtitle::styled::preset_by_id("classic").unwrap_or_default();
    let reset_disabled = style == &classic;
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
    let presets_card = section_card(
        "se-presets-section",
        IconName::Palette,
        t(L::SE_STYLE_TITLE),
        if interactive { Some(reset_btn) } else { None },
        &ink,
        content,
    );

    let parameter_cards = style_parameter_cards(
        app,
        StyleFields {
            style,
            controls,
            target: StyleEditTarget::Document,
        },
        app.subtitle_has_karaoke_words(),
        interactive,
        window,
        cx,
    );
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
        .children(parameter_cards)
        .into_any_element()
}

#[derive(Clone, Copy)]
struct StyleFields<'a> {
    style: &'a oneasr_core::subtitle::styled::AssStyle,
    controls: &'a crate::app::subtitle_style::StyleControls,
    target: StyleEditTarget,
}

fn id_prefix(target: StyleEditTarget) -> &'static str {
    match target {
        StyleEditTarget::Document => "se",
        StyleEditTarget::DefaultPreset => "ds",
    }
}

pub(crate) fn default_style_parameter_cards(
    app: &OneAsrApp,
    style: &oneasr_core::subtitle::styled::AssStyle,
    controls: &crate::app::subtitle_style::StyleControls,
    interactive: bool,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Vec<AnyElement> {
    style_parameter_cards(
        app,
        StyleFields {
            style,
            controls,
            target: StyleEditTarget::DefaultPreset,
        },
        true,
        interactive,
        window,
        cx,
    )
}

fn style_parameter_cards(
    app: &OneAsrApp,
    fields: StyleFields<'_>,
    has_karaoke: bool,
    interactive: bool,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Vec<AnyElement> {
    let ink = ink(cx);
    let style = fields.style;
    let target = fields.target;
    let prefix = id_prefix(fields.target);
    let mut out = Vec::with_capacity(3);
    // 2. 字体与字号：双列字体卡片（自带真实字体预览）+ 字体选择器 + 字号滑块。
    let open_tip = t(L::SE_FONT_OPEN_DIR);
    let refresh_tip = t(L::SE_FONT_REFRESH);
    let font_tools = if fields.target == StyleEditTarget::Document {
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(space::S1))
                .child(
                    btn::icon("se-open-fonts-dir", IconName::FolderOpen, open_tip)
                        .small()
                        .on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.open_fonts_dir(cx)),
                        ),
                )
                .child(
                    btn::icon("se-refresh-fonts", IconName::RefreshCw, refresh_tip)
                        .small()
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.refresh_subtitle_fonts(window, cx);
                        })),
                )
                .into_any_element(),
        )
    } else {
        None
    };
    let font_row: AnyElement = if !interactive {
        div()
            .w_full()
            .h(px(size::CONTROL_FIELD))
            .px(px(space::S2))
            .rounded(px(radius::CONTROL))
            .bg(ink.surface)
            .border_1()
            .border_color(ink.border)
            .flex()
            .items_center()
            .text_size(px(fs::META))
            .text_color(ink.muted)
            .truncate()
            .child(style.font_name.clone())
            .into_any_element()
    } else if fields.target == StyleEditTarget::DefaultPreset {
        div()
            .relative()
            .flex()
            .items_center()
            .gap(px(space::S2))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(fields.controls.font_input())),
            )
            .child(font_menu_button(fields.target, cx))
            .into_any_element()
    } else {
        let row_bounds = app.style_state().font_suggest.row_bounds.clone();
        let input_bounds = app.style_state().font_suggest.input_bounds.clone();
        let suggest_open = app.style_state().font_suggest.open;
        let suggest = font_suggest_popup(app, window, cx);
        div()
            .relative()
            .flex()
            .items_center()
            .gap(px(space::S2))
            .capture_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
                let mods = &ev.keystroke.modifiers;
                if mods.control || mods.platform || mods.alt || mods.shift {
                    return;
                }
                match ev.keystroke.key.as_str() {
                    "down" | "arrowdown" => {
                        this.step_font_suggest(true, window, cx);
                        cx.stop_propagation();
                    }
                    "up" | "arrowup" if suggest_open => {
                        this.step_font_suggest(false, window, cx);
                        cx.stop_propagation();
                    }
                    "escape" if suggest_open => {
                        this.close_font_suggest(true, window, cx);
                        cx.stop_propagation();
                    }
                    _ => {}
                }
            }))
            .child(
                canvas(move |b, _, _| row_bounds.set(b), |_, _, _, _| {})
                    .absolute()
                    .inset_0()
                    .size_full(),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .child(
                        canvas(move |b, _, _| input_bounds.set(b), |_, _, _, _| {})
                            .absolute()
                            .inset_0()
                            .size_full(),
                    )
                    .child(Input::new(fields.controls.font_input())),
            )
            .child(font_menu_button(fields.target, cx))
            .children(suggest)
            .into_any_element()
    };
    let mut font_children: Vec<AnyElement> = Vec::new();
    font_children.push(font_row);
    font_children.push(slider_row(
        fields,
        StyleSliderKind::FontSize,
        t(L::SE_FONT_SIZE),
        &format!("{}", style.font_size.round() as i64),
        false,
        interactive,
        cx,
    ));
    font_children.push(font_hint(&ink));
    let font_card = section_card(
        ElementId::Name(format!("{prefix}-font-section").into()),
        IconName::Type,
        t(L::SE_FONT),
        if interactive { font_tools } else { None },
        &ink,
        font_children,
    );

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
        color_row(
            fields,
            StyleColorKind::Primary,
            t(L::SE_TEXT_COLOR),
            interactive,
            cx,
        ),
        color_row(
            fields,
            StyleColorKind::Outline,
            t(L::SE_OUTLINE_COLOR),
            interactive,
            cx,
        ),
        slider_row(
            fields,
            StyleSliderKind::OutlineWidth,
            t(L::SE_OUTLINE_WIDTH),
            &format!("{:.1}", style.outline_width),
            false,
            interactive,
            cx,
        ),
        color_row(
            fields,
            StyleColorKind::Shadow,
            t(L::SE_SHADOW_COLOR),
            interactive,
            cx,
        ),
        slider_row(
            fields,
            StyleSliderKind::Shadow,
            t(L::SE_SHADOW),
            &format!("{:.1}", style.shadow),
            false,
            interactive,
            cx,
        ),
        divider(),
        toggle_row(
            target,
            StyleToggleKind::Bold,
            t(L::SE_BOLD),
            style.bold,
            false,
            interactive,
            cx,
        ),
        toggle_row(
            target,
            StyleToggleKind::Italic,
            t(L::SE_ITALIC),
            style.italic,
            false,
            interactive,
            cx,
        ),
        toggle_row(
            target,
            StyleToggleKind::Underline,
            t(L::SE_UNDERLINE),
            style.underline,
            false,
            interactive,
            cx,
        ),
        divider(),
        toggle_row(
            target,
            StyleToggleKind::Background,
            t(L::SE_BG_ENABLE),
            bg_on,
            false,
            interactive,
            cx,
        ),
    ];
    if interactive {
        if let Some(d) = sub_control_disclosure(
            if fields.target == StyleEditTarget::Document {
                "se-bg-disclosure"
            } else {
                "ds-bg-disclosure"
            },
            bg_on,
            bg_controls_body(fields, true, cx),
            bg_controls_body(fields, false, cx),
            window,
            cx,
        ) {
            appearance_children.push(d);
        }
    } else if bg_on {
        appearance_children.push(bg_controls_body(fields, false, cx));
    }
    appearance_children.push(divider());
    let karaoke_on = has_karaoke && style.karaoke_enabled;
    appearance_children.push(toggle_row(
        target,
        StyleToggleKind::Karaoke,
        t(L::SE_KARAOKE_ENABLE),
        karaoke_on,
        !has_karaoke,
        interactive,
        cx,
    ));
    if interactive {
        if let Some(d) = sub_control_disclosure(
            if fields.target == StyleEditTarget::Document {
                "se-karaoke-disclosure"
            } else {
                "ds-karaoke-disclosure"
            },
            karaoke_on,
            karaoke_controls_body(fields, true, cx),
            karaoke_controls_body(fields, false, cx),
            window,
            cx,
        ) {
            appearance_children.push(d);
        }
    } else if karaoke_on {
        appearance_children.push(karaoke_controls_body(fields, false, cx));
    }
    if !has_karaoke {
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
    let appearance_card = section_card(
        ElementId::Name(format!("{prefix}-appearance-section").into()),
        IconName::Sparkles,
        t(L::SE_APPEARANCE),
        None,
        &ink,
        appearance_children,
    );

    // 4. 位置与边距：九宫格与双边距滑块并排，紧凑直观。
    let layout_card = section_card(
        ElementId::Name(format!("{prefix}-layout-section").into()),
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
                .child(alignment_grid(fields, window, interactive, cx))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(space::S2))
                        .child(slider_row(
                            fields,
                            StyleSliderKind::MarginH,
                            t(L::SE_MARGIN_H),
                            &format!("{:.0}", style.margin_h),
                            false,
                            interactive,
                            cx,
                        ))
                        .child(slider_row(
                            fields,
                            StyleSliderKind::MarginV,
                            t(L::SE_MARGIN_V),
                            &format!("{:.0}", style.margin_v),
                            false,
                            interactive,
                            cx,
                        )),
                )
                .into_any_element(),
        ],
    );

    out.extend([font_card, appearance_card, layout_card]);
    out
}

/// 子控制区的展开/收起过渡：用 `presence_sample` 驱动同一进度的透明度与裁切高度，
/// 收起期内部只画非交互外观（不带控件 ID、焦点和事件），progress 归零即自然卸载，
/// 静止请求 0 帧；减弱动效按自然高度直接挂载或卸载，不请求帧。
fn sub_control_disclosure(
    id: &'static str,
    present: bool,
    open_content: AnyElement,
    closed_content: AnyElement,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Option<AnyElement> {
    let duration_fast = cx.theme().motion_tokens().duration_fast;
    let sample = motion::presence_sample(id, present, duration_fast, window, cx);
    if cx.reduce_motion() {
        if !present {
            return None;
        }
        return Some(
            div()
                .id(id)
                .test_support()
                .w_full()
                .child(open_content)
                .into_any_element(),
        );
    }
    if !sample.should_render() {
        return None;
    }

    let measured_entity = window.use_keyed_state(
        ElementId::Name(format!("{id}-measured-h").into()),
        cx,
        |_, _| Cell::new(0.0_f32),
    );
    let measured_h = measured_entity.read(cx).get();
    let progress = sample.progress.clamp(0.0, 1.0);
    let h = measured_h * progress;
    let content = if present {
        open_content
    } else {
        closed_content
    };
    let measured_for_cb = measured_entity.clone();
    Some(
        div()
            .w_full()
            // 按剩余进度抵消外层 section_card 的 space::S2 间距：
            // 归零卸载时不跳高，展开满格时保持正常底部留白。
            .mb(px(-space::S2 * (1.0 - progress)))
            .on_children_prepainted(move |bounds, window, cx| {
                let Some(first) = bounds.first() else {
                    return;
                };
                let content_h = f32::from(first.size.height);
                if content_h > 0.0 && (measured_for_cb.read(cx).get() - content_h).abs() > 0.05 {
                    measured_for_cb.read(cx).set(content_h);
                    if present {
                        window.request_animation_frame();
                    }
                }
            })
            .id(id)
            .test_support()
            .h(px(h))
            .overflow_hidden()
            .opacity(progress)
            .child(content)
            .into_any_element(),
    )
}

fn bg_controls_body(
    fields: StyleFields<'_>,
    interactive: bool,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    div()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(space::S2))
        .pl(px(space::S2))
        .border_l_2()
        .border_color(ink.accent.alpha(0.35))
        .child(color_row(
            fields,
            StyleColorKind::Background,
            t(L::SE_BG_COLOR),
            interactive,
            cx,
        ))
        .child(slider_row(
            fields,
            StyleSliderKind::Opacity,
            t(L::SE_BG_OPACITY),
            &format!(
                "{:.0}%",
                crate::app::subtitle_style::opacity_pct(fields.style.background.color[3])
            ),
            false,
            interactive,
            cx,
        ))
        .child(slider_row(
            fields,
            StyleSliderKind::PaddingX,
            t(L::SE_PAD_X),
            &format!("{}", fields.style.background.padding_x.round() as i64),
            false,
            interactive,
            cx,
        ))
        .child(slider_row(
            fields,
            StyleSliderKind::PaddingY,
            t(L::SE_PAD_Y),
            &format!("{}", fields.style.background.padding_y.round() as i64),
            false,
            interactive,
            cx,
        ))
        .child(slider_row(
            fields,
            StyleSliderKind::Radius,
            t(L::SE_RADIUS),
            &format!("{}", fields.style.background.radius.round() as i64),
            false,
            interactive,
            cx,
        ))
        .into_any_element()
}

fn karaoke_controls_body(
    fields: StyleFields<'_>,
    interactive: bool,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    div()
        .flex_shrink_0()
        .pl(px(space::S2))
        .border_l_2()
        .border_color(ink.accent.alpha(0.35))
        .child(color_row(
            fields,
            StyleColorKind::Karaoke,
            t(L::SE_KARAOKE_COLOR),
            interactive,
            cx,
        ))
        .into_any_element()
}

/// 退场面板的纯绘制按钮外观：与 `.small()` 按钮同高（24px），不带交互与命中框。
fn static_action_box(
    label: &'static str,
    icon: Option<IconName>,
    ink: &crate::design::Ink,
    solid: bool,
) -> AnyElement {
    div()
        .h(px(24.))
        .w_full()
        .px(px(space::S2))
        .rounded(px(radius::CONTROL))
        .border_1()
        .border_color(if solid { ink.accent } else { ink.border })
        .bg(if solid { ink.accent } else { ink.raised })
        .flex()
        .items_center()
        .justify_center()
        .gap(px(space::S1))
        .text_size(px(fs::META))
        .text_color(if solid { ink.on_accent } else { ink.muted })
        .when_some(icon, |el, icon| {
            el.child(Icon::new(icon).size(px(12.)).text_color(if solid {
                ink.on_accent
            } else {
                ink.muted
            }))
        })
        .child(label.to_owned())
        .into_any_element()
}

fn font_hint(ink: &crate::design::Ink) -> AnyElement {
    div()
        .text_size(px(fs::META))
        .text_color(ink.faint)
        .whitespace_normal()
        .child(t(L::SE_FONT_HINT).to_owned())
        .into_any_element()
}

struct FontStatusSlotArgs {
    font_id: &'static str,
    visual: crate::ui::motion::font_status::FontBadgeVisual,
    tip: String,
    checked: bool,
    target: StyleEditTarget,
}

fn builtin_font_status_slot(
    app_entity: Entity<OneAsrApp>,
    args: FontStatusSlotArgs,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let FontStatusSlotArgs {
        font_id,
        visual,
        tip,
        checked,
        target,
    } = args;
    let is_downloading = matches!(
        visual,
        crate::ui::motion::font_status::FontBadgeVisual::Downloading { .. }
    );
    let is_missing_or_failed = matches!(
        visual,
        crate::ui::motion::font_status::FontBadgeVisual::Missing
            | crate::ui::motion::font_status::FontBadgeVisual::Failed
    );
    let ink = ink(cx);
    let badge = crate::ui::motion::font_status::render_font_status_badge(
        font_id, visual, checked, &ink, window, cx,
    );
    let tip_shared: SharedString = tip.into();
    let app_click = app_entity.clone();
    div()
        .id(ElementId::Name(format!("font-dl-badge-{font_id}").into()))
        .test_support()
        .flex_none()
        .rounded(px(radius::CONTROL))
        // 菜单行高亮胶囊本身是不透明 ink.hover，徽章再铺不透明 ink.hover 会被吞掉；用状态层叠底。
        .hover(move |s| {
            if is_downloading || is_missing_or_failed {
                s.bg(ink.fg.opacity(crate::design::tokens::state_layer::HOVER))
            } else {
                s
            }
        })
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(tip_shared.clone()).build(window, cx)
        })
        .when(is_downloading || is_missing_or_failed, |el| {
            el.role(Role::Button)
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                })
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    app_click.update(cx, |this, cx| {
                        if is_downloading {
                            this.cancel_builtin_font_download(font_id, cx);
                        } else {
                            this.start_builtin_font_download(font_id, Some(target), cx);
                        }
                    });
                })
        })
        .child(badge)
        .into_any_element()
}

fn font_menu_button(target: StyleEditTarget, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let open_label = t(L::SE_OPEN_FONTS);
    let empty_label = t(L::SE_FONT_NONE);
    let app_entity = cx.entity();
    let menu_id = match target {
        StyleEditTarget::Document => "se-font-menu",
        StyleEditTarget::DefaultPreset => "ds-font-menu",
    };
    let button = btn::secondary(menu_id)
        .small()
        .accessibility_label(open_label)
        .tooltip(open_label);
    crate::ui::dropdown_button(&ink, button)
        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, cx| {
            // 下拉真正展开时才读取草稿、筛选并构建菜单项；关闭态渲染零开销。
            let (raw_groups, badge_snapshot) = {
                let app = app_entity.read(cx);
                let (current, draft_input) = match target {
                    StyleEditTarget::Document => {
                        let state = app.style_state();
                        (
                            state.style.font_name.clone(),
                            state
                                .controls()
                                .map(|c| c.font_input().read(cx).value().to_string())
                                .unwrap_or_default(),
                        )
                    }
                    StyleEditTarget::DefaultPreset => app
                        .default_style_draft()
                        .map(|draft| {
                            (
                                draft.style.font_name.clone(),
                                draft.controls.font_input().read(cx).value().to_string(),
                            )
                        })
                        .unwrap_or_default(),
                };
                // 输入中的草稿才是查询。文档字体可能是本机没有的字体或别名。
                let needle = Some(draft_input)
                    .filter(|draft| draft != &current)
                    .unwrap_or_default()
                    .trim()
                    .to_ascii_lowercase();
                (
                    app.font_groups_for_style(&needle, &current),
                    app.font_badge_snapshot(),
                )
            };
            cx.set_global(crate::app::subtitle_style::FontBadgeGlobal(badge_snapshot));
            let mut menu = menu.max_h(px(360.)).min_w(px(250.));
            let mut any = false;
            for group in raw_groups {
                if group.items.is_empty() {
                    continue;
                }
                if any {
                    menu = menu.item(OneAsrMenuItem::separator());
                }
                any = true;
                menu = menu.item(OneAsrMenuItem::new(group.title).disabled(true));
                for entry in group.items {
                    let app_click = app_entity.clone();
                    let family = entry.family;
                    let mut item = OneAsrMenuItem::new(entry.label);
                    if let Some((preview_family, languages)) = entry.preview {
                        item = item.font_preview(preview_family.into(), languages.into());
                    } else if let Some((_, languages, _)) = entry.builtin {
                        item = item.font_meta(languages.into());
                    }
                    if let Some((font_id, _, initial_installed)) = entry.builtin {
                        let initial_checked = entry.checked;
                        let app_badge = app_entity.clone();
                        let is_live_checked = move |cx: &App| {
                            cx.try_global::<crate::app::subtitle_style::FontBadgeGlobal>()
                                .and_then(|g| {
                                    let spec = oneasr_core::subtitle::fonts::builtin_by_id(font_id)?;
                                    let current = match target {
                                        StyleEditTarget::Document => &g.0.active_doc_font,
                                        StyleEditTarget::DefaultPreset => &g.0.active_default_font,
                                    };
                                    Some(
                                        current.eq_ignore_ascii_case(spec.ass_family)
                                            || current
                                                .eq_ignore_ascii_case(spec.typographic_family),
                                    )
                                })
                                .unwrap_or(initial_checked)
                        };
                        let check_for_trailing = is_live_checked;
                        let check_for_row = is_live_checked;
                        item = item
                            .keep_open(!initial_installed)
                            .live_checked(check_for_row)
                            .live_preview_family(move |cx| {
                                cx.try_global::<crate::app::subtitle_style::FontBadgeGlobal>()
                                    .and_then(|g| g.0.badges.get(font_id))
                                    .and_then(|(_, _, fam)| fam.as_deref())
                                    .map(|s| SharedString::from(s.to_owned()))
                            })
                            .trailing(move |window, cx| {
                                let checked_now = check_for_trailing(cx);
                                let (visual, tip) = cx
                                    .try_global::<crate::app::subtitle_style::FontBadgeGlobal>()
                                    .and_then(|g| {
                                        g.0.badges
                                            .get(font_id)
                                            .map(|(v, t, _)| (*v, t.clone()))
                                    })
                                    .unwrap_or_else(|| {
                                        (
                                            if initial_installed {
                                                crate::ui::motion::font_status::FontBadgeVisual::Ready
                                            } else {
                                                crate::ui::motion::font_status::FontBadgeVisual::Missing
                                            },
                                            String::new(),
                                        )
                                    });
                                builtin_font_status_slot(
                                    app_badge.clone(),
                                    FontStatusSlotArgs {
                                        font_id,
                                        visual,
                                        tip,
                                        checked: checked_now,
                                        target,
                                    },
                                    window,
                                    cx,
                                )
                            });
                        let app_row = app_click.clone();
                        menu = menu.item(item.checked(initial_checked).on_click(move |_, window, cx| {
                            app_row.update(cx, |this, cx| {
                                let installed_now = this.builtin_font_is_installed(font_id);
                                if installed_now {
                                    match target {
                                        StyleEditTarget::Document => {
                                            this.set_style_font(family.clone(), window, cx);
                                        }
                                        StyleEditTarget::DefaultPreset => {
                                            this.set_default_style_font(family.clone(), window, cx);
                                        }
                                    }
                                    if !initial_installed {
                                        crate::ui::menu::close_all(cx);
                                    }
                                } else {
                                    let is_dl = matches!(
                                        this.font_badge_visual(font_id, false),
                                        crate::ui::motion::font_status::FontBadgeVisual::Downloading { .. }
                                    );
                                    if is_dl {
                                        this.cancel_builtin_font_download(font_id, cx);
                                    } else {
                                        this.start_builtin_font_download(
                                            font_id,
                                            Some(target),
                                            cx,
                                        );
                                    }
                                }
                            });
                        }));
                    } else {
                        menu = menu.item(item.checked(entry.checked).on_click(
                            move |_, window, cx| {
                                app_click.update(cx, |this, cx| match target {
                                    StyleEditTarget::Document => {
                                        this.set_style_font(family.clone(), window, cx);
                                    }
                                    StyleEditTarget::DefaultPreset => {
                                        this.set_default_style_font(family.clone(), window, cx);
                                    }
                                });
                            },
                        ));
                    }
                }
            }
            if !any {
                menu = menu.item(OneAsrMenuItem::new(empty_label).disabled(true));
            }
            menu
        })
        .into_any_element()
}

fn font_suggest_popup(
    app: &OneAsrApp,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Option<AnyElement> {
    let state = app.style_state();
    if !state.font_suggest.open || crate::ui::menu::is_open(window, cx) {
        return None;
    }
    let ink = ink(cx);
    let needle = app.font_suggest_query(cx);
    let groups = app.font_groups_for(&needle);
    let row_bounds = state.font_suggest.row_bounds.get();
    let input_bounds = state.font_suggest.input_bounds.clone();
    let scroll = state.font_suggest.scroll.clone();
    let selected = state.font_suggest.selected;
    let panel_w = row_bounds.size.width.max(px(250.));
    let limit = px(320.);

    let mut total_h = 0.0_f32;
    let mut flat_ix = 0usize;
    let mut selected_geom: Option<(f32, f32)> = None;
    let mut items_ui: Vec<AnyElement> = Vec::new();
    let mut any = false;
    for group in &groups {
        if group.items.is_empty() {
            continue;
        }
        if any {
            items_ui.push(
                div()
                    .flex_none()
                    .h(px(9.))
                    .flex()
                    .items_center()
                    .child(div().h(px(1.)).w_full().bg(ink.border))
                    .into_any_element(),
            );
            total_h += 9.0;
        }
        any = true;
        items_ui.push(
            div()
                .flex_none()
                .flex()
                .items_center()
                .h(px(size::CONTROL_FIELD))
                .px(px(space::S2))
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(group.title.to_owned())
                .into_any_element(),
        );
        total_h += size::CONTROL_FIELD;
        for entry in &group.items {
            let h = if entry.preview.is_some() || entry.builtin.is_some() {
                46.0
            } else {
                size::CONTROL_FIELD
            };
            let ix = flat_ix;
            if selected == Some(ix) {
                selected_geom = Some((total_h, h));
            }
            let family_click = entry.family.clone();
            let builtin_meta = entry.builtin;
            let mut row = div()
                .id(("se-font-suggest-row", ix))
                .test_support()
                .role(Role::MenuItem)
                .aria_label(entry.label.clone())
                .when_some(
                    entry
                        .preview
                        .as_ref()
                        .map(|(_, langs)| *langs)
                        .or_else(|| entry.builtin.map(|(_, langs, _)| langs)),
                    |r, langs| r.aria_description(langs.to_owned()),
                )
                .when(entry.checked, |r| r.aria_toggled(accesskit::Toggled::True))
                .flex_none()
                .flex()
                .items_center()
                .h(px(h))
                .px(px(space::S2))
                .gap(px(space::S2))
                .text_size(px(fs::BODY))
                .text_color(ink.fg)
                .when(entry.checked && entry.builtin.is_some(), |r| {
                    r.rounded(px(radius::CONTROL))
                        .bg(ink.accent_soft.alpha(0.55))
                })
                // 菜单建议项用默认箭头光标；键盘由字体输入框 ↑/↓ 与 Enter 驱动。
                .on_mouse_move(cx.listener(move |this, _: &MouseMoveEvent, _, cx| {
                    if this.subtitle_style.font_suggest.selected != Some(ix) {
                        this.subtitle_style.font_suggest.selected = Some(ix);
                        cx.notify();
                    }
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                        // 必须抢在输入框 Blur 重置草稿之前处理点击。
                        cx.stop_propagation();
                        if let Some((font_id, _, _)) = builtin_meta
                            && !this.builtin_font_is_installed(font_id)
                        {
                            let is_dl = matches!(
                                this.font_badge_visual(font_id, false),
                                crate::ui::motion::font_status::FontBadgeVisual::Downloading { .. }
                            );
                            if is_dl {
                                this.cancel_builtin_font_download(font_id, cx);
                            } else {
                                this.start_builtin_font_download(
                                    font_id,
                                    Some(StyleEditTarget::Document),
                                    cx,
                                );
                            }
                            return;
                        }
                        this.set_style_font(family_click.clone(), window, cx);
                    }),
                );
            if let Some((preview_family, languages)) = &entry.preview {
                row = row.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .truncate()
                                .font_family(preview_family.clone())
                                .text_size(px(fs::BODY + 1.))
                                .line_height(px(19.))
                                .child(entry.label.clone()),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(fs::META - 1.))
                                .line_height(px(15.))
                                .text_color(ink.muted)
                                .child((*languages).to_owned()),
                        ),
                );
            } else if let Some((_, languages, _)) = entry.builtin {
                row = row.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .truncate()
                                .text_size(px(fs::BODY + 1.))
                                .line_height(px(19.))
                                .child(entry.label.clone()),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(fs::META - 1.))
                                .line_height(px(15.))
                                .text_color(ink.muted)
                                .child(languages.to_owned()),
                        ),
                );
            } else {
                row = row.child(div().flex_1().truncate().child(entry.label.clone()));
            }
            if let Some((font_id, _, _)) = entry.builtin {
                let installed = app.builtin_font_is_installed(font_id);
                let visual = app.font_badge_visual(font_id, installed);
                let tip = app.font_badge_tooltip(font_id, installed);
                let app_badge = cx.entity();
                row = row.child(builtin_font_status_slot(
                    app_badge,
                    FontStatusSlotArgs {
                        font_id,
                        visual,
                        tip,
                        checked: entry.checked,
                        target: StyleEditTarget::Document,
                    },
                    window,
                    cx,
                ));
            } else if entry.checked {
                row = row.child(Icon::new(IconName::Check).size(px(14.)));
            }
            items_ui.push(row.into_any_element());
            total_h += h;
            flat_ix += 1;
        }
    }
    if !any {
        let empty_label = t(L::SE_FONT_NONE);
        items_ui.push(
            div()
                .id("se-font-suggest-empty")
                .test_support()
                .aria_label(empty_label.to_owned())
                .flex_none()
                .flex()
                .items_center()
                .h(px(size::CONTROL_FIELD))
                .px(px(space::S2))
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(empty_label.to_owned())
                .into_any_element(),
        );
        total_h += size::CONTROL_FIELD;
    }

    let scrollable = px(total_h) > limit;
    let pill = selected_geom.map(|(y, h)| {
        let top = spring(
            "se-font-suggest-pill-y",
            px(y),
            motion::spring_snappy_px(),
            window,
            cx,
        );
        let height = spring(
            "se-font-suggest-pill-h",
            px(h),
            motion::spring_snappy_px(),
            window,
            cx,
        );
        div()
            .absolute()
            .top(top)
            .left_0()
            .right_0()
            .h(height)
            .rounded(px(radius::CONTROL))
            .bg(ink.hover)
    });

    let list = div()
        .id("se-font-suggest-scroll")
        .test_support()
        .relative()
        .flex()
        .flex_col()
        .max_h(limit)
        .overflow_y_scroll()
        .track_scroll(&scroll)
        .when(scrollable, |d| d.pr(px(size::SCROLLBAR_GUTTER)))
        .child(
            div()
                .id("se-font-suggest-pill-clip")
                .test_support()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(px(total_h))
                .overflow_hidden()
                .children(pill),
        )
        .children(items_ui);

    let panel = div()
        .id("se-font-suggest-popup")
        .test_support()
        .role(Role::Menu)
        .w(panel_w)
        .p(px(4.))
        .rounded(px(radius::CARD))
        .bg(ink.surface)
        .border_1()
        .border_color(ink.border)
        .shadow_lg()
        .on_mouse_down_out(cx.listener(move |this, e: &MouseDownEvent, window, cx| {
            if !input_bounds.get().contains(&e.position) {
                // 不清空草稿，方便紧接着点右侧 `⌄` 菜单时延续同一个筛选词。
                this.close_font_suggest(false, window, cx);
            }
        }))
        .child(div().relative().child(list).when(scrollable, |d| {
            d.child(
                Scrollbar::vertical(&scroll)
                    .id("se-font-suggest-scrollbar")
                    .mode(ScrollbarMode::Always),
            )
        }));

    let attach = Bounds::new(
        point(row_bounds.left(), row_bounds.bottom()),
        gpui_kit::size(px(0.), px(0.)),
    );
    Some(
        deferred(
            anchored()
                .anchor(Anchor::TopLeft)
                .attach(attach, Anchor::TopLeft)
                .offset(point(px(0.), px(space::S1)))
                .snap_to_window()
                .child(panel),
        )
        .with_priority(1000)
        .into_any_element(),
    )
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
    fields: StyleFields<'_>,
    kind: StyleSliderKind,
    label: &'static str,
    value_text: &str,
    disabled: bool,
    interactive: bool,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let header = div()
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
        );
    let row = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(1.0))
        .when(disabled, |el| el.opacity(0.45))
        .child(header);
    if !interactive {
        // 与 Slider 轨道同高（24px）的纯绘制滑轨，不注册 ID / 命中框。
        return row
            .child(
                div()
                    .w_full()
                    .h(px(24.))
                    .flex()
                    .items_center()
                    .child(div().w_full().h(px(4.)).rounded_full().bg(ink.control)),
            )
            .into_any_element();
    }
    row.id(ElementId::Name(
        format!("{}-slider-{}", id_prefix(fields.target), slider_name(kind)).into(),
    ))
    .test_support()
    .child(
        Slider::new(fields.controls.slider(kind))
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
    fields: StyleFields<'_>,
    kind: StyleColorKind,
    label: &'static str,
    interactive: bool,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let row = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(space::S2))
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .child(label.to_owned()),
        );
    if !interactive {
        // 与 small() ColorPicker 行高（实测 20px）一致的静态色块外观。
        return row
            .child(
                div()
                    .size(px(20.))
                    .rounded(px(radius::CONTROL))
                    .border_1()
                    .border_color(ink.border)
                    .bg(ink.surface),
            )
            .into_any_element();
    }
    let name = match kind {
        StyleColorKind::Primary => "primary",
        StyleColorKind::Outline => "outline",
        StyleColorKind::Shadow => "shadow",
        StyleColorKind::Karaoke => "karaoke",
        StyleColorKind::Background => "background",
    };
    row.id(ElementId::Name(
        format!("{}-color-{name}", id_prefix(fields.target)).into(),
    ))
    .test_support()
    .child(
        ColorPicker::new(fields.controls.picker(kind))
            .small()
            .accessibility_label(label),
    )
    .into_any_element()
}

fn toggle_row(
    target: StyleEditTarget,
    which: StyleToggleKind,
    label: &'static str,
    checked: bool,
    disabled: bool,
    interactive: bool,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let name = match which {
        StyleToggleKind::Karaoke => "karaoke",
        StyleToggleKind::Background => "bg",
        StyleToggleKind::Bold => "bold",
        StyleToggleKind::Italic => "italic",
        StyleToggleKind::Underline => "underline",
    };
    let id = format!("{}-toggle-{name}", id_prefix(target));
    let row = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(space::S2))
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(if disabled { ink.faint } else { ink.muted })
                .child(label.to_owned()),
        );
    if !interactive {
        return row
            .child(
                div()
                    .w(px(32.))
                    .h(px(20.))
                    .rounded_full()
                    .bg(if checked { ink.accent } else { ink.control })
                    .flex()
                    .items_center()
                    .px(px(2.))
                    .child(div().size(px(16.)).rounded_full().bg(ink.surface)),
            )
            .into_any_element();
    }
    row.child(
        Switch::new(ElementId::Name(id.into()))
            .checked(checked)
            .disabled(disabled)
            .accessibility_label(label)
            .on_change(cx.listener(move |this, on: &bool, _, cx| match target {
                StyleEditTarget::Document => this.set_style_toggle(which, *on, cx),
                StyleEditTarget::DefaultPreset => {
                    this.set_default_style_toggle(which, *on, cx);
                }
            })),
    )
    .into_any_element()
}

fn alignment_grid(
    fields: StyleFields<'_>,
    window: &mut Window,
    interactive: bool,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    use oneasr_core::subtitle::styled::AssAlignment;

    let ink = ink(cx);
    let prefix = id_prefix(fields.target);
    let current = fields.style.alignment;
    let selected_ix = AssAlignment::ALL
        .iter()
        .position(|alignment| *alignment == current)
        .unwrap_or(0);
    let (sel_row, sel_col) = (selected_ix / 3, selected_ix % 3);
    let target_x = px(sel_col as f32 * (ALIGN_CELL_W + space::S1));
    let target_y = px(sel_row as f32 * (ALIGN_CELL_H + space::S1));
    // 固定格子尺寸与间距：直接按目标像素坐标采样弹簧，不依赖量测回调，
    // 首帧即落在选中格上；spring 自带 reduce-motion 落位与静止零帧。
    let (hx, hy) = if interactive {
        (
            spring(
                ElementId::Name(format!("{prefix}-align-highlight-x").into()),
                target_x,
                motion::spring_snappy_px(),
                window,
                cx,
            ),
            spring(
                ElementId::Name(format!("{prefix}-align-highlight-y").into()),
                target_y,
                motion::spring_snappy_px(),
                window,
                cx,
            ),
        )
    } else {
        (target_x, target_y)
    };
    let highlight_base = div()
        .absolute()
        .left(hx)
        .top(hy)
        .w(px(ALIGN_CELL_W))
        .h(px(ALIGN_CELL_H))
        .rounded(px(radius::CONTROL))
        .bg(ink.accent_soft)
        .border_1()
        .border_color(ink.accent);
    let highlight: AnyElement = if interactive {
        highlight_base
            .id(ElementId::Name(format!("{prefix}-align-highlight").into()))
            .test_support()
            .into_any_element()
    } else {
        highlight_base.into_any_element()
    };

    let handles: Rc<Vec<FocusHandle>> = Rc::new(
        AssAlignment::ALL
            .iter()
            .map(|alignment| {
                crate::ui::keyed_tab_focus(
                    window,
                    cx,
                    ElementId::Name(format!("{prefix}-align-focus-{}", alignment.code()).into()),
                )
            })
            .collect(),
    );

    let mut rows = Vec::new();
    for row_ix in 0..3usize {
        let mut cells = Vec::new();
        for col_ix in 0..3usize {
            let index = row_ix * 3 + col_ix;
            let alignment = AssAlignment::ALL[index];
            let selected = alignment == current;
            let h = alignment.horizontal();
            let v = alignment.vertical();
            let label = t(crate::i18n::se_align_str(alignment)).to_owned();
            let bar = div()
                .w(px(10.0))
                .h(px(4.0))
                .rounded(px(2.0))
                .bg(if selected { ink.accent } else { ink.faint });
            // 格子自身不画选中底（底色与选中框全由底层滑动的 highlight 表达），
            // 九宫格统一铺 ink.surface 底；选中框滑动时不会被格子底色挡住。
            let base_cell = div()
                .w(px(ALIGN_CELL_W))
                .h(px(ALIGN_CELL_H))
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
                .child(bar);
            let cell: AnyElement = if interactive {
                let focus = handles[index].clone();
                let peers = handles.clone();
                let tip = label.clone();
                base_cell
                    .id(ElementId::Name(
                        format!("{prefix}-align-{}", alignment.code()).into(),
                    ))
                    .test_support()
                    .track_focus(&focus)
                    .tab_index(0)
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
                    .on_click(
                        cx.listener(move |this, _: &ClickEvent, _, cx| match fields.target {
                            StyleEditTarget::Document => this.set_style_alignment(alignment, cx),
                            StyleEditTarget::DefaultPreset => {
                                this.set_default_style_alignment(alignment, cx);
                            }
                        }),
                    )
                    .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
                        let m = &ev.keystroke.modifiers;
                        if m.control || m.platform || m.alt || m.shift {
                            return;
                        }
                        // 只接管方向键；Enter / Space 继续走 Role::Button 原生激活，避免一次按键触发两次。
                        let (dr, dc) = match ev.keystroke.key.as_str() {
                            "left" | "arrowleft" => (0isize, -1isize),
                            "right" | "arrowright" => (0, 1),
                            "up" | "arrowup" => (-1, 0),
                            "down" | "arrowdown" => (1, 0),
                            _ => return,
                        };
                        let next_r = (row_ix as isize + dr).clamp(0, 2) as usize;
                        let next_c = (col_ix as isize + dc).clamp(0, 2) as usize;
                        let next_ix = next_r * 3 + next_c;
                        if let Some(handle) = peers.get(next_ix) {
                            window.focus(handle, cx);
                        }
                        match fields.target {
                            StyleEditTarget::Document => {
                                this.set_style_alignment(AssAlignment::ALL[next_ix], cx);
                            }
                            StyleEditTarget::DefaultPreset => {
                                this.set_default_style_alignment(AssAlignment::ALL[next_ix], cx);
                            }
                        }
                        window.prevent_default();
                        cx.stop_propagation();
                    }))
                    .into_any_element()
            } else {
                base_cell.into_any_element()
            };
            cells.push(cell);
        }
        rows.push(div().flex().gap(px(space::S1)).children(cells));
    }
    let grid_w = 3.0 * ALIGN_CELL_W + 2.0 * space::S1;
    let grid_h = 3.0 * ALIGN_CELL_H + 2.0 * space::S1;
    let grid = div()
        .relative()
        .flex_shrink_0()
        .w(px(grid_w))
        .h(px(grid_h))
        .overflow_hidden()
        .bg(ink.surface)
        .rounded(px(radius::CONTROL))
        .flex()
        .flex_col()
        .gap(px(space::S1))
        .child(highlight)
        .children(rows);
    if interactive {
        grid.id(ElementId::Name(format!("{prefix}-align-grid").into()))
            .test_support()
            .role(Role::Group)
            .aria_label(t(L::SE_ALIGN))
            .into_any_element()
    } else {
        grid.into_any_element()
    }
}

fn sample_card(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let style = &app.style_state().style;
    let backdrop = app.style_state().preview_backdrop;
    sample_preview_card(
        style,
        sample_text_at(app),
        app.preview_font_family(&style.font_name),
        backdrop,
        "se",
        cx,
    )
}

pub(crate) fn default_style_sample_card(
    app: &OneAsrApp,
    style: &oneasr_core::subtitle::styled::AssStyle,
    preview_family: &str,
    sample_text: &str,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    sample_preview_card(
        style,
        sample_text.to_owned(),
        preview_family.to_owned(),
        app.style_state().preview_backdrop,
        "ds",
        cx,
    )
}

fn preview_backdrop_image(
    backdrop: crate::app::subtitle_style::PreviewBackdrop,
) -> std::sync::Arc<Image> {
    use crate::app::subtitle_style::PreviewBackdrop;
    static IMAGES: std::sync::OnceLock<[std::sync::Arc<Image>; 3]> = std::sync::OnceLock::new();
    let cache = IMAGES.get_or_init(|| {
        [
            std::sync::Arc::new(Image::from_bytes(
                ImageFormat::Jpeg,
                include_bytes!("../../assets/preview/bright.jpg").to_vec(),
            )),
            std::sync::Arc::new(Image::from_bytes(
                ImageFormat::Jpeg,
                include_bytes!("../../assets/preview/dark.jpg").to_vec(),
            )),
            std::sync::Arc::new(Image::from_bytes(
                ImageFormat::Jpeg,
                include_bytes!("../../assets/preview/outdoor.jpg").to_vec(),
            )),
        ]
    });
    match backdrop {
        PreviewBackdrop::Bright => cache[0].clone(),
        PreviewBackdrop::Dark => cache[1].clone(),
        PreviewBackdrop::Outdoor => cache[2].clone(),
    }
}

fn preview_backdrop_switcher(
    active: crate::app::subtitle_style::PreviewBackdrop,
    prefix: &str,
    ink: &crate::design::Ink,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    use crate::app::subtitle_style::PreviewBackdrop;
    let mut row = div()
        .id(ElementId::Name(format!("{prefix}-bg-switcher").into()))
        .test_support()
        .role(Role::RadioGroup)
        .flex_none()
        .flex()
        .items_center()
        .p(px(2.))
        .gap(px(1.))
        .rounded(px(radius::CONTROL))
        .bg(ink.raised)
        .border_1()
        .border_color(ink.border.alpha(0.7));
    for item in PreviewBackdrop::ALL {
        let selected = item == active;
        let label = match item {
            PreviewBackdrop::Bright => t(L::SE_PREVIEW_BRIGHT),
            PreviewBackdrop::Dark => t(L::SE_PREVIEW_DARK),
            PreviewBackdrop::Outdoor => t(L::SE_PREVIEW_OUTDOOR),
        };
        row = row.child(
            div()
                .id(ElementId::Name(format!("{prefix}-bg-{}", item.id()).into()))
                .test_support()
                .role(Role::RadioButton)
                .aria_label(label)
                .aria_toggled(if selected {
                    accesskit::Toggled::True
                } else {
                    accesskit::Toggled::False
                })
                .px(px(6.))
                .py(px(1.5))
                .rounded(px((radius::CONTROL - 2.0).max(2.0)))
                .text_size(px(10.5))
                .line_height(px(14.))
                .font_weight(if selected {
                    FontWeight(600.0)
                } else {
                    FontWeight(400.0)
                })
                .text_color(if selected { ink.fg } else { ink.muted })
                .when(selected, |d| d.bg(ink.surface).shadow_xs())
                .when(!selected, |d| d.hover(|s| s.text_color(ink.fg)))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.set_preview_backdrop(item, cx);
                }))
                .child(label),
        );
    }
    row.into_any_element()
}

fn sample_preview_card(
    style: &oneasr_core::subtitle::styled::AssStyle,
    sample_text: String,
    preview_family: String,
    backdrop: crate::app::subtitle_style::PreviewBackdrop,
    prefix: &str,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    // 16:9 实景底图舞台，按面板可读尺度缩放（比旧 0.25×/88px 黑块更接近真实观感与字形对比）。
    let metrics = super::subtitle_overlay::scaled_metrics(style, 0.30);
    let text_el =
        super::subtitle_overlay::styled_text_layers(style, &sample_text, metrics, &preview_family)
            .child(div().relative().child(sample_text));
    let sample_box = div()
        .id(ElementId::Name(format!("{prefix}-sample-box").into()))
        .test_support()
        .max_w(px(268.0))
        .when(style.background_visible(), |el| {
            el.px(px(metrics.padding_x))
                .py(px(metrics.padding_y))
                .rounded(px(metrics.radius))
                .bg(crate::app::subtitle_style::hsla_of(style.background.color))
        })
        .child(text_el);

    let vertical = style.alignment.vertical();
    let horizontal = style.alignment.horizontal();
    let stage = div()
        .id(ElementId::Name(format!("{prefix}-sample-stage").into()))
        .test_support()
        .relative()
        .w_full()
        .h(px(162.))
        .rounded(px(radius::CONTROL))
        .border_1()
        .border_color(ink.border.alpha(0.65))
        .overflow_hidden()
        .child(
            img(ImageSource::Image(preview_backdrop_image(backdrop)))
                .object_fit(ObjectFit::Cover)
                .id(ElementId::Name(format!("{prefix}-sample-bg-img").into()))
                .test_support()
                .absolute()
                .inset_0()
                .size_full(),
        )
        .child(
            div()
                .relative()
                .size_full()
                .p(px(space::S2))
                .flex()
                .flex_col()
                .when(vertical == 0, |this| this.justify_start())
                .when(vertical == 1, |this| this.justify_center())
                .when(vertical == 2, |this| this.justify_end())
                .when(horizontal == 0, |this| this.items_start())
                .when(horizontal == 1, |this| this.items_center())
                .when(horizontal == 2, |this| this.items_end())
                .child(sample_box),
        )
        .into_any_element();

    let switcher = preview_backdrop_switcher(backdrop, prefix, &ink, cx);
    section_card(
        ElementId::Name(format!("{prefix}-sample-card").into()),
        IconName::Eye,
        t(L::SE_SAMPLE),
        Some(switcher),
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

/// 压制按钮：脏文档保持次按钮但增强可点击对比，不伪装成禁用；干净文档升主按钮。
fn burn_action_button(
    burn_reason: Option<&'static str>,
    can_burn: bool,
    dirty: bool,
    ink: &crate::design::Ink,
    cx: &mut Context<OneAsrApp>,
    interactive: bool,
) -> AnyElement {
    if !interactive {
        return static_action_box(t(L::SE_BURN), Some(IconName::Clapperboard), ink, false);
    }
    let tooltip = burn_reason.unwrap_or(t(if dirty {
        L::SE_BURN_DIRTY_TIP
    } else {
        L::SE_BURN
    }));
    let mut btn = btn::commit("se-burn", !dirty)
        .small()
        .icon(IconName::Clapperboard)
        .label(t(L::SE_BURN))
        .accessibility_label(t(L::SE_BURN))
        .tooltip(tooltip)
        .disabled(!can_burn)
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            this.pick_burn_output(cx);
        }));
    if dirty {
        btn = btn
            .bg(ink.accent_soft)
            .border_color(ink.accent.alpha(0.45))
            .text_color(ink.accent_fg);
    }
    btn.into_any_element()
}

fn output_card(
    app: &OneAsrApp,
    has_doc: bool,
    burn_reason: Option<&'static str>,
    interactive: bool,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let state = app.style_state();

    let styled_export: AnyElement = if interactive {
        btn::secondary("se-export-styled")
            .small()
            .icon(IconName::Download)
            .label(t(L::SE_EXPORT_STYLED))
            .accessibility_label(t(L::SE_EXPORT_STYLED))
            .tooltip(t(L::SE_EXPORT_ASS_TIP))
            .disabled(!has_doc)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.pick_styled_ass_export(cx);
            }))
            .into_any_element()
    } else {
        static_action_box(
            t(L::SE_EXPORT_STYLED),
            Some(IconName::Download),
            &ink,
            false,
        )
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
        .child(
            div()
                .size(px(6.))
                .rounded_full()
                .flex_shrink_0()
                .bg(status_color),
        )
        .child(status_text.to_owned())
        .into_any_element();

    let mut children: Vec<AnyElement> = vec![styled_export, status];

    if let Some(run) = state.burn.as_ref() {
        use oneasr_core::subtitle::burn::BurnPhase;
        let out_name = run
            .output
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let status_label = i18n::burn_progress_text_in(run.phase, run.progress, ui_lang());
        let decision = run.eta_view(ui_lang());
        let eta_el = crate::ui::motion::rolling::remaining_rolling(
            "se-burn-remaining",
            &decision,
            window,
            cx,
        );
        let mode_label = run.encoder.map(|enc| {
            if enc.is_hardware() {
                t(L::SE_BURN_MODE_HW)
            } else {
                t(L::SE_BURN_MODE_CPU)
            }
        });
        let mut bar = Progress::new("se-burn-progress")
            .w_full()
            .accessibility_label(status_label.clone());
        bar = match (run.phase, run.progress) {
            (BurnPhase::RetryingCpu, _) | (_, None) => bar.loading(true),
            (_, Some(value)) => bar.value(crate::design::motion::fraction_percent(value)),
        };
        let cancel_btn: AnyElement = if interactive {
            btn::danger_ghost("se-burn-cancel")
                .small()
                .icon(IconName::X)
                .label(t(L::SE_BURN_CANCEL))
                .accessibility_label(t(L::SE_BURN_CANCEL))
                .tooltip(t(L::SE_BURN_CANCEL))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.cancel_burn(cx);
                }))
                .into_any_element()
        } else {
            static_action_box(t(L::SE_BURN_CANCEL), Some(IconName::X), &ink, false)
        };
        let meta_row = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(space::S2))
            .text_size(px(fs::META))
            .text_color(ink.muted)
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(out_name),
            )
            .children(mode_label.map(|mode| div().flex_shrink_0().child(mode)));
        children.push(
            div()
                .id("se-burn-panel")
                .test_support()
                .flex()
                .flex_col()
                .gap(px(space::S1))
                .child(
                    div()
                        .flex()
                        .items_start()
                        .justify_between()
                        .gap(px(space::S2))
                        .child(
                            div()
                                .id("se-burn-status")
                                .test_support()
                                .min_w_0()
                                .text_size(px(fs::META))
                                .line_height(crate::design::line_meta())
                                .text_color(ink.fg)
                                .font_features(crate::design::tabular())
                                .child(status_label),
                        )
                        .children(eta_el.map(|el| {
                            div()
                                .flex_shrink_0()
                                .text_size(px(fs::META))
                                .line_height(crate::design::line_meta())
                                .text_color(ink.muted)
                                .font_features(crate::design::tabular())
                                .child(el)
                        })),
                )
                .child(bar)
                .child(meta_row)
                .child(cancel_btn)
                .into_any_element(),
        );
    } else {
        let dirty = app.subtitle_dirty();
        children.push(burn_action_button(
            burn_reason,
            burn_reason.is_none() && has_doc,
            dirty,
            &ink,
            cx,
            interactive,
        ));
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
    use super::{
        CLOCK_DOUBLE_MILLIS_MIN, body_layout, speed_capsule_opacity, speed_thumb_left,
        transport_fixed_px, transport_min_px,
    };

    #[test]
    fn transport_drops_millis_when_full_icons_would_crowd_clock() {
        // 内容宽刚到 1010（非抽屉档）且检查器关闭时，预览宽为 1010×0.44 = 444.4：
        // 8 图标完整播控放得下（>= full_min 422），但双毫秒 124px 时钟框还差 1.6px，先收毫秒。
        let crowded = body_layout(1066.0, 56.0, false, false);
        assert!(!crowded.compact_transport);
        assert!(crowded.preview_w >= transport_min_px(false, false));
        assert!(
            crowded.compact_clock,
            "完整图标刚放下、双毫秒时钟不足 124px 时应先收毫秒"
        );
        // 抽屉宽度档（1024、侧栏 56 → 内容 968，预览 458.6）完整播控与毫秒都放得下。
        let narrow_open = body_layout(1024.0, 56.0, true, false);
        assert!(!narrow_open.compact_transport && !narrow_open.compact_clock);

        // 8 图标放得下 ≥124px 时钟框时（如英文 1600 三栏 preview_w=446）仍保留毫秒。
        let roomy = body_layout(1600.0, 196.0, true, false);
        assert!(!roomy.compact_transport && !roomy.compact_clock);
        assert!(
            roomy.preview_w >= transport_fixed_px(false) + CLOCK_DOUBLE_MILLIS_MIN,
            "保留毫秒时预览宽必须容得下完整时钟预算"
        );
    }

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

    #[test]
    fn preview_title_tooltip_only_when_name_truncates() {
        use super::preview_title_needs_tooltip;
        let long_name = format!("{}.mp4", "long-filename-".repeat(12));
        assert!(preview_title_needs_tooltip(
            &long_name,
            324.0,
            true,
            true,
            "Link media…"
        ));
        assert!(!preview_title_needs_tooltip(
            "clip.mp4",
            324.0,
            true,
            true,
            "Link media…"
        ));
        assert!(!preview_title_needs_tooltip(
            &long_name,
            2000.0,
            true,
            false,
            "Link media…"
        ));
        // 全宽 W 文件名按宽字符估算，窄预览下不能漏掉截断 tooltip。
        let wide_w_name = format!("{}.mp4", "W".repeat(40));
        assert!(preview_title_needs_tooltip(
            &wide_w_name,
            350.0,
            true,
            true,
            "Link media…"
        ));
    }
}

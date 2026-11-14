//! 根视图：外壳 + 当前屏幕。
//!
//! 状态在 [`crate::app::OneAsrApp`]，这里只负责画。可见组件全部来自 gpui-kit 原版
//! （`TitleBar` / `Button` / `Tag` / `Icon` / `Theme`），本文件不重画控件。
//! 颜色一律取自当前主题（`crate::design::ink`），不再自带一套调色板。

use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::design::ink;
use crate::design::tokens::space;
use crate::i18n::{L, t};

pub mod chrome;
pub mod guide;
pub mod history;
pub mod hotwords;
pub mod queue;
pub mod settings;
pub mod stats;
pub mod transcript;

/// 侧栏的七个目的地。`nav_label` 同时是全应用的屏幕名与导航 id。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    Queue,
    Transcript,
    Hotwords,
    Stats,
    History,
    Settings,
    Guide,
}

impl Screen {
    /// 七个屏的固定顺序（侧栏宽度要按全部标签算，不能只看当前可见的）。
    pub const ALL: [Screen; 7] = [
        Screen::Queue,
        Screen::Transcript,
        Screen::Hotwords,
        Screen::Stats,
        Screen::History,
        Screen::Settings,
        Screen::Guide,
    ];

    pub fn nav_label(self) -> &'static str {
        match self {
            Screen::Queue => t(L::NAV_QUEUE),
            Screen::Transcript => t(L::NAV_TRANSCRIPT),
            Screen::Hotwords => t(L::NAV_HOTWORDS),
            Screen::Stats => t(L::NAV_STATS),
            Screen::History => t(L::NAV_HISTORY),
            Screen::Settings => t(L::NAV_SETTINGS),
            Screen::Guide => t(L::NAV_GUIDE),
        }
    }
}

/// 主题初始化：只把“主按钮”的颜色换成项目自己的青绿。
///
/// 其余颜色已经由 `design::ink` 直接来自 tokens；但 gpui-component 0.9 的
/// `Button::primary()` 实际读的是 `theme.tokens.button_primary`，不是
/// `theme.primary`。只改后者会让主按钮继续用默认近黑（设计文档里主按钮
/// 应该是唯一一支满色相的 accent）。两边一起投影，所有实心主按钮
/// （添加、导出、保存…）才统一成同一支色相。
pub fn init(cx: &mut App) {
    use crate::design::tokens::color;
    use gpui_kit::component::Theme;
    Theme::update(cx, |theme| {
        let accent: Hsla = color::ACCENT.into();
        let accent_ink: Hsla = color::ACCENT_INK.into();
        let surface: Hsla = color::SURFACE.into();

        theme.primary = accent;
        theme.primary_hover = accent_ink;
        theme.primary_active = accent_ink;
        theme.primary_foreground = surface;
        theme.button_primary_foreground = surface;

        // legacy token 与 `Button::primary()` 读的 button_* token 是两套字段，
        // 只写一套会留下“主题看着是青绿、按钮还是近黑”的假投影。
        theme.tokens.primary = accent.into();
        theme.tokens.primary_hover = accent_ink.into();
        theme.tokens.primary_active = accent_ink.into();
        theme.tokens.primary_foreground = surface.into();
        theme.tokens.button_primary = accent.into();
        theme.tokens.button_primary_hover = accent_ink.into();
        theme.tokens.button_primary_active = accent_ink.into();
        theme.tokens.button_primary_foreground = surface.into();
        // 所有“当前选中”的统一底色：侧栏、Tab、分段控件、菜单 hover。
        theme.accent = color::ACCENT_SOFT.into();
        theme.accent_foreground = color::ACCENT_INK.into();

        // 把产品 tokens 投影到 gpui-kit 主题：官方组件（输入框、菜单、Table、
        // Dialog…）默认读 `cx.theme()`，不投影的话它们会继续用 shadcn neutral，
        // 和手写界面拼在一起就是两套语言。
        theme.background = color::GROUND.into();
        theme.foreground = color::TEXT.into();
        theme.popover = color::SURFACE.into();
        theme.popover_foreground = color::TEXT.into();
        theme.border = color::BORDER.into();
        theme.input = color::CONTROL.into();
        theme.ring = color::ACCENT.into();
        theme.caret = color::TEXT.into();
        theme.muted = color::RAISED.into();
        theme.muted_foreground = color::MUTED.into();
        theme.secondary = color::RAISED.into();
        theme.secondary_hover = color::BORDER.into();
        theme.secondary_active = color::BORDER.into();
        theme.secondary_foreground = color::TEXT.into();
        theme.danger = color::NEGATIVE.into();
        theme.danger_foreground = color::SURFACE.into();
        theme.success = color::POSITIVE.into();
        theme.success_foreground = color::SURFACE.into();
        theme.warning = color::WARNING.into();
        theme.warning_foreground = color::SURFACE.into();
        theme.info = color::ACCENT.into();
        theme.info_foreground = color::SURFACE.into();
        theme.sidebar = color::GROUND.into();
        theme.sidebar_foreground = color::TEXT.into();
        theme.sidebar_border = color::BORDER.into();
        theme.sidebar_accent = color::ACCENT_SOFT.into();
        theme.sidebar_accent_foreground = color::ACCENT_INK.into();
        theme.list_hover = color::RAISED.into();
        theme.list_active = color::ACCENT_SOFT.into();
        theme.list_active_border = color::ACCENT.into();
        theme.list_head = color::RAISED.into();
        theme.list_even = color::SURFACE.into();
        theme.table = color::SURFACE.into();
        theme.table_head = color::RAISED.into();
        theme.table_hover = color::RAISED.into();
        theme.table_active = color::ACCENT_SOFT.into();
        theme.table_active_border = color::ACCENT.into();
        theme.table_row_border = color::BORDER.into();
        theme.tab_bar = color::RAISED.into();
        theme.tab_bar_segmented = color::RAISED.into();
        theme.tab_active = color::ACCENT_SOFT.into();
        theme.tab_active_foreground = color::ACCENT_INK.into();
        theme.tab_foreground = color::MUTED.into();
        theme.selection = color::ACCENT_SOFT.into();
        theme.scrollbar = color::RAISED.into();
        theme.scrollbar_thumb = color::CONTROL.into();
        theme.scrollbar_thumb_hover = color::MUTED.into();
        theme.skeleton = color::RAISED.into();
        theme.slider_bar = color::ACCENT_TRACK.into();
        theme.slider_thumb = color::ACCENT.into();
        theme.switch = color::CONTROL.into();
        theme.switch_thumb = color::SURFACE.into();
        theme.progress_bar = color::ACCENT.into();
        theme.group_box = color::RAISED.into();
        theme.group_box_foreground = color::TEXT.into();
        theme.title_bar = color::GROUND.into();
        theme.title_bar_border = color::BORDER.into();
        theme.status_bar = color::GROUND.into();
        theme.status_bar_border = color::BORDER.into();
        theme.link = color::ACCENT.into();
        theme.link_hover = color::ACCENT_INK.into();
        theme.link_active = color::ACCENT_INK.into();
    });
}

impl Render for OneAsrApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ink = ink(cx);
        div()
            .id("oneasr-root")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &crate::DismissOverlays, window, cx| {
                this.dismiss_overlays(window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &crate::SelectPrevRow, _, cx| this.select_prev_row(cx)),
            )
            .on_action(
                cx.listener(|this, _: &crate::SelectNextRow, _, cx| this.select_next_row(cx)),
            )
            .on_action(
                cx.listener(|this, _: &crate::StartSelectedRow, _, cx| this.start_selected_row(cx)),
            )
            .on_action(
                cx.listener(|this, _: &crate::DeleteSelectedRow, _, cx| {
                    this.delete_selected_row(cx)
                }),
            )
            .on_action(cx.listener(|this, _: &crate::AddMedia, _, cx| this.pick_files(cx)))
            .on_action(cx.listener(|this, _: &crate::StartAllRows, _, cx| this.start_all(cx)))
            .size_full()
            .flex()
            .flex_col()
            .bg(ink.bg)
            .text_color(ink.fg)
            .can_drop(|drag, _, _| drag.is::<ExternalPaths>())
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.add_paths(paths.paths().to_vec(), cx);
            }))
            .child(chrome::titlebar(cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .child(chrome::sidebar(self, cx))
                    .child(self.canvas(window, cx)),
            )
            .child(chrome::status_bar(self, cx))
    }
}

impl OneAsrApp {
    fn canvas(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .id("canvas")
            .role(Role::Group)
            .aria_label(self.screen.nav_label())
            .accessibility_id("canvas")
            // 顶条只放三件事：返回/切换、当前对象的名字、这一步能做的动作。
            .child(self.context_bar(cx))
            .child({
                let content: AnyElement = match self.screen {
                    Screen::Queue => div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .flex()
                        .flex_col()
                        .track_focus(&self.queue_focus)
                        .key_context("Queue")
                        .child(queue::render(self, cx))
                        .into_any_element(),
                    Screen::Transcript => transcript::render(self, cx),
                    Screen::Settings => settings::render(self, window, cx),
                    Screen::Hotwords => hotwords::render(self, window, cx),
                    Screen::Stats => stats::render(self, window, cx),
                    Screen::History => history::render(self, window, cx),
                    Screen::Guide => guide::render(self, cx),
                };
                // 切屏只做一次 240ms 淡入，不做位移；id 带屏幕名，切到哪屏就从哪屏开始。
                // 这是 gpui-kit 官方动画指南里的 finite element animation：
                // with_animation 自己尊重 reduce-motion，开启后直接给终态。
                let content = div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_col()
                    .child(content)
                    .with_animation(
                        ElementId::Name(format!("screen-enter-{:?}", self.screen).into()),
                        crate::design::motion::enter(crate::design::motion::DUR_LAYER),
                        |this, p| this.opacity(p),
                    )
                    .into_any_element();
                // 队列的列表要贴到画布边缘（只靠一条分隔线与操作区分开）；
                // 其余屏是内容页，统一留出左右边距与底部留白。
                if matches!(self.screen, Screen::Queue) {
                    content
                } else {
                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        // 内容屏自己是 flex 容器，子元素的 flex_1() 才生效。
                        // 少了这一行，文稿/热词/统计/设置/指南的内容都只按内容高度渲染，
                        // 下面留一大片空白（2.0.0 评审里五屏同时中招的根因）。
                        .flex()
                        .flex_col()
                        .px(px(space::S6))
                        .pb(px(space::S6))
                        .child(content)
                        .into_any_element()
                }
            })
    }

    fn context_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        // 顶条自己带内边距：列表要贴到画布边缘，画布整体不能再加 padding。
        div()
            .w_full()
            .px(px(space::S6))
            .pt(px(space::S4))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(space::S4))
            .pb(px(space::S4))
            .child(match self.screen {
                Screen::Queue => queue::context(self, cx),
                Screen::Transcript => transcript::context(self, cx),
                Screen::Hotwords => hotwords::context(self, cx).into_any_element(),
                Screen::Stats => stats::context(self, cx),
                Screen::History => history::context(self, cx).into_any_element(),
                Screen::Guide => guide::context(self, cx).into_any_element(),
                // 设置屏没有“当前对象”：顶条左侧放分区 Tab，右侧放保存/放弃。
                Screen::Settings => settings::context(self, cx),
            })
            .child(match self.screen {
                Screen::Queue => queue::actions(self, cx).into_any_element(),
                Screen::Transcript => transcript::actions(self, cx).into_any_element(),
                Screen::Settings => settings::actions(self, cx),
                Screen::Hotwords => hotwords::actions(self, cx).into_any_element(),
                Screen::History => history::actions(self, cx).into_any_element(),
                Screen::Guide => guide::actions(self, cx).into_any_element(),
                _ => div().into_any_element(),
            })
    }
}

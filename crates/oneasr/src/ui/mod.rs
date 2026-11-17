//! 根视图：外壳 + 当前屏幕。
//!
//! 状态在 [`crate::app::OneAsrApp`]，这里只负责画。可见组件全部来自 gpui-kit 原版
//! （`TitleBar` / `Button` / `Tag` / `Icon` / `Theme`），本文件不重画控件。
//! 颜色一律取自当前主题（`crate::design::ink`），不再自带一套调色板。

use gpui_kit::component::button::Button;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::design::tokens::space;
use crate::design::{Ink, ink};
use crate::i18n::{L, t};

pub mod chrome;
pub mod confirm;
pub mod guide;
mod guide_models;
pub mod history;
pub mod hotwords;
pub(crate) mod manual;
pub mod queue;
pub mod settings;
pub mod stats;
pub mod transcript;

/// 禁用按钮的统一外观：中性底 + faint 文字，不沿用主色的 15% 填充。
///
/// gpui-component 的 disabled 样式会把主按钮画成淡薄荷胶囊，读起来像“选中”；
/// 这里在调用点覆盖（`refine_style` 保证调用点样式最后生效）。
pub(crate) fn quiet_disabled(button: Button, ink: &Ink) -> Button {
    button
        .bg(ink.raised)
        .text_color(ink.muted)
        .border_color(ink.border)
}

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
        let accent_soft: Hsla = color::ACCENT_SOFT.into();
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
        // 轮廓按钮组的「选中」走 `button_active`：设置页签、语言/字形/字幕长度/
        // 模型档位都从这里取色。默认是中性灰，和禁用按钮几乎同色；换成品牌浅底
        // 后与侧栏、热词组页签的“选中”是同一支色相（走查 P3-4）。
        // 只改这一颗：实心 Default 的按下态也跟着变浅青绿，属于可接受的品牌反馈。
        theme.tokens.button_active = accent_soft.into();
        // 悬停态读的是 `tokens.button_*`，不是 legacy 的 `theme.*`：只投影一套，
        // 鼠标放上去就不会变色（Ghost 的悬停读 `tokens.accent`，同一回事）。
        let hover: Hsla = color::HOVER.into();
        let raised: Hsla = color::RAISED.into();
        let text: Hsla = color::TEXT.into();
        let negative: Hsla = color::NEGATIVE.into();
        theme.tokens.button = surface.into();
        theme.tokens.button_foreground = text.into();
        theme.tokens.button_hover = hover.into();
        theme.tokens.button_secondary = raised.into();
        theme.tokens.button_secondary_foreground = text.into();
        theme.tokens.button_secondary_hover = hover.into();
        theme.tokens.button_secondary_active = accent_soft.into();
        theme.tokens.button_danger = negative.into();
        theme.tokens.button_danger_foreground = surface.into();
        theme.tokens.button_danger_hover = negative.into();
        theme.tokens.button_danger_active = negative.into();
        theme.tokens.accent = accent_soft.into();
        theme.tokens.accent_foreground = accent_ink.into();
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
        theme.secondary_hover = color::HOVER.into();
        // 分段控件的“选中”走 outline_active：默认是灰底，和禁用几乎同色。
        // 换成品牌浅调后，Tab/分段控件与侧栏的选中是同一支色相。
        theme.secondary_active = color::ACCENT_SOFT.into();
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
        theme.list_hover = color::HOVER.into();
        theme.list_active = color::ACCENT_SOFT.into();
        theme.list_active_border = color::ACCENT.into();
        theme.list_head = color::RAISED.into();
        theme.list_even = color::SURFACE.into();
        theme.table = color::SURFACE.into();
        theme.table_head = color::RAISED.into();
        theme.table_hover = color::HOVER.into();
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
        // 确认层打开时把焦点移进来，关闭时还给打开前那个控件。
        // 只在这里做一次，避免每帧抢焦点。
        if self.confirm.is_some() {
            if self.confirm_return.is_none() {
                self.confirm_return = window.focused(cx);
                self.confirm_focus.focus(window, cx);
            }
        } else if let Some(prev) = self.confirm_return.take() {
            window.focus(&prev, cx);
        }
        let overlay = if self.confirm.is_some() {
            Some(confirm::render(self, window, cx))
        } else {
            None
        };
        div()
            .id("oneasr-root")
            .relative()
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &crate::DismissOverlays, window, cx| {
                this.dismiss_overlays(window, cx)
            }))
            // 模态确认打开时，所有全局动作都停在这一层；否则 Ctrl+S / Ctrl+Z
            // 会在弹窗后面生效（真机复现过）。
            .on_action(cx.listener(|this, _: &crate::SelectPrevRow, _, cx| {
                if this.confirm.is_none() {
                    this.select_prev_row(cx)
                }
            }))
            .on_action(cx.listener(|this, _: &crate::SelectNextRow, _, cx| {
                if this.confirm.is_none() {
                    this.select_next_row(cx)
                }
            }))
            .on_action(cx.listener(|this, _: &crate::StartSelectedRow, _, cx| {
                if this.confirm.is_none() {
                    this.start_selected_row(cx)
                }
            }))
            .on_action(cx.listener(|this, _: &crate::DeleteSelectedRow, _, cx| {
                if this.confirm.is_none() {
                    this.delete_selected_row(cx)
                }
            }))
            .on_action(cx.listener(|this, _: &crate::AddMedia, _, cx| {
                if this.confirm.is_none() {
                    this.pick_files(cx)
                }
            }))
            .on_action(cx.listener(|this, _: &crate::StartAllRows, _, cx| {
                if this.confirm.is_none() {
                    this.start_all(cx)
                }
            }))
            .on_action(cx.listener(|this, _: &crate::SaveDirty, _, cx| {
                if this.confirm.is_none() {
                    this.save_shortcut(cx)
                }
            }))
            .on_action(cx.listener(|this, _: &crate::UndoLast, _, cx| {
                if this.confirm.is_none() {
                    this.undo_last(cx)
                }
            }))
            // 焦点在分段按钮里时，keymap 的全局绑定会被组件上下文挡住；
            // 在冒泡阶段再接一次，保证 Ctrl+S 在设置/热词/文稿任何焦点下都能存。
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                let k = &ev.keystroke;
                if this.confirm.is_some() {
                    // Esc 仍然关闭确认层；其它全局快捷键不往背后漏。
                    if k.key.eq_ignore_ascii_case("escape") {
                        this.dismiss_overlays(window, cx);
                    }
                    cx.stop_propagation();
                    return;
                }
                if k.modifiers.control
                    && !k.modifiers.shift
                    && !k.modifiers.alt
                    && k.key.eq_ignore_ascii_case("s")
                {
                    this.save_shortcut(cx);
                    cx.stop_propagation();
                    return;
                }
                // 不再用 keymap 绑全局 Escape：那会抢在菜单/输入框的 Cancel 之前，
                // 把它们该处理的 Esc 吃掉（走查 P2-6）。冒泡到根节点时再兜底。
                if k.key.eq_ignore_ascii_case("escape") {
                    this.dismiss_overlays(window, cx);
                    cx.stop_propagation();
                }
            }))
            .size_full()
            .flex()
            .flex_col()
            .bg(ink.bg)
            .text_color(ink.fg)
            .can_drop(|drag, _, _| drag.is::<ExternalPaths>())
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                if this.confirm.is_none() {
                    this.add_paths(paths.paths().to_vec(), cx);
                }
            }))
            // 外部文件拖到窗口上时给出可见落点；只换 2px 边，不改变内容布局。
            .drag_over::<ExternalPaths>(move |style, _, _, _| {
                style.border_2().border_color(ink.accent)
            })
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
            .when_some(overlay, |this, overlay| this.child(overlay))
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
                    Screen::Guide => guide::render(self, window, cx),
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

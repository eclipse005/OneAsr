//! 根视图：外壳 + 当前屏幕。
//!
//! 状态在 [`crate::app::OneAsrApp`]，这里只负责画。可见组件全部来自 gpui-kit 原版
//! （`TitleBar` / `Button` / `Tag` / `Icon` / `Theme`），本文件不重画控件。
//! 颜色一律取自当前主题（`crate::design::ink`），不再自带一套调色板。

use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::design::ink;
use crate::design::tokens::{fs, space};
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

/// 主题初始化：**不覆盖** gpui-kit 的默认主题。
///
/// 颜色、圆角、按钮与标题栏的样式都来自 `gpui-component`（`cx.theme()`）；
/// 本项目只决定布局、层级与信息密度。要换主题就用库的 `ThemeMode`。
pub fn init(_cx: &mut App) {}

impl Render for OneAsrApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ink = ink(cx);
        div()
            .id("oneasr-root")
            .track_focus(&self.focus)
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
                    Screen::Queue => queue::render(self, cx).into_any_element(),
                    Screen::Transcript => transcript::render(self, cx),
                    Screen::Settings => settings::render(self, cx),
                    Screen::Hotwords => hotwords::render(self, window, cx),
                    Screen::Stats => stats::render(self, cx),
                    Screen::History => history::render(self, cx),
                    Screen::Guide => guide::render(self, cx),
                };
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
        let ink = ink(cx);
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
                Screen::Guide => div().into_any_element(),
                // 设置屏左侧只在有改动时开口：没改就是空白，不写「改动保存后生效」
                // 这种"什么也没发生"的说明（右侧的保存/放弃已经说明一切）。
                Screen::Settings => div()
                    .text_size(px(fs::BODY))
                    .text_color(ink.warn)
                    .child(if self.settings_dirty {
                        t(L::DIRTY_UNSAVED)
                    } else {
                        ""
                    })
                    .into_any_element(),
            })
            .child(match self.screen {
                Screen::Queue => queue::actions(self, cx).into_any_element(),
                Screen::Transcript => transcript::actions(self, cx).into_any_element(),
                Screen::Settings => settings::actions(self, cx),
                Screen::Hotwords => hotwords::actions(self, cx).into_any_element(),
                Screen::History => history::actions(self, cx).into_any_element(),
                _ => div().into_any_element(),
            })
    }
}

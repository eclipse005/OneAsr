//! 根视图：外壳 + 当前屏幕。
//!
//! 状态在 [`crate::app::OneAsrApp`]，这里只负责画。可见组件全部来自 gpui-kit 原版
//! （`TitleBar` / `Button` / `Tag` / `Icon` / `Theme`），本文件不重画控件。
//! 颜色一律取自当前主题（`crate::design::ink`），不再自带一套调色板。

use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::design::ink;
use crate::design::tokens::{fs, space};

pub mod chrome;
pub mod hotwords;
pub mod queue;
pub mod settings;
pub mod stats;
pub mod transcript;

/// 侧栏的六个目的地。`nav_label` 同时是全应用的屏幕名与导航 id。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    Queue,
    Transcript,
    Hotwords,
    Stats,
    Settings,
    Guide,
}

impl Screen {
    pub fn nav_label(self) -> &'static str {
        match self {
            Screen::Queue => "队列",
            Screen::Transcript => "文稿",
            Screen::Hotwords => "热词",
            Screen::Stats => "统计",
            Screen::Settings => "设置",
            Screen::Guide => "指南",
        }
    }

    /// 这一屏回答的唯一问题（占位屏与无障碍用）。
    pub fn question(self) -> &'static str {
        match self {
            Screen::Queue => "这一批里还剩什么没跑",
            Screen::Transcript => "这段转写读起来对吗",
            Screen::Hotwords => "哪些词现在会被纠正",
            Screen::Stats => "今年我一共转了多少",
            Screen::Settings => "我要改的这一个值在哪",
            Screen::Guide => "我还缺什么才能开始转写",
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
            .px(px(space::S6))
            .pt(px(space::S4))
            .role(Role::Group)
            .aria_label(self.screen.nav_label())
            .accessibility_id("canvas")
            // 顶条只放三件事：返回/切换、当前对象的名字、这一步能做的动作。
            .child(self.context_bar(cx))
            .child(match self.screen {
                Screen::Queue => queue::render(self, cx).into_any_element(),
                Screen::Transcript => transcript::render(self, cx),
                Screen::Settings => settings::render(self, cx),
                Screen::Hotwords => hotwords::render(self, window, cx),
                Screen::Stats => stats::render(self, cx),
                other => placeholder(other, cx),
            })
    }

    fn context_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let ink = ink(cx);
        div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(space::S4))
            .pb(px(space::S4))
            .child(match self.screen {
                Screen::Queue => queue::context(self, cx),
                Screen::Transcript => transcript::context(self, cx),
                Screen::Hotwords => div().into_any_element(),
                Screen::Stats => stats::context(self, cx),
                Screen::Settings => div()
                    .text_size(px(fs::BODY))
                    .text_color(if self.settings_dirty {
                        ink.warn
                    } else {
                        ink.muted
                    })
                    .child(if self.settings_dirty {
                        "有未保存的改动"
                    } else {
                        "改动保存后生效"
                    })
                    .into_any_element(),
                other => div()
                    .text_size(px(fs::META))
                    .text_color(ink.faint)
                    .child(other.question())
                    .into_any_element(),
            })
            .child(match self.screen {
                Screen::Queue => queue::actions(self, cx).into_any_element(),
                Screen::Transcript => transcript::actions(self, cx).into_any_element(),
                Screen::Settings => settings::actions(self, cx),
                Screen::Hotwords => div().into_any_element(),
                _ => div().into_any_element(),
            })
    }
}

/// 还没接内容的屏：一句话 + 虚线框（保留框，不抢眼）。
fn placeholder(screen: Screen, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let _ = cx;
    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .w(px(520.0))
                .py(px(space::S8))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(space::S2))
                .rounded(px(10.0))
                .border_1()
                .border_dashed()
                .border_color(ink.border)
                .child(
                    div()
                        .text_size(px(fs::BODY))
                        .text_color(ink.muted)
                        .child(format!("{} · 待接入", screen.nav_label())),
                )
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.faint)
                        .child(screen.question()),
                ),
        )
        .into_any_element()
}

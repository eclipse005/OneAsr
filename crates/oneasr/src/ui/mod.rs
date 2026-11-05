//! 根视图：当前屏幕 + 全局状态。
//!
//! 切片 1 只搭外壳：六个屏幕能切换，队列给出空态，状态栏显示版本与语言。
//! 队列、运行控制、设置、文稿、热词、统计的业务在后续切片接入（`docs/design/architecture.md` §5）。

use gpui_kit::*;

use crate::design::tokens::{color, fs, radius, size, space};

pub mod chrome;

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
    /// 侧栏标签（同时用作导航项的稳定 id）。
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

    /// 这一屏回答的唯一问题（写在标题副行）。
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

pub struct OneAsrApp {
    pub screen: Screen,
    pub focus: FocusHandle,
}

impl OneAsrApp {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            screen: Screen::Queue,
            focus: cx.focus_handle(),
        }
    }

    fn canvas(&self) -> impl IntoElement {
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .px(px(space::S6))
            .pt(px(space::S6))
            .child(self.title_row())
            .child(self.body())
    }

    /// 标题行：h1 + 副行（一句话事实），右侧留给该屏的主操作。
    fn title_row(&self) -> impl IntoElement {
        div()
            .w_full()
            .flex()
            .items_end()
            .justify_between()
            .pb(px(space::S6))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(space::S1))
                    .child(
                        div()
                            .text_size(px(fs::TITLE))
                            .font_weight(FontWeight(600.0))
                            .text_color(color::TEXT)
                            .child(self.screen.nav_label()),
                    )
                    .child(
                        div()
                            .text_size(px(fs::META))
                            .text_color(color::FAINT)
                            .child(self.screen.question()),
                    ),
            )
    }

    fn body(&self) -> impl IntoElement {
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .child(match self.screen {
                Screen::Queue => queue_body().into_any_element(),
                other => placeholder(other).into_any_element(),
            })
    }
}

/// 队列空态：保留框与标题，把第一动作放在数据将出现的位置（`screens.md` §3.3）。
fn queue_body() -> Div {
    div().flex_1().min_h_0().w_full().child(
        div()
            .w_full()
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(520.0))
                    .py(px(space::S8))
                    .px(px(space::S6))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(space::S2))
                    .rounded(px(radius::CARD))
                    .border_1()
                    .border_dashed()
                    .border_color(color::CONTROL)
                    .child(
                        div()
                            .text_size(px(fs::BODY))
                            .text_color(color::MUTED)
                            .child("还没有任务"),
                    )
                    .child(
                        div()
                            .text_size(px(fs::META))
                            .text_color(color::FAINT)
                            .child("导入与拖放在下一片接入"),
                    ),
            ),
    )
}

/// 其他屏幕：先给出这一屏的名字与一个问题，内容在后续切片填。
fn placeholder(screen: Screen) -> Div {
    div().flex_1().min_h_0().w_full().child(
        div()
            .w_full()
            .h_full()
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
                    .rounded(px(radius::CARD))
                    .border_1()
                    .border_dashed()
                    .border_color(color::CONTROL)
                    .child(
                        div()
                            .text_size(px(fs::BODY))
                            .text_color(color::MUTED)
                            .child(format!("{} · 待接入", screen.nav_label())),
                    )
                    .child(
                        div()
                            .text_size(px(fs::META))
                            .text_color(color::FAINT)
                            .child("本屏在后续切片接入"),
                    ),
            ),
    )
}

impl Render for OneAsrApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("oneasr-root")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .bg(color::GROUND)
            .text_color(color::TEXT)
            .child(chrome::titlebar())
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .child(chrome::sidebar(self, cx))
                    .child(div().flex_1().min_w_0().child(self.canvas())),
            )
            .child(chrome::status_bar())
    }
}

/// 状态栏与尺寸常量在这里被引用一次，保证 `size` 模块不会因为切片尚未用到而报警。
#[allow(dead_code)]
fn _layout_anchor() -> (Pixels, Pixels) {
    (px(size::SIDEBAR), px(size::RAIL))
}

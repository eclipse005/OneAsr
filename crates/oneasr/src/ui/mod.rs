//! 根视图：外壳 + 当前屏幕。
//!
//! 状态在 [`crate::app::OneAsrApp`]，这里只负责画。可见组件全部来自 gpui-kit 原版
//! （`TitleBar` / `Button` / `Tag` / `Icon` / `Theme`），本文件不重画控件。

use gpui_kit::assets::IconName;
use gpui_kit::component::Theme;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::design::tokens::{color, fs, size, space};

pub mod chrome;
pub mod queue;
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

/// 把 gpui-component 的主题对齐到本项目的 token。
///
/// 只覆盖几项颜色（标题栏与其分割线、页面背景、次级悬停/按下），其余用原版默认：
/// 组件的行为与视觉都是库自己的，我们只把颜色接到自己的调色板上。
pub fn init(cx: &mut App) {
    Theme::update(cx, |theme| {
        theme.title_bar = Hsla::from(color::GROUND);
        theme.title_bar_border = Hsla::from(color::GROUND);
        theme.background = Hsla::from(color::GROUND);
        theme.secondary_hover = Hsla::from(color::RAISED);
        theme.secondary_active = Hsla::from(color::BORDER);
        theme.primary = Hsla::from(color::ACCENT);
        theme.primary_foreground = Hsla::from(color::SURFACE);
    });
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
            .can_drop(|drag, _, _| drag.is::<ExternalPaths>())
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.add_paths(paths.paths().to_vec(), cx);
            }))
            .child(chrome::titlebar())
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .child(chrome::sidebar(self, cx))
                    .child(self.canvas(cx)),
            )
            .child(chrome::status_bar(self))
    }
}

impl OneAsrApp {
    fn canvas(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .px(px(space::S6))
            .pt(px(space::S6))
            .child(self.title_row(cx))
            .child(match self.screen {
                Screen::Queue => queue::render(self, cx).into_any_element(),
                Screen::Transcript => transcript::render(self, cx),
                other => placeholder(other),
            })
    }

    /// 标题行：h1 + 副行（一句话事实）+ 右侧主操作。
    fn title_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut right = div().flex().items_center().gap(px(space::S2));
        if self.screen == Screen::Queue {
            right = right
                .child(
                    Button::new("add-files")
                        .secondary()
                        .icon(IconName::FileText)
                        .label("文稿")
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.pick_files(cx);
                        })),
                )
                .child(
                    Button::new("start-all")
                        .secondary()
                        .icon(IconName::Play)
                        .label("全部开始")
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.start_all(cx))),
                )
                .child(
                    Button::new("clear-all")
                        .ghost()
                        .icon(IconName::Trash)
                        .label("清空")
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.clear_all(cx))),
                )
                .child(
                    Button::new("add-media")
                        .primary()
                        .icon(IconName::Plus)
                        .label("添加")
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.pick_files(cx);
                        })),
                );
        }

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
                            .child(match self.screen {
                                Screen::Queue => self.queue_summary(),
                                other => other.question().to_owned(),
                            }),
                    ),
            )
            .child(right)
    }
}

/// 其他屏幕：先给出名字与问题，内容在后续切片填。
fn placeholder(screen: Screen) -> AnyElement {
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
                .rounded(px(crate::design::tokens::radius::CARD))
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
        )
        .into_any_element()
}

/// 尺寸常量在这里被引用一次，避免切片未用到的 token 报 dead_code。
#[allow(dead_code)]
fn _layout_anchor() -> Pixels {
    px(size::RAIL)
}

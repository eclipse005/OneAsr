//! 窗口外壳：标题栏、侧栏、底部状态栏。
//!
//! 标题栏直接用 gpui-kit 原版的 `TitleBar`：窗口按钮是它的 SVG 图标，平台判定
//! （macOS 用系统红绿灯、Linux 服务端装饰时不自绘、最大化/还原切换、双击最大化）
//! 全在组件内部，本文件不再自己判断。我们只往里放产品标记。
//!
//! 侧栏与状态栏是本项目自己的：`None` 是通用组件库不提供的部分（信息架构属于应用）。

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, Sizable, Size as CompSize, TitleBar};
use gpui_kit::*;

use crate::design::tokens::{color, fs, radius, size, space};

/// 每个目的地一个 Lucide 图标（gpui-kit 内置图标集，不自己画）。
fn screen_icon(screen: Screen) -> IconName {
    match screen {
        Screen::Queue => IconName::ListChecks,
        Screen::Transcript => IconName::FileText,
        Screen::Hotwords => IconName::Languages,
        Screen::Stats => IconName::ChartColumn,
        Screen::Settings => IconName::Settings,
        Screen::Guide => IconName::Compass,
    }
}
use crate::app::{Notice, NoticeKind, OneAsrApp};
use crate::ui::Screen;

/// 版本号唯一来源：`Cargo.toml`。别在这里手写。
pub const APP_VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));

/// 标题栏：原版 `TitleBar` + 我们的产品标记。
///
/// 高度、内边距、拖拽区、窗口控制按钮全部由 `TitleBar` 决定（`TITLE_BAR_HEIGHT = 34`）；
/// 想改外观走 `ui::init` 里的主题覆盖，不要在这一层重画。
pub fn titlebar() -> impl IntoElement {
    TitleBar::new().child(product_mark())
}

/// 产品标记：accent 方块里三根声波竖条 + 名字 + 版本。
///
/// 这是"只有这个产品有"的元素之一（见 `docs/design/README.md` §2.2）：
/// 它由应用的音频属性画出来，而不是一个字母方块。
fn product_mark() -> Div {
    let bar = |h: f32| {
        div()
            .w(px(2.0))
            .h(px(h))
            .rounded(px(1.0))
            .bg(color::SURFACE)
    };

    div()
        .flex()
        .items_center()
        .gap(px(space::S1))
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(2.0))
                .w(px(20.0))
                .h(px(20.0))
                .rounded(px(radius::CONTROL))
                .bg(color::ACCENT)
                .child(bar(5.0))
                .child(bar(10.0))
                .child(bar(7.0)),
        )
        .child(
            div()
                .pl(px(space::S2))
                .text_size(px(fs::CELL))
                .font_weight(FontWeight(600.0))
                .text_color(color::TEXT)
                .child("OneAsr"),
        )
        .child(
            div()
                .pl(px(space::S1))
                .text_size(px(fs::PILL))
                .text_color(color::FAINT)
                .child(APP_VERSION),
        )
}

/// 左侧导航：产品信息在标题栏，这里只有目的地。
pub fn sidebar(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> Div {
    const TOP: &[Screen] = &[
        Screen::Queue,
        Screen::Transcript,
        Screen::Hotwords,
        Screen::Stats,
    ];
    const BOTTOM: &[Screen] = &[Screen::Settings, Screen::Guide];

    let mut top_col = div().flex().flex_col().px(px(space::S2));
    top_col = top_col.child(group_label("工作台"));
    for screen in TOP {
        top_col = top_col.child(nav_item(app, *screen, cx));
    }

    let mut bottom_col = div()
        .flex()
        .flex_col()
        .px(px(space::S2))
        .pt(px(space::S2))
        .child(group_label("偏好"));
    for screen in BOTTOM {
        bottom_col = bottom_col.child(nav_item(app, *screen, cx));
    }

    // 底部不是留白，而是这台机器的引擎状态：模型是谁、后端是什么、能不能开跑。
    // 一列 230px 的侧栏如果只有 6 行字，剩下的高度读起来就是"没做完"。
    div()
        .w(px(size::SIDEBAR))
        .h_full()
        .flex()
        .flex_col()
        .bg(color::GROUND)
        .pt(px(space::S3))
        .child(top_col)
        .child(div().flex_1())
        .child(bottom_col)
        .child(engine_card(app))
        .child(div().h(px(space::S3)))
}

/// 侧栏分组标题：12px 灰，给下面的行为一个层级（不是装饰）。
fn group_label(text: &'static str) -> Div {
    div()
        .pt(px(space::S4))
        .pb(px(space::S1))
        .px(px(space::S3))
        .text_size(px(fs::META))
        .text_color(color::FAINT)
        .child(text)
}

/// 侧栏底部的引擎状态卡：模型 / 后端 / 是否就绪。
fn engine_card(app: &OneAsrApp) -> Div {
    let ready = app.start_blocker();
    let (dot, status, status_fg) = match &ready {
        None => (color::POSITIVE, "就绪", color::POSITIVE),
        Some(_) => (color::WARNING, "未就绪", color::WARNING),
    };
    let backend = match app.settings.backend.as_str() {
        "gpu" => "GPU",
        "cpu" => "CPU",
        _ => "自动后端",
    };
    let model = app.settings.asr_model.replace("-hf", "");

    let mut card = div()
        .mx(px(space::S2))
        .p(px(space::S3))
        .flex()
        .flex_col()
        .gap(px(space::S1))
        .rounded(px(radius::CARD))
        .bg(color::RAISED)
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(color::FAINT)
                .child("引擎"),
        )
        .child(
            div()
                .text_size(px(fs::CELL))
                .font_weight(FontWeight(500.0))
                .text_color(color::TEXT)
                .child(model),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S1))
                .child(div().size(px(6.0)).rounded_full().bg(dot))
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(status_fg)
                        .child(format!("{status} · {backend}")),
                ),
        );
    if let Some(reason) = ready {
        card = card.child(
            div()
                .text_size(px(fs::PILL))
                .text_color(color::MUTED)
                .child(reason),
        );
    }
    card
}

fn nav_item(app: &OneAsrApp, screen: Screen, cx: &mut Context<OneAsrApp>) -> Stateful<Div> {
    let active = app.screen == screen;
    let bg = if active {
        color::ACCENT_SOFT
    } else {
        color::GROUND
    };
    let fg = if active {
        color::ACCENT_INK
    } else {
        color::MUTED
    };
    let weight = if active {
        FontWeight(500.0)
    } else {
        FontWeight(400.0)
    };

    let item = div()
        .id(screen.nav_label())
        .h(px(size::NAV_ROW))
        .mb(px(2.0))
        .px(px(space::S3))
        .flex()
        .items_center()
        .rounded(px(radius::CONTROL))
        .bg(bg)
        .text_size(px(fs::BODY))
        .font_weight(weight)
        .text_color(fg)
        .cursor_pointer()
        // 无障碍：导航项要能被读屏与 computer-use 按名字找到（div + on_click 默认不出树）。
        .role(Role::Button)
        .aria_label(screen.nav_label())
        .accessibility_id(format!("nav-{}", screen.nav_label()))
        .aria_selected(active)
        .gap(px(space::S3))
        .child(
            Icon::new(screen_icon(screen))
                .with_size(CompSize::Size(px(size::NAV_ICON)))
                .text_color(fg),
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            if this.screen != screen {
                this.screen = screen;
                cx.notify();
            }
        }))
        .child(screen.nav_label());

    if active {
        item
    } else {
        item.hover(|s| s.bg(color::RAISED))
    }
}

/// 底部状态栏：左产品版本，右界面语言与平台。
///
/// 引擎状态在切片 2 接上模型探针后放左边；现在不写假的"模型就绪"。
pub fn status_bar(app: &OneAsrApp) -> Stateful<Div> {
    let lang = match oneasr_core::i18n::ui_lang() {
        oneasr_core::i18n::UiLang::Zh => "zh",
        oneasr_core::i18n::UiLang::En => "en",
    };

    // 消息按性质取色与图标：成功绿、待办琥珀、失败红、普通灰。
    // 颜色不是唯一通道——每类都配一个图标与文字，色盲用户也读得出。
    // 正在跑时状态栏先报进度（比"已加入"重要），跑完再让位给结果消息。
    if let Some((pct, label)) = app.progress.as_ref() {
        return div()
            .id("status-bar-progress")
            .role(Role::Status)
            .aria_label(format!("转写中 · {label} · {pct}%"))
            .accessibility_id("status-bar")
            .h(px(size::STATUS_BAR))
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .px(px(space::S4))
            .border_t_1()
            .border_color(color::RULE)
            .bg(color::GROUND)
            .text_size(px(fs::META))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .text_color(color::ACCENT_INK)
                    .child(
                        Icon::new(IconName::LoaderCircle)
                            .small()
                            .text_color(color::ACCENT),
                    )
                    .child(format!("转写中 · {label} · {pct}%")),
            )
            .child(format!("{} · {lang}", std::env::consts::OS));
    }

    let (fg, icon) = match app.notice.as_ref().map(|n| n.kind) {
        Some(NoticeKind::Ok) => (color::POSITIVE, Some(IconName::CircleCheck)),
        Some(NoticeKind::Warn) => (color::WARNING, Some(IconName::TriangleAlert)),
        Some(NoticeKind::Error) => (color::NEGATIVE, Some(IconName::CircleX)),
        Some(NoticeKind::Info) | None => (color::MUTED, None),
    };
    let text = app
        .notice
        .as_ref()
        .map(|n: &Notice| n.text.clone())
        .unwrap_or_else(|| app.queue_summary());

    let mut left = div()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .text_color(fg);
    if let Some(icon) = icon {
        left = left.child(Icon::new(icon).small().text_color(fg));
    }
    left = left.child(div().text_color(fg).child(text.clone()));

    div()
        .id("status-bar")
        .role(Role::Status)
        .aria_label(text.clone())
        .accessibility_id("status-bar")
        .h(px(size::STATUS_BAR))
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .px(px(space::S4))
        .border_t_1()
        .border_color(color::RULE)
        .bg(color::GROUND)
        .text_size(px(fs::META))
        .text_color(color::FAINT)
        .child(left)
        .child(format!("{} · {lang}", std::env::consts::OS))
}

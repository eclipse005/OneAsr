//! 窗口外壳：自绘标题栏、侧栏、底部状态栏。
//!
//! 结构来自 `docs/design/screens.md` §0–2：侧栏贴在页面地面上（open plane），
//! 画布与侧栏之间没有分隔线；标题栏只有产品标记与窗口控制，不放任何应用内容。

use gpui_kit::*;

use crate::design::tokens::{color, fs, radius, size, space};
use crate::ui::{OneAsrApp, Screen};

/// 版本号唯一来源：`Cargo.toml`。别在这里手写。
pub const APP_VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));

/// 每屏共用的自绘标题栏。
///
/// - Windows：`window_control_area(Drag)` 让系统把这一条当标题栏处理（拖动 / 双击最大化）；
///   自绘的最小/最大/关闭按钮各自带 `WindowControlArea`，所以系统行为与真标题栏一致。
/// - Linux（Wayland/X11）：`WindowControlArea` 的命中测试后端不实现，拖动改由 `start_window_move`。
/// - macOS：`WindowControlArea` 被忽略、红绿灯由系统画（左上角），所以**不画**自绘按钮，
///   只把左侧内缩出来给红绿灯让位。
pub fn titlebar() -> Div {
    let left_pad = if cfg!(target_os = "macos") {
        78.0
    } else {
        12.0
    };

    let drag = div()
        .id("titlebar-drag")
        .flex_1()
        .h_full()
        .min_w_0()
        .flex()
        .items_center()
        .pl(px(left_pad))
        .window_control_area(WindowControlArea::Drag)
        .child(product_mark());

    #[cfg(target_os = "linux")]
    let drag = drag.on_mouse_down(
        MouseButton::Left,
        |_: &MouseDownEvent, window: &mut Window, _| {
            window.start_window_move();
        },
    );

    let mut bar = div()
        .h(px(size::TITLEBAR))
        .w_full()
        .flex()
        .items_center()
        .bg(color::GROUND)
        .text_size(px(fs::META))
        .child(drag);

    if !cfg!(target_os = "macos") {
        bar = bar
            .child(caption_button("caption-min", WindowControlArea::Min, "—"))
            .child(caption_button("caption-max", WindowControlArea::Max, "▢"))
            .child(caption_button(
                "caption-close",
                WindowControlArea::Close,
                "✕",
            ));
    }
    bar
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

fn caption_button(id: &'static str, area: WindowControlArea, glyph: &'static str) -> Stateful<Div> {
    let close = matches!(area, WindowControlArea::Close);
    let hover = if close {
        color::NEGATIVE_SOFT
    } else {
        color::RAISED
    };

    div()
        .id(id)
        .w(px(40.0))
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .window_control_area(area)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .on_click(
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| match area {
                WindowControlArea::Min => window.minimize_window(),
                WindowControlArea::Max => window.zoom_window(),
                WindowControlArea::Close => cx.quit(),
                WindowControlArea::Drag => {}
            },
        )
        .child(
            div()
                .text_size(px(fs::PILL))
                .text_color(color::MUTED)
                .child(glyph),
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
    for screen in TOP {
        top_col = top_col.child(nav_item(app, *screen, cx));
    }

    let mut bottom_col = div()
        .flex()
        .flex_col()
        .px(px(space::S2))
        .pt(px(space::S2))
        .border_t_1()
        .border_color(color::RULE);
    for screen in BOTTOM {
        bottom_col = bottom_col.child(nav_item(app, *screen, cx));
    }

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
        .child(div().h(px(space::S3)))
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
        .text_size(px(fs::CELL))
        .font_weight(weight)
        .text_color(fg)
        .cursor_pointer()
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
pub fn status_bar() -> Div {
    let lang = match oneasr_core::i18n::ui_lang() {
        oneasr_core::i18n::UiLang::Zh => "zh",
        oneasr_core::i18n::UiLang::En => "en",
    };

    div()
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
        .child(format!("OneAsr {APP_VERSION}"))
        .child(format!("{} · {lang}", std::env::consts::OS))
}

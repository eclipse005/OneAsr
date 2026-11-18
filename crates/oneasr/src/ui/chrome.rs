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

use crate::design::tokens::{fs, radius, size, space};
use crate::design::{Ink, ink};
use crate::i18n::{L, t};
use crate::ui::btn;

/// 每个目的地一个 Lucide 图标（gpui-kit 内置图标集，不自己画）。
fn screen_icon(screen: Screen) -> IconName {
    match screen {
        Screen::Queue => IconName::ListChecks,
        Screen::Transcript => IconName::FileText,
        Screen::Hotwords => IconName::Languages,
        Screen::Stats => IconName::ChartColumn,
        Screen::History => IconName::FolderClock,
        Screen::Settings => IconName::Settings,
        Screen::Guide => IconName::Compass,
    }
}
use crate::app::{Notice, NoticeKind, OneAsrApp, UndoKind};
use crate::ui::Screen;

/// 版本号唯一来源：`Cargo.toml`。别在这里手写。
pub const APP_VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));

/// 标题栏：原版 `TitleBar` + 我们的产品标记。
///
/// 高度、内边距、拖拽区、窗口控制按钮全部由 `TitleBar` 决定（`TITLE_BAR_HEIGHT = 34`）；
/// 想改外观走 `ui::init` 里的主题覆盖，不要在这一层重画。
pub fn titlebar(cx: &App) -> impl IntoElement {
    let ink = ink(cx);
    TitleBar::new().child(product_mark(&ink))
}

/// 产品标记：accent 方块里三根声波竖条 + 名字 + 版本。
///
/// 这是"只有这个产品有"的元素之一（见 `docs/design/README.md` §2.2）：
/// 它由应用的音频属性画出来，而不是一个字母方块。
fn product_mark(ink: &Ink) -> Div {
    let bar = |h: f32| div().w(px(2.0)).h(px(h)).rounded(px(1.0)).bg(ink.surface);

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
                .bg(ink.accent)
                .child(bar(5.0))
                .child(bar(10.0))
                .child(bar(7.0)),
        )
        .child(
            div()
                .pl(px(space::S2))
                .text_size(px(fs::BODY))
                .font_weight(FontWeight(600.0))
                .text_color(ink.fg)
                .child("OneAsr"),
        )
        .child(
            div()
                .pl(px(space::S1))
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(APP_VERSION),
        )
}

/// 左侧导航：产品信息在标题栏，这里只有目的地。
pub fn sidebar(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> Div {
    let ink = ink(cx);
    const TOP: &[Screen] = &[
        Screen::Queue,
        Screen::Transcript,
        Screen::Hotwords,
        Screen::Stats,
        Screen::History,
    ];
    const BOTTOM: &[Screen] = &[Screen::Settings, Screen::Guide];

    // 侧栏不再写「工作台 / 偏好」两个分组标题：它们只是把同一列导航切成两段，
    // 每段多一行灰字，反而让 7 个入口读起来更碎。分组间隔交给下面那条分隔线。
    let mut top_col = div().flex().flex_col().px(px(space::S2)).pt(px(space::S3));
    for screen in TOP {
        top_col = top_col.child(nav_item(app, *screen, cx));
    }

    let mut bottom_col = div()
        .flex()
        .flex_col()
        .px(px(space::S2))
        .pt(px(space::S3))
        .mt(px(space::S2))
        .border_t_1()
        .border_color(ink.border);
    for screen in BOTTOM {
        bottom_col = bottom_col.child(nav_item(app, *screen, cx));
    }

    // 底部不是留白，而是这台机器的引擎状态：模型是谁、后端是什么、能不能开跑。
    // 一列 230px 的侧栏如果只有 6 行字，剩下的高度读起来就是"没做完"。
    // 侧栏宽度按当前语言的标签实算：中文两字是 96，英文长标签会再加宽。
    let labels: Vec<&str> = Screen::ALL.iter().map(|s| s.nav_label()).collect();
    div()
        .w(px(size::sidebar_width(&labels)))
        .h_full()
        .flex()
        .flex_col()
        .bg(ink.bg)
        // 侧栏与画布之间一条 1px 竖线：两者同底色，没有线时读起来是"融成一片"。
        .border_r_1()
        .border_color(ink.border)
        .pt(px(space::S3))
        .child(top_col)
        .child(div().flex_1())
        .child(bottom_col)
        .child(div().h(px(space::S3)))
}

fn nav_item(app: &OneAsrApp, screen: Screen, cx: &mut Context<OneAsrApp>) -> Stateful<Div> {
    let ink = ink(cx);
    let active = app.screen == screen;
    let bg = if active { ink.accent_soft } else { ink.bg };
    let fg = if active { ink.accent_fg } else { ink.muted };
    let weight = if active {
        FontWeight(500.0)
    } else {
        FontWeight(400.0)
    };

    let item = div()
        .id(screen.nav_label())
        .h(px(size::NAV_ROW))
        .mb(px(2.0))
        .px(px(space::S2))
        .flex()
        .items_center()
        .rounded(px(radius::CONTROL))
        .bg(bg)
        .text_size(px(fs::BODY))
        .font_weight(weight)
        .text_color(fg)
        // 无障碍：导航项要能被读屏与 computer-use 按名字找到（div + on_click 默认不出树）。
        .role(Role::Button)
        .aria_label(screen.nav_label())
        .accessibility_id(format!("nav-{}", screen.nav_label()))
        .aria_selected(active)
        .tab_index(0)
        .focus_visible(|style| {
            style
                .bg(ink.accent_soft)
                .border_1()
                .border_color(ink.accent)
        })
        .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
            if ev.keystroke.key == "enter" || ev.keystroke.key == " " {
                this.go_screen(screen, window, cx);
            }
        }))
        .gap(px(space::S2))
        .child(
            Icon::new(screen_icon(screen))
                .with_size(CompSize::Size(px(size::NAV_ICON)))
                .text_color(fg),
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.go_screen(screen, window, cx);
        }))
        .child(screen.nav_label());

    if active {
        item
    } else {
        item.hover(|s| s.bg(ink.hover))
    }
}

/// 底部状态栏：左产品版本，右界面语言与平台。
///
/// 引擎状态在切片 2 接上模型探针后放左边；现在不写假的"模型就绪"。
pub fn status_bar(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> Stateful<Div> {
    let ink = ink(cx);
    // 消息按性质取色与图标：成功绿、待办琥珀、失败红、普通灰。
    // 颜色不是唯一通道——每类都配一个图标与文字，色盲用户也读得出。
    // 正在跑时状态栏先报进度（比"已加入"重要），跑完再让位给结果消息。
    if let Some(label) = app.progress.as_ref() {
        return div()
            .id("status-bar-progress")
            .role(Role::Status)
            .aria_label(crate::i18n::status_running(label))
            .accessibility_id("status-bar")
            .h(px(size::STATUS_BAR))
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .px(px(space::S4))
            .border_t_1()
            .border_color(ink.border)
            .bg(ink.bg)
            .text_size(px(fs::META))
            .child(engines(app, &ink))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .text_color(ink.accent_fg)
                    .font_features(crate::design::tabular())
                    .child(
                        Icon::new(IconName::LoaderCircle)
                            .small()
                            .text_color(ink.accent),
                    )
                    .child(crate::i18n::status_running(label)),
            );
    }

    // 撤销优先于一切：刚清空 / 删行的这 5 秒里，用户最该看见的是「还能反悔」，
    // 而不是那条「已保存」或者队列摘要。
    let undo = app.undo_live();
    // 错误/警告优先于「未保存」：模型下载失败这类消息不能被一句
    // “Settings have unsaved changes” 永久盖住。
    let urgent_notice = matches!(
        app.notice.as_ref().map(|n| n.kind),
        Some(NoticeKind::Warn | NoticeKind::Error)
    );
    // 未保存提示只在“这一屏没有保存按钮”时出现，并带一个可点的去处：
    // 队列/历史看到它时，用户能直接回到该保存的那一屏（走查 P1-5）。
    let dirty = if urgent_notice {
        None
    } else {
        app.dirty_hint_text()
    };
    let (fg, icon) = if dirty.is_some() {
        (ink.warn, Some(IconName::TriangleAlert))
    } else {
        match app.notice.as_ref().map(|n| n.kind) {
            Some(NoticeKind::Ok) => (ink.success, Some(IconName::CircleCheck)),
            Some(NoticeKind::Warn) => (ink.warn, Some(IconName::TriangleAlert)),
            Some(NoticeKind::Error) => (ink.danger, Some(IconName::CircleX)),
            Some(NoticeKind::Info) | None => (ink.muted, None),
        }
    };
    let text = if let Some(state) = undo {
        match state.kind {
            UndoKind::Clear => crate::i18n::cleared_undo(state.removed),
            UndoKind::Remove => t(L::ROW_REMOVED).to_owned(),
            UndoKind::Script => t(L::SCRIPT_REMOVED_UNDO).to_owned(),
        }
    } else if let Some(hint) = &dirty {
        hint.clone()
    } else {
        app.notice
            .as_ref()
            .map(|n: &Notice| n.text.clone())
            .unwrap_or_else(|| {
                // 空态已经说过一次；队列屏的顶条也说了同一句摘要。
                // 状态栏只在别的屏兜底，队列屏不再重复。
                if app.tasks.is_empty() || app.screen == Screen::Queue {
                    String::new()
                } else {
                    app.queue_summary()
                }
            })
    };

    // 提示文本本身可复制：路径、错误原因都能直接贴进 issue / 终端。
    let copy_text = if undo.is_none() && dirty.is_none() {
        app.notice.as_ref().map(|n| n.copy_text().to_owned())
    } else {
        None
    };

    let mut left = if undo.is_some() {
        div()
            .flex()
            .items_center()
            .gap(px(space::S2))
            .text_color(ink.warn)
            .child(div().child(text.clone()))
            .child(
                btn::ghost("undo-last")
                    .small()
                    .label(t(L::UNDO))
                    .accessibility_label(t(L::UNDO))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.undo_last(cx))),
            )
    } else {
        let mut row = div()
            .flex()
            .flex_1()
            .min_w_0()
            .justify_end()
            .items_center()
            .gap(px(space::S2))
            .text_color(fg);
        if let Some(icon) = icon {
            row = row.child(Icon::new(icon).small().text_color(fg));
        }
        row = row.child(
            div()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_color(fg)
                .child(text.clone()),
        );
        if dirty.is_some() {
            row = row.child(crate::ui::confirm::dirty_action(cx));
        }
        if let Some(copy) = copy_text {
            row = row.child(
                btn::ghost("status-copy")
                    .small()
                    .icon(IconName::Copy)
                    .accessibility_label(t(L::TIP_HINT_COPY))
                    .tooltip(t(L::TIP_HINT_COPY))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                        this.notice = Some(Notice::info(crate::i18n::t(L::HINT_COPIED)));
                        cx.notify();
                    })),
            );
        }
        row
    };
    left = left.flex_1().min_w_0().justify_end();

    // 一次性提示 / 撤销条淡入：高频反馈 120ms，浮层性质的撤销条 180ms。
    // id 带上 notice 的时间戳，内容换了才会重播（oneshot 结束后同 id 不会再动）。
    let (anim_id, duration) = if undo.is_some() {
        ("status-undo".to_owned(), crate::design::motion::DUR_POPOVER)
    } else {
        let stamp = app
            .notice
            .as_ref()
            .map(|n| format!("status-notice-{:?}", n.at))
            .unwrap_or_else(|| "status-idle".to_owned());
        (stamp, crate::design::motion::DUR_MICRO)
    };
    let left = left.with_animation(
        ElementId::Name(anim_id.into()),
        crate::design::motion::enter(duration),
        |this, p| this.opacity(p),
    );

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
        .border_color(ink.border)
        .bg(ink.bg)
        .text_size(px(fs::META))
        .text_color(ink.faint)
        // 左侧放引擎状态（常驻信息），右侧放这次操作的消息（按人习惯靠右）。
        .child(engines(app, &ink))
        .child(left)
}

/// 状态栏右侧：转写引擎与对齐引擎的当前状态。
///
/// 显示的是"这台机器现在到底能不能跑、用的是什么"，比原来那串 `windows · zh` 有用。
fn engines(app: &OneAsrApp, ink: &Ink) -> Div {
    let (asr, align) = app.engine_status();
    let (asr_resident, align_resident) = app.resident;
    div()
        .flex()
        .items_center()
        .gap(px(space::S4))
        .child(engine_chip(t(L::ENGINE_ASR), &asr, asr_resident, ink))
        .child(engine_chip(t(L::ENGINE_ALIGN), &align, align_resident, ink))
}

fn engine_chip(
    kind: &'static str,
    status: &crate::app::EngineStatus,
    resident: bool,
    ink: &Ink,
) -> Div {
    // 三选一，不并列：跳过 / 驻留 / 就绪 / 原因。驻留本身就是最强的"可用"信号，
    // 再叠一句"就绪"只是噪音（用户 2026-11-18 明确不要）。
    let (dot, fg, tail) = if status.skipped.is_some() {
        (ink.faint, ink.faint, t(L::ENGINE_SKIPPED).to_owned())
    } else if resident && status.ready {
        (ink.accent, ink.accent, t(L::ENGINE_RESIDENT).to_owned())
    } else if status.ready {
        (ink.success, ink.success, t(L::ENGINE_READY).to_owned())
    } else {
        // 没就绪时要答的是"为什么"，但也不能把 core 那句完整错误搬上来：
        // 它自带"语音识别/对齐"前缀，与左边 chip 的标签重复，一行也写不下。
        let reason = status.reason.as_deref().unwrap_or("");
        let short = crate::i18n::engine_reason(reason).to_owned();
        (ink.warn, ink.warn, short)
    };

    div()
        .flex()
        .items_center()
        .gap(px(space::S1))
        .child(div().size(px(6.0)).rounded_full().bg(dot))
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(kind),
        )
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .child(status.label.clone()),
        )
        .child(div().text_size(px(fs::META)).text_color(fg).child(tail))
}

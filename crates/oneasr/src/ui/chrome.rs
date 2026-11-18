use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, Sizable, Size as CompSize, TitleBar};
use gpui_kit::*;

use crate::design::tokens::{fs, radius, size, space};
use crate::design::{Ink, ink};
use crate::i18n::{L, t};
use crate::ui::btn;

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

pub const APP_VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));

pub fn titlebar(cx: &App) -> impl IntoElement {
    let ink = ink(cx);
    TitleBar::new().child(product_mark(&ink))
}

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

    let labels: Vec<&str> = Screen::ALL.iter().map(|s| s.nav_label()).collect();
    div()
        .w(px(size::sidebar_width(&labels)))
        .h_full()
        .flex()
        .flex_col()
        .bg(ink.bg)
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

pub fn status_bar(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> Stateful<Div> {
    let ink = ink(cx);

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

    let undo = app.undo_live();

    let urgent_notice = matches!(
        app.notice.as_ref().map(|n| n.kind),
        Some(NoticeKind::Warn | NoticeKind::Error)
    );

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
                if app.tasks.is_empty() || app.screen == Screen::Queue {
                    String::new()
                } else {
                    app.queue_summary()
                }
            })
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
        row
    };
    left = left.flex_1().min_w_0().justify_end();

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
        .child(engines(app, &ink))
        .child(left)
}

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
    let (dot, fg, tail) = if status.skipped.is_some() {
        (ink.faint, ink.faint, t(L::ENGINE_SKIPPED).to_owned())
    } else if resident && status.ready {
        (ink.accent, ink.accent, t(L::ENGINE_RESIDENT).to_owned())
    } else if status.ready {
        (ink.success, ink.success, t(L::ENGINE_READY).to_owned())
    } else {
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

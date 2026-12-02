use gpui_kit::assets::IconName;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::status_bar::StatusBar;
use gpui_kit::component::{Icon, Sizable, Size as CompSize, TitleBar};
use gpui_kit::*;

use crate::design::tokens::{fs, radius, size, space};
use crate::design::{Ink, ink, motion};
use crate::i18n::{L, t};
use crate::ui::btn;

fn screen_icon(screen: Screen) -> IconName {
    match screen {
        Screen::Queue => IconName::ListChecks,
        Screen::Transcript => IconName::Captions,
        Screen::Hotwords => IconName::Languages,
        Screen::Stats => IconName::ChartColumn,
        Screen::History => IconName::FolderClock,
        Screen::Models => IconName::Boxes,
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
    // 标题栏是浅底，不再套色块。1 用正文色，比例跟 app icon 一致。
    const TILE: f32 = 20.0;
    const K: f32 = TILE / 256.0 * 0.853;
    const OX: f32 = 21.38 * TILE / 256.0;
    const OY: f32 = 18.81 * TILE / 256.0;
    let part = |x0: f32, y0: f32, x1: f32, y1: f32, r: f32| {
        div()
            .absolute()
            .left(px(OX + x0 * K))
            .top(px(OY + y0 * K))
            .w(px((x1 - x0) * K))
            .h(px((y1 - y0) * K))
            .rounded(px(r * K))
            .bg(ink.fg)
    };

    div()
        .flex()
        .items_center()
        .gap(px(space::S1))
        .child(
            div()
                .relative()
                .w(px(TILE))
                .h(px(TILE))
                .child(part(82.0, 40.0, 128.0, 204.0, 8.0))
                .child(part(38.0, 40.0, 128.0, 80.0, 14.0))
                .child(part(38.0, 176.0, 212.0, 204.0, 14.0)),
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
    const BOTTOM: &[Screen] = &[Screen::Models, Screen::Settings, Screen::Guide];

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

    // 只按真正显示的导航项算宽度，隐藏的页面不该撑宽侧栏。
    let labels: Vec<&str> = TOP
        .iter()
        .chain(BOTTOM.iter())
        .map(|s| s.nav_label())
        .collect();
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

fn nav_item(app: &OneAsrApp, screen: Screen, cx: &mut Context<OneAsrApp>) -> impl IntoElement {
    let ink = ink(cx);
    let active = app.screen == screen;
    let fg = if active { ink.accent_fg } else { ink.muted };
    let weight = if active {
        FontWeight(500.0)
    } else {
        FontWeight(400.0)
    };
    let queue_count = (screen == Screen::Queue)
        .then_some(app.tasks().len())
        .filter(|count| *count > 0)
        .unwrap_or(0);
    let missing_model = screen == Screen::Models
        && app
            .start_blocker()
            .is_some_and(|reason| crate::i18n::is_model_reason(&reason));
    let aria_label = if missing_model {
        format!("{} · {}", screen.nav_label(), t(L::ENGINE_NO_MODEL))
    } else {
        screen.nav_label().to_owned()
    };
    let anim_id = ElementId::Name(format!("nav-{}", screen.nav_id()).into());
    let from_bg = if active { ink.bg } else { ink.accent_soft };
    let to_bg = if active { ink.accent_soft } else { ink.bg };

    let item = div()
        .id(ElementId::Name(format!("nav-{}", screen.nav_id()).into()))
        .relative()
        .h(px(size::NAV_ROW))
        .mb(px(2.0))
        .px(px(space::S2))
        .flex()
        .items_center()
        .rounded(px(radius::CONTROL))
        .text_size(px(fs::BODY))
        .font_weight(weight)
        .text_color(fg)
        .role(Role::Button)
        .aria_label(aria_label)
        .accessibility_id(format!("nav-{}", screen.nav_id()))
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

    let item = if active {
        item
    } else {
        item.hover(|s| s.bg(ink.hover))
    };

    let item = if queue_count > 0 {
        item.child(
            div()
                .absolute()
                .top(px(space::S1))
                .right(px(space::S1))
                .min_w(px(18.0))
                .h(px(18.0))
                .px(px(space::S1))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(ink.surface)
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .font_features(crate::design::tabular())
                .child(queue_count.to_string()),
        )
    } else {
        item
    };

    let item = if missing_model {
        item.child(
            div()
                .absolute()
                .right(px(space::S2))
                .size(px(6.0))
                .rounded_full()
                .bg(ink.warn),
        )
    } else {
        item
    };

    item.with_animation(anim_id, motion::enter(motion::DUR_MICRO), move |this, p| {
        this.bg(from_bg.blend(to_bg.alpha(p)))
    })
}

pub fn status_bar(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> impl IntoElement {
    let ink = ink(cx);
    let bar = StatusBar::new().left(engines(app, &ink));

    if let Some((current, total)) = app.batch_progress() {
        let running = crate::i18n::status_running(current, total);
        return bar.child(
            div()
                .id("status-run")
                .flex()
                .items_center()
                .gap(px(space::S2))
                .role(Role::Status)
                .aria_label(running.clone())
                .child(
                    Progress::new("status-run")
                        .loading(true)
                        .w(px(96.))
                        .accessibility_label(running.clone()),
                )
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.accent_fg)
                        .font_features(crate::design::tabular())
                        .child(running),
                ),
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
                if app.tasks().is_empty() || app.screen == Screen::Queue {
                    String::new()
                } else {
                    app.queue_summary()
                }
            })
    };

    let left = if undo.is_some() {
        div()
            .flex()
            .items_center()
            .gap(px(space::S2))
            .text_color(ink.warn)
            .child(div().child(text.clone()))
            .child(
                btn::ghost("undo-last")
                    .xsmall()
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
                .font_features(crate::design::tabular())
                .child(text.clone()),
        );
        if dirty.is_some() {
            row = row.child(dirty_action(cx));
        }
        row
    };
    let left = left
        .id("status-message")
        .flex_1()
        .min_w_0()
        .justify_end()
        .role(Role::Status)
        .aria_label(text.clone())
        .accessibility_id("status-bar");

    let (anim_id, duration) = status_anim_spec(undo.is_some(), app.notice.as_ref());
    let left = left.with_animation(
        ElementId::Name(anim_id.into()),
        crate::design::motion::enter(duration),
        |this, p| this.opacity(p),
    );

    bar.right(left)
}

/// 状态栏右侧通知的动画标识：持续刷新频道（如模型下载进度）复用稳定 ID，
/// 避免每次百分比变化就重新从透明度 0 淡入导致一闪一闪。
fn status_anim_spec(undo: bool, notice: Option<&Notice>) -> (String, std::time::Duration) {
    if undo {
        return ("status-undo".to_owned(), crate::design::motion::DUR_POPOVER);
    }
    let id = match notice {
        Some(n) if n.channel.is_some() => {
            format!("status-channel-{}", n.channel.unwrap_or_default())
        }
        Some(n) => format!("status-notice-{:?}", n.at),
        None => "status-idle".to_owned(),
    };
    (id, crate::design::motion::DUR_MICRO)
}

fn dirty_action(cx: &mut Context<OneAsrApp>) -> impl IntoElement {
    btn::ghost("dirty-go")
        .xsmall()
        .label(t(L::DIRTY_GO_SAVE))
        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.go_dirty_target(window, cx)))
}

pub(crate) fn engines(app: &OneAsrApp, ink: &Ink) -> Div {
    let (asr, align) = app.engine_status();
    let (asr_resident, align_resident) = app.resident();
    // 自带时间轴的路线里出时间轴的是 ASR 自己，驻留状态也跟着它读：
    // 否则 Fluid 明明在显存里，底栏却报「ForcedAligner Ultra 就绪」。
    let align_resident = if app.settings().uses_native_timestamps() {
        asr_resident
    } else {
        align_resident
    };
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
    let (dot, fg, tail) = if let Some(skipped) = status.skipped.as_deref() {
        (ink.faint, ink.faint, skipped.to_owned())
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

#[cfg(test)]
mod tests {
    use super::status_anim_spec;
    use crate::app::Notice;

    #[test]
    fn live_download_notices_keep_a_stable_animation_id() {
        let a = Notice::live("download", "Fluid Speech Pro · 58%");
        std::thread::sleep(std::time::Duration::from_micros(2_000));
        let b = Notice::live("download", "Fluid Speech Pro · 59%");

        let (id_a, _) = status_anim_spec(false, Some(&a));
        let (id_b, _) = status_anim_spec(false, Some(&b));
        assert_eq!(
            id_a, id_b,
            "同一频道的下载进度更新必须复用稳定动画 ID，否则每次百分比跳动都会闪烁"
        );

        let done = Notice::ok("Fluid Speech Pro 下载完成");
        let (id_done, _) = status_anim_spec(false, Some(&done));
        assert_ne!(id_done, id_a, "下载完成后的新通知应当有独立动画 ID");
    }

    #[test]
    fn status_running_formats_queue_fraction_bilingually() {
        use oneasr_core::i18n::UiLang;
        assert_eq!(
            crate::i18n::status_running_in(UiLang::Zh, 2, 10),
            "进行中 2/10"
        );
        assert_eq!(
            crate::i18n::status_running_in(UiLang::En, 2, 10),
            "Working 2/10"
        );
    }
}

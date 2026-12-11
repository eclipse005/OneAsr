use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::motion::spring;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::status_bar::StatusBar;
use gpui_kit::component::{Icon, Sizable, Size as CompSize, TitleBar};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use oneasr_core::ModelId;

use crate::design::tokens::{fs, layout, radius, size, space};
use crate::design::{Ink, ink, motion};
use crate::i18n::{L, t};
use crate::ui::btn;

type EngineMenuHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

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
use crate::app::{Notice, NoticeAction, NoticeKind, OneAsrApp, UndoKind};
use crate::ui::Screen;

pub const APP_VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));

pub fn titlebar(cx: &App) -> impl IntoElement {
    let ink = ink(cx);
    TitleBar::new().child(product_mark(&ink))
}

fn product_mark(ink: &Ink) -> Div {
    const H: f32 = 18.0;
    const K: f32 = H / 164.0;
    const W: f32 = 174.0 * K;
    let part = |x0: f32, y0: f32, x1: f32, y1: f32, r: f32| {
        div()
            .absolute()
            .left(px((x0 - 38.0) * K))
            .top(px((y0 - 40.0) * K))
            .w(px((x1 - x0) * K))
            .h(px((y1 - y0) * K))
            .rounded(px(r * K))
            .bg(ink.fg)
    };

    div()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .child(
            div()
                .relative()
                .w(px(W))
                .h(px(H))
                .child(part(82.0, 40.0, 128.0, 204.0, 8.0))
                .child(part(38.0, 40.0, 128.0, 80.0, 14.0))
                .child(part(38.0, 176.0, 212.0, 204.0, 14.0)),
        )
        .child(
            div()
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

pub fn sidebar(
    app: &OneAsrApp,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> impl IntoElement {
    let ink = ink(cx);
    let compact = matches!(
        layout::Width::from_px(f32::from(window.viewport_size().width)),
        layout::Width::Compact
    );
    const TOP: &[Screen] = &[
        Screen::Queue,
        Screen::Transcript,
        Screen::Hotwords,
        Screen::Stats,
        Screen::History,
    ];
    const BOTTOM: &[Screen] = &[Screen::Models, Screen::Settings, Screen::Guide];
    let top_active = TOP.iter().position(|s| *s == app.screen);
    let bottom_active = BOTTOM.iter().position(|s| *s == app.screen);
    let top_col = nav_group("top", TOP, top_active, compact, app, window, cx)
        .px(px(space::S2))
        .pt(px(space::S3));
    let bottom_col = nav_group("bottom", BOTTOM, bottom_active, compact, app, window, cx)
        .px(px(space::S2))
        .pt(px(space::S3))
        .mt(px(space::S2))
        .border_t_1()
        .border_color(ink.border);

    let labels: Vec<&str> = TOP
        .iter()
        .chain(BOTTOM.iter())
        .map(|s| s.nav_label())
        .collect();
    let sidebar_w = if compact {
        size::SIDEBAR_COMPACT
    } else {
        size::sidebar_width(&labels)
    };
    div()
        .id("sidebar")
        .test_support()
        .w(px(sidebar_w))
        .flex_shrink_0()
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

type NavRow = (f32, f32);

struct NavGroupState {
    rows: Rc<RefCell<Vec<NavRow>>>,
}

pub(crate) fn nav_pill_rect(rows: &[(f32, f32)], origin_y: f32, pos: f32) -> Option<(f32, f32)> {
    let last = rows.len().checked_sub(1)?;
    let pos = pos.clamp(0.0, last as f32);
    let ix = pos.floor() as usize;
    let t = pos - ix as f32;
    let (from_y, from_h) = *rows.get(ix)?;
    let (to_y, to_h) = *rows.get(ix + 1).unwrap_or(&(from_y, from_h));
    let y = from_y - origin_y;
    let h = from_h;
    let to_y = to_y - origin_y;
    Some((y + (to_y - y) * t, h + (to_h - h) * t))
}

fn nav_group(
    key: &'static str,
    screens: &[Screen],
    active: Option<usize>,
    compact: bool,
    app: &OneAsrApp,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let ink = ink(cx);
    let state = window.use_keyed_state(
        ElementId::Name(format!("nav-group-state-{key}").into()),
        cx,
        |_, _| NavGroupState {
            rows: Rc::new(RefCell::new(Vec::new())),
        },
    );
    let rows_rc = state.read(cx).rows.clone();

    // 官方 spring 试点：参数走 design::motion 令牌（与旧 SPRING_SNAPPY 同手感），
    // 静止时官方实现不请求帧；reduce-motion 由其内部按 cx.reduce_motion 接管。
    let pos = active.map(|ix| {
        spring(
            format!("nav-pill-{key}"),
            ix as f32,
            motion::spring_snappy(),
            window,
            cx,
        )
    });

    let pill: Option<AnyElement> = pos.and_then(|pos| {
        let rows = rows_rc.borrow();
        let origin_y = rows.first().map(|r| r.0).unwrap_or(0.0);
        let (y, height) = nav_pill_rect(&rows, origin_y, pos)?;
        let anim_id = nav_anim_spec(true, key)?;
        Some(
            div()
                .id(ElementId::Name(format!("nav-magic-pill-{key}").into()))
                .test_support()
                .absolute()
                .left_0()
                .right_0()
                .top(px(y))
                .h(px(height))
                .rounded(px(radius::CONTROL))
                .border_1()
                .border_color(ink.accent.alpha(0.30))
                .bg(ink.accent_soft)
                .with_animation(
                    ElementId::Name(anim_id.into()),
                    motion::enter(motion::DUR_MICRO),
                    |this, p| this.opacity(p),
                )
                .into_any_element(),
        )
    });

    let measured = rows_rc.clone();
    let mut rows_col = div().flex().flex_col().on_children_prepainted(
        move |bounds: Vec<Bounds<Pixels>>, window, _| {
            let next: Vec<NavRow> = bounds
                .iter()
                .map(|b| (f32::from(b.origin.y), f32::from(b.size.height)))
                .collect();
            if *measured.borrow() != next {
                *measured.borrow_mut() = next;
                window.request_animation_frame();
            }
        },
    );
    for screen in screens {
        rows_col = rows_col.child(nav_item(app, *screen, compact, cx));
    }

    div()
        .flex()
        .flex_col()
        .child(div().relative().w_full().children(pill).child(rows_col))
}

fn nav_item(
    app: &OneAsrApp,
    screen: Screen,
    compact: bool,
    cx: &mut Context<OneAsrApp>,
) -> impl IntoElement {
    let ink = ink(cx);
    let active = app.screen == screen;
    let fg = if active { ink.accent_fg } else { ink.muted };
    let weight = if active {
        FontWeight(500.0)
    } else {
        FontWeight(400.0)
    };
    let missing_model = screen == Screen::Models
        && app
            .start_blocker()
            .is_some_and(|reason| crate::i18n::is_model_reason(&reason));
    let aria_label = if missing_model {
        format!("{} · {}", screen.nav_label(), t(L::ENGINE_NO_MODEL))
    } else {
        screen.nav_label().to_owned()
    };
    let tooltip_label = aria_label.clone();

    let item = div()
        .id(ElementId::Name(format!("nav-{}", screen.nav_id()).into()))
        .test_support()
        .relative()
        .h(px(size::NAV_ROW))
        .mb(px(2.0))
        .flex()
        .items_center()
        .when(compact, |this| this.justify_center())
        .when(!compact, |this| this.px(px(space::S2)).gap(px(space::S2)))
        .rounded(px(radius::CONTROL))
        .text_size(px(fs::BODY))
        .font_weight(weight)
        .text_color(fg)
        .role(Role::Button)
        .aria_label(aria_label)
        .accessibility_id(format!("nav-{}", screen.nav_id()))
        .aria_selected(active)
        .tab_index(0)
        .border(px(NAV_ROW_BORDER))
        .border_color(gpui_kit::transparent_black())
        .focus_visible(|style| style.bg(ink.accent_soft).border_color(ink.accent))
        .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
            if ev.keystroke.key == "enter" || ev.keystroke.key == " " {
                this.go_screen(screen, window, cx);
            }
        }));

    let icon = div()
        .id(ElementId::Name(
            format!("nav-{}-icon", screen.nav_id()).into(),
        ))
        .test_support()
        .relative()
        .size(px(size::NAV_ICON))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .child(
            Icon::new(screen_icon(screen))
                .with_size(CompSize::Size(px(size::NAV_ICON)))
                .text_color(fg),
        )
        .when(missing_model, |this| {
            this.child(
                div()
                    .id("nav-models-dot")
                    .test_support()
                    .absolute()
                    .top(px(-2.0))
                    .right(px(-2.0))
                    .size(px(6.0))
                    .rounded_full()
                    .bg(ink.warn),
            )
        });

    let item = item
        .child(icon)
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.go_screen(screen, window, cx);
        }))
        .when(!compact, |this| {
            this.child(
                div()
                    .id(ElementId::Name(
                        format!("nav-{}-label", screen.nav_id()).into(),
                    ))
                    .test_support()
                    .child(screen.nav_label()),
            )
        })
        .when(compact, |this| {
            this.tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(tooltip_label.clone()).build(window, cx)
            })
        });

    if active {
        item
    } else {
        item.hover(|s| s.bg(ink.hover))
    }
}

const NAV_ROW_BORDER: f32 = 1.0;

fn nav_anim_spec(active: bool, nav_id: &str) -> Option<String> {
    active.then(|| format!("nav-{nav_id}-on"))
}

pub fn status_bar(
    window: &mut Window,
    app: &OneAsrApp,
    cx: &mut Context<OneAsrApp>,
) -> impl IntoElement {
    let ink = ink(cx);
    let compact = matches!(
        layout::Width::from_px(f32::from(window.viewport_size().width)),
        layout::Width::Compact
    );
    let bar = StatusBar::new().left(engines(app, &ink, compact, window, cx));

    let last_message =
        window.use_keyed_state(ElementId::Name("status-presence".into()), cx, |_, _| {
            StatusLastMessage {
                last: Rc::new(RefCell::new(None)),
            }
        });

    if let Some((current, total)) = app.batch_progress() {
        // 批量运行时提示位让给进度：Presence 按逻辑关采样，退场在批量期间播完。
        let _ = gpui_kit::base::motion::Presence::new("status-presence", false)
            .transition(
                gpui_kit::base::motion::Transition::new(motion::exit_hold())
                    .easing(gpui_kit::base::motion::Easing::EaseIn),
            )
            .sample(window, cx);
        let running = crate::i18n::status_running(current, total);
        let fraction = app.displayed_fraction(window, cx).map(|part| {
            let completed = current.saturating_sub(1);
            let safe_total = total.max(1) as f32;
            ((completed as f32 + part) / safe_total).clamp(0.0, 1.0)
        });
        let text: AnyElement = match app.remaining_estimate() {
            Some(remaining) => {
                let remaining_text = crate::i18n::remaining(remaining);
                div()
                    .flex()
                    .items_center()
                    .child(format!("{running} · "))
                    .child(crate::ui::motion::rolling::rolling_digits(
                        "status-remaining",
                        &remaining_text,
                        window,
                        cx,
                    ))
                    .into_any_element()
            }
            None => div().child(running.clone()).into_any_element(),
        };
        let mut progress = Progress::new("status-run-progress")
            .w(px(96.))
            .accessibility_label(running.clone());
        progress = match fraction {
            Some(value) => progress.value(crate::design::motion::fraction_percent(value)),
            None => progress.loading(true),
        };
        return bar.child(
            div()
                .id("status-run")
                .flex()
                .items_center()
                .gap(px(space::S2))
                .role(Role::Status)
                .aria_label(running)
                .child(progress)
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.accent_fg)
                        .font_features(crate::design::tabular())
                        .child(text),
                ),
        );
    }

    let undo = app.undo_live();

    let lang = app.ui_lang();
    let dirty = app.dirty_hint_text(lang);

    // 提示位只放一条：撤销 > 通知 > 未保存。
    // 「被未保存挡住」的通知与底栏的未保存提示说的是同一件事，所以它们共用同一个
    // 位置、同一个外观、同一个跳转入口——不再并排出现两遍。
    // 别的通知（下载进度、模型缺失……）说的是另一件事，照旧与未保存提示并存。
    let unsaved_notice = app
        .notice
        .as_ref()
        .filter(|notice| notice.action == Some(NoticeAction::GoUnsaved));
    let message = if let Some(state) = undo {
        Some(StatusMessage {
            tone: ink.warn,
            icon: None,
            undo: true,
            go_unsaved: false,
            anim: "status-undo".to_owned(),
            text: match state.kind {
                UndoKind::Clear => crate::i18n::cleared_undo_in(lang, state.removed),
                UndoKind::Remove => L::ROW_REMOVED.get(lang).to_owned(),
                UndoKind::Script => L::SCRIPT_REMOVED_UNDO.get(lang).to_owned(),
            },
        })
    } else {
        app.notice.as_ref().map(|notice| StatusMessage {
            text: notice.message(app.ui_lang()),
            tone: match notice.kind {
                NoticeKind::Ok => ink.success,
                NoticeKind::Warn => ink.warn,
                NoticeKind::Error => ink.danger,
                NoticeKind::Info => ink.muted,
            },
            icon: match notice.kind {
                NoticeKind::Ok => Some(IconName::CircleCheck),
                NoticeKind::Warn => Some(IconName::TriangleAlert),
                NoticeKind::Error => Some(IconName::CircleX),
                NoticeKind::Info => None,
            },
            undo: false,
            go_unsaved: notice.action == Some(NoticeAction::GoUnsaved),
            anim: notice_anim_id(notice),
        })
    };

    // 官方 Presence：逻辑开合决定采样目标，退场期间保持挂载播完。
    let sample = gpui_kit::base::motion::Presence::new("status-presence", message.is_some())
        .transition(
            gpui_kit::base::motion::Transition::new(motion::exit_hold())
                .easing(gpui_kit::base::motion::Easing::EaseIn),
        )
        .sample(window, cx);
    let last = last_message.read(cx).last.clone();
    if let Some(current) = &message {
        *last.borrow_mut() = Some(current.clone());
    }
    let shown = match (&message, sample.should_render()) {
        (Some(message), _) => Some(message.clone()),
        (None, true) => last.borrow().clone(),
        (None, false) => None,
    };
    let exiting = message.is_none() && sample.should_render();
    let opacity = sample.progress;

    let text = match &shown {
        Some(message) => message.text.clone(),
        None if app.tasks().is_empty() => String::new(),
        None => app.queue_summary(),
    };

    // 未保存提示：被未保存挡住的那条通知自己就长成这颗胶囊，此时不再另摆一条。
    let unsaved_slot: Option<AnyElement> = dirty
        .filter(|_| unsaved_notice.is_none())
        .map(|hint| unsaved_pill(hint, lang, &ink, cx));

    let message_slot: AnyElement = match &shown {
        Some(message) if message.go_unsaved => {
            // 未保存提示：它自己就是入口——点「去处理」跳到该保存的地方。
            let row = div()
                .id("status-message")
                .test_support()
                .min_w_0()
                .role(Role::Status)
                .aria_label(message.text.clone())
                .accessibility_id("status-bar")
                .child(unsaved_pill(message.text.clone(), lang, &ink, cx));
            if exiting {
                row.opacity(opacity).into_any_element()
            } else {
                let (anim_id, duration) = status_anim_spec(message);
                row.with_animation(
                    ElementId::Name(anim_id.into()),
                    crate::design::motion::enter(duration),
                    |this, p| this.opacity(p),
                )
                .into_any_element()
            }
        }
        Some(message) => {
            let row = status_message_row(message, exiting, lang, &ink, cx)
                .id("status-message")
                .test_support()
                .min_w_0()
                .role(Role::Status)
                .aria_label(message.text.clone())
                .accessibility_id("status-bar");
            if exiting {
                row.opacity(opacity).into_any_element()
            } else {
                let (anim_id, duration) = status_anim_spec(message);
                row.with_animation(
                    ElementId::Name(anim_id.into()),
                    crate::design::motion::enter(duration),
                    |this, p| this.opacity(p),
                )
                .into_any_element()
            }
        }
        None => div()
            .id("status-message")
            .test_support()
            .min_w_0()
            .role(Role::Status)
            .aria_label(text.clone())
            .accessibility_id("status-bar")
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_color(ink.muted)
                    .font_features(crate::design::tabular())
                    .child(text.clone()),
            )
            .into_any_element(),
    };

    // 只有未保存提示、没有别的消息时，右侧就放那颗胶囊，别再挤一句队列汇总。
    let message_slot = if shown.is_none() && unsaved_slot.is_some() {
        div().into_any_element()
    } else {
        div()
            .max_w(px(360.0))
            .min_w_0()
            .flex()
            .items_center()
            .justify_end()
            .child(message_slot)
            .into_any_element()
    };

    bar.right(
        div()
            .id("status-right")
            .test_support()
            .flex()
            .items_center()
            .justify_end()
            .gap(px(space::S3))
            .min_w_0()
            .children(unsaved_slot)
            .child(message_slot),
    )
}

/// 未保存提示：它自己就是入口——点「去处理」跳到该保存的地方。
/// 底栏的未保存状态与「被未保存挡住」的通知共用这一颗胶囊，不再并排出现两遍。
fn unsaved_pill(
    hint: String,
    lang: oneasr_core::i18n::UiLang,
    ink: &Ink,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let label = L::DIRTY_GO_SAVE.get(lang);
    div()
        .id("status-unsaved")
        .test_support()
        .flex_shrink_0()
        .max_w(px(340.0))
        .flex()
        .items_center()
        .gap(px(space::S1))
        .pl(px(space::S2))
        .rounded(px(radius::PILL))
        .bg(ink.warn_soft)
        .aria_label(format!("{hint} · {label}"))
        .child(
            Icon::new(IconName::TriangleAlert)
                .xsmall()
                .text_color(ink.warn),
        )
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(fs::META))
                .text_color(ink.warn)
                .child(hint),
        )
        .child(
            btn::ghost("status-unsaved-go")
                .xsmall()
                .label(label)
                .accessibility_label(label)
                .on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.go_dirty_target(window, cx)
                    }),
                ),
        )
        .into_any_element()
}

#[derive(Clone)]
struct StatusMessage {
    text: String,
    tone: Hsla,
    icon: Option<IconName>,
    undo: bool,
    /// 这条提示是不是「有未保存的改动」那一类：是就长成可跳转的胶囊。
    go_unsaved: bool,
    /// 动画身份：同一条提示换一个身份才重新播入场动画。
    anim: String,
}

/// 官方 Presence 只管进度不存内容：退场期间要继续渲染的最后一帧消息存这里。
struct StatusLastMessage {
    last: Rc<RefCell<Option<StatusMessage>>>,
}

fn status_message_row(
    message: &StatusMessage,
    exiting: bool,
    lang: oneasr_core::i18n::UiLang,
    ink: &Ink,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    if message.undo {
        let mut row = div()
            .flex()
            .items_center()
            .gap(px(space::S2))
            .text_color(ink.warn)
            .child(div().child(message.text.clone()));
        if !exiting {
            row = row.child(
                btn::ghost("undo-last")
                    .xsmall()
                    .label(L::UNDO.get(lang))
                    .accessibility_label(L::UNDO.get(lang))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.undo_last(cx))),
            );
        }
        return row;
    }

    let mut row = div()
        .flex()
        .flex_1()
        .min_w_0()
        .justify_end()
        .items_center()
        .gap(px(space::S2))
        .text_color(message.tone);
    if let Some(icon) = message.icon {
        row = row.child(Icon::new(icon).small().text_color(message.tone));
    }
    row = row.child(
        div()
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .text_color(message.tone)
            .font_features(crate::design::tabular())
            .child(message.text.clone()),
    );
    row
}

fn status_anim_spec(message: &StatusMessage) -> (String, std::time::Duration) {
    if message.undo {
        return ("status-undo".to_owned(), crate::design::motion::DUR_POPOVER);
    }
    (message.anim.clone(), crate::design::motion::DUR_MICRO)
}

/// 通知的动画身份：同一条渠道的连续通知共用一个身份，滚动更新不重播动画。
fn notice_anim_id(notice: &Notice) -> String {
    match notice.channel {
        Some(channel) => format!("status-channel-{channel}"),
        None => format!("status-notice-{:?}", notice.at),
    }
}

pub(crate) fn engines(
    app: &OneAsrApp,
    ink: &Ink,
    compact: bool,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let (asr, _) = app.engine_status();
    let (asr_resident, align_resident) = app.resident();
    let held = asr_resident || align_resident;
    let settings = app.settings();
    let asr_current = settings.selected_asr_id();
    let asr_menu = asr_menu_entries(app, asr_current);

    div()
        .flex()
        .items_center()
        .gap(px(if compact { space::S2 } else { space::S3 }))
        .child(engine_chip(
            "asr",
            t(L::ENGINE_ASR),
            &asr,
            held,
            asr_current,
            asr_menu,
            compact,
            app,
            ink,
            window,
            cx,
        ))
}

#[derive(Clone)]
struct EngineMenuEntry {
    id: ModelId,
    checked: bool,
    label: String,
}

fn asr_menu_entries(app: &OneAsrApp, current: ModelId) -> Vec<EngineMenuEntry> {
    let settings = app.settings();
    ModelId::asr_choices()
        .iter()
        .filter_map(|base| {
            let keep_variant = current.is_variant() && current.asr_base() == *base;
            let id = base.with_variant(keep_variant);
            if !app.model_ready(id) {
                return None;
            }
            let timing = settings.asr_timing_of(*base);
            if let oneasr_core::settings::AsrTiming::Aligner(aligner) = timing
                && !app.model_ready(aligner)
            {
                return None;
            }
            let timing_label = match timing {
                oneasr_core::settings::AsrTiming::Builtin => {
                    t(L::MODELS_BADGE_NATIVE_TIMING).to_owned()
                }
                oneasr_core::settings::AsrTiming::Aligner(aligner) => {
                    crate::i18n::short_label(aligner)
                }
            };
            Some(EngineMenuEntry {
                id,
                checked: id.asr_base() == current.asr_base(),
                label: format!("{} · {timing_label}", crate::i18n::short_label(id)),
            })
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn engine_chip(
    role_key: &'static str,
    kind: &'static str,
    status: &crate::app::EngineStatus,
    resident: bool,
    current: ModelId,
    entries: Vec<EngineMenuEntry>,
    compact: bool,
    app: &OneAsrApp,
    ink: &Ink,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> impl IntoElement {
    let (dot, tail) = if let Some(skipped) = status.skipped.as_deref() {
        (ink.faint, Some((skipped.to_owned(), ink.faint)))
    } else if resident && status.ready {
        (ink.accent, None)
    } else if status.ready {
        (ink.success, None)
    } else {
        let reason = status.reason.as_deref().unwrap_or("");
        let short = crate::i18n::engine_reason_in(app.ui_lang(), reason).to_owned();
        (ink.warn, Some((short, ink.warn)))
    };

    let handlers: Vec<EngineMenuHandler> = entries
        .iter()
        .map(|entry| {
            let id = entry.id;
            Rc::new(
                cx.listener(move |this: &mut OneAsrApp, _: &ClickEvent, _, cx| {
                    this.set_default_model(id, cx);
                    this.close_engine_menu(cx);
                }),
            ) as EngineMenuHandler
        })
        .collect();

    let open_models: EngineMenuHandler = Rc::new(cx.listener(|this, _: &ClickEvent, _, cx| {
        this.open_models(cx);
        this.close_engine_menu(cx);
    }));

    let is_open = app.engine_menu_open(role_key);
    let trigger_id = ElementId::Name(format!("engine-{}-{}", role_key, current.as_str()).into());
    let config = crate::ui::model_stack_label(
        current,
        app.settings().timeline_aligner(),
        app.settings().uses_native_timestamps(),
    );
    let hint = {
        let base = crate::i18n::engine_chip_hint(app.ui_lang(), &config, resident && status.ready);
        if compact {
            format!("{kind} · {base}")
        } else {
            base
        }
    };

    let pulse_id =
        ElementId::Name(format!("engine-pulse-{}-{}", role_key, current.as_str()).into());
    let trigger_ink = *ink;

    let trigger = btn::ghost(trigger_id)
        .xsmall()
        .compact()
        .h(px(size::CONTROL_ROW))
        .rounded(px(radius::CONTROL))
        .accessibility_label(hint.clone())
        .tooltip(hint)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .with_animation(pulse_id, motion::enter(motion::DUR_MICRO), |this, p| {
                    this.opacity(0.62 + 0.38 * p)
                })
                .child(div().size(px(6.0)).rounded_full().bg(dot))
                .when(!compact, |this| {
                    this.child(
                        div()
                            .text_size(px(fs::META))
                            .text_color(trigger_ink.faint)
                            .child(kind),
                    )
                })
                .child(
                    div()
                        .text_size(px(fs::META))
                        .font_weight(FontWeight(500.0))
                        .text_color(trigger_ink.fg)
                        .child(status.label.clone()),
                )
                .when_some(tail, |this, (text, fg)| {
                    this.child(div().text_size(px(fs::META)).text_color(fg).child(text))
                })
                .when(resident && status.ready, |this| {
                    // 常驻用文字徽章：11px 图钉在状态栏高度上看不清是个什么，
                    // 「常驻」二字一眼可读，样式与其它状态 pill 一致。
                    this.child(
                        div()
                            .px(px(space::S2))
                            .py(px(1.0))
                            .rounded(px(radius::PILL))
                            .bg(trigger_ink.accent_soft)
                            .text_size(px(fs::META))
                            .text_color(trigger_ink.accent)
                            .child(t(L::ENGINE_RESIDENT_BADGE)),
                    )
                })
                .child(
                    Icon::new(IconName::ChevronsUpDown)
                        .size(px(11.0))
                        .text_color(trigger_ink.faint),
                ),
        );

    let panel_ink = *ink;
    let title = kind;
    let open_models_row = open_models.clone();
    let panel_entries = entries.clone();
    let panel_handlers = handlers.clone();

    // 退场：逻辑关后保持挂载淡出（官方 Presence），播完才卸载。
    let exit_sample = gpui_kit::base::motion::Presence::new(
        format!("engine-popover-presence-{role_key}"),
        is_open,
    )
    .transition(
        gpui_kit::base::motion::Transition::new(crate::design::motion::exit_hold())
            .easing(gpui_kit::base::motion::Easing::EaseIn),
    )
    .sample(window, cx);
    let effective_open = is_open || exit_sample.should_render();
    let exit_progress = exit_sample.progress;

    Popover::new(ElementId::Name(format!("engine-popover-{role_key}").into()))
        // 状态栏贴在窗口底边：浮层必须向上展开。TopLeft 会向下弹出
        // 直接溢出窗口（之前就是这个锚点，一直向下延伸出界）。
        .anchor(Anchor::BottomLeft)
        .offset(px(space::S2))
        .open(effective_open)
        .on_open_change(
            cx.listener(move |this, open: &bool, _, cx| this.set_engine_menu(role_key, *open, cx)),
        )
        .trigger(trigger)
        .content(move |_, window, cx| {
            div()
                .id(ElementId::Name(
                    format!("engine-popover-panel-{role_key}").into(),
                ))
                .test_support()
                // 宽度随条目最长标签收紧；上限防空条目时浮层容器默认值过宽
                .max_w(px(240.0))
                .p(px(3.0))
                .flex()
                .flex_col()
                .gap(px(1.0))
                .child(
                    div()
                        .px(px(6.0))
                        .py(px(3.0))
                        .text_size(px(fs::META))
                        .text_color(panel_ink.faint)
                        .child(title),
                )
                .when(panel_entries.is_empty(), |this| {
                    this.child(
                        div()
                            .px(px(6.0))
                            .py(px(space::S1))
                            .text_size(px(fs::META))
                            .text_color(panel_ink.muted)
                            .child(t(L::ENGINE_NO_READY)),
                    )
                })
                // 选中框在条目间滑动（官方 spring，保速重定向）；行高 26 + gap 1 = 步幅 27。
                .child({
                    let checked_ix = panel_entries.iter().position(|entry| entry.checked);
                    let indicator = crate::ui::motion::indicator::sliding_box(
                        &format!("engine-popover-{role_key}"),
                        checked_ix,
                        26.0,
                        27.0,
                        panel_ink.accent_soft,
                        window,
                        cx,
                    );
                    div()
                        .relative()
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .when_some(indicator, |this, el| this.child(el))
                        .children(panel_entries.iter().enumerate().map(|(ix, entry)| {
                            let handler = panel_handlers[ix].clone();
                            engine_row(role_key, entry, handler, &panel_ink)
                        }))
                })
                .child(
                    div()
                        .h(px(1.0))
                        .mx(px(4.0))
                        .my(px(4.0))
                        .bg(panel_ink.border),
                )
                .child(
                    div()
                        .id(ElementId::Name(
                            format!("engine-open-models-{role_key}").into(),
                        ))
                        .h(px(26.0))
                        .px(px(6.0))
                        .rounded(px(radius::CONTROL))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(6.0))
                        .text_size(px(fs::META))
                        .text_color(panel_ink.muted)
                        .cursor_pointer()
                        .hover(|style| style.bg(panel_ink.accent_soft).text_color(panel_ink.fg))
                        .on_click({
                            let open = open_models_row.clone();
                            move |e, w, cx| (*open)(e, w, cx)
                        })
                        .child(t(L::ENGINE_OPEN_MODELS))
                        .child(
                            Icon::new(IconName::ArrowUpRight)
                                .size(px(12.0))
                                .text_color(panel_ink.faint),
                        ),
                )
                // 入场弹簧（挂链尾：with_animation 会包掉后续样式方法）。
                // 向上展开的浮层从触发器下方 10px 处滑入到位；官方外观
                // 动画在受控 open 下看不见（挂载即终点帧），靠这层补。
                .with_animation(
                    ElementId::Name(format!("engine-popover-in-{role_key}").into()),
                    crate::design::motion::spring_pop_animation(),
                    move |this, p| {
                        this.opacity((p * exit_progress).clamp(0.0, 1.0))
                            .relative()
                            .top(px((1.0 - p) * 10.0))
                    },
                )
        })
}

fn engine_row(
    role_key: &'static str,
    entry: &EngineMenuEntry,
    handler: EngineMenuHandler,
    ink: &Ink,
) -> impl IntoElement {
    let checked = entry.checked;
    div()
        .id(ElementId::Name(
            format!("engine-opt-{}-{}", role_key, entry.id.as_str()).into(),
        ))
        .h(px(26.0))
        .px(px(6.0))
        .rounded(px(radius::CONTROL))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(6.0))
        .cursor_pointer()
        // 选中底色归滑动指示框，行自身透明（hover 仍走 accent_soft）
        .bg(gpui_kit::transparent_black())
        .hover(|style| style.bg(ink.accent_soft))
        .text_size(px(fs::META))
        .font_weight(FontWeight(if checked { 600.0 } else { 400.0 }))
        .text_color(if checked { ink.accent_fg } else { ink.fg })
        .on_click(move |e, w, cx| (*handler)(e, w, cx))
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .child(entry.label.clone()),
        )
        .when(checked, |this| {
            this.child(
                Icon::new(IconName::Check)
                    .xsmall()
                    .text_color(ink.accent_fg),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::{nav_anim_spec, nav_pill_rect, notice_anim_id};
    use crate::app::Notice;

    #[test]
    fn only_the_active_nav_item_carries_an_animation() {
        assert_eq!(
            nav_anim_spec(false, "stats"),
            None,
            "未选中项不能挂动画：gpui 会从挂载时开始播，启动时整列导航从 accent_soft 淡回底色"
        );

        let active = nav_anim_spec(true, "stats").expect("选中项必须播动画");
        for screen in crate::ui::Screen::ALL {
            assert_ne!(
                active,
                format!("nav-{}", screen.nav_id()),
                "动画 ID 与元素 ID 撞了就只在挂载时播一次"
            );
        }
        assert_ne!(
            active,
            nav_anim_spec(true, "queue").expect("选中项必须播动画"),
            "不同页面各自一个动画 ID"
        );
    }

    #[test]
    fn nav_pill_rect_interpolates_down_the_sidebar() {
        let rows = [(52.0, 36.0), (94.0, 40.0), (136.0, 36.0)];
        assert_eq!(nav_pill_rect(&rows, 0.0, 0.0), Some((52.0, 36.0)));
        assert_eq!(nav_pill_rect(&rows, 0.0, 2.0), Some((136.0, 36.0)));
        let (y, h) = nav_pill_rect(&rows, 0.0, 0.5).expect("半路应有药丸");
        assert!((y - 73.0).abs() < 1e-3, "y = {y}");
        assert!((h - 38.0).abs() < 1e-3, "行高也参与插值，实际 {h}");
        assert_eq!(nav_pill_rect(&[], 0.0, 1.0), None);
        assert_eq!(nav_pill_rect(&rows, 50.0, 1.0), Some((44.0, 40.0)));
        assert_eq!(nav_pill_rect(&rows, 10.0, 2.0), Some((126.0, 36.0)));
    }

    #[test]
    fn live_download_notices_keep_a_stable_animation_id() {
        let a = Notice::live("download", "Fluid Speech Pro · 58%");
        std::thread::sleep(std::time::Duration::from_micros(2_000));
        let b = Notice::live("download", "Fluid Speech Pro · 59%");

        let id_a = notice_anim_id(&a);
        let id_b = notice_anim_id(&b);
        assert_eq!(
            id_a, id_b,
            "同一频道的下载进度更新必须复用稳定动画 ID，否则每次百分比跳动都会闪烁"
        );

        let done = Notice::ok("Fluid Speech Pro 下载完成");
        let id_done = notice_anim_id(&done);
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

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::assets::IconName;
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
use crate::app::{Notice, NoticeKind, OneAsrApp, UndoKind};
use crate::ui::Screen;

pub const APP_VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));

pub fn titlebar(cx: &App) -> impl IntoElement {
    let ink = ink(cx);
    TitleBar::new().child(product_mark(&ink))
}

fn product_mark(ink: &Ink) -> Div {
    // 与 `scripts/gen-app-icon.py` 同一个字形：竖笔 + 顶部旗 + 底部横线
    // （256 canvas 上的 x 38..212 / y 40..204）。
    //
    // 容器取**字形自己的包围盒**，不留 256 canvas 的空白：以前容器是 20×20、
    // 图形只占 14×13.6 且偏左上，在标题栏里看着像一枚没读完的小角标。
    // 现在高 18px、宽约 19px，与 14px 字重 600 的「OneAsr」同一条光学中线。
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

    // 紧凑视口自动收拢为 56 px 图标轨，其它档位按实际显示的导航标签算宽度。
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

/// 导航行的 `(y, height)`；由 `on_children_prepainted` 量出，只作为药丸插值输入。
type NavRow = (f32, f32);

/// 一组导航项的跨帧几何与弹簧状态：与 `segmented.rs` 同构，
/// 测量结果跨帧持久，静止时不排帧，只在滑行或几何变化时补帧。
struct NavGroupState {
    rows: Rc<RefCell<Vec<NavRow>>>,
    pos: motion::Spring,
    selected: Option<usize>,
}

/// 魔法药丸在相邻两项之间纵向插值；坐标系是所在 nav 组容器的内缘。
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

/// 渲染一组导航项与它的滑移选中胶囊：
/// 胶囊画在文字/图标**之下**（先挂 `pill`，后挂 `rows_col`），`on_children_prepainted`
/// 只挂在 `rows_col` 上，因此测量结果里只有导航行、不含胶囊自身。
fn nav_group(
    key: &'static str,
    screens: &[Screen],
    active: Option<usize>,
    compact: bool,
    app: &OneAsrApp,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let now = cx.background_executor().now();
    let ink = ink(cx);
    let state = window.use_keyed_state(
        ElementId::Name(format!("nav-group-state-{key}").into()),
        cx,
        |_, _| NavGroupState {
            rows: Rc::new(RefCell::new(Vec::new())),
            pos: motion::Spring::new(active.unwrap_or(0) as f32, now, motion::SPRING_SNAPPY),
            selected: active,
        },
    );

    if state.read(cx).selected != active {
        state.update(cx, |state, _| {
            match (state.selected, active) {
                (Some(_), Some(next)) => state.pos.retarget(next as f32, now),
                (None, Some(next)) => {
                    state.pos = motion::Spring::new(next as f32, now, motion::SPRING_SNAPPY);
                }
                (_, None) => {}
            }
            state.selected = active;
        });
    }

    let (rows_rc, pos, running) = {
        let state = state.read(cx);
        (
            state.rows.clone(),
            state.pos.value(now),
            active.is_some() && state.pos.is_running(now),
        )
    };
    if running {
        window.request_animation_frame();
    }

    let pill: Option<AnyElement> = active.and_then(|_| {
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

    let item = item
        .child(
            Icon::new(screen_icon(screen))
                .with_size(CompSize::Size(px(size::NAV_ICON)))
                .text_color(fg),
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.go_screen(screen, window, cx);
        }))
        .when(!compact, |this| this.child(screen.nav_label()))
        .when(compact, |this| {
            this.tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(tooltip_label.clone()).build(window, cx)
            })
        });

    let item = if active {
        item
    } else {
        item.hover(|s| s.bg(ink.hover))
    };

    if missing_model {
        item.child(
            div()
                .absolute()
                .when(compact, |this| this.top(px(8.0)).right(px(8.0)))
                .when(!compact, |this| this.right(px(space::S2)))
                .size(px(6.0))
                .rounded_full()
                .bg(ink.warn),
        )
    } else {
        item
    }
}

/// 导航行的常驻边框宽度（`border(px(NAV_ROW_BORDER))`）。选中底色层是绝对定位的，
/// 它的包含块是行的内边距盒（边框以内），所以要把这个宽度反向外扩出去，
/// 底色才和整行同尺寸（也就是改动前 `bg` 直接画在整行上的样子）。
const NAV_ROW_BORDER: f32 = 1.0;

/// 导航项选中底色的动画 ID：只有选中项返回 `Some`，未选中项返回 `None` ——
/// 调用方据此决定挂不挂 `with_animation`。
///
/// 动画 ID 必须带上选中态（`-on`）：gpui 的 `AnimationElement` 用元素 ID 记起始
/// 时间（`gpui-pre/src/elements/animation.rs` 的 `AnimationState::start`），同一个 ID
/// 只在挂载时播一次。未选中时不挂、选中时换到 `-on`，它就会在每次激活时重新挂载，
/// 从 0 播一遍。
fn nav_anim_spec(active: bool, nav_id: &str) -> Option<String> {
    active.then(|| format!("nav-{nav_id}-on"))
}

pub fn status_bar(
    window: &mut Window,
    app: &OneAsrApp,
    cx: &mut Context<OneAsrApp>,
) -> impl IntoElement {
    let ink = ink(cx);
    let now = cx.background_executor().now();
    let compact = matches!(
        layout::Width::from_px(f32::from(window.viewport_size().width)),
        layout::Width::Compact
    );
    let bar = StatusBar::new().left(engines(app, &ink, compact, cx));

    // 先取得退场状态：进入批次进度条前清空旧通知的 Presence，
    // 防止跑完退出批次时把跑前早已过期的旧通知闪出来淡出（TLA+ `InvNoStalePresenceFlash`）。
    let presence = window.use_keyed_state(ElementId::Name("status-presence".into()), cx, |_, _| {
        crate::design::motion::Presence::<StatusMessage>::new()
    });

    if let Some((current, total)) = app.batch_progress() {
        presence.update(cx, |presence, _| {
            presence.update(None, now, std::time::Duration::ZERO)
        });
        let running = crate::i18n::status_running(current, total);
        // 批次比例 = (已完成条数 + 当前条比例) / 总数。
        let fraction = app.displayed_fraction(cx).map(|part| {
            let completed = current.saturating_sub(1);
            let safe_total = total.max(1) as f32;
            ((completed as f32 + part) / safe_total).clamp(0.0, 1.0)
        });
        let text = match app.remaining_estimate() {
            Some(remaining) => format!("{running} · {}", crate::i18n::remaining(remaining)),
            None => running.clone(),
        };
        // 进度条与它外面那一行是两个相邻的元素，ElementId 不能重名：
        // 重名时 gpui 把它们当成同一个 stateful 节点，子树的焦点/悬停状态会串。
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

    // 右侧是**两个槽**，谁都不许把谁挤掉：
    //   A. 未保存：只要还有脏的页面/文稿就常驻，配一个「去处理」；
    //   B. 撤销 / 通知：瞬时的，带退场。
    //
    // 以前它们抢同一个槽，优先级压成「撤销 > 未保存 > 通知」，于是一条告警
    // 通知就能把未保存提示顶掉 —— 用户眼睁睁看着脏态消失，其实哪儿也没存。
    let lang = app.ui_lang();
    let dirty = app.dirty_hint_text(lang);

    let message = if let Some(state) = undo {
        Some(StatusMessage {
            tone: ink.warn,
            icon: None,
            undo: true,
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
        })
    };

    // 退场：消息被清掉之后还要再画 DUR_EXIT 那么久，所以上一帧的那条存在窗口里。
    presence.update(cx, |presence, _| {
        presence.update(message, now, motion::exit_hold())
    });
    let (shown, exiting, opacity) = {
        let presence = presence.read(cx);
        (
            presence.visible(now).cloned(),
            presence.is_exiting(now),
            presence.opacity(now),
        )
    };
    // 退场期间要连续帧；在场/空闲时一帧都不排（那两种状态由 `with_animation` 管）。
    if exiting {
        window.request_animation_frame();
    }

    // 槽 A：未保存胶囊。它不参与「谁显示」的竞争，所以不走 `Presence`。
    let dirty_slot: Option<AnyElement> = dirty.map(|hint| dirty_pill(hint, lang, &ink, cx));

    // 槽 B：撤销 / 通知。两条都没有时空闲回落队列摘要 —— 那份摘要不是通知，
    // 没有退场，也不该被 `Presence` 留成一条正在消失的旧消息。
    let idle = shown.is_none();
    let text = match &shown {
        Some(message) => message.text.clone(),
        None if app.tasks().is_empty() => String::new(),
        None => app.queue_summary(),
    };

    let message_slot: AnyElement = match &shown {
        Some(message) => {
            let row = status_message_row(message, exiting, lang, &ink, cx)
                .id("status-message")
                .test_support()
                .min_w_0()
                .role(Role::Status)
                .aria_label(message.text.clone())
                .accessibility_id("status-bar");
            if exiting {
                // 退场不能交给 `with_animation`：它按元素 ID 记起始时刻，而消息
                // 清掉时这一段已经换了身份。透明度按 `Presence` 的时间采样给。
                row.opacity(opacity).into_any_element()
            } else {
                let (anim_id, duration) = status_anim_spec(undo.is_some(), app.notice.as_ref());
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

    // 消息宽度封顶：不让一条长错误把左边的未保存胶囊挤出可见区（右区本身
    // 是内容宽度、由状态栏统一裁剪）。
    let message_slot = if idle && dirty_slot.is_some() {
        // 两个槽都空着也是空；此刻只画胶囊，摘要先让位，避免一行两处挤在一起。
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
            .children(dirty_slot)
            .child(message_slot),
    )
}

/// 未保存胶囊：常驻在底栏右侧，通知与撤销都盖不掉它。
fn dirty_pill(
    hint: String,
    lang: oneasr_core::i18n::UiLang,
    ink: &Ink,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let label = L::DIRTY_GO_SAVE.get(lang);
    div()
        .id("status-dirty")
        .test_support()
        .flex_shrink_0()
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
            btn::ghost("status-dirty-go")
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

/// 状态栏右侧这一条消息的快照。值被清掉之后已经没有东西可画了，
/// 退场时只能拿上一帧的这份重画。
#[derive(Clone)]
struct StatusMessage {
    text: String,
    tone: Hsla,
    icon: Option<IconName>,
    /// 撤销条：带一个「撤销」按钮。
    undo: bool,
}

/// 画一条状态消息。退场中的那条只画文字与图标，不再画按钮：
/// 点下去已经没有对应动作了。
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

pub(crate) fn engines(
    app: &OneAsrApp,
    ink: &Ink,
    compact: bool,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let (asr, align) = app.engine_status();
    let (asr_resident, align_resident) = app.resident();
    // 自带时间轴的路线里出时间轴的是 ASR 自己，驻留状态也跟着它读：
    // 否则 Fluid 明明在显存里，底栏却报「ForcedAligner Ultra 就绪」。
    let align_resident = if app.settings().uses_native_timestamps() {
        asr_resident
    } else {
        align_resident
    };
    let settings = app.settings();
    let asr_current = settings.selected_asr_id();
    let align_current = settings.selected_aligner_id();

    let align_menu = align_menu_entries(app, align_current);
    let asr_menu = asr_menu_entries(app, asr_current);

    div()
        .flex()
        .items_center()
        .gap(px(if compact { space::S2 } else { space::S3 }))
        .child(engine_chip(
            "asr",
            t(L::ENGINE_ASR),
            &asr,
            asr_resident,
            asr_current,
            asr_menu,
            compact,
            app,
            ink,
            cx,
        ))
        .child(engine_chip(
            "align",
            t(L::ENGINE_ALIGN),
            &align,
            align_resident,
            align_current,
            align_menu,
            compact,
            app,
            ink,
            cx,
        ))
}

/// 每个菜单项：要选的模型、勾选态、显示名。
#[derive(Clone)]
struct EngineMenuEntry {
    id: ModelId,
    checked: bool,
    label: String,
}

// 快捷切换只列已就绪的模型：未下载的选项切过去也开不了工，
// 只会把「模型缺失」从一处挪到另一处；下载归模型页。
fn asr_menu_entries(app: &OneAsrApp, current: ModelId) -> Vec<EngineMenuEntry> {
    let lang = oneasr_core::i18n::ui_lang();
    ModelId::ASR_CHOICES
        .iter()
        // 量化是同一尺寸的开关：当前是 int8 就在菜单里保留 int8，
        // 否则切过去会悄悄把那档变回 fp16，用户得再去模型页改一次。
        .map(|base| {
            let keep_quant = current.is_quantized() && current.asr_base() == *base;
            base.with_quant(keep_quant)
        })
        .filter(|id| app.model_ready(*id))
        .map(|id| EngineMenuEntry {
            id,
            checked: id == current,
            label: id.label(lang).to_owned(),
        })
        .collect()
}

fn align_menu_entries(app: &OneAsrApp, current: ModelId) -> Vec<EngineMenuEntry> {
    let lang = oneasr_core::i18n::ui_lang();
    ModelId::ALIGNER_CHOICES
        .iter()
        .filter(|id| app.model_ready(**id))
        .map(|id| EngineMenuEntry {
            id: *id,
            checked: *id == current,
            label: id.label(lang).to_owned(),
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
    cx: &mut Context<OneAsrApp>,
) -> impl IntoElement {
    // 正常就绪不写文字：底栏本来就窄，一个绿点已经说完了；
    // 只有驻留、不参与、未就绪这三种「需要注意」的状态才占字位。
    let (dot, tail) = if let Some(skipped) = status.skipped.as_deref() {
        (ink.faint, Some((skipped.to_owned(), ink.faint)))
    } else if resident && status.ready {
        (
            ink.accent,
            Some((t(L::ENGINE_RESIDENT).to_owned(), ink.accent)),
        )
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
    let hint = {
        let base = crate::i18n::engine_switch_hint(app.ui_lang(), &status.label);
        if compact {
            format!("{kind} · {base}")
        } else {
            base
        }
    };

    // 切换后给一个短促的淡入：动画 key 里带模型 ID，只有真正换了模型才重播；
    // 连续点两次同一条时键不变，不会闪烁。
    let pulse_id =
        ElementId::Name(format!("engine-pulse-{}-{}", role_key, current.as_str()).into());
    let trigger_ink = *ink;

    let trigger = btn::ghost(trigger_id)
        .xsmall()
        .compact()
        // 底栏芯片原来只有 20 px 高，点起来像在戳一条缝；统一到控制行高度。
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

    Popover::new(ElementId::Name(format!("engine-popover-{role_key}").into()))
        .anchor(Anchor::TopLeft)
        .offset(px(space::S2))
        .open(is_open)
        .on_open_change(
            cx.listener(move |this, open: &bool, _, cx| this.set_engine_menu(role_key, *open, cx)),
        )
        .trigger(trigger)
        .content(move |_, _, _| {
            div()
                .w(px(196.0))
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
                .children(panel_entries.iter().enumerate().map(|(ix, entry)| {
                    let handler = panel_handlers[ix].clone();
                    engine_row(role_key, entry, handler, &panel_ink)
                }))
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
        .bg(if checked {
            ink.accent_soft
        } else {
            gpui_kit::transparent_black()
        })
        .hover(|style| style.bg(ink.accent_soft))
        .text_size(px(fs::META))
        .font_weight(FontWeight(if checked { 600.0 } else { 400.0 }))
        .text_color(if checked { ink.accent_fg } else { ink.fg })
        .on_click(move |e, w, cx| (*handler)(e, w, cx))
        .child(entry.label.clone())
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
    use super::{nav_anim_spec, nav_pill_rect, status_anim_spec};
    use crate::app::Notice;

    #[test]
    fn only_the_active_nav_item_carries_an_animation() {
        assert_eq!(
            nav_anim_spec(false, "stats"),
            None,
            "未选中项不能挂动画：gpui 会从挂载时开始播，启动时整列导航从 accent_soft 淡回底色"
        );

        let active = nav_anim_spec(true, "stats").expect("选中项必须播动画");
        // 未选中项用的就是元素自己的 ID（`nav-{id}`）且不挂动画；选中项的动画 ID
        // 不能与任何一项的这个 ID 相同 —— 撞了就会被当成同一个元素，不再重播。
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
        // 每项是 (y, height)：药丸只吃测到的行几何，不改行布局。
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

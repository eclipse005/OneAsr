use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::motion::spring;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::status_bar::StatusBar;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable, Size as CompSize, TitleBar};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use oneasr_core::ModelId;

use crate::design::tokens::{fs, layout, radius, size, space};
use crate::design::{Ink, ink, motion};
use crate::i18n::{self, L, t};
use crate::ui::btn;
use oneasr_core::i18n::{UiLang, ui_lang};

type EngineMenuHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

fn screen_icon(screen: Screen) -> IconName {
    match screen {
        Screen::Queue => IconName::ListChecks,
        Screen::Transcript => IconName::FileText,
        Screen::SubtitleEdit => IconName::Captions,
        Screen::Hotwords => IconName::Languages,
        Screen::Stats => IconName::ChartColumn,
        Screen::History => IconName::FolderClock,
        Screen::Models => IconName::Boxes,
        Screen::Settings => IconName::Settings,
    }
}
use crate::app::task::TaskPageKind;
use crate::app::{Notice, NoticeAction, NoticeKind, OneAsrApp, UndoKind};
use crate::ui::Screen;

pub const APP_VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));

/// 左栏当前的实际收起态：手动覆盖优先，没点过切换按钮时跟随窄窗。
fn sidebar_collapsed_now(app: &OneAsrApp, window: &Window) -> bool {
    let window_compact = matches!(
        layout::Width::from_px(f32::from(window.viewport_size().width)),
        layout::Width::Compact
    );
    app.sidebar_collapsed.unwrap_or(window_compact)
}

pub fn titlebar(
    app: &OneAsrApp,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> impl IntoElement {
    let ink = ink(cx);
    // hover 淡入与按压回弹都走官方 spring 采样：打断时从当前值续算，
    // 静止不请求帧，reduce-motion 由 spring 内部接管（直接落到目标）。
    let hover_t = spring(
        "titlebar-logo-hover",
        if app.titlebar_logo_hovered {
            1.0_f32
        } else {
            0.0
        },
        motion::spring_control(cx),
        window,
        cx,
    )
    .clamp(0.0, 1.0);
    let press_t = spring(
        "titlebar-logo-press",
        if app.titlebar_logo_pressed {
            1.0_f32
        } else {
            0.0
        },
        motion::spring_control(cx),
        window,
        cx,
    );
    let logo = titlebar_logo(&ink, &app.titlebar_logo_focus, hover_t, press_t, cx);
    TitleBar::new().child(product_mark(&ink, logo))
}

/// OneAsr 图形本体：静态标题栏与 Logo 开关共用同一份几何。
/// scale 只缩放整体尺寸（按压回弹用）；本版本 GPUI 无 element scale API，
/// 按像素重算一次是最稳的做法。
fn logo_glyph(ink: &Ink, scale: f32) -> Div {
    const H0: f32 = 18.0;
    let h = H0 * scale;
    let k = h / 164.0;
    let w = 174.0 * k;
    let part = |x0: f32, y0: f32, x1: f32, y1: f32, r: f32| {
        div()
            .absolute()
            .left(px((x0 - 38.0) * k))
            .top(px((y0 - 40.0) * k))
            .w(px((x1 - x0) * k))
            .h(px((y1 - y0) * k))
            .rounded(px(r * k))
            .bg(ink.fg)
    };

    div()
        .relative()
        .w(px(w))
        .h(px(h))
        .child(part(82.0, 40.0, 128.0, 204.0, 8.0))
        .child(part(38.0, 40.0, 128.0, 80.0, 14.0))
        .child(part(38.0, 176.0, 212.0, 204.0, 14.0))
}

fn product_mark(ink: &Ink, logo: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .child(logo)
        .child(
            div()
                .text_size(px(fs::BODY))
                .font_weight(FontWeight(600.0))
                .text_color(ink.fg)
                .child("OneAsr"),
        )
        .child(
            div()
                .id("app-version")
                .test_support()
                .pl(px(space::S1))
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(APP_VERSION),
        )
}

const NAV_MAIN: &[Screen] = &[Screen::Queue, Screen::Transcript, Screen::SubtitleEdit];
const NAV_SECONDARY: &[Screen] = &[Screen::Hotwords, Screen::Stats, Screen::History];
const NAV_BOTTOM: &[Screen] = &[Screen::Models, Screen::Settings];

fn nav_screens() -> impl Iterator<Item = Screen> {
    NAV_MAIN
        .iter()
        .chain(NAV_SECONDARY)
        .chain(NAV_BOTTOM)
        .copied()
}

/// 左栏展开宽度。标签清单与 `sidebar` 画的三组导航是同一份，
/// 按传入的语言量最宽一项，不读全局界面语言。
pub(crate) fn expanded_sidebar_width(lang: UiLang) -> f32 {
    let mut labels: Vec<&str> = nav_screens()
        .map(|screen| screen.nav_str().get(lang))
        .collect();
    // 底部收起按钮跟导航共用这一列宽，翻译变长时不能被裁掉。
    labels.push(L::SIDEBAR_COLLAPSE.get(lang));
    size::sidebar_width(&labels)
}

/// 落定后的左栏宽度：手动覆盖优先，否则窄窗收成图标轨。
///
/// 弹簧只负责画出来的过渡。字幕三栏用这个落定值决定要不要卸下列表，
/// 免得动画中途在两栏/三栏之间跳。不在这里再采样 `sidebar-width`，
/// 否则同一次布局会把弹簧推进两次。
pub(crate) fn settled_sidebar_width(viewport_w: f32, collapsed: Option<bool>, lang: UiLang) -> f32 {
    let expanded = expanded_sidebar_width(lang);
    let collapsed = collapsed.unwrap_or(matches!(
        layout::Width::from_px(viewport_w),
        layout::Width::Compact
    ));
    if collapsed {
        size::SIDEBAR_COMPACT
    } else {
        expanded
    }
}

pub fn sidebar(
    app: &OneAsrApp,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> impl IntoElement {
    let ink = ink(cx);
    let window_compact = matches!(
        layout::Width::from_px(f32::from(window.viewport_size().width)),
        layout::Width::Compact
    );
    let collapsed = sidebar_collapsed_now(app, window);
    let expanded_w = expanded_sidebar_width(ui_lang());
    // 手动切换的宽度走 spring 短过渡（进度常量采样，静止时官方实现不请求帧）；
    // 窗宽自动收起/语言切换保持即时换宽，免得拖窗口时整栏追尾。
    // 弹簧目标始终跟当前有效收起态走：窄窗自动收起后手动展开时，弹簧也从当前
    // 收起位置与速度起步，不会默认停在展开位置导致首帧跳变。
    let manual_target = if collapsed { 1.0_f32 } else { 0.0_f32 };
    let manual = spring(
        "sidebar-width",
        manual_target,
        motion::spring_control(cx),
        window,
        cx,
    )
    .clamp(0.0, 1.0);
    let progress = if app.sidebar_collapsed.is_some() {
        manual
    } else if window_compact {
        1.0
    } else {
        0.0
    };
    #[cfg(test)]
    app.last_sidebar_label_opacity
        .set(nav_label_opacity(progress));

    let main_active = NAV_MAIN.iter().position(|s| *s == app.screen);
    let secondary_active = NAV_SECONDARY.iter().position(|s| *s == app.screen);
    let bottom_active = NAV_BOTTOM.iter().position(|s| *s == app.screen);
    let main_col = nav_group("top", NAV_MAIN, main_active, progress, app, window, cx)
        .px(px(space::S2))
        .pt(px(space::S3));
    let secondary_col = nav_group(
        "middle",
        NAV_SECONDARY,
        secondary_active,
        progress,
        app,
        window,
        cx,
    )
    .px(px(space::S2))
    .pt(px(space::S2))
    .mt(px(space::S2))
    .border_t_1()
    .border_color(ink.border);
    // 收起按钮在导航药丸外面：它不是目的地，选中胶囊不能盖到它身上。
    let bottom_col = div()
        .px(px(space::S2))
        .pt(px(space::S3))
        .mt(px(space::S2))
        .border_t_1()
        .border_color(ink.border)
        .child(nav_group(
            "bottom",
            NAV_BOTTOM,
            bottom_active,
            progress,
            app,
            window,
            cx,
        ))
        .child(sidebar_toggle_row(
            collapsed,
            progress,
            &app.sidebar_focus,
            cx,
        ));

    let sidebar_w = expanded_w + (size::SIDEBAR_COMPACT - expanded_w) * progress;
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
        .child(main_col)
        .child(secondary_col)
        .child(div().flex_1())
        .child(bottom_col)
        .child(div().h(px(space::S3)))
}

/// 标题栏最左的品牌标志：点击在浏览器打开官网。
/// 热区固定 28px。悬停只淡入一层底色，按住时图形缩到约 90% 再回弹
/// （hover_t / press_t 由 titlebar 的 spring 采样，reduce-motion 时直接落位）。
/// 几何留在这个固定盒子里，悬停和按压不改布局尺寸。
/// 它坐在 TitleBar 的拖动区里：聚焦元素按下时 GPUI 先 prevent_default，
/// TitleBar 的 on_mouse_down 见状不记 should_move，点击不会被拖动吞掉；
/// 双击再显式 stop_propagation，免得被标题栏当成双击最大化。
fn titlebar_logo(
    ink: &Ink,
    focus: &FocusHandle,
    hover_t: f32,
    press_t: f32,
    cx: &mut Context<OneAsrApp>,
) -> impl IntoElement {
    let label = t(L::OPEN_HOMEPAGE);
    let tooltip_label = label;
    let scale = (1.0 - 0.1 * press_t).clamp(0.88, 1.02);
    use gpui_kit::base::InteractiveElementExt as _;
    div()
        .id("titlebar-logo")
        .on_double_click(|_, _, cx| cx.stop_propagation())
        .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
            let changed =
                this.titlebar_logo_hovered != *hovered || (!*hovered && this.titlebar_logo_pressed);
            if changed {
                this.titlebar_logo_hovered = *hovered;
                if !*hovered {
                    this.titlebar_logo_pressed = false;
                }
                cx.notify();
            }
        }))
        .test_support()
        .track_focus(focus)
        .size(px(28.0))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(radius::CONTROL))
        .cursor(CursorStyle::PointingHand)
        .bg(ink.hover.alpha(hover_t))
        .role(Role::Link)
        .aria_label(label)
        .accessibility_id("titlebar-logo")
        .tab_index(0)
        .focus_visible(|style| style.bg(ink.accent_soft))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                if !this.titlebar_logo_pressed {
                    this.titlebar_logo_pressed = true;
                    cx.notify();
                }
            }),
        )
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                if this.titlebar_logo_pressed {
                    this.titlebar_logo_pressed = false;
                    cx.notify();
                }
            }),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                if this.titlebar_logo_pressed {
                    this.titlebar_logo_pressed = false;
                    cx.notify();
                }
            }),
        )
        // 键盘激活走 GPUI 原生路径：聚焦元素在 Enter/Space 松开时合成 ClickEvent。
        // 再在 key_down 里打开会叠成两次。故这里只挂 on_click。
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            this.open_release_page(oneasr_core::update::HOMEPAGE, cx);
        }))
        .child(
            div()
                .id("titlebar-logo-glyph")
                .test_support()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .id("titlebar-logo-glyph-box")
                        .test_support()
                        .relative()
                        .child(logo_glyph(ink, scale)),
                ),
        )
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(tooltip_label).build(window, cx)
        })
}

/// 侧栏底部的收起/展开。跟导航行同一套高度、焦点环和内边距，
/// 但画在导航药丸的容器外面，选中胶囊不会盖上来。
/// 只挂 on_click：聚焦的可点击元素在 Enter/Space 松开时会再合成一次点击，
/// 同时挂 on_key_down 会切换两次、看起来像没反应。
/// 侧栏文字不透明度：展开的后半程（弹簧 progress 0.5→0）从 0 渐变到 1，
/// 收起沿同一条曲线反向走 1→0。只取决于弹簧当前位置，快速反向无跳变。
pub(crate) fn nav_label_opacity(progress: f32) -> f32 {
    ((0.5 - progress.clamp(0.0, 1.0)) * 2.0).clamp(0.0, 1.0)
}

fn sidebar_toggle_row(
    collapsed: bool,
    progress: f32,
    focus: &FocusHandle,
    cx: &mut Context<OneAsrApp>,
) -> impl IntoElement {
    let ink = ink(cx);
    let label = if collapsed {
        t(L::SIDEBAR_EXPAND)
    } else {
        t(L::SIDEBAR_COLLAPSE)
    };
    let fully_collapsed = progress >= 1.0;
    let label_opacity = nav_label_opacity(progress);
    let label_text = if progress < 0.5 {
        t(L::SIDEBAR_COLLAPSE)
    } else {
        t(L::SIDEBAR_EXPAND)
    };
    let icon = if collapsed {
        IconName::PanelLeftOpen
    } else {
        IconName::PanelLeftClose
    };
    let tooltip_label = label;
    div()
        .id("sidebar-toggle")
        .test_support()
        .track_focus(focus)
        .h(px(size::NAV_ROW))
        .mt(px(space::S2))
        .mb(px(2.0))
        .flex()
        .items_center()
        .overflow_hidden()
        .when(fully_collapsed, |this| this.justify_center())
        .when(!fully_collapsed, |this| {
            this.px(px(space::S2)).gap(px(space::S2))
        })
        .rounded(px(radius::CONTROL))
        .text_size(px(fs::BODY))
        .text_color(ink.muted)
        .role(Role::Button)
        .aria_label(label)
        .accessibility_id("sidebar-toggle")
        .tab_index(0)
        .border(px(NAV_ROW_BORDER))
        .border_color(gpui_kit::transparent_black())
        .focus_visible(|style| style.bg(ink.accent_soft).border_color(ink.accent))
        .hover(|style| style.bg(ink.hover))
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.toggle_sidebar(collapsed, cx);
        }))
        .child(
            div()
                .id("sidebar-toggle-icon")
                .test_support()
                .relative()
                .size(px(size::NAV_ICON))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Icon::new(icon)
                        .with_size(CompSize::Size(px(size::NAV_ICON)))
                        .text_color(ink.muted),
                ),
        )
        .when(!fully_collapsed, |this| {
            this.child(
                div()
                    .id("sidebar-toggle-label")
                    .test_support()
                    .flex_shrink_0()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .opacity(label_opacity)
                    .child(label_text),
            )
        })
        .when(fully_collapsed, |this| {
            this.tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(tooltip_label).build(window, cx)
            })
        })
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
    collapse_progress: f32,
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
                .opacity(motion::enter_progress(
                    ("nav-on", anim_id),
                    cx.theme().motion_tokens().duration_fast,
                    window,
                    cx,
                ))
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
        rows_col = rows_col.child(nav_item(app, *screen, collapse_progress, window, cx));
    }

    div()
        .flex()
        .flex_col()
        .child(div().relative().w_full().children(pill).child(rows_col))
}

fn nav_item(
    app: &OneAsrApp,
    screen: Screen,
    collapse_progress: f32,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> impl IntoElement {
    let fully_collapsed = collapse_progress >= 1.0;
    let label_opacity = nav_label_opacity(collapse_progress);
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
    // 只挂 on_click：聚焦的可点击元素在 Enter/Space 松开时会再合成一次点击，
    // 同时挂 on_key_down 会切两次页。
    let focus = crate::ui::keyed_tab_focus(
        window,
        cx,
        ElementId::Name(format!("nav-focus-{}", screen.nav_id()).into()),
    );

    let item = div()
        .id(ElementId::Name(format!("nav-{}", screen.nav_id()).into()))
        .test_support()
        .track_focus(&focus)
        .relative()
        .h(px(size::NAV_ROW))
        .mb(px(2.0))
        .flex()
        .items_center()
        .overflow_hidden()
        .when(fully_collapsed, |this| this.justify_center())
        .when(!fully_collapsed, |this| {
            this.px(px(space::S2)).gap(px(space::S2))
        })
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
        .focus_visible(|style| style.bg(ink.accent_soft).border_color(ink.accent));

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
        // 完全收起后才卸载不可见文字；弹簧行进途中始终留在裁切盒内连续渐变。
        .when(!fully_collapsed, |this| {
            this.child(
                div()
                    .id(ElementId::Name(
                        format!("nav-{}-label", screen.nav_id()).into(),
                    ))
                    .test_support()
                    .flex_shrink_0()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .opacity(label_opacity)
                    .child(screen.nav_label()),
            )
        })
        .when(fully_collapsed, |this| {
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

// 所有页面共用同一高度，切换到短标签、字幕选区或临时通知时不挤动主画布。
fn fixed_status_bar() -> StatusBar {
    StatusBar::new()
        .flex_none()
        .h(px(size::CONTROL_ROW + 2.0 * space::S1 + 1.0))
        .py_0()
}

pub fn status_bar(window: &mut Window, app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    if app.screen == Screen::SubtitleEdit && app.subtitle_state().is_some() {
        return subtitle_status_bar(window, app, cx);
    }
    let ink = ink(cx);
    let width_kind = layout::Width::from_px(f32::from(window.viewport_size().width));
    let compact = matches!(width_kind, layout::Width::Compact);
    let detail_shows_progress = crate::ui::queue::detail_shows_main_progress(app, width_kind);
    let mut bar = fixed_status_bar().left(engines(app, &ink, compact, window, cx));

    let last_message =
        window.use_keyed_state(ElementId::Name("status-presence".into()), cx, |_, _| {
            StatusLastMessage {
                last: Rc::new(RefCell::new(None)),
            }
        });

    let running = app.batch_progress();
    let job_key = app.progress_job_key();
    let running_progress: Option<AnyElement> = running.map(|(current, total)| {
        let lang = app.ui_lang();
        let running_text = crate::i18n::status_running(current, total);
        // 底栏展示当前阶段 + 全局批次信息；阶段比例不可测时进度条同样走原生 loading。
        let stage_label = app
            .progress()
            .unwrap_or_else(|| t(L::TASK_RUNNING).to_owned());
        let base_text = format!("{running_text} · {stage_label}");
        let decision = app.remaining_display(lang);
        let eta_el = crate::ui::motion::rolling::remaining_rolling(
            "status-remaining",
            &decision,
            window,
            cx,
        );
        let full_text = decision
            .text
            .as_ref()
            .map(|eta| format!("{base_text} · {eta}"))
            .unwrap_or_else(|| base_text.clone());
        let text: AnyElement = match eta_el {
            Some(el) => div()
                .flex()
                .items_center()
                .whitespace_nowrap()
                .child(format!("{base_text} · "))
                .child(el)
                .into_any_element(),
            None => div()
                .whitespace_nowrap()
                .child(base_text.clone())
                .into_any_element(),
        };
        // 底栏条是全局批次口径：阶段可测且有累计比例时给确定批次比例，否则 loading。
        let fraction = app
            .main_progress_fraction()
            .and_then(|_| app.progress_fraction())
            .map(|part| {
                let completed = current.saturating_sub(1);
                let safe_total = total.max(1) as f32;
                ((completed as f32 + part) / safe_total).clamp(0.0, 1.0)
            });
        let bar_w = if detail_shows_progress { 64.0 } else { 96.0 };
        let mut progress = Progress::new("status-run-progress")
            .w(px(bar_w))
            .accessibility_label(base_text.clone());
        // 详情已展示该任务主进度时降低底栏重复进度条的视觉权重（不移除运行信息）。
        progress = progress.opacity(if detail_shows_progress { 0.45 } else { 1.0 });
        progress = match fraction {
            Some(value) => progress.value(crate::design::motion::fraction_percent(value)),
            None => progress.loading(true),
        };
        let bar_scope = format!("status-run-progress-scope-{job_key}");
        div()
            .id("status-run")
            .test_support()
            .flex()
            .items_center()
            .gap(px(space::S2))
            .min_w_0()
            .overflow_hidden()
            .role(Role::Status)
            .aria_label(full_text)
            .child(
                div()
                    .id(ElementId::Name(bar_scope.into()))
                    .flex_shrink_0()
                    .child(progress),
            )
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .text_size(px(fs::META))
                    .text_color(ink.accent_fg)
                    .font_features(crate::design::tabular())
                    .child(text),
            )
            .into_any_element()
    });
    let burn_entry = burn_progress_entry(app, window, cx);
    let has_burn = burn_entry.is_some();

    let undo = app.undo_live();

    let lang = app.ui_lang();
    // 批量运行时把宽度让给进度与可操作的撤销/通知；普通脏提示仍在空闲时显示。
    let dirty = if running.is_some() {
        None
    } else {
        app.dirty_hint_text(lang)
    };

    // 提示位只放一条：撤销 > 通知 > 未保存。
    // 「被未保存挡住」的通知与底栏的未保存提示说的是同一件事，所以它们共用同一个
    // 位置、同一个外观、同一个跳转入口——不再并排出现两遍。
    // 别的通知（下载进度、模型缺失……）说的是另一件事，照旧与未保存提示并存。
    let message = if let Some(state) = undo {
        Some(StatusMessage {
            tone: ink.warn,
            icon: None,
            undo: true,
            go_unsaved: false,
            open_folder: None,
            anim: "status-undo".to_owned(),
            detail: None,
            text: match state.kind {
                UndoKind::Clear => crate::i18n::cleared_undo_in(lang, state.removed),
                UndoKind::Remove => crate::i18n::rows_removed_undo_in(lang, state.removed),
                UndoKind::Script => L::SCRIPT_REMOVED_UNDO.get(lang).to_owned(),
            },
        })
    } else {
        app.notice.as_ref().map(|notice| StatusMessage {
            text: script_polish_notice_text(notice.message(lang), notice.kind, app.screen, lang),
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
            open_folder: notice.open_folder_path(),
            anim: notice_anim_id(notice),
            detail: notice.detail.as_deref().map(str::to_owned),
        })
    };

    // 官方 Presence：逻辑开合决定采样目标，退场期间保持挂载播完。
    let tokens = cx.theme().motion_tokens();
    let enter_dur = if undo.is_some() {
        tokens.duration_normal
    } else {
        tokens.duration_fast
    };
    let sample =
        motion::presence_sample("status-presence", message.is_some(), enter_dur, window, cx);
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
    // 同一通道更新文案时保留序列；换消息时只取两条曲线的较小值。
    let opacity = if let Some(current) = &message {
        let seq =
            gpui_kit::base::motion::Sequence::new(("status-msg-in", current.anim.clone()), 0.0_f32)
                .with_step(1.0, motion::enter_transition(enter_dur, cx))
                .sample(window, cx);
        sample.progress.min(*seq.value())
    } else {
        sample.progress
    };

    // 底栏摘要只讲当前页上下文：队列页算自动页、文稿页算文稿页、历史页算过滤后历史；
    // 其他页不摆无关的任务待处理数（全局批次进度条与阶段提示在上方照常挂载）。
    let text = match &shown {
        Some(message) => message.text.clone(),
        None => match app.screen {
            Screen::Queue => app.queue_summary(TaskPageKind::Auto),
            Screen::Transcript => app.queue_summary(TaskPageKind::Script),
            Screen::History => {
                let (visible, selected) = app
                    .history_view()
                    .read(cx)
                    .state()
                    .visible_and_selected_counts();
                crate::i18n::history_filter_summary_in(lang, visible, selected)
            }
            _ => String::new(),
        },
    };

    // 未保存提示：被未保存挡住的那条通知自己就长成这颗胶囊，此时不再另摆一条。
    let unsaved_slot: Option<AnyElement> = dirty
        .filter(|_| !shown.as_ref().is_some_and(|m| m.go_unsaved))
        .map(|hint| unsaved_pill(hint, lang, &ink, false, true, cx));

    let message_slot: AnyElement = match &shown {
        Some(message) => {
            let row = if message.go_unsaved {
                div().child(unsaved_pill(
                    message.text.clone(),
                    lang,
                    &ink,
                    exiting,
                    true,
                    cx,
                ))
            } else {
                status_message_row(message, exiting, lang, &ink, cx)
            };
            row.id("status-message")
                .test_support()
                .min_w_0()
                .role(Role::Status)
                .aria_label(message.text.clone())
                .accessibility_id("status-bar")
                .opacity(opacity)
                .into_any_element()
        }
        None if !text.is_empty() => div()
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
        None => div().into_any_element(),
    };

    // 只有未保存提示、没有别的消息时，右侧就放那颗胶囊，别再挤一句队列汇总。
    let running_only = running.is_some() && shown.is_none() && unsaved_slot.is_none();
    let message_slot = if (shown.is_none() && unsaved_slot.is_some()) || running_only {
        div().into_any_element()
    } else {
        // 右侧槽不能把左侧引擎芯片饿死：宽度跟着窗口收，最小宽度下
        // （WINDOW_MIN_W = 880）仍给芯片留出可读的一段。
        let viewport_w = f32::from(window.viewport_size().width);
        let max_w = if (running.is_some() || has_burn) && compact {
            (viewport_w * 0.24).clamp(160.0, 240.0)
        } else {
            (viewport_w * 0.32).clamp(160.0, 360.0)
        };
        div()
            .max_w(px(max_w))
            .min_w_0()
            .flex()
            .items_center()
            .justify_end()
            .child(message_slot)
            .into_any_element()
    };

    if let Some(progress) = running_progress {
        bar = bar.child(progress);
    }
    if let Some(entry) = burn_entry {
        bar = bar.child(entry);
    }
    if !running_only {
        bar = bar.right(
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
        );
    }
    bar.into_any_element()
}

/// 字幕编辑页底栏：换成字幕相关信息（选区计数、时间范围、总量、提示/未保存），
/// 不再显示队列汇总与引擎芯片。
fn subtitle_status_bar(
    window: &mut Window,
    app: &OneAsrApp,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let lang = app.ui_lang();
    let Some(state) = app.subtitle_state() else {
        return div().into_any_element();
    };
    let total = state.doc.len();
    let selected = state.selection_count();
    let selection_text = crate::i18n::se_status_selection(selected, total, lang);
    let range_text = state
        .selection_time_bounds()
        .map(|(start, end)| crate::i18n::se_status_range(start, end, lang));
    let summary = crate::i18n::se_cue_summary(total, state.total_units(), state.is_char_based());
    let left = div()
        .id("se-status-info")
        .test_support()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .min_w_0()
        .overflow_hidden()
        .child(
            div()
                .id("se-status-selection")
                .test_support()
                .aria_label(selection_text.clone())
                .flex_shrink_0()
                .whitespace_nowrap()
                .text_size(px(fs::META))
                .text_color(ink.fg)
                .font_features(crate::design::tabular())
                .child(selection_text),
        )
        .when_some(range_text, |row, text| {
            row.child(
                div()
                    .id("se-status-range")
                    .test_support()
                    .aria_label(text.clone())
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(fs::META))
                    .text_color(ink.muted)
                    .font_features(crate::design::tabular())
                    .child(text),
            )
        })
        .child(
            div()
                .id("se-status-summary")
                .test_support()
                .aria_label(summary.clone())
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .font_features(crate::design::tabular())
                .child(summary),
        );

    let message = app.notice.as_ref().map(|notice| {
        let tone = match notice.kind {
            NoticeKind::Ok => ink.success,
            NoticeKind::Warn => ink.warn,
            NoticeKind::Error => ink.danger,
            NoticeKind::Info => ink.muted,
        };
        let open_folder = notice.open_folder_path();
        let base = div()
            .id("status-message")
            .test_support()
            .role(Role::Status)
            .aria_label(notice.message(lang))
            .accessibility_id("status-bar")
            .min_w_0()
            .max_w(px(360.))
            .text_size(px(fs::META))
            .text_color(tone);
        match open_folder {
            Some(path) => base
                .flex()
                .items_center()
                .gap(px(space::S2))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(notice.message(lang)),
                )
                .child(open_folder_button(path, lang, cx))
                .into_any_element(),
            None => base
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(notice.message(lang))
                .into_any_element(),
        }
    });
    let dirty = app.subtitle_dirty();
    let dirty_only_here = app.only_current_subtitle_dirty();
    let right = div()
        .id("status-right")
        .test_support()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(space::S3))
        .min_w_0()
        .when(dirty, |row| {
            row.child(unsaved_pill(
                crate::i18n::se_dirty_status_in(lang, &state.title),
                lang,
                &ink,
                false,
                !dirty_only_here,
                cx,
            ))
        })
        .when_some(message, |row, msg| row.child(msg));
    let mut bar = fixed_status_bar().left(left);
    if let Some(entry) = burn_progress_entry(app, window, cx) {
        bar = bar.child(entry);
    }
    bar.right(right).into_any_element()
}

/// 普通底栏与字幕编辑底栏共用的全局压制进度入口：显示压制百分比/ETA，
/// 点击回到字幕编辑页、展开样式检查器并滚到压制进度区。
fn burn_progress_entry(
    app: &OneAsrApp,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Option<AnyElement> {
    let run = app.style_state().burn.as_ref()?;
    let ink = ink(cx);
    let lang = app.ui_lang();
    let label = i18n::burn_progress_text_in(run.phase, run.progress, lang);
    let decision = run.eta_view(lang);
    let eta_el = crate::ui::motion::rolling::remaining_rolling(
        "status-burn-remaining",
        &decision,
        window,
        cx,
    );
    let full_label = decision
        .text
        .as_ref()
        .map(|eta| format!("{label} · {eta}"))
        .unwrap_or_else(|| label.clone());
    let focus = crate::ui::keyed_tab_focus(
        window,
        cx,
        ElementId::Name("status-burn-progress-focus".into()),
    );
    Some(
        div()
            .id("status-burn-progress")
            .test_support()
            .track_focus(&focus)
            .tab_index(0)
            .role(Role::Button)
            .aria_label(full_label)
            .h(px(size::CONTROL_ROW))
            .px(px(space::S2))
            .flex_shrink_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(space::S1))
            .rounded(px(radius::CONTROL))
            .bg(ink.accent_soft)
            .text_color(ink.accent_fg)
            .text_size(px(fs::META))
            .font_features(crate::design::tabular())
            // 内部命令入口用默认箭头光标，键盘 Tab 可聚焦、Enter/Space 触发。
            .focus_visible(|s| s.bg(ink.hover))
            .hover(|s| s.bg(ink.hover))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.jump_to_burn_progress(window, cx);
            }))
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(label),
            )
            .children(eta_el.map(|el| div().flex_shrink_0().child(el)))
            .into_any_element(),
    )
}

fn open_folder_button(
    path: std::path::PathBuf,
    lang: UiLang,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let label = L::TASK_OPEN_DIR.get(lang);
    btn::ghost("status-notice-open-folder")
        .xsmall()
        .flex_shrink_0()
        .icon(IconName::Folder)
        .label(label)
        .accessibility_label(label)
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.open_task_folder(&path, cx);
        }))
        .into_any_element()
}

/// 未保存提示：它自己就是入口——点「去处理」跳到该保存的地方。
/// 底栏的未保存状态与「被未保存挡住」的通知共用这一颗胶囊，不再并排出现两遍。
fn unsaved_pill(
    hint: String,
    lang: oneasr_core::i18n::UiLang,
    ink: &Ink,
    exiting: bool,
    show_action: bool,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let label = L::DIRTY_GO_SAVE.get(lang);
    div()
        .id("status-unsaved")
        .test_support()
        .min_w_0()
        .max_w(px(340.0))
        .flex()
        .items_center()
        .gap(px(space::S1))
        .pl(px(space::S2))
        .rounded(px(radius::PILL))
        .bg(ink.warn_soft)
        .aria_label(if show_action && !exiting {
            format!("{hint} · {label}")
        } else {
            hint.clone()
        })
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
        .when(show_action && !exiting, |el| {
            el.child(
                btn::ghost("status-unsaved-go")
                    .xsmall()
                    .label(label)
                    .accessibility_label(label)
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.go_dirty_target(window, cx)
                    })),
            )
        })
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
    open_folder: Option<std::path::PathBuf>,
    /// 动画身份：同一条提示换一个身份才重新播入场动画。
    anim: String,
    /// 附带的错误/原因详情：状态栏放不下，挂到 tooltip 与可达名称里。
    detail: Option<String>,
}

/// 官方 Presence 只管进度不存内容：退场期间要继续渲染的最后一帧消息存这里。
struct StatusLastMessage {
    last: Rc<RefCell<Option<StatusMessage>>>,
}

/// 文稿页「整理文稿」的结果通知在文稿页显示为「已整理文稿」，与历史页「字幕美化」的 `POLISHED` 标签及按钮上的「整理文稿…」区分开；
/// 只拦截文稿页 Ok 级且原文恰为 `POLISHED` 的通知，其它通知原样显示。
fn script_polish_notice_text(
    message: String,
    kind: crate::app::NoticeKind,
    screen: Screen,
    lang: oneasr_core::i18n::UiLang,
) -> String {
    if screen == Screen::Transcript
        && kind == crate::app::NoticeKind::Ok
        && message == L::POLISHED.get(lang)
    {
        L::POLISHED_SCRIPT.get(lang).to_owned()
    } else {
        message
    }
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
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.undo_queue_last(cx))),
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
    let mut text = div()
        .id("status-message-text")
        .test_support()
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .text_color(message.tone)
        .font_features(crate::design::tabular())
        .child(message.text.clone());
    if let Some(detail) = message.detail.clone() {
        let tip = detail.clone();
        text = text.aria_description(detail).tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
        });
    }
    row = row.child(text);
    if !exiting && let Some(path) = message.open_folder.clone() {
        row = row.child(open_folder_button(path, lang, cx));
    }
    row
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
    // 文稿匹配固定用 CTC，与转录页的模型组合无关。
    if app.screen == Screen::Transcript {
        let state = engine_row_state(app, oneasr_core::plan::TRANSCRIPT_ALIGNER);
        let (status, color) = engine_state_display(state, ink);
        let missing = matches!(state, EngineRowState::Absent);
        let color = if missing { ink.warn } else { color };
        let role = t(L::MODELS_NATIVE_TS);
        let label = format!("{role} CTC · {status}");
        let hint = if missing {
            L::MATCH_CTC_MISSING
        } else {
            L::MATCH_CTC_OPEN
        };
        return div().min_w_0().overflow_hidden().child(
            btn::ghost("script-ctc-status")
                .xsmall()
                .compact()
                .h(px(size::CONTROL_ROW))
                .min_w_0()
                .rounded(px(radius::CONTROL))
                .accessibility_label(label)
                .tooltip(t(hint))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .min_w_0()
                        .gap(px(6.0))
                        .child(div().flex_shrink_0().size(px(6.0)).rounded_full().bg(color))
                        .child(chip_label(role, ink.faint, 400.0))
                        .child(chip_label("CTC", ink.fg, 500.0))
                        .child(chip_label(format!("· {status}"), color, 400.0)),
                )
                .on_click(cx.listener(|app, _, window, cx| {
                    app.go_screen(Screen::Models, window, cx);
                    app.models_scroll.scroll_to_bottom();
                })),
        );
    }
    // 状态栏左槽自己 overflow hidden，内容宽的芯片会被裁成半个字。
    // min_w_0 让芯片跟着槽变窄，文字在槽内用省略号收尾。
    div()
        .min_w_0()
        .w_full()
        .flex_shrink_1()
        .overflow_hidden()
        .flex()
        .items_center()
        .gap(px(if compact { space::S2 } else { space::S3 }))
        .child(engine_chip(app, ink, compact, window, cx))
}

/// 状态栏模型浮层的一行模型状态：就绪 / 不完整 / 未下载 / 下载中。
/// 判定与模型页卡片同源（`model_dir_status` + 下载百分比），浮层只读不下载。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum EngineRowState {
    Ready,
    Incomplete,
    Absent,
    Downloading(u32),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct EngineAsrRow {
    /// 注册表里的基础卡（`asr_choices` 顺序，永不按就绪重排）。
    pub(crate) base: ModelId,
    /// 这张卡当前生效的规格 id（预览规格感知，与模型卡同源）。
    pub(crate) effective: ModelId,
    pub(crate) checked: bool,
    pub(crate) state: EngineRowState,
    /// 这张卡记着的时间轴来源（子标签显示用）。
    pub(crate) timing: oneasr_core::settings::AsrTiming,
    /// 时间轴子标签要不要 warn 色：它要的对齐器还没就绪。
    pub(crate) timing_warn: bool,
}

/// 浮层模型行（纯函数）：全列 choices、未下载也在列——浮层是全局
/// 切换器不是“可用清单”，过滤掉未下载等于假装模型不存在。
pub(crate) fn build_engine_asr_rows(
    current: ModelId,
    choices: &[ModelId],
    effective_of: &dyn Fn(ModelId) -> ModelId,
    state_of: &dyn Fn(ModelId) -> EngineRowState,
    timing_of: &dyn Fn(ModelId) -> oneasr_core::settings::AsrTiming,
) -> Vec<EngineAsrRow> {
    use oneasr_core::settings::AsrTiming;
    choices
        .iter()
        .map(|&base| {
            let timing = timing_of(base);
            let effective = effective_of(base);
            let timing_warn = match timing {
                // 内置时间轴用的是转写模型自己：它没就绪，时间轴同样没着落。
                AsrTiming::Builtin => state_of(effective) != EngineRowState::Ready,
                AsrTiming::Aligner(aligner) => state_of(aligner) != EngineRowState::Ready,
            };
            EngineAsrRow {
                base,
                effective,
                checked: base == current.asr_base(),
                state: state_of(effective),
                timing,
                timing_warn,
            }
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct EngineTimingOption {
    pub(crate) timing: oneasr_core::settings::AsrTiming,
    pub(crate) selected: bool,
    pub(crate) state: EngineRowState,
}

/// 当前 ASR 的时间轴选项（纯函数）：选项集与模型页 `timing_segment`
/// 共用 `timing_options_of`，自带时间戳的模型多一档「内置」。
pub(crate) fn build_engine_timing_options(
    base: ModelId,
    current_timing: oneasr_core::settings::AsrTiming,
    asr_effective: ModelId,
    state_of: &dyn Fn(ModelId) -> EngineRowState,
) -> Vec<EngineTimingOption> {
    use oneasr_core::settings::AsrTiming;
    crate::ui::models::timing_options_of(base)
        .into_iter()
        .map(|timing| {
            let state = match timing {
                AsrTiming::Builtin => state_of(asr_effective),
                AsrTiming::Aligner(aligner) => state_of(aligner),
            };
            EngineTimingOption {
                timing,
                selected: timing == current_timing,
                state,
            }
        })
        .collect()
}

/// 某一具体模型在浮层里的状态行读法（与模型卡 `status_display` 同源）。
fn engine_row_state(app: &OneAsrApp, id: ModelId) -> EngineRowState {
    if let Some(pct) = app.download_percent(id.as_str()) {
        return EngineRowState::Downloading(pct);
    }
    engine_row_state_of(oneasr_core::asr::model_dir_status(
        id,
        &app.model_home_dir(id),
    ))
}

fn engine_row_state_of(status: oneasr_core::asr::ModelDirStatus) -> EngineRowState {
    match status {
        oneasr_core::asr::ModelDirStatus::Ready => EngineRowState::Ready,
        oneasr_core::asr::ModelDirStatus::Incomplete => EngineRowState::Incomplete,
        oneasr_core::asr::ModelDirStatus::Absent => EngineRowState::Absent,
    }
}

fn engine_state_display(state: EngineRowState, ink: &Ink) -> (String, Hsla) {
    match state {
        EngineRowState::Ready => (t(L::MODELS_STATE_READY).to_owned(), ink.success),
        EngineRowState::Incomplete => (t(L::MODELS_STATE_INCOMPLETE).to_owned(), ink.warn),
        EngineRowState::Absent => (t(L::MODELS_STATE_ABSENT).to_owned(), ink.muted),
        EngineRowState::Downloading(pct) => (crate::i18n::models_downloading(pct), ink.accent),
    }
}

const ENGINE_ROLE: &str = "asr";

fn engine_asr_chip_state(
    ready: bool,
    reason: Option<&str>,
    held: bool,
    lang: oneasr_core::i18n::UiLang,
    ink: &Ink,
) -> (Hsla, Option<(String, Hsla)>) {
    if ready {
        (if held { ink.accent } else { ink.success }, None)
    } else {
        let short = crate::i18n::engine_reason_in(lang, reason.unwrap_or("")).to_owned();
        (ink.warn, Some((short, ink.warn)))
    }
}

fn engine_timing_chip_state(
    timing: oneasr_core::settings::AsrTiming,
    asr: (bool, Option<&str>),
    align: (bool, Option<&str>, &str),
    lang: oneasr_core::i18n::UiLang,
    ink: &Ink,
) -> (Hsla, String, Hsla) {
    let (asr_ready, asr_reason) = asr;
    let (align_ready, align_skipped, align_label) = align;
    if let Some(skipped) = align_skipped {
        (ink.faint, skipped.to_owned(), ink.faint)
    } else if matches!(timing, oneasr_core::settings::AsrTiming::Builtin) {
        let text = if asr_ready {
            L::MODELS_BADGE_NATIVE_TIMING.get(lang).to_owned()
        } else {
            // 内置时间轴由转写模型自己出轴：转写模型缺失/不完整时，
            // 不能只换个圆点颜色还写着干巴巴的「内置时间轴」，要点名缺什么。
            format!(
                "{} · {}",
                L::MODELS_BADGE_NATIVE_TIMING.get(lang),
                crate::i18n::engine_reason_in(lang, asr_reason.unwrap_or(""))
            )
        };
        (
            if asr_ready { ink.success } else { ink.warn },
            text,
            if asr_ready { ink.fg } else { ink.warn },
        )
    } else {
        (
            if align_ready { ink.success } else { ink.warn },
            align_label.to_owned(),
            if align_ready { ink.fg } else { ink.warn },
        )
    }
}

struct EngineTriggerSpec {
    asr_dot: Hsla,
    asr_tail: Option<(String, Hsla)>,
    asr_label: String,
    timing_dot: Hsla,
    timing_text: String,
    timing_fg: Hsla,
    resident_badge: bool,
    compact: bool,
}

/// 芯片里可以变窄的那一段字。圆点、短角色词、箭头不参与收缩。
fn chip_label(text: impl Into<String>, color: Hsla, weight: f32) -> Div {
    div()
        .min_w_0()
        .flex_shrink_1()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .text_size(px(fs::META))
        .font_weight(FontWeight(weight))
        .text_color(color)
        .child(text.into())
}

fn engine_trigger(
    spec: EngineTriggerSpec,
    trigger_id: ElementId,
    p: f32,
    hint: String,
    ink: &Ink,
) -> impl gpui_kit::component::Selectable + IntoElement + 'static {
    let ink = *ink;
    btn::ghost(trigger_id)
        .xsmall()
        .compact()
        .h(px(size::CONTROL_ROW))
        .min_w_0()
        .w_full()
        .overflow_hidden()
        .rounded(px(radius::CONTROL))
        .accessibility_label(hint.clone())
        .tooltip(hint)
        .child(
            div()
                .min_w_0()
                .w_full()
                .overflow_hidden()
                .flex()
                .items_center()
                .gap(px(6.0))
                .opacity(0.62 + 0.38 * p)
                .child(
                    div()
                        .flex_shrink_0()
                        .size(px(6.0))
                        .rounded_full()
                        .bg(spec.asr_dot),
                )
                .when(!spec.compact, |this| {
                    this.child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(fs::META))
                            .text_color(ink.faint)
                            .child(t(L::ENGINE_ASR)),
                    )
                })
                .child(
                    chip_label(spec.asr_label, ink.fg, 500.0)
                        .id("engine-chip-asr")
                        .test_support(),
                )
                .when_some(spec.asr_tail, |this, (text, fg)| {
                    this.child(chip_label(text, fg, 400.0))
                })
                .child(div().flex_shrink_0().w(px(1.0)).h(px(12.0)).bg(ink.border))
                .child(
                    div()
                        .flex_shrink_0()
                        .size(px(6.0))
                        .rounded_full()
                        .bg(spec.timing_dot),
                )
                .when(!spec.compact, |this| {
                    this.child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(fs::META))
                            .text_color(ink.faint)
                            .child(t(L::MODELS_NATIVE_TS)),
                    )
                })
                .child(
                    chip_label(spec.timing_text, spec.timing_fg, 500.0)
                        .id("engine-chip-timing")
                        .test_support(),
                )
                .when(spec.resident_badge, |this| {
                    this.child(
                        div()
                            .flex_shrink_0()
                            .px(px(space::S2))
                            .py(px(1.0))
                            .rounded(px(radius::PILL))
                            .bg(ink.accent_soft)
                            .text_size(px(fs::META))
                            .text_color(ink.accent)
                            .child(t(L::ENGINE_RESIDENT_BADGE)),
                    )
                })
                .child(
                    div().flex_shrink_0().child(
                        Icon::new(IconName::ChevronsUpDown)
                            .size(px(11.0))
                            .text_color(ink.faint),
                    ),
                ),
        )
}

fn engine_panel_section(title: &str, ink: &Ink) -> impl IntoElement {
    div()
        .px(px(space::S2))
        .py(px(space::S1))
        .text_size(px(fs::META))
        .text_color(ink.faint)
        .child(title.to_owned())
}

fn engine_timing_strip(
    options: &[EngineTimingOption],
    labels: &[&'static str],
    handlers: &[EngineMenuHandler],
    focuses: &[FocusHandle],
    interactive: bool,
    ink: &Ink,
) -> impl IntoElement {
    let ink = *ink;
    div()
        .flex()
        .gap(px(1.0))
        .p(px(2.0))
        .rounded(px(radius::CONTROL))
        .border_1()
        .border_color(ink.border)
        .bg(ink.raised)
        .children(options.iter().enumerate().map(|(ix, option)| {
            let handler = handlers[ix].clone();
            let (state_text, dot_fg) = engine_state_display(option.state, &ink);
            let focus = &focuses[ix];
            let aria = format!("{} · {state_text}", labels[ix]);
            div()
                .id(ElementId::Name(format!("engine-timing-{ix}").into()))
                .test_support()
                .flex_1()
                .min_w_0()
                .h(px(26.0))
                .px(px(space::S2))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(6.0))
                .rounded(px(radius::CONTROL - 2.0))
                .border_1()
                .border_color(gpui_kit::transparent_black())
                .when(option.selected, |this| {
                    this.bg(ink.surface)
                        .border_color(ink.border)
                        .text_color(ink.fg)
                })
                .when(!option.selected, |this| {
                    this.text_color(ink.muted)
                        .when(interactive, |el| el.hover(|style| style.bg(ink.hover)))
                })
                .text_size(px(fs::META))
                .font_weight(FontWeight(if option.selected { 600.0 } else { 400.0 }))
                .track_focus(focus)
                .role(Role::RadioButton)
                .aria_label(aria)
                .aria_selected(option.selected)
                .tab_index(0)
                .focus_visible(|style| style.border_color(ink.accent))
                .when(interactive, |el| {
                    el.on_click(move |e, w, cx| (*handler)(e, w, cx))
                })
                .child(div().size(px(6.0)).rounded_full().bg(dot_fg))
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(labels[ix]),
                )
        }))
}

fn engine_open_models_row(
    handler: &EngineMenuHandler,
    focus: &FocusHandle,
    interactive: bool,
    ink: &Ink,
) -> impl IntoElement {
    let handler = handler.clone();
    let label = t(L::ENGINE_OPEN_MODELS);
    div()
        .id(ElementId::Name(
            format!("engine-open-models-{ENGINE_ROLE}").into(),
        ))
        .test_support()
        .h(px(26.0))
        .px(px(space::S2))
        .rounded(px(radius::CONTROL))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(6.0))
        .text_size(px(fs::META))
        .text_color(ink.muted)
        .track_focus(focus)
        .role(Role::Button)
        .aria_label(label)
        .tab_index(0)
        .focus_visible(|style| style.bg(ink.hover).text_color(ink.fg))
        .when(interactive, |el| {
            el.hover(|style| style.bg(ink.hover).text_color(ink.fg))
                .on_click(move |e, w, cx| (*handler)(e, w, cx))
        })
        .child(t(L::ENGINE_OPEN_MODELS))
        .child(
            Icon::new(IconName::ArrowUpRight)
                .size(px(12.0))
                .text_color(ink.faint),
        )
}

/// 左下角全局模型切换：一个芯片（转写＋时间轴两段状态）、一个浮层
/// （模型全列区＋时间轴来源区），选完不关——两处要连着设。
/// 未下载模型照样可选（行内徽章如实标出），下载动作仍只在模型页。
/// 浮层 content 闭包里只有 `Context<PopoverState>`，建不了
/// `segmented_with`（要 `Context<OneAsrApp>` 且会建实体），所以区内
/// 选项与时间轴档位都是外层预建 handler 的纯 div 行。
fn engine_chip(
    app: &OneAsrApp,
    ink: &Ink,
    compact: bool,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> impl IntoElement {
    const ROLE: &str = "asr";
    let settings = app.settings();
    let current = settings.selected_asr_id();
    let current_base = current.asr_base();
    let lang = app.ui_lang();
    let (asr_status, align_status) = app.engine_status();
    let (asr_resident, align_resident) = app.resident();
    let held = asr_resident || align_resident;

    let (dot, tail) = engine_asr_chip_state(
        asr_status.ready,
        asr_status.reason.as_deref(),
        held,
        lang,
        ink,
    );
    let timing = settings.asr_timing_of(current);
    let (timing_dot, timing_text, timing_fg) = engine_timing_chip_state(
        timing,
        (asr_status.ready, asr_status.reason.as_deref()),
        (
            align_status.ready,
            align_status.skipped.as_deref(),
            &align_status.label,
        ),
        lang,
        ink,
    );

    let is_open = app.engine_menu_open(ROLE);
    let trigger_id = ElementId::Name(format!("engine-{ROLE}-{}", current.as_str()).into());
    let config = crate::ui::model_stack_label(
        current,
        settings.timeline_aligner(),
        settings.uses_native_timestamps(),
    );
    let hint = {
        let base = crate::i18n::engine_chip_hint(lang, &config, held && asr_status.ready);
        if compact {
            format!("{} · {base}", t(L::ENGINE_ASR))
        } else {
            base
        }
    };
    let pulse_id = ElementId::Name(format!("engine-pulse-{ROLE}-{}", current.as_str()).into());

    let trigger = engine_trigger(
        EngineTriggerSpec {
            asr_dot: dot,
            asr_tail: tail,
            asr_label: asr_status.label.clone(),
            timing_dot,
            timing_text,
            timing_fg,
            resident_badge: held && asr_status.ready,
            compact,
        },
        trigger_id,
        motion::enter_progress(
            pulse_id,
            cx.theme().motion_tokens().duration_fast,
            window,
            cx,
        ),
        hint,
        ink,
    );

    // 退场：逻辑关后保持挂载淡出（官方 Presence），播完才卸载。
    let sample = motion::presence_sample(
        format!("engine-popover-presence-{ROLE}"),
        is_open,
        cx.theme().motion_tokens().duration_normal,
        window,
        cx,
    );
    let offset = motion::overlay_slide_offset(
        format!("engine-popover-presence-{ROLE}"),
        is_open,
        sample.should_render(),
        cx.theme()
            .motion_tokens()
            .distance_medium
            .to_pixels(window.rem_size()),
        window,
        cx,
    );
    let progress = sample.progress;
    let panel_ink = *ink;

    // 浮层关闭且退场结束后不再扫描 6 张 ASR 卡 × 规格 × 时间轴的模型状态，
    // 也不构建未挂载的行焦点与点击闭包；状态栏仅保留上方 1–2 次活跃校验。
    let panel_data = sample.should_render().then(|| {
        let state_cache =
            std::cell::RefCell::new(std::collections::HashMap::<ModelId, EngineRowState>::new());
        let state_of = |id: ModelId| {
            let mut cache = state_cache.borrow_mut();
            *cache.entry(id).or_insert_with(|| engine_row_state(app, id))
        };
        let rows = build_engine_asr_rows(
            current,
            &ModelId::asr_choices(),
            &|base| app.model_card_variant(base),
            &state_of,
            &|base| settings.asr_timing_of(base),
        );
        let timing_options = build_engine_timing_options(
            current_base,
            settings.asr_timing_of(current),
            current,
            &state_of,
        );
        let timing_labels = crate::ui::models::timing_choices(lang, current_base).0;

        // 选完不关浮层：模型与时间轴要连着设，关了要重开一遍。
        let select_handlers: Vec<EngineMenuHandler> = rows
            .iter()
            .map(|row| {
                let effective = row.effective;
                Rc::new(
                    cx.listener(move |this: &mut OneAsrApp, _: &ClickEvent, _, cx| {
                        this.set_default_model(effective, cx);
                    }),
                ) as EngineMenuHandler
            })
            .collect();
        let timing_handlers: Vec<EngineMenuHandler> = timing_options
            .iter()
            .map(|option| {
                let choice = option.timing;
                Rc::new(
                    cx.listener(move |this: &mut OneAsrApp, _: &ClickEvent, _, cx| {
                        this.set_asr_timing(current_base, choice, cx);
                    }),
                ) as EngineMenuHandler
            })
            .collect();
        // 量化规格 duo：与模型卡同一语义（当前卡立即生效、其他卡只记预览），
        // 走 set_model_card_variant，不另写一套生效规则。
        let variant_ready: Vec<[bool; 2]> = rows
            .iter()
            .map(|row| {
                [
                    state_of(row.base) == EngineRowState::Ready,
                    state_of(row.base.with_variant(true)) == EngineRowState::Ready,
                ]
            })
            .collect();
        let variant_handlers: Vec<Vec<EngineMenuHandler>> = rows
            .iter()
            .map(|row| {
                if !row.base.has_variant() {
                    return Vec::new();
                }
                (0..2)
                    .map(|seg| {
                        let base = row.base;
                        Rc::new(
                            cx.listener(move |this: &mut OneAsrApp, _: &ClickEvent, _, cx| {
                                this.set_model_card_variant(base, seg == 1, cx);
                            }),
                        ) as EngineMenuHandler
                    })
                    .collect()
            })
            .collect();
        let open_models: EngineMenuHandler = Rc::new(cx.listener(|this, _: &ClickEvent, _, cx| {
            this.open_models(cx);
            this.close_engine_menu(cx);
        }));
        let ready_count = rows
            .iter()
            .filter(|row| row.state == EngineRowState::Ready)
            .count();
        let total_count = rows.len();
        // 浮层 content 闭包里没有窗口，焦点句柄得在这里按模型 id 预先建好。
        let panel_focus: Vec<EngineRowFocus> = rows
            .iter()
            .enumerate()
            .map(|(ix, row)| {
                let slug = row.base.as_str();
                EngineRowFocus {
                    select: crate::ui::keyed_tab_focus(
                        window,
                        cx,
                        ElementId::Name(format!("engine-row-focus-{slug}").into()),
                    ),
                    on_select: select_handlers[ix].clone(),
                    variants: [
                        crate::ui::keyed_tab_focus(
                            window,
                            cx,
                            ElementId::Name(format!("engine-var-focus-{slug}-0").into()),
                        ),
                        crate::ui::keyed_tab_focus(
                            window,
                            cx,
                            ElementId::Name(format!("engine-var-focus-{slug}-1").into()),
                        ),
                    ],
                }
            })
            .collect();
        let timing_focus: Vec<FocusHandle> = timing_options
            .iter()
            .enumerate()
            .map(|(ix, _)| {
                crate::ui::keyed_tab_focus(
                    window,
                    cx,
                    ElementId::Name(format!("engine-timing-focus-{ROLE}-{ix}").into()),
                )
            })
            .collect();
        let open_models_focus = crate::ui::keyed_tab_focus(
            window,
            cx,
            ElementId::Name(format!("engine-open-models-focus-{ROLE}").into()),
        );
        (
            rows,
            timing_options,
            timing_handlers,
            timing_labels,
            variant_handlers,
            variant_ready,
            open_models,
            ready_count,
            total_count,
            panel_focus,
            timing_focus,
            open_models_focus,
        )
    });

    Popover::new(ElementId::Name(format!("engine-popover-{ROLE}").into()))
        // 状态栏贴在窗口底边：浮层必须向上展开。TopLeft 会向下弹出
        // 直接溢出窗口（之前就是这个锚点，一直向下延伸出界）。
        .anchor(Anchor::BottomLeft)
        .offset(px(space::S2))
        // 逻辑关闭立刻交出焦点与命中测试，不能借 Presence 退场把开启态传回去。
        .open(is_open)
        .on_open_change(
            cx.listener(move |this, open: &bool, _, cx| this.set_engine_menu(ROLE, *open, cx)),
        )
        // 浮层的触发器容器才是父级排版的那一层。宽度写在内层按钮上
        // 只会相对内容宽的外壳解析，窄窗里仍然按整段文字撑开。
        .trigger_style(
            StyleRefinement::default()
                .min_w(px(0.))
                .w_full()
                .flex_shrink_1()
                .overflow_hidden(),
        )
        .trigger(trigger)
        .content(move |_, _, _| {
            let Some((
                panel_rows,
                panel_timing,
                panel_timing_handlers,
                panel_timing_labels,
                panel_variant_handlers,
                panel_variant_ready,
                open_models_row,
                ready_count,
                total_count,
                panel_focus,
                timing_focus,
                open_models_focus,
            )) = &panel_data
            else {
                return div().into_any_element();
            };
            div()
                .id(ElementId::Name(
                    format!("engine-popover-panel-{ROLE}").into(),
                ))
                .test_support()
                // 两行模型卡的内容宽：英文「Not downloaded」与规格 duo 同屏不截断，
                // 加上浮层自身的内边距后仍远小于 1024 的紧凑窗。
                .w(px(364.0))
                .p(px(space::S1))
                .flex()
                .flex_col()
                .gap(px(1.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .px(px(space::S2))
                        .py(px(space::S1))
                        .text_size(px(fs::META))
                        .text_color(panel_ink.faint)
                        .child(t(L::MODELS_GROUP_ASR))
                        .child(div().font_features(crate::design::tabular()).child(format!(
                            "{ready_count}/{total_count} · {}",
                            t(L::MODELS_STATE_READY)
                        ))),
                )
                .children(panel_rows.iter().enumerate().map(|(ix, row)| {
                    engine_asr_row(
                        row,
                        &panel_focus[ix],
                        &panel_variant_handlers[ix],
                        panel_variant_ready[ix],
                        lang,
                        is_open,
                        &panel_ink,
                    )
                }))
                .child(
                    div()
                        .h(px(1.0))
                        .mx(px(4.0))
                        .my(px(4.0))
                        .bg(panel_ink.border),
                )
                .child(engine_panel_section(t(L::MODELS_NATIVE_TS), &panel_ink))
                .child(engine_timing_strip(
                    panel_timing,
                    panel_timing_labels,
                    panel_timing_handlers,
                    timing_focus,
                    is_open,
                    &panel_ink,
                ))
                .child(
                    div()
                        .h(px(1.0))
                        .mx(px(4.0))
                        .my(px(4.0))
                        .bg(panel_ink.border),
                )
                .child(engine_open_models_row(
                    open_models_row,
                    open_models_focus,
                    is_open,
                    &panel_ink,
                ))
                .opacity(progress)
                .relative()
                .top(offset)
                .into_any_element()
        })
}

/// 勾选槽宽。第二行用同一宽度加上与名称之间的 `S2`，让时间轴落在名称的竖线上。
const ENGINE_CHECK_SLOT: f32 = 16.0;

/// 一行模型的键盘焦点：名称是选择钮，规格 duo 是它的兄弟，不能包进同一个按钮。
/// 选择回调跟焦点句柄放在一起，免得 `engine_asr_row` 再多一个参数。
#[derive(Clone)]
struct EngineRowFocus {
    select: FocusHandle,
    on_select: EngineMenuHandler,
    variants: [FocusHandle; 2],
}

/// 浮层模型行，两行一张卡：
/// 上行（`engine-row`）是勾、简写名、状态徽章；
/// 下行是时间轴，规格 duo 与它同排但在 `engine-row` 外面。
/// 点规格因此不会选中整行，也不用靠 stop_propagation 抢时序。
fn engine_asr_row(
    row: &EngineAsrRow,
    focus: &EngineRowFocus,
    variant_handlers: &[EngineMenuHandler],
    variant_ready: [bool; 2],
    lang: oneasr_core::i18n::UiLang,
    interactive: bool,
    ink: &Ink,
) -> impl IntoElement {
    let handler = focus.on_select.clone();
    let timing_handler = focus.on_select.clone();
    let select_focus = focus.select.clone();
    let (badge_text, badge_fg) = engine_state_display(row.state, ink);
    let timing_text = match row.timing {
        oneasr_core::settings::AsrTiming::Builtin => t(L::MODELS_BADGE_NATIVE_TIMING).to_owned(),
        oneasr_core::settings::AsrTiming::Aligner(aligner) => {
            crate::i18n::short_label_in(aligner, lang)
        }
    };
    let variant_labels = crate::ui::models::variant_choices(lang, row.base).0;
    let name = crate::i18n::short_label_in(row.base, lang);
    let variant_name = name.clone();
    let select_label = format!("{name} · {badge_text}");
    div()
        .id(ElementId::Name(
            format!("engine-opt-{}", row.base.as_str()).into(),
        ))
        .test_support()
        .flex()
        .flex_col()
        // 名称与时间轴是同一张卡的标题和说明，间距用 S1，比卡与卡之间更紧。
        .gap(px(space::S1))
        .px(px(space::S2))
        .py(px(space::S1))
        .rounded(px(radius::CONTROL))
        .when(row.checked, |this| this.bg(ink.accent_soft))
        .when(interactive, |el| {
            el.hover(|style| style.bg(ink.accent_soft))
        })
        .child(
            div()
                .id(ElementId::Name(
                    format!("engine-row-{}", row.base.as_str()).into(),
                ))
                .test_support()
                .w_full()
                .flex()
                .items_center()
                .gap(px(space::S2))
                // 名称行与时间轴行各留 1px 透明边，焦点只改颜色，两行的文字仍对齐。
                .border_1()
                .border_color(gpui_kit::transparent_black())
                .when(interactive, |el| {
                    el.track_focus(&select_focus)
                        .role(Role::RadioButton)
                        .aria_label(select_label.clone())
                        .aria_selected(row.checked)
                        .tab_index(0)
                        .focus_visible(|style| style.border_color(ink.accent).bg(ink.accent_soft))
                        .on_click(move |e, w, cx| (*handler)(e, w, cx))
                })
                .child(
                    div()
                        .w(px(ENGINE_CHECK_SLOT))
                        .flex_shrink_0()
                        .flex()
                        .justify_center()
                        .when(row.checked, |this| {
                            this.child(
                                Icon::new(IconName::Check)
                                    .xsmall()
                                    .text_color(ink.accent_fg),
                            )
                        }),
                )
                .child(
                    div()
                        .id(ElementId::Name(
                            format!("engine-name-{}", row.base.as_str()).into(),
                        ))
                        .test_support()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .font_weight(FontWeight(if row.checked { 600.0 } else { 400.0 }))
                        .text_color(ink.fg)
                        .child(name),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .whitespace_nowrap()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .child(div().size(px(6.0)).rounded_full().bg(badge_fg))
                        .child(
                            div()
                                .id(ElementId::Name(
                                    format!("engine-state-{}", row.base.as_str()).into(),
                                ))
                                .test_support()
                                .whitespace_nowrap()
                                .text_size(px(fs::META))
                                .text_color(badge_fg)
                                .font_features(crate::design::tabular())
                                .child(badge_text),
                        ),
                ),
        )
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .pl(px(ENGINE_CHECK_SLOT + space::S2))
                .child(
                    div()
                        .id(ElementId::Name(
                            format!("engine-time-{}", row.base.as_str()).into(),
                        ))
                        .test_support()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_size(px(fs::META))
                        .text_color(if row.timing_warn { ink.warn } else { ink.faint })
                        .border_1()
                        .border_color(gpui_kit::transparent_black())
                        .when(interactive, |el| {
                            el.on_click(move |e, w, cx| (*timing_handler)(e, w, cx))
                        })
                        .child(timing_text),
                )
                .when(row.base.has_variant(), |this| {
                    this.child(
                        div()
                            .flex()
                            .gap(px(1.0))
                            .p(px(2.0))
                            .rounded(px(radius::CONTROL))
                            .border_1()
                            .border_color(ink.border)
                            .bg(ink.raised)
                            .flex_shrink_0()
                            .children((0..2).map(|seg| {
                                let selected = row.effective.is_variant() == (seg == 1);
                                let seg_handler = variant_handlers[seg].clone();
                                let seg_focus = focus.variants[seg].clone();
                                let seg_label = format!("{variant_name} · {}", variant_labels[seg]);
                                div()
                                    .id(ElementId::Name(
                                        format!("engine-var-{}-{seg}", row.base.as_str()).into(),
                                    ))
                                    .test_support()
                                    .h(px(22.0))
                                    .px(px(space::S2))
                                    .flex()
                                    .items_center()
                                    .gap(px(5.0))
                                    .rounded(px(radius::CONTROL))
                                    .border_1()
                                    .border_color(if selected {
                                        ink.border
                                    } else {
                                        gpui_kit::transparent_black()
                                    })
                                    .when(selected, |this| {
                                        this.bg(ink.surface)
                                            .text_color(ink.fg)
                                            .font_weight(FontWeight(500.0))
                                    })
                                    .when(!selected, |this| {
                                        this.text_color(ink.muted).when(interactive, |el| {
                                            el.hover(|style| style.bg(ink.hover))
                                        })
                                    })
                                    .text_size(px(fs::META))
                                    .whitespace_nowrap()
                                    .when(interactive, |el| {
                                        el.track_focus(&seg_focus)
                                            .role(Role::Button)
                                            .aria_label(seg_label)
                                            .aria_selected(selected)
                                            .tab_index(0)
                                            .focus_visible(|style| style.border_color(ink.accent))
                                            .on_click(move |e, w, cx| (*seg_handler)(e, w, cx))
                                    })
                                    .child(div().size(px(5.0)).rounded_full().bg(
                                        if variant_ready[seg] {
                                            ink.success
                                        } else {
                                            ink.faint
                                        },
                                    ))
                                    .child(div().whitespace_nowrap().child(variant_labels[seg]))
                            })),
                    )
                }),
        )
}

#[cfg(test)]
mod tests {
    use super::{
        nav_anim_spec, nav_label_opacity, nav_pill_rect, notice_anim_id, script_polish_notice_text,
    };
    use crate::app::Notice;
    use crate::app::NoticeKind;
    use crate::ui::Screen;
    use oneasr_core::ModelId;
    use oneasr_core::i18n::UiLang;

    #[test]
    fn nav_label_opacity_follows_latter_half_of_spring_progress() {
        assert_eq!(nav_label_opacity(0.0), 1.0);
        assert_eq!(nav_label_opacity(0.25), 0.5);
        assert_eq!(nav_label_opacity(0.5), 0.0);
        assert_eq!(nav_label_opacity(0.75), 0.0);
        assert_eq!(nav_label_opacity(1.0), 0.0);
        // 随 progress 单调不增、无瞬时跳变：每 0.01 的弹簧位置变化最多改 0.02 透明度。
        let curve: Vec<f32> = (0..=100)
            .map(|i| nav_label_opacity(i as f32 / 100.0))
            .collect();
        for pair in curve.windows(2) {
            let delta = pair[1] - pair[0];
            assert!(
                (-0.0201..=1e-6).contains(&delta),
                "相邻位置透明度跳变：{pair:?}"
            );
        }
    }

    #[test]
    fn polish_result_notice_renamed_only_for_transcript_ok_notice() {
        for lang in [UiLang::Zh, UiLang::En] {
            let polished = crate::i18n::L::POLISHED.get(lang).to_owned();
            assert_eq!(
                script_polish_notice_text(
                    polished.clone(),
                    NoticeKind::Ok,
                    Screen::Transcript,
                    lang
                ),
                crate::i18n::L::POLISHED_SCRIPT.get(lang)
            );
            assert_eq!(
                script_polish_notice_text(polished.clone(), NoticeKind::Ok, Screen::History, lang),
                polished,
                "历史页等非文稿页不误改字幕美化相关文本"
            );
            assert_eq!(
                script_polish_notice_text(
                    polished.clone(),
                    NoticeKind::Info,
                    Screen::Transcript,
                    lang
                ),
                polished,
                "非 Ok 通知不套用整理文稿结果文案"
            );
            assert_eq!(
                script_polish_notice_text(
                    "其他通知".into(),
                    NoticeKind::Ok,
                    Screen::Transcript,
                    lang
                ),
                "其他通知"
            );
        }
    }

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
    fn engine_rows_list_every_choice_even_when_nothing_is_downloaded() {
        use oneasr_core::settings::AsrTiming;
        let choices = vec![
            ModelId::Qwen3Asr06B,
            ModelId::FluidSpeechPro,
            ModelId::CohereTranscribe2B,
        ];
        let rows = super::build_engine_asr_rows(
            ModelId::FluidSpeechPro,
            &choices,
            &|base| base,
            &|_| super::EngineRowState::Absent,
            &|_| AsrTiming::Aligner(ModelId::QwenAlignUltra),
        );
        assert_eq!(
            rows.len(),
            choices.len(),
            "未下载模型必须在列（旧过滤逻辑会在这里只剩 0 行）"
        );
        assert_eq!(
            rows.iter().map(|row| row.base).collect::<Vec<_>>(),
            choices,
            "顺序即注册顺序，不按就绪重排"
        );
        assert_eq!(
            rows.iter().filter(|row| row.checked).count(),
            1,
            "恰好当前模型一行打勾"
        );
        assert!(rows.iter().find(|row| row.checked).unwrap().base == ModelId::FluidSpeechPro);
        assert!(
            rows.iter()
                .all(|row| row.state == super::EngineRowState::Absent),
            "全未下载时状态如实报 Absent，不许粉饰"
        );
    }

    #[test]
    fn engine_rows_track_effective_variant_and_download_state() {
        use oneasr_core::settings::AsrTiming;
        let rows = super::build_engine_asr_rows(
            ModelId::Qwen3Asr06BInt8,
            &[ModelId::Qwen3Asr06B, ModelId::FluidSpeechPro],
            &|base| {
                if base == ModelId::Qwen3Asr06B {
                    ModelId::Qwen3Asr06BInt8
                } else {
                    base
                }
            },
            &|id| {
                if id == ModelId::Qwen3Asr06BInt8 {
                    super::EngineRowState::Downloading(42)
                } else {
                    super::EngineRowState::Ready
                }
            },
            &|_| AsrTiming::Aligner(ModelId::QwenAlignUltra),
        );
        let qwen = &rows[0];
        assert_eq!(qwen.effective, ModelId::Qwen3Asr06BInt8, "行展示生效规格");
        assert_eq!(qwen.state, super::EngineRowState::Downloading(42));
        assert!(qwen.checked, "当前是 int8 时基础卡照样算选中");
        assert!(!qwen.timing_warn, "对齐器就绪时不警告");
    }

    #[test]
    fn builtin_timing_warns_when_its_asr_is_not_ready() {
        use oneasr_core::settings::AsrTiming;
        let build = |asr_state: super::EngineRowState| {
            super::build_engine_asr_rows(
                ModelId::CohereTranscribe2B,
                &[ModelId::CohereTranscribe2B],
                &|base| base,
                &move |_| asr_state,
                &|_| AsrTiming::Builtin,
            )
        };
        assert!(
            build(super::EngineRowState::Absent)[0].timing_warn,
            "内置时间轴的转写模型缺失时必须警告"
        );
        assert!(
            build(super::EngineRowState::Incomplete)[0].timing_warn,
            "内置时间轴的转写模型不完整时必须警告"
        );
        assert!(
            !build(super::EngineRowState::Ready)[0].timing_warn,
            "内置时间轴的转写模型就绪时不警告"
        );
    }

    #[test]
    fn engine_row_timing_warns_only_when_its_aligner_is_not_ready() {
        use oneasr_core::settings::AsrTiming;
        let build = |aligner_state: super::EngineRowState| {
            super::build_engine_asr_rows(
                ModelId::Qwen3Asr06B,
                &[ModelId::Qwen3Asr06B],
                &|base| base,
                &move |id| {
                    if id == ModelId::OmniAsrCtc300M {
                        aligner_state
                    } else {
                        super::EngineRowState::Ready
                    }
                },
                &|_| AsrTiming::Aligner(ModelId::OmniAsrCtc300M),
            )
        };
        assert!(build(super::EngineRowState::Absent)[0].timing_warn);
        assert!(build(super::EngineRowState::Downloading(10))[0].timing_warn);
        assert!(!build(super::EngineRowState::Ready)[0].timing_warn);
    }

    #[test]
    fn engine_timing_options_follow_native_timestamps() {
        use oneasr_core::settings::AsrTiming;
        // Cohere 自带时间轴：三档，选中态跟随当前 timing。
        let native = super::build_engine_timing_options(
            ModelId::CohereTranscribe2B,
            AsrTiming::Aligner(ModelId::OmniAsrCtc300M),
            ModelId::CohereTranscribe2B,
            &|_| super::EngineRowState::Ready,
        );
        assert_eq!(
            native
                .iter()
                .map(|option| option.timing)
                .collect::<Vec<_>>(),
            vec![
                AsrTiming::Builtin,
                AsrTiming::Aligner(ModelId::QwenAlignUltra),
                AsrTiming::Aligner(ModelId::OmniAsrCtc300M),
            ]
        );
        assert_eq!(
            native.iter().filter(|option| option.selected).count(),
            1,
            "恰好一档选中"
        );
        assert!(native[2].selected);
        // Qwen 无内置时间轴：只有两个对齐器可选。
        let external = super::build_engine_timing_options(
            ModelId::Qwen3Asr06B,
            AsrTiming::Aligner(ModelId::QwenAlignUltra),
            ModelId::Qwen3Asr06B,
            &|_| super::EngineRowState::Absent,
        );
        assert_eq!(external.len(), 2);
        assert!(
            external[0].selected
                && external[0].timing == AsrTiming::Aligner(ModelId::QwenAlignUltra)
        );
    }

    #[test]
    fn engine_row_state_maps_incomplete_separately_from_absent() {
        use oneasr_core::asr::ModelDirStatus;
        assert_eq!(
            super::engine_row_state_of(ModelDirStatus::Ready),
            super::EngineRowState::Ready
        );
        assert_eq!(
            super::engine_row_state_of(ModelDirStatus::Incomplete),
            super::EngineRowState::Incomplete,
            "不完整与缺失必须分开报"
        );
        assert_eq!(
            super::engine_row_state_of(ModelDirStatus::Absent),
            super::EngineRowState::Absent
        );
    }

    #[gpui_kit::test]
    fn status_bar_builtin_timing_chip_warns_with_reason_when_asr_missing(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        cx.update(gpui_kit::init);
        cx.update(|cx| {
            let ink = crate::design::ink(cx);
            use crate::i18n::L;
            use oneasr_core::i18n::UiLang;
            use oneasr_core::settings::AsrTiming;
            for lang in [UiLang::Zh, UiLang::En] {
                // 内置时间轴且转写模型目录缺失：圆点与文字都要告警，并点名「模型缺失」。
                let (dot, text, fg) = super::engine_timing_chip_state(
                    AsrTiming::Builtin,
                    (false, Some("model folder not found")),
                    (false, None, "Cohere Nano"),
                    lang,
                    &ink,
                );
                assert_eq!(
                    dot, ink.warn,
                    "{lang:?} 内置时间轴 backing 缺失时点必须 warn"
                );
                assert_eq!(fg, ink.warn, "{lang:?} 未就绪时文字也要 warn 色");
                assert!(
                    text.contains(L::MODELS_BADGE_NATIVE_TIMING.get(lang))
                        && text.contains(L::ENGINE_NO_MODEL.get(lang)),
                    "{lang:?} 时间轴段应同时写出内置来源与缺失原因，实际 {text:?}"
                );

                // 转写模型不完整时同理点名不完整，而不是只亮一个圆点。
                let (_, partial_text, _) = super::engine_timing_chip_state(
                    AsrTiming::Builtin,
                    (false, Some("model files incomplete (missing)")),
                    (false, None, "Cohere Nano"),
                    lang,
                    &ink,
                );
                assert!(
                    partial_text.contains(L::ENGINE_MODEL_PARTIAL.get(lang)),
                    "{lang:?} 不完整原因应如实显示：{partial_text:?}"
                );

                // 就绪时保持成功色与干净的内置时间轴文案。
                let (ok_dot, ok_text, ok_fg) = super::engine_timing_chip_state(
                    AsrTiming::Builtin,
                    (true, None),
                    (false, None, "Cohere Nano"),
                    lang,
                    &ink,
                );
                assert_eq!(ok_dot, ink.success);
                assert_eq!(ok_fg, ink.fg);
                assert_eq!(ok_text, L::MODELS_BADGE_NATIVE_TIMING.get(lang));
            }

            // 纯 TXT 输出时「不参与」语义保持不变。
            let (skip_dot, skip_text, _) = super::engine_timing_chip_state(
                AsrTiming::Builtin,
                (false, None),
                (
                    false,
                    Some(L::ENGINE_SKIPPED.get(oneasr_core::i18n::UiLang::Zh)),
                    "Cohere Nano",
                ),
                oneasr_core::i18n::UiLang::Zh,
                &ink,
            );
            assert_eq!(skip_dot, ink.faint);
            assert_eq!(
                skip_text,
                L::ENGINE_SKIPPED.get(oneasr_core::i18n::UiLang::Zh)
            );
        });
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

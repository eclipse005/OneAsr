//! 菜单由窗口根节点绘制，触发它的虚拟列表行可以随时回收。
use super::{MenuHandler, btn::OneAsrButton};
use crate::design::{ink, motion};
use gpui_kit::base::{A11yDisabledExt, Scrollbar, ScrollbarMode};
use gpui_kit::{
    base::motion::{Transition, spring, transition},
    component::{ActiveTheme, Icon, IconName, Selectable},
    prelude::FluentBuilder,
    *,
};
use std::{cell::Cell, collections::HashMap, rc::Rc};

type CancelHandler = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Default)]
pub struct OneAsrMenu {
    cancel: Option<CancelHandler>,
    items: Vec<OneAsrMenuItem>,
    min_width: Pixels,
    max_height: Option<Pixels>,
    anchor_gap: Option<Pixels>,
}

#[derive(Default)]
pub struct OneAsrMenuItem {
    label: SharedString,
    icon: Option<Icon>,
    checked: bool,
    disabled: bool,
    danger: bool,
    separator: bool,
    handler: Option<MenuHandler>,
    submenu: Option<Rc<OneAsrMenu>>,
    back: bool,
}

impl OneAsrMenuItem {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            ..Self::default()
        }
    }
    pub fn separator() -> Self {
        Self {
            separator: true,
            disabled: true,
            ..Self::default()
        }
    }
    pub fn icon(mut self, icon: impl Into<Icon>) -> Self {
        self.icon = Some(icon.into());
        self
    }
    pub fn checked(mut self, value: bool) -> Self {
        self.checked = value;
        self
    }
    pub fn disabled(mut self, value: bool) -> Self {
        self.disabled = value;
        self
    }
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.handler = Some(Rc::new(handler));
        self
    }
}
type Builder = dyn Fn(OneAsrMenu, &mut Window, &mut App) -> OneAsrMenu;
impl FluentBuilder for OneAsrMenu {}
impl OneAsrMenu {
    pub fn item(mut self, item: OneAsrMenuItem) -> Self {
        self.items.push(item);
        self
    }
    pub fn on_cancel(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.cancel = Some(Rc::new(handler));
        self
    }
    pub fn max_h(mut self, height: Pixels) -> Self {
        self.max_height = Some(height);
        self
    }
    pub fn min_w(mut self, width: Pixels) -> Self {
        self.min_width = width;
        self
    }
    pub fn anchor_gap(mut self, gap: Pixels) -> Self {
        self.anchor_gap = Some(gap);
        self
    }
    pub fn submenu_with_icon(
        self,
        icon: Option<Icon>,
        label: impl Into<SharedString>,
        w: &mut Window,
        cx: &mut App,
        build: impl FnOnce(Self, &mut Window, &mut App) -> Self,
    ) -> Self {
        let mut item = OneAsrMenuItem::new(label);
        item.icon = icon;
        let mut back = OneAsrMenuItem::new(item.label.clone()).icon(IconName::ChevronLeft);
        back.back = true;
        item.submenu = Some(Rc::new(build(Self::default().item(back), w, cx)));
        self.item(item)
    }
    fn next(&self, from: Option<usize>, down: bool) -> Option<usize> {
        let n = self.items.len();
        (0..n)
            .map(|i| {
                if down {
                    (from.map_or(0, |v| v + 1) + i) % n
                } else {
                    (from.unwrap_or(n) + n - 1 - i) % n
                }
            })
            .find(|&i| !self.items[i].disabled)
    }
}

#[derive(Default)]
struct Menus(HashMap<WindowId, Session>);
impl Global for Menus {}
struct Session {
    menu: Rc<OneAsrMenu>,
    parent: Option<Rc<OneAsrMenu>>,
    trigger: Option<ElementId>,
    bounds: Bounds<Pixels>,
    anchor: Anchor,
    focus: FocusHandle,
    restore: Option<FocusHandle>,
    open: bool,
    selected: Option<usize>,
    rows: Rc<Cell<Vec<Bounds<Pixels>>>>,
    scroll: ScrollHandle,
    pill: Option<(Pixels, Pixels, Hsla)>,
    scrollbar_mounted: bool,
    generation: usize,
}

fn current<'a>(w: &Window, cx: &'a App) -> Option<&'a Session> {
    cx.try_global::<Menus>()?
        .0
        .get(&w.window_handle().window_id())
        .filter(|s| s.open)
}
fn change(w: &mut Window, cx: &mut App, f: impl FnOnce(&mut Session)) {
    if let Some(s) = cx
        .global_mut::<Menus>()
        .0
        .get_mut(&w.window_handle().window_id())
        .filter(|s| s.open)
    {
        f(s);
        w.refresh();
    }
}
fn next_generation() -> usize {
    thread_local! {static NEXT:Cell<usize>=const {Cell::new(0)};}
    NEXT.with(|n| n.replace(n.get().wrapping_add(1)))
}
fn open(
    menu: OneAsrMenu,
    trigger: Option<ElementId>,
    bounds: Bounds<Pixels>,
    anchor: Anchor,
    w: &mut Window,
    cx: &mut App,
) {
    if !cx.has_global::<Menus>() {
        cx.set_global(Menus::default());
        cx.on_window_closed(|cx, id| {
            cx.global_mut::<Menus>().0.remove(&id);
        })
        .detach();
    }
    let focus = cx.focus_handle();
    let restore = current(w, cx)
        .map(|s| s.restore.clone())
        .unwrap_or_else(|| w.focused(cx));
    focus.focus(w, cx);
    let generation = next_generation();
    cx.global_mut::<Menus>().0.insert(
        w.window_handle().window_id(),
        Session {
            menu: Rc::new(menu),
            parent: None,
            trigger,
            bounds,
            anchor,
            focus,
            restore,
            open: true,
            selected: None,
            scroll: ScrollHandle::new(),
            rows: Default::default(),
            pill: None,
            scrollbar_mounted: false,
            generation,
        },
    );
    w.refresh();
}
fn cancel(w: &mut Window, cx: &mut App) {
    let handler = current(w, cx).and_then(|s| {
        s.menu
            .cancel
            .clone()
            .or_else(|| s.parent.as_ref().and_then(|p| p.cancel.clone()))
    });
    close(w, cx);
    if let Some(handler) = handler {
        handler(w, cx)
    }
}

fn close(w: &mut Window, cx: &mut App) {
    let Some(s) = current(w, cx) else { return };
    let focused = s.focus.is_focused(w);
    let restore = s.restore.clone();
    change(w, cx, |s| s.open = false);
    if focused {
        if let Some(f) = restore {
            f.focus(w, cx)
        } else {
            w.blur(cx)
        }
    }
}

pub trait ContextMenuExt: StatefulInteractiveElement {
    fn context_menu(
        self,
        build: impl Fn(OneAsrMenu, &mut Window, &mut App) -> OneAsrMenu + 'static,
    ) -> Self
    where
        Self: Sized,
    {
        // 右键按下仍留给行处理（历史记录在此标记目标），松开才截断冒泡。
        self.on_aux_click(move |ev, w, cx| {
            let ClickEvent::Mouse(click) = ev else { return };
            if click.down.button != MouseButton::Right || click.up.button != MouseButton::Right {
                return;
            }
            cx.stop_propagation();
            let menu = build(OneAsrMenu::default(), w, cx);
            open(
                menu,
                None,
                Bounds::new(ev.position(), Default::default()),
                Anchor::TopLeft,
                w,
                cx,
            );
        })
    }
}
impl<T: StatefulInteractiveElement> ContextMenuExt for T {}

pub trait DropdownMenuExt: Sized {
    fn dropdown_menu(
        self,
        build: impl Fn(OneAsrMenu, &mut Window, &mut App) -> OneAsrMenu + 'static,
    ) -> Dropdown {
        self.dropdown_menu_with_anchor(Anchor::TopLeft, build)
    }
    fn dropdown_menu_with_anchor(
        self,
        anchor: Anchor,
        build: impl Fn(OneAsrMenu, &mut Window, &mut App) -> OneAsrMenu + 'static,
    ) -> Dropdown;
}
impl DropdownMenuExt for OneAsrButton {
    fn dropdown_menu_with_anchor(
        self,
        anchor: Anchor,
        build: impl Fn(OneAsrMenu, &mut Window, &mut App) -> OneAsrMenu + 'static,
    ) -> Dropdown {
        Dropdown {
            button: self,
            anchor,
            build: Box::new(build),
        }
    }
}
#[derive(IntoElement)]
pub struct Dropdown {
    button: OneAsrButton,
    anchor: Anchor,
    build: Box<Builder>,
}
impl RenderOnce for Dropdown {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut button = self.button;
        let id = button.id.clone();
        let bounds = Rc::new(Cell::new(Bounds::default()));
        button.anchor_bounds = Some(bounds.clone());
        let active = current(w, cx).is_some_and(|s| s.trigger.as_ref() == Some(&id));
        button
            .open(active)
            .aria_expanded(active)
            .on_click(move |_, w, cx| {
                cx.stop_propagation();
                if active {
                    cancel(w, cx);
                    return;
                }
                let menu = (self.build)(OneAsrMenu::default(), w, cx);
                open(menu, Some(id.clone()), bounds.get(), self.anchor, w, cx);
            })
    }
}

fn activate(ix: usize, event: &ClickEvent, w: &mut Window, cx: &mut App) {
    let Some(s) = current(w, cx) else { return };
    let Some(item) = s.menu.items.get(ix).filter(|i| !i.disabled) else {
        return;
    };
    if item.back || item.submenu.is_some() {
        let child = item.submenu.clone();
        change(w, cx, |s| {
            if let Some(child) = child {
                s.parent = Some(std::mem::replace(&mut s.menu, child));
            } else if let Some(parent) = s.parent.take() {
                s.menu = parent;
            }
            s.scroll = ScrollHandle::new();
            s.rows = Default::default();
            s.pill = None;
            s.selected = None;
            s.generation = next_generation();
        });
        return;
    }
    let handler = item.handler.clone();
    close(w, cx);
    if let Some(handler) = handler {
        handler(event, w, cx)
    }
}
fn key(ev: &KeyDownEvent, w: &mut Window, cx: &mut App) {
    let Some(s) = current(w, cx) else { return };
    let key = ev.keystroke.key.as_str();
    match key {
        "escape" => cancel(w, cx),
        "up" | "down" | "arrowup" | "arrowdown" => change(w, cx, |s| {
            s.selected = s.menu.next(s.selected, key.ends_with("down"));
            if let Some(ix) = s.selected {
                s.scroll.scroll_to_item(ix + 1)
            }
        }),
        "enter" | "space" | "right" | "left" => {
            let ix = if key == "left" && s.parent.is_some() {
                Some(0)
            } else {
                s.selected
            };
            if let Some(ix) = ix
                && (key != "right" || s.menu.items[ix].submenu.is_some())
                && (key != "left" || s.parent.is_some())
            {
                let button = if key == "space" {
                    KeyboardButton::Space
                } else {
                    KeyboardButton::Enter
                };
                let bounds = s.scroll.bounds_for_item(ix + 1).unwrap_or_default();
                activate(
                    ix,
                    &ClickEvent::Keyboard(KeyboardClickEvent { button, bounds }),
                    w,
                    cx,
                );
            }
        }
        _ => return,
    }
    cx.stop_propagation();
}

impl Session {
    fn highlight(&mut self, w: &mut Window, cx: &mut App) -> Option<Div> {
        if self.open {
            let rows = self.rows.take();
            let target = self.selected.and_then(|ix| {
                Some((
                    rows.get(ix)?.top() - rows.first()?.top(),
                    rows[ix].size.height,
                    self.menu.items[ix].danger,
                ))
            });
            self.rows.set(rows);
            self.pill = target.map(|(top, height, danger)| {
                let id = self.generation;
                let top = spring((id, "menu-top"), top, motion::spring_snappy_px(), w, cx);
                let height = spring(
                    (id, "menu-height"),
                    height,
                    motion::spring_snappy_px(),
                    w,
                    cx,
                );
                let tint = transition(
                    (id, "menu-tint"),
                    if danger { 1_f32 } else { 0. },
                    Transition::new(cx.theme().motion_tokens().duration_fast),
                    w,
                    cx,
                );
                let palette = ink(cx);
                (
                    top,
                    height,
                    super::btn::lerp_color(palette.hover, palette.danger_soft, tint),
                )
            });
        }
        self.pill.map(|(top, h, color)| {
            div()
                .absolute()
                .top(top)
                .left_0()
                .right_0()
                .h(h)
                .rounded(px(5.))
                .bg(color)
        })
    }

    fn surface(
        &mut self,
        opacity: f32,
        offset: Pixels,
        w: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let palette = ink(cx);
        let margin = px(8.);
        let viewport = w.viewport_size();
        let width = (viewport.width - margin * 2.).max(px(1.));
        let height = (viewport.height - margin * 2.).max(px(1.));
        let limit = (self.menu.max_height.unwrap_or(height).min(height) - px(10.)).max(px(1.));
        let rows = self.rows.clone();
        let scroll = self.scroll.clone();
        let count = self.menu.items.len();
        let has_icons = self.menu.items.iter().any(|i| i.icon.is_some());
        let estimated_h: Pixels = self
            .menu
            .items
            .iter()
            .map(|item| if item.separator { px(9.) } else { px(30.) })
            .fold(px(0.), |acc, h| acc + h);
        let scrollable = estimated_h > limit;
        self.scrollbar_mounted = self.open && scrollable;
        let mut list = div()
            .relative()
            .flex()
            .flex_col()
            .when(scrollable, |d| d.pr(px(10.)))
            // 用等高裁切层兜住高亮胶囊：弹簧滑向首尾项过冲时不会撑大滚动内容高度，
            // 也不会让未溢出的短菜单闪出滚动条。
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .overflow_hidden()
                    .children(self.highlight(w, cx)),
            );
        for (ix, item) in self.menu.items.iter().enumerate() {
            if item.separator {
                list = list.child(
                    div()
                        .flex_none()
                        .h(px(9.))
                        .flex()
                        .items_center()
                        .child(div().h(px(1.)).w_full().bg(palette.border)),
                );
                continue;
            }
            let mut row = div()
                .flex_none()
                .flex()
                .items_center()
                .h(px(30.))
                .px(px(8.))
                .gap(px(8.))
                .text_size(px(13.))
                .text_color(if item.disabled {
                    palette.faint
                } else if item.danger {
                    palette.danger
                } else {
                    palette.fg
                })
                .when(has_icons, |r| {
                    r.child(
                        div()
                            .size(px(16.))
                            .flex_none()
                            .children(item.icon.clone().map(|i| i.size(px(16.)))),
                    )
                })
                .child(div().flex_1().truncate().child(item.label.clone()));
            if item.checked || item.submenu.is_some() {
                row = row.child(
                    Icon::new(if item.checked {
                        IconName::Check
                    } else {
                        IconName::ChevronRight
                    })
                    .size(px(14.)),
                );
            }
            if self.open {
                list = list.child(
                    row.id(("menu-row", ix))
                        .test_support()
                        .role(Role::MenuItem)
                        .aria_label(item.label.clone())
                        .when(item.checked, |r| r.aria_toggled(accesskit::Toggled::True))
                        .when(!item.disabled, |r| {
                            r.on_mouse_move(move |_, w, cx| {
                                if current(w, cx).is_some_and(|s| s.selected != Some(ix)) {
                                    change(w, cx, |s| s.selected = Some(ix))
                                }
                            })
                            .on_click(move |e, w, cx| {
                                cx.stop_propagation();
                                activate(ix, e, w, cx)
                            })
                        })
                        .a11y_disabled(item.disabled),
                );
            } else {
                list = list.child(row)
            }
        }
        let panel = div()
            .min_w(self.menu.min_width.max(px(180.)).min(width))
            .max_w(width)
            .p(px(4.))
            .rounded(px(9.))
            .bg(palette.surface)
            .border_1()
            .border_color(palette.border)
            .shadow_lg()
            .opacity(opacity);
        let panel = if self.open {
            let trigger = self.trigger.as_ref().map(|_| self.bounds);
            panel
                .id("popup-menu")
                .test_support()
                .role(Role::Menu)
                .occlude()
                .track_focus(&self.focus)
                .on_key_down(key)
                .on_mouse_down_out(move |e, w, cx| {
                    if e.button != MouseButton::Left
                        || !trigger.is_some_and(|b| b.contains(&e.position))
                    {
                        cancel(w, cx)
                    }
                })
                .child(
                    div()
                        .relative()
                        .child(
                            // 绑定 ScrollHandle 后，Kit 把子项边界交给滚动句柄，回调参数为空。
                            list.on_children_prepainted(move |_, _, _| {
                                rows.set(
                                    (1..=count)
                                        .filter_map(|ix| scroll.bounds_for_item(ix))
                                        .collect(),
                                )
                            })
                            .max_h(limit)
                            .id("menu-scroll")
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll),
                        )
                        .when(scrollable, |d| {
                            d.child(
                                Scrollbar::vertical(&self.scroll)
                                    .id("menu-scrollbar")
                                    .mode(ScrollbarMode::Always),
                            )
                        }),
                )
        } else {
            panel.id("popup-menu-exiting").test_support().child(
                div()
                    .max_h(limit)
                    .overflow_hidden()
                    .child(list.top(self.scroll.offset().y)),
            )
        };
        // Kit 仅越界时才应用 snap 边距。把安全区计入测量，贴边时也能留白。
        let inset = Bounds::new(point(px(0.), px(0.)), size(margin * 2., margin * 2.))
            .corner(self.anchor)
            - point(margin, margin);
        let gap = self.menu.anchor_gap.unwrap_or_else(|| {
            if self.trigger.is_some() {
                px(4.)
            } else {
                px(0.)
            }
        });
        let gap_y = if matches!(self.anchor, Anchor::BottomLeft | Anchor::BottomRight) {
            -gap
        } else {
            gap
        };
        deferred(
            anchored()
                .anchor(self.anchor)
                .attach(self.bounds, self.anchor.other_side_along(Axis::Vertical))
                .offset(inset + point(px(0.), offset + gap_y))
                .snap_to_window()
                .child(div().p(margin).child(panel)),
        )
        .with_priority(1000)
        .into_any_element()
    }
}

pub(super) fn layer(w: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let id = w.window_handle().window_id();
    let open = current(w, cx).is_some();
    let tokens = cx.theme().motion_tokens();
    let distance = tokens.distance_short.to_pixels(w.rem_size());
    let slide = cx
        .try_global::<Menus>()
        .and_then(|m| m.0.get(&id))
        .map_or(-distance, |s| {
            if matches!(s.anchor, Anchor::BottomLeft | Anchor::BottomRight) {
                distance
            } else {
                -distance
            }
        });
    let sample = motion::presence_sample("window-menu", open, tokens.duration_fast, w, cx);
    let offset =
        motion::overlay_slide_offset("window-menu", open, sample.should_render(), slide, w, cx);
    if !cx.has_global::<Menus>() {
        return None;
    }
    let mut s = cx.global_mut::<Menus>().0.remove(&id)?;
    if !open && (!sample.should_render() || cx.reduce_motion()) {
        return None;
    }
    let panel = s.surface(sample.progress, offset, w, cx);
    cx.global_mut::<Menus>().0.insert(id, s);
    Some(panel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    use gpui_kit::test::{TestEventExt, TestWindowExt};
    use std::time::Duration;
    struct Fixture(Rc<Cell<usize>>, FocusHandle);
    impl Render for Fixture {
        fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let count = self.0.clone();
            div()
                .id("fixture")
                .track_focus(&self.1)
                .size_full()
                .relative()
                .child(
                    div()
                        .size_full()
                        .id("outer")
                        .context_menu(|m, _, _| m.item(OneAsrMenuItem::new("outer")))
                        .child(
                            div()
                                .id("row")
                                .test_support()
                                .absolute()
                                .right_0()
                                .bottom_0()
                                .size(px(20.))
                                .context_menu(move |m, _, _| {
                                    let count = count.clone();
                                    m.item(OneAsrMenuItem::new("first").checked(true))
                                        .item(OneAsrMenuItem::separator())
                                        .item(OneAsrMenuItem::new("disabled").disabled(true))
                                        .item(
                                            OneAsrMenuItem::new("last").danger().on_click(
                                                move |_, _, _| count.set(count.get() + 1),
                                            ),
                                        )
                                }),
                        ),
                )
                .child(
                    div().absolute().top_0().left_0().child(
                        crate::ui::btn::ghost("drop")
                            .label("drop")
                            .dropdown_menu(|m, _, _| {
                                (1..24).fold(
                                    m.max_h(px(120.)).item(OneAsrMenuItem::new("dropdown")),
                                    |m, i| m.item(OneAsrMenuItem::new(i.to_string())),
                                )
                            }),
                    ),
                )
                .children(layer(w, cx))
        }
    }
    fn fixture(cx: &mut TestAppContext) -> WindowHandle<Fixture> {
        cx.update(gpui_kit::init);
        cx.update(crate::design::theme::init);
        let handle = cx.open_window(size(px(480.), px(320.)), |w, cx| {
            let focus = cx.focus_handle();
            focus.focus(w, cx);
            Fixture(Default::default(), focus)
        });
        cx.run_until_parked();
        handle
    }
    fn advance(cx: &mut TestAppContext, h: WindowHandle<Fixture>, d: Duration) {
        cx.executor().advance_clock(d);
        cx.update_window(h.into(), |_, w, cx| {
            w.simulate_next_frame(cx);
            w.render_frame(cx)
        })
        .unwrap();
        cx.run_until_parked();
    }
    #[gpui_kit::test]
    fn nested_menu_keyboard_and_replacement(cx: &mut TestAppContext) {
        let h = fixture(cx);
        let (count, focus) = h.update(cx, |v, _, _| (v.0.clone(), v.1.clone())).unwrap();
        cx.update_window(h.into(), |_, w, cx| {
            w.right_click("row", cx);
            let panel = w.find("popup-menu");
            assert_eq!(panel.role(), Some(Role::Menu));
            assert!(
                panel.bounds().right() <= px(472.) && panel.bounds().bottom() <= px(312.),
                "{:?}",
                panel.bounds()
            );
            assert!(current(w, cx).unwrap().focus.is_focused(w));
            assert_eq!(
                w.within("popup-menu").find_by_label("last").role(),
                Some(Role::MenuItem)
            );
            assert_eq!(
                w.within("popup-menu").find_by_label("disabled").disabled(),
                Some(true)
            );
            for (k, ix) in [("down", 0), ("down", 3), ("down", 0), ("up", 3)] {
                w.within("popup-menu").press(k, cx);
                assert_eq!(current(w, cx).unwrap().selected, Some(ix));
            }
            w.within("popup-menu").press("enter", cx);
            assert_eq!(count.get(), 1);
            assert!(focus.is_focused(w));
            assert!(w.try_find("popup-menu").is_none());
            w.right_click("row", cx);
            w.click("drop", cx);
            assert_eq!(current(w, cx).unwrap().menu.items[0].label, "dropdown");
            w.within("popup-menu").press("escape", cx);
            assert!(w.try_find("popup-menu").is_none());
        })
        .unwrap();
    }
    #[gpui_kit::test]
    fn scrolling_dropdown_and_outside_click(cx: &mut TestAppContext) {
        let h = fixture(cx);
        cx.update_window(h.into(), |_, w, cx| {
            w.click("drop", cx);
            w.within("popup-menu").press("up", cx);
            let panel = w.find("popup-menu").bounds();
            assert!(panel.size.height <= px(120.));
            let last = w.within("popup-menu").find_by_label("23").bounds();
            assert!(current(w, cx).unwrap().scroll.offset().y < px(-500.));
            assert!(
                panel.contains(&last.center()),
                "panel={panel:?}, last={last:?}"
            );
            w.within("popup-menu").press("space", cx);
            assert!(w.try_find("popup-menu").is_none());
            w.click("drop", cx);
            let outside = point(px(300.), px(250.));
            w.pointer_down(outside, MouseButton::Left, cx);
            w.pointer_up(outside, MouseButton::Left, cx);
            w.render_frame(cx);
            assert!(w.try_find("popup-menu").is_none());
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn menu_pill_motion(cx: &mut TestAppContext) {
        let h = fixture(cx);
        cx.update_window(h.into(), |_, w, cx| w.right_click("row", cx))
            .unwrap();
        advance(cx, h, Duration::from_secs(1));
        let distance = cx
            .update_window(h.into(), |_, w, cx| {
                let first = w.within("popup-menu").find_by_label("first").bounds();
                let last = w.within("popup-menu").find_by_label("last").bounds();
                w.pointer_move(last.center(), None, cx);
                w.render_frame(cx);
                let d = last.top() - first.top();
                assert_eq!(
                    current(w, cx).unwrap().pill,
                    Some((d, last.size.height, ink(cx).danger_soft))
                );
                w.pointer_move(first.center(), None, cx);
                w.render_frame(cx);
                d
            })
            .unwrap();
        advance(cx, h, motion::DUR_EXIT / 2);
        cx.update_window(h.into(), |_, w, cx| {
            let (y, _, tint) = current(w, cx).unwrap().pill.unwrap();
            assert!(y > px(0.) && y < distance, "y={y:?}");
            assert_ne!(tint, ink(cx).danger_soft);
            assert_ne!(tint, ink(cx).hover);
        })
        .unwrap();
        advance(cx, h, Duration::from_secs(1));
        cx.update_window(h.into(), |_, w, cx| {
            let (y, _, tint) = current(w, cx).unwrap().pill.unwrap();
            assert_eq!((y, tint), (px(0.), ink(cx).hover));
            assert_eq!(w.simulate_next_frame(cx), 0);
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn menu_exit_lifecycle(cx: &mut TestAppContext) {
        let h = fixture(cx);
        cx.update_window(h.into(), |_, w, cx| w.right_click("row", cx))
            .unwrap();
        advance(cx, h, Duration::from_secs(1));
        cx.update_window(h.into(), |_, w, cx| {
            w.within("popup-menu").press("escape", cx);
            assert!(w.try_find("popup-menu").is_none());
            assert_ne!(w.find("popup-menu-exiting").role(), Some(Role::Menu));
        })
        .unwrap();
        advance(cx, h, motion::DUR_EXIT / 2);
        cx.update_window(h.into(), |_, w, _| {
            assert!(w.try_find("popup-menu-exiting").is_some())
        })
        .unwrap();
        advance(cx, h, motion::DUR_EXIT / 2);
        cx.update_window(h.into(), |_, w, cx| {
            assert!(w.try_find("popup-menu-exiting").is_none());
            assert_eq!(w.simulate_next_frame(cx), 0);
            cx.set_reduce_motion(true);
            w.right_click("row", cx);
            w.within("popup-menu").press("escape", cx);
            assert!(w.try_find("popup-menu-exiting").is_none());
            assert_eq!(w.simulate_next_frame(cx), 0);
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn short_menu_hovering_last_item_never_overflows_or_shows_scrollbar(cx: &mut TestAppContext) {
        let h = fixture(cx);
        cx.update_window(h.into(), |_, w, cx| w.right_click("row", cx))
            .unwrap();
        advance(cx, h, Duration::from_secs(1));
        cx.update_window(h.into(), |_, w, cx| {
            let first = w.within("popup-menu").find_by_label("first").bounds();
            let last = w.within("popup-menu").find_by_label("last").bounds();
            w.pointer_move(first.center(), None, cx);
            w.render_frame(cx);
            w.pointer_move(last.center(), None, cx);
            w.render_frame(cx);
        })
        .unwrap();
        // 扫描弹簧过冲窗口：胶囊短暂滑过最后一项底沿时，短菜单绝不能溢出或挂出滚动条。
        let mut saw_overshoot = false;
        let last_top = cx
            .update_window(h.into(), |_, w, _| {
                let first = w.within("popup-menu").find_by_label("first").bounds();
                let last = w.within("popup-menu").find_by_label("last").bounds();
                last.top() - first.top()
            })
            .unwrap();
        for _ in 0..8 {
            advance(cx, h, motion::DUR_EXIT / 4);
            cx.update_window(h.into(), |_, w, cx| {
                let s = current(w, cx).unwrap();
                if s.pill.is_some_and(|(y, _, _)| y > last_top) {
                    saw_overshoot = true;
                }
                assert_eq!(
                    s.scroll.max_offset().y,
                    px(0.),
                    "短菜单的高亮胶囊过冲不该撑大滚动内容高度"
                );
                assert!(!s.scrollbar_mounted, "未溢出的短菜单不该挂载滚动条");
            })
            .unwrap();
        }
        assert!(saw_overshoot, "测试必须真的命中弹簧过冲帧");

        // 长菜单溢出时，滚动条必须挂载且产生可滚动余量。
        cx.update_window(h.into(), |_, w, cx| {
            w.click("drop", cx);
            w.render_frame(cx);
            let s = current(w, cx).unwrap();
            assert!(s.scrollbar_mounted, "溢出的长菜单必须挂载滚动条");
            assert!(s.scroll.max_offset().y > px(0.));
        })
        .unwrap();
    }
}

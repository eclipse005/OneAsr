//! 菜单由窗口根节点绘制，触发它的虚拟列表行可以随时回收。
use super::{MenuHandler, btn::OneAsrButton};
use crate::design::tokens::{radius, size, space};
use crate::design::{ink, motion};
use gpui_kit::base::{A11yDisabledExt, Scrollbar, ScrollbarMode};
use gpui_kit::{
    base::motion::{Transition, spring, transition},
    component::{ActiveTheme, Icon, IconName, Selectable},
    prelude::FluentBuilder,
    *,
};
use std::{cell::Cell, collections::HashMap, rc::Rc};

/// 菜单行高走控件字段令牌。估算高度必须和行的 `.h` 用同一个值，
/// 否则短菜单会被算成可滚动。
const MENU_ROW_H: f32 = size::CONTROL_FIELD;
/// 面板上下内边距 4+4 加边框 1+1。这是裁切余量，不是滚动条槽。
const MENU_CHROME_Y: f32 = 10.0;

type CancelHandler = Rc<dyn Fn(&mut Window, &mut App)>;
type TrailingRenderer = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;
type LiveCheckedFn = Rc<dyn Fn(&App) -> bool>;
type LiveFamilyFn = Rc<dyn Fn(&App) -> Option<SharedString>>;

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
    detail: Option<(Option<SharedString>, SharedString)>,
    tooltip: Option<SharedString>,
    shortcut: Option<SharedString>,
    chord: Option<crate::keymap::KeyChord>,
    icon: Option<Icon>,
    swatch: Option<oneasr_core::subtitle::styled::AssStyle>,
    trailing: Option<TrailingRenderer>,
    live_checked: Option<LiveCheckedFn>,
    live_preview_family: Option<LiveFamilyFn>,
    keep_open: bool,
    checked: bool,
    disabled: bool,
    danger: bool,
    separator: bool,
    handler: Option<MenuHandler>,
    submenu: Option<Rc<OneAsrMenu>>,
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
    /// 在菜单文字前展示字幕样式缩略块，与设置页和预设列表共用同一视觉。
    pub fn swatch(mut self, style: oneasr_core::subtitle::styled::AssStyle) -> Self {
        self.swatch = Some(style);
        self
    }
    /// 同时设置右侧快捷键显示与菜单打开时的按键直达触发。
    pub fn shortcut_chord(mut self, chord: crate::keymap::KeyChord) -> Self {
        let label = chord.format_for(crate::i18n::ShortcutPlatform::current());
        self.shortcut = Some(label.into());
        self.chord = Some(chord);
        self
    }
    /// 字体菜单在名称下显示适用语言，只有名称采用预览字体。
    pub fn font_preview(mut self, family: SharedString, languages: SharedString) -> Self {
        self.detail = Some((Some(family), languages));
        self
    }
    /// 未下载内置字体保留同一两行几何与语言说明，但标题用界面默认字体显示。
    pub fn font_meta(mut self, languages: SharedString) -> Self {
        self.detail = Some((None, languages));
        self
    }
    /// 右侧动态尾槽（用于内置字体下载图标/圆环进度/就绪对勾，每帧读取最新状态）。
    pub fn trailing(
        mut self,
        render: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        self.trailing = Some(Rc::new(render));
        self
    }
    /// 点击此项时不自动关闭菜单（如触发字体下载时保留下拉展示圆圈进度）。
    pub fn keep_open(mut self, keep: bool) -> Self {
        self.keep_open = keep;
        self
    }
    /// 菜单保持展开期间动态读取选中态（如字体下载完自动应用后高亮迁移）。
    pub fn live_checked(mut self, check: impl Fn(&App) -> bool + 'static) -> Self {
        self.live_checked = Some(Rc::new(check));
        self
    }
    /// 菜单保持展开期间动态读取预览字体家族（如字体热注册完成后立即切真字形）。
    pub fn live_preview_family(
        mut self,
        family: impl Fn(&App) -> Option<SharedString> + 'static,
    ) -> Self {
        self.live_preview_family = Some(Rc::new(family));
        self
    }
    /// 为菜单项挂上悬停提示与可达说明（若已设 `font_preview`，保留其语言说明作可达描述）。
    pub fn tooltip(mut self, text: impl Into<SharedString>) -> Self {
        self.tooltip = Some(text.into());
        self
    }

    fn row_height(&self) -> Pixels {
        px(if self.detail.is_some() {
            46.
        } else {
            MENU_ROW_H
        })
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
    #[cfg(test)]
    pub(crate) fn item_label_and_shortcut(&self) -> Vec<(String, Option<String>)> {
        self.items
            .iter()
            .map(|item| {
                (
                    item.label.to_string(),
                    item.shortcut.as_ref().map(ToString::to_string),
                )
            })
            .collect()
    }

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
        item.submenu = Some(Rc::new(build(Self::default(), w, cx)));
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
    fn last(&self) -> Option<usize> {
        (0..self.items.len())
            .rev()
            .find(|&i| !self.items[i].disabled)
    }
}

struct MenuPane {
    menu: Rc<OneAsrMenu>,
    selected: Option<usize>,
    rows: Rc<Cell<Vec<Bounds<Pixels>>>>,
    panel_bounds: Rc<Cell<Bounds<Pixels>>>,
    scroll: ScrollHandle,
    pill: Option<(Pixels, Pixels, Hsla)>,
    scrollbar_mounted: bool,
    generation: usize,
}

impl MenuPane {
    fn new(menu: Rc<OneAsrMenu>) -> Self {
        Self {
            menu,
            selected: None,
            rows: Default::default(),
            panel_bounds: Rc::new(Cell::new(Bounds::default())),
            scroll: ScrollHandle::new(),
            pill: None,
            scrollbar_mounted: false,
            generation: next_generation(),
        }
    }

    fn row_bounds(&self, ix: usize) -> Option<Bounds<Pixels>> {
        let rows = self.rows.take();
        let out = rows.get(ix).copied();
        self.rows.set(rows);
        out
    }

    /// 尚无量测时的初始宽度估算：按最长标签与快捷键列粗算，
    /// 免得带长快捷键的子菜单在首帧按过窄宽度判方向、到下一帧才翻面。
    fn initial_width_estimate(&self) -> Pixels {
        let longest = self
            .menu
            .items
            .iter()
            .filter(|i| !i.separator)
            .map(|i| {
                let label_w = i.label.chars().count() as f32 * 13.0 + 56.0;
                match &i.shortcut {
                    Some(shortcut) => label_w + space::S3 + shortcut.chars().count() as f32 * 12.0,
                    None => label_w,
                }
            })
            .fold(0.0_f32, |acc, w| acc.max(w));
        px(longest)
    }

    fn highlight(&mut self, active: bool, w: &mut Window, cx: &mut App) -> Option<Div> {
        if active {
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
                .rounded(px(radius::CONTROL))
                .bg(color)
        })
    }

    fn render_panel(
        &mut self,
        is_submenu: bool,
        active: bool,
        opacity: f32,
        max_size: Size<Pixels>,
        w: &mut Window,
        cx: &mut App,
    ) -> Div {
        let palette = ink(cx);
        let width = max_size.width;
        let height = max_size.height;
        let limit =
            (self.menu.max_height.unwrap_or(height).min(height) - px(MENU_CHROME_Y)).max(px(1.));
        let rows = self.rows.clone();
        let scroll = self.scroll.clone();
        let count = self.menu.items.len();
        let has_icons = self.menu.items.iter().any(|i| i.icon.is_some());
        let estimated_h: Pixels = self
            .menu
            .items
            .iter()
            .map(|item| {
                if item.separator {
                    px(9.)
                } else {
                    item.row_height()
                }
            })
            .fold(px(0.), |acc, h| acc + h);
        let scrollable = estimated_h > limit;
        self.scrollbar_mounted = active && scrollable;
        let mut list = div()
            .relative()
            .flex()
            .flex_col()
            .when(scrollable, |d| d.pr(px(size::SCROLLBAR_GUTTER)))
            // 用完整内容高度的裁切层兜住高亮胶囊：弹簧滑向首尾项过冲时不会撑大滚动
            // 内容高度，也不会让未溢出的短菜单闪出滚动条。不能用 `inset_0()`：
            // 当 `list` 自身挂着 `.max_h(limit).overflow_y_scroll()` 时，`inset_0()`
            // 只有视口那么高，滚到视口底沿以下的条目（如长字体列表）胶囊会被裁掉。
            .child(
                div()
                    .id(if is_submenu {
                        "submenu-pill-clip"
                    } else {
                        "menu-pill-clip"
                    })
                    .test_support()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(estimated_h)
                    .overflow_hidden()
                    .children(self.highlight(active, w, cx)),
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
            let is_checked = item
                .live_checked
                .as_ref()
                .map_or(item.checked, |check| check(cx));
            let mut row = div()
                .flex_none()
                .flex()
                .items_center()
                .h(item.row_height())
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
                .when_some(item.swatch.as_ref(), |r, style| {
                    r.child(
                        div()
                            .flex_none()
                            .child(crate::ui::subtitle_style::preset_swatch(style)),
                    )
                })
                .when(is_checked && item.trailing.is_some(), |r| {
                    r.rounded(px(radius::CONTROL))
                        .bg(palette.accent_soft.alpha(0.55))
                })
                .map(|row| {
                    if let Some((family, languages)) = &item.detail {
                        let resolved_family = item
                            .live_preview_family
                            .as_ref()
                            .and_then(|resolve| resolve(cx))
                            .or_else(|| family.clone());
                        let title = div()
                            .truncate()
                            .text_size(px(14.))
                            .line_height(px(19.))
                            .when_some(resolved_family, |d, fam| d.font_family(fam))
                            .child(item.label.clone());
                        row.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(title)
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(11.))
                                        .line_height(px(15.))
                                        .text_color(palette.muted)
                                        .child(languages.clone()),
                                ),
                        )
                    } else {
                        row.child(div().flex_1().truncate().child(item.label.clone()))
                    }
                });
            if let Some(shortcut) = &item.shortcut {
                row = row.child(
                    div()
                        .id(("menu-shortcut", ix))
                        .test_support()
                        .flex_none()
                        .pl(px(space::S3))
                        .whitespace_nowrap()
                        .text_size(px(12.))
                        .font_features(crate::design::tabular())
                        .text_color(if item.disabled {
                            palette.faint.alpha(0.6)
                        } else {
                            palette.faint
                        })
                        .child(shortcut.clone()),
                );
            }
            if let Some(trailing) = &item.trailing {
                row = row.child(trailing(w, cx));
            } else if is_checked || item.submenu.is_some() {
                row = row.child(
                    Icon::new(if is_checked {
                        IconName::Check
                    } else {
                        IconName::ChevronRight
                    })
                    .size(px(14.)),
                );
            }
            if active {
                let row_id = if is_submenu {
                    ("submenu-row", ix)
                } else {
                    ("menu-row", ix)
                };
                list = list.child(
                    row.id(row_id)
                        .test_support()
                        .role(Role::MenuItem)
                        .aria_label(item.label.clone())
                        .when_some(item.detail.as_ref(), |r, (_, languages)| {
                            r.aria_description(languages.clone())
                        })
                        .when_some(item.tooltip.clone(), |r, tip| {
                            r.when(item.detail.is_none(), |r| r.aria_description(tip.clone()))
                                .tooltip(move |window, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(tip.clone())
                                        .build(window, cx)
                                })
                        })
                        .when(is_checked, |r| r.aria_toggled(accesskit::Toggled::True))
                        .when(!item.disabled, |r| {
                            r.on_mouse_move(move |_, w, cx| {
                                if is_submenu {
                                    hover_submenu_item(ix, w, cx);
                                } else {
                                    hover_root_item(ix, w, cx);
                                }
                            })
                            .on_click(move |e, w, cx| {
                                cx.stop_propagation();
                                if is_submenu {
                                    activate_submenu(ix, e, w, cx);
                                } else {
                                    activate_root(ix, e, w, cx);
                                }
                            })
                        })
                        .a11y_disabled(item.disabled),
                );
            } else {
                list = list.child(row)
            }
        }
        let panel_bounds = self.panel_bounds.clone();
        let panel = div()
            .relative()
            .min_w(self.menu.min_width.max(px(180.)).min(width))
            .max_w(width)
            .p(px(4.))
            .rounded(px(radius::CARD))
            .bg(palette.surface)
            .border_1()
            .border_color(palette.border)
            .shadow_lg()
            .opacity(opacity)
            .child(
                canvas(move |b, _, _| panel_bounds.set(b), |_, _, _, _| {})
                    .absolute()
                    .inset_0()
                    .size_full(),
            );
        if active {
            let scroll_id = if is_submenu {
                "submenu-scroll"
            } else {
                "menu-scroll"
            };
            let bar_id = if is_submenu {
                "submenu-scrollbar"
            } else {
                "menu-scrollbar"
            };
            panel.child(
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
                        .id(scroll_id)
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll),
                    )
                    .when(scrollable, |d| {
                        d.child(
                            Scrollbar::vertical(&self.scroll)
                                .id(bar_id)
                                .mode(ScrollbarMode::Always),
                        )
                    }),
            )
        } else {
            panel.child(
                div()
                    .max_h(limit)
                    .overflow_hidden()
                    .child(list.top(self.scroll.offset().y)),
            )
        }
    }
}

struct SubmenuPane {
    owner_ix: usize,
    anchor_bounds: Bounds<Pixels>,
    open: bool,
    focused: bool,
    pane: MenuPane,
    /// 展开态每帧刷新的翻边方向；退场期间冻结沿用，防窗口缩放翻边导致退场方向跳变。
    last_flip_left: bool,
}

#[derive(Default)]
struct Menus(HashMap<WindowId, Session>);
impl Global for Menus {}
struct Session {
    root: MenuPane,
    submenu: Option<SubmenuPane>,
    trigger: Option<ElementId>,
    bounds: Bounds<Pixels>,
    anchor: Anchor,
    focus: FocusHandle,
    restore: Option<FocusHandle>,
    open: bool,
    /// 被其它浮层程序性关闭时暂存的焦点归还目标（交给 layer 在 Render 里用窗口归还）。
    pending_restore: Option<Option<FocusHandle>>,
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
    // 不看 `s.open`：旧菜单刚被 close_all 关掉但还没走 layer() 归还焦点时，
    // 它的会话仍持有窗口焦点，同帧重开必须继承原归还目标；
    // 若旧菜单已不再持有焦点（用户已把焦点移到别处或已归还），取窗口当前焦点，绝不抢回。
    let restore = cx
        .try_global::<Menus>()
        .and_then(|m| m.0.get(&w.window_handle().window_id()))
        .map(|s| {
            if s.focus.is_focused(w) {
                s.pending_restore
                    .clone()
                    .unwrap_or_else(|| s.restore.clone())
            } else {
                w.focused(cx)
            }
        })
        .unwrap_or_else(|| w.focused(cx));
    focus.focus(w, cx);
    cx.global_mut::<Menus>().0.insert(
        w.window_handle().window_id(),
        Session {
            root: MenuPane::new(Rc::new(menu)),
            submenu: None,
            trigger,
            bounds,
            anchor,
            focus,
            restore,
            open: true,
            pending_restore: None,
        },
    );
    w.refresh();
}

pub(crate) fn is_open(w: &Window, cx: &App) -> bool {
    current(w, cx).is_some()
}

/// 别的浮层（引擎浮层 / 语言下拉）打开时，把窗口菜单清掉（同为互斥浮层）。
/// 只改全局会话的开关，不在这里重入窗口；下一帧 layer 负责退场与还焦点。
pub(crate) fn close_all(cx: &mut App) {
    if !cx.has_global::<Menus>() {
        return;
    }
    for s in cx.global_mut::<Menus>().0.values_mut() {
        if s.open {
            s.open = false;
            s.pending_restore = Some(s.restore.clone());
            if let Some(sub) = s.submenu.as_mut() {
                sub.open = false;
                sub.focused = false;
            }
        }
    }
}
fn cancel(w: &mut Window, cx: &mut App) {
    let handler = current(w, cx).and_then(|s| s.root.menu.cancel.clone());
    close(w, cx);
    if let Some(handler) = handler {
        handler(w, cx)
    }
}

fn close(w: &mut Window, cx: &mut App) {
    let Some(s) = current(w, cx) else { return };
    let focused = s.focus.is_focused(w);
    let restore = s.restore.clone();
    change(w, cx, |s| {
        s.open = false;
        if let Some(sub) = s.submenu.as_mut() {
            sub.open = false;
            sub.focused = false;
        }
    });
    if focused {
        if let Some(f) = restore {
            f.focus(w, cx)
        } else {
            w.blur(cx)
        }
    }
}

fn open_submenu_for(s: &mut Session, ix: usize, focus_first: bool) {
    let Some(child) = s.root.menu.items.get(ix).and_then(|i| i.submenu.clone()) else {
        return;
    };
    let anchor_bounds = s
        .root
        .row_bounds(ix)
        .or_else(|| s.root.scroll.bounds_for_item(ix + 1))
        .unwrap_or(s.root.panel_bounds.get());
    if let Some(sub) = s.submenu.as_mut()
        && sub.open
        && sub.owner_ix == ix
    {
        sub.anchor_bounds = anchor_bounds;
        if focus_first {
            sub.focused = true;
            if sub.pane.selected.is_none() {
                sub.pane.selected = sub.pane.menu.next(None, true);
            }
        }
        return;
    }
    let mut pane = MenuPane::new(child);
    if focus_first {
        pane.selected = pane.menu.next(None, true);
    }
    s.submenu = Some(SubmenuPane {
        owner_ix: ix,
        anchor_bounds,
        open: true,
        focused: focus_first,
        pane,
        last_flip_left: false,
    });
}

fn hover_root_item(ix: usize, w: &mut Window, cx: &mut App) {
    let Some(s) = current(w, cx) else { return };
    let is_sub_trigger = s
        .root
        .menu
        .items
        .get(ix)
        .is_some_and(|i| i.submenu.is_some());
    let sub_matches = s
        .submenu
        .as_ref()
        .is_some_and(|sub| sub.open && sub.owner_ix == ix);
    let sub_needs_close = !is_sub_trigger && s.submenu.as_ref().is_some_and(|sub| sub.open);
    let sub_focused = s.submenu.as_ref().is_some_and(|sub| sub.focused);
    if s.root.selected == Some(ix)
        && (!is_sub_trigger || sub_matches)
        && !sub_needs_close
        && !sub_focused
    {
        return;
    }
    change(w, cx, |s| {
        s.root.selected = Some(ix);
        if is_sub_trigger {
            open_submenu_for(s, ix, false);
            if let Some(sub) = s.submenu.as_mut() {
                sub.focused = false;
            }
        } else if let Some(sub) = s.submenu.as_mut() {
            sub.open = false;
            sub.focused = false;
        }
    });
}

fn hover_submenu_item(ix: usize, w: &mut Window, cx: &mut App) {
    let Some(s) = current(w, cx) else { return };
    let Some(sub) = s.submenu.as_ref().filter(|sub| sub.open) else {
        return;
    };
    if sub.pane.selected == Some(ix) && sub.focused && s.root.selected == Some(sub.owner_ix) {
        return;
    }
    change(w, cx, |s| {
        if let Some(sub) = s.submenu.as_mut().filter(|sub| sub.open) {
            s.root.selected = Some(sub.owner_ix);
            sub.focused = true;
            sub.pane.selected = Some(ix);
        }
    });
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

fn activate_root(ix: usize, event: &ClickEvent, w: &mut Window, cx: &mut App) {
    let Some(s) = current(w, cx) else { return };
    let Some(item) = s.root.menu.items.get(ix).filter(|i| !i.disabled) else {
        return;
    };
    if item.submenu.is_some() {
        change(w, cx, |s| {
            s.root.selected = Some(ix);
            open_submenu_for(s, ix, true);
        });
        return;
    }
    let handler = item.handler.clone();
    let keep_open = item.keep_open;
    if !keep_open {
        close(w, cx);
    }
    if let Some(handler) = handler {
        handler(event, w, cx)
    }
}

fn activate_submenu(ix: usize, event: &ClickEvent, w: &mut Window, cx: &mut App) {
    let Some(s) = current(w, cx) else { return };
    let Some(sub) = s.submenu.as_ref().filter(|sub| sub.open) else {
        return;
    };
    let Some(item) = sub.pane.menu.items.get(ix).filter(|i| !i.disabled) else {
        return;
    };
    let handler = item.handler.clone();
    let keep_open = item.keep_open;
    if !keep_open {
        close(w, cx);
    }
    if let Some(handler) = handler {
        handler(event, w, cx)
    }
}

fn key(ev: &KeyDownEvent, w: &mut Window, cx: &mut App) {
    let Some(s) = current(w, cx) else { return };
    let sub_focused = s
        .submenu
        .as_ref()
        .is_some_and(|sub| sub.open && sub.focused);
    let key = ev.keystroke.key.as_str();
    let mods = &ev.keystroke.modifiers;
    let plain_nav = !mods.control && !mods.platform && !mods.alt && !mods.shift;
    match key {
        "escape" => {
            cancel(w, cx);
            cx.stop_propagation();
            return;
        }
        "tab" if plain_nav => {
            close(w, cx);
            cx.stop_propagation();
            return;
        }
        "home" | "end" if plain_nav => {
            let first = key == "home";
            change(w, cx, |s| {
                if let Some(sub) = s.submenu.as_mut().filter(|sub| sub.open && sub.focused) {
                    sub.pane.selected = if first {
                        sub.pane.menu.next(None, true)
                    } else {
                        sub.pane.menu.last()
                    };
                    if let Some(ix) = sub.pane.selected {
                        sub.pane.scroll.scroll_to_item(ix + 1);
                    }
                } else {
                    s.root.selected = if first {
                        s.root.menu.next(None, true)
                    } else {
                        s.root.menu.last()
                    };
                    if let Some(ix) = s.root.selected {
                        s.root.scroll.scroll_to_item(ix + 1);
                        if s.submenu
                            .as_ref()
                            .is_some_and(|sub| sub.open && sub.owner_ix != ix)
                            && let Some(sub) = s.submenu.as_mut()
                        {
                            sub.open = false;
                            sub.focused = false;
                        }
                    }
                }
            });
            cx.stop_propagation();
            return;
        }
        "up" | "down" | "arrowup" | "arrowdown" if plain_nav => {
            let down = key.ends_with("down");
            change(w, cx, |s| {
                if let Some(sub) = s.submenu.as_mut().filter(|sub| sub.open && sub.focused) {
                    sub.pane.selected = sub.pane.menu.next(sub.pane.selected, down);
                    if let Some(ix) = sub.pane.selected {
                        sub.pane.scroll.scroll_to_item(ix + 1);
                    }
                } else {
                    s.root.selected = s.root.menu.next(s.root.selected, down);
                    if let Some(ix) = s.root.selected {
                        s.root.scroll.scroll_to_item(ix + 1);
                        if s.submenu
                            .as_ref()
                            .is_some_and(|sub| sub.open && sub.owner_ix != ix)
                            && let Some(sub) = s.submenu.as_mut()
                        {
                            sub.open = false;
                            sub.focused = false;
                        }
                    }
                }
            });
            cx.stop_propagation();
            return;
        }
        "left" | "arrowleft" if sub_focused && plain_nav => {
            change(w, cx, |s| {
                if let Some(sub) = s.submenu.as_mut() {
                    sub.open = false;
                    sub.focused = false;
                }
            });
            cx.stop_propagation();
            return;
        }
        "right" | "arrowright" if !sub_focused && plain_nav => {
            if let Some(ix) = s.root.selected
                && s.root.menu.items[ix].submenu.is_some()
            {
                change(w, cx, |s| open_submenu_for(s, ix, true));
                cx.stop_propagation();
                return;
            }
        }
        "enter" | "space" if plain_nav => {
            let button = if key == "space" {
                KeyboardButton::Space
            } else {
                KeyboardButton::Enter
            };
            if sub_focused {
                if let Some(sub) = s.submenu.as_ref()
                    && let Some(ix) = sub.pane.selected
                {
                    let bounds = sub.pane.scroll.bounds_for_item(ix + 1).unwrap_or_default();
                    activate_submenu(
                        ix,
                        &ClickEvent::Keyboard(KeyboardClickEvent { button, bounds }),
                        w,
                        cx,
                    );
                    cx.stop_propagation();
                    return;
                }
            } else if let Some(ix) = s.root.selected {
                let bounds = s.root.scroll.bounds_for_item(ix + 1).unwrap_or_default();
                activate_root(
                    ix,
                    &ClickEvent::Keyboard(KeyboardClickEvent { button, bounds }),
                    w,
                    cx,
                );
                cx.stop_propagation();
                return;
            }
        }
        _ => {}
    }

    // 菜单打开时按下某个菜单项自身的快捷键（例如 Ctrl+C、Delete、Shift+End）：
    // 直接关闭菜单并执行对应动作，不用先点空白关闭再按第二次。
    let matched_sub = sub_focused.then(|| {
        s.submenu.as_ref().and_then(|sub| {
            let ix = sub.pane.menu.items.iter().position(|item| {
                !item.disabled
                    && item.submenu.is_none()
                    && item
                        .chord
                        .as_ref()
                        .is_some_and(|c| c.matches(&ev.keystroke))
            })?;
            let bounds = sub.pane.scroll.bounds_for_item(ix + 1).unwrap_or_default();
            Some((ix, bounds))
        })
    });
    if let Some(Some((ix, bounds))) = matched_sub {
        activate_submenu(
            ix,
            &ClickEvent::Keyboard(KeyboardClickEvent {
                button: KeyboardButton::Enter,
                bounds,
            }),
            w,
            cx,
        );
        cx.stop_propagation();
        return;
    }
    if !sub_focused
        && let Some(ix) = s.root.menu.items.iter().position(|item| {
            !item.disabled
                && item.submenu.is_none()
                && item
                    .chord
                    .as_ref()
                    .is_some_and(|c| c.matches(&ev.keystroke))
        })
    {
        let bounds = s.root.scroll.bounds_for_item(ix + 1).unwrap_or_default();
        activate_root(
            ix,
            &ClickEvent::Keyboard(KeyboardClickEvent {
                button: KeyboardButton::Enter,
                bounds,
            }),
            w,
            cx,
        );
        cx.stop_propagation();
    }
}

struct SurfaceMotion {
    opacity: f32,
    offset: Pixels,
    sub_opacity: f32,
    sub_slide_x: Pixels,
    render_submenu: bool,
}

impl Session {
    fn surface(&mut self, m: SurfaceMotion, w: &mut Window, cx: &mut App) -> Vec<AnyElement> {
        let margin = px(8.);
        let viewport = w.viewport_size();
        let max_size = size(
            (viewport.width - margin * 2.).max(px(1.)),
            (viewport.height - margin * 2.).max(px(1.)),
        );
        let width = max_size.width;
        let panel = self
            .root
            .render_panel(false, self.open, m.opacity, max_size, w, cx);
        let panel = if self.open {
            let trigger = self.trigger.as_ref().map(|_| self.bounds);
            let sub_bounds = self
                .submenu
                .as_ref()
                .filter(|sub| sub.open)
                .map(|sub| sub.pane.panel_bounds.clone());
            panel
                .id("popup-menu")
                .test_support()
                .role(Role::Menu)
                .occlude()
                .track_focus(&self.focus)
                .on_key_down(key)
                .on_mouse_down_out(move |e, w, cx| {
                    if let Some(bounds) = sub_bounds.as_ref()
                        && bounds.get().contains(&e.position)
                    {
                        return;
                    }
                    if e.button != MouseButton::Left
                        || !trigger.is_some_and(|b| b.contains(&e.position))
                    {
                        cancel(w, cx)
                    }
                })
                .into_any_element()
        } else {
            panel
                .id("popup-menu-exiting")
                .test_support()
                .into_any_element()
        };
        // Kit 仅越界时才应用 snap 边距。把安全区计入测量，贴边时也能留白。
        let inset = Bounds::new(point(px(0.), px(0.)), size(margin * 2., margin * 2.))
            .corner(self.anchor)
            - point(margin, margin);
        let gap = self.root.menu.anchor_gap.unwrap_or_else(|| {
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
        let mut out = vec![
            deferred(
                anchored()
                    .anchor(self.anchor)
                    .attach(self.bounds, self.anchor.other_side_along(Axis::Vertical))
                    .offset(inset + point(px(0.), m.offset + gap_y))
                    .snap_to_window()
                    .child(div().p(margin).child(panel)),
            )
            .with_priority(1000)
            .into_any_element(),
        ];

        if m.render_submenu
            && let Some(sub) = self.submenu.as_mut()
        {
            let parent_bounds = self.root.panel_bounds.get();
            let row_top = self
                .root
                .row_bounds(sub.owner_ix)
                .map(|b| b.top())
                .unwrap_or(sub.anchor_bounds.top());
            let measured_w = sub.pane.panel_bounds.get().size.width;
            let est_sub_w = if measured_w > px(0.) {
                measured_w
            } else {
                sub.pane.initial_width_estimate()
            }
            .max(sub.pane.menu.min_width)
            .max(px(180.))
            .min(width);
            let right_space =
                (viewport.width - margin - (parent_bounds.right() + px(4.))).max(px(0.));
            let left_space = ((parent_bounds.left() - px(4.)) - margin).max(px(0.));
            let computed_flip_left = right_space < est_sub_w && left_space >= right_space;
            let sub_active = self.open && sub.open;
            // 只在展开态更新方向；关闭那一帧起冻结在最后一次展开方向（与缩放同帧关闭也冻结）。
            let flip_left = if sub_active {
                sub.last_flip_left = computed_flip_left;
                computed_flip_left
            } else {
                sub.last_flip_left
            };
            let (sub_anchor, attach_x, slide_dir) = if flip_left {
                (Anchor::TopRight, parent_bounds.left() - px(4.), 1.0_f32)
            } else {
                (Anchor::TopLeft, parent_bounds.right() + px(4.), -1.0_f32)
            };
            // 顶部上移 5px（4px 内边距 + 1px 边框），让子菜单首行与父菜单触发行平齐。
            let attach = Bounds::new(
                point(attach_x, (row_top - px(5.)).max(margin)),
                size(px(0.), px(0.)),
            );
            let sub_inset = Bounds::new(point(px(0.), px(0.)), size(margin * 2., margin * 2.))
                .corner(sub_anchor)
                - point(margin, margin);
            let sub_panel = sub
                .pane
                .render_panel(true, sub_active, m.sub_opacity, max_size, w, cx);
            let sub_panel = if sub_active {
                sub_panel
                    .id("popup-submenu")
                    .test_support()
                    .role(Role::Menu)
                    .occlude()
                    .into_any_element()
            } else {
                sub_panel
                    .id("popup-submenu-exiting")
                    .test_support()
                    .into_any_element()
            };
            out.push(
                deferred(
                    anchored()
                        .anchor(sub_anchor)
                        .attach(attach, sub_anchor)
                        .offset(sub_inset + point(m.sub_slide_x * slide_dir, px(0.)))
                        .snap_to_window()
                        .child(div().p(margin).child(sub_panel)),
                )
                .with_priority(1001)
                .into_any_element(),
            );
        }
        out
    }
}

pub(super) fn layer(w: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let id = w.window_handle().window_id();
    let open = current(w, cx).is_some();
    let sub_open = current(w, cx).is_some_and(|s| s.submenu.as_ref().is_some_and(|sub| sub.open));
    let tokens = cx.theme().motion_tokens();
    let duration_fast = tokens.duration_fast;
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
    let sample = motion::presence_sample("window-menu", open, duration_fast, w, cx);
    let offset =
        motion::overlay_slide_offset("window-menu", open, sample.should_render(), slide, w, cx);
    let sub_sample = motion::presence_sample("window-submenu", sub_open, duration_fast, w, cx);
    let sub_slide = motion::overlay_slide_offset(
        "window-submenu",
        sub_open,
        sub_sample.should_render(),
        distance,
        w,
        cx,
    );
    if !cx.has_global::<Menus>() {
        return Vec::new();
    }
    let Some(mut s) = cx.global_mut::<Menus>().0.remove(&id) else {
        return Vec::new();
    };
    if let Some(restore) = s.pending_restore.take()
        && s.focus.is_focused(w)
    {
        if let Some(focus) = restore {
            focus.focus(w, cx)
        } else {
            w.blur(cx)
        }
    }
    if !open && (!sample.should_render() || cx.reduce_motion()) {
        return Vec::new();
    }
    let render_submenu = sub_open || (sub_sample.should_render() && !cx.reduce_motion());
    let panels = s.surface(
        SurfaceMotion {
            opacity: sample.progress,
            offset,
            sub_opacity: sub_sample.progress,
            sub_slide_x: sub_slide,
            render_submenu,
        },
        w,
        cx,
    );
    cx.global_mut::<Menus>().0.insert(id, s);
    panels
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    use gpui_kit::test::{TestEventExt, TestWindowExt};
    use std::time::Duration;
    struct Fixture(Rc<Cell<usize>>, Rc<Cell<usize>>, FocusHandle, FocusHandle);
    impl Render for Fixture {
        fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let count = self.0.clone();
            let sub_count = self.1.clone();
            div()
                .id("fixture")
                .track_focus(&self.2)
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
                                .context_menu(move |m, w, cx| {
                                    let count = count.clone();
                                    let sub_count = sub_count.clone();
                                    m.item(OneAsrMenuItem::new("first").checked(true))
                                        .submenu_with_icon(
                                            None,
                                            "langs",
                                            w,
                                            cx,
                                            move |sub, _, _| {
                                                let sub_count = sub_count.clone();
                                                sub.item(OneAsrMenuItem::new("zh").on_click(
                                                    move |_, _, _| {
                                                        sub_count.set(sub_count.get() + 1)
                                                    },
                                                ))
                                                .item(OneAsrMenuItem::new("en"))
                                            },
                                        )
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
                    div()
                        .id("left-row")
                        .test_support()
                        .absolute()
                        .left(px(12.))
                        .top(px(60.))
                        .size(px(20.))
                        .context_menu({
                            let sub_count = self.1.clone();
                            move |m, w, cx| {
                                let sub_count = sub_count.clone();
                                m.item(OneAsrMenuItem::new("first")).submenu_with_icon(
                                    None,
                                    "langs",
                                    w,
                                    cx,
                                    move |sub, _, _| {
                                        let sub_count = sub_count.clone();
                                        sub.item(OneAsrMenuItem::new("zh").on_click(
                                            move |_, _, _| sub_count.set(sub_count.get() + 1),
                                        ))
                                        .item(OneAsrMenuItem::new("en"))
                                    },
                                )
                            }
                        }),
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
                .child(
                    div()
                        .id("other-target")
                        .test_support()
                        .track_focus(&self.3)
                        .tab_index(0)
                        .absolute()
                        .left(px(40.))
                        .top(px(200.))
                        .size(px(20.)),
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
            let other = cx.focus_handle().tab_index(0).tab_stop(true);
            Fixture(Default::default(), Default::default(), focus, other)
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
        let (count, focus) = h.update(cx, |v, _, _| (v.0.clone(), v.2.clone())).unwrap();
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
            for (k, ix) in [
                ("down", 0),
                ("down", 1),
                ("down", 4),
                ("down", 0),
                ("up", 4),
            ] {
                w.within("popup-menu").press(k, cx);
                assert_eq!(current(w, cx).unwrap().root.selected, Some(ix));
            }
            w.within("popup-menu").press("enter", cx);
            assert_eq!(count.get(), 1);
            assert!(focus.is_focused(w));
            assert!(w.try_find("popup-menu").is_none());
            w.right_click("row", cx);
            w.click("drop", cx);
            assert_eq!(current(w, cx).unwrap().root.menu.items[0].label, "dropdown");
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
            assert!(current(w, cx).unwrap().root.scroll.offset().y < px(-500.));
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
                    current(w, cx).unwrap().root.pill,
                    Some((d, last.size.height, ink(cx).danger_soft))
                );
                w.pointer_move(first.center(), None, cx);
                w.render_frame(cx);
                d
            })
            .unwrap();
        advance(cx, h, motion::DUR_EXIT / 2);
        cx.update_window(h.into(), |_, w, cx| {
            let (y, _, tint) = current(w, cx).unwrap().root.pill.unwrap();
            assert!(y > px(0.) && y < distance, "y={y:?}");
            assert_ne!(tint, ink(cx).danger_soft);
            assert_ne!(tint, ink(cx).hover);
        })
        .unwrap();
        advance(cx, h, Duration::from_secs(1));
        cx.update_window(h.into(), |_, w, cx| {
            let (y, _, tint) = current(w, cx).unwrap().root.pill.unwrap();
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
                if s.root.pill.is_some_and(|(y, _, _)| y > last_top) {
                    saw_overshoot = true;
                }
                assert_eq!(
                    s.root.scroll.max_offset().y,
                    px(0.),
                    "短菜单的高亮胶囊过冲不该撑大滚动内容高度"
                );
                assert!(!s.root.scrollbar_mounted, "未溢出的短菜单不该挂载滚动条");
            })
            .unwrap();
        }
        assert!(saw_overshoot, "测试必须真的命中弹簧过冲帧");

        // 长菜单溢出时，滚动条必须挂载且产生可滚动余量。
        cx.update_window(h.into(), |_, w, cx| {
            w.click("drop", cx);
            w.render_frame(cx);
            let s = current(w, cx).unwrap();
            assert!(s.root.scrollbar_mounted, "溢出的长菜单必须挂载滚动条");
            assert!(s.root.scroll.max_offset().y > px(0.));
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn scrolling_menu_pill_clip_covers_items_below_viewport(cx: &mut TestAppContext) {
        let h = fixture(cx);
        cx.update_window(h.into(), |_, w, cx| {
            w.click("drop", cx);
            w.render_frame(cx);
            w.within("popup-menu").press("up", cx);
            w.render_frame(cx);
        })
        .unwrap();
        advance(cx, h, Duration::from_secs(1));
        cx.update_window(h.into(), |_, w, cx| {
            let (top, height, _) = current(w, cx)
                .unwrap()
                .root
                .pill
                .expect("滚到底部后最后一项必须有高亮胶囊");
            let clip = w.find("menu-pill-clip").bounds();
            let last = w.within("popup-menu").find_by_label("23").bounds();
            assert!(top > px(500.), "最后一项应在视口高度之外：top={top:?}");
            assert!(
                clip.size.height >= top + height,
                "高亮裁切层必须覆盖完整内容高度，否则滚出初始视口后的条目没有动效：clip_h={:?}, need={:?}",
                clip.size.height,
                top + height
            );
            assert!(
                clip.contains(&last.center()),
                "滚动到底部后高亮裁切层应覆盖末项中心：clip={clip:?}, last={last:?}"
            );
            // 悬停倒数第二项，确保胶囊目标跟着移动且仍在裁切层内。
            let prev = w.within("popup-menu").find_by_label("22").bounds();
            w.pointer_move(prev.center(), None, cx);
            w.render_frame(cx);
        })
        .unwrap();
        advance(cx, h, Duration::from_secs(1));
        cx.update_window(h.into(), |_, w, cx| {
            let (top, height, _) = current(w, cx).unwrap().root.pill.unwrap();
            let clip = w.find("menu-pill-clip").bounds();
            let prev = w.within("popup-menu").find_by_label("22").bounds();
            assert!(clip.size.height >= top + height);
            assert!(clip.contains(&prev.center()));
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn menu_row_height_follows_the_control_field_token(cx: &mut TestAppContext) {
        use crate::design::tokens::size;

        let h = fixture(cx);
        cx.update_window(h.into(), |_, w, cx| w.right_click("row", cx))
            .unwrap();
        advance(cx, h, Duration::from_secs(1));
        cx.update_window(h.into(), |_, w, _| {
            let row = w.within("popup-menu").find_by_label("first").bounds();
            assert_eq!(row.size.height, px(size::CONTROL_FIELD));
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn cascading_submenu_opens_on_hover_flips_and_clicks_without_cancelling(
        cx: &mut TestAppContext,
    ) {
        let h = fixture(cx);
        let sub_count = h.update(cx, |v, _, _| v.1.clone()).unwrap();

        // 1) 右侧空间充足时，悬停带 > 的子菜单项直接向右展开，留出 4px 间距，不替换父菜单。
        cx.update_window(h.into(), |_, w, cx| w.right_click("left-row", cx))
            .unwrap();
        advance(cx, h, Duration::from_secs(1));
        cx.update_window(h.into(), |_, w, cx| {
            let trigger = w.within("popup-menu").find_by_label("langs").bounds();
            w.pointer_move(trigger.center(), None, cx);
            w.render_frame(cx);
            assert!(w.try_find("popup-menu").is_some());
            assert!(w.try_find("popup-submenu").is_some());
        })
        .unwrap();
        advance(cx, h, Duration::from_secs(1));
        cx.update_window(h.into(), |_, w, cx| {
            let sub = w.find("popup-submenu").bounds();
            let parent = w.find("popup-menu").bounds();
            assert!(
                sub.left() >= parent.right() + px(3.),
                "右侧空间充足时子菜单应向右展开并留白：parent={parent:?}, sub={sub:?}"
            );
            assert!(sub.left() >= px(7.) && sub.right() <= px(473.), "{sub:?}");

            // 点选子菜单项不会被父菜单的 on_mouse_down_out 提前取消。
            let zh = w.within("popup-submenu").find_by_label("zh").bounds();
            w.pointer_move(zh.center(), None, cx);
            w.pointer_down(zh.center(), MouseButton::Left, cx);
            w.pointer_up(zh.center(), MouseButton::Left, cx);
            w.render_frame(cx);
            assert_eq!(sub_count.get(), 1);
            assert!(w.try_find("popup-menu").is_none());
            assert!(w.try_find("popup-submenu").is_none());
        })
        .unwrap();

        // 2) 贴在窗口右侧边缘时自动向左翻出，不越界也不重叠父菜单。
        cx.update_window(h.into(), |_, w, cx| w.right_click("row", cx))
            .unwrap();
        advance(cx, h, Duration::from_secs(1));
        cx.update_window(h.into(), |_, w, cx| {
            let trigger = w.within("popup-menu").find_by_label("langs").bounds();
            w.pointer_move(trigger.center(), None, cx);
            w.render_frame(cx);
            assert!(w.try_find("popup-menu").is_some());
            assert!(w.try_find("popup-submenu").is_some());
        })
        .unwrap();
        advance(cx, h, Duration::from_secs(1));
        cx.update_window(h.into(), |_, w, cx| {
            let sub = w.find("popup-submenu").bounds();
            let parent = w.find("popup-menu").bounds();
            assert!(
                sub.right() <= parent.left() - px(3.),
                "贴右边缘时子菜单应向左翻出并留白：parent={parent:?}, sub={sub:?}"
            );
            assert!(sub.left() >= px(7.) && sub.right() <= px(473.), "{sub:?}");

            let zh = w.within("popup-submenu").find_by_label("zh").bounds();
            w.pointer_move(zh.center(), None, cx);
            w.pointer_down(zh.center(), MouseButton::Left, cx);
            w.pointer_up(zh.center(), MouseButton::Left, cx);
            w.render_frame(cx);
            assert_eq!(sub_count.get(), 2);
            assert!(w.try_find("popup-menu").is_none());
            assert!(w.try_find("popup-submenu").is_none());
        })
        .unwrap();

        // 3) 键盘 → 进入子菜单，← 退回父菜单。
        cx.update_window(h.into(), |_, w, cx| {
            w.right_click("row", cx);
            w.render_frame(cx);
            w.within("popup-menu").press("down", cx);
            w.within("popup-menu").press("down", cx);
            w.within("popup-menu").press("right", cx);
            w.render_frame(cx);
            assert!(w.try_find("popup-submenu").is_some());
            assert_eq!(
                current(w, cx)
                    .unwrap()
                    .submenu
                    .as_ref()
                    .unwrap()
                    .pane
                    .selected,
                Some(0)
            );
            w.within("popup-menu").press("left", cx);
            w.render_frame(cx);
            assert!(w.try_find("popup-submenu").is_none());
            assert!(w.try_find("popup-menu").is_some());
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn menu_home_end_and_tab_follow_the_keyboard_contract(cx: &mut TestAppContext) {
        let h = fixture(cx);
        let focus = h.update(cx, |v, _, _| v.2.clone()).unwrap();
        cx.update_window(h.into(), |_, w, cx| {
            w.right_click("row", cx);
            w.render_frame(cx);
            w.within("popup-menu").press("end", cx);
            assert_eq!(
                current(w, cx).unwrap().root.selected,
                Some(4),
                "End 应跳到最后一个可用项"
            );
            w.within("popup-menu").press("home", cx);
            assert_eq!(
                current(w, cx).unwrap().root.selected,
                Some(0),
                "Home 应回到第一个可用项"
            );
            w.within("popup-menu").press("tab", cx);
            assert!(w.try_find("popup-menu").is_none(), "Tab 应干净关闭菜单");
            assert!(focus.is_focused(w), "关闭后焦点回到打开前的位置");
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn close_all_marks_sessions_closed_and_layer_restores_focus(cx: &mut TestAppContext) {
        let h = fixture(cx);
        let focus = h.update(cx, |v, _, _| v.2.clone()).unwrap();
        cx.update_window(h.into(), |_, w, cx| {
            w.right_click("row", cx);
            assert!(is_open(w, cx));
            close_all(cx);
            assert!(!is_open(w, cx), "别的浮层打开时菜单会话应立即标记关闭");
            w.render_frame(cx);
            assert!(w.try_find("popup-menu").is_none());
            assert!(focus.is_focused(w), "焦点归还给打开菜单前的句柄");
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn reopen_inherits_restore_target_and_never_steals_user_focus(cx: &mut TestAppContext) {
        let h = fixture(cx);
        let origin_focus = h.update(cx, |v, _, _| v.2.clone()).unwrap();
        let other_focus = h.update(cx, |v, _, _| v.3.clone()).unwrap();

        // 1) close_all 后尚未跑 layer() 归还，旧菜单会话仍持焦点：同帧重开继承原归还目标。
        cx.update_window(h.into(), |_, w, cx| {
            w.right_click("row", cx);
            w.render_frame(cx);
            let old_menu_focus = current(w, cx).unwrap().focus.clone();
            assert!(old_menu_focus.is_focused(w));
            close_all(cx);
            assert!(!is_open(w, cx));
            assert!(
                old_menu_focus.is_focused(w),
                "夹具预条件：pending_restore 尚未执行，旧菜单句柄仍持焦点"
            );

            let m2 = OneAsrMenu::default().item(OneAsrMenuItem::new("second"));
            open(
                m2,
                None,
                Bounds::new(point(px(80.), px(40.)), size(px(20.), px(20.))),
                Anchor::TopLeft,
                w,
                cx,
            );
            w.render_frame(cx);
            w.within("popup-menu").press("escape", cx);
            w.render_frame(cx);
            assert!(
                origin_focus.is_focused(w),
                "旧菜单仍持焦点时重开，关闭后应回到原归还目标"
            );
            assert!(!old_menu_focus.is_focused(w), "不应归还给旧菜单的临时句柄");

            // 2) 用户已主动把焦点移到别处：重开不得把焦点抢回原归还目标。
            w.right_click("row", cx);
            other_focus.focus(w, cx);
            assert!(other_focus.is_focused(w));
            let m3 = OneAsrMenu::default().item(OneAsrMenuItem::new("third"));
            open(
                m3,
                None,
                Bounds::new(point(px(120.), px(60.)), size(px(20.), px(20.))),
                Anchor::TopLeft,
                w,
                cx,
            );
            w.render_frame(cx);
            w.within("popup-menu").press("escape", cx);
            w.render_frame(cx);
            assert!(
                other_focus.is_focused(w),
                "用户已把焦点移到别处，菜单关闭绝不能抢回原目标"
            );

            // 3) pending_restore 延迟归还本身也不能抢回用户已移走的焦点。
            w.right_click("row", cx);
            close_all(cx);
            other_focus.focus(w, cx);
            w.render_frame(cx);
            assert!(other_focus.is_focused(w), "延迟归还不得抢回用户焦点");
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn submenu_exit_direction_is_frozen_across_window_resize(cx: &mut TestAppContext) {
        let h = fixture(cx);
        cx.update_window(h.into(), |_, w, cx| w.right_click("row", cx))
            .unwrap();
        advance(cx, h, Duration::from_secs(1));
        cx.update_window(h.into(), |_, w, cx| {
            let trigger = w.within("popup-menu").find_by_label("langs").bounds();
            w.pointer_move(trigger.center(), None, cx);
            w.render_frame(cx);
        })
        .unwrap();
        advance(cx, h, Duration::from_secs(1));
        cx.update_window(h.into(), |_, w, cx| {
            let parent = w.find("popup-menu").bounds();
            let sub = w.find("popup-submenu").bounds();
            assert!(
                sub.right() <= parent.left() + px(2.),
                "预条件：贴右缘菜单的子菜单向左展开：sub={sub:?} parent={parent:?}"
            );
            assert!(
                current(w, cx)
                    .unwrap()
                    .submenu
                    .as_ref()
                    .unwrap()
                    .last_flip_left
            );
            // 直接 close（不插 render_frame）：关闭与窗口缩放发生在第一帧退场渲染之前。
            close(w, cx);
        })
        .unwrap();
        cx.simulate_window_resize(h.into(), size(px(900.), px(320.)));
        cx.update_window(h.into(), |_, w, cx| {
            w.render_frame(cx);
            let exiting = w.find("popup-submenu-exiting").bounds();
            let parent_after = w.find("popup-menu-exiting").bounds();
            assert!(
                exiting.right() <= parent_after.left() + px(60.),
                "子菜单退场方向必须冻结在关闭瞬间（向左），不能因窗口缩放翻到右侧：exiting={exiting:?} parent={parent_after:?}"
            );
        })
        .unwrap();
        advance(cx, h, motion::DUR_EXIT * 2);
        cx.update_window(h.into(), |_, w, cx| {
            w.render_frame(cx);
            assert!(w.try_find("popup-submenu-exiting").is_none());
        })
        .unwrap();
    }

    #[test]
    fn initial_width_estimate_includes_shortcut_column() {
        let plain = MenuPane::new(Rc::new(
            OneAsrMenu::default().item(OneAsrMenuItem::new("Export")),
        ));
        let mut shortcut_item = OneAsrMenuItem::new("Export");
        shortcut_item.shortcut = Some("Ctrl+Shift+Alt+E".into());
        let with_shortcut = MenuPane::new(Rc::new(OneAsrMenu::default().item(shortcut_item)));
        let plain_w = plain.initial_width_estimate();
        let shortcut_w = with_shortcut.initial_width_estimate();
        assert!(
            shortcut_w > plain_w,
            "带快捷键的子菜单首帧宽度估算应更宽：plain={plain_w:?}, shortcut={shortcut_w:?}"
        );
        let shortcut_chars = "Ctrl+Shift+Alt+E".chars().count() as f32;
        let expected_delta = space::S3 + shortcut_chars * 12.0;
        assert!(
            (f32::from(shortcut_w - plain_w) - expected_delta).abs() < 0.01,
            "差值应来自快捷键列与 space::S3 间距：{} vs {expected_delta}",
            f32::from(shortcut_w - plain_w)
        );
    }
}

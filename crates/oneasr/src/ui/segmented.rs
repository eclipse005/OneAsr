//! 分段控件：容器 + 绝对定位的选中块 + 上面的文字格子。
//!
//! 不直接用 `ButtonGroup`：它把选中填充画在每个按钮自己身上，块就没法从一个格子
//! 滑到另一个格子。但键盘语义仍按单选组（ARIA radio group）来：
//!
//! - **整组一个 Tab 停靠点**：只有选中的那一格是 `tab_stop`，其余格子进不了 Tab 序；
//! - **方向键（左/右/上/下）换选项**：选中跟随焦点，到头绕回第一格；
//! - Enter / Space 激活当前格：gpui 为“聚焦且可点击”的元素在这两个键的 key-up 上
//!   合成一次 `ClickEvent::Keyboard`（`gpui-pre/src/elements/div.rs`），所以这里
//!   不再手写一份，手写会跟内置的各触发一遍。
//!
//! 设置页的 `seg2` / `seg3` 与模型卡的「原版 / 量化」共用这一份：同一类控件
//! 不该有两套滑动方式。

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::component::{Icon, Sizable, Size};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::design::ink;
use crate::design::motion;
use crate::design::tokens::{fs, radius, space};

/// 分段控件里一格的几何：相对第一格左边缘的 `x` 与自身宽度。
/// 格子宽度由文案决定、彼此不等，所以选中块的位置只能量、不能算。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct SegCell {
    pub x: f32,
    pub w: f32,
}

/// 分段控件容器的内缩：边框 1px + 内边距 2px。内外圆角按设计指南的
/// `inner = outer - gap` 取，选中块才和容器同一个轮廓（不把端部的角切成方的）。
pub(crate) const SEG_INSET: f32 = 2.0;
pub(crate) const SEG_BORDER: f32 = 1.0;
const SEG_INNER_RADIUS: f32 = radius::CONTROL - SEG_INSET - SEG_BORDER;

/// 选中块的位置状态。它要跨帧活着，但不属于设置模型（不落盘）。
struct SegThumbState {
    /// prepaint 量出来的格子几何。第一帧还是空的，量到之后补一帧才画得对。
    cells: Rc<RefCell<Vec<SegCell>>>,
    /// 选中块的下标位置，可以是小数：目标变了就从当前采样位置与速度继续。
    pos: motion::Spring,
    selected: usize,
}

/// 一组单选的焦点句柄：整组共用一个 Tab 停靠点，方向键靠它们在格子之间移动焦点。
/// 句柄必须跨帧稳定，才能记住“焦点现在在哪一格”；格子数是静态的（调用方传的是
/// 定长切片），所以只在第一次挂载时按格数建一次。
struct SegFocus {
    handles: Vec<FocusHandle>,
}

/// 选中块在两个格子之间插值：`pos` 是小数下标。
pub(crate) fn thumb_rect(cells: &[SegCell], pos: f32) -> Option<(f32, f32)> {
    let last = cells.len().checked_sub(1)?;
    let pos = pos.clamp(0.0, last as f32);
    let ix = pos.floor() as usize;
    let t = pos - ix as f32;
    let from = cells[ix];
    let to = cells.get(ix + 1).copied().unwrap_or(from);
    Some((from.x + (to.x - from.x) * t, from.w + (to.w - from.w) * t))
}

/// `marks` 与 `labels` 等长时，每一格末尾留一个固定的 12px 槽位，按位摆放
/// 一个「已就绪」对勾（模型卡的「原版 / 量化」用它）。槽位恒在，所以下载完成
/// 时格子宽度不变、选中块不会跟着跳。设置页传空切片，不占槽位。
pub(crate) fn segmented(
    id: &str,
    labels: &[&'static str],
    marks: &[bool],
    selected: usize,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
    on_pick: impl Fn(&mut OneAsrApp, usize, &mut Context<OneAsrApp>) + Clone + 'static,
) -> AnyElement {
    segmented_impl(id, labels, marks, selected, false, window, cx, on_pick)
}

/// 等宽铺满版本：模型卡的「原版 / 量化」占满整行，不留半空的灰色轨道。
pub(crate) fn segmented_full(
    id: &str,
    labels: &[&'static str],
    marks: &[bool],
    selected: usize,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
    on_pick: impl Fn(&mut OneAsrApp, usize, &mut Context<OneAsrApp>) + Clone + 'static,
) -> AnyElement {
    segmented_impl(id, labels, marks, selected, true, window, cx, on_pick)
}

#[allow(clippy::too_many_arguments)]
fn segmented_impl(
    id: &str,
    labels: &[&'static str],
    marks: &[bool],
    selected: usize,
    full: bool,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
    on_pick: impl Fn(&mut OneAsrApp, usize, &mut Context<OneAsrApp>) + Clone + 'static,
) -> AnyElement {
    let ink = ink(cx);
    let now = cx.background_executor().now();
    let selected = selected.min(labels.len().saturating_sub(1));
    let focus: Rc<Vec<FocusHandle>> = Rc::new(
        window
            .use_keyed_state(
                ElementId::Name(format!("seg-focus-{id}").into()),
                cx,
                |_, cx| SegFocus {
                    handles: (0..labels.len()).map(|_| cx.focus_handle()).collect(),
                },
            )
            .read(cx)
            .handles
            .clone(),
    );

    let state = window.use_keyed_state(
        ElementId::Name(format!("seg-state-{id}").into()),
        cx,
        |_, _| SegThumbState {
            cells: Rc::new(RefCell::new(Vec::new())),
            pos: motion::Spring::new(selected as f32, now, motion::SPRING_SNAPPY),
            selected,
        },
    );
    if state.read(cx).selected != selected {
        state.update(cx, |state, _| {
            state.pos.retarget(selected as f32, now);
            state.selected = selected;
        });
    }
    let (cells, pos, running) = {
        let state = state.read(cx);
        (
            state.cells.clone(),
            state.pos.value(now),
            state.pos.is_running(now),
        )
    };
    // 只有还在滑的时候才补下一帧，静止时分段控件不占帧。
    if running {
        window.request_animation_frame();
    }

    let thumb = thumb_rect(&cells.borrow(), pos).map(|(x, w)| {
        div()
            // UI 用例按 id 读它的几何，断言选中块真的落在选中的那一格上。
            .id(ElementId::Name(format!("seg-thumb-{id}").into()))
            .test_support()
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(x))
            .w(px(w))
            .rounded(px(SEG_INNER_RADIUS))
            .border_1()
            .border_color(ink.border)
            .bg(ink.surface)
    });

    // 只量格子：`on_children_prepainted` 的顺序与子元素顺序一致。
    let measured = cells.clone();
    let mut cells_row = div()
        .flex()
        .items_center()
        .h_full()
        .when(full, |this| this.w_full())
        .on_children_prepainted(move |bounds: Vec<Bounds<Pixels>>, window, _| {
            let Some((first, rest)) = bounds.split_first() else {
                return;
            };
            let mut next = Vec::with_capacity(bounds.len());
            next.push(SegCell {
                x: 0.0,
                w: f32::from(first.size.width),
            });
            for bound in rest {
                next.push(SegCell {
                    x: f32::from(bound.origin.x - first.origin.x),
                    w: f32::from(bound.size.width),
                });
            }
            if *measured.borrow() != next {
                *measured.borrow_mut() = next;
                // 本帧的选中块已经拿旧几何画完了，量到变化必须再要一帧。
                window.request_animation_frame();
            }
        });

    let cell_count = labels.len() as isize;
    for (ix, label) in labels.iter().enumerate() {
        let is_selected = ix == selected;
        let Some(handle) = focus.get(ix).cloned() else {
            continue;
        };
        // 单一 Tab 停靠点：只有选中的那一格能 Tab 到，其余格子仍按 0 号序排，
        // 但 `tab_stop(false)` 让它们进不了 Tab 序。停靠点必须写在句柄上：
        // 显式 `track_focus` 的元素会忽略元素级的 `tab_index` / `tab_stop`。
        let handle = handle.tab_index(0).tab_stop(is_selected);
        let on_click = on_pick.clone();
        let on_key = on_pick.clone();
        let peers = focus.clone();
        let marked = marks.get(ix).copied().unwrap_or(false);
        let reserve_mark = !marks.is_empty();
        cells_row = cells_row.child(
            div()
                .when(full, |this| this.flex_1().min_w_0())
                .id(ElementId::Name(format!("{id}-{ix}").into()))
                // 纯 div 的 id 不进测试观察表（组件是在自己的 base 上挂
                // `.test_support()` 才被看见的），这里显式挂上，UI 用例才找得到格子。
                .test_support()
                .track_focus(&handle)
                .h_full()
                .px(px(space::S3))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(SEG_INNER_RADIUS))
                // 焦点框用常驻透明边框只换颜色：状态不改几何（见 docs/lessons.md §1）。
                .border_1()
                .border_color(gpui_kit::transparent_black())
                .text_size(px(fs::META))
                .text_color(if is_selected { ink.fg } else { ink.muted })
                .when(!is_selected, |this| this.hover(|s| s.bg(ink.hover)))
                .role(Role::RadioButton)
                .aria_label((*label).to_owned())
                .aria_selected(is_selected)
                .focus_visible(|s| s.border_color(ink.accent))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| on_click(this, ix, cx)))
                .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
                    let step = match ev.keystroke.key.as_str() {
                        "right" | "down" => 1isize,
                        "left" | "up" => -1,
                        // Enter / Space 交给 gpui 的“聚焦元素键盘激活”，这里不碰。
                        _ => return,
                    };
                    if ev.keystroke.modifiers.modified() {
                        return;
                    }
                    let next = (ix as isize + step).rem_euclid(cell_count) as usize;
                    // 单选组：选中跟随焦点，到头绕回第一格。
                    if let Some(handle) = peers.get(next) {
                        window.focus(handle, cx);
                    }
                    on_key(this, next, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::S1))
                        .when(reserve_mark, |this| {
                            this.child(div().w(px(12.0)).flex().justify_center().children(
                                marked.then(|| {
                                    Icon::new(gpui_kit::assets::IconName::CircleCheck)
                                        .with_size(Size::Size(px(11.0)))
                                        .text_color(ink.success)
                                }),
                            ))
                        })
                        .child(*label),
                ),
        );
    }

    div()
        .id(ElementId::Name(format!("seg-{id}").into()))
        .test_support()
        .role(Role::RadioGroup)
        .aria_orientation(Orientation::Horizontal)
        .flex()
        .items_center()
        .when(full, |this| this.w_full())
        .h(px(crate::design::tokens::size::CONTROL_FIELD))
        .p(px(SEG_INSET))
        .rounded(px(radius::CONTROL))
        .border_1()
        .border_color(ink.border)
        // 轨道用 `raised`，不是 `control`：`control` 是输入框描边的强度，
        // 拿它铺一整块底，空轨比里面的标签还重，看着像一块压下去的深色板。
        .bg(ink.raised)
        .child(
            div()
                .relative()
                .flex()
                .items_center()
                .h_full()
                .when(full, |this| this.w_full())
                .children(thumb)
                .child(cells_row),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{SegCell, thumb_rect};

    /// 三格宽度故意不一样：位置只能量、不能按 `1/n` 算，插值必须吃实测几何。
    fn cells() -> Vec<SegCell> {
        vec![
            SegCell { x: 0.0, w: 40.0 },
            SegCell { x: 40.0, w: 64.0 },
            SegCell { x: 104.0, w: 48.0 },
        ]
    }

    #[test]
    fn thumb_rect_sits_exactly_on_a_cell_when_settled() {
        let cells = cells();
        assert_eq!(thumb_rect(&cells, 0.0), Some((0.0, 40.0)));
        assert_eq!(thumb_rect(&cells, 1.0), Some((40.0, 64.0)));
        assert_eq!(thumb_rect(&cells, 2.0), Some((104.0, 48.0)));
    }

    #[test]
    fn thumb_rect_interpolates_between_uneven_cells() {
        let cells = cells();
        let (x, w) = thumb_rect(&cells, 0.5).expect("半路应有位置");
        assert!((x - 20.0).abs() < 1e-3, "x = {x}");
        assert!((w - 52.0).abs() < 1e-3, "宽度也要插值，实际 {w}");
    }

    #[test]
    fn thumb_rect_clamps_and_tolerates_unmeasured_cells() {
        let cells = cells();
        assert_eq!(thumb_rect(&cells, -3.0), Some((0.0, 40.0)));
        assert_eq!(thumb_rect(&cells, 99.0), Some((104.0, 48.0)));
        // 第一帧还没量到：没有选中块可画，调用方据此不画。
        assert_eq!(thumb_rect(&[], 1.0), None);
    }
}

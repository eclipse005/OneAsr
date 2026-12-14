use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::motion::spring;
use gpui_kit::component::{Icon, Sizable, Size};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::design::motion;
use crate::design::tokens::{fs, radius, space};
use crate::design::{Ink, ink};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct SegCell {
    pub x: f32,
    pub w: f32,
}

/// 分段控件里每个选项前面的图标。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum SegIcon {
    /// 图标集里的图标（跟随系统 → 显示器）。
    Icon(IconName),
    /// 语言旗子，按语言 id 取（中文 → CN、English → GB）。
    Flag(&'static str),
}

pub(crate) const SEG_INSET: f32 = 2.0;
pub(crate) const SEG_BORDER: f32 = 1.0;
const SEG_INNER_RADIUS: f32 = radius::CONTROL - SEG_INSET - SEG_BORDER;

struct SegThumbState {
    cells: Rc<RefCell<Vec<SegCell>>>,
}

struct SegFocus {
    handles: Vec<FocusHandle>,
}

pub(crate) fn thumb_rect(cells: &[SegCell], pos: f32) -> Option<(f32, f32)> {
    let last = cells.len().checked_sub(1)?;
    let pos = pos.clamp(0.0, last as f32);
    let ix = pos.floor() as usize;
    let t = pos - ix as f32;
    let from = cells[ix];
    let to = cells.get(ix + 1).copied().unwrap_or(from);
    Some((from.x + (to.x - from.x) * t, from.w + (to.w - from.w) * t))
}

pub(crate) fn measure_cells(
    measured: Rc<RefCell<Vec<SegCell>>>,
) -> impl Fn(Vec<Bounds<Pixels>>, &mut Window, &mut App) {
    move |bounds: Vec<Bounds<Pixels>>, window, _| {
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
            window.request_animation_frame();
        }
    }
}

pub(crate) fn segmented(
    id: &str,
    labels: &[&'static str],
    marks: &[bool],
    selected: usize,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
    on_pick: impl Fn(&mut OneAsrApp, usize, &mut Context<OneAsrApp>) + Clone + 'static,
) -> AnyElement {
    segmented_with(
        SegmentedSpec {
            id,
            group: None,
            labels,
            hints: &[],
            marks,
            icons: &[],
            selected,
            full: false,
        },
        window,
        cx,
        on_pick,
    )
}

/// 分段控件的全部静态配置收成一个结构体：调用点写命名的字段，
/// 不再靠位置数参数（以前 11 个位置参数排错一位就选错组名）。
pub(crate) struct SegmentedSpec<'a> {
    pub id: &'a str,
    pub group: Option<&'a str>,
    pub labels: &'a [&'static str],
    pub hints: &'a [&'static str],
    pub marks: &'a [bool],
    pub icons: &'a [SegIcon],
    pub selected: usize,
    pub full: bool,
}

pub(crate) fn segmented_with(
    spec: SegmentedSpec<'_>,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
    on_pick: impl Fn(&mut OneAsrApp, usize, &mut Context<OneAsrApp>) + Clone + 'static,
) -> AnyElement {
    let SegmentedSpec {
        id,
        group,
        labels,
        hints,
        marks,
        icons,
        selected,
        full,
    } = spec;
    let ink = ink(cx);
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
        },
    );
    let cells = state.read(cx).cells.clone();
    // 官方 spring 驱动 thumb 位置（与侧栏胶囊同一试点路线）：静止零帧、
    // 打断保速、reduce-motion 内置；参数走 design::motion 令牌。
    let pos = spring(
        format!("seg-thumb-spring-{id}"),
        selected as f32,
        motion::spring_snappy(),
        window,
        cx,
    );

    let thumb = thumb_rect(&cells.borrow(), pos).map(|(x, w)| {
        div()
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

    let measured = cells.clone();
    let mut cells_row = div()
        .flex()
        .items_center()
        .h_full()
        .when(full, |this| this.w_full())
        .on_children_prepainted(measure_cells(measured));

    let cell_count = labels.len() as isize;
    for (ix, label) in labels.iter().enumerate() {
        let is_selected = ix == selected;
        // 选项前面的小图标：跟随系统用显示器，中文 / English 用国旗。
        let seg_icon = match icons.get(ix) {
            Some(SegIcon::Icon(name)) => Some(
                Icon::new(*name)
                    .with_size(Size::Size(px(14.0)))
                    .text_color(ink.muted)
                    .into_any_element(),
            ),
            Some(SegIcon::Flag(lang)) => Some(crate::ui::flags::flag_element(lang)),
            None => None,
        };
        let Some(handle) = focus.get(ix).cloned() else {
            continue;
        };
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
                .test_support()
                // 每个选项都带一句说明：光看「原版 | int8」猜不出选的是什么。
                // 说明同时进 aria_description，读屏也念得到。
                .when_some(
                    hints.get(ix).copied().filter(|hint| !hint.is_empty()),
                    |this, hint| {
                        let text = hint.to_owned();
                        this.aria_description(text.clone())
                            .tooltip(move |window, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(text.clone())
                                    .build(window, cx)
                            })
                    },
                )
                .track_focus(&handle)
                .h_full()
                .px(px(space::S3))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(SEG_INNER_RADIUS))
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
                        _ => return,
                    };
                    if ev.keystroke.modifiers.modified() {
                        return;
                    }
                    let next = (ix as isize + step).rem_euclid(cell_count) as usize;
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
                        .when_some(seg_icon, |this, icon| this.child(icon))
                        .child(*label),
                ),
        );
    }

    div()
        .id(ElementId::Name(format!("seg-{id}").into()))
        .test_support()
        .role(Role::RadioGroup)
        // 组名同时给这一组起可访问名：读屏听到的是「模型」，不是一排孤零零的选项。
        .when_some(group, |this, name| this.aria_label(name.to_owned()))
        .aria_orientation(Orientation::Horizontal)
        .flex()
        .items_center()
        .gap(px(space::S2))
        .when(full, |this| this.w_full())
        .h(px(crate::design::tokens::size::CONTROL_FIELD))
        .p(px(SEG_INSET))
        // 有组名时左边多留一点，组名跟框沿跟别的行对齐。
        .when(group.is_some(), |this| this.pl(px(space::S2)))
        .rounded(px(radius::CONTROL))
        .border_1()
        .border_color(ink.border)
        .bg(ink.raised)
        .children(group.map(|name| group_label(id, name, ink)))
        .child(
            div()
                .relative()
                .flex()
                .items_center()
                .h_full()
                .when(full && group.is_none(), |this| this.w_full())
                .when(full && group.is_some(), |this| this.flex_1().min_w_0())
                .children(thumb)
                .child(cells_row),
        )
        .into_any_element()
}

/// 组名：框内左侧的一行字，说明这一组选项在干什么。
fn group_label(id: &str, name: &str, ink: Ink) -> impl IntoElement {
    div()
        .id(ElementId::Name(format!("seg-group-{id}").into()))
        .test_support()
        .flex_shrink_0()
        .min_w(px(44.0))
        .text_size(px(fs::META))
        .text_color(ink.faint)
        .child(name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::{SegCell, thumb_rect};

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
        assert_eq!(thumb_rect(&[], 1.0), None);
    }
}

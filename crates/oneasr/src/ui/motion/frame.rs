//! 滑动选中框：一组卡片的位置经 `on_children_prepainted` 量测，绝对定位的
//! 边框用官方 `spring()` 四通道（x/y/w/h）跟随选中卡（模型页同一套机制）。
//! 首帧量到直接落位，之后目标变化弹簧滑过去；静止零帧请求、打断保速、
//! reduce-motion 由官方 `spring()` 按 `cx` 接管。卡面本身不再自绘选中色，
//! 选中态只由这枚框表达，避免框滑走时旧卡瞬时掉色、新卡瞬时上色。
//!
//! 量测约定：容器第一个子元素必须是 [`card_frame_anchor`]（absolute 的
//! 0×0 锚点，其 origin 即容器原点——居中行里首卡不贴容器左缘，不能拿首卡
//! 当原点）；量测按调用方给的卡片数截取，锚点与选框本身不入册。

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::base::motion::spring;
use gpui_kit::*;

use crate::design::Ink;
use crate::design::motion;
use crate::design::tokens::radius;
use crate::ui::motion::fly::Rect;

/// 一组卡片的量测矩形（相对容器原点），下标与卡片渲染顺序一致（不含锚点）。
pub(crate) type CardRects = Rc<RefCell<Vec<Rect>>>;

/// 取该组卡片的量测存储（keyed state，跨帧保留）。
pub(crate) fn card_rects_state(window: &mut Window, cx: &mut App, id: &str) -> CardRects {
    let state =
        window.use_keyed_state(ElementId::Name(format!("{id}-rects").into()), cx, |_, _| {
            Rc::new(RefCell::new(Vec::new()))
        });
    state.read(cx).clone()
}

/// 容器原点锚点：absolute 的 0×0 占位，让量测能拿到容器自身原点。
pub(crate) fn card_frame_anchor() -> AnyElement {
    div()
        .absolute()
        .left(px(0.0))
        .top(px(0.0))
        .w(px(0.0))
        .h(px(0.0))
        .into_any_element()
}

/// 量测回调体：`bounds[0]` 是锚点（容器原点），其后 `count` 个是卡片矩形，
/// 换算成相对容器原点的坐标存起来，变了才补一帧。选框是最后一个子元素，
/// 不在截取范围内，不会自激请求帧。
pub(crate) fn measure_card_rects(
    store: &CardRects,
    bounds: &[Bounds<Pixels>],
    count: usize,
    window: &mut Window,
) {
    let Some(anchor) = bounds.first() else {
        return;
    };
    let (ox, oy) = (f32::from(anchor.origin.x), f32::from(anchor.origin.y));
    let next: Vec<Rect> = bounds
        .iter()
        .skip(1)
        .take(count)
        .map(|bound| {
            (
                f32::from(bound.origin.x) - ox,
                f32::from(bound.origin.y) - oy,
                f32::from(bound.size.width),
                f32::from(bound.size.height),
            )
        })
        .collect();
    if *store.borrow() != next {
        *store.borrow_mut() = next;
        window.request_animation_frame();
    }
}

/// 选中框：`target` 为选中卡下标（渲染顺序），量到之前返回 `None` 不画框。
pub(crate) fn sliding_card_frame(
    id: &str,
    rects: &CardRects,
    target: Option<usize>,
    ink: &Ink,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let rect = target.and_then(|ix| rects.borrow().get(ix).copied())?;
    let key = format!("{id}-frame");
    Some(sliding_rect_frame(&key, &key, rect, ink, window, cx))
}

/// 通道可按网格列数分组，选框元素本身保持稳定标识。
pub(crate) fn sliding_rect_frame(
    channel_prefix: &str,
    element_id: &str,
    rect: Rect,
    ink: &Ink,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (tx, ty, tw, th) = rect;
    let mut axis = |name: &str, value: f32| {
        spring(
            format!("{channel_prefix}-{name}"),
            value,
            motion::spring_snappy_px(),
            window,
            cx,
        )
    };
    let (x, y, w, h) = (axis("x", tx), axis("y", ty), axis("w", tw), axis("h", th));
    div()
        .id(ElementId::Name(element_id.to_owned().into()))
        .test_support()
        .absolute()
        .left(px(x))
        .top(px(y))
        .w(px(w))
        .h(px(h))
        .rounded(px(radius::CARD))
        .border_2()
        .border_color(ink.accent)
        .into_any_element()
}

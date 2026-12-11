//! 等高行列表的滑动选中框：官方 `spring()` 采样当前行位置，
//! 绝对定位框随选中项在行间滑动（保速重定向，静止零帧）。
//!
//! 只适用于行高一致的列表（引擎浮层条目等）。分段控件、侧栏药丸
//! 需要实测格子几何，仍在各自实现里采样同一个 `spring_snappy()` 令牌。

use gpui_kit::base::motion::spring;
use gpui_kit::*;

use crate::design::motion;
use crate::design::tokens::radius;

/// 选中行指示框。`stride` = 行高 + 行间距；`selected` 为已完成语义下的选中行下标，
/// 无选中项不渲染。采样必须留在浮层挂载期间（每次渲染调用）。
pub(crate) fn sliding_box(
    id: &str,
    selected: Option<usize>,
    row_h: f32,
    stride: f32,
    color: Hsla,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let ix = selected?;
    let pos = spring(
        format!("{id}-spring"),
        ix as f32,
        motion::spring_snappy(),
        window,
        cx,
    );
    Some(
        div()
            .id(ElementId::Name(format!("{id}-indicator").into()))
            .test_support()
            .absolute()
            .left_0()
            .right_0()
            .top(px(pos * stride))
            .h(px(row_h))
            .rounded(px(radius::CONTROL))
            .bg(color)
            .into_any_element(),
    )
}

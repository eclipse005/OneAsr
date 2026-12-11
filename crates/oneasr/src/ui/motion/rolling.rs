//! 滚动数字：剩余时间这类会跳变的数字逐位滚动（官方 Base `transition`
//! 逐位采样，模式同官方 motion 示例的 Sliding time）。
//!
//! 目标值只向下累加（倒计时方向）：当前可见数字到目标数字的差按
//! `rem_euclid(10)` 取向下跨度，9→0 时继续向下滚一格，不回退。
//! 非数字字符原样占位。键控状态按调用点 `id` + 字符位置保存累加目标，
//! 文本变宽时新位置从当前数字起步、变窄时多余位置自然废弃。

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::base::motion::{Easing, Transition, transition};
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::design::motion;

/// 数字格尺寸（按 META 12px tabular 字体）：宽略放防止裁字，高度对齐行高。
const DIGIT_W: f32 = 8.0;
const DIGIT_H: f32 = 16.0;

struct RollingState {
    targets: Rc<RefCell<Vec<f32>>>,
}

/// 把累加目标推到指定数字（向下滚动，见模块注释）。
pub(crate) fn advance_down(current: f32, digit: u8) -> f32 {
    let visible = (current.floor() as i32).rem_euclid(10);
    current - (visible - i32::from(digit)).rem_euclid(10) as f32
}

fn digit_cell(digit: i32, top: f32) -> impl IntoElement {
    div()
        .absolute()
        .top(px(top))
        .w_full()
        .h(px(DIGIT_H))
        .flex()
        .items_center()
        .justify_center()
        .child(digit.rem_euclid(10).to_string())
}

/// 一段带滚动数字的文本。字体大小/颜色/72 字特性由父容器决定，这里只纵滚数字。
pub(crate) fn rolling_digits(
    id: &str,
    text: &str,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let state = window.use_keyed_state(
        ElementId::Name(format!("rolling-{id}").into()),
        cx,
        |_, _| RollingState {
            targets: Rc::new(RefCell::new(Vec::new())),
        },
    );
    let targets = state.read(cx).targets.clone();
    let mut targets = targets.borrow_mut();
    if targets.len() < text.chars().count() {
        // NaN 标记未初始化位置，首帧直接落在显示数字上不滚动。
        targets.resize(text.chars().count(), f32::NAN);
    }

    let mut row = div()
        .id(ElementId::Name(format!("rolling-row-{id}").into()))
        .flex()
        .items_center()
        .aria_label(text.to_owned());
    for (ix, ch) in text.chars().enumerate() {
        if let Some(digit) = ch.to_digit(10) {
            let digit = digit as u8;
            let current = if targets[ix].is_nan() {
                digit as f32
            } else {
                advance_down(targets[ix], digit)
            };
            targets[ix] = current;
            let value = transition(
                ("rolling-digit", format!("{id}-{ix}")),
                current,
                Transition::new(motion::DUR_LAYER).easing(Easing::EaseInOut),
                window,
                cx,
            );
            let whole = value.floor();
            let visible = whole as i32;
            let offset = (value - whole) * DIGIT_H;
            row = row.child(
                div()
                    .relative()
                    .w(px(DIGIT_W))
                    .h(px(DIGIT_H))
                    .flex_shrink_0()
                    .overflow_hidden()
                    .child(digit_cell(visible, -offset))
                    .child(digit_cell(visible + 1, DIGIT_H - offset)),
            );
        } else {
            row = row.child(div().flex_shrink_0().child(ch.to_string()));
        }
    }
    row.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::advance_down;

    #[test]
    fn advance_down_rolls_backwards_and_wraps() {
        assert_eq!(advance_down(5.0, 4), 4.0);
        assert_eq!(advance_down(4.0, 4), 4.0);
        assert_eq!(advance_down(0.0, 9), -1.0);
        assert_eq!(advance_down(12.3, 9), 9.3);
        assert_eq!(advance_down(-1.3, 8), -1.3, "可见数字已是目标则不动");
        assert_eq!(advance_down(-1.3, 7), -2.3);
    }
}

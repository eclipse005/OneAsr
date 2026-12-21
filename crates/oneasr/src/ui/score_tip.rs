//! 跟着光标走的评分明细浮层。
//!
//! 为什么不用 HoverCard：它贴着触发元素的盒子摆，而触发元素是横跨整张卡的
//! 刻度行，浮层就落在卡片中间——离鼠标指着的那根刻度很远，看着像别的控件的提示。
//! 这里改成贴着光标：光标在哪，浮层就在哪。
//!
//! 浮层画在应用根上（根元素铺满窗口，左上角就是窗口原点），
//! 所以窗口坐标可以直接当根的局部坐标用。

use gpui_kit::*;

use crate::design::ink;
use crate::design::tokens::{fs, radius, space};

/// 浮层离光标的距离：贴右下角，别压住指针。
const OFFSET: f32 = 14.0;

/// 浮层的最大宽度。翻边判断也用它：宁可早翻一点，也不要出窗口。
const MAX_W: f32 = 280.0;

/// 翻边判断用的高度上限。
///
/// 明细最多折成两行（中文一行、英文一行），加上内边距与行高约 48px；
/// 宁可早翻（浮层往上长），也不要出窗口下沿。
const MAX_H: f32 = 48.0;

/// 浮层摆在光标的哪一侧。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TipSide {
    /// 光标右下方。
    BottomRight,
    /// 光标左下方：右边放不下就往左长。
    BottomLeft,
    /// 光标右上方：下边放不上就往上长。
    TopRight,
    /// 光标左上方。
    TopLeft,
}

/// 浮层摆哪一侧。
///
/// 右边放不下就往左长，下边放不上就往上长——浮层不出窗口，
/// 也永远不压在指针上。
pub(crate) fn tip_side(pos: Point<Pixels>, viewport: Size<Pixels>) -> TipSide {
    let flip_x = pos.x + px(OFFSET + MAX_W) > viewport.width;
    let flip_y = pos.y + px(OFFSET + MAX_H) > viewport.height;
    match (flip_x, flip_y) {
        (false, false) => TipSide::BottomRight,
        (true, false) => TipSide::BottomLeft,
        (false, true) => TipSide::TopRight,
        (true, true) => TipSide::TopLeft,
    }
}

/// 评分明细浮层：贴着光标显示的那张小纸条。
pub(crate) struct ScoreTip {
    /// 明细文本。
    text: String,
    /// 光标在窗口里的位置。
    pos: Point<Pixels>,
}

impl ScoreTip {
    pub(crate) fn new(text: String, pos: Point<Pixels>) -> Self {
        Self { text, pos }
    }

    /// 光标动了：浮层跟过去；换了模型就换文字。
    ///
    /// 返回 true 表示内容变了、该重画。位置没动就别 notify——
    /// 鼠标每动一下都重画整页，模型页会跟着抖。
    pub(crate) fn apply(&mut self, text: &str, pos: Point<Pixels>) -> bool {
        if self.text == text && self.pos == pos {
            return false;
        }
        self.text = text.to_owned();
        self.pos = pos;
        true
    }

    /// 浮层跟着光标走。
    pub(crate) fn follow(&mut self, text: &str, pos: Point<Pixels>, cx: &mut Context<Self>) {
        if self.apply(text, pos) {
            cx.notify();
        }
    }
}

impl Render for ScoreTip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ink = ink(cx);
        let viewport = window.viewport_size();
        let side = tip_side(self.pos, viewport);
        let bubble = div()
            .id("score-tip")
            .test_support()
            .absolute()
            .max_w(px(MAX_W))
            .px(px(space::S2))
            .py(px(space::S1))
            .rounded(px(radius::CONTROL))
            .border_1()
            .border_color(ink.border)
            .bg(ink.surface)
            .shadow_md()
            .text_size(px(fs::META))
            .text_color(ink.fg)
            .child(self.text.clone());
        match side {
            TipSide::BottomRight => bubble
                .left(self.pos.x + px(OFFSET))
                .top(self.pos.y + px(OFFSET)),
            // 往左长：右边留出 OFFSET，指针不压在浮层上。
            TipSide::BottomLeft => bubble
                .right(viewport.width - self.pos.x + px(OFFSET))
                .top(self.pos.y + px(OFFSET)),
            TipSide::TopRight => bubble
                .left(self.pos.x + px(OFFSET))
                .bottom(viewport.height - self.pos.y + px(OFFSET)),
            TipSide::TopLeft => bubble
                .right(viewport.width - self.pos.x + px(OFFSET))
                .bottom(viewport.height - self.pos.y + px(OFFSET)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ScoreTip, TipSide, tip_side};
    use gpui_kit::{point, px, size};

    /// 光标动了浮层要跟过去；没动就别重画；换了模型文字也要换。
    #[test]
    fn the_tip_follows_the_cursor() {
        let mut tip = ScoreTip::new("精度 5.0".to_owned(), point(px(10.0), px(20.0)));

        // 位置变了：得跟过去。
        assert!(
            tip.apply("精度 5.0", point(px(30.0), px(40.0))),
            "光标动了就该重画"
        );
        assert_eq!(tip.pos, point(px(30.0), px(40.0)));

        // 没变：不用重画（鼠标每动一下都重画整页，模型页会跟着抖）。
        assert!(
            !tip.apply("精度 5.0", point(px(30.0), px(40.0))),
            "位置没变就不该重画"
        );

        // 换了模型：文字也得换。
        assert!(
            tip.apply("速度 4.0", point(px(30.0), px(40.0))),
            "换了模型就该换文字"
        );
        assert_eq!(tip.text, "速度 4.0");
    }

    /// 浮层不能出窗口，也永远不压住指针。
    #[test]
    fn the_tip_turns_away_from_the_window_edge() {
        let viewport = size(px(1000.0), px(800.0));

        // 中间：右下。
        assert_eq!(
            tip_side(gpui_kit::point(px(400.0), px(400.0)), viewport),
            TipSide::BottomRight
        );

        // 靠右：翻到左边（浮层往左长，指针不被压住）。
        assert_eq!(
            tip_side(gpui_kit::point(px(980.0), px(400.0)), viewport),
            TipSide::BottomLeft
        );

        // 两行明细靠近底边：旧上限 30px 会误判为放得下，实际会裁到下沿。
        assert_eq!(
            tip_side(gpui_kit::point(px(400.0), px(745.0)), viewport),
            TipSide::TopRight,
            "两行高的浮层在 800 高窗口的 745 处必须往上翻"
        );

        // 靠下：翻到上面。
        assert_eq!(
            tip_side(gpui_kit::point(px(400.0), px(790.0)), viewport),
            TipSide::TopRight
        );

        // 右下角：翻到左上。
        assert_eq!(
            tip_side(gpui_kit::point(px(980.0), px(790.0)), viewport),
            TipSide::TopLeft
        );
    }
}

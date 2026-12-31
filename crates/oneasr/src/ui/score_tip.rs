//! 跟着光标走的评分明细浮层。
//!
//! 为什么不用 HoverCard：它贴着触发元素的盒子摆，而触发元素是横跨整张卡的
//! 刻度行，浮层就落在卡片中间——离鼠标指着的那根刻度很远，看着像别的控件的提示。
//! 这里改成贴着光标：光标在哪，浮层就在哪。
//!
//! 浮层画在应用根上（根元素铺满窗口，左上角就是窗口原点），
//! 所以窗口坐标可以直接当根的局部坐标用。

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::*;

use crate::design::ink;
use crate::design::tokens::{fs, radius, space};

/// 源卡 id → 实时窗口矩形（由模型页卡片 prepaint 量测写入，仅 app 实例内共享）。
pub(crate) type CardRectMap = Rc<RefCell<HashMap<String, Bounds<Pixels>>>>;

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

/// 源卡内避让定位：优先在源卡边界内摆贴光标的位置（右下 → 左下 → 右上 → 左上），
/// 卡内空间不足再翻边到窗口安全区；浮层永远不出窗口、不压住光标。
///
/// 传入的 `tip_size` 用保守上限：返回的是浮层左上角原点，实际气泡只要不大于
/// 该上限，画出来就一定落在算出的卡片/窗口安全区内。
pub(crate) fn card_tip_origin(
    pos: Point<Pixels>,
    card: Bounds<Pixels>,
    viewport: Size<Pixels>,
    tip_size: Size<Pixels>,
) -> Point<Pixels> {
    let offset = px(OFFSET);
    let pad = px(4.0);
    let win_margin = px(8.0);
    let card_min_x = card.left() + pad;
    let card_max_x = (card.right() - pad - tip_size.width).max(card_min_x);
    let card_min_y = card.top() + pad;
    let card_max_y = (card.bottom() - pad - tip_size.height).max(card_min_y);
    let card_fits = card.size.width >= tip_size.width + pad * 2.0
        && card.size.height >= tip_size.height + pad * 2.0;

    let candidates = [
        point(pos.x + offset, pos.y + offset),
        point(pos.x - offset - tip_size.width, pos.y + offset),
        point(pos.x + offset, pos.y - offset - tip_size.height),
        point(
            pos.x - offset - tip_size.width,
            pos.y - offset - tip_size.height,
        ),
    ];
    let in_card = |p: Point<Pixels>| {
        p.x >= card_min_x && p.x <= card_max_x && p.y >= card_min_y && p.y <= card_max_y
    };
    let in_window = |p: Point<Pixels>| {
        p.x >= win_margin
            && p.y >= win_margin
            && p.x + tip_size.width <= viewport.width - win_margin
            && p.y + tip_size.height <= viewport.height - win_margin
    };

    if card_fits
        && let Some(p) = candidates
            .iter()
            .copied()
            .find(|p| in_card(*p) && in_window(*p))
    {
        return p;
    }
    if let Some(p) = candidates.iter().copied().find(|p| in_window(*p)) {
        return p;
    }
    point(
        (pos.x + offset).clamp(
            win_margin,
            (viewport.width - tip_size.width - win_margin).max(win_margin),
        ),
        (pos.y + offset).clamp(
            win_margin,
            (viewport.height - tip_size.height - win_margin).max(win_margin),
        ),
    )
}

/// 评分明细浮层：贴着光标显示的那张小纸条。
pub(crate) struct ScoreTip {
    /// 明细文本。
    text: String,
    /// 光标在窗口里的位置。
    pos: Point<Pixels>,
    /// 可选的源卡矩形表：模型页传入后在源卡范围内避让，向导等未传入处退回窗口避让。
    cards: Option<CardRectMap>,
}

impl ScoreTip {
    pub(crate) fn new(text: String, pos: Point<Pixels>) -> Self {
        Self {
            text,
            pos,
            cards: None,
        }
    }

    /// 挂上源卡实时矩形表（同一 Rc 只挂一次，不触发多余 notify）。
    pub(crate) fn set_card_rects(&mut self, cards: CardRectMap) {
        if self
            .cards
            .as_ref()
            .is_none_or(|cur| !Rc::ptr_eq(cur, &cards))
        {
            self.cards = Some(cards);
        }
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
        // 源卡内避让的保守尺寸上限：实际气泡宽高都不超过它，按左上角定位即保证落进安全区。
        const PLACE_H: f32 = 64.0;
        let source_card = self.cards.as_ref().and_then(|map| {
            map.borrow()
                .values()
                .find(|b| b.contains(&self.pos))
                .copied()
        });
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
        if let Some(card) = source_card {
            let origin = card_tip_origin(self.pos, card, viewport, size(px(MAX_W), px(PLACE_H)));
            return bubble.left(origin.x).top(origin.y);
        }
        let side = tip_side(self.pos, viewport);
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
    use super::{ScoreTip, TipSide, card_tip_origin, tip_side};
    use gpui_kit::{Bounds, point, px, size};

    #[test]
    fn card_tip_origin_prefers_card_bounds_and_flips_without_covering_neighbors() {
        // 1600×900 窗口里一张源卡，右边紧挨着邻卡。
        let viewport = size(px(1600.0), px(900.0));
        let card = Bounds::new(point(px(300.0), px(200.0)), size(px(380.0), px(300.0)));
        let neighbor_left = card.right() + px(12.0);
        let tip_size = size(px(280.0), px(64.0));

        // 1) 中间偏左光标：右下首选，完整落在源卡内、不碰邻卡。
        let p1 = point(px(380.0), px(260.0));
        let o1 = card_tip_origin(p1, card, viewport, tip_size);
        assert_eq!(o1, point(px(394.0), px(274.0)));
        let r1 = Bounds::new(o1, tip_size);
        assert!(
            r1.right() <= card.right(),
            "首选气泡不得跨出源卡右缘：{r1:?}"
        );
        assert!(r1.right() < neighbor_left, "不得横跨遮挡邻卡分数");

        // 2) 光标贴近源卡右缘：向左翻边（仍在源卡内，不去压邻卡）。
        let p2 = point(px(665.0), px(260.0));
        let o2 = card_tip_origin(p2, card, viewport, tip_size);
        let r2 = Bounds::new(o2, tip_size);
        assert!(
            r2.right() <= p2.x,
            "右缘放不下必须往左长且不盖光标：{r2:?} pos={p2:?}"
        );
        assert!(r2.left() >= card.left(), "左翻后仍应留在源卡内：{r2:?}");

        // 3) 光标在源卡右下角：向左 + 向上翻，仍完整留在源卡内且在光标上方。
        let p3 = point(px(668.0), px(488.0));
        let o3 = card_tip_origin(p3, card, viewport, tip_size);
        let r3 = Bounds::new(o3, tip_size);
        assert!(
            r3.left() >= card.left()
                && r3.right() <= card.right()
                && r3.top() >= card.top()
                && r3.bottom() <= card.bottom(),
            "右下角翻边必须完整留在源卡内：{r3:?} card={card:?}"
        );
        assert!(
            r3.bottom() <= p3.y,
            "向上翻后不许盖住光标：{r3:?} pos={p3:?}"
        );

        // 4) 卡片本身比浮层还窄、又贴着窗口右沿：空间不足退到窗口内，仍不出窗口、不盖光标。
        let narrow = Bounds::new(point(px(1510.0), px(300.0)), size(px(80.0), px(120.0)));
        let p4 = point(px(1560.0), px(340.0));
        let o4 = card_tip_origin(p4, narrow, viewport, tip_size);
        let r4 = Bounds::new(o4, tip_size);
        assert!(
            r4.right() <= viewport.width && r4.bottom() <= viewport.height,
            "{r4:?}"
        );
        assert!(r4.left() >= px(0.0) && r4.top() >= px(0.0), "{r4:?}");
        assert!(!r4.contains(&p4), "兜底翻边也不许压住光标：{r4:?}");
    }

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

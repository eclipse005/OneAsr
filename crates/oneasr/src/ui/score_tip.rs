//! 跟着光标走的评分明细浮层。
//!
//! 为什么不用 HoverCard：它贴着触发元素的盒子摆，而触发元素是横跨整张卡的
//! 刻度行，浮层就落在卡片中间——离鼠标指着的那根刻度很远，看着像别的控件的提示。
//! 这里改成贴着光标：光标在哪，浮层就在哪。
//!
//! 水平方向采用容器级弹性轨道（`flex_grow` 比例留白）而不是依赖语言/字体的宽高猜测：
//! 无论中文短单行、英文长两行、不同 OS 字体或 DPI，只要气泡不宽于安全区，
//! 数学上恒有 `safe_left <= bubble.left <= pos.x <= bubble.right <= safe_right`，
//! 且移动光标时连续跟随、无翻边跳变。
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

/// 浮层与光标的垂直间距：别压住指针。
const OFFSET: f32 = 14.0;

/// 浮层最大宽度；卡片安全宽不小于它时才把浮层约束进源卡，否则退回窗口安全区，避免挤成窄条。
const MAX_W: f32 = 280.0;

/// 垂直方向优先放下的高度预算（两行明细约 49px，留出跨平台字体行高余量）。
const PREFERRED_H: f32 = 64.0;

/// 源卡四边内缩留白。
const CARD_PAD: f32 = 4.0;

/// 窗口四边安全留白。
const WIN_MARGIN: f32 = 8.0;

/// 浮层在垂直方向上相对光标的位置。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TipVertical {
    /// 放在光标下方（顶边 = pos.y + OFFSET），不压住光标。
    Below,
    /// 放在光标上方（底边 = pos.y - OFFSET），不压住光标。
    Above,
}

/// 浮层的容器级定位轨道（源卡内与无源卡兜底共用同一套约束模型）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TipTrack {
    /// 轨道左缘（窗口坐标）。
    pub(crate) left: Pixels,
    /// 轨道宽度（窗口坐标，恒 `>= 1`）。
    pub(crate) width: Pixels,
    /// 左侧弹性留白权重（`[0.0, 1.0]`）。
    pub(crate) left_weight: f32,
    /// 右侧弹性留白权重（`[0.0, 1.0]`，与 `left_weight` 之和为 1）。
    pub(crate) right_weight: f32,
    /// 气泡在光标下方还是上方。
    pub(crate) vertical: TipVertical,
    /// 垂直锚边距离：Below 时传给 `.top()`，Above 时传给 `.bottom()`。
    pub(crate) edge_offset: Pixels,
    /// 气泡最大宽度（不超过轨道宽与 `MAX_W`）。
    pub(crate) max_width: Pixels,
}

/// 统一计算浮层轨道：有源卡且交集宽度容得下浮层时锁进源卡，否则锁进窗口。
///
/// 垂直方向直接按真实锚边定位（下方锚 `top`、上方锚 `bottom`），不假设单行或两行高度；
/// 水平方向按光标在安全区内的归一化比例分配左右 `flex_grow` 留白，对任意实际宽度恒不越界。
pub(crate) fn tip_track(
    pos: Point<Pixels>,
    card: Option<Bounds<Pixels>>,
    viewport: Size<Pixels>,
) -> TipTrack {
    let offset = px(OFFSET);
    let pad = px(CARD_PAD);
    let win_left = px(WIN_MARGIN);
    let win_right = (viewport.width - px(WIN_MARGIN)).max(win_left + px(1.0));
    let win_top = px(WIN_MARGIN);
    let win_bottom = (viewport.height - px(WIN_MARGIN)).max(win_top + px(1.0));

    let (safe_left, safe_right) = match card {
        Some(card) => {
            let inter_left = (card.left() + pad).max(win_left);
            let inter_right = (card.right() - pad).min(win_right);
            if inter_right - inter_left >= px(MAX_W) {
                (inter_left, inter_right)
            } else {
                (win_left, win_right)
            }
        }
        None => (win_left, win_right),
    };
    let width = (safe_right - safe_left).max(px(1.0));
    let rel = (pos.x - safe_left).clamp(px(0.0), width);
    let left_weight = f32::from(rel) / f32::from(width);
    let right_weight = 1.0 - left_weight;

    let (safe_top, safe_bottom) = match card {
        Some(card) => {
            let inter_top = (card.top() + pad).max(win_top);
            let inter_bottom = (card.bottom() - pad).min(win_bottom);
            if inter_bottom > inter_top {
                (inter_top, inter_bottom)
            } else {
                (win_top, win_bottom)
            }
        }
        None => (win_top, win_bottom),
    };
    let below_space = (safe_bottom - (pos.y + offset)).max(px(0.0));
    let above_space = ((pos.y - offset) - safe_top).max(px(0.0));
    let win_below = (win_bottom - (pos.y + offset)).max(px(0.0));
    let win_above = ((pos.y - offset) - win_top).max(px(0.0));
    let preferred_h = px(PREFERRED_H);
    let vertical = if below_space >= preferred_h {
        TipVertical::Below
    } else if above_space >= preferred_h || win_above > win_below {
        TipVertical::Above
    } else {
        TipVertical::Below
    };
    let edge_offset = match vertical {
        TipVertical::Below => (pos.y + offset).clamp(win_top, win_bottom),
        TipVertical::Above => (viewport.height - (pos.y - offset))
            .clamp(win_top, (viewport.height - win_top).max(win_top)),
    };

    TipTrack {
        left: safe_left,
        width,
        left_weight,
        right_weight,
        vertical,
        edge_offset,
        max_width: width.min(px(MAX_W)),
    }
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
        let source_card = self.cards.as_ref().and_then(|map| {
            map.borrow()
                .values()
                .find(|b| b.contains(&self.pos))
                .copied()
        });
        let track = tip_track(self.pos, source_card, viewport);
        let bubble = div()
            .id("score-tip")
            .test_support()
            .flex_none()
            .max_w(track.max_width)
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
        let row = div()
            .absolute()
            .left(track.left)
            .w(track.width)
            .flex()
            .flex_row()
            .child(div().h_0().min_w_0().flex_grow(track.left_weight))
            .child(bubble)
            .child(div().h_0().min_w_0().flex_grow(track.right_weight));
        match track.vertical {
            TipVertical::Below => row.top(track.edge_offset),
            TipVertical::Above => row.bottom(track.edge_offset),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_W, OFFSET, ScoreTip, TipTrack, TipVertical, tip_track};
    use gpui_kit::{Bounds, point, px, size};

    /// 按与 flex 轨道完全一致的公式计算任意实际渲染宽度 `w` 的水平区间 `[left, right]`。
    fn placed_span(track: TipTrack, rendered_w: f32) -> (f32, f32) {
        let w = rendered_w.min(f32::from(track.max_width));
        let free = (f32::from(track.width) - w).max(0.0);
        let left = f32::from(track.left) + free * track.left_weight;
        (left, left + w)
    }

    #[test]
    fn tip_track_keeps_any_rendered_width_inside_card_and_under_cursor() {
        let viewport = size(px(1600.0), px(900.0));
        let cards = [
            Bounds::new(point(px(221.0), px(533.0)), size(px(442.0), px(267.0))),
            Bounds::new(point(px(300.0), px(200.0)), size(px(380.0), px(300.0))),
            Bounds::new(point(px(221.0), px(533.0)), size(px(442.0), px(110.0))),
        ];
        // 覆盖中文短单行、英文长两行、极短文案与满宽上限。
        let widths = [64.0_f32, 160.0, 210.0, MAX_W];

        for card in cards {
            let safe_left = f32::from(card.left()) + 4.0;
            let safe_right = f32::from(card.right()) - 4.0;
            for step in 0..=20 {
                let x = safe_left + (safe_right - safe_left) * (step as f32 / 20.0);
                let pos = point(px(x), card.center().y);
                let track = tip_track(pos, Some(card), viewport);
                assert!(
                    (track.left_weight + track.right_weight - 1.0).abs() < 1e-5,
                    "左右留白权重必须归一化：{track:?}"
                );
                assert!(
                    f32::from(track.left) >= safe_left - 0.01
                        && f32::from(track.left + track.width) <= safe_right + 0.01,
                    "轨道必须收在源卡左右安全区内：{track:?} card={card:?}"
                );
                for w in widths {
                    let (left, right) = placed_span(track, w);
                    assert!(
                        left >= safe_left - 0.01 && right <= safe_right + 0.01,
                        "任意宽度 {w}px 都不得跨出源卡：[{left}, {right}] card={card:?}"
                    );
                    assert!(
                        left - 0.01 <= x && x <= right + 0.01,
                        "光标横坐标必须恒落在气泡区间内：x={x} [{left}, {right}] w={w}"
                    );
                }
            }
        }

        // 平移光标时气泡左缘必须严格单调连续移动，无翻边跳变。
        let card = cards[0];
        let xs: Vec<f32> = (0..=10)
            .map(|i| {
                let x = 240.0 + i as f32 * 40.0;
                let track = tip_track(point(px(x), px(603.0)), Some(card), viewport);
                placed_span(track, MAX_W).0
            })
            .collect();
        for pair in xs.windows(2) {
            assert!(
                pair[1] > pair[0] && pair[1] - pair[0] < 30.0,
                "气泡左缘必须连续单调跟随光标：{xs:?}"
            );
        }
    }

    #[test]
    fn tip_track_flips_vertically_and_falls_back_to_window_for_narrow_cards() {
        let viewport = size(px(1000.0), px(800.0));
        // 无源卡：默认在下方，靠近底边（两行高）时翻到上方且距光标恒为 OFFSET。
        let mid = tip_track(point(px(400.0), px(400.0)), None, viewport);
        assert_eq!(mid.vertical, TipVertical::Below);
        assert_eq!(mid.edge_offset, px(400.0 + OFFSET));

        let low = tip_track(point(px(400.0), px(745.0)), None, viewport);
        assert_eq!(low.vertical, TipVertical::Above);
        assert_eq!(low.edge_offset, viewport.height - px(745.0 - OFFSET));

        // 源卡贴近底边：光标在卡底时翻到上方。
        let card = Bounds::new(point(px(200.0), px(500.0)), size(px(442.0), px(267.0)));
        let near_card_bottom = tip_track(point(px(420.0), px(740.0)), Some(card), viewport);
        assert_eq!(near_card_bottom.vertical, TipVertical::Above);
        assert_eq!(
            near_card_bottom.edge_offset,
            viewport.height - px(740.0 - OFFSET)
        );

        // 窄卡（宽度小于 MAX_W）且贴近窗口右沿：退回窗口安全区，仍不越界且覆盖光标 x。
        let narrow = Bounds::new(point(px(910.0), px(300.0)), size(px(80.0), px(120.0)));
        let p = point(px(960.0), px(340.0));
        let narrow_track = tip_track(p, Some(narrow), viewport);
        let (left, right) = placed_span(narrow_track, MAX_W);
        assert!(
            left >= 8.0 - 0.01 && right <= 992.0 + 0.01,
            "[{left}, {right}]"
        );
        assert!(left - 0.01 <= 960.0 && 960.0 <= right + 0.01);

        // 短卡中间：卡片上下都不够 PREFERRED_H 时，按视口剩余空间择大，不盖光标。
        let short_card = Bounds::new(point(px(221.0), px(640.0)), size(px(442.0), px(110.0)));
        let short_track = tip_track(point(px(442.0), px(695.0)), Some(short_card), viewport);
        assert_eq!(short_track.vertical, TipVertical::Above);
        assert!(f32::from(short_track.left) >= 225.0 - 0.01);
        assert!(f32::from(short_track.left + short_track.width) <= 659.0 + 0.01);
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
}

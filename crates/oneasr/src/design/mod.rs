//! 设计层：排版与尺寸 token，加上一层的取色入口。
//!
//! 颜色来自 [`tokens::color`]，与 `docs/design/visual.md` §1 逐项对应
//! （青绿一支色相 + 三档灰 + 三档线）。不跟库默认主题走：默认主题是
//! shadcn neutral，`accent` 是浅灰，落进界面就是“选中行和热力图一片灰”。
//!
//! 布局与字号同样由本项目定（间距 4 基数、字号三档）。

pub mod motion;
pub mod tokens;

use std::sync::Arc;

use gpui_kit::App;
use gpui_kit::FontFeatures;
use gpui_kit::Hsla;

/// 表格、时间码、统计数字用的等宽数字（OpenType `tnum`）。
///
/// 比例数字会让同一列在刷新时左右跳；`tnum` 让所有数字占同一个宽度。
pub fn tabular() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".into(), 1)]))
}

/// 一屏里会用到的几档颜色，全部来自当前 gpui-kit 主题。
/// 主题取色结果。字段按主题一次取全，具体屏幕用到哪几个由屏幕决定。
#[derive(Clone, Copy)]
#[allow(dead_code)]
pub struct Ink {
    /// 页面底色。
    pub bg: Hsla,
    /// 卡片 / 面板底色。
    pub surface: Hsla,
    /// 比 surface 深一档的填充（次级面板）。
    pub raised: Hsla,
    /// 可点元素的悬停/空态底；比 `raised` 再深一档。
    pub hover: Hsla,
    pub border: Hsla,
    /// 控件描边：比 `border` 深一档。浅底胶囊压在浅底选中行上时，
    /// 1px 的 `border` 几乎看不见，轮廓要靠这一档才立得住。
    pub control: Hsla,
    pub fg: Hsla,
    pub muted: Hsla,
    pub faint: Hsla,
    pub accent: Hsla,
    pub accent_fg: Hsla,
    /// 强调色的浅底（选中行、徽标）。
    pub accent_soft: Hsla,
    pub success: Hsla,
    pub success_soft: Hsla,
    pub danger: Hsla,
    pub danger_soft: Hsla,
    pub warn: Hsla,
    pub warn_soft: Hsla,
}

pub fn ink(_cx: &App) -> Ink {
    use tokens::color;
    Ink {
        bg: color::GROUND.into(),
        surface: color::SURFACE.into(),
        raised: color::RAISED.into(),
        hover: color::HOVER.into(),
        border: color::BORDER.into(),
        control: color::CONTROL.into(),
        fg: color::TEXT.into(),
        muted: color::MUTED.into(),
        faint: color::FAINT.into(),
        accent: color::ACCENT.into(),
        accent_fg: color::ACCENT_INK.into(),
        accent_soft: color::ACCENT_SOFT.into(),
        success: color::POSITIVE.into(),
        success_soft: color::POSITIVE_SOFT.into(),
        danger: color::NEGATIVE.into(),
        danger_soft: color::NEGATIVE_SOFT.into(),
        warn: color::WARNING.into(),
        warn_soft: color::WARNING_SOFT.into(),
    }
}

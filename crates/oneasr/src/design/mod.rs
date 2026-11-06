//! 设计层：排版与尺寸 token，加上一层"当前主题的取色入口"。
//!
//! 颜色**不再由本项目自带一套**：界面跟随 gpui-kit 的主题（`cx.theme()`），
//! 换主题就是换库的 theme，而不是改我们自己的调色板。这里只把常用的几档
//! 起个短名字，避免每个组件里写 `cx.theme().muted_foreground`。
//!
//! 布局与字号仍然由本项目定（间距 4 基数、字号 7 档），因为它们是"这个产品怎么排"，
//! 不是"这个库长什么样"。

// 动画执行要到动效层接入后才用到这些常量。
#[allow(dead_code)]
pub mod motion;
pub mod tokens;

use gpui_kit::component::{ActiveTheme, Theme};
use gpui_kit::{App, Hsla};

/// 一屏里会用到的几档颜色，全部来自当前 gpui-kit 主题。
/// 主题取色结果。字段按主题一次取全，具体屏幕用到哪几个由屏幕决定。
#[derive(Clone, Copy)]
#[allow(dead_code)]
pub struct Ink {
    /// 页面底色。
    pub bg: Hsla,
    /// 卡片 / 面板底色。
    pub surface: Hsla,
    /// 比 surface 深一档的填充（次级面板、悬停底）。
    pub raised: Hsla,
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

pub fn ink(cx: &App) -> Ink {
    let t: &Theme = cx.theme();
    Ink {
        bg: t.background,
        surface: t.popover,
        raised: t.secondary,
        border: t.border,
        control: t.muted_foreground.opacity(0.42),
        fg: t.foreground,
        muted: t.muted_foreground,
        faint: t.muted_foreground.opacity(0.72),
        accent: t.accent,
        accent_fg: t.accent_foreground,
        accent_soft: t.secondary,
        success: t.success,
        success_soft: t.success.opacity(0.14),
        danger: t.danger,
        danger_soft: t.danger.opacity(0.14),
        warn: t.warning,
        warn_soft: t.warning.opacity(0.14),
    }
}

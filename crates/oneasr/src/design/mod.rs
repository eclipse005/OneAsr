pub mod motion;
pub mod theme;
pub mod tokens;

use gpui_kit::Global;

use gpui_kit::App;
use gpui_kit::FontFeatures;
use gpui_kit::Hsla;

use crate::design::tokens::fs;

pub fn tabular() -> FontFeatures {
    FontFeatures::new([(gpui_kit::FontFeatureTag::expect_valid(*b"tnum"), 1)])
}

pub fn line_body() -> gpui_kit::DefiniteLength {
    gpui_kit::px(fs::BODY * fs::LINE_BODY).into()
}

pub fn line_meta() -> gpui_kit::DefiniteLength {
    gpui_kit::px(fs::META * fs::LINE_META).into()
}

#[derive(Clone, Copy)]
struct AppColors {
    faint: Hsla,
    danger_soft: Hsla,
    warn_soft: Hsla,
    stats: [Hsla; 5],
}

impl Global for AppColors {}

#[derive(Clone, Copy)]
pub struct Ink {
    pub bg: Hsla,

    pub surface: Hsla,

    pub raised: Hsla,

    pub hover: Hsla,

    /// 列表 / 卡片行容器悬停层（半透明前景叠底），给行内按钮留出更深的 `hover` 状态层。
    pub row_hover: Hsla,
    pub border: Hsla,

    pub control: Hsla,
    pub fg: Hsla,
    pub muted: Hsla,
    pub faint: Hsla,
    pub accent: Hsla,
    pub accent_fg: Hsla,
    pub on_accent: Hsla,

    pub accent_soft: Hsla,
    pub success: Hsla,
    pub danger: Hsla,
    pub danger_soft: Hsla,
    pub warn: Hsla,
    pub warn_soft: Hsla,
    pub stats: [Hsla; 5],
}

pub fn ink(cx: &App) -> Ink {
    use gpui_kit::component::ActiveTheme as _;

    let theme = cx.theme();
    Ink {
        bg: theme.background,
        surface: theme.popover,
        raised: theme.muted,
        hover: theme.secondary_hover,
        row_hover: theme.list_hover,
        border: theme.border,
        control: theme.input,
        fg: theme.foreground,
        muted: theme.muted_foreground,
        faint: cx
            .try_global::<AppColors>()
            .map(|c| c.faint)
            .unwrap_or_else(|| tokens::color::FAINT.into()),
        accent: theme.primary,
        accent_fg: theme.accent_foreground,
        on_accent: theme.primary_foreground,
        accent_soft: theme.accent,
        success: theme.success,
        danger: theme.danger,
        danger_soft: cx
            .try_global::<AppColors>()
            .map(|c| c.danger_soft)
            .unwrap_or_else(|| tokens::color::NEGATIVE_SOFT.into()),
        warn: theme.warning,
        warn_soft: cx
            .try_global::<AppColors>()
            .map(|c| c.warn_soft)
            .unwrap_or_else(|| tokens::color::WARNING_SOFT.into()),
        stats: cx
            .try_global::<AppColors>()
            .map(|c| c.stats)
            .unwrap_or_else(|| {
                [
                    tokens::color::STATS_0.into(),
                    tokens::color::STATS_1.into(),
                    tokens::color::STATS_2.into(),
                    tokens::color::STATS_3.into(),
                    tokens::color::STATS_4.into(),
                ]
            }),
    }
}

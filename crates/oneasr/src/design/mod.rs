pub mod motion;
pub mod motion_pref;
pub mod theme;
pub mod tokens;

use gpui_kit::Global;

use std::sync::Arc;

use gpui_kit::App;
use gpui_kit::FontFeatures;
use gpui_kit::Hsla;

pub fn tabular() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".into(), 1)]))
}

#[derive(Clone, Copy)]
struct AppColors {
    faint: Hsla,
    danger_soft: Hsla,
    warn_soft: Hsla,
}

impl Global for AppColors {}

#[derive(Clone, Copy)]
pub struct Ink {
    pub bg: Hsla,

    pub surface: Hsla,

    pub raised: Hsla,

    pub hover: Hsla,
    pub border: Hsla,

    pub control: Hsla,
    pub fg: Hsla,
    pub muted: Hsla,
    pub faint: Hsla,
    pub accent: Hsla,
    pub accent_fg: Hsla,
    /// 放在 `accent` 实底上的前景色（白），与深墨色的 `accent_fg` 区分。
    pub on_accent: Hsla,

    pub accent_soft: Hsla,
    pub success: Hsla,
    pub danger: Hsla,
    pub danger_soft: Hsla,
    pub warn: Hsla,
    pub warn_soft: Hsla,
}

pub fn ink(cx: &App) -> Ink {
    use gpui_kit::component::ActiveTheme as _;

    let theme = cx.theme();
    Ink {
        bg: theme.background,
        surface: theme.popover,
        raised: theme.muted,
        hover: theme.secondary_hover,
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
    }
}

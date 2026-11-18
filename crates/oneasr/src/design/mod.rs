pub mod motion;
pub mod tokens;

use std::sync::Arc;

use gpui_kit::App;
use gpui_kit::FontFeatures;
use gpui_kit::Hsla;

pub fn tabular() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".into(), 1)]))
}

#[derive(Clone, Copy)]
#[allow(dead_code)]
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

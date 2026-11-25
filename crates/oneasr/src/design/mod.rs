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
        on_accent: color::SURFACE.into(),
        accent_soft: color::ACCENT_SOFT.into(),
        success: color::POSITIVE.into(),
        danger: color::NEGATIVE.into(),
        danger_soft: color::NEGATIVE_SOFT.into(),
        warn: color::WARNING.into(),
        warn_soft: color::WARNING_SOFT.into(),
    }
}

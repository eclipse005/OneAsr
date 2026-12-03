//! OneAsr 内置主题定义。
//!
//! 五套主题各有稳定 ID、名称和明暗归属。`Ink` 从 `cx.theme()` 取语义色，
//! 少数没有对应语义 token 的颜色放在 `AppColors` 全局里。

use gpui_kit::App;
use gpui_kit::component::{Theme, ThemeMode};

/// 五套内置风格的稳定 ID。写入 `settings.json` 的是这里的 ID，不是显示名。
pub const ID_CELADON: &str = "celadon";
pub const ID_PAPER: &str = "paper";
pub const ID_MOONLIGHT: &str = "moonlight";
pub const ID_PINE_SOOT: &str = "pine-soot";
pub const ID_DUSK_HILL: &str = "dusk-hill";
pub const DEFAULT_THEME_ID: &str = ID_CELADON;

/// 主题清单。顺序就是设置页展示顺序。
pub const ALL: [AppTheme; 5] = [
    AppTheme {
        id: ID_CELADON,
        name: "OneAsr Celadon",
        mode: ThemeMode::Light,
    },
    AppTheme {
        id: ID_PAPER,
        name: "OneAsr Paper",
        mode: ThemeMode::Light,
    },
    AppTheme {
        id: ID_MOONLIGHT,
        name: "OneAsr Moonlight",
        mode: ThemeMode::Light,
    },
    AppTheme {
        id: ID_PINE_SOOT,
        name: "OneAsr Pine Soot",
        mode: ThemeMode::Dark,
    },
    AppTheme {
        id: ID_DUSK_HILL,
        name: "OneAsr Dusk Hill",
        mode: ThemeMode::Dark,
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AppTheme {
    pub id: &'static str,
    pub name: &'static str,
    pub mode: ThemeMode,
}

impl AppTheme {
    /// 未知 ID 一律回退到青瓷，避免旧配置或手改配置让应用起不来。
    pub fn from_id(id: &str) -> Self {
        ALL.iter()
            .find(|theme| theme.id == id)
            .copied()
            .unwrap_or(ALL[0])
    }
}

/// 启动时应用持久化的主题。全局色由 `apply_palette` 一并写入。
pub fn init(cx: &mut App) {
    apply_by_id(DEFAULT_THEME_ID, cx);
}

/// 按稳定 ID 应用主题。选择不存在的 ID 时回退到默认主题。
pub fn apply_by_id(id: &str, cx: &mut App) {
    let theme = AppTheme::from_id(id);
    apply_palette(palette_for(theme.id), theme.mode, cx);
}

/// 主题的全部颜色角色。青瓷严格取 `tokens::color` 常量，保证与重构前逐像素一致。
#[derive(Clone, Copy)]
struct Palette {
    ground: gpui_kit::Hsla,
    surface: gpui_kit::Hsla,
    raised: gpui_kit::Hsla,
    hover: gpui_kit::Hsla,
    border: gpui_kit::Hsla,
    control: gpui_kit::Hsla,
    text: gpui_kit::Hsla,
    muted: gpui_kit::Hsla,
    faint: gpui_kit::Hsla,
    accent: gpui_kit::Hsla,
    accent_ink: gpui_kit::Hsla,
    accent_soft: gpui_kit::Hsla,
    accent_track: gpui_kit::Hsla,
    positive: gpui_kit::Hsla,
    negative: gpui_kit::Hsla,
    negative_soft: gpui_kit::Hsla,
    warning: gpui_kit::Hsla,
    warning_soft: gpui_kit::Hsla,
}

fn palette_for(id: &str) -> Palette {
    use crate::design::tokens::color;

    fn hex(v: u32) -> gpui_kit::Hsla {
        color::hex(v).into()
    }

    match id {
        ID_PAPER => Palette {
            ground: hex(0xF5F1E8),
            surface: hex(0xFFFDF7),
            raised: hex(0xEEE8DA),
            hover: hex(0xE6DDC9),
            border: hex(0xDCD2BC),
            control: hex(0xC9BDA3),
            text: hex(0x2B241B),
            muted: hex(0x6E6150),
            faint: hex(0x766956),
            accent: hex(0x9A3412),
            accent_ink: hex(0x7C2D12),
            accent_soft: hex(0xFBE9D7),
            accent_track: hex(0xF0D6BE),
            positive: hex(0x3F6212),
            negative: hex(0xB91C1C),
            negative_soft: hex(0xFEE2E2),
            warning: hex(0x92400E),
            warning_soft: hex(0xFEF3C7),
        },
        ID_MOONLIGHT => Palette {
            ground: hex(0xF2F6FA),
            surface: hex(0xFFFFFF),
            raised: hex(0xE9EFF5),
            hover: hex(0xDDE7F0),
            border: hex(0xD3DEE8),
            control: hex(0xB9C9D6),
            text: hex(0x14202B),
            muted: hex(0x5B6B7A),
            faint: hex(0x5C6C7C),
            accent: hex(0x1D4ED8),
            accent_ink: hex(0x1E3A8A),
            accent_soft: hex(0xDBEAFE),
            accent_track: hex(0xBFDBFE),
            positive: hex(0x15803D),
            negative: hex(0xB91C1C),
            negative_soft: hex(0xFEE2E2),
            warning: hex(0xA16207),
            warning_soft: hex(0xFEF3C7),
        },
        ID_PINE_SOOT => Palette {
            ground: hex(0x121B19),
            surface: hex(0x1B2724),
            raised: hex(0x23312D),
            hover: hex(0x2E3E39),
            border: hex(0x34443F),
            control: hex(0x455951),
            text: hex(0xE6EFEA),
            muted: hex(0x9BADA5),
            faint: hex(0x7D8F87),
            accent: hex(0x34D399),
            accent_ink: hex(0x6EE7B7),
            accent_soft: hex(0x1E3A32),
            accent_track: hex(0x275048),
            positive: hex(0x4ADE80),
            negative: hex(0xF87171),
            negative_soft: hex(0x3F1D1D),
            warning: hex(0xFBBF24),
            warning_soft: hex(0x3A2E12),
        },
        ID_DUSK_HILL => Palette {
            ground: hex(0x171526),
            surface: hex(0x211E33),
            raised: hex(0x2A2740),
            hover: hex(0x363153),
            border: hex(0x3B3658),
            control: hex(0x554E75),
            text: hex(0xEEEAF7),
            muted: hex(0xA9A2C4),
            faint: hex(0x8B83A8),
            accent: hex(0xFB923C),
            accent_ink: hex(0xFDBA74),
            accent_soft: hex(0x3A2A24),
            accent_track: hex(0x5A3A28),
            positive: hex(0x4ADE80),
            negative: hex(0xF87171),
            negative_soft: hex(0x3F1D24),
            warning: hex(0xFCD34D),
            warning_soft: hex(0x3A3016),
        },
        _ => Palette {
            ground: color::GROUND.into(),
            surface: color::SURFACE.into(),
            raised: color::RAISED.into(),
            hover: color::HOVER.into(),
            border: color::BORDER.into(),
            control: color::CONTROL.into(),
            text: color::TEXT.into(),
            muted: color::MUTED.into(),
            faint: color::FAINT.into(),
            accent: color::ACCENT.into(),
            accent_ink: color::ACCENT_INK.into(),
            accent_soft: color::ACCENT_SOFT.into(),
            accent_track: color::ACCENT_TRACK.into(),
            positive: color::POSITIVE.into(),
            negative: color::NEGATIVE.into(),
            negative_soft: color::NEGATIVE_SOFT.into(),
            warning: color::WARNING.into(),
            warning_soft: color::WARNING_SOFT.into(),
        },
    }
}

fn apply_palette(p: Palette, mode: ThemeMode, cx: &mut App) {
    use crate::design::AppColors;

    let app_colors = AppColors {
        faint: p.faint,
        danger_soft: p.negative_soft,
        warn_soft: p.warning_soft,
    };
    if cx.has_global::<AppColors>() {
        *cx.global_mut::<AppColors>() = app_colors;
    } else {
        cx.set_global(app_colors);
    }

    // mode 变化会让 Theme::update 在 closure 后重新装载该 mode 的默认主题，
    // 覆盖同一 closure 里写入的颜色。因此先切换 mode，再单独应用调色板。
    Theme::update(cx, |theme| theme.mode = mode);

    Theme::update(cx, |theme| {
        theme.primary = p.accent;
        theme.primary_hover = p.accent_ink;
        theme.primary_active = p.accent_ink;
        theme.primary_foreground = p.surface;
        theme.button_primary_foreground = p.surface;

        theme.tokens.primary = p.accent.into();
        theme.tokens.primary_hover = p.accent_ink.into();
        theme.tokens.primary_active = p.accent_ink.into();
        theme.tokens.primary_foreground = p.surface.into();
        theme.tokens.button_primary = p.accent.into();
        theme.tokens.button_primary_hover = p.accent_ink.into();
        theme.tokens.button_primary_active = p.accent_ink.into();
        theme.tokens.button_primary_foreground = p.surface.into();
        theme.tokens.button_active = p.accent_soft.into();

        theme.tokens.button = p.surface.into();
        theme.tokens.button_foreground = p.text.into();
        theme.tokens.button_hover = p.hover.into();
        theme.tokens.button_secondary = p.raised.into();
        theme.tokens.button_secondary_foreground = p.text.into();
        theme.tokens.button_secondary_hover = p.hover.into();
        theme.tokens.button_secondary_active = p.accent_soft.into();
        theme.tokens.button_danger = p.negative.into();
        theme.tokens.button_danger_foreground = p.surface.into();
        theme.tokens.button_danger_hover = p.negative.into();
        theme.tokens.button_danger_active = p.negative.into();
        theme.tokens.accent = p.accent_soft.into();
        theme.tokens.accent_foreground = p.accent_ink.into();

        theme.accent = p.accent_soft;
        theme.accent_foreground = p.accent_ink;

        theme.background = p.ground;
        theme.foreground = p.text;
        theme.popover = p.surface;
        theme.popover_foreground = p.text;
        theme.border = p.border;
        theme.input = p.control;
        theme.ring = p.accent;
        theme.caret = p.text;
        theme.muted = p.raised;
        theme.muted_foreground = p.muted;
        theme.secondary = p.raised;
        theme.secondary_hover = p.hover;
        theme.secondary_active = p.accent_soft;
        theme.secondary_foreground = p.text;
        theme.danger = p.negative;
        theme.danger_foreground = p.surface;
        theme.success = p.positive;
        theme.success_foreground = p.surface;
        theme.warning = p.warning;
        theme.warning_foreground = p.surface;
        theme.info = p.accent;
        theme.info_foreground = p.surface;
        theme.sidebar = p.ground;
        theme.sidebar_foreground = p.text;
        theme.sidebar_border = p.border;
        theme.sidebar_accent = p.accent_soft;
        theme.sidebar_accent_foreground = p.accent_ink;
        theme.list_hover = p.hover;
        theme.list_active = p.accent_soft;
        theme.list_active_border = p.accent;
        theme.list_head = p.raised;
        theme.list_even = p.surface;
        theme.table = p.surface;
        theme.table_head = p.raised;
        theme.table_hover = p.hover;
        theme.table_active = p.accent_soft;
        theme.table_active_border = p.accent;
        theme.table_row_border = p.border;
        theme.tab_bar = p.raised;
        theme.tab_bar_segmented = p.raised;
        theme.tab_active = p.accent_soft;
        theme.tab_active_foreground = p.accent_ink;
        theme.tab_foreground = p.muted;
        theme.selection = p.accent_soft;
        theme.scrollbar = p.raised;
        theme.scrollbar_thumb = p.control;
        theme.scrollbar_thumb_hover = p.muted;
        theme.skeleton = p.raised;
        theme.slider_bar = p.accent_track;
        theme.slider_thumb = p.accent;
        theme.switch = p.control;
        theme.switch_thumb = p.surface;
        theme.progress_bar = p.accent;
        theme.group_box = p.raised;
        theme.group_box_foreground = p.text;
        theme.title_bar = p.ground;
        theme.title_bar_border = p.border;
        theme.status_bar = p.ground;
        theme.status_bar_border = p.border;
        theme.link = p.accent;
        theme.link_hover = p.accent_ink;
        theme.link_active = p.accent_ink;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_are_five_distinct_themes() {
        assert_eq!(ALL.len(), 5);
        let mut ids = std::collections::BTreeSet::new();
        let mut names = std::collections::BTreeSet::new();
        for theme in ALL {
            assert!(ids.insert(theme.id), "主题 ID 重复: {}", theme.id);
            assert!(names.insert(theme.name), "主题名重复: {}", theme.name);
        }
    }

    #[test]
    fn unknown_theme_id_falls_back_to_default() {
        assert_eq!(AppTheme::from_id("not-a-theme").id, DEFAULT_THEME_ID);
    }

    #[test]
    fn celadon_palette_matches_original_constants() {
        use crate::design::tokens::color;

        let p = palette_for(ID_CELADON);
        assert_eq!(p.ground, color::GROUND.into());
        assert_eq!(p.surface, color::SURFACE.into());
        assert_eq!(p.accent, color::ACCENT.into());
        assert_eq!(p.accent_soft, color::ACCENT_SOFT.into());
        assert_eq!(p.text, color::TEXT.into());
    }

    #[test]
    fn each_theme_has_a_distinct_palette() {
        let mut seen = std::collections::BTreeSet::new();
        for theme in ALL {
            let p = palette_for(theme.id);
            let key = format!("{:?}{:?}{:?}{:?}", p.ground, p.surface, p.accent, p.text);
            assert!(seen.insert(key), "主题调色板重复: {}", theme.id);
        }
    }

    fn contrast_ratio(a: gpui_kit::Hsla, b: gpui_kit::Hsla) -> f32 {
        fn channel(v: f32) -> f32 {
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        }
        fn lum(c: gpui_kit::Hsla) -> f32 {
            let c: gpui_kit::Rgba = c.into();
            0.2126 * channel(c.r) + 0.7152 * channel(c.g) + 0.0722 * channel(c.b)
        }
        let (la, lb) = (lum(a), lum(b));
        let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn every_theme_text_meets_wcag_aa() {
        for theme in ALL {
            let p = palette_for(theme.id);
            for (name, ink) in [
                ("text", p.text),
                ("muted", p.muted),
                ("faint", p.faint),
                ("accent", p.accent),
            ] {
                let on_surface = contrast_ratio(ink, p.surface);
                assert!(
                    on_surface >= 4.5,
                    "{} 的 {} 在 surface 上只有 {:.2}:1",
                    theme.id,
                    name,
                    on_surface
                );
                let on_ground = contrast_ratio(ink, p.ground);
                assert!(
                    on_ground >= 4.5,
                    "{} 的 {} 在 ground 上只有 {:.2}:1",
                    theme.id,
                    name,
                    on_ground
                );
            }
            let on_accent = contrast_ratio(p.surface, p.accent);
            assert!(
                on_accent >= 4.5,
                "{} 的 surface 在 accent 上只有 {:.2}:1",
                theme.id,
                on_accent
            );
        }
    }

    #[gpui_kit::test]
    fn applying_theme_id_switches_the_active_mode(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::component::Theme;

        cx.update(gpui_kit::init);
        cx.update(super::init);
        cx.update(|cx| assert!(!Theme::global(cx).is_dark()));
        cx.update(|cx| apply_by_id(ID_PINE_SOOT, cx));
        cx.update(|cx| assert!(Theme::global(cx).is_dark()));
    }
}

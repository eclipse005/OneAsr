use gpui_kit::App;
use gpui_kit::component::{Theme, ThemeMode};

pub const ID_CELADON: &str = "celadon";
pub const ID_PAPER: &str = "paper";
pub const ID_MOONLIGHT: &str = "moonlight";
pub const ID_PINE_SOOT: &str = "pine-soot";
pub const ID_DUSK_HILL: &str = "dusk-hill";
pub const DEFAULT_THEME_ID: &str = ID_CELADON;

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
    pub fn from_id(id: &str) -> Self {
        ALL.iter()
            .find(|theme| theme.id == id)
            .copied()
            .unwrap_or(ALL[0])
    }
}

pub fn init(cx: &mut App) {
    apply_by_id(DEFAULT_THEME_ID, cx);
}

pub fn apply_by_id(id: &str, cx: &mut App) {
    let theme = AppTheme::from_id(id);
    apply_palette(palette_for(theme.id), theme.mode, cx);
}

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
    stats: [gpui_kit::Hsla; 5],
}

fn palette_for(id: &str) -> Palette {
    use crate::design::tokens::color;

    fn hex(v: u32) -> gpui_kit::Hsla {
        color::hex(v).into()
    }

    match id {
        ID_PAPER => Palette {
            ground: hex(0xEFE9D9),
            surface: hex(0xFFFDF7),
            raised: hex(0xF5EFE1),
            hover: hex(0xE4DAC3),
            border: hex(0xE8DFCF),
            control: hex(0xD8CDB6),
            text: hex(0x2B241B),
            muted: hex(0x6E6150),
            faint: hex(0x6F6250),
            accent: hex(0x9A3412),
            accent_ink: hex(0x7C2D12),
            accent_soft: hex(0xFBE9D7),
            accent_track: hex(0xF0D6BE),
            positive: hex(0x3F6212),
            negative: hex(0xB91C1C),
            negative_soft: hex(0xFEE2E2),
            warning: hex(0x92400E),
            warning_soft: hex(0xFEF3C7),
            stats: [
                hex(0xEAE3D2),
                hex(0xF5D6BE),
                hex(0xE6A67C),
                hex(0xC66536),
                hex(0x9A3412),
            ],
        },
        ID_MOONLIGHT => Palette {
            ground: hex(0xE9EFF6),
            surface: hex(0xFFFFFF),
            raised: hex(0xE3EBF3),
            hover: hex(0xD7E3EF),
            border: hex(0xD9E3EB),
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
            stats: [
                hex(0xE2E9F2),
                hex(0xC7DCFC),
                hex(0x8CB4F5),
                hex(0x4A7FE8),
                hex(0x1D4ED8),
            ],
        },
        ID_PINE_SOOT => Palette {
            ground: hex(0x0F1816),
            surface: hex(0x1B2724),
            raised: hex(0x23312D),
            hover: hex(0x2E3E39),
            border: hex(0x3B4D47),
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
            stats: [
                hex(0x24332F),
                hex(0x1C4339),
                hex(0x1E6B55),
                hex(0x269F79),
                hex(0x34D399),
            ],
        },
        ID_DUSK_HILL => Palette {
            ground: hex(0x12101E),
            surface: hex(0x211E33),
            raised: hex(0x2A2740),
            hover: hex(0x363153),
            border: hex(0x47416B),
            control: hex(0x554E75),
            text: hex(0xEEEAF7),
            muted: hex(0xA9A2C4),
            faint: hex(0x8B83A8),
            accent: hex(0xFB923C),
            accent_ink: hex(0xFDBA74),
            accent_soft: hex(0x3A3244),
            accent_track: hex(0x5A3A28),
            positive: hex(0x4ADE80),
            negative: hex(0xF87171),
            negative_soft: hex(0x3F1D24),
            warning: hex(0xFCD34D),
            warning_soft: hex(0x3A3016),
            stats: [
                hex(0x2C2843),
                hex(0x4A3333),
                hex(0x7A462B),
                hex(0xBA682E),
                hex(0xFB923C),
            ],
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
            stats: [
                color::STATS_0.into(),
                color::STATS_1.into(),
                color::STATS_2.into(),
                color::STATS_3.into(),
                color::STATS_4.into(),
            ],
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemePreview {
    pub ground: gpui_kit::Hsla,
    pub surface: gpui_kit::Hsla,
    pub accent: gpui_kit::Hsla,
}

pub fn preview(id: &str) -> ThemePreview {
    let p = palette_for(AppTheme::from_id(id).id);
    ThemePreview {
        ground: p.ground,
        surface: p.surface,
        accent: p.accent,
    }
}

/// 模态遮罩：纯黑乘透明度。明暗两套只改 alpha，不从调色板另取一个灰。
fn overlay_scrim(alpha: f32) -> gpui_kit::Hsla {
    gpui_kit::black().alpha(alpha)
}

/// 保持色相与饱和度，让实心按钮按下时比悬停时更深。
fn deeper(mut color: gpui_kit::Hsla, amount: f32) -> gpui_kit::Hsla {
    color.l *= 1.0 - amount;
    color
}

fn apply_palette(p: Palette, mode: ThemeMode, cx: &mut App) {
    use crate::design::{AppColors, tokens};

    let scrim = if matches!(mode, ThemeMode::Dark) {
        0.45
    } else {
        0.27
    };

    let app_colors = AppColors {
        faint: p.faint,
        danger_soft: p.negative_soft,
        warn_soft: p.warning_soft,
        stats: p.stats,
    };
    if cx.has_global::<AppColors>() {
        *cx.global_mut::<AppColors>() = app_colors;
    } else {
        cx.set_global(app_colors);
    }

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
        theme.tokens.button_primary_active = deeper(p.accent_ink, 0.12).into();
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
        theme.tokens.button_danger_hover = deeper(p.negative, 0.08).into();
        theme.tokens.button_danger_active = deeper(p.negative, 0.17).into();
        theme.tokens.accent = p.accent_soft.into();
        theme.tokens.accent_foreground = p.accent_ink.into();

        theme.accent = p.accent_soft;
        theme.accent_foreground = p.accent_ink;

        theme.background = p.ground;
        theme.foreground = p.text;
        theme.overlay = overlay_scrim(scrim);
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
        // 列表行悬停走状态层而非不透明 hover：行内 Ghost 按钮叠自己的状态层时不会被同色吞掉。
        theme.list_hover = p.text.opacity(tokens::state_layer::ROW_HOVER);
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
        theme.selection = p.accent.alpha(if matches!(mode, ThemeMode::Dark) {
            0.32
        } else {
            0.22
        });
        theme.scrollbar = gpui_kit::transparent_black();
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
    fn overlay_scrim_stays_pure_black() {
        for alpha in [0.27_f32, 0.45] {
            let color = overlay_scrim(alpha);
            assert_eq!(color.h, 0.0);
            assert_eq!(color.s, 0.0);
            assert_eq!(color.l, 0.0);
            assert!((color.a - alpha).abs() < 1e-6, "alpha {alpha}");
            let rgba: gpui_kit::Rgba = color.into();
            assert!(rgba.r.abs() < 1e-5 && rgba.g.abs() < 1e-5 && rgba.b.abs() < 1e-5);
            assert!((rgba.a - alpha).abs() < 1e-4);
        }
    }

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
        assert_eq!(p.stats[0], color::STATS_0.into());
        assert_eq!(p.stats[4], color::STATS_4.into());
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

    fn luminance(c: gpui_kit::Hsla) -> f32 {
        let c: gpui_kit::Rgba = c.into();
        fn channel(v: f32) -> f32 {
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * channel(c.r) + 0.7152 * channel(c.g) + 0.0722 * channel(c.b)
    }

    fn border_band(mode: ThemeMode) -> (f32, f32) {
        match mode {
            ThemeMode::Light => (1.10, 1.32),
            ThemeMode::Dark => (1.55, 1.95),
        }
    }

    #[test]
    fn every_theme_lifts_the_card_surface_off_the_page_ground() {
        for theme in ALL {
            let p = palette_for(theme.id);
            let r = contrast_ratio(p.surface, p.ground);
            assert!(
                r >= 1.15,
                "{} 的 surface/ground = {r:.3}:1 < 1.15，卡片会跟页面底熬成一片",
                theme.id
            );
            assert!(
                luminance(p.surface) > luminance(p.ground),
                "{} 的卡面必须比页面底色更亮",
                theme.id
            );
        }
    }

    #[test]
    fn every_theme_border_stays_a_visible_hairline() {
        for theme in ALL {
            let p = palette_for(theme.id);
            let r = contrast_ratio(p.border, p.surface);
            let (lo, hi) = border_band(theme.mode);
            assert!(
                (lo..=hi).contains(&r),
                "{} 的 border/surface = {r:.3}:1，应在 {lo:.2}–{hi:.2}（亮色上限防「土褐描边」，暗色下限防分隔线消失）",
                theme.id
            );
            match theme.mode {
                ThemeMode::Light => assert!(
                    luminance(p.border) < luminance(p.surface),
                    "{} 是亮色主题，描边应比卡面暗",
                    theme.id
                ),
                ThemeMode::Dark => assert!(
                    luminance(p.border) > luminance(p.surface),
                    "{} 是暗色主题，描边应比卡面亮（否则列表分隔线看不见）",
                    theme.id
                ),
            }
            let control = contrast_ratio(p.control, p.surface);
            assert!(
                control >= 1.45,
                "{} 的 control/surface = {control:.3}:1 太淡，输入框会看不出",
                theme.id
            );
            let accent_soft = contrast_ratio(p.accent_soft, p.surface);
            assert!(
                accent_soft >= 1.12,
                "{} 的 accent_soft/surface = {accent_soft:.3}:1 太淡，选中行看不出来",
                theme.id
            );
        }
    }

    #[test]
    fn hover_surfaces_stay_visible_on_ground_and_surface_in_every_theme() {
        for theme in ALL {
            let p = palette_for(theme.id);
            let on_ground = contrast_ratio(p.hover, p.ground);
            let on_surface = contrast_ratio(p.hover, p.surface);
            assert!(
                on_ground >= 1.08,
                "{} 的 hover/ground = {on_ground:.3}:1 太淡",
                theme.id
            );
            assert!(
                on_surface >= 1.08,
                "{} 的 hover/surface = {on_surface:.3}:1 太淡",
                theme.id
            );
        }
    }

    #[test]
    fn every_theme_has_a_theme_preview() {
        let mut seen = std::collections::BTreeSet::new();
        for theme in ALL {
            let p = preview(theme.id);
            assert_eq!(
                p,
                preview(theme.id),
                "预览色必须稳定：{} 两次取值不同",
                theme.id
            );
            let key = format!("{:?}{:?}{:?}", p.ground, p.surface, p.accent);
            assert!(seen.insert(key), "主题预览色重复：{}", theme.id);
        }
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

    #[test]
    fn every_theme_stats_ladder_is_monotonic() {
        for theme in ALL {
            let p = palette_for(theme.id);
            for pair in p.stats.windows(2) {
                match theme.mode {
                    ThemeMode::Light => assert!(
                        luminance(pair[0]) > luminance(pair[1]),
                        "{} 亮色统计阶梯必须逐级变深",
                        theme.id
                    ),
                    ThemeMode::Dark => assert!(
                        luminance(pair[0]) < luminance(pair[1]),
                        "{} 暗色统计阶梯必须逐级变亮",
                        theme.id
                    ),
                }
            }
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

use gpui_kit::Rgba;

pub mod color {
    use super::Rgba;

    pub const fn hex(hex: u32) -> Rgba {
        Rgba {
            r: ((hex >> 16) & 0xff) as f32 / 255.0,
            g: ((hex >> 8) & 0xff) as f32 / 255.0,
            b: (hex & 0xff) as f32 / 255.0,
            a: 1.0,
        }
    }

    /// 页面底色。与 `SURFACE` 的对比必须 ≥ 1.15：卡片是「浮在底色上」的，
    /// 以前 1.06 的差让白卡和底几乎同色，只能靠描边硬撑出层次。
    pub const GROUND: Rgba = hex(0xEBF0EF);

    pub const SURFACE: Rgba = hex(0xFFFFFF);

    pub const RAISED: Rgba = hex(0xF3F6F5);

    pub const HOVER: Rgba = hex(0xDFE6E4);

    #[cfg(test)]
    pub const RULE: Rgba = hex(0xEFF2F2);

    pub const BORDER: Rgba = hex(0xE4E8E7);

    pub const CONTROL: Rgba = hex(0xCDD4D3);

    pub const TEXT: Rgba = hex(0x111514);
    pub const MUTED: Rgba = hex(0x5F6672);

    pub const FAINT: Rgba = hex(0x666D7A);

    pub const ACCENT: Rgba = hex(0x0F766E);

    pub const ACCENT_INK: Rgba = hex(0x0B4A45);

    pub const ACCENT_SOFT: Rgba = hex(0xE6F4F1);

    pub const ACCENT_TRACK: Rgba = hex(0xC9E7E1);

    pub const POSITIVE: Rgba = hex(0x166534);
    #[cfg(test)]
    pub const POSITIVE_SOFT: Rgba = hex(0xDCFCE7);
    pub const NEGATIVE: Rgba = hex(0xA11A1A);
    pub const NEGATIVE_SOFT: Rgba = hex(0xFEE9E7);
    pub const WARNING: Rgba = hex(0x92400E);
    pub const WARNING_SOFT: Rgba = hex(0xFFFBEB);
    #[cfg(test)]
    pub const STATS_GHOST: Rgba = hex(0xF1F3F3);
    pub const STATS_0: Rgba = hex(0xE4E8E7);
    pub const STATS_1: Rgba = hex(0xC9E7E1);
    pub const STATS_2: Rgba = hex(0x7FCFC4);
    pub const STATS_3: Rgba = hex(0x2FA79B);
    pub const STATS_4: Rgba = hex(0x0F766E);
}

pub mod fs {

    pub const PAGE: f32 = 30.0;

    /// 卡片标题：模型名 / 格式名用，区别于统计页大数字 `FIGURE`。
    pub const CARD_TITLE: f32 = 16.0;

    /// 页面标题与空态标题。卡内标题一律用 `CARD_TITLE`，同屏只有页面这一级
    /// 到 `SECTION`，否则每张卡都在抢页面标题的分量。
    pub const SECTION: f32 = 20.0;

    pub const FIGURE: f32 = 28.0;

    pub const BODY: f32 = 14.0;

    pub const META: f32 = 12.0;

    /// 长文正文的行高倍数（`BODY × LINE_BODY`）。中日韩没有词间空格，
    /// 默认行距会让整段读成一片；1.55 是能看清行界的下限。
    pub const LINE_BODY: f32 = 1.55;

    /// 元信息 / 提示文字的行高倍数（`META × LINE_META`）。比正文紧一档，
    /// 但两条相邻说明仍然分得开。
    pub const LINE_META: f32 = 1.4;
}

pub mod space {
    pub const S1: f32 = 4.0;
    pub const S2: f32 = 8.0;
    pub const S3: f32 = 12.0;
    pub const S4: f32 = 16.0;
    pub const S5: f32 = 20.0;
    pub const S6: f32 = 24.0;

    pub const S7: f32 = 32.0;
}

pub mod radius {
    pub const PANEL: f32 = 12.0;

    pub const CARD: f32 = 10.0;
    pub const CONTROL: f32 = 6.0;
    pub const PILL: f32 = 4.0;
}

pub mod size {

    pub const SIDEBAR: f32 = 96.0;
    /// 紧凑视口（≤ 1100 px）下的图标轨宽度：释放横向工作区，保留居中图标与悬停提示。
    pub const SIDEBAR_COMPACT: f32 = 56.0;

    pub const CONTROL_ROW: f32 = 26.0;

    /// 输入框 / 下拉 / 分段控件的统一高度。开关、步进器、按钮也按这一档对齐：
    /// 同一行里 32 与 34 并排，视觉上就是一次没对齐的抖动。
    pub const CONTROL_FIELD: f32 = 32.0;

    pub const CONTROL_FIELD_INNER: f32 = 28.0;

    /// `gpui_base::Scrollbar` 竖向悬浮滚动条的轨道宽度（`4*2 + 8 = 16px`）。
    /// 带右对齐计数、徽章或行尾操作按钮的纵向滚动列表必须在右侧留足这一宽度，
    /// 避免滚动条出现或悬停时遮住行右边框与行尾文字。
    pub const SCROLLBAR_GUTTER: f32 = 16.0;

    pub fn sidebar_width(labels: &[&str]) -> f32 {
        const OVERHEAD: f32 = 68.0;
        let widest = labels
            .iter()
            .map(|l| {
                l.chars()
                    .map(|c| if (c as u32) >= 0x2E80 { 14.0 } else { 8.0 })
                    .sum::<f32>()
            })
            .fold(0.0_f32, f32::max);
        (OVERHEAD + widest).max(SIDEBAR).ceil()
    }

    pub const NAV_ROW: f32 = 42.0;

    pub const NAV_ICON: f32 = 20.0;

    pub const BANNER: f32 = 48.0;

    pub const ROW_2: f32 = 56.0;

    pub const WINDOW_W: f32 = 1360.0;
    pub const WINDOW_H: f32 = 760.0;
    pub const WINDOW_MIN_W: f32 = 880.0;
    pub const WINDOW_MIN_H: f32 = 560.0;
}

/// 连续窗口宽度档位与页面骨架尺寸。
///
/// 不引入 fullscreen 布尔态：最大化、半屏和超宽屏都按同一个宽度轴处理。
pub mod layout {
    pub const COMPACT_MAX: f32 = 1100.0;
    /// 双栏（列表 + 详情 / 文稿 + 检查器）的起点。
    ///
    /// 1440 会在默认窗宽（`size::WINDOW_W`）与这里之间留一段死区：窗口已经
    /// 足够宽、却既没有详情面板也没有折叠入口，点行等于没有任何反馈。
    /// 1280 = 列表 520 + 间距 + 详情 360 + 两侧留白，是双栏真正放得下的下限。
    pub const WIDE_MIN: f32 = 1280.0;
    pub const EXTRA_WIDE_MIN: f32 = 1800.0;

    /// 所有页面共用的唯一对齐脊线：切页时标题、页头动作与卡片边缘的
    /// 左/右坐标不变。正文的阅读行长由各自卡片的 `max_w` 决定。
    pub const SHELL_PAGE_MAX: f32 = 1440.0;

    pub const QUEUE_LIST_MIN_W: f32 = 520.0;
    pub const DETAIL_PANEL_W: f32 = 360.0;
    /// 超宽屏（≥ 1800 px）的详情/检查器面板宽度：1920 px 全屏下把多余的横向空间
    /// 让给详情，缩短列表与详情之间的扫描距离。
    pub const DETAIL_PANEL_WIDE_W: f32 = 420.0;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Width {
        Compact,
        Medium,
        Wide,
        ExtraWide,
    }

    impl Width {
        pub fn from_px(width: f32) -> Self {
            if width >= EXTRA_WIDE_MIN {
                Self::ExtraWide
            } else if width >= WIDE_MIN {
                Self::Wide
            } else if width > COMPACT_MAX {
                Self::Medium
            } else {
                Self::Compact
            }
        }

        pub fn is_wide(self) -> bool {
            matches!(self, Self::Wide | Self::ExtraWide)
        }

        pub fn gutter(self) -> f32 {
            match self {
                Self::Compact => super::space::S3,
                Self::Medium => super::space::S5,
                Self::Wide | Self::ExtraWide => super::space::S6,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::color as c;
    use super::size;

    #[test]
    fn sidebar_fits_longest_label() {
        assert_eq!(size::sidebar_width(&["队列", "文稿", "设置"]), 96.0);
        assert!(size::sidebar_width(&["Queue", "Hotwords", "Settings"]) > 96.0);
        assert!(size::sidebar_width(&["Hotwords"]) >= 8.0 + 8.0 + 20.0 + 8.0 + 8.0 + 8.0 * 7.3);
    }

    #[test]
    fn width_breakpoints_cover_compact_default_and_wide_windows() {
        use super::layout::Width;

        assert_eq!(Width::from_px(880.0), Width::Compact);
        assert_eq!(Width::from_px(1100.0), Width::Compact);
        assert_eq!(Width::from_px(1101.0), Width::Medium);
        assert_eq!(Width::from_px(1180.0), Width::Medium);
        assert_eq!(
            Width::from_px(super::layout::WIDE_MIN - 1.0),
            Width::Medium,
            "双栏起点前一个像素仍是中档"
        );
        assert_eq!(Width::from_px(super::layout::WIDE_MIN), Width::Wide);
        assert_eq!(
            Width::from_px(size::WINDOW_W),
            Width::Wide,
            "默认窗宽必须落在双栏档，否则默认窗口就是死区"
        );
        assert_eq!(Width::from_px(1920.0), Width::ExtraWide);
        assert!(!Width::Compact.is_wide());
        assert!(Width::Wide.is_wide());
        assert_eq!(Width::Compact.gutter(), super::space::S3);
        assert_eq!(Width::Wide.gutter(), super::space::S6);
    }

    fn luminance(rgba: gpui_kit::Rgba) -> f32 {
        fn channel(v: f32) -> f32 {
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * channel(rgba.r) + 0.7152 * channel(rgba.g) + 0.0722 * channel(rgba.b)
    }

    fn ratio(a: gpui_kit::Rgba, b: gpui_kit::Rgba) -> f32 {
        let (la, lb) = (luminance(a), luminance(b));
        let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn text_tiers_meet_wcag_aa() {
        let on_surface = [
            ("TEXT", c::TEXT),
            ("MUTED", c::MUTED),
            ("FAINT", c::FAINT),
            ("ACCENT", c::ACCENT),
            ("POSITIVE", c::POSITIVE),
            ("NEGATIVE", c::NEGATIVE),
            ("WARNING", c::WARNING),
        ];
        for (name, color) in on_surface {
            let r = ratio(color, c::SURFACE);
            assert!(r >= 4.5, "{name} on SURFACE = {r:.2}:1 < 4.5:1");
            let r = ratio(color, c::GROUND);
            assert!(r >= 4.5, "{name} on GROUND = {r:.2}:1 < 4.5:1");
        }

        let r = ratio(c::ACCENT_INK, c::ACCENT_SOFT);
        assert!(r >= 4.5, "ACCENT_INK on ACCENT_SOFT = {r:.2}:1 < 4.5:1");
        // 选中角标是 `ACCENT` 实底 + 白字，必须独立过 AA（不能用深墨的 ACCENT_INK）。
        let r = ratio(c::SURFACE, c::ACCENT);
        assert!(r >= 4.5, "SURFACE on ACCENT = {r:.2}:1 < 4.5:1");

        for (name, ink, bg) in [
            ("POSITIVE", c::POSITIVE, c::POSITIVE_SOFT),
            ("NEGATIVE", c::NEGATIVE, c::NEGATIVE_SOFT),
            ("WARNING", c::WARNING, c::WARNING_SOFT),
        ] {
            let r = ratio(ink, bg);
            assert!(r >= 4.5, "{name} on its pill = {r:.2}:1 < 4.5:1");
        }
    }

    #[test]
    fn border_strength_is_in_band() {
        let border = ratio(c::BORDER, c::SURFACE);
        assert!(
            (1.1..=1.32).contains(&border),
            "BORDER vs SURFACE = {border:.2}:1，应在 1.1–1.32"
        );
        let rule = ratio(c::RULE, c::SURFACE);
        assert!((1.0..1.15).contains(&rule), "RULE = {rule:.2}:1 过重");
        let control = ratio(c::CONTROL, c::SURFACE);
        assert!(
            control >= 1.45,
            "CONTROL = {control:.2}:1 太淡，输入框会看不出"
        );
    }

    #[test]
    fn hover_and_empty_surfaces_are_visible() {
        let on_ground = ratio(c::HOVER, c::GROUND);
        let on_surface = ratio(c::HOVER, c::SURFACE);
        assert!(
            on_ground >= 1.08,
            "HOVER vs GROUND = {on_ground:.2}:1，太淡"
        );
        assert!(
            on_surface >= 1.08,
            "HOVER vs SURFACE = {on_surface:.2}:1，太淡"
        );
    }

    #[test]
    fn stats_ladder_is_monotonic() {
        let ladder = [c::STATS_1, c::STATS_2, c::STATS_3, c::STATS_4];
        for pair in ladder.windows(2) {
            assert!(
                luminance(pair[0]) > luminance(pair[1]),
                "统计色阶必须逐档变深"
            );
        }
        assert!(luminance(c::STATS_GHOST) > luminance(c::STATS_0));
        assert!(luminance(c::STATS_0) > luminance(c::STATS_1));
    }
}

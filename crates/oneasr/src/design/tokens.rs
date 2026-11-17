//! 设计 token：颜色、字号、间距、圆角、动效。
//!
//! **唯一视觉真相**：`docs/design/visual.md` 与本文件逐项对应。改这里的数字必须同时改文档，
//! 并由 `scripts/verify-motion.py`（动效部分）与本文末尾的对比度单测把关。
//!
//! 规矩：`screens/`、`components/`、`primitives/` 里**不许**出现颜色、字号、间距字面量。

use gpui_kit::Rgba;

// 调色板按文档整份落地：切片 1 只用到其中一部分，其余随屏幕接入。
#[allow(dead_code)]
pub mod color {
    use super::Rgba;

    /// 字面量 `0xRRGGBB` → `Rgba`（`const`，可在常量表里用）。
    pub const fn hex(hex: u32) -> Rgba {
        Rgba {
            r: ((hex >> 16) & 0xff) as f32 / 255.0,
            g: ((hex >> 8) & 0xff) as f32 / 255.0,
            b: (hex & 0xff) as f32 / 255.0,
            a: 1.0,
        }
    }

    // ── 地面与表面 ───────────────────────────────────────────────
    /// 页面地面（侧栏与画布同色）。
    pub const GROUND: Rgba = hex(0xF7F9F9);
    /// 卡片、行、面板、输入框。
    pub const SURFACE: Rgba = hex(0xFFFFFF);
    /// 设置面板填充、分组底。
    pub const RAISED: Rgba = hex(0xF3F6F5);
    /// 可点的行/导航/空态的悬停与落点底色。
    ///
    /// `RAISED` 与 `GROUND` 只差 1.03:1，拿来当悬停底等于没变；这一档对
    /// `SURFACE` 1.17:1、对 `GROUND` 1.11:1，肉眼能读出来，又不抢状态色。
    pub const HOVER: Rgba = hex(0xE9EEED);

    // ── 线 ──────────────────────────────────────────────────────
    /// 卡片与面板的边（与阴影二选一）。
    pub const BORDER: Rgba = hex(0xE4E8E7);
    /// 行与行之间的分隔线。
    pub const RULE: Rgba = hex(0xEFF2F2);
    /// 输入框、下拉、次级按钮描边。
    pub const CONTROL: Rgba = hex(0xCDD4D3);

    // ── 文字三档 ────────────────────────────────────────────────
    pub const TEXT: Rgba = hex(0x111514);
    pub const MUTED: Rgba = hex(0x5F6672);
    /// 占位符、时间码、元信息。**下限**：低于它在白底上就不到 4.5:1。
    pub const FAINT: Rgba = hex(0x6B7280);

    // ── 一支色相（青绿阶梯）────────────────────────────────────
    /// 满色相：只用于唯一实心主按钮、数据填充、选中文字。
    pub const ACCENT: Rgba = hex(0x0F766E);
    /// 浅调上的文字（选中导航行、徽标）。
    pub const ACCENT_INK: Rgba = hex(0x0B4A45);
    /// 选中行底、徽标底、进行中状态。
    pub const ACCENT_SOFT: Rgba = hex(0xE6F4F1);
    /// 进度槽、下载条底。
    pub const ACCENT_TRACK: Rgba = hex(0xC9E7E1);

    // ── 状态 ────────────────────────────────────────────────────
    pub const POSITIVE: Rgba = hex(0x166534);
    pub const POSITIVE_SOFT: Rgba = hex(0xDCFCE7);
    pub const NEGATIVE: Rgba = hex(0xA11A1A);
    pub const NEGATIVE_SOFT: Rgba = hex(0xFEE9E7);
    pub const WARNING: Rgba = hex(0x92400E);
    pub const WARNING_SOFT: Rgba = hex(0xFFFBEB);
    pub const WARNING_BORDER: Rgba = hex(0xFDE68A);

    // ── 统计热度阶梯（绝对量级，不归一）────────────────────────
    pub const STATS_GHOST: Rgba = hex(0xF1F3F3);
    pub const STATS_0: Rgba = hex(0xE4E8E7);
    pub const STATS_1: Rgba = hex(0xC9E7E1);
    pub const STATS_2: Rgba = hex(0x7FCFC4);
    pub const STATS_3: Rgba = hex(0x2FA79B);
    pub const STATS_4: Rgba = hex(0x0F766E);
}

/// 字号（px）。文本三档 + 数字一档，见 `docs/design/visual.md` §2.2。
pub mod fs {
    /// 分区标题 / 一屏的标题。
    ///
    /// 原来这里还有 15 一档，配上正文 14、单元格 13、元信息 12、徽标 11 ——
    /// 五档挤在 4px 之内，层级读不出来（相邻两档只差 1px 等于没有层级）。
    /// 现在文本只用三档：12 元信息、14 正文、20 标题；数字单独一档 28。
    pub const SECTION: f32 = 20.0;
    /// 一屏里最大的数字。
    pub const FIGURE: f32 = 28.0;
    /// 正文、说明、文稿正文、列表单元格、导航标签。
    pub const BODY: f32 = 14.0;
    /// 第二行、时间码、单位、元信息、徽标与状态 pill。
    pub const META: f32 = 12.0;
}

/// 间距（px），4 基数。
pub mod space {
    pub const S1: f32 = 4.0;
    pub const S2: f32 = 8.0;
    pub const S3: f32 = 12.0;
    pub const S4: f32 = 16.0;
    pub const S5: f32 = 20.0;
    pub const S6: f32 = 24.0;
}

/// 圆角（px），三档。
#[allow(dead_code)]
pub mod radius {
    pub const CARD: f32 = 10.0;
    pub const CONTROL: f32 = 6.0;
    pub const PILL: f32 = 4.0;
}

/// 尺寸（px）。
pub mod size {
    /// 侧栏宽度（≥1200 宽窗口）。
    ///
    /// 96 = 8 列内边距 + 8 项内边距 + 20 图标 + 8 间隔 + 两个汉字（28）+ 8。
    /// 再宽只会让两字标签后面多出一条空白（实测 188 时整列读起来是"空的"）。
    pub const SIDEBAR: f32 = 96.0;
    /// 长文页面（指南 / 说明书）整页的最大宽度。
    ///
    /// 限宽是阅读需要；这些页面把整块宽度居中使用，让两侧一起留白，
    /// 而不是贴着侧栏、把空白全丢到右边。
    pub const PAGE_MAX: f32 = 1120.0;

    // ── 控件高度：三档，别再多第四档 ────────────────────────────
    /// 行内 chip / 小按钮（队列行、表格行）。
    pub const CONTROL_ROW: f32 = 26.0;
    /// 输入框、路径框、搜索框。
    pub const CONTROL_FIELD: f32 = 34.0;
    /// 输入框内部的编辑区（外壳比它高 6px）。
    pub const CONTROL_FIELD_INNER: f32 = 28.0;

    /// 侧栏宽度：按标签实算，中文两字正好落在 96，英文长标签（Hotwords）
    /// 不被裁掉。
    ///
    /// 96 曾经写死，接上英文后才暴露出问题：`Hotwords` 八个字母约 58px，
    /// 比两个汉字宽一倍，写死就等于裁字。宽度是纯函数，单测在两个语言下各断言一次。
    pub fn sidebar_width(labels: &[&str]) -> f32 {
        // 68 = 96（两字中文刚好够）− 28（两个汉字）。这是实测值，不是猜的：
        // 按 52 算时英文的 Hotwords 会顶出侧栏的 1px 竖线。
        const OVERHEAD: f32 = 68.0;
        let widest = labels
            .iter()
            .map(|l| {
                l.chars()
                    // 14px 正文下的字宽：汉字 14，西文平均 8（量自队列屏的
                    // Hotwords / Settings 两个最长标签）。
                    .map(|c| if (c as u32) >= 0x2E80 { 14.0 } else { 8.0 })
                    .sum::<f32>()
            })
            .fold(0.0_f32, f32::max);
        (OVERHEAD + widest).max(SIDEBAR).ceil()
    }
    /// 导航行高与行距。
    pub const NAV_ROW: f32 = 42.0;
    /// 导航图标：16px 在一列 14px 文字旁显得小，固定 18。
    pub const NAV_ICON: f32 = 20.0;
    /// 底部状态栏高度。
    pub const STATUS_BAR: f32 = 28.0;
    /// 屏内提示条（热词模型未就绪等）。
    pub const BANNER: f32 = 48.0;
    /// 双行列表行高。
    pub const ROW_2: f32 = 56.0;
    /// 默认窗口与最小窗口。
    pub const WINDOW_W: f32 = 1180.0;
    pub const WINDOW_H: f32 = 760.0;
    pub const WINDOW_MIN_W: f32 = 880.0;
    pub const WINDOW_MIN_H: f32 = 560.0;
}

#[cfg(test)]
mod tests {
    use super::color as c;
    use super::size;

    /// 侧栏宽度：中文两字不窄于 96（写死那版的视觉密度），英文长标签要更宽。
    #[test]
    fn sidebar_fits_longest_label() {
        assert_eq!(size::sidebar_width(&["队列", "文稿", "设置"]), 96.0);
        assert!(size::sidebar_width(&["Queue", "Hotwords", "Settings"]) > 96.0);
        assert!(size::sidebar_width(&["Hotwords"]) >= 8.0 + 8.0 + 20.0 + 8.0 + 8.0 + 8.0 * 7.3);
    }

    /// WCAG 相对亮度。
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

    /// 所有承载文字的层级，在它实际所在的表面上都必须 ≥ 4.5:1。
    ///
    /// 断骨验证：把 `MUTED` 改成 `hex(0xA0A6AE)` 跑一遍，这条必须红。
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
        // 浅调上的墨色（选中导航行、徽标）。
        let r = ratio(c::ACCENT_INK, c::ACCENT_SOFT);
        assert!(r >= 4.5, "ACCENT_INK on ACCENT_SOFT = {r:.2}:1 < 4.5:1");
        // 状态色永远配自己的浅底。
        for (name, ink, bg) in [
            ("POSITIVE", c::POSITIVE, c::POSITIVE_SOFT),
            ("NEGATIVE", c::NEGATIVE, c::NEGATIVE_SOFT),
            ("WARNING", c::WARNING, c::WARNING_SOFT),
        ] {
            let r = ratio(ink, bg);
            assert!(r >= 4.5, "{name} on its pill = {r:.2}:1 < 4.5:1");
        }
    }

    /// 线的对比度落在"看得见但不抢戏"的带子里。
    #[test]
    fn border_strength_is_in_band() {
        let border = ratio(c::BORDER, c::SURFACE);
        assert!(
            (1.1..=1.3).contains(&border),
            "BORDER vs SURFACE = {border:.2}:1，应在 1.1–1.3"
        );
        let rule = ratio(c::RULE, c::SURFACE);
        assert!((1.0..1.15).contains(&rule), "RULE = {rule:.2}:1 过重");
        let control = ratio(c::CONTROL, c::SURFACE);
        assert!(
            control >= 1.45,
            "CONTROL = {control:.2}:1 太淡，输入框会看不出"
        );
    }

    /// 悬停/空态底必须真的和地面、卡片分开，否则状态看不见。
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

    /// 统计阶梯必须是严格递减的亮度，否则相邻档分不清。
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

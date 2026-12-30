//! 字幕页的 ASS 样式：参数、预设、成品条目 → 带样式 ASS（圆角背景矢量绘制）。
//!
//! 与 `ass::KaraokeStyle`（管线卡拉OK）的分工：那条管线生成路径不动；
//! 本模块只服务字幕页——条目是已经断好的成品（见 `finished`），样式是用户
//! 在检查器里调的字体/颜色/描边/背景。导出 ASS 与压制硬字幕、视频预览帧
//! 共用 `render_styled_ass` 的输出，保证所见即所得。
//!
//! 圆角背景为什么走矢量绘制：ASS 的 BorderStyle 3 只有直角盒，libass 没有
//! 圆角盒。做法是每条字幕多发一条绘制事件——`\p1` 画圆角矩形路径垫在文字
//! 事件下面，两条事件同起止时间、同 `\pos` 锚点系，PlayRes 坐标 1:1
//! （2026-12-12 本机 ffmpeg 7.1.2 + libass 实测标定：路径 200×80 在
//! `\pos(100,80)\an7` 下 bbox 为 100..300×80..160，描边 4 时整体外扩 4px）。
//! 背景框尺寸由 `measure_cue_box` 量文本得出（多行逐行取最宽，高度按行数累加）。
//! 字幕本身仍由 libass 按同一对齐/字体排版；框与字共用锚点，估算偏差只可能
//! 出现在框的内边距宽窄上，文字不会被框裁掉（内边距另加少量安全量）。

use std::sync::Arc;

use crate::subtitle::finished::KaraokeSegment;
use crate::timeline::Cue;

/// 样式编辑的画布分辨率：与管线 `KaraokeStyle` 同口径（1920×1080），
/// 字号等参数就以这个空间计量，压制时 libass 按视频分辨率等比缩放。
pub const PLAY_RES_X: i64 = 1920;
pub const PLAY_RES_Y: i64 = 1080;

/// 字号下限/上限（PlayRes 单位）。64 是既有 ASS 的默认值。
pub const FONT_SIZE_MIN: f32 = 24.0;
pub const FONT_SIZE_MAX: f32 = 160.0;
/// 描边宽上限（PlayRes 单位）。
pub const OUTLINE_MAX: f32 = 12.0;
/// 阴影上限。
pub const SHADOW_MAX: f32 = 8.0;
pub const MARGIN_MAX: f32 = 400.0;
/// 背景内边距上限。
pub const PADDING_MAX: f32 = 80.0;
/// 背景圆角半径上限。
pub const RADIUS_MAX: f32 = 40.0;

/// 一条颜色：RGBA 字节（alpha 255 = 不透明；ASS 落盘时取反，见 `ass_colour`）。
pub type Rgba8 = [u8; 4];

pub const SHADOW_DARK: Rgba8 = [0x00, 0x00, 0x00, 0xA6];
pub const WHITE: Rgba8 = [0xFF, 0xFF, 0xFF, 0xFF];
/// 卡拉OK默认高亮色，待唱部分沿用样式主色。
pub const KARAOKE_SUNG: Rgba8 = [0xFF, 0xFF, 0x00, 0xFF];
pub const OUTLINE_DARK: Rgba8 = [0x20, 0x20, 0x20, 0xFF];

/// ASS 对齐（九宫格）：1 左下、2 下中、3 右下、4 左中、5 正中、6 右中、
/// 7 左上、8 上中、9 右上。与 ASS 规范的 Alignment 编号一致。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssAlignment {
    BottomLeft,
    BottomCenter,
    BottomRight,
    MiddleLeft,
    Center,
    MiddleRight,
    TopLeft,
    TopCenter,
    TopRight,
}

impl AssAlignment {
    pub fn code(self) -> i64 {
        match self {
            Self::BottomLeft => 1,
            Self::BottomCenter => 2,
            Self::BottomRight => 3,
            Self::MiddleLeft => 4,
            Self::Center => 5,
            Self::MiddleRight => 6,
            Self::TopLeft => 7,
            Self::TopCenter => 8,
            Self::TopRight => 9,
        }
    }

    pub fn from_code(code: i64) -> Option<Self> {
        Some(match code {
            1 => Self::BottomLeft,
            2 => Self::BottomCenter,
            3 => Self::BottomRight,
            4 => Self::MiddleLeft,
            5 => Self::Center,
            6 => Self::MiddleRight,
            7 => Self::TopLeft,
            8 => Self::TopCenter,
            9 => Self::TopRight,
            _ => return None,
        })
    }

    /// 水平分量：0 左、1 中、2 右。九宫格 UI 与背景框定位共用。
    pub fn horizontal(self) -> u8 {
        match self {
            Self::BottomLeft | Self::MiddleLeft | Self::TopLeft => 0,
            Self::BottomCenter | Self::Center | Self::TopCenter => 1,
            Self::BottomRight | Self::MiddleRight | Self::TopRight => 2,
        }
    }

    /// 垂直分量：0 上、1 中、2 下。
    pub fn vertical(self) -> u8 {
        match self {
            Self::TopLeft | Self::TopCenter | Self::TopRight => 0,
            Self::MiddleLeft | Self::Center | Self::MiddleRight => 1,
            Self::BottomLeft | Self::BottomCenter | Self::BottomRight => 2,
        }
    }

    pub const ALL: [Self; 9] = [
        Self::TopLeft,
        Self::TopCenter,
        Self::TopRight,
        Self::MiddleLeft,
        Self::Center,
        Self::MiddleRight,
        Self::BottomLeft,
        Self::BottomCenter,
        Self::BottomRight,
    ];
}

/// 背景盒（ BorderStyle 直角盒之外的矢量圆角盒）：开关、颜色、不透明度、
/// 内边距、圆角。alpha=0 或关闭时不发绘制事件，退回纯描边字幕。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AssBackground {
    pub enabled: bool,
    /// 背景色 RGBA；alpha 在这里就是盒子的不透明度（0=全透明，255=全不透明）。
    pub color: Rgba8,
    /// 文字与背景盒四边的空隙（PlayRes 单位）。
    pub padding_x: f32,
    pub padding_y: f32,
    /// 圆角半径（PlayRes 单位），大到一半边高时在生成路径时钳到半高。
    pub radius: f32,
}

impl Default for AssBackground {
    fn default() -> Self {
        Self {
            enabled: false,
            color: [0x00, 0x00, 0x00, 0x8C],
            padding_x: 28.0,
            padding_y: 14.0,
            radius: 12.0,
        }
    }
}

pub const ANIMATION_MS_MIN: u32 = 50;
pub const ANIMATION_MS_MAX: u32 = 800;
pub const DEFAULT_ANIMATION_MS: u32 = 180;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AssAnimation {
    #[default]
    None,
    /// 淡入淡出。
    Fade,
    /// 入场轻弹放大，同时淡入淡出。
    Pop,
}
impl AssAnimation {
    pub const ALL: [Self; 3] = [Self::None, Self::Fade, Self::Pop];
    pub fn id(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Fade => "fade",
            Self::Pop => "pop",
        }
    }
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.id() == id)
    }
}

// 两端各占至多半句，短于两个 ASS 时间刻度时不做动效。
fn effective_fade_ms(duration_ms: u32, cue_len_ms: u64) -> u64 {
    if cue_len_ms < 20 {
        return 0;
    }
    u64::from(duration_ms.clamp(ANIMATION_MS_MIN, ANIMATION_MS_MAX)).min(cue_len_ms / 2)
}

pub fn animation_box_ass_tags(
    animation: AssAnimation,
    duration_ms: u32,
    cue_len_ms: u64,
) -> String {
    let fade_ms = effective_fade_ms(duration_ms, cue_len_ms);
    if animation == AssAnimation::None || fade_ms == 0 {
        return String::new();
    }
    format!("\\fad({fade_ms},{fade_ms})")
}

pub fn animation_ass_tags(animation: AssAnimation, duration_ms: u32, cue_len_ms: u64) -> String {
    let mut tags = animation_box_ass_tags(animation, duration_ms, cue_len_ms);
    if animation == AssAnimation::Pop && !tags.is_empty() {
        let fade_ms = effective_fade_ms(duration_ms, cue_len_ms);
        tags.push_str(&format!(
            "\\fscx88\\fscy88\\t(0,{fade_ms},\\fscx100\\fscy100)"
        ));
    }
    tags
}

/// 按播放时刻采样（透明度系数、缩放倍数），拖动播放头时无需保留状态。
pub fn animation_sample(
    animation: AssAnimation,
    duration_ms: u32,
    cue_start_ms: u64,
    cue_end_ms: u64,
    now_ms: u64,
) -> (f32, f32) {
    let fade_ms = effective_fade_ms(duration_ms, cue_end_ms.saturating_sub(cue_start_ms));
    if animation == AssAnimation::None || fade_ms == 0 {
        return (1., 1.);
    }
    let progress = |ms: u64| (ms as f32 / fade_ms as f32).clamp(0., 1.);
    let fade_in = progress(now_ms.saturating_sub(cue_start_ms));
    let fade_out = progress(cue_end_ms.saturating_sub(now_ms));
    let scale = if animation == AssAnimation::Pop {
        0.88 + 0.12 * fade_in
    } else {
        1.
    };
    (fade_in.min(fade_out), scale)
}

/// 字幕页样式参数。字号/描边/内边距/圆角都以 PlayRes（1920×1080）计量。
#[derive(Debug, Clone, PartialEq)]
pub struct AssStyle {
    pub font_name: String,
    pub font_size: f32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub shadow_color: Rgba8,
    pub primary: Rgba8,
    pub karaoke_enabled: bool,
    pub karaoke_color: Rgba8,
    pub animation: AssAnimation,
    pub animation_ms: u32,
    pub outline_color: Rgba8,
    pub outline_width: f32,
    pub shadow: f32,
    pub background: AssBackground,
    pub alignment: AssAlignment,
    /// 距画布左边/右边的留白（PlayRes），水平左/右对齐时用。
    pub margin_h: f32,
    /// 距画布上边/下边的留白（PlayRes），垂直上/下对齐时用。
    pub margin_v: f32,
}

impl Default for AssStyle {
    fn default() -> Self {
        Self {
            font_name: default_font_name(std::env::consts::OS).to_string(),
            font_size: 64.0,
            bold: false,
            italic: false,
            underline: false,
            shadow_color: SHADOW_DARK,
            primary: WHITE,
            karaoke_enabled: true,
            karaoke_color: KARAOKE_SUNG,
            animation: AssAnimation::None,
            animation_ms: DEFAULT_ANIMATION_MS,
            outline_color: OUTLINE_DARK,
            outline_width: 3.2,
            shadow: 1.0,
            background: AssBackground::default(),
            alignment: AssAlignment::BottomCenter,
            margin_h: 80.0,
            margin_v: 60.0,
        }
    }
}

/// 系统默认字体名（按操作系统）：只挑各平台必然装着的字体，不下载、不打包。
/// 这是写进 ASS 的 Fontname，libass 在压制机上按名找字体；找不到时由
/// fontconfig/directwrite 回退，字形会变但排版不崩。
pub fn default_font_name(os: &str) -> &'static str {
    match os {
        "windows" => "Microsoft YaHei",
        "macos" => "PingFang SC",
        _ => "Noto Sans CJK SC",
    }
}

/// 字体名是否可安全落进 ASS `Style:` 行（逗号分隔的字段）与专有元数据：
/// 只收字母/数字（Unicode）与常见的字体名标点（空格、`-_ . ' ( ) + # ·`），
/// 长度上限 80 字。逗号、换行、花括号、分号、控制字符等会腐蚀 ASS 结构
/// （字段错位、伪造对白行）的字符一律拒收，调用方回落默认字体。
fn sanitized_font_name(name: &str) -> Option<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 80 {
        return None;
    }
    let safe = name.chars().all(|c| {
        c.is_alphanumeric()
            || matches!(
                c,
                ' ' | '-' | '_' | '.' | '\'' | '(' | ')' | '+' | '#' | '·'
            )
    });
    safe.then(|| name.to_string())
}

/// 非有限浮点（NaN/±∞，可能来自外部元数据）回落默认值，不让它进 clamp
/// 后继续以 NaN 扩散或被 `serde_json` 写成 null。
fn finite_or(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}

impl AssStyle {
    /// 把各参数钳进合法区间（UI 滑块与预设共用一条钳法，不然预设里一个
    /// 300 号字能把钳制绕过去）。字体名为空或不安全（见 `sanitized_font_name`）
    /// 时回落到本机默认字体；非有限浮点回落到各自默认值再钳位。
    pub fn clamped(mut self) -> Self {
        self.animation_ms = self.animation_ms.clamp(ANIMATION_MS_MIN, ANIMATION_MS_MAX);
        self.font_size = finite_or(self.font_size, 64.0).clamp(FONT_SIZE_MIN, FONT_SIZE_MAX);
        self.outline_width = finite_or(self.outline_width, 3.2).clamp(0.0, OUTLINE_MAX);
        self.shadow = finite_or(self.shadow, 1.0).clamp(0.0, SHADOW_MAX);
        self.background.padding_x =
            finite_or(self.background.padding_x, 28.0).clamp(0.0, PADDING_MAX);
        self.background.padding_y =
            finite_or(self.background.padding_y, 14.0).clamp(0.0, PADDING_MAX);
        self.background.radius = finite_or(self.background.radius, 12.0).clamp(0.0, RADIUS_MAX);
        self.margin_h = finite_or(self.margin_h, 80.0).clamp(0.0, MARGIN_MAX);
        self.margin_v = finite_or(self.margin_v, 60.0).clamp(0.0, MARGIN_MAX);
        // 含首尾空白的字体名钳成修掉空白后的形式（比较与落盘一致）；
        // 为空或不安全则回落本机默认字体。
        self.font_name = sanitized_font_name(&self.font_name)
            .unwrap_or_else(|| default_font_name(std::env::consts::OS).to_string());
        self
    }

    /// 背景盒已托底时，预览和 ASS 都省去文字描边与阴影。
    pub fn visible_outline_and_shadow(&self) -> (f32, f32) {
        if self.background_visible() {
            (0.0, 0.0)
        } else {
            (self.outline_width, self.shadow)
        }
    }

    /// 背景盒是否真的要画：开着且不全透明（全透明画了也看不见，白费事件）。
    pub fn background_visible(&self) -> bool {
        self.background.enabled && self.background.color[3] > 0
    }
}

/// 场景预设：字幕页检查器里的一组快捷样式。id 稳定（界面文案按 id 查双语表，
/// 不把中文名写进 core）。
///
/// 画幅只参与排版和推荐顺序，场景本身不区分横竖屏。
#[derive(Debug, Clone, Copy)]
pub struct AssPreset {
    pub id: &'static str,
    pub style: fn() -> AssStyle,
}

impl AssPreset {
    pub fn style(&self) -> AssStyle {
        (self.style)().clamped()
    }
}

/// 字号与位置以 PlayRes 1920×1080 计量：短视频抬高底部留白，
/// 横屏场景按观看距离控制字号、描边、阴影与底色。
fn preset_classic() -> AssStyle {
    AssStyle {
        font_name: "Noto Sans SC".into(),
        font_size: 60.0,
        bold: true,
        outline_color: [0x16, 0x18, 0x1D, 0xFF],
        outline_width: 3.2,
        shadow: 1.5,
        shadow_color: [0x00, 0x00, 0x00, 0xB8],
        karaoke_enabled: false,
        ..AssStyle::default()
    }
}

fn preset_streaming() -> AssStyle {
    AssStyle {
        font_name: "Noto Sans SC".into(),
        font_size: 54.0,
        bold: false,
        primary: WHITE,
        outline_color: [0x10, 0x12, 0x16, 0xFF],
        outline_width: 2.0,
        shadow: 2.0,
        shadow_color: [0x00, 0x00, 0x00, 0xCC],
        margin_v: 64.0,
        karaoke_enabled: false,
        ..AssStyle::default()
    }
}

fn preset_cinema() -> AssStyle {
    AssStyle {
        font_name: "Noto Serif SC".into(),
        font_size: 52.0,
        bold: false,
        primary: [0xF7, 0xF4, 0xEC, 0xFF],
        outline_color: [0x14, 0x12, 0x10, 0xFF],
        outline_width: 2.2,
        shadow: 2.5,
        shadow_color: [0x00, 0x00, 0x00, 0xC8],
        margin_v: 56.0,
        karaoke_enabled: false,
        ..AssStyle::default()
    }
}

fn preset_doc() -> AssStyle {
    AssStyle {
        font_name: "Noto Serif SC".into(),
        font_size: 56.0,
        bold: false,
        primary: WHITE,
        outline_width: 0.0,
        shadow: 0.0,
        background: AssBackground {
            enabled: true,
            color: [0x0A, 0x0F, 0x14, 0xCC],
            padding_x: 22.0,
            padding_y: 12.0,
            radius: 8.0,
        },
        margin_v: 52.0,
        karaoke_enabled: false,
        ..AssStyle::default()
    }
}

fn preset_online() -> AssStyle {
    AssStyle {
        font_name: "Noto Sans SC".into(),
        font_size: 62.0,
        bold: true,
        primary: WHITE,
        outline_color: [0x12, 0x16, 0x20, 0xFF],
        outline_width: 3.6,
        shadow: 2.0,
        shadow_color: [0x00, 0x00, 0x00, 0xC0],
        margin_v: 72.0,
        karaoke_enabled: false,
        ..AssStyle::default()
    }
}

fn preset_vertical() -> AssStyle {
    AssStyle {
        font_name: "Noto Sans SC".into(),
        font_size: 62.0,
        bold: true,
        primary: WHITE,
        karaoke_enabled: true,
        karaoke_color: [0xFF, 0xE0, 0x59, 0xFF],
        outline_color: [0x10, 0x10, 0x16, 0xFF],
        outline_width: 3.5,
        shadow: 2.0,
        shadow_color: [0x00, 0x00, 0x00, 0xC0],
        margin_h: 64.0,
        // 竖屏底部操作区占位：避开平台按钮与评论区。
        margin_v: 156.0,
        ..AssStyle::default()
    }
}

fn preset_talking() -> AssStyle {
    AssStyle {
        font_name: "Smiley Sans Oblique".into(),
        font_size: 66.0,
        bold: false,
        primary: WHITE,
        karaoke_enabled: true,
        karaoke_color: [0x5B, 0xF3, 0xFF, 0xFF],
        outline_color: [0x14, 0x12, 0x22, 0xFF],
        outline_width: 3.2,
        shadow: 2.2,
        shadow_color: [0x00, 0x00, 0x00, 0xC8],
        margin_h: 54.0,
        margin_v: 160.0,
        ..AssStyle::default()
    }
}

fn preset_variety() -> AssStyle {
    AssStyle {
        font_name: "Smiley Sans Oblique".into(),
        font_size: 68.0,
        bold: false,
        primary: [0xFF, 0xE1, 0x36, 0xFF],
        karaoke_enabled: true,
        karaoke_color: [0x4A, 0xF0, 0xFF, 0xFF],
        outline_color: [0x1B, 0x12, 0x34, 0xFF],
        outline_width: 3.8,
        shadow: 2.8,
        shadow_color: [0x00, 0x00, 0x00, 0xCC],
        margin_v: 76.0,
        ..AssStyle::default()
    }
}

fn preset_course() -> AssStyle {
    AssStyle {
        font_name: "Noto Sans SC".into(),
        font_size: 60.0,
        bold: false,
        primary: WHITE,
        outline_color: [0x0E, 0x15, 0x20, 0xFF],
        outline_width: 2.2,
        shadow: 1.8,
        shadow_color: [0x00, 0x00, 0x00, 0xC0],
        margin_v: 60.0,
        karaoke_enabled: false,
        ..AssStyle::default()
    }
}

fn preset_news() -> AssStyle {
    AssStyle {
        font_name: "Noto Serif SC".into(),
        font_size: 58.0,
        bold: true,
        primary: WHITE,
        outline_width: 0.0,
        shadow: 0.0,
        background: AssBackground {
            enabled: true,
            color: [0x0A, 0x19, 0x2A, 0xD6],
            padding_x: 20.0,
            padding_y: 10.0,
            radius: 6.0,
        },
        margin_v: 52.0,
        karaoke_enabled: false,
        ..AssStyle::default()
    }
}

fn preset_vlog() -> AssStyle {
    AssStyle {
        font_name: "LXGW WenKai Lite Medium".into(),
        font_size: 54.0,
        bold: false,
        primary: [0xFF, 0xFA, 0xEE, 0xFF],
        outline_color: [0x24, 0x1C, 0x14, 0xFF],
        outline_width: 2.4,
        shadow: 1.8,
        shadow_color: [0x00, 0x00, 0x00, 0xB8],
        margin_v: 56.0,
        karaoke_enabled: false,
        ..AssStyle::default()
    }
}

fn preset_karaoke() -> AssStyle {
    AssStyle {
        font_name: "Montserrat".into(),
        font_size: 66.0,
        bold: true,
        primary: WHITE,
        karaoke_enabled: true,
        karaoke_color: [0xFF, 0x4E, 0xA6, 0xFF],
        outline_color: [0x18, 0x10, 0x28, 0xFF],
        outline_width: 3.4,
        shadow: 2.6,
        shadow_color: [0x00, 0x00, 0x00, 0xC8],
        margin_v: 92.0,
        ..AssStyle::default()
    }
}

/// 没有关联视频或收藏时，前四张是检查器默认展示的场景。
pub const PRESETS: &[AssPreset] = &[
    AssPreset {
        id: "classic",
        style: preset_classic,
    },
    AssPreset {
        id: "streaming",
        style: preset_streaming,
    },
    AssPreset {
        id: "cinema",
        style: preset_cinema,
    },
    AssPreset {
        id: "doc",
        style: preset_doc,
    },
    AssPreset {
        id: "online",
        style: preset_online,
    },
    AssPreset {
        id: "vertical",
        style: preset_vertical,
    },
    AssPreset {
        id: "talking",
        style: preset_talking,
    },
    AssPreset {
        id: "variety",
        style: preset_variety,
    },
    AssPreset {
        id: "course",
        style: preset_course,
    },
    AssPreset {
        id: "news",
        style: preset_news,
    },
    AssPreset {
        id: "vlog",
        style: preset_vlog,
    },
    AssPreset {
        id: "karaoke",
        style: preset_karaoke,
    },
];

/// 旧预设 id 的只读兼容别名：只用于读回既有 ASS / 样式参数，
/// 不在新选择器里展示，也不改写已保存的样式。
fn legacy_box_style() -> AssStyle {
    AssStyle {
        background: AssBackground {
            enabled: true,
            color: [0x00, 0x00, 0x00, 0xB3],
            padding_x: 30.0,
            padding_y: 16.0,
            radius: 14.0,
        },
        outline_width: 0.0,
        shadow: 0.0,
        ..AssStyle::default()
    }
}

fn legacy_gold_style() -> AssStyle {
    let mut style = legacy_box_style();
    style.primary = [0xFF, 0xD9, 0x4D, 0xFF];
    // 金色正文与默认黄太接近，用浅青区分已唱部分，并沿用黑底的遮光度。
    style.karaoke_color = [0x68, 0xF5, 0xFF, 0xFF];
    style.font_size = 72.0;
    style.bold = true;
    style
}

fn legacy_top_style() -> AssStyle {
    let mut style = legacy_box_style();
    style.alignment = AssAlignment::TopCenter;
    style.background.radius = 10.0;
    style
}

type LegacyPreset = (&'static str, fn() -> AssStyle);
const LEGACY_PRESETS: &[LegacyPreset] = &[
    ("box", legacy_box_style),
    ("gold", legacy_gold_style),
    ("large", || AssStyle {
        font_size: 96.0,
        outline_width: 5.0,
        shadow: 2.0,
        ..AssStyle::default()
    }),
    ("top", legacy_top_style),
    ("neon", || AssStyle {
        font_size: 68.0,
        bold: true,
        primary: [0x7D, 0xF9, 0xFF, 0xFF],
        outline_color: [0x12, 0x1E, 0x4A, 0xFF],
        outline_width: 4.5,
        shadow: 3.0,
        shadow_color: [0, 0xC8, 0xFF, 0xB3],
        margin_v: 64.0,
        ..AssStyle::default()
    }),
];

pub fn canonical_preset_id(id: &str) -> Option<&'static str> {
    PRESETS
        .iter()
        .find(|p| p.id == id)
        .map(|p| p.id)
        .or_else(|| {
            LEGACY_PRESETS
                .iter()
                .find(|(legacy, _)| *legacy == id)
                .map(|(legacy, _)| *legacy)
        })
}

pub fn preset_by_id(id: &str) -> Option<AssStyle> {
    PRESETS
        .iter()
        .find(|p| p.id == id)
        .map(|p| p.style())
        .or_else(|| {
            LEGACY_PRESETS
                .iter()
                .find(|(legacy, _)| *legacy == id)
                .map(|(_, style)| style().clamped())
        })
}

/// 只高亮钳制后所有字段都相同的预设（含旧 id 别名，保证旧样式仍能被认出）。
pub fn matched_preset_id(style: &AssStyle) -> Option<&'static str> {
    let style = style.clone().clamped();
    PRESETS
        .iter()
        .find(|p| p.style() == style)
        .map(|p| p.id)
        .or_else(|| {
            LEGACY_PRESETS
                .iter()
                .find(|(_, style_fn)| style_fn().clamped() == style)
                .map(|(id, _)| *id)
        })
}

/// 按已关联视频宽高比与字幕语言给场景预设排序（只排推荐顺序，不改任何样式参数）。
///
/// - 竖屏（w/h < 0.85）：竖屏场景优先，其次口播与卡拉 OK；
/// - 横屏 + 英文等拉丁字幕：思源/宋体与 Montserrat 场景优先；
/// - 其余横屏：流媒体、电影、在线视频、课程等按通用度排；
/// - 宽高未知：按 `PRESETS` 默认顺序。
pub fn recommended_preset_order(
    dimensions: Option<(u32, u32)>,
    language: &str,
) -> Vec<&'static str> {
    let portrait =
        dimensions.is_some_and(|(w, h)| w > 0 && h > 0 && w as u64 * 100 < h as u64 * 85);
    let latin = language
        .split(['-', '_'])
        .next()
        .is_some_and(|code| code.eq_ignore_ascii_case("en"));
    // 无关联视频时保留默认顺序，用户先看到四张通用场景卡片；
    // 有关联视频后按画幅与语言推荐排序。
    if dimensions.is_none() {
        return PRESETS.iter().map(|p| p.id).collect();
    }
    let mut ids: Vec<&'static str> = PRESETS.iter().map(|p| p.id).collect();
    let priority: &[&str] = if portrait {
        &[
            "vertical",
            "talking",
            "karaoke",
            "variety",
            "online",
            "classic",
            "streaming",
            "course",
            "doc",
            "news",
            "cinema",
            "vlog",
        ]
    } else if latin {
        &[
            "cinema",
            "streaming",
            "doc",
            "course",
            "news",
            "classic",
            "karaoke",
            "online",
            "variety",
            "talking",
            "vlog",
            "vertical",
        ]
    } else {
        &[
            "streaming",
            "cinema",
            "online",
            "doc",
            "course",
            "news",
            "variety",
            "vlog",
            "classic",
            "karaoke",
            "talking",
            "vertical",
        ]
    };
    ids.sort_by_key(|id| {
        let rank = priority
            .iter()
            .position(|candidate| *candidate == *id)
            .unwrap_or(priority.len() + 1);
        (rank, *id)
    });
    ids
}

/// 样式参数以短边 1080 为基准。只在渲染时换算到高度固定的 ASS 画布，
/// 保留文档里的字号和手调参数，避免换视频、反复保存造成累积缩放。
pub fn style_for_video(style: &AssStyle, dimensions: Option<(u32, u32)>) -> AssStyle {
    let mut out = style.clone();
    let Some((w, h)) = dimensions.filter(|&(w, h)| w > 0 && w < h) else {
        return out;
    };
    let scale = w as f32 / h as f32;
    out.font_size = (style.font_size * scale).round().max(1.);
    out.margin_h = (style.margin_h * scale).round();
    // 底距仍以画面高度为基准，避免字幕压到短视频底部的操作区域。
    out.outline_width *= scale;
    out.shadow *= scale;
    out.background.padding_x *= scale;
    out.background.padding_y *= scale;
    out.background.radius *= scale;
    out
}

/// 每个手动换行之间独立排版。按剩余行宽的平方惩罚参差，避免末行只剩一两个字。
/// 优先在标点或词间断开。极长单词无处可断时仍允许折行，不裁掉正文。
fn wrap_dialogue(line: &str, capacity: f32, offset: usize, breaks: &mut Vec<usize>) {
    if line.chars().map(char_width_em).sum::<f32>() <= capacity {
        return;
    }
    let chars: Vec<_> = line.char_indices().collect();
    let n = chars.len();
    let mut cost = vec![f32::INFINITY; n + 1];
    let mut next = vec![n; n];
    cost[n] = 0.;
    for i in (0..n).rev() {
        let mut used = 0.;
        for j in i..n {
            let ch = chars[j].1;
            used += char_width_em(ch);
            if used > capacity && j > i {
                break;
            }
            let penalty = if j + 1 == n {
                0.
            } else {
                let after = chars[j + 1].1;
                if after.is_whitespace()
                    || "，。！？；：、…）》】”’.,!?:;".contains(after)
                    || "（《【“‘".contains(ch)
                    || ch.is_ascii_alphanumeric() && after.is_ascii_alphanumeric()
                {
                    10000.
                } else if "。！？；!?;".contains(ch) {
                    0.
                } else if "，、：,:".contains(ch) || ch.is_whitespace() {
                    5.
                } else {
                    12.
                }
            };
            let score = cost[j + 1] + (capacity - used).powi(2) + penalty;
            if score < cost[i] {
                cost[i] = score;
                next[i] = j + 1;
            }
        }
    }
    let mut at = next[0];
    while at < n {
        breaks.push(offset + chars[at].0);
        at = next[at];
    }
}

/// ASS 固定纵向分辨率，横向跟随视频。已是默认画幅时保留原有输出。
fn video_canvas_width(dimensions: Option<(u32, u32)>) -> Option<f32> {
    let (w, h) = dimensions?;
    if w == 0 || h == 0 {
        return None;
    }
    Some((PLAY_RES_Y as f32 * w as f32 / h as f32).max(1.))
}

const SAFE_FRACTION: f32 = 0.84;
pub fn safe_line_width(dimensions: Option<(u32, u32)>) -> Option<f32> {
    video_canvas_width(dimensions).map(|w| w * SAFE_FRACTION)
}

/// 用 style_for_video 换算后的样式计算软换行。位置为原文 UTF-8 字节偏移，逐词着色和
/// ASS 共用，避免改变文档、手动换行和逐词时间戳的关联键。
pub fn video_line_breaks(
    text: &str,
    style: &AssStyle,
    dimensions: Option<(u32, u32)>,
) -> Vec<usize> {
    // 未关联视频时沿用导出默认的 1920×1080 画布。
    let safe = safe_line_width(dimensions).unwrap_or(PLAY_RES_X as f32 * SAFE_FRACTION);
    let padding = if style.background_visible() {
        style.background.padding_x
    } else {
        style.outline_width
    };
    let width = (safe.min(safe / SAFE_FRACTION - 2.0 * style.margin_h) - 2.0 * padding)
        .max(style.font_size);
    let mut breaks = Vec::new();
    let mut start = 0;
    for line in text.split('\n') {
        wrap_dialogue(line, width / style.font_size, start, &mut breaks);
        start += line.len() + 1;
    }
    breaks
}

/// 标出自动折行，回读时只去掉渲染端补的换行，保留原文换行。
pub(super) const ASS_SOFT_BREAK: &str = r"{OneAsrWrap}\N";

pub fn insert_breaks(text: &str, breaks: &[usize]) -> String {
    let mut out = String::with_capacity(text.len() + breaks.len());
    let mut head = 0;
    for &pos in breaks {
        out.push_str(&text[head..pos]);
        out.push('\n');
        head = pos;
    }
    out.push_str(&text[head..]);
    out
}

/// RGBA → ASS 颜色 `&HAABBGGRR`（alpha 在 ASS 里是「透明度」，0=不透明，须取反）。
pub fn ass_colour(rgba: Rgba8) -> String {
    let alpha = 255u16.saturating_sub(u16::from(rgba[3]));
    format!(
        "&H{:02X}{:02X}{:02X}{:02X}",
        alpha, rgba[2], rgba[1], rgba[0]
    )
}

/// `&HAABBGGRR` → RGBA（alpha 取反回来）。解析不出返回 `None`。
pub fn parse_ass_colour(raw: &str) -> Option<Rgba8> {
    let hex = raw.trim().trim_start_matches("&H").trim_start_matches("&h");
    let value = u32::from_str_radix(hex, 16).ok()?;
    let alpha = 255u8.saturating_sub(((value >> 24) & 0xFF) as u8);
    Some([
        (value & 0xFF) as u8,
        ((value >> 8) & 0xFF) as u8,
        ((value >> 16) & 0xFF) as u8,
        alpha,
    ])
}

/// 换行估算用的旧单字宽度（em）。保留与既有竖屏断行测试一致的阈值；
/// 背景框宽度不再走这里，改用 `font_metrics` 的内置字体精确度量表。
fn char_width_em(ch: char) -> f32 {
    if ch == ' ' || ch == '\t' {
        return 0.30;
    }
    let cp = ch as u32;
    if super::font_metrics::is_fullwidth_cjk(cp) {
        return 1.0;
    }
    match ch {
        'i' | 'l' | 'j' | '.' | ',' | ':' | ';' | '\'' | '!' | '|' | '(' | ')' | '[' | ']' => 0.28,
        'm' | 'w' | 'M' | 'W' => 0.85,
        _ => 0.55,
    }
}

/// 一行文本的通用估算宽度（PlayRes 单位）。无样式上下文时使用回落字体表；
/// 已知字体/字重时请使用 [`measure_text_width_for_style`]。
pub fn measure_text_width(text: &str, font_size: f32) -> f32 {
    let em: f32 = text
        .chars()
        .map(super::font_metrics::fallback_char_width_em)
        .sum();
    em * font_size * super::font_metrics::FALLBACK_LIBASS_EM_SCALE
}

/// 按样式指定的字体、字重与斜体量测单行宽度（PlayRes 单位）。
/// 内置 5 家族（7 个字面）走从字体文件提取的精确前进宽表，消除背景框两侧虚胖。
pub fn measure_text_width_for_style(text: &str, style: &AssStyle) -> f32 {
    super::font_metrics::measure_line_px(text, style)
}

/// 一行字幕的行高（PlayRes）：libass 单元高与 `Fontsize` 基本 1:1（实测 64px 下
/// 行距 ~65px、单行墨迹高 ~52px），旧值 1.25× 会让多行背景盒明显偏高。
pub fn line_height(font_size: f32) -> f32 {
    font_size
}

/// 文本块尺寸（不含内边距）：宽 = 最宽一行，高 = 行数 × 行高。
/// 空行也算一行（条目正文为空时不发事件，走到这里的是非空条目）。
pub fn measure_text_block(text: &str, font_size: f32) -> (f32, f32) {
    let mut width = 0.0f32;
    let mut lines = 0usize;
    for line in text.split('\n') {
        lines += 1;
        width = width.max(measure_text_width(line, font_size));
    }
    let lines = lines.max(1);
    (width, lines as f32 * line_height(font_size))
}

/// 背景盒尺寸与尾标点右移补偿：文本块 + 两侧内边距 + 少量抗舍入安全量（左右各 +2，上下各 +1）。
fn measure_box(text: &str, style: &AssStyle) -> (f32, f32, f32) {
    let (tw, th, trim_x) = super::font_metrics::measure_boxed_text(text, style);
    (
        tw + 2.0 * style.background.padding_x + 4.0,
        th + 2.0 * style.background.padding_y + 2.0,
        trim_x,
    )
}

/// 背景盒左上角（PlayRes）：按对齐把盒子贴到画布对应边（留白吃 margin_*）。
fn box_origin(canvas_width: f32, box_w: f32, box_h: f32, style: &AssStyle) -> (f32, f32) {
    let x = match style.alignment.horizontal() {
        0 => style.margin_h,
        2 => canvas_width - style.margin_h - box_w,
        _ => (canvas_width - box_w) / 2.0,
    };
    let y = match style.alignment.vertical() {
        0 => style.margin_v,
        2 => PLAY_RES_Y as f32 - style.margin_v - box_h,
        _ => (PLAY_RES_Y as f32 - box_h) / 2.0,
    };
    (
        x.clamp(0.0, (canvas_width - box_w).max(0.0)),
        y.clamp(0.0, (PLAY_RES_Y as f32 - box_h).max(0.0)),
    )
}

/// 圆角矩形绘制路径（`\p1` 命令，坐标以盒子左上角为原点，PlayRes 1:1）。
/// 圆角用三次贝塞尔近似圆弧（κ≈0.5523）。半径超过半边高时钳到半高，
/// 不然路径自交、libass 填充结果不可预期。
pub fn rounded_rect_path(width: f32, height: f32, radius: f32) -> String {
    let w = width.max(0.0).round() as i64;
    let h = height.max(0.0).round() as i64;
    let r = radius.clamp(0.0, (w.min(h) as f32) / 2.0).round() as i64;
    if r <= 0 || w == 0 || h == 0 {
        return format!("m 0 0 l {w} 0 l {w} {h} l 0 {h}");
    }
    let c = (r as f64 * 0.5523).round() as i64;
    // 顺时针一圈：上边 → 右上圆角 → 右边 → 右下圆角 → 下边 → 左下圆角 → 左边 → 左上圆角。
    let mut path = String::new();
    path.push_str(&format!("m {r} 0 l {} 0", w - r));
    path.push_str(&format!(" b {} 0 {} {} {} {}", w - r + c, w, r - c, w, r));
    path.push_str(&format!(" l {w} {}", h - r));
    path.push_str(&format!(
        " b {w} {} {} {} {} {}",
        h - r + c,
        w - r + c,
        h,
        w - r,
        h
    ));
    path.push_str(&format!(" l {r} {h}"));
    path.push_str(&format!(" b {} {h} 0 {} 0 {}", r - c, h - r + c, h - r));
    path.push_str(&format!(" l 0 {r}"));
    path.push_str(&format!(" b 0 {} {} 0 {r} 0", r - c, r - c));
    path
}

/// 绘制事件的填充色标签：固定用背景色（不含透明度取反时最容易写错的
/// 那一侧单独走 `ass_colour`，两条事件共用同一转换）。
fn drawing_tags(x: f32, y: f32, style: &AssStyle, anim: &str) -> String {
    // 注意：\p1 开绘制后，\p0 必须放在路径之后的第二个标签块里（见
    // render_styled_ass），写回本块会当场关掉绘制、路径被当正文画出来。
    format!(
        "{{\\pos({:.0},{:.0})\\an7\\p1\\1c{}&\\alpha{}{anim}}}",
        x,
        y,
        ass_colour(style.background.color),
        ass_colour_alpha(style.background.color[3])
    )
}

fn ass_colour_alpha(alpha: u8) -> String {
    format!("&H{:02X}&", 255u16.saturating_sub(u16::from(alpha)))
}

/// 文字事件在背景盒下的定位标签：盒子本身已由 `box_origin` 贴到画布对应边，
/// 盒内文字统一用垂直居中锚点（4/5/6）落在盒高正中，并叠加字体的光学垂直微调，
/// 抵消 `winAscent`/`winDescent` 不对称造成的偏下；`trim_x` 为收敛尾随全宽标点
/// 右侧留白后所需的水平补偿，使墨迹视觉居中。
fn text_tags(
    box_x: f32,
    box_y: f32,
    box_w: f32,
    box_h: f32,
    trim_x: f32,
    style: &AssStyle,
    anim: &str,
) -> String {
    let inner_left = box_x + style.background.padding_x + 2.0;
    let inner_right = box_x + box_w - style.background.padding_x - 2.0;
    let center_y = box_y + box_h / 2.0 + super::font_metrics::optical_y_offset_px(style);
    let (anchor, px) = match style.alignment.horizontal() {
        0 => (4, inner_left),
        2 => (6, inner_right + trim_x),
        _ => (5, box_x + box_w / 2.0 + trim_x / 2.0),
    };
    format!("{{\\pos({px:.0},{center_y:.0})\\an{anchor}{anim}}}")
}

/// 正文进 ASS 事件：换行 `\n` → `\N`，其余 `{`/`}` 转义掉（条目文字里出现
/// 花括号会被 libass 当样式标签吃掉，得用全角或直接去掉——这里去掉，不改字义）。
/// 不做首尾裁剪的正文转义（卡拉OK逐段拼装时段间的空格不能被 trim 掉）。
fn ass_body_piece(text: &str, offset: usize, breaks: &[usize]) -> String {
    let mut out = String::with_capacity(text.len());
    for (i, ch) in text.char_indices() {
        if breaks.binary_search(&(offset + i)).is_ok() {
            out.push_str(ASS_SOFT_BREAK);
        }
        match ch {
            '\n' => out.push_str("\\N"),
            '{' | '}' => {}
            _ => out.push(ch),
        }
    }
    out
}

/// 带逐字时机的正文：开头临时指定双色（`\1c` 已唱黄、`\2c` 待唱白），
/// 每段前写它自己的 `\k` 时长（厘秒）。
///
/// 写回必须与解析口径一一对应：`finished::ass_karaoke_segments` 把每个
/// `\k` 标签的值记到它后面的那一段，所以这里的标签只能写该段自身时长。
/// 从前把时长前移一段（首段 0、其后记前一段）会把最后一段的时长整段丢掉，
/// 每保存再导入一轮便漂移一段、总时长持续缩水；现在逐段写回自身时长，
/// 反复保存/导入的时间原样稳定。拼接文本与条目正文不一致时返回 `None`
/// 让调用方退回纯文本，错位标签比没有更糟。
fn karaoke_body(
    cue: &Cue,
    segments: &[KaraokeSegment],
    style: &AssStyle,
    breaks: &[usize],
) -> Option<String> {
    if !style.karaoke_enabled {
        return None;
    }
    let joined: String = segments.iter().map(|seg| seg.text.as_str()).collect();
    if joined.trim() != cue.text.trim() {
        return None;
    }
    let mut out = format!(
        "{{\\1c{}&\\2c{}&}}",
        ass_colour(style.karaoke_color),
        ass_colour(style.primary)
    );
    let leading = joined.len() - joined.trim_start().len();
    let shifted;
    let breaks = if leading == 0 {
        breaks
    } else {
        shifted = breaks.iter().map(|pos| pos + leading).collect::<Vec<_>>();
        &shifted
    };
    let mut offset: usize = 0;
    for seg in segments {
        out.push_str(&format!("{{\\k{}}}", seg.duration_ms / 10));
        out.push_str(&ass_body_piece(&seg.text, offset, breaks));
        offset += seg.text.len();
    }
    Some(out)
}

pub(crate) fn style_to_json(style: &AssStyle) -> serde_json::Value {
    let style = style.clone().clamped();
    serde_json::json!({
        "font_name": style.font_name,
        "font_size": style.font_size,
        "bold": style.bold,
        "italic": style.italic,
        "underline": style.underline,
        "shadow_color": style.shadow_color,
        "primary": style.primary,
        "karaoke_enabled": style.karaoke_enabled,
        "karaoke_color": style.karaoke_color,
        "animation": style.animation.id(),
        "animation_ms": style.animation_ms,
        "outline_color": style.outline_color,
        "outline_width": style.outline_width,
        "shadow": style.shadow,
        "alignment": style.alignment.code(),
        "margin_h": style.margin_h,
        "margin_v": style.margin_v,
        "background": {
            "enabled": style.background.enabled,
            "color": style.background.color,
            "padding_x": style.background.padding_x,
            "padding_y": style.background.padding_y,
            "radius": style.background.radius,
        },
    })
}

/// 样式的专有元数据注释行：`; OneAsrStyle: <紧凑 JSON>`，写进本应用 ASS
/// 导出的 `[Script Info]` 段。ASS 里以 `;` 起头的行是注释，播放器忽略、
/// 但随文件往返保留——重导入时由 [`parse_oneasr_style`] 读回完整样式参数
/// （含背景盒等 `Style:` 行装不下的部分）。只写钳制后的值，字体已过安全门。
/// JSON 构造只用基本类型，序列化不会失败；失败时宁可不写也不写坏标记。
pub(crate) fn oneasr_style_comment(style: &AssStyle) -> String {
    let value = style_to_json(style);
    match serde_json::to_string(&value) {
        Ok(json) => format!("; OneAsrStyle: {json}\n"),
        Err(_) => String::new(),
    }
}

/// 成品条目 + 样式 → 完整 ASS 文档。空正文条目跳过（与 `finished` 导出同口径）。
/// 时间格式与既有 ASS 共用 `ass::fmt_ass_time`。
pub fn render_styled_ass(cues: &[Cue], style: &AssStyle) -> String {
    render_styled_ass_with_karaoke(cues, style, &|_| None)
}

/// 同上，但条目若带逐字计时（`karaoke` 按条目现查，查不到按纯文本），
/// 对白正文写回 `\k` 标签并在事件内临时指定已唱黄/待唱白双色（样式行的
/// 主色保持不变，普通行不受影响）。
/// 预览、保存、导出、压制共用这一份输出，保证所见即所得。
pub fn render_styled_ass_with_karaoke(
    cues: &[Cue],
    style: &AssStyle,
    karaoke: &dyn Fn(&Cue) -> Option<Arc<[KaraokeSegment]>>,
) -> String {
    render_styled_ass_with_overrides(cues, style, &[], karaoke)
}

fn format_style_line(name: &str, style: &AssStyle) -> String {
    let (outline_w, shadow) = style.visible_outline_and_shadow();
    format!(
        "Style: {name},{},{},{},{},{},{},{},{},{},0,100,100,0,0,1,{},{},{},{},{},{},1\n",
        style.font_name,
        style.font_size.round() as i64,
        ass_colour(style.primary),
        ass_colour(style.primary),
        ass_colour(style.outline_color),
        ass_colour(style.shadow_color),
        if style.bold { -1 } else { 0 },
        if style.italic { -1 } else { 0 },
        if style.underline { -1 } else { 0 },
        outline_w,
        shadow,
        style.alignment.code(),
        style.margin_h.round() as i64,
        style.margin_h.round() as i64,
        style.margin_v.round() as i64,
    )
}

fn emitted(cues: &[Cue]) -> impl Iterator<Item = (usize, &Cue)> {
    cues.iter()
        .enumerate()
        .filter(|(_, cue)| !cue.text.trim().is_empty())
}

fn intern_style(styles: &mut Vec<AssStyle>, style: AssStyle) -> usize {
    styles.iter().position(|s| *s == style).unwrap_or_else(|| {
        styles.push(style);
        styles.len() - 1
    })
}

pub fn oneasr_cue_styles_comment(cues: &[Cue], cue_styles: &[Option<AssStyle>]) -> String {
    let mut styles = Vec::new();
    let mut map = serde_json::Map::new();
    for (n, (ix, _)) in emitted(cues).enumerate() {
        if let Some(Some(style)) = cue_styles.get(ix) {
            map.insert(
                n.to_string(),
                intern_style(&mut styles, style.clone().clamped()).into(),
            );
        }
    }
    if map.is_empty() {
        return String::new();
    }
    let json = serde_json::json!({"styles":styles.iter().map(style_to_json).collect::<Vec<_>>(),"cues":map});
    format!("; OneAsrCueStyles: {json}\n")
}

pub fn parse_oneasr_cue_styles(text: &str, cue_count: usize) -> Vec<Option<AssStyle>> {
    let mut result = vec![None; cue_count];
    let Some(value) = text
        .lines()
        .find_map(|line| {
            let line = line.trim_start();
            line.strip_prefix("; OneAsrCueStyles:")
                .or_else(|| line.strip_prefix(";OneAsrCueStyles:"))
        })
        .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok())
    else {
        return result;
    };
    if let (Some(styles), Some(map)) = (value["styles"].as_array(), value["cues"].as_object()) {
        let styles: Vec<_> = styles.iter().map(style_from_json).collect();
        for (key, id) in map {
            if let Some(slot) = key.parse::<usize>().ok().and_then(|ix| result.get_mut(ix)) {
                *slot = id
                    .as_u64()
                    .and_then(|id| usize::try_from(id).ok())
                    .and_then(|id| styles.get(id))
                    .cloned()
                    .flatten();
            }
        }
    }
    result
}

pub fn render_styled_ass_with_overrides(
    cues: &[Cue],
    default_style: &AssStyle,
    cue_styles: &[Option<AssStyle>],
    karaoke: &dyn Fn(&Cue) -> Option<Arc<[KaraokeSegment]>>,
) -> String {
    render_styled_ass_for_video(cues, default_style, cue_styles, karaoke, None)
}

/// 已关联视频时，按真实画布宽度计算背景位置和软换行。
pub fn render_styled_ass_for_video(
    cues: &[Cue],
    default_style: &AssStyle,
    cue_styles: &[Option<AssStyle>],
    karaoke: &dyn Fn(&Cue) -> Option<Arc<[KaraokeSegment]>>,
    dimensions: Option<(u32, u32)>,
) -> String {
    let video_width = video_canvas_width(dimensions)
        .map(|width| width.round() as i64)
        .filter(|&w| w != PLAY_RES_X);
    let canvas_width = video_width.unwrap_or(PLAY_RES_X);
    let style = default_style.clone().clamped();
    let mut out = String::new();
    out.push_str("[Script Info]\n");
    out.push_str("Title: OneAsr\n");
    // 专有样式元数据（注释行，播放器忽略）：重导入时靠它恢复完整样式，
    // 不从 Style 行反推（Style 行有背景清零描边等展示口径差异）。
    out.push_str(&oneasr_style_comment(&style));
    out.push_str(&oneasr_cue_styles_comment(cues, cue_styles));
    out.push_str("ScriptType: v4.00+\n");
    out.push_str(&format!("PlayResX: {canvas_width}\n"));
    out.push_str(&format!("PlayResY: {PLAY_RES_Y}\n"));
    // 有背景盒时文字不许 libass 自动换行（盒子是按原样行量出来的，
    // 自动换行会让字跑出盒）；纯描边时放开由 libass 断行。
    let wrap = if video_width.is_some() || style.background_visible() {
        2
    } else {
        0
    };
    out.push_str(&format!("WrapStyle: {wrap}\n"));
    out.push_str("ScaledBorderAndShadow: yes\n");
    out.push_str("YCbCr Matrix: TV.709\n\n");
    out.push_str("[V4+ Styles]\n");
    out.push_str(
        "Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, \
         OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, \
         ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, \
         Alignment, MarginL, MarginR, MarginV, Encoding\n",
    );

    let style = style_for_video(&style, dimensions);
    out.push_str(&format_style_line("Default", &style));
    let mut styles = vec![style];
    let ids: Vec<_> = emitted(cues)
        .map(|(ix, _)| match cue_styles.get(ix) {
            Some(Some(s)) => intern_style(
                &mut styles,
                style_for_video(&s.clone().clamped(), dimensions),
            ),
            _ => 0,
        })
        .collect();
    let mut names = vec![String::from("Default")];
    for (id, s) in styles.iter().enumerate().skip(1) {
        let name = format!("Cue{id}");
        out.push_str(&format_style_line(&name, s));
        names.push(name);
    }
    out.push_str("\n[Events]\n");
    out.push_str(
        "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
    );
    for ((_, cue), id) in emitted(cues).zip(ids) {
        let style = &styles[id];
        let name = &names[id];
        let q = match (wrap, style.background_visible()) {
            _ if video_width.is_some() => "",
            (0, true) => r"\q2",
            (2, false) => r"\q0",
            _ => "",
        };
        let start = crate::subtitle::ass::fmt_ass_time(cue.start_ms);
        let end = crate::subtitle::ass::fmt_ass_time(cue.end_ms);
        let cue_len_ms = cue.end_ms.saturating_sub(cue.start_ms);
        let anim_tags = format!(
            "{q}{}",
            animation_ass_tags(style.animation, style.animation_ms, cue_len_ms)
        );
        let text = cue.text.trim();
        let breaks = video_line_breaks(text, style, dimensions);
        let body = karaoke(cue)
            .filter(|segments| !segments.is_empty())
            .and_then(|segments| karaoke_body(cue, &segments, style, &breaks))
            .unwrap_or_else(|| ass_body_piece(text, 0, &breaks));
        if style.background_visible() {
            let (box_w, box_h, trim_x) = measure_box(&insert_breaks(text, &breaks), style);
            let (box_x, box_y) = box_origin(canvas_width as f32, box_w, box_h, style);
            let box_anim = format!(
                "{q}{}",
                animation_box_ass_tags(style.animation, style.animation_ms, cue_len_ms)
            );
            let path = rounded_rect_path(box_w, box_h, style.background.radius);
            out.push_str(&format!(
                "Dialogue: 0,{start},{end},{name},,0,0,0,,{}{path}{{\\p0}}\n",
                drawing_tags(box_x, box_y, style, &box_anim)
            ));
            out.push_str(&format!(
                "Dialogue: 1,{start},{end},{name},,0,0,0,,{}{body}\n",
                text_tags(box_x, box_y, box_w, box_h, trim_x, style, &anim_tags)
            ));
        } else {
            out.push_str(&format!(
                "Dialogue: 0,{start},{end},{name},,0,0,0,,{}{body}\n",
                if anim_tags.is_empty() {
                    String::new()
                } else {
                    format!("{{{anim_tags}}}")
                }
            ));
        }
    }
    out
}

/// 解析本模块生成的 `Style:` 行回参数（回读校验与「打开 ASS 恢复样式」共用
/// 解析路径时，只认本模块的 Default 行；字段解不出就用默认顶上，不整份拒绝）。
pub fn parse_styled_style_line(line: &str) -> Option<AssStyle> {
    let rest = line.trim().strip_prefix("Style:")?;
    let fields: Vec<&str> = rest.split(',').collect();
    if fields.len() < 23 {
        return None;
    }
    let text = |ix: usize| fields.get(ix).map(|s| s.trim().to_string());
    let num = |ix: usize| text(ix).and_then(|s| s.parse::<f32>().ok());
    let colour = |ix: usize| text(ix).and_then(|s| parse_ass_colour(&s));
    let mut style = AssStyle::default();
    if let Some(font) = text(1).filter(|font| !font.is_empty()) {
        style.font_name = font;
    }
    style.font_size = num(2).unwrap_or(style.font_size);
    style.primary = colour(3).unwrap_or(WHITE);
    style.outline_color = colour(5).unwrap_or(WHITE);
    style.shadow_color = colour(6).unwrap_or(SHADOW_DARK);
    style.underline = text(9).as_deref() == Some("-1");
    style.bold = text(7).as_deref() == Some("-1");
    style.italic = text(8).as_deref() == Some("-1");
    style.outline_width = num(16).unwrap_or(style.outline_width);
    style.shadow = num(17).unwrap_or(style.shadow);
    style.alignment = text(18)
        .and_then(|s| s.parse::<i64>().ok())
        .and_then(AssAlignment::from_code)
        .unwrap_or(style.alignment);
    style.margin_h = num(19).unwrap_or(style.margin_h);
    style.margin_v = num(21).unwrap_or(style.margin_v);
    Some(style.clamped())
}

/// 从本应用 ASS 导出的专有注释 `; OneAsrStyle: ...` 读回完整样式。
///
/// 没有这行标记（外部 ASS、旧文件、手工改坏的 JSON）返回 `None`——不从
/// `Style:` 行猜测恢复（背景盒存在时描边/阴影在 Style 行被清零，反推会
/// 得到错误样式），调用方应回默认样式。标记在场时逐字段容错：字段缺失或
/// 类型不对就用默认值顶上，字体过 [`sanitized_font_name`] 安全门（不安全
/// 字符/超长回默认字体），数值最后统一过 [`AssStyle::clamped`] 钳位（非
/// 有限浮点不采纳）。只认第一条标记行，它坏了就返回 `None`，不扫后面的
/// 行碰运气。
fn rgba_from_json(value: &serde_json::Value) -> Option<Rgba8> {
    let parts = value.as_array()?;
    if parts.len() != 4 {
        return None;
    }
    let mut rgba = [0u8; 4];
    for (slot, part) in rgba.iter_mut().zip(parts) {
        let channel = part.as_u64()?;
        if channel > 255 {
            return None;
        }
        *slot = channel as u8;
    }
    Some(rgba)
}

fn apply_background_json(
    style: &mut AssStyle,
    object: &serde_json::Map<String, serde_json::Value>,
) {
    let Some(background) = object.get("background").and_then(|value| value.as_object()) else {
        return;
    };
    if let Some(enabled) = background
        .get("enabled")
        .and_then(serde_json::Value::as_bool)
    {
        style.background.enabled = enabled;
    }
    if let Some(color) = background.get("color").and_then(rgba_from_json) {
        style.background.color = color;
    }
    let number = |key: &str| -> Option<f32> {
        let number = background.get(key)?.as_f64()?;
        number.is_finite().then_some(number as f32)
    };
    if let Some(padding_x) = number("padding_x") {
        style.background.padding_x = padding_x;
    }
    if let Some(padding_y) = number("padding_y") {
        style.background.padding_y = padding_y;
    }
    if let Some(radius) = number("radius") {
        style.background.radius = radius;
    }
}

pub fn parse_oneasr_style(text: &str) -> Option<AssStyle> {
    let payload = text.lines().find_map(|line| {
        let line = line.trim_start();
        line.strip_prefix("; OneAsrStyle:")
            .or_else(|| line.strip_prefix(";OneAsrStyle:"))
    })?;
    let value: serde_json::Value = serde_json::from_str(payload.trim()).ok()?;
    style_from_json(&value)
}

pub(crate) fn style_from_json(value: &serde_json::Value) -> Option<AssStyle> {
    let object = value.as_object()?;
    let number = |key: &str| -> Option<f32> {
        let number = object.get(key)?.as_f64()?;
        number.is_finite().then_some(number as f32)
    };
    let flag = |key: &str| object.get(key).and_then(serde_json::Value::as_bool);
    let mut style = AssStyle::default();
    if let Some(font) = object
        .get("font_name")
        .and_then(serde_json::Value::as_str)
        .and_then(sanitized_font_name)
    {
        style.font_name = font;
    }
    if let Some(font_size) = number("font_size") {
        style.font_size = font_size;
    }
    if let Some(bold) = flag("bold") {
        style.bold = bold;
    }
    style.karaoke_enabled = flag("karaoke_enabled").unwrap_or(style.karaoke_enabled);
    style.karaoke_color = object
        .get("karaoke_color")
        .and_then(rgba_from_json)
        .unwrap_or(style.karaoke_color);
    style.animation = object
        .get("animation")
        .and_then(serde_json::Value::as_str)
        .and_then(AssAnimation::from_id)
        .unwrap_or_default();
    if let Some(ms) = object
        .get("animation_ms")
        .and_then(serde_json::Value::as_u64)
    {
        style.animation_ms = u32::try_from(ms).unwrap_or(u32::MAX);
    }
    style.underline = flag("underline").unwrap_or(false);
    style.shadow_color = object
        .get("shadow_color")
        .and_then(rgba_from_json)
        .unwrap_or(SHADOW_DARK);
    if let Some(italic) = flag("italic") {
        style.italic = italic;
    }
    if let Some(primary) = object.get("primary").and_then(rgba_from_json) {
        style.primary = primary;
    }
    if let Some(outline) = object.get("outline_color").and_then(rgba_from_json) {
        style.outline_color = outline;
    }
    if let Some(outline_width) = number("outline_width") {
        style.outline_width = outline_width;
    }
    if let Some(shadow) = number("shadow") {
        style.shadow = shadow;
    }
    if let Some(code) = object.get("alignment").and_then(serde_json::Value::as_i64)
        && let Some(alignment) = AssAlignment::from_code(code)
    {
        style.alignment = alignment;
    }
    if let Some(margin_h) = number("margin_h") {
        style.margin_h = margin_h;
    }
    if let Some(margin_v) = number("margin_v") {
        style.margin_v = margin_v;
    }
    apply_background_json(&mut style, object);
    Some(style.clamped())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cue(start_ms: u64, end_ms: u64, text: &str) -> Cue {
        Cue {
            index: 0,
            start_ms,
            end_ms,
            text: text.to_string(),
        }
    }

    fn animated_line(style: &AssStyle) -> String {
        render_styled_ass_with_karaoke(&[cue(100, 1100, "甲乙")], style, &|_| {
            Some(std::sync::Arc::from([
                KaraokeSegment {
                    duration_ms: 370,
                    text: "甲".into(),
                },
                KaraokeSegment {
                    duration_ms: 630,
                    text: "乙".into(),
                },
            ]))
        })
    }

    #[test]
    fn cue_override_ass() {
        let base = AssStyle::default();
        let mut boxed = legacy_box_style();
        boxed.animation = AssAnimation::Fade;
        boxed.karaoke_color = [255, 0, 0, 255];
        let plain = AssStyle {
            font_size: 84.,
            ..base.clone()
        };
        let cues = [
            cue(0, 100, " "),
            cue(100, 1100, "甲乙"),
            cue(1100, 2100, "乙"),
            cue(2100, 3100, "丙"),
            cue(3100, 4100, "丁"),
        ];
        let styles = [
            Some(plain.clone()),
            Some(boxed.clone()),
            Some(boxed.clone()),
            Some(plain.clone()),
            Some(base.clone()),
        ];
        let render = |styles: &[Option<AssStyle>]| {
            render_styled_ass_with_overrides(&cues, &base, styles, &|_| None)
        };
        assert_eq!(
            render(&[None, None]),
            render_styled_ass_with_karaoke(&cues, &base, &|_| None)
        );
        let ass = render(&styles);
        assert_eq!(ass.matches("Style: Cue1,").count(), 1);
        assert_eq!(ass.matches("Style: Cue2,").count(), 1);
        let lines: Vec<_> = ass.lines().filter(|l| l.starts_with("Dialogue:")).collect();
        assert_eq!(lines.len(), 6);
        for line in &lines[..4] {
            assert!(line.contains(",Cue1,") && line.contains(r"\q2") && line.contains(r"\fad"));
        }
        assert!(lines[0].contains(r"\p1") && lines[1].starts_with("Dialogue: 1,"));
        assert!(lines[4].contains(",Cue2,") && lines[5].contains(",Default,"));
        let parsed = crate::subtitle::finished::parse_ass(&ass);
        assert_eq!(parsed.len(), 4);
        assert_eq!(parse_oneasr_style(&ass), Some(base.clone()));
        assert_eq!(parse_oneasr_cue_styles(&ass, parsed.len()), styles[1..]);
        let reverse =
            render_styled_ass_with_overrides(&cues[1..2], &boxed, &[Some(base)], &|_| None);
        assert!(reverse.contains("WrapStyle: 2") && reverse.contains(r"\q0"));
        let song = render_styled_ass_with_overrides(&cues[1..2], &plain, &styles[1..], &|_| {
            Some(Arc::from([
                KaraokeSegment {
                    text: "甲".into(),
                    duration_ms: 370,
                },
                KaraokeSegment {
                    text: "乙".into(),
                    duration_ms: 630,
                },
            ]))
        });
        assert!(song.contains(r"\1c&H000000FF&"));
    }
    #[test]
    fn cue_override_invalid_metadata() {
        for raw in ["", "; OneAsrCueStyles: {", "; OneAsrCueStyles: []"] {
            assert_eq!(parse_oneasr_cue_styles(raw, 1), [None]);
        }
        let raw = r#";OneAsrCueStyles: {"styles":[null,{"font_name":"Bad,Font\nDialogue:","font_size":9999}],"cues":{"0":1,"1":0,"2":9,"3":-1,"x":1,"999":1}}"#;
        let parsed = parse_oneasr_cue_styles(raw, 4);
        let style = parsed[0].as_ref().unwrap();
        assert!(!style.font_name.contains([',', '\n']));
        assert!(style.font_size < 9999.);
        assert_eq!(parsed[1..], [None, None, None]);
    }
    #[test]
    fn karaoke_customization_and_disable_in_ass() {
        let mut style = AssStyle {
            karaoke_color: [255, 0, 0, 255],
            primary: [0, 0, 255, 255],
            ..Default::default()
        };
        assert!(animated_line(&style).contains(r"{\1c&H000000FF&\2c&H00FF0000&}{\k37}甲{\k63}乙"));
        style.karaoke_enabled = false;
        let plain = animated_line(&style);
        assert!(
            plain.contains("甲乙")
                && !plain.contains(r"\k")
                && !plain.contains(r"\1c")
                && !plain.contains(r"\2c")
        );
    }
    #[test]
    fn animation_tags_sample_and_reimport() {
        use AssAnimation::{Fade, Pop};
        let pop = r"\fad(180,180)\fscx88\fscy88\t(0,180,\fscx100\fscy100)";
        assert_eq!(animation_ass_tags(Pop, 180, 1000), pop);
        assert_eq!(animation_ass_tags(Fade, 180, 101), r"\fad(50,50)");
        assert_eq!(animation_ass_tags(Pop, 180, 19), "");
        assert_eq!(animation_ass_tags(Fade, 900, 2000), r"\fad(800,800)");
        assert_eq!(animation_ass_tags(Fade, 1, 2000), r"\fad(50,50)");
        let sample = |now| animation_sample(Pop, 180, 100, 1100, now);
        assert_eq!(sample(100), (0., 0.88));
        assert_eq!(sample(190), (0.5, 0.94));
        assert_eq!(sample(600), (1., 1.));
        assert_eq!(sample(1010), (0.5, 1.));
        assert_eq!(sample(1100), (0., 1.));
        assert_eq!(animation_sample(Fade, 180, 0, 100, 25), (0.5, 1.));
        assert_eq!(animation_sample(Pop, 180, 100, 90, 100), (1., 1.));
        assert_eq!(
            style_from_json(&serde_json::json!({})),
            Some(AssStyle::default())
        );
        let mut style = AssStyle {
            animation: Pop,
            karaoke_color: [1, 2, 3, 255],
            ..Default::default()
        };
        assert!(animated_line(&style).contains(&format!("{{{pop}}}")));
        style.background.enabled = true;
        for animation in [Pop, Fade] {
            style.animation = animation;
            let ass = animated_line(&style);
            assert_eq!(parse_oneasr_style(&ass), Some(style.clone()));
            let mut events = ass.lines().filter(|l| l.starts_with("Dialogue:"));
            let drawing = events.next().unwrap();
            assert!(drawing.contains(r"\fad(180,180)") && !drawing.contains(r"\fsc"));
            assert!(
                events
                    .next()
                    .unwrap()
                    .contains(&animation_ass_tags(animation, 180, 1000))
            );
            let parsed = crate::subtitle::finished::parse_ass_karaoke(&ass);
            assert_eq!(parsed.len(), 1);
            assert_eq!(parsed[0].0.text, "甲乙");
            assert_eq!(
                parsed[0]
                    .1
                    .iter()
                    .map(|seg| (seg.text.as_str(), seg.duration_ms))
                    .collect::<Vec<_>>(),
                [("甲", 370), ("乙", 630)]
            );
        }
        style.karaoke_enabled = false;
        style.animation_ms = 330;
        assert_eq!(style_from_json(&style_to_json(&style)), Some(style));
    }

    #[test]
    fn styled_karaoke_output_sings_yellow_and_keeps_k_tags() {
        use crate::subtitle::finished::KaraokeSegment;
        use std::sync::Arc;

        let style = AssStyle::default();
        let cue = cue(0, 1_560, "Hello there now.");
        let segments: Arc<[KaraokeSegment]> = Arc::from([
            KaraokeSegment {
                duration_ms: 470,
                text: "Hello ".into(),
            },
            KaraokeSegment {
                duration_ms: 170,
                text: "there ".into(),
            },
            KaraokeSegment {
                duration_ms: 920,
                text: "now.".into(),
            },
        ]);
        let ass = render_styled_ass_with_karaoke(std::slice::from_ref(&cue), &style, &|_| {
            Some(segments.clone())
        });
        // 双色标签逐色以 & 闭合；每段 \k 写自身时长（470/170/920ms →
        // 47/17/92cs），最后一段 92 不许丢——前移写法会把它整段吞掉。
        assert!(
            ass.contains("{\\1c&H0000FFFF&\\2c&H00FFFFFF&}{\\k47}Hello {\\k17}there {\\k92}now."),
            "对白应保留闭合双色标签与逐段自身时长的卡拉OK标签: {ass}"
        );
        // 没有逐字计时时不写标签、不写双色，普通行不受卡拉OK配色影响。
        let plain = render_styled_ass(&[cue], &style);
        assert!(!plain.contains("\\k"), "普通行不该带卡拉OK标签: {plain}");
        assert!(
            !plain.contains("&H0000FFFF") && !plain.contains("\\1c"),
            "普通行不该带卡拉OK黄色双色标签: {plain}"
        );
    }

    #[test]
    fn karaoke_durations_survive_repeated_save_and_reimport_without_drift() {
        use crate::subtitle::finished::{KaraokeSegment, parse_ass_karaoke};
        use std::sync::Arc;

        let style = AssStyle::default();
        let cue = cue(0, 1_560, "Hello there now.");
        let segments: Arc<[KaraokeSegment]> = Arc::from([
            KaraokeSegment {
                duration_ms: 470,
                text: "Hello ".into(),
            },
            KaraokeSegment {
                duration_ms: 170,
                text: "there ".into(),
            },
            KaraokeSegment {
                duration_ms: 920,
                text: "now.".into(),
            },
        ]);
        // 反复「渲染保存 → 解析导入」三轮：旧的前移写法每轮把末段时长
        // 推给前一段并丢掉新末段（920 → 170 → …），时间会持续漂移。
        let mut current: Arc<[KaraokeSegment]> = segments;
        for round in 1..=3 {
            let ass = render_styled_ass_with_karaoke(std::slice::from_ref(&cue), &style, &|_| {
                Some(current.clone())
            });
            let parsed = parse_ass_karaoke(&ass);
            assert_eq!(parsed.len(), 1, "第 {round} 轮应解析出一条: {ass}");
            assert_eq!(parsed[0].0.text, cue.text, "第 {round} 轮正文");
            assert_eq!(
                parsed[0].1,
                current.as_ref(),
                "第 {round} 轮逐字时长必须逐段原样回来，不许漂移: {ass}"
            );
            assert_eq!(
                parsed[0].1.iter().map(|seg| seg.duration_ms).sum::<u64>(),
                cue.end_ms - cue.start_ms,
                "第 {round} 轮段时长之和应等于条目时长: {ass}"
            );
            current = Arc::from(parsed[0].1.clone().into_boxed_slice());
        }
    }

    #[test]
    fn oneasr_style_marker_round_trips_a_full_style_through_render() {
        let style = AssStyle {
            font_name: "Source Han Sans CN".into(),
            font_size: 72.5,
            bold: true,
            primary: [0x11, 0x22, 0x33, 0x44],
            outline_color: [0xAA, 0xBB, 0xCC, 0xDD],
            outline_width: 4.5,
            shadow: 2.5,
            underline: true,
            shadow_color: [1, 2, 3, 4],
            alignment: AssAlignment::TopRight,
            margin_h: 123.0,
            margin_v: 45.0,
            background: AssBackground {
                enabled: true,
                color: [0x01, 0x02, 0x03, 0xB3],
                padding_x: 31.0,
                padding_y: 17.0,
                radius: 9.0,
            },
            ..Default::default()
        };
        let ass = render_styled_ass(&[cue(0, 1_000, "字")], &style);
        assert!(ass.contains("; OneAsrStyle: "), "导出应带专有标记: {ass}");
        let back = parse_oneasr_style(&ass).expect("marker must parse");
        assert_eq!(back, style.clone().clamped(), "样式往返应逐项一致");
    }

    #[test]
    fn parse_oneasr_style_returns_none_without_marker_or_on_bad_json() {
        // 外部 ASS（哪怕带完整 Style 行）没有标记就不猜测恢复。
        let external = "[Script Info]\nTitle: Other\n\n[V4+ Styles]\nStyle: Default,Arial,72,&H00FFFFFF,&H00FFFFFF,&H00000000,&H00000000,-1,0,0,0,100,100,0,0,1,4,2,9,10,10,20,1\n";
        assert_eq!(parse_oneasr_style(external), None);
        assert_eq!(parse_oneasr_style(""), None);
        // 标记在但 JSON 坏掉：返回 None 而不是拿默认值冒充读到了标记。
        assert_eq!(parse_oneasr_style("; OneAsrStyle: {坏了}\n"), None);
        assert_eq!(parse_oneasr_style("; OneAsrStyle: [1,2,3]\n"), None);
    }

    #[test]
    fn parse_oneasr_style_clamps_numbers_and_rejects_unsafe_font() {
        let raw = "; OneAsrStyle: {\"font_name\":\"Bad,Font\\nDialogue: 0,x\",\"font_size\":9999,\"outline_width\":-50,\"alignment\":99,\"margin_h\":123456,\"primary\":[255,0,0],\"background\":{\"enabled\":true,\"padding_x\":999}}\n";
        let style = parse_oneasr_style(raw).expect("marker parses");
        assert_eq!(
            style.font_name,
            AssStyle::default().font_name,
            "含逗号/换行的字体名不安全，应回落默认字体"
        );
        assert_eq!(style.font_size, FONT_SIZE_MAX, "超限字号钳到上限");
        assert_eq!(style.outline_width, 0.0, "负描边钳到 0");
        assert_eq!(style.margin_h, 400.0, "超大边距钳到上限");
        assert_eq!(
            style.alignment,
            AssStyle::default().alignment,
            "未知对齐代码不采纳，用默认"
        );
        assert_eq!(
            style.primary,
            AssStyle::default().primary,
            "长度不对的颜色数组不采纳，用默认"
        );
        assert!(style.background.enabled, "背景开关独立字段仍读到");
        assert_eq!(style.background.padding_x, PADDING_MAX);
    }

    #[test]
    fn clamped_rejects_unsafe_font_and_nonfinite_numbers() {
        let mut style = AssStyle {
            font_name: "Evil,Font\nDialogue: 0,0,0,Default".into(),
            font_size: f32::NAN,
            outline_width: f32::INFINITY,
            shadow: f32::NEG_INFINITY,
            ..AssStyle::default()
        };
        style.background.radius = f32::NAN;
        let clamped = style.clamped();
        assert_eq!(clamped.font_name, AssStyle::default().font_name);
        assert_eq!(clamped.font_size, 64.0, "NaN 字号回落默认值而非扩散");
        assert_eq!(clamped.outline_width, 3.2, "+∞ 描边是非有限值，回落默认值");
        assert_eq!(clamped.shadow, 1.0, "-∞ 阴影同样是非有限值，回落默认值");
        assert_eq!(clamped.background.radius, 12.0, "NaN 半径回落默认值");
        // 正常字体（空格/连字符/中文）不被误杀，且首尾空白修掉。
        let ok = AssStyle {
            font_name: "  Source Han Sans-Medium  ".into(),
            ..AssStyle::default()
        }
        .clamped();
        assert_eq!(ok.font_name, "Source Han Sans-Medium");
    }

    #[test]
    fn styled_background_output_reimports_without_drawing_pollution() {
        use crate::subtitle::finished::{parse_ass, parse_ass_karaoke};
        let style = preset_by_id("box").expect("box preset");
        let cues = vec![
            cue(500, 2_500, "第一行\n第二行更长"),
            cue(3_000, 4_000, "第二条"),
        ];
        let ass = render_styled_ass(&cues, &style);
        assert!(ass.contains("\\p1"), "前提：确有圆角绘图行: {ass}");
        let parsed = parse_ass(&ass);
        assert_eq!(
            parsed.len(),
            cues.len(),
            "绘图行不该变成正文、文字行不该被吞: {parsed:?}"
        );
        for (got, want) in parsed.iter().zip(&cues) {
            assert_eq!(got.text, want.text);
            assert_eq!((got.start_ms, got.end_ms), (want.start_ms, want.end_ms));
        }
        // 带卡拉OK的口径同样只剩文字行（本例无 \k，段列表应为空排序一致）。
        let parsed_k = parse_ass_karaoke(&ass);
        assert_eq!(parsed_k.len(), cues.len());
        assert!(parsed_k.iter().all(|(_, segments)| segments.is_empty()));
    }

    #[test]
    fn colour_round_trips_and_alpha_is_inverted() {
        // alpha 0x80 半透明 → ASS 的 AA 应是 0x7F（255-128），BGR 顺序别写反。
        assert_eq!(ass_colour([0x11, 0x22, 0x33, 0x80]), "&H7F332211");
        assert_eq!(ass_colour(WHITE), "&H00FFFFFF");
        assert_eq!(
            parse_ass_colour("&H7F332211"),
            Some([0x11, 0x22, 0x33, 0x80])
        );
        assert_eq!(parse_ass_colour("&H00FFFFFF"), Some(WHITE));
        assert_eq!(parse_ass_colour("garbage"), None);
        assert_eq!(parse_ass_colour(""), None);
        // 断骨点：alpha 不取反时上面全错位——白色会写出 &HFFFFFFFF。
        assert_ne!(ass_colour([0xFF, 0xFF, 0xFF, 0xFF]), "&HFFFFFFFF");
    }

    #[test]
    fn style_clamps_every_knob_and_restores_empty_font() {
        let mut style = AssStyle {
            font_size: 900.0,
            outline_width: -3.0,
            shadow: 99.0,
            font_name: "   ".into(),
            ..AssStyle::default()
        };
        style.background.padding_x = 500.0;
        style.background.padding_y = -1.0;
        style.background.radius = 200.0;
        let style = style.clamped();
        assert_eq!(style.font_size, FONT_SIZE_MAX);
        assert_eq!(style.outline_width, 0.0);
        assert_eq!(style.shadow, SHADOW_MAX);
        assert_eq!(style.background.padding_x, PADDING_MAX);
        assert_eq!(style.background.padding_y, 0.0);
        assert_eq!(style.background.radius, RADIUS_MAX);
        assert!(!style.font_name.trim().is_empty(), "空字体名必须被默认顶上");
    }

    #[test]
    fn default_font_is_a_real_system_font_per_os() {
        assert_eq!(default_font_name("windows"), "Microsoft YaHei");
        assert_eq!(default_font_name("macos"), "PingFang SC");
        assert_eq!(default_font_name("linux"), "Noto Sans CJK SC");
        assert_eq!(default_font_name("plan9"), "Noto Sans CJK SC");
    }

    #[test]
    fn alignment_codes_match_ass_and_nine_grid_factors() {
        for alignment in AssAlignment::ALL {
            assert_eq!(
                AssAlignment::from_code(alignment.code()),
                Some(alignment),
                "{alignment:?} 编号往返"
            );
        }
        assert_eq!(AssAlignment::from_code(0), None);
        assert_eq!(AssAlignment::from_code(10), None);
        assert_eq!(AssAlignment::BottomCenter.code(), 2);
        assert_eq!(AssAlignment::TopLeft.horizontal(), 0);
        assert_eq!(AssAlignment::TopLeft.vertical(), 0);
        assert_eq!(AssAlignment::Center.horizontal(), 1);
        assert_eq!(AssAlignment::Center.vertical(), 1);
        assert_eq!(AssAlignment::BottomRight.horizontal(), 2);
        assert_eq!(AssAlignment::BottomRight.vertical(), 2);
    }

    #[test]
    fn text_measurement_cjk_is_wider_than_latin_and_multiline_grows() {
        let cjk = measure_text_width("你好世界", 64.0);
        let latin = measure_text_width("abcd", 64.0);
        assert!(cjk > latin, "四汉字（{cjk}）应宽于四拉丁字母（{latin}）");

        let (w1, h1) = measure_text_block("一行字", 64.0);
        let (w2, h2) = measure_text_block("一行字\n第二行更长一些", 64.0);
        assert!(w2 > w1, "多行取最宽一行：{w1} -> {w2}");
        assert!(h2 > h1, "两行高过一行：{h1} -> {h2}");
        assert!((h2 - 2.0 * line_height(64.0)).abs() < 0.01);
        assert_eq!(
            measure_text_block("", 64.0).1,
            line_height(64.0),
            "空文本按一行"
        );
        // 宽字母 m 比普通字母宽，大写宽于小写（估算规则回归守卫）。
        assert!(measure_text_width("m", 10.0) > measure_text_width("i", 10.0));
        assert!(measure_text_width("A", 10.0) > measure_text_width("a", 10.0));
        assert!(measure_text_width("t", 10.0) < measure_text_width("n", 10.0));
    }

    #[test]
    fn builtin_font_metrics_tighten_english_and_trim_trailing_cjk_punct_safely() {
        let news = preset_news();
        let en_long = "and contain huge amounts of information in how\nits wavelengths are distributed across a spectrum.";
        let (nw, nh, ntrim) = measure_box(en_long, &news);
        let text_w = nw - 2.0 * news.background.padding_x - 4.0;
        // 旧估算对 Noto Serif SC 58 Bold 的英文行虚胖到 ~1201px，现应紧贴真实字形 ~1030px。
        assert!(
            (1025.0..=1050.0).contains(&text_w),
            "news 英文宽应紧贴真实字形（1030px），实得 {text_w}"
        );
        assert_eq!(ntrim, 0.0, "英文结尾不触发 CJK 标点收敛");
        assert!((nh - (2.0 * 58.0 + 2.0 * news.background.padding_y + 2.0)).abs() < 0.01);

        // doc 同样应紧贴 Noto Serif SC Regular 56 真实字形（实测 ~947px，旧估算 ~1160px）。
        let doc = preset_doc();
        let (dw, _, _) = measure_box(en_long, &doc);
        let doc_text_w = dw - 2.0 * doc.background.padding_x - 4.0;
        assert!(
            (945.0..=975.0).contains(&doc_text_w),
            "doc 英文宽应紧贴真实字形（947px），实得 {doc_text_w}"
        );

        // 得意黑比思源宋体更窄，但仍需计入倾斜外探余量不裁字。
        let talking = preset_talking();
        let talking_w = measure_text_width_for_style("我们怎么观察宇宙", &talking);
        let serif_same = AssStyle {
            font_name: "Noto Serif SC".into(),
            ..talking.clone()
        };
        assert!(talking_w < measure_text_width_for_style("我们怎么观察宇宙", &serif_same));

        // 混排乘号 `×` 在 Noto CJK 中为全角宽（1em），不能按半角 0.55em 或回落 0.85em 低估。
        let mixed = "使用 OneAsr 生成 4K 字幕，速度提升 8.2×。";
        let mixed_no_x = "使用 OneAsr 生成 4K 字幕，速度提升 8.2a。";
        assert!(
            measure_text_width_for_style(mixed, &news)
                > measure_text_width_for_style(mixed_no_x, &news) + 15.0
        );

        // 单行或最宽行独享尾随全宽标点时收敛右侧留白，并保留视觉居中补偿。
        let cjk_1 = "我们怎么观察宇宙，";
        let (bw_punct, _, trim_1) = measure_box(cjk_1, &news);
        let raw_w = measure_text_width_for_style(cjk_1, &news);
        assert!(trim_1 > 15.0, "尾随全宽逗号应触发收敛：{trim_1}");
        assert!((bw_punct - (raw_w - trim_1 + 2.0 * news.background.padding_x + 4.0)).abs() < 0.01);

        // 安全守卫：若邻近无标点行宽度落在 (max_w - trim, max_w] 之间，不收敛以防误裁该行。
        let cjk_no_punct = "我们怎么观察宇宙天";
        let guarded = format!("{cjk_no_punct}\n{cjk_1}");
        let (_, _, trim_guarded) = measure_box(&guarded, &news);
        assert_eq!(trim_guarded, 0.0, "存在等宽无标点行时不得收敛");

        // 两个内置带背景预设都不保留会被遮蔽的死描边/死阴影。
        assert_eq!((news.outline_width, news.shadow), (0.0, 0.0));
        assert_eq!((doc.outline_width, doc.shadow), (0.0, 0.0));
    }

    #[test]
    fn rounded_rect_path_clamps_radius_and_stays_in_box() {
        let path = rounded_rect_path(200.0, 80.0, 12.0);
        assert!(path.starts_with("m 12 0"), "{path}");
        assert!(path.contains("l 188 0"), "上边到 w-r：{path}");
        assert!(path.contains("l 200 68"), "右边到 h-r：{path}");
        // 半径超上限钳到半高（40），路径不再自交出界。
        let capped = rounded_rect_path(200.0, 80.0, 999.0);
        assert!(capped.starts_with("m 40 0"), "半径钳到半高：{capped}");
        // 零半径退化成直角矩形，四角齐全。
        let square = rounded_rect_path(100.0, 50.0, 0.0);
        assert_eq!(square, "m 0 0 l 100 0 l 100 50 l 0 50");
    }

    #[test]
    fn styled_ass_without_background_is_a_plain_outline_document() {
        let style = AssStyle::default();
        let ass = render_styled_ass(&[cue(0, 1_000, "你好\n世界")], &style);
        assert!(ass.contains("PlayResX: 1920"), "{ass}");
        let expect_style = format!("Style: Default,{},64,", style.font_name);
        assert!(ass.contains(&expect_style), "字体字号进 Style 行：{ass}");
        assert!(ass.contains("&H00FFFFFF"), "白色主色不取反出错：{ass}");
        assert!(ass.contains("\\N"), "多行保留成 \\N：{ass}");
        assert!(!ass.contains("\\p1"), "无背景不发绘制事件：{ass}");
        assert!(
            !ass.contains("\\pos"),
            "无背景不强定位，交给 libass 按 Style 对齐：{ass}"
        );
        assert_eq!(ass.matches("Dialogue:").count(), 1);
    }

    #[test]
    fn styled_ass_with_background_draws_rounded_box_behind_text() {
        let mut style = AssStyle::default();
        style.background.enabled = true;
        style.background.color = [0x00, 0x00, 0x00, 0xB3];
        style.background.radius = 14.0;
        let ass = render_styled_ass(&[cue(500, 2_500, "第一行\n第二行更长")], &style);
        assert_eq!(
            ass.matches("Dialogue:").count(),
            2,
            "背景+文字各一条：{ass}"
        );
        assert!(ass.contains("\\p1"), "发绘制事件：{ass}");
        // \p0 必须在路径之后：写回 \p1 同一块会关掉绘制，路径被当正文画出、盒子消失（2026-12-12 像素验抓到的真 bug，测试按 contains 蒙混放过了）。
        let p1 = ass.find("\\p1").expect("p1");
        let path_at = ass.find("m 14 0").expect("path");
        let p0 = ass.find("\\p0").expect("p0");
        assert!(
            p1 < path_at && path_at < p0,
            "p1 < 路径 < p0 顺序不能乱：{ass}"
        );
        assert!(
            ass.contains("\\1c&H4C000000"),
            "背景色 alpha 取反（255-179=76=0x4C）：{ass}"
        );
        assert!(ass.contains("m 14 0"), "圆角半径进路径：{ass}");
        assert!(
            ass.contains("WrapStyle: 2"),
            "有盒时禁自动换行防跑框：{ass}"
        );
        // 文字事件的描边被清零（盒子托底，不叠描边糊字）。
        assert!(
            ass.contains(",1,0,0,2,"),
            "BorderStyle=1, Outline=0, Shadow=0, Alignment=2：{ass}"
        );
        // 两行文字的盒子高 = 2 行高 + 内边距*2 + 2px 抗舍入安全量：路径最高点应到这个高度。
        let (box_w, box_h, trim_x) = measure_box("第一行\n第二行更长", &style);
        let (box_x, box_y) = box_origin(PLAY_RES_X as f32, box_w, box_h, &style);
        let path = rounded_rect_path(box_w, box_h, 14.0);
        assert!(
            path.contains(&format!("l 14 {}", box_h.round() as i64)),
            "下边应到盒高：{path}"
        );
        // 盒内文字应按垂直居中锚点落在盒子正中并叠加光学垂直微调。
        let expected_y =
            box_y + box_h / 2.0 + super::super::font_metrics::optical_y_offset_px(&style);
        let expected_pos = format!(
            "\\pos({:.0},{:.0})\\an5",
            box_x + box_w / 2.0 + trim_x / 2.0,
            expected_y
        );
        assert!(
            ass.contains(&expected_pos),
            "盒内居中文字应使用 \\an5 落在盒正中（期望 {expected_pos}）：{ass}"
        );
    }

    #[test]
    fn boxed_text_tags_center_vertically_across_all_alignments() {
        for (align, expect_an) in [
            (AssAlignment::TopLeft, "\\an4"),
            (AssAlignment::BottomLeft, "\\an4"),
            (AssAlignment::TopCenter, "\\an5"),
            (AssAlignment::Center, "\\an5"),
            (AssAlignment::BottomCenter, "\\an5"),
            (AssAlignment::TopRight, "\\an6"),
            (AssAlignment::BottomRight, "\\an6"),
        ] {
            let mut style = legacy_box_style();
            style.font_name = "LXGW WenKai Lite Medium".into();
            style.alignment = align;
            let tags = text_tags(100.0, 200.0, 400.0, 120.0, 20.0, &style, "");
            assert!(tags.contains(expect_an), "{align:?} -> {tags}");
            assert!(
                tags.contains(",260)"),
                "{align:?} 纵坐标应在盒高正中 260：{tags}"
            );
            let expect_x = match align.horizontal() {
                0 => "\\pos(132,",
                2 => "\\pos(488,",
                _ => "\\pos(310,",
            };
            assert!(
                tags.contains(expect_x),
                "{align:?} 横坐标应按对齐与尾标点补偿（期望 {expect_x}）：{tags}"
            );
        }
        // Noto Serif SC 光学上移抵消 winAscent/winDescent 不对称偏下。
        let news = preset_news();
        let tags = text_tags(100.0, 200.0, 400.0, 120.0, 0.0, &news, "");
        let expect_y =
            (260.0 + super::super::font_metrics::optical_y_offset_px(&news)).round() as i64;
        assert!(tags.contains(&format!(",{expect_y})")), "news -> {tags}");
    }

    #[test]
    fn styled_ass_skips_empty_cues_and_strips_braces() {
        let style = AssStyle::default();
        let ass = render_styled_ass(&[cue(0, 1_000, "  "), cue(1_000, 2_000, "a{b}c")], &style);
        assert_eq!(ass.matches("Dialogue:").count(), 1, "空条目不落盘：{ass}");
        assert!(ass.contains("abc"), "花括号剥掉不改字义：{ass}");
        assert!(
            !ass.contains("a{b}"),
            "正文里的 {{ 不许漏进事件（会被当标签）：{ass}"
        );
    }

    #[test]
    fn transparent_background_is_treated_as_no_background() {
        let mut style = legacy_box_style();
        style.background.color[3] = 0;
        assert!(!style.background_visible());
        let ass = render_styled_ass(&[cue(0, 1_000, "字")], &style);
        assert!(!ass.contains("\\p1"), "全透明盒不发绘制事件：{ass}");
    }

    #[test]
    fn presets_cover_the_twelve_scenes_with_specified_sizes_and_unique_styles() {
        let mut ids = std::collections::HashSet::new();
        let mut styles = Vec::new();
        for preset in PRESETS {
            let style = preset.style();
            assert_eq!(
                style,
                style.clone().clamped(),
                "{} 应已在合法域内",
                preset.id
            );
            assert!(!styles.contains(&style), "重复样式 {}", preset.id);
            assert_eq!(matched_preset_id(&style), Some(preset.id));
            assert!(ids.insert(preset.id), "重复预设 id: {}", preset.id);
            styles.push(style);
        }
        assert_eq!(PRESETS.len(), 12);
        let expected = [
            ("classic", 60.0),
            ("streaming", 54.0),
            ("cinema", 52.0),
            ("doc", 56.0),
            ("online", 62.0),
            ("vertical", 62.0),
            ("talking", 66.0),
            ("variety", 68.0),
            ("course", 60.0),
            ("news", 58.0),
            ("vlog", 54.0),
            ("karaoke", 66.0),
        ];
        assert_eq!(
            PRESETS
                .iter()
                .map(|p| (p.id, p.style().font_size))
                .collect::<Vec<_>>(),
            expected
        );
        assert_eq!(PRESETS[0].id, "classic");
        assert!(AssStyle::default().karaoke_enabled);
        assert!(!preset_by_id("classic").unwrap().karaoke_enabled);
        assert_eq!(preset_by_id("nope"), None);
        assert!(!preset_by_id("classic").unwrap().background.enabled);
        assert!(preset_by_id("doc").unwrap().background.enabled);
        assert!(preset_by_id("news").unwrap().background.enabled);
        assert_eq!(
            preset_by_id("vertical").unwrap().alignment,
            AssAlignment::BottomCenter
        );
        assert_eq!(preset_by_id("vertical").unwrap().margin_v, 156.0);
        assert_eq!(preset_by_id("streaming").unwrap().font_name, "Noto Sans SC");
        assert_eq!(preset_by_id("cinema").unwrap().font_name, "Noto Serif SC");
        assert_eq!(
            preset_by_id("vlog").unwrap().font_name,
            "LXGW WenKai Lite Medium"
        );
        assert_eq!(preset_by_id("karaoke").unwrap().font_name, "Montserrat");
    }

    #[test]
    fn legacy_preset_ids_read_back_without_changing_current_styles() {
        for id in ["box", "gold", "large", "top", "neon"] {
            let style = preset_by_id(id).expect("旧 id 仍可读回");
            assert_eq!(style, style.clone().clamped());
            assert_eq!(matched_preset_id(&style), Some(id));
            assert!(
                !PRESETS.iter().any(|p| p.id == id),
                "旧 id 不在新场景列表里"
            );
        }
        assert!(preset_by_id("box").unwrap().background.enabled);
        assert_eq!(
            preset_by_id("top").unwrap().alignment,
            AssAlignment::TopCenter
        );
        assert_eq!(preset_by_id("large").unwrap().font_size, 96.0);
        assert_eq!(
            preset_by_id("gold").unwrap().karaoke_color,
            [0x68, 0xF5, 0xFF, 0xFF]
        );
        assert_eq!(
            preset_by_id("neon").unwrap().primary,
            [0x7D, 0xF9, 0xFF, 0xFF]
        );
    }

    #[test]
    fn preset_highlights_stand_apart_and_boxes_protect_light_text() {
        for preset in PRESETS {
            let style = preset.style();
            let delta = (0..3)
                .map(|i| style.primary[i].abs_diff(style.karaoke_color[i]))
                .max()
                .unwrap();
            assert!(delta >= 100, "{} 高亮色与正文过近", preset.id);
            if style.background_visible() {
                assert!(
                    style.background.color[3] >= 166,
                    "{} 亮背景下遮罩不足",
                    preset.id
                );
            }
        }
        for id in ["vertical", "talking", "variety", "karaoke"] {
            assert!(
                preset_by_id(id).unwrap().karaoke_enabled,
                "{id} 默认逐字高亮"
            );
        }
        for preset in PRESETS {
            if !["vertical", "talking", "variety", "karaoke"].contains(&preset.id) {
                assert!(
                    !preset.style().karaoke_enabled,
                    "{} 不应默认逐字高亮",
                    preset.id
                );
            }
        }
        // 无词时间戳时静态显示：ASS 不带 \k，也不写双色标签。
        for id in ["vertical", "talking", "variety", "karaoke"] {
            let ass = render_styled_ass(&[cue(0, 1_000, "甲乙")], &preset_by_id(id).unwrap());
            assert!(!ass.contains("\\k"), "{id} 无词时间戳不该有卡拉OK标签");
            assert!(!ass.contains("\\1c"), "{id} 无词时间戳不该有双色标签");
        }
        // 有词时间戳时四个预设确实输出双色逐字高亮。
        for id in ["vertical", "talking", "variety", "karaoke"] {
            let ass = animated_line(&preset_by_id(id).unwrap());
            assert!(
                ass.contains("\\k37") && ass.contains("\\1c"),
                "{id} 逐字高亮未生效"
            );
        }
    }

    #[test]
    fn recommended_order_follows_orientation_and_language_without_mutating_styles() {
        let all: Vec<&str> = PRESETS.iter().map(|p| p.id).collect();
        let portrait = recommended_preset_order(Some((1080, 1920)), "zh");
        assert_eq!(portrait.len(), 12);
        assert_eq!(portrait[0], "vertical");
        assert_eq!(portrait[1], "talking");
        assert_eq!(portrait[2], "karaoke");
        assert_eq!(
            portrait
                .iter()
                .copied()
                .collect::<std::collections::HashSet<_>>()
                .len(),
            12
        );
        assert_eq!(
            portrait
                .iter()
                .copied()
                .collect::<std::collections::HashSet<_>>(),
            all.iter()
                .copied()
                .collect::<std::collections::HashSet<_>>()
        );
        let landscape_en = recommended_preset_order(Some((1920, 1080)), "en-US");
        assert_eq!(landscape_en[0], "cinema");
        assert_eq!(landscape_en[1], "streaming");
        assert!(
            landscape_en.iter().position(|id| *id == "vlog").unwrap()
                > landscape_en.iter().position(|id| *id == "news").unwrap()
        );
        let landscape_zh = recommended_preset_order(Some((1920, 1080)), "zh");
        assert_eq!(landscape_zh[0], "streaming");
        assert_eq!(landscape_zh[1], "cinema");
        assert_eq!(recommended_preset_order(None, "zh"), all);
        assert_eq!(
            recommended_preset_order(None, "zh").first(),
            Some(&"classic")
        );
        assert_eq!(
            recommended_preset_order(Some((1920, 1080)), "en-US").first(),
            Some(&"cinema")
        );
        // 排序只影响推荐顺序，预设样式本身不变。
        assert_eq!(preset_by_id("cinema"), Some(preset_cinema()));
    }

    #[test]
    fn safe_line_width_follows_video_aspect() {
        assert_eq!(safe_line_width(None), None);
        assert_eq!(
            safe_line_width(Some((1920, 1080))),
            Some(1920. * SAFE_FRACTION)
        );
        assert_eq!(safe_line_width(Some((16, 9))), Some(1920. * SAFE_FRACTION));
        assert_eq!(
            safe_line_width(Some((1080, 1920))),
            Some(PLAY_RES_Y as f32 * 1080.0 / 1920.0 * 0.84)
        );
        assert_eq!(safe_line_width(Some((0, 1920))), None);
        assert!(safe_line_width(Some((9, 16))).unwrap() <= PLAY_RES_X as f32);
    }

    #[test]
    fn fine_style_columns_and_defaults() {
        let style = AssStyle {
            underline: true,
            shadow_color: [1, 2, 3, 4],
            ..Default::default()
        };
        let ass = render_styled_ass(&[cue(0, 1000, "字")], &style);
        let line = ass
            .lines()
            .find(|l| l.starts_with("Style: Default,"))
            .unwrap();
        let fields: Vec<_> = line.split(',').collect();
        assert_eq!(fields[6], "&HFB030201");
        assert_eq!(fields[9], "-1");
        let bad = line.replace(fields[6], "bad-color");
        assert_eq!(
            parse_styled_style_line(&bad).unwrap().shadow_color,
            SHADOW_DARK
        );
        let old = parse_oneasr_style(r#"; OneAsrStyle: {"italic":true}"#).unwrap();
        assert!(!old.underline);
        assert_eq!(old.shadow_color, SHADOW_DARK);
        assert_eq!(matched_preset_id(&style), None);
        let classic = AssStyle {
            margin_h: f32::NAN,
            ..preset_classic()
        };
        assert_eq!(matched_preset_id(&classic), Some(PRESETS[0].id));
    }

    #[test]
    fn generated_style_line_parses_back_to_the_same_style() {
        let style = AssStyle {
            font_name: "Noto Sans CJK SC".into(),
            font_size: 80.0,
            bold: true,
            italic: true,
            underline: true,
            shadow_color: [1, 2, 3, 4],
            primary: [0xFF, 0xD9, 0x4D, 0xFF],
            outline_width: 4.5,
            shadow: 2.0,
            margin_h: 100.0,
            margin_v: 70.0,
            ..AssStyle::default()
        };
        let ass = render_styled_ass(&[cue(0, 1_000, "字")], &style);
        let line = ass
            .lines()
            .find(|l| l.starts_with("Style: Default,"))
            .expect("style line");
        let back = parse_styled_style_line(line).expect("parse back");
        assert_eq!(back.font_name, style.font_name);
        assert_eq!(back.font_size, 80.0);
        assert!(back.bold && back.italic);
        assert!(back.underline);
        assert_eq!(back.shadow_color, [1, 2, 3, 4]);
        assert_eq!(back.primary, style.primary);
        assert_eq!(back.outline_width, 4.5);
        assert_eq!(back.shadow, 2.0);
        assert_eq!(back.margin_h, 100.0);
        assert_eq!(back.margin_v, 70.0);
        assert_eq!(parse_styled_style_line("Dialogue: 0,x"), None);
        assert_eq!(parse_styled_style_line("Style: TooShort,Arial"), None);
    }

    #[test]
    fn box_origin_honours_alignment_and_margins() {
        let mut style = AssStyle::default();
        style.background.enabled = true;
        // 下中：水平居中、盒底贴 margin_v。
        let (x, y) = box_origin(PLAY_RES_X as f32, 400.0, 100.0, &style);
        assert_eq!(x, (PLAY_RES_X as f32 - 400.0) / 2.0);
        assert_eq!(y, PLAY_RES_Y as f32 - style.margin_v - 100.0);
        // 右上：右边贴 margin_h、上边贴 margin_v。
        style.alignment = AssAlignment::TopRight;
        let (x, y) = box_origin(PLAY_RES_X as f32, 400.0, 100.0, &style);
        assert_eq!(x, PLAY_RES_X as f32 - style.margin_h - 400.0);
        assert_eq!(y, style.margin_v);
        // 左中：左边贴 margin_h、垂直居中。
        style.alignment = AssAlignment::MiddleLeft;
        let (x, y) = box_origin(PLAY_RES_X as f32, 400.0, 100.0, &style);
        assert_eq!(x, style.margin_h);
        assert_eq!(y, (PLAY_RES_Y as f32 - 100.0) / 2.0);
        // 超宽盒子钳进画布，不许出界。
        let (x, _) = box_origin(PLAY_RES_X as f32, 5000.0, 100.0, &style);
        assert_eq!(x, 0.0);
    }
}

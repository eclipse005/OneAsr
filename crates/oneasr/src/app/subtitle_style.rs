//! 字幕页样式与视频的状态层：检查器控件实体、播放时钟、预览帧与压制任务。
//!
//! 独立于 `app/subtitle_edit.rs` 的文档打开/保存保护逻辑——本模块只读文档
//! 条目（快照给后台），不改条目一条。样式参数现已归文档所有（core
//! `FinishedDoc::set_style` 记入撤销栈），本模块的 `style` 只是它的界面
//! 镜像：用户修改经 `apply_style_change` 唯一落点写回文档，载入/撤销/重做
//! 后由 `sync_style_from_doc` 反向同步（无 Window，控件值懒刷新）。改样式
//! 后直接重绘 GPUI 字幕层。视频帧只按媒体和播放位置解码，过期静帧按编号丢弃。

use super::subtitle_player::{PollFrame, VideoFrameStream, decoded_frame_to_render_image};
use oneasr_core::subtitle::video_stream::{
    DEFAULT_PREVIEW_FPS, DecodedVideoFrame, FULLSCREEN_MAX_WIDTH, PREVIEW_MAX_WIDTH,
    clean_video_stream, extract_clean_frame, preferred_frame_transport,
};
use std::borrow::Cow;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::color_picker::{ColorPickerEvent, ColorPickerState};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::slider::{SliderEvent, SliderState};
use gpui_kit::*;
use oneasr_core::subtitle::burn::{
    BurnCaps, BurnEncoder, BurnError, BurnOutcome, BurnOutputMode, BurnPhase, BurnProgress,
};
use oneasr_core::subtitle::presets::{
    DEFAULT_STYLE_PRESET_ID, ResolvedStylePreset, UserStylePresetStore, resolve_style_preset,
    user_preset_ref,
};
use oneasr_core::subtitle::styled::{AssAlignment, AssStyle, MARGIN_MAX, Rgba8};

use crate::app::effects::AppCommand;
use crate::app::subtitle_timeline::{
    CueDragKind, CueDragSolveParams, CueDragState, MiddleDragState, WaveResizeDragState,
    snap_threshold_ms, solve_cue_drag,
};
use crate::app::{AppEffects, Msg, Notice, OneAsrApp};
use crate::i18n::{self, L, ShortcutPlatform, t};
use crate::keymap::{self, ShortcutHandler, ShortcutScope};
use oneasr_core::i18n::{UiLang, ui_lang};

/// 预览帧防抖：拖滑块时每次变化都重编号，停手 250ms 才真的抽一次帧。
const FRAME_DEBOUNCE: Duration = Duration::from_millis(250);
/// 播放中的短防抖：媒体信息更新时先让旧流继续播，停手 120ms 才换流，
/// 不再每次变化都立刻杀掉解码进程重起（定位走 `schedule_frame_now`，不吃这个延迟）。
const PLAYING_FRAME_DEBOUNCE: Duration = Duration::from_millis(120);
/// 播放时钟步进。
const PLAY_TICK: Duration = Duration::from_millis(24);

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum StyleSliderKind {
    FontSize,
    OutlineWidth,
    Shadow,
    MarginH,
    MarginV,
    PaddingX,
    PaddingY,
    Radius,
    Opacity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StyleColorKind {
    Primary,
    Outline,
    Shadow,
    Karaoke,
    Background,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StyleToggleKind {
    Karaoke,
    Background,
    Bold,
    Italic,
    Underline,
}

/// 样式控件写回的目标：文档检查器（写文档并记撤销）或设置页默认样式弹窗（只写独立草稿）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StyleEditTarget {
    Document,
    DefaultPreset,
}

/// 设置页「默认字幕样式 → 编辑」的独立草稿：不借字幕文档、不动文档样式或撤销栈，
/// 控件实体也是独立的一套，与字幕编辑器检查器的镜像与 `font_suggest` 完全分开。
pub(crate) struct DefaultStyleDraft {
    pub(crate) style: AssStyle,
    pub(crate) source_name: String,
    pub(crate) controls: StyleControls,
    pub(crate) scroll: ScrollHandle,
    pub(crate) error: Option<String>,
    return_focus: Option<FocusHandle>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DefaultPresetNameError {
    Empty,
    TooLong,
    Duplicate,
}

pub(crate) fn preset_name_taken(store: &UserStylePresetStore, name: &str) -> bool {
    let needle = name.trim();
    store
        .presets()
        .iter()
        .any(|p| p.name.trim().eq_ignore_ascii_case(needle))
}

pub(crate) fn validate_default_preset_name(
    raw: &str,
    store: &UserStylePresetStore,
) -> Result<String, DefaultPresetNameError> {
    use oneasr_core::subtitle::presets::MAX_PRESET_NAME_CHARS;
    let name = raw.trim();
    if name.is_empty() {
        return Err(DefaultPresetNameError::Empty);
    }
    if name.chars().count() > MAX_PRESET_NAME_CHARS {
        return Err(DefaultPresetNameError::TooLong);
    }
    if preset_name_taken(store, name) {
        return Err(DefaultPresetNameError::Duplicate);
    }
    Ok(name.to_owned())
}

/// 基于来源名生成一个不与既有自定义预设冲突的默认新名称。
pub(crate) fn suggest_default_preset_name(
    source_name: &str,
    store: &UserStylePresetStore,
    suffix: &str,
) -> String {
    use oneasr_core::subtitle::presets::{MAX_PRESET_NAME_CHARS, MAX_USER_PRESETS};
    let trimmed = source_name.trim();
    let base: String = if trimmed.is_empty() {
        "Preset".to_owned()
    } else {
        trimmed
            .chars()
            .take(24)
            .collect::<String>()
            .trim_end()
            .to_owned()
    };
    // 预设上限 MAX_USER_PRESETS，候选数比上限多 2 个必有空位，且长度恒小于 MAX_PRESET_NAME_CHARS。
    for n in 1..=(MAX_USER_PRESETS + 2) {
        let candidate = if n == 1 {
            format!("{base}{suffix}")
        } else {
            format!("{base}{suffix} {n}")
        };
        if candidate.chars().count() <= MAX_PRESET_NAME_CHARS
            && !preset_name_taken(store, &candidate)
        {
            return candidate;
        }
    }
    format!("{base}{suffix}")
}

/// 控件实体：检查器打开时才建（需要窗口造输入框），关了不销毁——值还在，
/// 再打开不用重建。订阅存在 `subs` 里，实体活着订阅就活着。
pub(crate) struct StyleControls {
    pub(crate) focus: FocusHandle,
    font_size: Entity<SliderState>,
    outline_width: Entity<SliderState>,
    shadow: Entity<SliderState>,
    margin_h: Entity<SliderState>,
    margin_v: Entity<SliderState>,
    padding_x: Entity<SliderState>,
    padding_y: Entity<SliderState>,
    radius: Entity<SliderState>,
    opacity: Entity<SliderState>,
    primary_picker: Entity<ColorPickerState>,
    karaoke_picker: Entity<ColorPickerState>,
    outline_picker: Entity<ColorPickerState>,
    shadow_picker: Entity<ColorPickerState>,
    background_picker: Entity<ColorPickerState>,
    font_input: Entity<InputState>,
    preset_name_input: Entity<InputState>,
    preset_rename_input: Entity<InputState>,
    // 订阅对象必须活着：先声明「只持有、不读取」防误删（clippy dead_code 豁免）。
    _subs: Vec<Subscription>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum CapsState {
    Unknown,
    Checking,
    Ready(BurnCaps),
}

pub(crate) struct LinkedVideo {
    pub(crate) path: PathBuf,
    pub(crate) duration_sec: Option<f64>,
    pub(crate) dimensions: Option<(u32, u32)>,
    pub(crate) fps: Option<f64>,
}

pub(crate) struct BurnRun {
    pub(crate) job_id: u64,
    pub(crate) output: PathBuf,
    pub(crate) cancel: Arc<AtomicBool>,
    pub(crate) progress: Option<f32>,
    pub(crate) phase: BurnPhase,
    pub(crate) encoder: Option<BurnEncoder>,
    pub(crate) samples: Vec<(Instant, f32)>,
    eta_throttle: crate::ui::motion::rolling::RemainingThrottle,
}

impl BurnRun {
    pub(crate) fn new(job_id: u64, output: PathBuf, cancel: Arc<AtomicBool>) -> Self {
        Self {
            job_id,
            output,
            cancel,
            progress: None,
            phase: BurnPhase::Encoding,
            encoder: None,
            samples: Vec::new(),
            eta_throttle: crate::ui::motion::rolling::RemainingThrottle::default(),
        }
    }

    /// 压制 ETA 的节流视图：检查器进度区与全局底栏共用同一来源状态。
    pub(crate) fn eta_view(
        &self,
        lang: oneasr_core::i18n::UiLang,
    ) -> crate::ui::motion::rolling::RemainingDecision {
        let job = format!("burn-{}", self.job_id);
        self.eta_throttle.update(
            &job,
            crate::i18n::burn_stage_key(self.phase),
            self.eta(),
            lang,
            Instant::now(),
        )
    }

    pub(crate) fn apply_progress(&mut self, progress: BurnProgress, now: Instant) {
        match progress.phase {
            BurnPhase::RetryingCpu => {
                self.phase = BurnPhase::RetryingCpu;
                self.encoder = Some(progress.encoder);
                self.progress = None;
                self.samples.clear();
            }
            BurnPhase::Saving => {
                self.phase = BurnPhase::Saving;
                self.encoder = Some(progress.encoder);
                self.progress = progress
                    .fraction
                    .or(self.progress)
                    .map(|p| p.clamp(0.0, 0.99));
                self.samples.clear();
            }
            BurnPhase::Encoding => {
                let restarted = matches!(self.phase, BurnPhase::RetryingCpu)
                    || self.encoder.is_some_and(|prev| prev != progress.encoder)
                    || matches!(
                        (self.progress, progress.fraction),
                        (Some(prev), Some(next)) if next + 1e-4 < prev
                    );
                if restarted {
                    self.samples.clear();
                }
                self.phase = BurnPhase::Encoding;
                self.encoder = Some(progress.encoder);
                self.progress = progress.fraction.map(|f| f.clamp(0.0, 0.99));
                if let Some(within) = self.progress
                    && !self
                        .samples
                        .last()
                        .is_some_and(|&(at, prev)| at == now && (prev - within).abs() < 1e-6)
                {
                    self.samples.push((now, within));
                    const MAX_SAMPLES: usize = 16;
                    if self.samples.len() > MAX_SAMPLES {
                        self.samples.remove(0);
                    }
                }
            }
        }
    }

    pub(crate) fn eta(&self) -> Option<Duration> {
        if self.phase != BurnPhase::Encoding {
            return None;
        }
        let within = self.progress?;
        if within < 0.05 || self.samples.len() < 2 {
            return None;
        }
        let (first_at, first_within) = self.samples.first()?;
        let (last_at, last_within) = self.samples.last()?;
        let elapsed = last_at.saturating_duration_since(*first_at);
        let delta = (last_within - first_within) as f64;
        if elapsed.as_secs_f64() < 0.25 || delta <= 0.0 {
            return None;
        }
        let rate = delta / elapsed.as_secs_f64();
        Some(Duration::from_secs_f64(
            ((1.0 - within as f64) / rate).max(0.0),
        ))
    }
}

pub(crate) struct FontSuggestState {
    pub(crate) open: bool,
    pub(crate) show_all: bool,
    pub(crate) selected: Option<usize>,
    pub(crate) scroll: ScrollHandle,
    pub(crate) row_bounds: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    pub(crate) input_bounds: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    syncing: bool,
}

impl Default for FontSuggestState {
    fn default() -> Self {
        Self {
            open: false,
            show_all: false,
            selected: None,
            scroll: ScrollHandle::new(),
            row_bounds: Default::default(),
            input_bounds: Default::default(),
            syncing: false,
        }
    }
}

impl FontSuggestState {
    pub(crate) fn close(&mut self) {
        self.open = false;
        self.show_all = false;
        self.selected = None;
    }
}

pub(crate) struct FontGroupEntry {
    pub(crate) label: String,
    pub(crate) family: String,
    pub(crate) preview: Option<(String, &'static str)>,
    pub(crate) builtin: Option<(&'static str, &'static str, bool)>,
    pub(crate) checked: bool,
}

#[derive(Debug, Clone)]
pub(crate) enum FontDownloadPhase {
    Downloading {
        downloaded: u64,
        total: u64,
        cancel: Arc<AtomicBool>,
    },
    Completing {
        started_at: Instant,
        start_ratio: f32,
    },
    Failed {
        message: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum PreviewBackdrop {
    Bright,
    Dark,
    #[default]
    Outdoor,
}

impl PreviewBackdrop {
    pub(crate) const ALL: [Self; 3] = [Self::Bright, Self::Dark, Self::Outdoor];

    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Bright => "bright",
            Self::Dark => "dark",
            Self::Outdoor => "outdoor",
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct FontDownloadEntry {
    pub(crate) phase: FontDownloadPhase,
    pub(crate) last_ratio: f32,
}

/// 供根层下拉菜单的 `trailing` 闭包无重入读取内置字体实时状态与当前选中字体。
#[derive(Clone, Default)]
pub(crate) struct FontBadgeSnapshot {
    pub(crate) badges: std::collections::HashMap<
        &'static str,
        (
            crate::ui::motion::font_status::FontBadgeVisual,
            String,
            Option<String>,
        ),
    >,
    pub(crate) active_doc_font: String,
    pub(crate) active_default_font: String,
}

#[derive(Clone, Default)]
pub(crate) struct FontBadgeGlobal(pub(crate) FontBadgeSnapshot);
impl Global for FontBadgeGlobal {}

pub(crate) struct FontGroup {
    pub(crate) title: &'static str,
    pub(crate) items: Vec<FontGroupEntry>,
}

pub(crate) fn font_is_current(current: &str, ass_family: &str, candidates: &[String]) -> bool {
    !current.is_empty()
        && (current.eq_ignore_ascii_case(ass_family)
            || candidates
                .iter()
                .any(|name| name.eq_ignore_ascii_case(current)))
}

/// 字体搜索评分：0 精确 / 1 前缀 / 2 词界命中 / 3 子串命中。
pub(crate) fn font_match_score(needle: &str, parts: &[String]) -> Option<u8> {
    if needle.is_empty() {
        return Some(0);
    }
    let mut best: Option<u8> = None;
    for part in parts {
        let lower = part.to_ascii_lowercase();
        let score = if lower == needle {
            0
        } else if lower.starts_with(needle) {
            1
        } else if let Some(pos) = lower.find(needle) {
            let at_boundary = lower[..pos]
                .chars()
                .next_back()
                .is_some_and(|ch| matches!(ch, ' ' | '-' | '_' | '·' | '/'));
            if at_boundary { 2 } else { 3 }
        } else {
            continue;
        };
        best = Some(best.map_or(score, |prev| prev.min(score)));
        if best == Some(0) {
            break;
        }
    }
    best
}

fn font_child_index_for_flat(groups: &[FontGroup; 3], target_flat: usize) -> Option<usize> {
    // 子项 0 是高亮胶囊裁切层，组标题/分隔线/选项从 1 开始依次编号。
    let mut child_ix = 1usize;
    let mut flat_ix = 0usize;
    let mut any = false;
    for group in groups {
        if group.items.is_empty() {
            continue;
        }
        if any {
            child_ix += 1; // 分隔线
        }
        any = true;
        child_ix += 1; // 组标题
        for _ in &group.items {
            if flat_ix == target_flat {
                return Some(child_ix);
            }
            flat_ix += 1;
            child_ix += 1;
        }
    }
    None
}

fn font_flat_entries(groups: &[FontGroup; 3]) -> Vec<&FontGroupEntry> {
    groups.iter().flat_map(|g| g.items.iter()).collect()
}

impl SubtitleStyleState {
    pub(crate) fn dimensions(&self) -> Option<(u32, u32)> {
        self.video.as_ref()?.dimensions
    }
    pub(crate) fn close_scenes(&mut self) {
        self.gallery = false;
        self.renaming_preset_id = None;
        self.hover_scene = None;
        self.font_suggest.close();
    }
}
/// 拖动进度条的发起源：防止预览全片进度条与底部局部波形时间轴在共享窗口级
/// 鼠标捕获时互相抢映射。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ScrubSource {
    Preview,
    Timeline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ScrubSession {
    pub(crate) source: ScrubSource,
    pub(crate) resume: bool,
}

/// 逻辑播放头可以停在 `duration` 终点，但 FFmpeg `-ss <duration>` 往往没有
/// 可解码帧；静帧抽取位置需钳到末帧附近，避免终点报 `frame_error` 并卡在旧画面。
pub(crate) fn frame_extract_ms(
    position_ms: u64,
    duration_sec: Option<f64>,
    fps: Option<f64>,
) -> u64 {
    let Some(dur_sec) = duration_sec.filter(|d| d.is_finite() && *d > 0.) else {
        return position_ms;
    };
    let dur_ms = (dur_sec * 1_000.0).round() as u64;
    let step = frame_step_ms(fps).max(1);
    position_ms.min(dur_ms.saturating_sub(step))
}

pub(crate) fn format_scrub_tip(ms: u64, show_millis: bool) -> String {
    let total_secs = ms / 1000;
    let hours = total_secs / 3600;
    let mins = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    let millis = ms % 1000;
    if hours > 0 {
        if show_millis {
            format!("{hours}:{mins:02}:{secs:02}.{millis:03}")
        } else {
            format!("{hours}:{mins:02}:{secs:02}")
        }
    } else if show_millis {
        format!("{mins}:{secs:02}.{millis:03}")
    } else {
        format!("{mins}:{secs:02}")
    }
}

/// 将字幕区间按固定桶数聚合成归一化 `[start, end]` 连续段，避免长视频上千条字幕
/// 逐条画 tick 糊成一片，同时清晰显现大段无字幕空隙。
pub(crate) fn cue_coverage_runs(
    cues: impl IntoIterator<Item = (u64, u64)>,
    duration_ms: u64,
    max_buckets: usize,
) -> Vec<(f32, f32)> {
    if duration_ms == 0 || max_buckets == 0 {
        return Vec::new();
    }
    let mut occupied = vec![false; max_buckets];
    let dur = duration_ms as f64;
    let n = max_buckets as f64;
    for (s, e) in cues {
        if e <= s || s >= duration_ms {
            continue;
        }
        let s_clamped = s.min(duration_ms) as f64;
        let e_clamped = e.min(duration_ms) as f64;
        let b0 = ((s_clamped / dur) * n).floor() as usize;
        let b1 = ((e_clamped / dur) * n).ceil() as usize;
        let lo = b0.min(max_buckets - 1);
        let hi = b1.max(lo + 1).min(max_buckets);
        for slot in &mut occupied[lo..hi] {
            *slot = true;
        }
    }
    let mut runs = Vec::new();
    let mut i = 0;
    while i < max_buckets {
        if !occupied[i] {
            i += 1;
            continue;
        }
        let start = i;
        while i < max_buckets && occupied[i] {
            i += 1;
        }
        runs.push((start as f32 / n as f32, i as f32 / n as f32));
    }
    runs
}

pub(crate) struct SubtitleStyleState {
    pub(crate) prefs: oneasr_core::subtitle::ui_prefs::PresetUiPrefs,
    pub(crate) gallery: bool,
    pub(crate) hover_scene: Option<&'static str>,
    pub(crate) user_presets: UserStylePresetStore,
    pub(crate) renaming_preset_id: Option<String>,
    /// 全局样式的界面镜像：检查器控件与样例都读它；
    /// 预览/导出以文档为准（见 `effective_style`）。无文档时即当前样式本身。
    pub(crate) style: AssStyle,
    /// 镜像已由 `sync_style_from_doc` 更新、但控件实体还没刷过（该同步没有
    /// Window）：下一次带 Window 的入口（开检查器）flush 后清掉。滑块拖动中
    /// 不 flush，避免回填值跟手打架。
    pub(crate) style_controls_stale: bool,
    pub(crate) inspector_open: bool,
    pub(crate) scroll: ScrollHandle,
    pub(crate) controls: Option<StyleControls>,
    pub(crate) font_suggest: FontSuggestState,
    /// 系统字体表（打开检查器时枚举；枚举失败就只剩手输）。
    pub(crate) system_fonts: Vec<String>,
    /// `fonts/` 里扫到的内置字体和用户丢进来的 `.ttf` / `.otf`。
    /// ASS 写 `ass_family`（Name ID 1）；预览再换成 GPUI 登记的名字。
    pub(crate) loaded_fonts: Vec<oneasr_core::subtitle::fonts::DiscoveredFont>,
    /// libass `fontsdir` 与「打开字体目录」共用这一处。
    pub(crate) fonts_dir: PathBuf,
    /// 字幕样例预览的底图场景（亮场 / 暗场 / 混光）。
    pub(crate) preview_backdrop: PreviewBackdrop,
    /// 内置字体按需下载状态（键为 `BuiltinFontSpec.id`）。
    pub(crate) font_downloads: std::collections::HashMap<&'static str, FontDownloadEntry>,
    /// 下载完成后待在带 Window 上下文里热注册并回填的内置字体 id。
    pub(crate) pending_font_reload: bool,
    /// 用户点击未下载字体触发下载时记录，待完成自动应用；手动改选其他字体会清除对应目标。
    pub(crate) pending_font_apply: Vec<(StyleEditTarget, &'static str)>,
    pub(crate) video: Option<LinkedVideo>,
    pub(crate) ffmpeg_path: Option<PathBuf>,
    pub(crate) caps: CapsState,
    pub(crate) audio: super::subtitle_audio::SubtitleAudio,
    /// 可独立播放头平移/缩放的视口：手动平移后播放不再抢回镜头。
    pub(crate) timeline: super::subtitle_timeline::TimelineViewport,
    #[cfg(test)]
    /// 局部样式编辑模式：开时样式控件改的是选中条目的局部覆盖，不动全局样式。
    pub(crate) local_style_scope: bool,
    /// 选区播放（由「播放所选」启动）的边界；普通播放为 None，两者互不影响。
    pub(crate) selection_playback: Option<(u64, u64)>,
    /// 整组拖动时被拖的条目下标（连续选区）；空表示单条拖动。
    pub(crate) drag_group: Vec<usize>,
    pub(crate) scrub: Option<ScrubSession>,
    stream: Option<VideoFrameStream>,
    pub(crate) fullscreen_preview: bool,
    /// 仅当影院模式主动切入原生全屏时，退出才负责还原。
    fullscreen_entered_native: bool,
    pub(crate) fullscreen_chrome_visible: bool,
    pub(crate) fullscreen_hud_pinned: bool,
    fullscreen_hud_hovered: bool,
    fullscreen_hud_gen: u64,
    pub(crate) preview_scrub_bounds: std::rc::Rc<std::cell::Cell<(f32, f32)>>,
    pub(crate) preview_scrub_hover_x: std::rc::Rc<std::cell::Cell<Option<f32>>>,
    pub(crate) speed_popover_open: bool,
    pub(crate) speed_trigger_bounds: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    pub(crate) preview_max_width: u32,
    pub(crate) preview_stage_size: std::rc::Rc<std::cell::Cell<(f32, f32)>>,
    media_gen: u64,
    pub(crate) position_ms: u64,
    /// 仅选行定位时临时抑制逐字高亮；任何真实播放推进或手动定位都清除。
    /// 与 `playing` 无关，暂停状态下仍能区分操作来源。
    pub(crate) suppress_karaoke: bool,
    pub(crate) playing: bool,
    play_gen: u64,
    frame_gen: u64,
    pub(crate) frame_image: Option<Arc<RenderImage>>,
    pub(crate) frame_loading: bool,
    pub(crate) frame_error: bool,
    pub(crate) burn: Option<BurnRun>,
    pub(crate) next_burn_job_id: u64,
}

impl SubtitleStyleState {
    #[cfg(test)]
    pub(crate) fn preview_frame_gen(&self) -> u64 {
        self.frame_gen
    }
    pub(crate) fn is_preview_scrubbing(&self) -> bool {
        self.scrub.is_some_and(|s| s.source == ScrubSource::Preview)
    }
    pub(crate) fn is_timeline_scrubbing(&self) -> bool {
        self.scrub
            .is_some_and(|s| s.source == ScrubSource::Timeline)
    }
    pub(crate) fn audio_only(&self) -> bool {
        self.video
            .as_ref()
            .and_then(|v| v.path.extension())
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                oneasr_core::media::AUDIO_EXTS
                    .iter()
                    .any(|candidate| candidate.eq_ignore_ascii_case(ext))
            })
    }
}

impl Default for SubtitleStyleState {
    fn default() -> Self {
        Self {
            style: AssStyle::default(),
            style_controls_stale: false,
            prefs: Default::default(),
            gallery: false,
            hover_scene: None,
            user_presets: Default::default(),
            renaming_preset_id: None,
            inspector_open: false,
            scroll: ScrollHandle::new(),
            controls: None,
            font_suggest: Default::default(),
            system_fonts: Vec::new(),
            loaded_fonts: Vec::new(),
            fonts_dir: PathBuf::new(),
            preview_backdrop: PreviewBackdrop::default(),
            font_downloads: std::collections::HashMap::new(),
            pending_font_reload: false,
            pending_font_apply: Vec::new(),
            video: None,
            ffmpeg_path: None,
            caps: CapsState::Unknown,
            audio: Default::default(),
            timeline: Default::default(),
            #[cfg(test)]
            local_style_scope: false,
            selection_playback: None,
            drag_group: Vec::new(),
            scrub: None,
            stream: None,
            fullscreen_preview: false,
            fullscreen_entered_native: false,
            fullscreen_chrome_visible: true,
            fullscreen_hud_pinned: false,
            fullscreen_hud_hovered: false,
            fullscreen_hud_gen: 0,
            preview_scrub_bounds: Default::default(),
            preview_scrub_hover_x: Default::default(),
            speed_popover_open: false,
            speed_trigger_bounds: Default::default(),
            preview_max_width: PREVIEW_MAX_WIDTH,
            preview_stage_size: std::rc::Rc::new(std::cell::Cell::new((600., 340.))),
            media_gen: 0,
            position_ms: 0,
            suppress_karaoke: false,
            playing: false,
            play_gen: 0,
            frame_gen: 0,
            frame_image: None,
            frame_loading: false,
            frame_error: false,
            burn: None,
            next_burn_job_id: 0,
        }
    }
}

/// alpha 字节 ↔ 不透明度百分比（滑块用）。
pub(crate) fn opacity_pct(alpha: u8) -> f32 {
    f32::from(alpha) * 100.0 / 255.0
}

pub(crate) fn alpha_of_pct(pct: f32) -> u8 {
    (pct.clamp(0.0, 100.0) * 255.0 / 100.0).round() as u8
}

/// Rgba8 → Hsla（取色器用）。gpui 有现成互转，走那边不手算 HSL。
pub(crate) fn hsla_of(rgba: Rgba8) -> Hsla {
    Hsla::from(gpui_kit::Rgba {
        r: f32::from(rgba[0]) / 255.0,
        g: f32::from(rgba[1]) / 255.0,
        b: f32::from(rgba[2]) / 255.0,
        a: f32::from(rgba[3]) / 255.0,
    })
}

pub(crate) fn rgba_of(hsla: Hsla) -> Rgba8 {
    let rgba: gpui_kit::Rgba = hsla.into();
    [
        (rgba.r.clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgba.g.clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgba.b.clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgba.a.clamp(0.0, 1.0) * 255.0).round() as u8,
    ]
}

/// 播放位置钳制：负数回 0、上界按时长（未知时长时不钳上界）。
pub(crate) fn clamp_position(ms: i64, duration: Option<f64>) -> u64 {
    let ms = ms.max(0);
    (match duration {
        Some(d) if d.is_finite() && d > 0.0 => ms.min((d * 1000.0) as i64),
        _ => ms,
    }) as u64
}

/// 找包含 `ms` 的条目；没有则退回开始时间不晚于 `ms` 的最后一条，
/// 再没有就是第一条（检查器样例、安全兜底用）。
pub(crate) fn cue_ix_at(cues: &[oneasr_core::Cue], ms: u64) -> Option<usize> {
    if cues.is_empty() {
        return None;
    }
    if let Some(ix) = cues
        .iter()
        .position(|cue| cue.start_ms <= ms && ms < cue.end_ms)
    {
        return Some(ix);
    }
    let mut best: Option<usize> = None;
    for (ix, cue) in cues.iter().enumerate() {
        if cue.start_ms <= ms {
            best = Some(ix);
        }
    }
    best.or(Some(0))
}

/// 上一条/下一条的跳转点：从当前条目（按位置找）的邻居开始时间跳。
pub(crate) fn neighbor_cue_start(cues: &[oneasr_core::Cue], ms: u64, forward: bool) -> Option<u64> {
    let at = cue_ix_at(cues, ms)?;
    if forward {
        cues.get(at + 1).map(|cue| cue.start_ms)
    } else if ms > cues[at].start_ms + 1_000 {
        // 已在条中间偏后时，先回本条开头——像播放器再点上一首回开头那样。
        Some(cues[at].start_ms)
    } else {
        at.checked_sub(1).map(|ix| cues[ix].start_ms)
    }
}

/// 毫米值格式化成 m:ss（进度标签用；语言中立，只有数字与冒号）。
pub(crate) fn format_clock(ms: u64) -> String {
    let secs = ms / 1_000;
    format!("{}:{:02}", secs / 60, secs % 60)
}

/// 播控时钟：当前时间与总时长保持同一精度（带毫秒时两侧都带，紧凑时都不带）。
pub(crate) fn format_transport_clock(
    position_ms: u64,
    duration_ms: u64,
    show_millis: bool,
) -> String {
    if show_millis {
        format!(
            "{}.{:03} / {}.{:03}",
            format_clock(position_ms),
            position_ms % 1_000,
            format_clock(duration_ms),
            duration_ms % 1_000
        )
    } else {
        format!(
            "{} / {}",
            format_clock(position_ms),
            format_clock(duration_ms)
        )
    }
}

fn make_slider(
    cx: &mut Context<OneAsrApp>,
    window: &mut Window,
    min: f32,
    max: f32,
    step: f32,
    value: f32,
) -> Entity<SliderState> {
    cx.new(|_cx| {
        let mut state = SliderState::new()
            .min(min)
            .max(max)
            .step(step)
            .default_value(value);
        state.set_value(value, window, _cx);
        state
    })
}

pub(crate) fn fullscreen_scrub_ms(pointer_x: f32, left: f32, width: f32, duration_ms: u64) -> u64 {
    if width <= 0. || duration_ms == 0 || ![pointer_x, left, width].into_iter().all(f32::is_finite)
    {
        return 0;
    }
    let ratio = ((pointer_x as f64 - left as f64) / width as f64).clamp(0., 1.);
    if ratio == 1. {
        return duration_ms;
    }
    ((ratio * duration_ms as f64).round() as u64).min(duration_ms)
}

pub(crate) fn frame_step_ms(fps: Option<f64>) -> u64 {
    match fps {
        Some(f) if f.is_finite() && (1.0..=240.0).contains(&f) => {
            (1000.0 / f).round().max(1.0) as u64
        }
        _ => 33,
    }
}

/// 测试里不要把仓库里的真字体拷进每个用例的数据根（那是几十 MB）。
/// 正式运行才从安装目录把还没有的内置字体补进数据目录。
pub(crate) fn font_app_root() -> Option<PathBuf> {
    if cfg!(test) {
        None
    } else {
        oneasr_core::media::resolve_app_root()
    }
}

type FontCacheEntry = (
    u64,
    Option<std::time::SystemTime>,
    oneasr_core::subtitle::fonts::DiscoveredFont,
);

#[derive(Default)]
struct FontLoadCache {
    registered: HashSet<PathBuf>,
    metadata: std::collections::HashMap<PathBuf, FontCacheEntry>,
}

fn font_load_cache() -> &'static Mutex<FontLoadCache> {
    static LOADED: OnceLock<Mutex<FontLoadCache>> = OnceLock::new();
    LOADED.get_or_init(|| Mutex::new(FontLoadCache::default()))
}

/// 扫 `fonts/`，并把还没登记过的文件交给 GPUI。同一路径进程内只 `add_fonts` 一次；
/// 已登记且 `(size, mtime)` 未变的字体直接复用缓存元数据，不再重复读取整文件字节。
/// 读失败或登记失败不记入集合，下次刷新还能再试。
pub(crate) fn load_subtitle_fonts_into_text_system(
    app_root: Option<&Path>,
    data_root: &Path,
    text_system: &gpui_kit::TextSystem,
) -> (PathBuf, Vec<oneasr_core::subtitle::fonts::DiscoveredFont>) {
    let fonts_dir = oneasr_core::paths::resolve_fonts_dir(app_root, data_root);
    let discovered = oneasr_core::subtitle::fonts::scan_fonts_with_cache(
        &fonts_dir,
        |path, len, mtime| {
            let key = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
            let mut cache = font_load_cache()
                .lock()
                .unwrap_or_else(|err| err.into_inner());
            if let Some((cached_len, cached_mtime, font)) = cache.metadata.get(&key) {
                if *cached_len == len && *cached_mtime == mtime && cache.registered.contains(&key) {
                    return Some(font.clone());
                }
                // 文件签名已变：一并失效已注册标记，避免暂态读失败后缓存回退名。
                if *cached_len != len || *cached_mtime != mtime {
                    cache.registered.remove(&key);
                    cache.metadata.remove(&key);
                }
            }
            None
        },
        |path, len, mtime, font| {
            let key = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
            let mut cache = font_load_cache()
                .lock()
                .unwrap_or_else(|err| err.into_inner());
            if cache.registered.contains(&key) {
                cache.metadata.insert(key, (len, mtime, font.clone()));
            }
        },
        |path, bytes| {
            let key = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
            let mut cache = font_load_cache()
                .lock()
                .unwrap_or_else(|err| err.into_inner());
            if !cache.registered.contains(&key)
                && text_system.add_fonts(vec![Cow::Owned(bytes)]).is_ok()
            {
                cache.registered.insert(key);
            }
        },
    );
    (fonts_dir, discovered)
}

fn window_text_system(window: &Window) -> &gpui_kit::TextSystem {
    use std::ops::Deref;
    // WindowTextSystem 解引用到 Arc<TextSystem>，再解引用到 TextSystem。
    window.text_system().as_ref().deref().deref()
}

/// 全屏底部悬浮控制栏的热区（仅保留底部 22+42+12，顶栏已合并到底部、顶边不再误唤出）。
const FULLSCREEN_BOTTOM_HOTZONE_PX: f32 = 76.;
/// 全屏悬浮控制栏自动隐藏延时（毫秒）：进全屏/按键/播放中悬停热区时使用；
/// 鼠标离开热区则立即启动退场渐隐，不干等秒数。
const HUD_HIDE_PLAYING_MS: u64 = 1_200;
const HUD_HIDE_HOVER_PLAYING_MS: u64 = 2_500;
const HUD_HIDE_PAUSED_MS: u64 = 2_200;

pub(crate) fn in_fullscreen_hud_hotzone(pointer_y: f32, viewport_h: f32) -> bool {
    if !pointer_y.is_finite() || !viewport_h.is_finite() || viewport_h <= 0. {
        return false;
    }
    pointer_y >= (viewport_h - FULLSCREEN_BOTTOM_HOTZONE_PX).max(0.)
}

pub(crate) fn fullscreen_hud_hide_delay(playing: bool) -> Duration {
    Duration::from_millis(if playing {
        HUD_HIDE_PLAYING_MS
    } else {
        HUD_HIDE_PAUSED_MS
    })
}

impl OneAsrApp {
    pub(crate) fn preview_fullscreen(&self) -> bool {
        self.subtitle_style.fullscreen_preview
    }

    fn hud_can_hide(&self) -> bool {
        let s = &self.subtitle_style;
        !s.fullscreen_hud_pinned
            && !s.inspector_open
            && s.scrub.is_none()
            && !s.speed_popover_open
            && (s.playing || !s.fullscreen_hud_hovered)
    }

    pub(crate) fn toggle_fullscreen_hud_pin(&mut self, cx: &mut Context<Self>) {
        let pinned = !self.subtitle_style.fullscreen_hud_pinned;
        self.subtitle_style.fullscreen_hud_pinned = pinned;
        if pinned {
            self.subtitle_style.fullscreen_chrome_visible = true;
            self.subtitle_style.fullscreen_hud_gen =
                self.subtitle_style.fullscreen_hud_gen.wrapping_add(1);
        } else {
            self.arm_fullscreen_hud_hide(cx);
        }
        cx.notify();
    }

    pub(crate) fn fullscreen_hud_visible(&self) -> bool {
        !self.hud_can_hide() || self.subtitle_style.fullscreen_chrome_visible
    }

    fn arm_fullscreen_hud_hide_after(&mut self, delay: Duration, cx: &mut Context<Self>) {
        let s = &mut self.subtitle_style;
        s.fullscreen_hud_gen = s.fullscreen_hud_gen.wrapping_add(1);
        let generation = s.fullscreen_hud_gen;
        if self.preview_fullscreen()
            && self.hud_can_hide()
            && self.subtitle_style.fullscreen_chrome_visible
        {
            cx.spawn(async move |app, cx| {
                cx.background_executor().timer(delay).await;
                let _ = app.update(cx, |this, cx| {
                    if this.subtitle_style.fullscreen_hud_gen == generation
                        && this.preview_fullscreen()
                        && this.hud_can_hide()
                    {
                        this.subtitle_style.fullscreen_chrome_visible = false;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }

    fn arm_fullscreen_hud_hide(&mut self, cx: &mut Context<Self>) {
        let delay = fullscreen_hud_hide_delay(self.subtitle_style.playing);
        self.arm_fullscreen_hud_hide_after(delay, cx);
    }

    pub(crate) fn bump_fullscreen_hud(&mut self, cx: &mut Context<Self>) {
        if !self.subtitle_style.fullscreen_chrome_visible {
            self.subtitle_style.fullscreen_chrome_visible = true;
            cx.notify();
        }
        self.arm_fullscreen_hud_hide(cx);
    }

    /// 鼠标进入贴合顶/底栏本身的窄热区才唤出控制栏；离开热区（或在非热区移动时）
    /// 立即启动退场渐隐，不干等秒数。播放中即使停在热区里也按 2.5s 无操作淡出。
    pub(crate) fn on_fullscreen_pointer_move(
        &mut self,
        pointer_y: f32,
        viewport_h: f32,
        cx: &mut Context<Self>,
    ) {
        if in_fullscreen_hud_hotzone(pointer_y, viewport_h) {
            let s = &mut self.subtitle_style;
            let playing = s.playing;
            let changed = !s.fullscreen_hud_hovered || !s.fullscreen_chrome_visible;
            s.fullscreen_hud_hovered = true;
            s.fullscreen_chrome_visible = true;
            if playing {
                self.arm_fullscreen_hud_hide_after(
                    Duration::from_millis(HUD_HIDE_HOVER_PLAYING_MS),
                    cx,
                );
            } else {
                s.fullscreen_hud_gen = s.fullscreen_hud_gen.wrapping_add(1);
            }
            if changed {
                cx.notify();
            }
        } else if self.subtitle_style.fullscreen_hud_hovered
            || (self.subtitle_style.fullscreen_chrome_visible && self.hud_can_hide())
        {
            let can_hide = {
                let s = &mut self.subtitle_style;
                s.fullscreen_hud_hovered = false;
                s.fullscreen_hud_gen = s.fullscreen_hud_gen.wrapping_add(1);
                s.fullscreen_chrome_visible
            } && self.hud_can_hide();
            if can_hide {
                self.subtitle_style.fullscreen_chrome_visible = false;
                cx.notify();
            }
        }
    }

    fn refresh_preview_width(&mut self, cx: &mut Context<Self>) {
        if self.subtitle_style.video.is_some() && !self.subtitle_style.audio_only() {
            self.schedule_frame_now(cx);
        }
    }

    pub(crate) fn enter_preview_fullscreen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.screen != crate::ui::Screen::SubtitleEdit || self.preview_fullscreen() {
            return;
        }
        if self.subtitle_edit.is_some() {
            self.commit_subtitle_edit(cx);
            if self.subtitle_edit.is_some() {
                return;
            }
        }
        if self.subtitle.is_none() && self.subtitle_style.video.is_none() {
            return;
        }
        // 切换全屏前先收尾当前 scrub，防止 Timeline 会话被遗留或 Preview 坐标系突变。
        if self.subtitle_style.scrub.is_some() {
            self.finish_scrub(window, cx);
        }
        self.sync_native_fullscreen_exit(window);
        let s = &mut self.subtitle_style;
        s.fullscreen_preview = true;
        s.fullscreen_chrome_visible = true;
        s.fullscreen_hud_hovered = false;
        s.fullscreen_entered_native = !window.is_fullscreen();
        if s.fullscreen_entered_native {
            window.toggle_fullscreen();
        }
        s.preview_max_width = FULLSCREEN_MAX_WIDTH;
        self.refresh_preview_width(cx);
        self.subtitle_focus.focus(window, cx);
        self.bump_fullscreen_hud(cx);
        cx.notify();
    }

    // 无窗口的切页路径先清理播放状态，下一次渲染再归还原生窗口。
    pub(crate) fn leave_preview_page(&mut self) {
        self.subtitle_style.speed_popover_open = false;
        if self.preview_fullscreen() {
            self.reset_fullscreen();
            self.stop_preview();
        }
    }

    fn reset_fullscreen(&mut self) {
        let s = &mut self.subtitle_style;
        s.fullscreen_preview = false;
        s.speed_popover_open = false;
        s.fullscreen_chrome_visible = true;
        s.fullscreen_hud_hovered = false;
        s.fullscreen_hud_gen = s.fullscreen_hud_gen.wrapping_add(1);
        s.preview_max_width = PREVIEW_MAX_WIDTH;
    }

    pub(crate) fn sync_native_fullscreen_exit(&mut self, window: &mut Window) {
        if !self.preview_fullscreen()
            && std::mem::take(&mut self.subtitle_style.fullscreen_entered_native)
            && window.is_fullscreen()
        {
            window.toggle_fullscreen();
        }
    }

    pub(crate) fn exit_preview_fullscreen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.subtitle_style.speed_popover_open = false;
        if !self.preview_fullscreen() {
            return;
        }
        self.reset_fullscreen();
        self.sync_native_fullscreen_exit(window);
        if self.subtitle_style.scrub.is_some() {
            // 松手定位本身就会按恢复后的宽度换帧。
            self.finish_scrub(window, cx);
        } else {
            self.refresh_preview_width(cx);
        }
        self.subtitle_focus.focus(window, cx);
        cx.notify();
    }

    pub(crate) fn toggle_preview_fullscreen(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.subtitle_style.speed_popover_open = false;
        if self.preview_fullscreen() {
            self.exit_preview_fullscreen(window, cx);
        } else {
            self.enter_preview_fullscreen(window, cx);
        }
    }

    pub(crate) fn style_state(&self) -> &SubtitleStyleState {
        &self.subtitle_style
    }

    /// 当前生效样式：有文档以文档为准（镜像可能还没被
    /// `sync_style_from_doc` 追上，预览/导出不能因此用旧样式）；无文档用镜像。
    pub(crate) fn effective_style(&self) -> AssStyle {
        #[cfg(test)]
        if self.subtitle_style.local_style_scope
            && let Some(state) = self.subtitle.as_ref()
            && let Some(&ix) = state.selected_indices().first()
        {
            return state.doc.effective_style_for(ix).clone();
        }
        self.subtitle
            .as_ref()
            .map(|state| state.doc.style().clone())
            .unwrap_or_else(|| self.subtitle_style.style.clone())
    }

    /// GPUI 预览用的家族名。内置字体的 ASS 名是 Name ID 1，GPUI 登记的常常是 Name ID 16。
    pub(crate) fn preview_font_family(&self, ass_family: &str) -> String {
        oneasr_core::subtitle::fonts::resolve_preview_family(
            ass_family,
            &self.subtitle_style.loaded_fonts,
            &self.subtitle_style.system_fonts,
        )
    }

    /// 当前字幕是否带逐字/逐词时间戳。外部 `.srt` / `.vtt` 没有这份数据，
    /// 卡拉 OK 开关据此禁用；关掉永远允许。
    pub(crate) fn subtitle_has_karaoke_words(&self) -> bool {
        self.subtitle
            .as_ref()
            .is_some_and(|state| !state.karaoke.is_empty())
    }

    /// 样式页的 ASS 输出（预览帧、压制、样式导出共用）：带上当前文档的
    /// 卡拉OK逐字计时，已唱黄、待唱走样式主色，与所见一致。样式只写全局一份。
    pub(crate) fn styled_ass_with_karaoke(&self, cues: &[oneasr_core::Cue]) -> String {
        let karaoke = self.subtitle.as_ref().map(|state| state.karaoke.clone());
        let style = self.effective_style();
        let cue_styles: Vec<Option<oneasr_core::subtitle::styled::AssStyle>> = self
            .subtitle
            .as_ref()
            .map(|state| state.doc.cue_styles().to_vec())
            .unwrap_or_default();
        oneasr_core::subtitle::styled::render_styled_ass_for_video(
            cues,
            &style,
            &cue_styles,
            &move |cue: &oneasr_core::Cue| {
                karaoke.as_ref().and_then(|map| {
                    map.get(&(cue.start_ms, cue.end_ms, cue.text.clone()))
                        .cloned()
                })
            },
            self.subtitle_style.dimensions(),
        )
    }

    pub(crate) fn style_cues_snapshot(&self) -> Vec<oneasr_core::Cue> {
        self.subtitle
            .as_ref()
            .map(|state| state.doc.cues().to_vec())
            .unwrap_or_default()
    }

    /// 检查器开关：开的时候顺手建控件实体、枚举系统字体（一次）。
    pub(crate) fn toggle_style_inspector(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = !self.subtitle_style.inspector_open;
        self.subtitle_style.close_scenes();
        self.subtitle_style.inspector_open = open;
        if self.preview_fullscreen() {
            if !open {
                self.subtitle_style.fullscreen_hud_hovered = false;
            }
            self.bump_fullscreen_hud(cx);
        }
        if open {
            // 文档样式可能在上次关检查器后被载入/撤销/重做改过：先追镜像，
            // 再（懒）建/刷控件，保证开着的检查器永远对着当前文档说话。
            // 顺手重扫 fonts/，新丢进去的字体不用重启就能出现。
            self.sync_style_from_doc(cx);
            self.refresh_subtitle_fonts(window, cx);
            self.ensure_style_controls(window, cx);
            self.flush_stale_style_controls(window, cx);
            if let Some(controls) = self.subtitle_style.controls() {
                controls.focus.focus(window, cx);
            }
        } else {
            self.subtitle_focus.focus(window, cx);
        }
        cx.notify();
    }

    pub(crate) fn refresh_subtitle_fonts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (fonts_dir, loaded) = load_subtitle_fonts_into_text_system(
            font_app_root().as_deref(),
            &oneasr_core::data_dir(),
            window_text_system(window),
        );
        self.subtitle_style.fonts_dir = fonts_dir;
        self.subtitle_style.loaded_fonts = loaded;
        self.subtitle_style.system_fonts = window.text_system().all_font_names();
        self.sync_font_badges(cx);
        cx.notify();
    }

    pub(crate) fn open_fonts_dir(&mut self, cx: &mut Context<Self>) {
        let dir = if self.subtitle_style.fonts_dir.as_os_str().is_empty() {
            oneasr_core::paths::fonts_dir()
        } else {
            self.subtitle_style.fonts_dir.clone()
        };
        if let Err(err) = std::fs::create_dir_all(&dir) {
            self.notice =
                Some(Notice::error(t(L::SE_FONT_DIR_FAILED)).with_detail(err.to_string()));
            cx.notify();
            return;
        }
        self.subtitle_style.fonts_dir = dir.clone();
        self.apply_effects(AppEffects::command(AppCommand::OpenDir(dir)), cx);
    }

    fn ensure_style_controls(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.subtitle_style.controls.is_some() {
            self.flush_stale_style_controls(window, cx);
            return;
        }
        if self.subtitle_style.system_fonts.is_empty() {
            self.subtitle_style.system_fonts = window.text_system().all_font_names();
        }
        let style = self.subtitle_style.style.clone();
        self.subtitle_style.controls = Some(Self::build_style_controls(
            StyleEditTarget::Document,
            &style,
            "",
            window,
            cx,
        ));
        // 新控件直接按镜像建值，刚才的 stale 已兑现。
        self.subtitle_style.style_controls_stale = false;
    }

    fn build_style_controls(
        target: StyleEditTarget,
        style: &AssStyle,
        preset_name_default: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> StyleControls {
        let font_size = make_slider(cx, window, 24.0, 160.0, 1.0, style.font_size);
        let outline_width = make_slider(cx, window, 0.0, 12.0, 0.5, style.outline_width);
        let shadow = make_slider(cx, window, 0.0, 8.0, 0.5, style.shadow);
        let margin_h = make_slider(cx, window, 0.0, MARGIN_MAX, 2.0, style.margin_h);
        let margin_v = make_slider(cx, window, 0.0, MARGIN_MAX, 2.0, style.margin_v);
        let padding_x = make_slider(cx, window, 0.0, 80.0, 1.0, style.background.padding_x);
        let padding_y = make_slider(cx, window, 0.0, 40.0, 1.0, style.background.padding_y);
        let radius = make_slider(cx, window, 0.0, 40.0, 1.0, style.background.radius);
        let opacity = make_slider(
            cx,
            window,
            0.0,
            100.0,
            1.0,
            opacity_pct(style.background.color[3]),
        );
        let karaoke_picker = cx.new(|cx| {
            ColorPickerState::new(window, cx).default_value(hsla_of(style.karaoke_color))
        });
        let primary_picker =
            cx.new(|cx| ColorPickerState::new(window, cx).default_value(hsla_of(style.primary)));
        let shadow_picker = cx
            .new(|cx| ColorPickerState::new(window, cx).default_value(hsla_of(style.shadow_color)));
        let outline_picker = cx.new(|cx| {
            ColorPickerState::new(window, cx).default_value(hsla_of(style.outline_color))
        });
        let background_picker = cx.new(|cx| {
            ColorPickerState::new(window, cx).default_value(hsla_of(style.background.color))
        });
        let font_input =
            cx.new(|cx| InputState::new(window, cx).default_value(style.font_name.clone()));

        let mut subs = Vec::new();
        let slider_sub = |subs: &mut Vec<Subscription>,
                          entity: &Entity<SliderState>,
                          kind: StyleSliderKind,
                          cx: &mut Context<Self>| {
            subs.push(
                cx.subscribe_in(entity, window, move |this, _, event, window, cx| {
                    if let SliderEvent::Change(value) = event {
                        match target {
                            StyleEditTarget::Document => {
                                this.style_slider_changed(kind, value.start(), window, cx);
                            }
                            StyleEditTarget::DefaultPreset => {
                                this.default_style_slider_changed(kind, value.start(), window, cx);
                            }
                        }
                    }
                }),
            );
        };
        slider_sub(&mut subs, &font_size, StyleSliderKind::FontSize, cx);
        slider_sub(&mut subs, &outline_width, StyleSliderKind::OutlineWidth, cx);
        slider_sub(&mut subs, &shadow, StyleSliderKind::Shadow, cx);
        slider_sub(&mut subs, &margin_h, StyleSliderKind::MarginH, cx);
        slider_sub(&mut subs, &margin_v, StyleSliderKind::MarginV, cx);
        slider_sub(&mut subs, &padding_x, StyleSliderKind::PaddingX, cx);
        slider_sub(&mut subs, &padding_y, StyleSliderKind::PaddingY, cx);
        slider_sub(&mut subs, &radius, StyleSliderKind::Radius, cx);
        slider_sub(&mut subs, &opacity, StyleSliderKind::Opacity, cx);

        let picker_sub = |subs: &mut Vec<Subscription>,
                          entity: &Entity<ColorPickerState>,
                          kind: StyleColorKind,
                          cx: &mut Context<Self>| {
            subs.push(
                cx.subscribe_in(entity, window, move |this, _, event, window, cx| {
                    if let ColorPickerEvent::Change(Some(hsla)) = event {
                        match target {
                            StyleEditTarget::Document => {
                                this.style_color_picked(kind, *hsla, window, cx);
                            }
                            StyleEditTarget::DefaultPreset => {
                                this.default_style_color_picked(kind, *hsla, window, cx);
                            }
                        }
                    }
                }),
            );
        };
        picker_sub(&mut subs, &primary_picker, StyleColorKind::Primary, cx);
        picker_sub(&mut subs, &karaoke_picker, StyleColorKind::Karaoke, cx);
        picker_sub(&mut subs, &outline_picker, StyleColorKind::Outline, cx);
        picker_sub(&mut subs, &shadow_picker, StyleColorKind::Shadow, cx);
        picker_sub(
            &mut subs,
            &background_picker,
            StyleColorKind::Background,
            cx,
        );

        subs.push(cx.subscribe_in(
            &font_input,
            window,
            move |this, input, event, window, cx| match (target, event) {
                (_, InputEvent::Focus) => {
                    input.update(cx, |state, cx| state.select_all(window, cx))
                }
                (StyleEditTarget::Document, InputEvent::Change) => {
                    if !this.subtitle_style.font_suggest.syncing
                        && input.read(cx).focus_handle(cx).is_focused(window)
                    {
                        let value = input.read(cx).value().to_string();
                        this.open_font_suggest(&value, true, cx);
                    } else {
                        cx.notify();
                    }
                }
                (StyleEditTarget::Document, InputEvent::PressEnter { .. }) => {
                    let fallback = input.read(cx).value().to_string();
                    this.apply_font_suggest_enter(fallback, window, cx);
                }
                (StyleEditTarget::Document, InputEvent::Blur) => {
                    this.close_font_suggest(true, window, cx);
                }
                (StyleEditTarget::DefaultPreset, InputEvent::Change) => {
                    let value = input.read(cx).value().to_string();
                    this.mutate_default_style(|style| style.font_name = value);
                    cx.notify();
                }
                (StyleEditTarget::DefaultPreset, _) => {}
            },
        ));
        let preset_name_input = cx.new(|cx| {
            let state = InputState::new(window, cx).placeholder(t(L::SE_PRESET_NAME_PH));
            if preset_name_default.is_empty() {
                state
            } else {
                state.default_value(preset_name_default.to_owned())
            }
        });
        let preset_rename_input = cx.new(|cx| InputState::new(window, cx));
        subs.push(cx.subscribe_in(
            &preset_name_input,
            window,
            move |this, _, event, window, cx| match target {
                StyleEditTarget::Document => {
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        this.save_current_as_user_preset(window, cx);
                    }
                }
                StyleEditTarget::DefaultPreset => match event {
                    InputEvent::Change => {
                        if let Some(draft) = this.default_style_draft.as_mut()
                            && draft.error.is_some()
                        {
                            draft.error = None;
                            cx.notify();
                        }
                    }
                    InputEvent::PressEnter { .. } => {
                        this.confirm_default_style_draft(window, cx);
                    }
                    _ => {}
                },
            },
        ));
        subs.push(cx.subscribe_in(
            &preset_rename_input,
            window,
            |this, _, event, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.commit_rename_user_preset(window, cx);
                }
            },
        ));
        StyleControls {
            focus: cx.focus_handle(),
            preset_name_input,
            preset_rename_input,
            font_size,
            outline_width,
            shadow,
            margin_h,
            margin_v,
            padding_x,
            padding_y,
            radius,
            opacity,
            primary_picker,
            karaoke_picker,
            outline_picker,
            shadow_picker,
            background_picker,
            font_input,
            _subs: subs,
        }
    }

    /// 把当前参数写进全部控件实体（预设/字体下拉/颜色同步后调用；
    /// 滑块正在拖时不要调，值会跟手打架）。
    fn sync_style_controls(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(controls) = self.subtitle_style.controls.as_ref() else {
            return;
        };
        let style = self.subtitle_style.style.clone();
        self.subtitle_style.font_suggest.syncing = true;
        Self::write_style_controls_entities(controls, &style, window, cx);
        self.subtitle_style.font_suggest.syncing = false;
        self.subtitle_style.style_controls_stale = false;
    }

    fn write_style_controls_entities(
        controls: &StyleControls,
        style: &AssStyle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut set = |entity: &Entity<SliderState>, value: f32, cx: &mut Context<Self>| {
            entity.update(cx, |state, cx| state.set_value(value, window, cx));
        };
        set(&controls.font_size, style.font_size, cx);
        set(&controls.outline_width, style.outline_width, cx);
        set(&controls.shadow, style.shadow, cx);
        set(&controls.margin_h, style.margin_h, cx);
        set(&controls.margin_v, style.margin_v, cx);
        set(&controls.padding_x, style.background.padding_x, cx);
        set(&controls.padding_y, style.background.padding_y, cx);
        set(&controls.radius, style.background.radius, cx);
        set(
            &controls.opacity,
            opacity_pct(style.background.color[3]),
            cx,
        );
        let mut set_color =
            |entity: &Entity<ColorPickerState>, value: Hsla, cx: &mut Context<Self>| {
                entity.update(cx, |state, cx| state.set_value(value, window, cx));
            };
        set_color(&controls.primary_picker, hsla_of(style.primary), cx);
        set_color(&controls.karaoke_picker, hsla_of(style.karaoke_color), cx);
        set_color(&controls.outline_picker, hsla_of(style.outline_color), cx);
        set_color(&controls.shadow_picker, hsla_of(style.shadow_color), cx);
        set_color(
            &controls.background_picker,
            hsla_of(style.background.color),
            cx,
        );
        controls.font_input.update(cx, |state, cx| {
            if state.value().as_ref() != style.font_name {
                state.set_value(style.font_name.clone(), window, cx);
            }
        });
    }

    /// 把 `sync_style_from_doc` 攒下的控件刷新兑现（需要 Window 的场合才调：
    /// 开检查器、已存在控件的 ensure、主泵 tick）。仅当检查器开着且 stale 时
    /// 才写控件实体——关着时攒着，等下次打开 flush，免得无谓地动实体。
    /// 滑块事件路径不调本函数：拖动中的值直接来自手势，不走回填。
    pub(crate) fn flush_stale_style_controls(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.subtitle_style.inspector_open && self.subtitle_style.style_controls_stale {
            self.sync_style_controls(window, cx);
        }
    }

    /// 用户改样式的唯一落点：先写文档（core 的 `set_style` 只对真实变化入栈），
    /// 有真实变化才同步镜像并返回 `true`，调用方据此刷新预览/通知界面。
    /// 无文档时镜像即源头，本地比较。程序回填（`sync_style_controls`）不走这里，
    /// 且控件回声事件进来时下一份值与文档相同、`set_style` 返回 false 不入栈。
    fn apply_style_change(&mut self, next: AssStyle) -> bool {
        let next = next.clamped();
        #[cfg(test)]
        if self.subtitle_style.local_style_scope
            && let Some(state) = self.subtitle.as_mut()
        {
            let idxs = state.selected_indices();
            if !idxs.is_empty() {
                let before = state.doc.effective_style_for(idxs[0]).clone();
                if before == next {
                    return false;
                }
                state.doc.set_cue_styles(&idxs, Some(next.clone()));
                self.subtitle_style.style = next;
                return true;
            }
        }
        let changed = match self.subtitle.as_mut() {
            Some(state) => state.doc.style() != &next && state.doc.set_style(next.clone()),
            None => self.subtitle_style.style != next,
        };
        if changed {
            self.subtitle_style.style = next;
        }
        changed
    }

    /// 文档样式反向同步到界面镜像：载入成功、撤销、重做之后由调用方调用
    /// （本函数没有 Window，控件实体值不立刻刷，只标记 stale，下次开检查器
    /// 时 `flush_stale_style_controls` 兑现；镜像一变预览/样例立刻跟上）。
    /// 无文档时无可同步、保留镜像；样式没变时跳过刷新。
    pub(crate) fn sync_style_from_doc(&mut self, cx: &mut Context<Self>) {
        let doc_style = self.effective_style();
        if doc_style == self.subtitle_style.style {
            return;
        }
        self.subtitle_style.style = doc_style;
        self.subtitle_style.style_controls_stale = true;
        cx.notify();
    }

    pub(crate) fn update_scene_prefs(
        &mut self,
        change: impl FnOnce(&mut oneasr_core::subtitle::ui_prefs::PresetUiPrefs),
        cx: &mut Context<Self>,
    ) {
        let mut prefs = self.subtitle_style.prefs.clone();
        change(&mut prefs);
        self.subtitle_style.hover_scene = None;
        if prefs.category() != self.subtitle_style.prefs.category() {
            self.subtitle_style.renaming_preset_id = None;
        }
        match prefs.save() {
            Ok(()) => self.subtitle_style.prefs = prefs,
            Err(err) => {
                self.notice = Some(Notice::error(t(L::SE_PRESET_SAVE_FAILED)).with_detail(err))
            }
        }
        cx.notify();
    }

    pub(crate) fn apply_style_preset(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.subtitle_style.hover_scene = None;
        cx.notify();
        let Some(style) = oneasr_core::subtitle::styled::preset_by_id(id) else {
            return;
        };
        if self.apply_style_change(style) {
            self.sync_style_controls(window, cx);
        }
        cx.notify();
    }

    pub(crate) fn default_style_preset_resolved(&self) -> (AssStyle, String) {
        match resolve_style_preset(
            &self.settings().default_style_preset,
            &self.subtitle_style.user_presets,
        ) {
            ResolvedStylePreset::Builtin { id, style } => {
                (style, i18n::se_preset_label(id).to_owned())
            }
            ResolvedStylePreset::User { name, style, .. } => (style, name),
        }
    }

    pub(crate) fn default_style_modal_open(&self) -> bool {
        self.default_style_modal_open
    }

    pub(crate) fn default_style_draft(&self) -> Option<&DefaultStyleDraft> {
        self.default_style_draft.as_ref()
    }

    /// 设置页「默认字幕样式 → 编辑」：无论有没有打开字幕、字幕有没有未保存修改，
    /// 都留在当前设置页打开独立弹窗草稿，绝不跳页、绝不改字幕文档。
    pub(crate) fn open_subtitle_style_editor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.default_style_modal_open || window.has_active_dialog(cx) {
            return;
        }
        let (style, source_name) = self.default_style_preset_resolved();
        let style = style.clamped();
        let suggested = suggest_default_preset_name(
            &source_name,
            &self.subtitle_style.user_presets,
            t(L::DS_COPY_SUFFIX),
        );
        if self.subtitle_style.system_fonts.is_empty() {
            self.subtitle_style.system_fonts = window.text_system().all_font_names();
        }
        let controls = Self::build_style_controls(
            StyleEditTarget::DefaultPreset,
            &style,
            &suggested,
            window,
            cx,
        );
        let return_focus = Some(self.settings_style_edit_focus.clone());
        let focus = controls.focus.clone();
        self.default_style_draft = Some(DefaultStyleDraft {
            style,
            source_name,
            controls,
            scroll: ScrollHandle::new(),
            error: None,
            return_focus,
        });
        self.default_style_modal_open = true;
        focus.focus(window, cx);
        cx.notify();
    }

    /// 取消 / Esc / 点背景关闭：只丢弃弹窗草稿（样式缓存留到退场画完，下次打开必重建），
    /// 把焦点还给打开弹窗前的控件。弹窗未打开时返回 false，让 Esc 继续走其它浮层。
    pub(crate) fn close_default_style_modal(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.default_style_modal_open {
            return false;
        }
        self.default_style_modal_open = false;
        let return_focus = self
            .default_style_draft
            .as_mut()
            .and_then(|draft| draft.return_focus.take());
        match return_focus {
            Some(handle) if handle.is_rendered(window) => handle.focus(window, cx),
            _ => self.focus.focus(window, cx),
        }
        cx.notify();
        true
    }

    pub(crate) fn hint_default_style_ctrl_s(&mut self, cx: &mut Context<Self>) {
        if let Some(draft) = self.default_style_draft.as_mut() {
            draft.error = Some(t(L::DS_CTRL_S_HINT).to_owned());
            cx.notify();
        }
    }

    fn set_default_style_error(&mut self, message: String, cx: &mut Context<Self>) {
        if let Some(draft) = self.default_style_draft.as_mut() {
            draft.error = Some(message);
            cx.notify();
        }
    }

    /// 「另存为预设并选用」：名称校验 → 克隆预设库追加 → 原子写盘成功后才替换内存库，
    /// 随后只改设置页当前草稿里的 `default_style_preset`（不提前提交其它设置草稿）。
    /// 任一步失败都保留弹窗、名称输入、已调样式与背景设置快照。
    pub(crate) fn confirm_default_style_draft(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        use oneasr_core::subtitle::presets::MAX_PRESET_NAME_CHARS;
        if !self.default_style_modal_open {
            return false;
        }
        let Some(draft) = self.default_style_draft.as_ref() else {
            return false;
        };
        let raw_name = draft
            .controls
            .preset_name_input
            .read(cx)
            .value()
            .to_string();
        let style = draft.style.clone();
        let lang = self.ui_lang();
        let clean_name =
            match validate_default_preset_name(&raw_name, &self.subtitle_style.user_presets) {
                Ok(name) => name,
                Err(err) => {
                    let message = match err {
                        DefaultPresetNameError::Empty => {
                            L::SE_PRESET_NAME_EMPTY.get(lang).to_owned()
                        }
                        DefaultPresetNameError::Duplicate => {
                            L::DS_ERROR_NAME_DUPLICATE.get(lang).to_owned()
                        }
                        DefaultPresetNameError::TooLong => {
                            i18n::ds_preset_name_too_long_in(lang, MAX_PRESET_NAME_CHARS)
                        }
                    };
                    self.set_default_style_error(message, cx);
                    return false;
                }
            };
        let mut next = self.subtitle_style.user_presets.clone();
        let new_id = match next.add(&clean_name, style) {
            Ok(preset) => preset.id.clone(),
            Err(code) => {
                let label = if code == "empty-name" {
                    L::SE_PRESET_NAME_EMPTY
                } else {
                    L::SE_PRESET_LIMIT
                };
                self.set_default_style_error(label.get(lang).to_owned(), cx);
                return false;
            }
        };
        if let Err(err) = self.persist_user_presets_store(next) {
            let message = i18n::ds_preset_save_failed_in(lang, &err);
            self.set_default_style_error(message, cx);
            return false;
        }
        let preset_ref = user_preset_ref(&new_id);
        self.update_settings(cx, |s| s.default_style_preset = preset_ref);
        self.notice = Some(Notice::ok(t(L::SE_PRESET_SAVED)));
        self.close_default_style_modal(window, cx);
        true
    }

    fn mutate_default_style(&mut self, edit: impl FnOnce(&mut AssStyle)) -> bool {
        let Some(draft) = self.default_style_draft.as_mut() else {
            return false;
        };
        let mut next = draft.style.clone();
        edit(&mut next);
        let next = next.clamped();
        if draft.style == next {
            return false;
        }
        draft.style = next;
        true
    }

    pub(crate) fn font_badge_visual(
        &self,
        id: &'static str,
        installed: bool,
    ) -> crate::ui::motion::font_status::FontBadgeVisual {
        use crate::ui::motion::font_status::FontBadgeVisual;
        match self.subtitle_style.font_downloads.get(id).map(|e| &e.phase) {
            Some(FontDownloadPhase::Downloading {
                downloaded, total, ..
            }) => {
                if *total == 0 {
                    FontBadgeVisual::Downloading {
                        ratio: 0.0,
                        indeterminate: true,
                    }
                } else {
                    FontBadgeVisual::Downloading {
                        ratio: (*downloaded as f64 / *total as f64).clamp(0.0, 1.0) as f32,
                        indeterminate: false,
                    }
                }
            }
            Some(FontDownloadPhase::Completing {
                started_at,
                start_ratio,
            }) => FontBadgeVisual::Completing {
                started_at: *started_at,
                start_ratio: *start_ratio,
            },
            Some(FontDownloadPhase::Failed { .. }) => FontBadgeVisual::Failed,
            None if installed => FontBadgeVisual::Ready,
            None => FontBadgeVisual::Missing,
        }
    }

    pub(crate) fn font_badge_tooltip(&self, id: &'static str, installed: bool) -> String {
        let lang = ui_lang();
        match self.subtitle_style.font_downloads.get(id).map(|e| &e.phase) {
            Some(FontDownloadPhase::Downloading {
                downloaded, total, ..
            }) => {
                if *total == 0 {
                    t(L::SE_FONT_CANCEL_TIP).to_owned()
                } else {
                    let pct = ((*downloaded as f64 / *total as f64) * 100.0)
                        .round()
                        .clamp(0.0, 100.0) as u32;
                    crate::i18n::font_downloading_tip_in(lang, pct)
                }
            }
            Some(FontDownloadPhase::Completing { .. }) => t(L::SE_FONT_READY_TIP).to_owned(),
            Some(FontDownloadPhase::Failed { message }) => {
                crate::i18n::font_retry_tip_in(lang, message)
            }
            None if installed => t(L::SE_FONT_READY_TIP).to_owned(),
            None => t(L::SE_FONT_DOWNLOAD_TIP).to_owned(),
        }
    }

    pub(crate) fn builtin_font_is_installed(&self, id: &'static str) -> bool {
        let Some(spec) = oneasr_core::subtitle::fonts::builtin_by_id(id) else {
            return false;
        };
        if self
            .subtitle_style
            .loaded_fonts
            .iter()
            .any(|font| font.builtin_id == Some(id))
        {
            return true;
        }
        let dir = if self.subtitle_style.fonts_dir.as_os_str().is_empty() {
            oneasr_core::paths::fonts_dir()
        } else {
            self.subtitle_style.fonts_dir.clone()
        };
        oneasr_core::subtitle::fonts::builtin_font_installed(spec, &dir)
    }

    pub(crate) fn set_preview_backdrop(
        &mut self,
        backdrop: PreviewBackdrop,
        cx: &mut Context<Self>,
    ) {
        if self.subtitle_style.preview_backdrop == backdrop {
            return;
        }
        self.subtitle_style.preview_backdrop = backdrop;
        cx.notify();
    }

    pub(crate) fn font_badge_snapshot(&self) -> FontBadgeSnapshot {
        let mut badges = std::collections::HashMap::with_capacity(
            oneasr_core::subtitle::fonts::BUILTIN_FONTS.len(),
        );
        for spec in oneasr_core::subtitle::fonts::BUILTIN_FONTS {
            let installed = self.builtin_font_is_installed(spec.id);
            let live_preview = installed.then(|| self.preview_font_family(spec.ass_family));
            badges.insert(
                spec.id,
                (
                    self.font_badge_visual(spec.id, installed),
                    self.font_badge_tooltip(spec.id, installed),
                    live_preview,
                ),
            );
        }
        FontBadgeSnapshot {
            badges,
            active_doc_font: self.subtitle_style.style.font_name.clone(),
            active_default_font: self
                .default_style_draft
                .as_ref()
                .map(|d| d.style.font_name.clone())
                .unwrap_or_default(),
        }
    }

    pub(crate) fn sync_font_badges(&self, cx: &mut App) {
        cx.set_global(FontBadgeGlobal(self.font_badge_snapshot()));
    }

    pub(crate) fn start_builtin_font_download(
        &mut self,
        id: &'static str,
        target: Option<StyleEditTarget>,
        cx: &mut Context<Self>,
    ) {
        if let Some(target) = target {
            self.subtitle_style
                .pending_font_apply
                .retain(|(t, _)| *t != target);
            self.subtitle_style.pending_font_apply.push((target, id));
        }
        if matches!(
            self.subtitle_style.font_downloads.get(id).map(|e| &e.phase),
            Some(FontDownloadPhase::Downloading { .. })
        ) {
            return;
        }
        if self.builtin_font_is_installed(id) {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.subtitle_style.font_downloads.insert(
            id,
            FontDownloadEntry {
                phase: FontDownloadPhase::Downloading {
                    downloaded: 0,
                    total: 0,
                    cancel: Arc::clone(&cancel),
                },
                last_ratio: 0.0,
            },
        );
        let data_root = oneasr_core::data_dir();
        let fonts_dir = if self.subtitle_style.fonts_dir.as_os_str().is_empty() {
            oneasr_core::paths::resolve_fonts_dir(font_app_root().as_deref(), &data_root)
        } else {
            self.subtitle_style.fonts_dir.clone()
        };
        self.subtitle_style.fonts_dir = fonts_dir.clone();
        let licenses_dir = data_root.join("licenses");
        let tx = self.tx.clone();
        cx.background_executor()
            .spawn(async move {
                let outcome = oneasr_core::subtitle::fonts::download_builtin_font(
                    id,
                    &fonts_dir,
                    Some(&licenses_dir),
                    &cancel,
                    |downloaded, total| {
                        let _ = tx.send(super::Msg::FontDownloadProgress {
                            id,
                            downloaded,
                            total,
                        });
                    },
                );
                let _ = tx.send(super::Msg::FontDownloadDone { id, outcome });
            })
            .detach();
        self.sync_font_badges(cx);
        cx.notify();
    }

    pub(crate) fn cancel_builtin_font_download(
        &mut self,
        id: &'static str,
        cx: &mut Context<Self>,
    ) {
        if let Some(entry) = self.subtitle_style.font_downloads.get(id)
            && let FontDownloadPhase::Downloading { cancel, .. } = &entry.phase
        {
            cancel.store(true, Ordering::Relaxed);
        }
        self.subtitle_style
            .pending_font_apply
            .retain(|(_, fid)| *fid != id);
        self.subtitle_style.font_downloads.remove(id);
        self.sync_font_badges(cx);
        cx.notify();
    }

    pub(crate) fn on_font_download_progress(
        &mut self,
        id: &'static str,
        downloaded: u64,
        total: u64,
        cx: &mut Context<Self>,
    ) {
        if let Some(entry) = self.subtitle_style.font_downloads.get_mut(id)
            && let FontDownloadPhase::Downloading {
                downloaded: d,
                total: t,
                ..
            } = &mut entry.phase
        {
            *d = downloaded;
            *t = total;
            if total > 0 {
                entry.last_ratio = (downloaded as f64 / total as f64).clamp(0.0, 1.0) as f32;
            }
            self.sync_font_badges(cx);
            cx.notify();
        }
    }

    pub(crate) fn on_font_download_done(
        &mut self,
        id: &'static str,
        outcome: oneasr_core::subtitle::fonts::FontDownloadOutcome,
        cx: &mut Context<Self>,
    ) {
        match outcome {
            oneasr_core::subtitle::fonts::FontDownloadOutcome::Completed => {
                let start_ratio = self
                    .subtitle_style
                    .font_downloads
                    .get(id)
                    .map(|e| e.last_ratio)
                    .unwrap_or(0.0);
                if cx.reduce_motion() {
                    self.subtitle_style.font_downloads.remove(id);
                } else {
                    self.subtitle_style.font_downloads.insert(
                        id,
                        FontDownloadEntry {
                            phase: FontDownloadPhase::Completing {
                                started_at: Instant::now(),
                                start_ratio,
                            },
                            last_ratio: 1.0,
                        },
                    );
                }
                self.subtitle_style.pending_font_reload = true;
            }
            oneasr_core::subtitle::fonts::FontDownloadOutcome::Cancelled => {
                self.subtitle_style.font_downloads.remove(id);
                self.subtitle_style
                    .pending_font_apply
                    .retain(|(_, fid)| *fid != id);
            }
            oneasr_core::subtitle::fonts::FontDownloadOutcome::Failed(message) => {
                // 若用户主动取消并已移除了下载条目，忽略迟到的失败回报。
                if matches!(
                    self.subtitle_style.font_downloads.get(id).map(|e| &e.phase),
                    Some(FontDownloadPhase::Downloading { .. })
                ) {
                    self.subtitle_style.font_downloads.insert(
                        id,
                        FontDownloadEntry {
                            phase: FontDownloadPhase::Failed { message },
                            last_ratio: 0.0,
                        },
                    );
                }
                self.subtitle_style
                    .pending_font_apply
                    .retain(|(_, fid)| *fid != id);
            }
        }
        self.sync_font_badges(cx);
        cx.notify();
    }

    pub(crate) fn flush_pending_font_reload(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.subtitle_style.pending_font_reload {
            return;
        }
        self.subtitle_style.pending_font_reload = false;
        self.refresh_subtitle_fonts(window, cx);
        let pending = std::mem::take(&mut self.subtitle_style.pending_font_apply);
        for (target, id) in pending {
            let Some(spec) = oneasr_core::subtitle::fonts::builtin_by_id(id) else {
                continue;
            };
            if !self.builtin_font_is_installed(id) {
                self.subtitle_style.pending_font_apply.push((target, id));
                continue;
            }
            match target {
                StyleEditTarget::Document => {
                    self.mutate_style(|style| style.font_name = spec.ass_family.to_owned());
                    self.sync_style_controls(window, cx);
                }
                StyleEditTarget::DefaultPreset => {
                    self.mutate_default_style(|style| style.font_name = spec.ass_family.to_owned());
                    if let Some(draft) = self.default_style_draft.as_ref() {
                        Self::write_style_controls_entities(
                            &draft.controls,
                            &draft.style,
                            window,
                            cx,
                        );
                    }
                }
            }
        }
        self.sync_font_badges(cx);
        cx.notify();
    }

    pub(crate) fn set_default_style_font(
        &mut self,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.subtitle_style
            .pending_font_apply
            .retain(|(t, _)| *t != StyleEditTarget::DefaultPreset);
        self.mutate_default_style(|style| style.font_name = name);
        if let Some(draft) = self.default_style_draft.as_ref() {
            Self::write_style_controls_entities(&draft.controls, &draft.style, window, cx);
        }
        self.sync_font_badges(cx);
        cx.notify();
    }

    pub(crate) fn set_default_style_alignment(
        &mut self,
        alignment: AssAlignment,
        cx: &mut Context<Self>,
    ) {
        super::note_activation();
        if !self.mutate_default_style(|style| style.alignment = alignment) {
            return;
        }
        cx.notify();
    }

    pub(crate) fn set_default_style_toggle(
        &mut self,
        which: StyleToggleKind,
        on: bool,
        cx: &mut Context<Self>,
    ) {
        if !self.mutate_default_style(|style| match which {
            StyleToggleKind::Karaoke => style.karaoke_enabled = on,
            StyleToggleKind::Background => style.background.enabled = on,
            StyleToggleKind::Bold => style.bold = on,
            StyleToggleKind::Italic => style.italic = on,
            StyleToggleKind::Underline => style.underline = on,
        }) {
            return;
        }
        cx.notify();
    }

    fn default_style_slider_changed(
        &mut self,
        kind: StyleSliderKind,
        value: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut synced_bg = None;
        let changed = self.mutate_default_style(|style| match kind {
            StyleSliderKind::FontSize => style.font_size = value,
            StyleSliderKind::OutlineWidth => style.outline_width = value,
            StyleSliderKind::Shadow => style.shadow = value,
            StyleSliderKind::MarginH => style.margin_h = value,
            StyleSliderKind::MarginV => style.margin_v = value,
            StyleSliderKind::PaddingX => style.background.padding_x = value,
            StyleSliderKind::PaddingY => style.background.padding_y = value,
            StyleSliderKind::Radius => style.background.radius = value,
            StyleSliderKind::Opacity => {
                style.background.color[3] = alpha_of_pct(value);
                synced_bg = Some(style.background.color);
            }
        });
        if !changed {
            return;
        }
        if let Some(bg_rgba) = synced_bg
            && let Some(draft) = self.default_style_draft.as_ref()
        {
            draft.controls.background_picker.update(cx, |state, cx| {
                state.set_value(hsla_of(bg_rgba), window, cx)
            });
        }
        cx.notify();
    }

    fn default_style_color_picked(
        &mut self,
        kind: StyleColorKind,
        hsla: Hsla,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rgba = rgba_of(hsla);
        let changed = self.mutate_default_style(|style| match kind {
            StyleColorKind::Primary => style.primary = rgba,
            StyleColorKind::Karaoke => style.karaoke_color = rgba,
            StyleColorKind::Outline => style.outline_color = rgba,
            StyleColorKind::Shadow => style.shadow_color = rgba,
            StyleColorKind::Background => style.background.color = rgba,
        });
        if !changed {
            return;
        }
        if matches!(kind, StyleColorKind::Background)
            && let Some(draft) = self.default_style_draft.as_ref()
        {
            draft.controls.opacity.update(cx, |state, cx| {
                state.set_value(opacity_pct(rgba[3]), window, cx)
            });
        }
        cx.notify();
    }

    fn persist_user_presets_store(&mut self, next: UserStylePresetStore) -> Result<(), String> {
        next.save()?;
        self.subtitle_style.user_presets = next;
        Ok(())
    }

    // 只在原子写入成功后替换列表，失败时保留原预设和输入，方便重试。
    fn persist_user_presets(&mut self, next: UserStylePresetStore, cx: &mut Context<Self>) -> bool {
        cx.notify();
        if let Err(err) = self.persist_user_presets_store(next) {
            self.notice = Some(Notice::error(t(L::SE_PRESET_SAVE_FAILED)).with_detail(err));
            return false;
        }
        true
    }
    pub(crate) fn save_current_as_user_preset(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(controls) = self.subtitle_style.controls() else {
            return;
        };
        let input = controls.preset_name_input.clone();
        let name = input.read(cx).value().to_string();
        let mut next = self.subtitle_style.user_presets.clone();
        if let Err(err) = next.add(&name, self.effective_style()) {
            self.notice = Some(Notice::warn(t(if err == "empty-name" {
                L::SE_PRESET_NAME_EMPTY
            } else {
                L::SE_PRESET_LIMIT
            })));
            cx.notify();
            return;
        }
        if self.persist_user_presets(next, cx) {
            input.update(cx, |state, cx| state.set_value("", window, cx));
            self.notice = Some(Notice::ok(t(L::SE_PRESET_SAVED)));
        }
    }
    pub(crate) fn apply_user_style_preset(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(style) = self
            .subtitle_style
            .user_presets
            .get(id)
            .map(|p| p.style.clone())
        else {
            return;
        };
        if self.apply_style_change(style) {
            self.sync_style_controls(window, cx);
        }
        cx.notify();
    }
    pub(crate) fn begin_rename_user_preset(
        &mut self,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(preset) = self.subtitle_style.user_presets.get(&id) else {
            return;
        };
        let Some(controls) = self.subtitle_style.controls() else {
            return;
        };
        let input = &controls.preset_rename_input;
        input.update(cx, |state, cx| {
            state.set_value(preset.name.clone(), window, cx)
        });
        let handle = input.read(cx).focus_handle(cx);
        self.subtitle_style.renaming_preset_id = Some(id);
        window.focus(&handle, cx);
        cx.notify();
    }
    pub(crate) fn commit_rename_user_preset(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.subtitle_style.renaming_preset_id.as_deref() else {
            return;
        };
        let Some(controls) = self.subtitle_style.controls() else {
            return;
        };
        let name = controls.preset_rename_input.read(cx).value();
        let mut next = self.subtitle_style.user_presets.clone();
        if next.rename(id, &name).is_err() {
            self.notice = Some(Notice::warn(t(L::SE_PRESET_NAME_EMPTY)));
            cx.notify();
            return;
        }
        if self.persist_user_presets(next, cx) {
            self.cancel_rename_user_preset(cx);
            self.subtitle_focus.focus(window, cx);
        }
    }
    pub(crate) fn cancel_rename_user_preset(&mut self, cx: &mut Context<Self>) {
        self.subtitle_style.renaming_preset_id = None;
        cx.notify();
    }
    pub(crate) fn request_delete_user_preset(
        &self,
        id: &str,
    ) -> Option<crate::app::confirm::Confirm> {
        confirm_delete_user_preset(&self.subtitle_style.user_presets, id)
    }

    pub(crate) fn delete_user_style_preset(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.subtitle_style.renaming_preset_id.as_deref() == Some(id) {
            self.cancel_rename_user_preset(cx);
        }
        let deleted_ref = user_preset_ref(id);
        let mut next = self.subtitle_style.user_presets.clone();
        if next.remove(id) && self.persist_user_presets(next, cx) {
            let needs_reset = self.settings().default_style_preset == deleted_ref
                || self.settings.snapshot().default_style_preset == deleted_ref;
            if needs_reset {
                let (_, effects) = self
                    .settings
                    .save_default_style_preset(DEFAULT_STYLE_PRESET_ID.to_owned());
                self.apply_effects(effects, cx);
            }
        }
    }

    pub(crate) fn reset_style_to_default(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let classic = oneasr_core::subtitle::styled::preset_by_id("classic").unwrap_or_default();
        if self.apply_style_change(classic) {
            self.sync_style_controls(window, cx);
        }
        cx.notify();
    }

    fn mutate_style(&mut self, edit: impl FnOnce(&mut AssStyle)) -> bool {
        let before = self.effective_style();
        let mut next = before.clone();
        edit(&mut next);
        let next = next.clamped();
        if next == before {
            return false;
        }
        self.apply_style_change(next)
    }

    pub(crate) fn set_style_alignment(&mut self, alignment: AssAlignment, cx: &mut Context<Self>) {
        // 早退之前计数：对齐没变时第二次触发也要能被测试看见。
        super::note_activation();
        if !self.mutate_style(|style| style.alignment = alignment) {
            return;
        }
        cx.notify();
    }

    pub(crate) fn font_groups_for(&self, needle: &str) -> [FontGroup; 3] {
        self.font_groups_for_style(needle, &self.subtitle_style.style.font_name)
    }

    pub(crate) fn font_groups_for_style(&self, needle: &str, current: &str) -> [FontGroup; 3] {
        let state = &self.subtitle_style;
        let mut taken = HashSet::new();
        for font in &state.loaded_fonts {
            taken.insert(font.ass_family.to_ascii_lowercase());
            for name in &font.preview_candidates {
                taken.insert(name.to_ascii_lowercase());
            }
        }

        let mut builtin: Vec<(u8, usize, FontGroupEntry)> = Vec::new();
        for (ord, spec) in oneasr_core::subtitle::fonts::BUILTIN_FONTS
            .iter()
            .enumerate()
        {
            taken.insert(spec.ass_family.to_ascii_lowercase());
            taken.insert(spec.typographic_family.to_ascii_lowercase());
            let loaded_hit = state
                .loaded_fonts
                .iter()
                .find(|font| font.builtin_id == Some(spec.id));
            let installed = loaded_hit.is_some()
                || (!state.fonts_dir.as_os_str().is_empty()
                    && oneasr_core::subtitle::fonts::builtin_font_installed(
                        spec,
                        &state.fonts_dir,
                    ));
            let mut parts = vec![
                spec.ass_family.to_owned(),
                spec.typographic_family.to_owned(),
                spec.file_name.to_owned(),
                spec.en_name.to_owned(),
                spec.zh_name.to_owned(),
            ];
            let languages = if matches!(ui_lang(), UiLang::Zh) {
                spec.lang_tag_zh
            } else {
                spec.lang_tag_en
            };
            parts.push(languages.to_owned());
            if let Some(font) = loaded_hit {
                parts.extend(font.preview_candidates.iter().cloned());
            }
            let Some(score) = font_match_score(needle, &parts) else {
                continue;
            };
            let label = if matches!(ui_lang(), UiLang::Zh) {
                spec.zh_name.to_owned()
            } else {
                spec.en_name.to_owned()
            };
            let preview = installed.then(|| (self.preview_font_family(spec.ass_family), languages));
            let candidates = loaded_hit
                .map(|f| f.preview_candidates.as_slice())
                .unwrap_or(&[]);
            let checked = font_is_current(current, spec.ass_family, candidates)
                || current.eq_ignore_ascii_case(spec.typographic_family);
            builtin.push((
                score,
                ord,
                FontGroupEntry {
                    label,
                    family: spec.ass_family.to_owned(),
                    preview,
                    builtin: Some((spec.id, languages, installed)),
                    checked,
                },
            ));
        }

        let mut custom: Vec<(u8, usize, FontGroupEntry)> = Vec::new();
        for (ord, font) in state.loaded_fonts.iter().enumerate() {
            if font.builtin_id.is_some() {
                continue;
            }
            let mut parts = vec![font.ass_family.clone(), font.file_name.clone()];
            parts.extend(font.preview_candidates.iter().cloned());
            let label = font
                .preview_candidates
                .first()
                .cloned()
                .unwrap_or_else(|| font.ass_family.clone());
            let Some(score) = font_match_score(needle, &parts) else {
                continue;
            };
            let entry = FontGroupEntry {
                label,
                family: font.ass_family.clone(),
                preview: None,
                builtin: None,
                checked: font_is_current(current, &font.ass_family, &font.preview_candidates),
            };
            custom.push((score, ord, entry));
        }
        let mut system: Vec<(u8, usize, FontGroupEntry)> = Vec::new();
        for (ord, name) in state.system_fonts.iter().enumerate() {
            if taken.contains(&name.to_ascii_lowercase()) {
                continue;
            }
            let Some(score) = font_match_score(needle, std::slice::from_ref(name)) else {
                continue;
            };
            let checked = current.eq_ignore_ascii_case(name);
            system.push((
                score,
                ord,
                FontGroupEntry {
                    label: name.clone(),
                    family: name.clone(),
                    preview: None,
                    builtin: None,
                    checked,
                },
            ));
        }
        if !needle.is_empty() {
            builtin.sort_by_key(|(s, o, _)| (*s, *o));
            custom.sort_by_key(|(s, o, _)| (*s, *o));
            system.sort_by_key(|(s, o, _)| (*s, *o));
        }
        [
            FontGroup {
                title: t(L::SE_FONT_GROUP_BUILTIN),
                items: builtin.into_iter().map(|(_, _, e)| e).collect(),
            },
            FontGroup {
                title: t(L::SE_FONT_GROUP_CUSTOM),
                items: custom.into_iter().map(|(_, _, e)| e).collect(),
            },
            FontGroup {
                title: t(L::SE_FONT_GROUP_SYSTEM),
                items: system.into_iter().map(|(_, _, e)| e).collect(),
            },
        ]
    }

    pub(crate) fn font_suggest_query(&self, cx: &App) -> String {
        if self.subtitle_style.font_suggest.show_all {
            return String::new();
        }
        self.subtitle_style
            .controls()
            .map(|c| c.font_input().read(cx).value().to_string())
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
    }

    pub(crate) fn open_font_suggest(
        &mut self,
        raw_value: &str,
        select_first_on_query: bool,
        cx: &mut Context<Self>,
    ) {
        crate::ui::menu::close_all(cx);
        let needle = raw_value.trim().to_ascii_lowercase();
        let groups = self.font_groups_for(&needle);
        let count = font_flat_entries(&groups).len();
        self.subtitle_style.font_suggest.open = true;
        self.subtitle_style.font_suggest.show_all = false;
        self.subtitle_style.font_suggest.selected = if count == 0 {
            None
        } else if select_first_on_query && !needle.is_empty() {
            Some(0)
        } else {
            None
        };
        self.subtitle_style
            .font_suggest
            .scroll
            .set_offset(point(px(0.), px(0.)));
        cx.notify();
    }

    pub(crate) fn close_font_suggest(
        &mut self,
        restore_input: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let was_open = self.subtitle_style.font_suggest.open;
        self.subtitle_style.font_suggest.close();
        if restore_input && let Some(controls) = self.subtitle_style.controls() {
            let family = self.subtitle_style.style.font_name.clone();
            if controls.font_input().read(cx).value().as_ref() != family {
                let font_input = controls.font_input().clone();
                self.subtitle_style.font_suggest.syncing = true;
                font_input.update(cx, |state, cx| state.set_value(family, window, cx));
                self.subtitle_style.font_suggest.syncing = false;
            }
        }
        if was_open || restore_input {
            cx.notify();
        }
    }

    pub(crate) fn step_font_suggest(
        &mut self,
        down: bool,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let opening = !self.subtitle_style.font_suggest.open;
        if opening {
            crate::ui::menu::close_all(cx);
            let raw = self
                .subtitle_style
                .controls()
                .map(|c| c.font_input().read(cx).value().to_string())
                .unwrap_or_default();
            // 刚聚焦且尚未改动当前字体名时，方向键展开完整列表方便浏览，而不是只筛出自己。
            self.subtitle_style.font_suggest.show_all = raw == self.subtitle_style.style.font_name;
            self.subtitle_style.font_suggest.open = true;
        }
        let needle = self.font_suggest_query(cx);
        let groups = self.font_groups_for(&needle);
        let flat = font_flat_entries(&groups);
        let count = flat.len();
        if count == 0 {
            self.subtitle_style.font_suggest.selected = None;
            cx.notify();
            return;
        }
        let checked_ix = if opening && self.subtitle_style.font_suggest.show_all {
            flat.iter().position(|entry| entry.checked)
        } else {
            None
        };
        let next = match (self.subtitle_style.font_suggest.selected, down) {
            (None, true) => checked_ix.unwrap_or(0),
            (None, false) => checked_ix.unwrap_or(count - 1),
            (Some(ix), true) => (ix + 1) % count,
            (Some(ix), false) => (ix + count - 1) % count,
        };
        self.subtitle_style.font_suggest.selected = Some(next);
        if let Some(child_ix) = font_child_index_for_flat(&groups, next) {
            self.subtitle_style
                .font_suggest
                .scroll
                .scroll_to_item(child_ix);
        }
        cx.notify();
    }

    pub(crate) fn apply_font_suggest_enter(
        &mut self,
        fallback: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let picked = if self.subtitle_style.font_suggest.open
            && let Some(ix) = self.subtitle_style.font_suggest.selected
        {
            let needle = self.font_suggest_query(cx);
            let groups = self.font_groups_for(&needle);
            font_flat_entries(&groups)
                .get(ix)
                .map(|entry| (entry.family.clone(), entry.builtin))
        } else {
            None
        };
        if let Some((_, Some((font_id, _, false)))) = picked {
            self.start_builtin_font_download(font_id, Some(StyleEditTarget::Document), cx);
            return;
        }
        self.subtitle_style.font_suggest.close();
        self.set_style_font(picked.map(|(f, _)| f).unwrap_or(fallback), window, cx);
    }

    pub(crate) fn set_style_font(
        &mut self,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.subtitle_style
            .pending_font_apply
            .retain(|(t, _)| *t != StyleEditTarget::Document);
        self.subtitle_style.font_suggest.close();
        self.mutate_style(|style| style.font_name = name);
        self.sync_style_controls(window, cx);
        self.sync_font_badges(cx);
        cx.notify();
    }

    pub(crate) fn set_style_toggle(
        &mut self,
        which: StyleToggleKind,
        on: bool,
        cx: &mut Context<Self>,
    ) {
        // 没有逐字时间戳时不允许打开卡拉 OK；关掉不受限制。
        if which == StyleToggleKind::Karaoke && on && !self.subtitle_has_karaoke_words() {
            return;
        }
        if !self.mutate_style(|style| match which {
            StyleToggleKind::Karaoke => style.karaoke_enabled = on,
            StyleToggleKind::Background => style.background.enabled = on,
            StyleToggleKind::Bold => style.bold = on,
            StyleToggleKind::Italic => style.italic = on,
            StyleToggleKind::Underline => style.underline = on,
        }) {
            return;
        }
        cx.notify();
    }

    fn style_slider_changed(
        &mut self,
        kind: StyleSliderKind,
        value: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut synced_bg = None;
        let changed = self.mutate_style(|style| match kind {
            StyleSliderKind::FontSize => style.font_size = value,
            StyleSliderKind::OutlineWidth => style.outline_width = value,
            StyleSliderKind::Shadow => style.shadow = value,
            StyleSliderKind::MarginH => style.margin_h = value,
            StyleSliderKind::MarginV => style.margin_v = value,
            StyleSliderKind::PaddingX => style.background.padding_x = value,
            StyleSliderKind::PaddingY => style.background.padding_y = value,
            StyleSliderKind::Radius => style.background.radius = value,
            StyleSliderKind::Opacity => {
                style.background.color[3] = alpha_of_pct(value);
                synced_bg = Some(style.background.color);
            }
        });
        if !changed {
            return;
        }
        if let Some(bg_rgba) = synced_bg
            && let Some(controls) = self.subtitle_style.controls.as_ref()
        {
            // 取色器里的背景色同步（不发事件，免得自己触发自己）。
            let bg = hsla_of(bg_rgba);
            let picker = controls.background_picker.clone();
            picker.update(cx, |state, cx| state.set_value(bg, window, cx));
        }
        cx.notify();
    }

    fn style_color_picked(
        &mut self,
        kind: StyleColorKind,
        hsla: Hsla,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rgba = rgba_of(hsla);
        let changed = self.mutate_style(|style| match kind {
            StyleColorKind::Primary => style.primary = rgba,
            StyleColorKind::Karaoke => style.karaoke_color = rgba,
            StyleColorKind::Outline => style.outline_color = rgba,
            StyleColorKind::Shadow => style.shadow_color = rgba,
            StyleColorKind::Background => style.background.color = rgba,
        });
        if !changed {
            return;
        }
        if matches!(kind, StyleColorKind::Background)
            && let Some(controls) = self.subtitle_style.controls.as_ref()
        {
            let opacity = controls.opacity.clone();
            opacity.update(cx, |state, cx| {
                state.set_value(opacity_pct(rgba[3]), window, cx)
            });
        }
        cx.notify();
    }

    // ---- 视频与播放 ----

    pub(crate) fn pick_link_video(&mut self, cx: &mut Context<Self>) {
        if self.picking {
            return;
        }
        self.picking = true;
        self.apply_effects(AppEffects::command(AppCommand::PickLinkVideo), cx);
    }

    // 文档切换必须丢弃旧画面与迟到的探测结果，避免把新字幕烧到上一个视频。
    pub(super) fn reset_preview(&mut self, media: Option<PathBuf>, cx: &mut Context<Self>) {
        let state = &mut self.subtitle_style;
        state.audio.clear();
        state.scrub = None;
        state.preview_scrub_hover_x.set(None);
        state.speed_popover_open = false;
        state.timeline.reset();
        state.media_gen = state.media_gen.wrapping_add(1);
        state.stream = None;
        state.playing = false;
        state.suppress_karaoke = false;
        state.selection_playback = None;
        state.play_gen = state.play_gen.wrapping_add(1);
        state.frame_gen = state.frame_gen.wrapping_add(1);
        state.frame_loading = false;
        state.position_ms = 0;
        if let Some(old) = state.frame_image.take() {
            cx.drop_image(old, None);
        }
        state.frame_error = false;
        state.video = None;
        if let Some(path) = media.filter(|path| path.is_file()) {
            self.link_video_picked(Some(path), cx);
        }
    }

    pub(crate) fn link_video_picked(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        self.picking = false;
        let Some(path) = path else {
            cx.notify();
            return;
        };
        self.invalidate_subtitle_local_result(true, cx);
        self.subtitle_style.selection_playback = None;
        self.subtitle_style.stream = None;
        self.subtitle_style.audio.load(path.clone());
        self.subtitle_style.scrub = None;
        self.subtitle_style.timeline.reset();
        self.subtitle_style.media_gen = self.subtitle_style.media_gen.wrapping_add(1);
        let media_gen = self.subtitle_style.media_gen;
        let app = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                if !app
                    .update(cx, |this, cx| {
                        if media_gen != this.subtitle_style.media_gen {
                            return false;
                        }
                        cx.notify();
                        this.subtitle_style.audio.loading()
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        })
        .detach();
        self.subtitle_style.playing = false;
        self.subtitle_style.suppress_karaoke = false;
        self.subtitle_style.play_gen = self.subtitle_style.play_gen.wrapping_add(1);
        self.subtitle_style.position_ms = 0;
        if let Some(old) = self.subtitle_style.frame_image.take() {
            cx.drop_image(old, None);
        }
        self.subtitle_style.frame_error = false;
        self.subtitle_style.video = Some(LinkedVideo {
            path: path.clone(),
            duration_sec: None,
            dimensions: None,
            fps: None,
        });
        // 时长与 ffmpeg 能力都在后台探，回主线程一次性落状态。
        let need_caps = !matches!(self.subtitle_style.caps, CapsState::Ready(_))
            || self.subtitle_style.ffmpeg_path.is_none();
        let known_ffmpeg = self.subtitle_style.ffmpeg_path.clone();
        if need_caps {
            self.subtitle_style.caps = CapsState::Checking;
        }
        let tx = self.tx.clone();
        let probe_path = path.clone();
        cx.background_executor()
            .spawn(async move {
                let info = oneasr_core::media::probe_video_info(&probe_path);
                let (ffmpeg, caps) = if need_caps {
                    // 随包完整版 + PATH 全部候选按能力择优：精简音频版排在
                    // 前面也遮不住后面的完整版；无 libass 但有帧能力的会被
                    // 选来做普通预览（request_frame 按 caps 分流）。
                    match oneasr_core::subtitle::burn::resolve_video_ffmpeg() {
                        Some(candidate) => (Some(candidate.path), candidate.caps),
                        None => (None, None),
                    }
                } else {
                    (known_ffmpeg, None)
                };
                let _ = tx.send(Msg::StyleVideoReady {
                    path: probe_path,
                    info,
                    ffmpeg,
                    caps,
                });
            })
            .detach();
        self.schedule_frame(cx);
        cx.notify();
    }

    pub(crate) fn style_video_ready(
        &mut self,
        info: oneasr_core::media::VideoProbeInfo,
        ffmpeg: Option<PathBuf>,
        caps: Option<BurnCaps>,
        cx: &mut Context<Self>,
    ) {
        if let Some(video) = self.subtitle_style.video.as_mut() {
            video.duration_sec = info.duration_sec;
            video.dimensions = info.width.zip(info.height);
            video.fps = info.fps;
        }
        if let Some(found) = ffmpeg {
            self.subtitle_style.ffmpeg_path = Some(found);
        }
        if let Some(resolved) = caps {
            self.subtitle_style.caps = CapsState::Ready(resolved);
        } else if self.subtitle_style.ffmpeg_path.is_none()
            && matches!(self.subtitle_style.caps, CapsState::Checking)
        {
            // 探完了确实没找到系统 ffmpeg：落成 Ready(全缺) 让界面能显示双语提示，
            //而不是一直转圈。Unknown 态只出现在还没关联视频时。
            self.subtitle_style.caps = CapsState::Ready(BurnCaps::NONE);
        }
        // 位置滑块的范围（min/max/step）在渲染侧按已知时长同步——消息处理
        // 没有 Window，set_min/set_max 需要它；渲染每帧比对一次，设过即止。
        self.schedule_frame(cx);
        cx.notify();
    }

    /// ffmpeg 能力是否就绪（界面按钮与提示共用这一句判定）。
    pub(crate) fn burn_caps(&self) -> Option<BurnCaps> {
        match self.subtitle_style.caps {
            CapsState::Ready(caps) => Some(caps),
            _ => None,
        }
    }

    /// 选行为意图的定位：精确 seek 到字幕起点，同时临时抑制逐字高亮。
    /// 与普通 seek 分开，避免用播放状态或时间偏移代替操作来源。
    pub(crate) fn seek_to_cue_selection(
        &mut self,
        ms: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.subtitle_style.suppress_karaoke = true;
        self.seek_to_ms(ms, window, cx);
        self.subtitle_style.suppress_karaoke = true;
    }

    /// 三个高亮渲染区（列表、预览含全屏、底部字幕块）的唯一入口：
    /// 选行定位抑制期内不染第一个词，其余时间照常按播放头取逐字范围。
    pub(crate) fn karaoke_highlight_range(
        &self,
        cue: &oneasr_core::Cue,
        now: u64,
    ) -> Option<std::ops::Range<usize>> {
        if self.subtitle_style.suppress_karaoke {
            return None;
        }
        self.subtitle
            .as_ref()
            .and_then(|doc| doc.highlight_range(cue, now))
    }

    pub(crate) fn seek_to_ms(&mut self, ms: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.seek_to_ms_inner(ms, true, window, cx);
    }

    fn seek_to_ms_inner(
        &mut self,
        ms: i64,
        schedule_frame: bool,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.subtitle_style.suppress_karaoke = false;
        let duration = self
            .subtitle_style
            .video
            .as_ref()
            .and_then(|v| v.duration_sec);
        let target = clamp_position(ms, duration);
        self.subtitle_style.position_ms = target.min(self.transport_duration());
        self.subtitle_style
            .audio
            .seek(self.subtitle_style.position_ms);
        if self.subtitle_style.scrub.is_none() {
            let dur = self.transport_duration();
            let pos = self.subtitle_style.position_ms;
            self.subtitle_style
                .timeline
                .ensure_playhead_visible(pos, dur, false);
        }
        // 定位是离散跳变：立即换帧，不吃播放中的短防抖。
        // 定位后列表跟随到当前行（编辑中不抢焦点、不打断输入）：
        // 播放头、列表、预览与底部块共用这一个 position_ms。
        if self.subtitle_edit.is_none()
            && let Some(ix) = self.subtitle.as_ref().and_then(|doc| {
                let now = self.subtitle_style.position_ms;
                doc.doc
                    .cues()
                    .iter()
                    .position(|cue| cue.start_ms <= now && now < cue.end_ms)
            })
        {
            self.subtitle_scroll
                .scroll_to_item(ix, ScrollStrategy::Center);
        }
        if schedule_frame {
            self.schedule_frame_now(cx);
        }
        cx.notify();
    }

    pub(crate) fn seek_by_ms(&mut self, delta: i64, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.subtitle_style.position_ms as i64;
        self.seek_to_ms(now + delta, window, cx);
    }

    pub(crate) fn seek_to_neighbor_cue(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let cues = self.style_cues_snapshot();
        let Some(start) = neighbor_cue_start(&cues, self.subtitle_style.position_ms, forward)
        else {
            return;
        };
        if self.subtitle_edit.is_none()
            && let Some(ix) = cues
                .iter()
                .position(|c| c.start_ms == start)
                .or_else(|| cue_ix_at(&cues, start))
        {
            self.select_subtitle_cue(ix, cx);
        }
        self.seek_to_cue_selection(start as i64, window, cx);
    }

    pub(crate) fn transport_duration(&self) -> u64 {
        let state = &self.subtitle_style;
        state
            .video
            .as_ref()
            .and_then(|v| v.duration_sec)
            .filter(|d| *d > 0.)
            .map(|d| (d * 1000.) as u64)
            .or_else(|| state.audio.duration_ms())
            .unwrap_or_else(|| {
                self.subtitle
                    .as_ref()
                    .and_then(|s| s.doc.cues().iter().map(|c| c.end_ms).max())
                    .unwrap_or(0)
            })
    }

    pub(crate) fn stop_preview(&mut self) {
        let state = &mut self.subtitle_style;
        state.playing = false;
        state.play_gen = state.play_gen.wrapping_add(1);
        state.stream = None;
        state.audio.pause();
        state.scrub = None;
        state.preview_scrub_hover_x.set(None);
        state.timeline.pan_drag = None;
        state.timeline.wave_resize_drag = None;
        state.timeline.middle_drag = None;
        state.selection_playback = None;
        // 切页/停播不能遗留拖拽预览态。
        state.timeline.cue_drag = None;
        state.drag_group.clear();
    }

    pub(crate) fn finish_scrub(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(session) = self.subtitle_style.scrub.take() {
            self.subtitle_style.preview_scrub_hover_x.set(None);
            let end = self.transport_duration();
            // 播放中直接拖到终点时停在最后一帧，避免 toggle_play 又从 0:00 重播；
            // 若拖动期间已手动开播（!playing 为假），不再反向调用 toggle_play 停播；
            // 确认恢复播放时跳过中间静帧抽取，由 toggle_play 直接建立播放流。
            let will_resume = session.resume
                && !self.subtitle_style.playing
                && self.subtitle_style.position_ms < end;
            self.seek_to_ms_inner(
                self.subtitle_style.position_ms as i64,
                !will_resume,
                window,
                cx,
            );
            if will_resume {
                self.toggle_play(cx);
            }
        }
    }

    pub(crate) fn active_loop_bounds(&self) -> Option<(u64, u64)> {
        if !self.subtitle_style.timeline.loop_cue {
            return None;
        }
        let doc = self.subtitle.as_ref()?;
        if doc.selection_count() >= 2 && doc.contiguous_selection().is_none() {
            return None;
        }
        if let Some((start_ix, end_ix)) = doc.contiguous_selection()
            && let (Some(first), Some(last)) = (doc.doc.get(start_ix), doc.doc.get(end_ix))
        {
            let bounds = (first.start_ms, last.end_ms);
            return (bounds.1 > bounds.0).then_some(bounds);
        }
        super::subtitle_timeline::loop_cue_bounds(
            doc.doc.cues(),
            doc.selected,
            self.subtitle_style.position_ms,
        )
    }

    /// 播放连续选区：定位到选区起点并开始播放；只允许连续选区，非连续直接拒绝。
    pub(crate) fn play_subtitle_selection(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.try_commit_subtitle_edit(cx) {
            cx.notify();
            return false;
        }
        let Some(state) = self.subtitle.as_ref() else {
            return false;
        };
        if state.selection_count() == 0
            || (state.selection_count() >= 2 && state.contiguous_selection().is_none())
        {
            self.notice = Some(Notice::warn(crate::i18n::t(L::SE_RANGE_NEEDS_CONTIGUOUS)));
            cx.notify();
            return false;
        }
        let Some(bounds) = state.selection_time_bounds() else {
            return false;
        };
        self.seek_to_ms(bounds.0 as i64, window, cx);
        if !self.subtitle_style.playing {
            self.toggle_play(cx);
        }
        if !self.subtitle_style.playing {
            return false;
        }
        self.subtitle_style.selection_playback = Some(bounds);
        cx.notify();
        true
    }

    /// 切换局部样式编辑范围：开时控件改选中条目覆盖，关时回到全局样式。
    #[cfg(test)]
    pub(crate) fn toggle_local_style_scope(&mut self, cx: &mut Context<Self>) {
        self.subtitle_style.local_style_scope = !self.subtitle_style.local_style_scope;
        let target = self.effective_style();
        if target != self.subtitle_style.style {
            self.subtitle_style.style = target;
            self.subtitle_style.style_controls_stale = true;
        }
        cx.notify();
    }

    fn loop_entry(&self) -> Option<u64> {
        let (start, end) = self.active_loop_bounds()?;
        (!(start..end).contains(&self.subtitle_style.position_ms)).then_some(start)
    }

    /// 非连续多选禁用范围播放/循环。
    pub(crate) fn range_playback_blocked(&self) -> bool {
        self.subtitle.as_ref().is_some_and(|state| {
            state.selection_count() >= 2 && state.contiguous_selection().is_none()
        })
    }

    pub(crate) fn toggle_loop_cue(&mut self, cx: &mut Context<Self>) {
        if !self.subtitle_style.timeline.loop_cue && self.range_playback_blocked() {
            self.notice = Some(Notice::warn(crate::i18n::t(L::SE_RANGE_NEEDS_CONTIGUOUS)));
            cx.notify();
            return;
        }
        self.subtitle_style.timeline.loop_cue = !self.subtitle_style.timeline.loop_cue;
        if self.subtitle_style.playing
            && let Some(start) = self.loop_entry()
        {
            self.restart_loop(start, self.transport_duration(), cx);
        }
        cx.notify();
    }

    pub(super) fn wrap_preview_tick(&mut self, now: u64, end: u64, cx: &mut Context<Self>) -> bool {
        // 选区播放：只由「播放所选」设置边界，到末尾按循环开关回卷或停下；
        // 普通播放不读取选区边界，两者互不影响。
        if self.subtitle_style.scrub.is_none()
            && let Some(bounds) = self.subtitle_style.selection_playback
            && now >= bounds.1
        {
            if self.subtitle_style.timeline.loop_cue {
                self.restart_loop(bounds.0, end, cx);
            } else {
                self.stop_preview();
                self.subtitle_style.position_ms = bounds.1.min(end);
                self.schedule_frame_now(cx);
            }
            return true;
        }
        // 先用上一帧的位置确定未选中时的试听条目，越过末尾也不会丢掉它。
        if self.subtitle_style.scrub.is_none()
            && let Some(bounds) = self.active_loop_bounds()
            && let Some(start) = super::subtitle_timeline::loop_wrap_target(now, bounds)
        {
            self.restart_loop(start, end, cx);
            return true;
        }
        false
    }

    fn restart_loop(&mut self, start: u64, duration: u64, cx: &mut Context<Self>) {
        let state = &mut self.subtitle_style;
        state.position_ms = start;
        state.audio.play(start);
        state
            .timeline
            .ensure_playhead_visible(start, duration, true);
        self.schedule_frame_now(cx);
    }

    pub(crate) fn step_frame(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.transport_duration() == 0 {
            return;
        }
        if self.subtitle_style.playing {
            self.stop_preview();
        }
        let step = frame_step_ms(self.subtitle_style.video.as_ref().and_then(|v| v.fps)) as i64;
        self.seek_by_ms(if forward { step } else { -step }, window, cx);
        if self.preview_fullscreen() {
            self.bump_fullscreen_hud(cx);
        }
    }

    pub(crate) fn shuttle_pause(&mut self, cx: &mut Context<Self>) {
        if self.subtitle_style.playing {
            self.stop_preview();
            self.schedule_frame(cx);
            cx.notify();
        }
        if self.preview_fullscreen() {
            self.bump_fullscreen_hud(cx);
        }
    }

    pub(crate) fn shuttle_forward(&mut self, cx: &mut Context<Self>) {
        if self.transport_duration() == 0 {
            return;
        }
        if self.subtitle_style.playing {
            self.step_playback_speed_by(true, cx);
        } else {
            self.toggle_play(cx);
        }
    }

    pub(crate) fn shuttle_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.transport_duration() == 0 {
            return;
        }
        if self.subtitle_style.playing && self.subtitle_style.audio.speed() > 1.0 + 1e-4 {
            self.step_playback_speed_by(false, cx);
        } else {
            self.seek_by_ms(-1_000, window, cx);
            if self.preview_fullscreen() {
                self.bump_fullscreen_hud(cx);
            }
        }
    }

    pub(crate) fn step_playback_speed_by(&mut self, faster: bool, cx: &mut Context<Self>) {
        let speed =
            super::subtitle_audio::step_playback_speed(self.subtitle_style.audio.speed(), faster);
        self.set_playback_speed(speed, cx);
    }

    pub(crate) fn step_playback_volume_by(&mut self, delta: f32, cx: &mut Context<Self>) {
        self.set_playback_volume(self.subtitle_style.audio.volume() + delta, cx);
        if self.preview_fullscreen() {
            self.bump_fullscreen_hud(cx);
        }
    }

    pub(crate) fn subtitle_text_input_focused(&self, window: &mut Window, cx: &mut App) -> bool {
        self.subtitle_edit.is_some()
            || self.subtitle_find_input_focused(window, cx)
            || self
                .subtitle_offset_input
                .as_ref()
                .is_some_and(|input| input.read(cx).focus_handle(cx).is_focused(window))
            || self
                .subtitle_style
                .controls()
                .is_some_and(|c| c.text_input_focused(window, cx))
            || window.has_active_dialog(cx)
    }

    /// 检查器里某个控件（不是检查器容器本身）正拿着键盘。
    pub(crate) fn inspector_control_owns_focus(&self, window: &Window, cx: &App) -> bool {
        self.subtitle_style.controls().is_some_and(|controls| {
            controls.focus.contains_focused(window, cx) && !controls.focus.is_focused(window)
        })
    }

    /// 播放键的归属：字幕列表、预览或走带条。文本输入、对话框、
    /// 检查器里的具体控件都不算。
    pub(crate) fn player_surface_owns_keys(&self, window: &mut Window, cx: &mut App) -> bool {
        if self.subtitle_text_input_focused(window, cx)
            || self.inspector_control_owns_focus(window, cx)
        {
            return false;
        }
        self.subtitle_focus.is_focused(window) || self.subtitle_focus.contains_focused(window, cx)
    }

    pub(crate) fn handle_player_key(
        &mut self,
        keystroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.subtitle_text_input_focused(window, cx) {
            return false;
        }
        let platform = ShortcutPlatform::current();
        let matched = {
            let overrides = &self.settings().keybindings;
            let scopes: &[ShortcutScope] = if self.preview_fullscreen() {
                &[ShortcutScope::Fullscreen, ShortcutScope::Player]
            } else {
                &[ShortcutScope::Player]
            };
            keymap::match_command(keystroke, scopes, false, overrides, platform)
        };
        let Some(spec) = matched else {
            return false;
        };
        // 播放键只归播放面。检查器里真正聚焦的滑条、开关、按钮要自己收键；
        // 刚打开检查器时焦点在容器上，仍算播放面，空格继续播放。
        if !self.player_surface_owns_keys(window, cx) {
            return false;
        }
        // 部分操作已刷新浮层，避免一次按键启动两次隐藏计时。
        let hud_gen = self.subtitle_style.fullscreen_hud_gen;
        let handled = match spec.handler {
            ShortcutHandler::TogglePlay => {
                self.toggle_play(cx);
                true
            }
            ShortcutHandler::SeekBack => {
                self.seek_by_ms(-1_000, window, cx);
                true
            }
            ShortcutHandler::SeekForward => {
                self.seek_by_ms(1_000, window, cx);
                true
            }
            ShortcutHandler::SeekBack5 => {
                self.seek_by_ms(-5_000, window, cx);
                true
            }
            ShortcutHandler::SeekForward5 => {
                self.seek_by_ms(5_000, window, cx);
                true
            }
            ShortcutHandler::FramePrev => {
                self.step_frame(false, window, cx);
                true
            }
            ShortcutHandler::FrameNext => {
                self.step_frame(true, window, cx);
                true
            }
            ShortcutHandler::ShuttleBack => {
                self.shuttle_back(window, cx);
                true
            }
            ShortcutHandler::ShuttlePause => {
                self.shuttle_pause(cx);
                true
            }
            ShortcutHandler::ShuttleForward => {
                self.shuttle_forward(cx);
                true
            }
            ShortcutHandler::SpeedDown => {
                self.step_playback_speed_by(false, cx);
                true
            }
            ShortcutHandler::SpeedUp => {
                self.step_playback_speed_by(true, cx);
                true
            }
            ShortcutHandler::ToggleMute => {
                self.toggle_playback_mute(cx);
                true
            }
            ShortcutHandler::ToggleLoopCue => {
                self.toggle_loop_cue(cx);
                true
            }
            ShortcutHandler::ToggleFullscreen => {
                self.toggle_preview_fullscreen(window, cx);
                true
            }
            ShortcutHandler::VolumeUp => {
                self.step_playback_volume_by(0.1, cx);
                true
            }
            ShortcutHandler::VolumeDown => {
                self.step_playback_volume_by(-0.1, cx);
                true
            }
            ShortcutHandler::ReplayCue => self.replay_current_cue(window, cx),
            _ => false,
        };
        if !handled {
            return false;
        }
        if self.preview_fullscreen() && hud_gen == self.subtitle_style.fullscreen_hud_gen {
            self.bump_fullscreen_hud(cx);
        }
        true
    }

    pub(crate) fn toggle_speed_popover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.transport_duration() == 0 {
            self.subtitle_style.speed_popover_open = false;
            return;
        }
        if self.subtitle_style.speed_popover_open {
            self.close_speed_popover(true, window, cx);
            return;
        }
        if !self.commit_and_focus_subtitles(window, cx) {
            return;
        }
        self.subtitle_style.speed_popover_open = true;
        if self.preview_fullscreen() {
            self.bump_fullscreen_hud(cx);
        }
        cx.notify();
    }

    pub(crate) fn close_speed_popover(
        &mut self,
        focus_subtitles: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.subtitle_style.speed_popover_open {
            return;
        }
        self.subtitle_style.speed_popover_open = false;
        if focus_subtitles {
            self.subtitle_focus.focus(window, cx);
        }
        if self.preview_fullscreen() {
            self.bump_fullscreen_hud(cx);
        }
        cx.notify();
    }

    pub(crate) fn pick_playback_speed(
        &mut self,
        speed: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.subtitle_style.speed_popover_open = false;
        self.set_playback_speed(speed, cx);
        self.subtitle_focus.focus(window, cx);
    }

    pub(crate) fn set_playback_speed(&mut self, speed: f32, cx: &mut Context<Self>) {
        self.subtitle_style.audio.set_speed(speed);
        if self.preview_fullscreen() {
            self.bump_fullscreen_hud(cx);
        }
        cx.notify();
    }

    pub(crate) fn toggle_playback_mute(&mut self, cx: &mut Context<Self>) {
        self.subtitle_style.audio.toggle_muted();
        cx.notify();
    }

    pub(crate) fn set_playback_volume(&mut self, volume: f32, cx: &mut Context<Self>) {
        self.subtitle_style.audio.set_volume(volume);
        cx.notify();
    }

    pub(crate) fn toggle_play(&mut self, cx: &mut Context<Self>) {
        if self.subtitle_style.playing {
            self.stop_preview();
            self.schedule_frame(cx);
            cx.notify();
            return;
        }
        let end = self.transport_duration();
        if end == 0 {
            return;
        }
        let entry = self.loop_entry();
        let state = &mut self.subtitle_style;
        state.selection_playback = None;
        if let Some(start) = entry {
            state.position_ms = start;
            state.timeline.ensure_playhead_visible(start, end, true);
        } else if state.position_ms >= end {
            state.position_ms = 0;
        }
        state.suppress_karaoke = false;
        state.playing = true;
        state.play_gen = state.play_gen.wrapping_add(1);
        let generation = state.play_gen;
        state.audio.play(state.position_ms);
        if self.preview_fullscreen() {
            self.bump_fullscreen_hud(cx);
        }
        self.schedule_frame_now(cx);
        let app = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let mut last = std::time::Instant::now();
            let mut active = None;
            loop {
                cx.background_executor().timer(PLAY_TICK).await;
                let elapsed = last.elapsed().as_secs_f64() * 1000.;
                last = std::time::Instant::now();
                let keep = app
                    .update(cx, |this, cx| {
                        if this.subtitle_style.play_gen != generation {
                            return false;
                        }
                        if this.screen != crate::ui::Screen::SubtitleEdit {
                            this.stop_preview();
                            return false;
                        }
                        let end = this.transport_duration();
                        let state = &mut this.subtitle_style;
                        let now = state
                            .audio
                            .position_ms()
                            .filter(|ms| {
                                !state.audio.failed()
                                    && !state
                                        .audio
                                        .duration_ms()
                                        .is_some_and(|len| *ms >= len && len < end)
                            })
                            .unwrap_or_else(|| {
                                state.position_ms.saturating_add(
                                    (elapsed * f64::from(state.audio.speed())).round() as u64,
                                )
                            })
                            .min(end);
                        if this.wrap_preview_tick(now, end, cx) {
                            cx.notify();
                            return true;
                        }
                        let state = &mut this.subtitle_style;
                        state.suppress_karaoke = false;
                        state.position_ms = now;
                        if state.scrub.is_none() {
                            state.timeline.ensure_playhead_visible(now, end, true);
                        }
                        // 跟随音频时钟，落后时只显示最新一帧，避免积压。
                        if let Some(stream) = &mut state.stream {
                            match stream.poll_frame_for(now) {
                                PollFrame::Ready(frame) => {
                                    if let Some(old) = state.frame_image.replace(frame.image) {
                                        cx.drop_image(old, None);
                                    }
                                    state.frame_error = false;
                                }
                                PollFrame::Pending => {}
                                PollFrame::Closed => {
                                    state.frame_error = !stream.received_any;
                                    state.stream = None;
                                }
                            }
                        }
                        let current = this.subtitle.as_ref().and_then(|s| {
                            s.doc
                                .cues()
                                .iter()
                                .position(|c| c.start_ms <= now && now < c.end_ms)
                        });
                        if current != active && this.subtitle_edit.is_none() {
                            if let Some(ix) = current {
                                this.subtitle_scroll
                                    .scroll_to_item(ix, ScrollStrategy::Center);
                            }
                            active = current;
                        }
                        if now >= end {
                            this.stop_preview();
                        }
                        cx.notify();
                        now < end
                    })
                    .unwrap_or(false);
                if !keep {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    // ---- 时间轴视口（与播放头解耦） ----

    pub(crate) fn timeline_zoom_step(&mut self, zoom_in: bool, cx: &mut Context<Self>) {
        let duration = self.transport_duration();
        let playhead = self.subtitle_style.position_ms;
        if self
            .subtitle_style
            .timeline
            .zoom_step(zoom_in, playhead, duration)
        {
            cx.notify();
        }
    }

    pub(crate) fn timeline_zoom_at(
        &mut self,
        anchor_fraction: f32,
        factor: f64,
        cx: &mut Context<Self>,
    ) {
        let duration = self.transport_duration();
        if self
            .subtitle_style
            .timeline
            .zoom_around(anchor_fraction, factor, duration)
        {
            cx.notify();
        }
    }

    pub(crate) fn timeline_pan_by_ms(&mut self, delta_ms: i64, cx: &mut Context<Self>) {
        let duration = self.transport_duration();
        if self.subtitle_style.timeline.pan_by_ms(delta_ms, duration) {
            if self.subtitle_style.playing {
                self.subtitle_style.timeline.follow_playhead = false;
            }
            cx.notify();
        }
    }

    /// 平移到绝对起点并关闭播放跟随；返回视口是否变化，由调用方按帧合并重绘。
    pub(crate) fn timeline_pan_to_start_ms(&mut self, start_ms: u64) -> bool {
        let duration = self.transport_duration();
        let changed = self
            .subtitle_style
            .timeline
            .pan_to_start_ms(start_ms, duration);
        if changed && self.subtitle_style.playing {
            self.subtitle_style.timeline.follow_playhead = false;
        }
        changed
    }

    pub(crate) fn toggle_timeline_follow(&mut self, cx: &mut Context<Self>) {
        let follow = &mut self.subtitle_style.timeline.follow_playhead;
        *follow = !*follow;
        if *follow {
            let dur = self.transport_duration();
            let pos = self.subtitle_style.position_ms;
            self.subtitle_style
                .timeline
                .ensure_playhead_visible(pos, dur, false);
        }
        cx.notify();
    }

    /// 磁吸开关：切页面/切文件不重置（见 `TimelineViewport::reset`）。
    pub(crate) fn toggle_timeline_snap(&mut self, cx: &mut Context<Self>) {
        let snap = &mut self.subtitle_style.timeline.snap_enabled;
        *snap = !*snap;
        cx.notify();
    }

    pub(crate) fn begin_wave_resize(
        &mut self,
        anchor_y: f32,
        anchor_height_px: f32,
        cx: &mut Context<Self>,
    ) {
        self.subtitle_style.timeline.pan_drag = None;
        self.subtitle_style.timeline.cue_drag = None;
        self.subtitle_style.timeline.middle_drag = None;
        self.subtitle_style.scrub = None;
        self.subtitle_style.drag_group.clear();
        self.subtitle_style.timeline.wave_resize_drag = Some(WaveResizeDragState {
            anchor_y,
            anchor_height_px,
        });
        cx.notify();
    }

    pub(crate) fn update_wave_resize(&mut self, pointer_y: f32, viewport_h: f32) -> bool {
        let Some(drag) = self.subtitle_style.timeline.wave_resize_drag else {
            return false;
        };
        let next = crate::app::subtitle_timeline::TimelineViewport::wave_resize_target_px(
            drag.anchor_height_px,
            pointer_y - drag.anchor_y,
            viewport_h,
        );
        let changed = self
            .subtitle_style
            .timeline
            .waveform_height_px
            .is_none_or(|prev| (prev - next).abs() >= 0.5);
        self.subtitle_style.timeline.waveform_height_px = Some(next);
        changed
    }

    pub(crate) fn finish_wave_resize(&mut self, cx: &mut Context<Self>) {
        if self
            .subtitle_style
            .timeline
            .wave_resize_drag
            .take()
            .is_some()
        {
            cx.notify();
        }
    }

    pub(crate) fn reset_waveform_height(&mut self, cx: &mut Context<Self>) {
        self.subtitle_style.timeline.wave_resize_drag = None;
        if self
            .subtitle_style
            .timeline
            .waveform_height_px
            .take()
            .is_some()
        {
            cx.notify();
        }
    }

    pub(crate) fn begin_middle_drag(
        &mut self,
        anchor_x: f32,
        anchor_y: f32,
        anchor_fraction: f32,
        track_width: f32,
        cx: &mut Context<Self>,
    ) {
        let duration = self.transport_duration();
        if duration == 0 {
            return;
        }
        let span = self.subtitle_style.timeline.resolved_span(duration);
        self.subtitle_style.timeline.pan_drag = None;
        self.subtitle_style.timeline.cue_drag = None;
        self.subtitle_style.timeline.wave_resize_drag = None;
        self.subtitle_style.scrub = None;
        self.subtitle_style.drag_group.clear();
        self.subtitle_style.timeline.middle_drag = Some(MiddleDragState {
            anchor_x,
            anchor_y,
            anchor_start_ms: span.from,
            anchor_len_ms: span.len,
            anchor_fraction: anchor_fraction.clamp(0.0, 1.0),
            track_width: track_width.max(1.0),
            axis: None,
        });
        cx.notify();
    }

    pub(crate) fn update_middle_drag(
        &mut self,
        pointer_x: f32,
        pointer_y: f32,
        track_width: f32,
    ) -> bool {
        let duration = self.transport_duration();
        let (changed, panned) = self.subtitle_style.timeline.apply_middle_drag(
            pointer_x,
            pointer_y,
            track_width,
            duration,
        );
        if panned && self.subtitle_style.playing {
            self.subtitle_style.timeline.follow_playhead = false;
        }
        changed
    }

    pub(crate) fn finish_middle_drag(&mut self, cx: &mut Context<Self>) {
        if self.subtitle_style.timeline.middle_drag.take().is_some() {
            cx.notify();
        }
    }

    /// 开始一次字幕块拖拽：先提交行内编辑（原输入不合法则拒绝启动），
    /// 抓下原始时间作为唯一基准；过程态只住在 `timeline.cue_drag`。
    pub(crate) fn begin_cue_drag(
        &mut self,
        ix: usize,
        kind: CueDragKind,
        anchor_x: f32,
        cx: &mut Context<Self>,
    ) {
        self.commit_subtitle_edit(cx);
        if self.subtitle_edit.is_some() {
            return;
        }
        let Some(cue) = self
            .subtitle
            .as_ref()
            .and_then(|state| state.doc.get(ix))
            .cloned()
        else {
            return;
        };
        self.subtitle_style.timeline.pan_drag = None;
        let group = if kind == CueDragKind::Move
            && self
                .subtitle
                .as_ref()
                .is_some_and(|state| state.selection_count() >= 2 && state.is_selected(ix))
        {
            self.subtitle
                .as_ref()
                .map(|state| state.selected_indices())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        self.subtitle_style.drag_group = group;
        self.subtitle_style.timeline.cue_drag = Some(CueDragState {
            ix,
            kind,
            anchor_x,
            orig_start_ms: cue.start_ms,
            orig_end_ms: cue.end_ms,
            preview_start_ms: cue.start_ms,
            preview_end_ms: cue.end_ms,
            moved: false,
            snap: None,
            group_delta_ms: 0,
        });
        cx.notify();
    }

    /// 拖拽过程中更新预览：Move 有 3px 死区（短点击留给 `finish_cue_drag`），
    /// 修边 1px 即进入；一旦进入 moved 就走纯函数重算预览与磁吸命中。
    /// 只改过程态，不在这里 `notify`：调用方按帧合并重绘，每个指针事件都写进最新预览。
    /// 返回预览、磁吸或是否越过死区相对上一状态有变化。
    pub(crate) fn update_cue_drag(
        &mut self,
        pointer_x: f32,
        track_width: f32,
        bypass_snap: bool,
    ) -> bool {
        let Some(mut drag) = self.subtitle_style.timeline.cue_drag else {
            return false;
        };
        let before = drag;
        let dx_px = pointer_x - drag.anchor_x;
        if !drag.moved {
            let deadzone = if drag.kind == CueDragKind::Move {
                3.0
            } else {
                1.0
            };
            if dx_px.abs() < deadzone {
                return false;
            }
            drag.moved = true;
        }
        let span = self
            .subtitle_style
            .timeline
            .resolved_span(self.transport_duration());
        let duration_ms = self.transport_duration();
        let snap_enabled = self.subtitle_style.timeline.snap_enabled;
        let playhead_ms = self.subtitle_style.position_ms;
        let delta_ms =
            (dx_px as f64 / track_width.max(1.0) as f64 * span.len as f64).round() as i64;
        let threshold_ms = snap_threshold_ms(span, track_width);
        let cues = self.subtitle.as_ref().map(|s| s.doc.cues()).unwrap_or(&[]);
        if drag.kind == CueDragKind::Move && !self.subtitle_style.drag_group.is_empty() {
            let applied = oneasr_core::subtitle::finished::FinishedDoc::clamp_group_shift(
                cues,
                &self.subtitle_style.drag_group,
                delta_ms,
            );
            let (start, end) = if applied >= 0 {
                (
                    drag.orig_start_ms.saturating_add(applied as u64),
                    drag.orig_end_ms.saturating_add(applied as u64),
                )
            } else {
                (
                    drag.orig_start_ms.saturating_sub(applied.unsigned_abs()),
                    drag.orig_end_ms.saturating_sub(applied.unsigned_abs()),
                )
            };
            drag.preview_start_ms = start;
            drag.preview_end_ms = end;
            drag.group_delta_ms = applied;
            drag.snap = None;
            let changed = drag != before;
            self.subtitle_style.timeline.cue_drag = Some(drag);
            return changed;
        }
        let boundaries = if bypass_snap || !snap_enabled {
            Vec::new()
        } else {
            // 按本次位移后的目标区间（而非上一帧旧预览）加磁吸半径查询语音边界，
            // 快速拖动或大视口宽阈值下都不会漏检。
            let shifted = |base: u64| {
                if delta_ms >= 0 {
                    base.saturating_add(delta_ms as u64)
                } else {
                    base.saturating_sub(delta_ms.unsigned_abs())
                }
            };
            let (raw_lo, raw_hi) = match drag.kind {
                CueDragKind::Move => (shifted(drag.orig_start_ms), shifted(drag.orig_end_ms)),
                CueDragKind::TrimStart => {
                    let s = shifted(drag.orig_start_ms);
                    (s, s)
                }
                CueDragKind::TrimEnd => {
                    let e = shifted(drag.orig_end_ms);
                    (e, e)
                }
            };
            let pad = threshold_ms.max(200);
            let from = raw_lo.saturating_sub(pad);
            let to = raw_hi.saturating_add(pad);
            self.subtitle_style
                .audio
                .waveform()
                .speech_boundaries_in(from, to)
        };
        let (start, end, snap) = solve_cue_drag(CueDragSolveParams {
            drag: &drag,
            delta_ms,
            cues,
            duration_ms,
            playhead_ms,
            threshold_ms,
            speech_boundaries: &boundaries,
            allow_snap: !bypass_snap && snap_enabled,
        });
        drag.preview_start_ms = start;
        drag.preview_end_ms = end;
        drag.snap = snap;
        let changed = drag != before;
        self.subtitle_style.timeline.cue_drag = Some(drag);
        changed
    }

    /// 松手：短点击走既有选中+seek；真实拖拽只提交一次 `set_times`，
    /// 保证一次 `Ctrl+Z` 撤销整次操作（预览态从不进撤销栈）。
    pub(crate) fn finish_cue_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(drag) = self.subtitle_style.timeline.cue_drag.take() else {
            return false;
        };
        let group = std::mem::take(&mut self.subtitle_style.drag_group);
        if drag.kind == CueDragKind::Move && !drag.moved {
            self.commit_subtitle_edit(cx);
            if self.subtitle_edit.is_some() {
                cx.notify();
                return true;
            }
            self.select_subtitle_cue(drag.ix, cx);
            self.subtitle_scroll
                .scroll_to_item(drag.ix, ScrollStrategy::Center);
            self.seek_to_cue_selection(drag.orig_start_ms as i64, window, cx);
            cx.notify();
            return true;
        }
        if !group.is_empty() {
            let valid = self.subtitle.as_ref().is_some_and(|state| {
                state.doc.get(drag.ix).is_some_and(|cue| {
                    cue.start_ms == drag.orig_start_ms && cue.end_ms == drag.orig_end_ms
                })
            });
            if valid && drag.group_delta_ms != 0 {
                let before: Vec<(usize, oneasr_core::Cue)> = self
                    .subtitle
                    .as_ref()
                    .map(|state| {
                        group
                            .iter()
                            .filter_map(|&ix| state.doc.get(ix).map(|c| (ix, c.clone())))
                            .collect()
                    })
                    .unwrap_or_default();
                if let Some(state) = self.subtitle.as_mut() {
                    let _ = state.doc.shift_times(&group, drag.group_delta_ms);
                    state.refresh_measurement();
                }
                self.remap_karaoke_times(&before);
                self.sync_style_from_doc(cx);
                self.clamp_playhead_to_duration();
            }
            cx.notify();
            return true;
        }
        let unchanged =
            drag.preview_start_ms == drag.orig_start_ms && drag.preview_end_ms == drag.orig_end_ms;
        if !unchanged {
            let valid = self.subtitle.as_ref().is_some_and(|state| {
                state.doc.get(drag.ix).is_some_and(|cue| {
                    cue.start_ms == drag.orig_start_ms && cue.end_ms == drag.orig_end_ms
                })
            });
            if valid {
                let before = self
                    .subtitle
                    .as_ref()
                    .and_then(|state| state.doc.get(drag.ix).cloned())
                    .map(|c| (drag.ix, c));
                if let Some(state) = self.subtitle.as_mut() {
                    let _ =
                        state
                            .doc
                            .set_times(drag.ix, drag.preview_start_ms, drag.preview_end_ms);
                    state.refresh_measurement();
                    state.select_single(drag.ix);
                }
                if let Some(before) = before {
                    self.remap_karaoke_times(&[before]);
                }
                self.sync_style_from_doc(cx);
                self.clamp_playhead_to_duration();
            }
        }
        cx.notify();
        true
    }

    /// Esc 取消：直接丢弃预览态，文档与撤销栈丝毫不动。
    pub(crate) fn cancel_cue_drag(&mut self, cx: &mut Context<Self>) {
        self.subtitle_style.drag_group.clear();
        if self.subtitle_style.timeline.cue_drag.take().is_some() {
            cx.notify();
        }
    }

    // ---- 预览帧（异步、防过期） ----

    /// 媒体或拖动位置变了就调这里：编号 +1 后延迟发抽帧，过期编号自然被丢。
    /// 播放中用短防抖且**保留旧 stream 继续播**（`request_frame` 换流时才
    /// 丢旧接收端）：连拖滑块不再每次变化都起一个新 ffmpeg 进程；定位与
    /// 开播走 `schedule_frame_now` 立即换帧，不吃这个延迟。
    pub(crate) fn schedule_frame(&mut self, cx: &mut Context<Self>) {
        self.subtitle_style.frame_gen = self.subtitle_style.frame_gen.wrapping_add(1);
        let frame_gen = self.subtitle_style.frame_gen;
        self.subtitle_style.frame_loading = false;
        if self.subtitle_style.video.is_none() || self.subtitle_style.audio_only() {
            self.subtitle_style.stream = None;
            return;
        }
        let (delay, keep_stream) = if self.subtitle_style.playing {
            (PLAYING_FRAME_DEBOUNCE, true)
        } else {
            (FRAME_DEBOUNCE, false)
        };
        if !keep_stream {
            self.subtitle_style.stream = None;
        }
        let app = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            cx.background_executor().timer(delay).await;
            let _ = app.update(cx, |this, cx| this.request_frame(frame_gen, cx));
        })
        .detach();
    }

    /// 立即换帧（定位跳转、开播）：编号 +1 后直接起流/抽帧，不走防抖。
    fn schedule_frame_now(&mut self, cx: &mut Context<Self>) {
        self.subtitle_style.frame_gen = self.subtitle_style.frame_gen.wrapping_add(1);
        let frame_gen = self.subtitle_style.frame_gen;
        self.subtitle_style.frame_loading = false;
        self.subtitle_style.stream = None;
        if self.subtitle_style.video.is_none() || self.subtitle_style.audio_only() {
            return;
        }
        self.request_frame(frame_gen, cx);
    }

    fn request_frame(&mut self, frame_gen: u64, cx: &mut Context<Self>) {
        if frame_gen != self.subtitle_style.frame_gen {
            return;
        }
        let Some(ffmpeg) = self.subtitle_style.ffmpeg_path.clone() else {
            return;
        };
        let Some(caps) = self.burn_caps() else {
            return;
        };
        let Some(link) = self.subtitle_style.video.as_ref() else {
            return;
        };
        let dimensions = link.dimensions;
        let video = link.path.clone();
        let width = self.subtitle_style.preview_max_width;
        let Some(transport) = preferred_frame_transport(caps, dimensions.is_some()) else {
            self.subtitle_style.frame_error = true;
            cx.notify();
            return;
        };
        if self.subtitle_style.playing {
            let encoded = clean_video_stream(
                ffmpeg,
                video,
                self.subtitle_style.position_ms,
                dimensions,
                width,
                DEFAULT_PREVIEW_FPS,
                transport,
            );
            let renderer = cx.svg_renderer();
            let (tx, receiver) = std::sync::mpsc::sync_channel(2);
            std::thread::spawn(move || {
                for decoded in encoded {
                    let Some(frame) = decoded_frame_to_render_image(decoded, &renderer) else {
                        break;
                    };
                    if tx.send(frame).is_err() {
                        break;
                    }
                }
            });
            self.subtitle_style.stream = Some(VideoFrameStream::new(receiver));
            return;
        }
        let at_sec = frame_extract_ms(self.subtitle_style.position_ms, link.duration_sec, link.fps)
            as f64
            / 1_000.0;
        self.subtitle_style.frame_loading = true;
        self.subtitle_style.frame_error = false;
        let tx = self.tx.clone();
        cx.background_executor()
            .spawn(async move {
                let result = extract_clean_frame(
                    &ffmpeg,
                    &video,
                    at_sec,
                    dimensions,
                    width,
                    transport,
                    &|| false,
                )
                .map_err(|err| match err {
                    BurnError::Cancelled => "cancelled".to_string(),
                    BurnError::Failed(msg) | BurnError::Io(msg) => msg,
                });
                let _ = tx.send(Msg::StyleFrame {
                    frame_gen,
                    frame: result,
                });
            })
            .detach();
        cx.notify();
    }

    pub(crate) fn on_style_frame(
        &mut self,
        frame_gen: u64,
        frame: Result<DecodedVideoFrame, String>,
        cx: &mut Context<Self>,
    ) {
        if frame_gen != self.subtitle_style.frame_gen {
            return;
        }
        self.subtitle_style.frame_loading = false;
        match frame
            .ok()
            .and_then(|f| decoded_frame_to_render_image(f, &cx.svg_renderer()))
        {
            Some(frame) => {
                let image = frame.image;
                if let Some(old) = self.subtitle_style.frame_image.replace(image) {
                    cx.drop_image(old, None);
                }
                self.subtitle_style.frame_error = false;
            }
            None => {
                self.subtitle_style.frame_error = true;
            }
        }
        cx.notify();
    }

    // ---- 压制与 styled ASS 导出 ----

    pub(crate) fn pick_burn_output(&mut self, cx: &mut Context<Self>) {
        if self.picking || self.subtitle_style.burn.is_some() {
            return;
        }
        // 压制用的是文档快照：落盘选择前必须先把正在编辑的行提交，
        // 提交失败（坏时间）保持编辑态并直接拦下，不压未提交的旧内容。
        self.commit_subtitle_edit(cx);
        if self.subtitle_edit.is_some() {
            return;
        }
        let Some(video) = self.subtitle_style.video.as_ref() else {
            self.notice = Some(Notice::warn(t(L::SE_BURN_NO_VIDEO)));
            cx.notify();
            return;
        };
        let name = burn_output_name(&video.path);
        self.picking = true;
        self.apply_effects(AppEffects::command(AppCommand::PickBurnOutput { name }), cx);
    }

    pub(crate) fn cancel_burn(&mut self, cx: &mut Context<Self>) {
        if let Some(run) = self.subtitle_style.burn.as_ref() {
            run.cancel.store(true, Ordering::Relaxed);
        }
        cx.notify();
    }

    pub(crate) fn install_burn_run(
        &mut self,
        job_id: u64,
        output: PathBuf,
        cancel: Arc<AtomicBool>,
    ) {
        self.subtitle_style.burn = Some(BurnRun::new(job_id, output, cancel));
        // 导出面板与取消按钮在检查器最底部，开始导出时一次滚到底避免落在视口折线外。
        self.subtitle_style.scroll.scroll_to_bottom();
    }

    pub(crate) fn burn_output_picked(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        self.picking = false;
        let Some(output) = path else {
            cx.notify();
            return;
        };
        // 回调同样先提交再快照：选路径期间又改了字幕也不能压旧内容；
        // 提交失败保持编辑态拦下（与 pick_burn_output 同一口径）。
        self.commit_subtitle_edit(cx);
        if self.subtitle_edit.is_some() {
            return;
        }
        let Some((video, duration_sec)) = self
            .subtitle_style
            .video
            .as_ref()
            .map(|v| (v.path.clone(), v.duration_sec))
        else {
            self.notice = Some(Notice::warn(t(L::SE_BURN_NO_VIDEO)));
            cx.notify();
            return;
        };
        // 写新路径、禁覆盖源媒体在 core 里挡死（纯函数，单测钉着）。
        if let Err(code) = oneasr_core::subtitle::burn::validate_burn_output(&video, &output) {
            self.notice = Some(Notice::error(i18n::se_burn_code(code)));
            cx.notify();
            return;
        }
        let Some(ffmpeg) = self.subtitle_style.ffmpeg_path.clone() else {
            self.notice = Some(Notice::error(t(L::SE_FFMPEG_MISSING)));
            cx.notify();
            return;
        };
        // 选中的视频组件压制能力不足时在这里明确拦下（无 H.264 编码器只挡硬压，
        // 普通预览照常），不把半路映射的失败留给子进程报错。
        let Some(caps) = self.burn_caps().filter(|caps| caps.ready()) else {
            let reason = self.burn_block_reason().unwrap_or(t(L::SE_FFMPEG_MISSING));
            self.notice = Some(Notice::error(reason));
            cx.notify();
            return;
        };
        let cues = self.style_cues_snapshot();
        if cues.iter().all(|cue| cue.text.trim().is_empty()) {
            self.notice = Some(Notice::warn(t(L::SE_BURN_NO_CUES)));
            cx.notify();
            return;
        }
        let ass_text = self.styled_ass_with_karaoke(&cues);
        let fonts_dir = {
            let dir = self.subtitle_style.fonts_dir.clone();
            dir.is_dir().then_some(dir)
        };
        let cancel = Arc::new(AtomicBool::new(false));
        self.subtitle_style.next_burn_job_id = self.subtitle_style.next_burn_job_id.wrapping_add(1);
        let job_id = self.subtitle_style.next_burn_job_id;
        self.install_burn_run(job_id, output.clone(), cancel.clone());
        let tx = self.tx.clone();
        cx.background_executor()
            .spawn(async move {
                let cancelled_flag = cancel.clone();
                let mut last_emit: Option<(Instant, BurnPhase, BurnEncoder, Option<f32>)> = None;
                let tx_progress = tx.clone();
                let mut on_progress = |progress: BurnProgress| {
                    let now = Instant::now();
                    let should_emit = match last_emit {
                        None => true,
                        Some((prev_at, prev_phase, prev_enc, prev_frac)) => {
                            prev_phase != progress.phase
                                || prev_enc != progress.encoder
                                || now.saturating_duration_since(prev_at)
                                    >= Duration::from_millis(150)
                                || match (prev_frac, progress.fraction) {
                                    (Some(a), Some(b)) => (b - a).abs() >= 0.005,
                                    (a, b) => a.is_some() != b.is_some(),
                                }
                        }
                    };
                    if should_emit {
                        last_emit =
                            Some((now, progress.phase, progress.encoder, progress.fraction));
                        let _ = tx_progress.send(Msg::StyleBurnProgress { job_id, progress });
                    }
                };
                let result = oneasr_core::subtitle::burn::burn_mp4_with_options(
                    &ffmpeg,
                    caps,
                    &video,
                    &ass_text,
                    BurnOutputMode::Manual(&output),
                    fonts_dir.as_deref(),
                    duration_sec,
                    &move || cancelled_flag.load(Ordering::Relaxed),
                    &mut on_progress,
                )
                .map_err(|err| match err {
                    BurnError::Cancelled => "cancelled".to_string(),
                    BurnError::Failed(msg) | BurnError::Io(msg) => msg,
                });
                let _ = tx.send(Msg::StyleBurnDone {
                    job_id,
                    output: output.clone(),
                    result,
                });
            })
            .detach();
        cx.notify();
    }

    pub(crate) fn on_burn_progress(
        &mut self,
        job_id: u64,
        progress: BurnProgress,
        cx: &mut Context<Self>,
    ) {
        let Some(run) = self
            .subtitle_style
            .burn
            .as_mut()
            .filter(|run| run.job_id == job_id)
        else {
            return;
        };
        run.apply_progress(progress, Instant::now());
        cx.notify();
    }

    pub(crate) fn on_burn_done(
        &mut self,
        job_id: u64,
        output: PathBuf,
        result: Result<BurnOutcome, String>,
        cx: &mut Context<Self>,
    ) {
        if self
            .subtitle_style
            .burn
            .as_ref()
            .is_none_or(|run| run.job_id != job_id)
        {
            return;
        }
        let cancel_requested = self
            .subtitle_style
            .burn
            .as_ref()
            .is_some_and(|run| run.cancel.load(Ordering::Relaxed));
        self.subtitle_style.burn = None;
        match result {
            // 只有确认完成且本次未被请求取消的成功收尾才给「打开所在文件夹」；
            // 取消、失败与迟到的旧 job 回调一律不带打开目录入口。
            Ok(outcome) if !cancel_requested => {
                // 优先取发布产出的实际路径（`Manual` 下与请求路径一致），为空时退回请求路径。
                let actual = if outcome.output_path.as_os_str().is_empty() {
                    output
                } else {
                    outcome.output_path
                };
                self.notice = Some(Notice::ok_open_folder(t(L::SE_BURN_DONE), actual));
            }
            Ok(_) => {
                self.notice = Some(Notice::info(t(L::SE_BURN_CANCELLED)));
            }
            Err(msg) if msg == "cancelled" => {
                self.notice = Some(Notice::info(t(L::SE_BURN_CANCELLED)));
            }
            Err(msg) => {
                let code = i18n::se_burn_code(&msg);
                self.notice = Some(Notice::error(code).with_detail(msg));
            }
        }
        cx.notify();
    }

    /// 全局底栏压制进度入口点击：回到字幕编辑页、展开样式检查器并滚到压制进度区。
    pub(crate) fn jump_to_burn_progress(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.go_screen(crate::ui::Screen::SubtitleEdit, window, cx);
        if !self.subtitle_style.inspector_open {
            self.toggle_style_inspector(window, cx);
        }
        self.subtitle_style.scroll.scroll_to_bottom();
        cx.notify();
    }

    pub(crate) fn pick_styled_ass_export(&mut self, cx: &mut Context<Self>) {
        if self.picking || self.subtitle.is_none() {
            return;
        }
        self.commit_subtitle_edit(cx);
        if self.subtitle_edit.is_some() {
            self.picking = false;
            return;
        }
        self.picking = true;
        let stem = self
            .subtitle_state()
            .map(|state| state.title.clone())
            .and_then(|title| {
                Path::new(&title)
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
            })
            .filter(|stem| !stem.is_empty())
            .unwrap_or_else(|| "subtitles".to_string());
        self.apply_effects(
            AppEffects::command(AppCommand::PickStyledAssExport {
                name: format!("{stem}.ass"),
            }),
            cx,
        );
    }

    pub(crate) fn styled_ass_export_picked(
        &mut self,
        path: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        self.picking = false;
        let Some(path) = path else {
            cx.notify();
            return;
        };
        let cues = self.style_cues_snapshot();
        let text = self.styled_ass_with_karaoke(&cues);
        match oneasr_core::media::write_atomic(&path, text.as_bytes()) {
            Ok(()) => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string());
                self.notice = Some(Notice::ok(i18n::se_exported(&name)));
            }
            Err(err) => {
                self.notice = Some(Notice::error(err.to_string()));
            }
        }
        cx.notify();
    }

    /// 压制按钮能不能点、点不了时提示什么——判定集中一处，按钮与提示同源。
    pub(crate) fn burn_block_reason(&self) -> Option<&'static str> {
        if self.subtitle_style.burn.is_some() {
            return Some(t(L::SE_BURN_RUNNING));
        }
        if self.subtitle_style.video.is_none() || self.subtitle_style.audio_only() {
            return Some(t(L::SE_BURN_NO_VIDEO));
        }
        match self.subtitle_style.caps {
            CapsState::Unknown | CapsState::Checking => Some(t(L::SE_FFMPEG_CHECKING)),
            CapsState::Ready(caps) if !caps.has_ass_filter => Some(t(L::SE_FFMPEG_NO_ASS)),
            CapsState::Ready(caps) if !caps.has_any_h264_encoder() => Some(t(L::SE_FFMPEG_NO_X264)),
            CapsState::Ready(_) => None,
        }
    }
}

pub(crate) use oneasr_core::subtitle::burn::burn_output_name;

/// 给 UI 渲染用的控件只读借用口：渲染代码不该伸手进 app 结构体里翻实体。
impl SubtitleStyleState {
    pub(crate) fn controls(&self) -> Option<&StyleControls> {
        self.controls.as_ref()
    }
}

impl StyleControls {
    pub(crate) fn text_input_focused(&self, window: &Window, cx: &App) -> bool {
        [
            &self.font_input,
            &self.preset_name_input,
            &self.preset_rename_input,
        ]
        .iter()
        .any(|input| input.read(cx).focus_handle(cx).is_focused(window))
            || [
                &self.primary_picker,
                &self.karaoke_picker,
                &self.outline_picker,
                &self.shadow_picker,
                &self.background_picker,
            ]
            .iter()
            .any(|picker| {
                let picker = picker.read(cx);
                picker.is_open() || picker.focus_handle(cx).contains_focused(window, cx)
            })
    }

    pub(crate) fn preset_name_input(&self) -> &Entity<InputState> {
        &self.preset_name_input
    }
    pub(crate) fn preset_rename_input(&self) -> &Entity<InputState> {
        &self.preset_rename_input
    }

    pub(crate) fn slider(&self, kind: StyleSliderKind) -> &Entity<SliderState> {
        match kind {
            StyleSliderKind::FontSize => &self.font_size,
            StyleSliderKind::OutlineWidth => &self.outline_width,
            StyleSliderKind::Shadow => &self.shadow,
            StyleSliderKind::MarginH => &self.margin_h,
            StyleSliderKind::MarginV => &self.margin_v,
            StyleSliderKind::PaddingX => &self.padding_x,
            StyleSliderKind::PaddingY => &self.padding_y,
            StyleSliderKind::Radius => &self.radius,
            StyleSliderKind::Opacity => &self.opacity,
        }
    }

    pub(crate) fn picker(&self, kind: StyleColorKind) -> &Entity<ColorPickerState> {
        match kind {
            StyleColorKind::Primary => &self.primary_picker,
            StyleColorKind::Karaoke => &self.karaoke_picker,
            StyleColorKind::Outline => &self.outline_picker,
            StyleColorKind::Shadow => &self.shadow_picker,
            StyleColorKind::Background => &self.background_picker,
        }
    }

    pub(crate) fn font_input(&self) -> &Entity<InputState> {
        &self.font_input
    }
}

/// 删除自定义预设前的确认。库里没有这个 id 就不弹。
pub(crate) fn confirm_delete_user_preset(
    store: &UserStylePresetStore,
    id: &str,
) -> Option<crate::app::confirm::Confirm> {
    use crate::app::confirm::{Confirm, ConfirmKind};

    let preset = store.get(id)?;
    Some(Confirm {
        kind: ConfirmKind::DeleteUserPreset {
            id: preset.id.clone(),
        },
        title: crate::i18n::se_preset_delete_title(&preset.name),
        body: t(L::SE_PRESET_DELETE_BODY).to_owned(),
        primary: t(L::SE_PRESET_DELETE_OK).to_owned(),
        secondary: None,
        cancel: t(L::HISTORY_EXPORT_CANCEL).to_owned(),
        primary_danger: true,
        secondary_danger: false,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn fullscreen_hud_hotzone_matches_top_and_bottom_edges() {
        for (y, expected) in [
            (0., false),
            (40., false),
            (52., false),
            (53., false),
            (540., false),
            (1003., false),
            (1004., true),
            (1060., true),
            (1080., true),
            (f32::NAN, false),
            (f32::INFINITY, false),
        ] {
            assert_eq!(
                super::in_fullscreen_hud_hotzone(y, 1080.),
                expected,
                "y={y}"
            );
        }
        assert!(!super::in_fullscreen_hud_hotzone(10., 0.));
        assert!(!super::in_fullscreen_hud_hotzone(10., -100.));
        assert_eq!(
            super::fullscreen_hud_hide_delay(true),
            std::time::Duration::from_millis(1_200)
        );
        assert_eq!(
            super::fullscreen_hud_hide_delay(false),
            std::time::Duration::from_millis(2_200)
        );
    }

    #[test]
    fn frame_step_ms_computes_from_fps_with_fallback() {
        for (fps, ms) in [
            (1., 1000),
            (24., 42),
            (25., 40),
            (29.97, 33),
            (30., 33),
            (60., 17),
            (240., 4),
        ] {
            assert_eq!(super::frame_step_ms(Some(fps)), ms);
        }
        for fps in [
            None,
            Some(0.),
            Some(0.99),
            Some(241.),
            Some(f64::NAN),
            Some(f64::INFINITY),
        ] {
            assert_eq!(super::frame_step_ms(fps), 33);
        }
    }

    // 不要 `use super::*`：gpui_kit::* 里导出的 `test` 过程宏会遮蔽内置
    // #[test] 属性，展开直接无限递归（rustc 栈溢出）。显式列需要的项。
    use std::path::Path;

    use super::{
        FontGroup, FontGroupEntry, alpha_of_pct, burn_output_name, clamp_position,
        cue_coverage_runs, cue_ix_at, font_child_index_for_flat, font_match_score, format_clock,
        format_scrub_tip, format_transport_clock, frame_extract_ms, fullscreen_scrub_ms, hsla_of,
        neighbor_cue_start, opacity_pct, rgba_of,
    };
    use oneasr_core::subtitle::styled::Rgba8;

    #[test]
    fn delete_user_preset_confirm_is_danger_and_names_the_preset() {
        use crate::app::confirm::ConfirmKind;
        use crate::i18n::{L, t};
        use oneasr_core::subtitle::presets::UserStylePresetStore;
        use oneasr_core::subtitle::styled::AssStyle;

        let mut store = UserStylePresetStore::default();
        assert!(super::confirm_delete_user_preset(&store, "missing").is_none());
        let id = {
            let preset = store.add("夜场", AssStyle::default()).expect("preset");
            preset.id.clone()
        };
        let confirm = super::confirm_delete_user_preset(&store, &id).expect("confirm");
        assert_eq!(
            confirm.kind,
            ConfirmKind::DeleteUserPreset { id: id.clone() }
        );
        assert!(confirm.primary_danger);
        assert!(confirm.secondary.is_none());
        assert_eq!(confirm.title, crate::i18n::se_preset_delete_title("夜场"));
        assert_eq!(confirm.body, t(L::SE_PRESET_DELETE_BODY));
        assert_eq!(confirm.primary, t(L::SE_PRESET_DELETE_OK));
        assert_eq!(confirm.cancel, t(L::HISTORY_EXPORT_CANCEL));
    }

    #[test]
    fn fullscreen_scrub_ms_clamps_and_maps() {
        for (x, expected) in [
            (-5., 0),
            (10., 0),
            (60., 500),
            (110., 1000),
            (120., 1000),
            (f32::INFINITY, 0),
            (f32::NAN, 0),
        ] {
            assert_eq!(fullscreen_scrub_ms(x, 10., 100., 1000), expected, "x={x}");
        }
        for width in [0., -1., f32::NAN, f32::INFINITY] {
            assert_eq!(fullscreen_scrub_ms(60., 10., width, 1000), 0);
        }
        assert_eq!(fullscreen_scrub_ms(60., f32::NEG_INFINITY, 100., 1000), 0);
        assert_eq!(fullscreen_scrub_ms(60., 10., 100., 0), 0);
    }

    #[test]
    fn format_scrub_tip_switches_precision_and_hours() {
        assert_eq!(format_scrub_tip(4_500, false), "0:04");
        assert_eq!(format_scrub_tip(4_500, true), "0:04.500");
        assert_eq!(format_scrub_tip(283_509, false), "4:43");
        assert_eq!(format_scrub_tip(283_509, true), "4:43.509");
        assert_eq!(format_scrub_tip(3_661_042, false), "1:01:01");
        assert_eq!(format_scrub_tip(3_661_042, true), "1:01:01.042");
    }

    #[test]
    fn cue_coverage_runs_merges_adjacent_and_preserves_gaps() {
        let runs = cue_coverage_runs([(0, 1000), (1000, 2000), (8000, 9000)], 10_000, 10);
        assert_eq!(runs, vec![(0.0, 0.2), (0.8, 0.9)]);
        assert!(cue_coverage_runs([(0, 1000)], 0, 10).is_empty());
        assert!(cue_coverage_runs([], 10_000, 10).is_empty());
        // 极短有效字幕仍应落在至少 1 格里而不是彻底消失
        let tiny = cue_coverage_runs([(100, 105)], 100_000, 100);
        assert_eq!(tiny.len(), 1);
    }

    #[test]
    fn frame_extract_ms_clamps_before_video_end() {
        assert_eq!(frame_extract_ms(6_000, Some(6.0), Some(25.0)), 5_960);
        assert_eq!(frame_extract_ms(3_000, Some(6.0), Some(25.0)), 3_000);
        assert_eq!(frame_extract_ms(10, Some(0.01), Some(25.0)), 0);
        assert_eq!(frame_extract_ms(6_000, None, Some(25.0)), 6_000);
    }
    fn cue(start_ms: u64, end_ms: u64) -> oneasr_core::Cue {
        oneasr_core::Cue {
            index: 0,
            start_ms,
            end_ms,
            text: "x".into(),
        }
    }

    #[test]
    fn opacity_converts_both_ways() {
        assert_eq!(alpha_of_pct(0.0), 0);
        assert_eq!(alpha_of_pct(100.0), 255);
        assert_eq!(alpha_of_pct(50.0), 128);
        assert!((opacity_pct(128) - 50.2).abs() < 0.1);
        assert_eq!(alpha_of_pct(opacity_pct(179)), 179);
        // 越界钳制：滑块超 100 或负数不许溢出成别的字节。
        assert_eq!(alpha_of_pct(150.0), 255);
        assert_eq!(alpha_of_pct(-5.0), 0);
    }

    #[test]
    fn hsla_round_trip_keeps_rgb_and_alpha() {
        let rgba: Rgba8 = [0x11, 0x80, 0xF0, 0x99];
        assert_eq!(rgba_of(hsla_of(rgba)), rgba);
        let hsla = hsla_of([255, 255, 255, 255]);
        assert!((hsla.a - 1.0).abs() < 0.001);
        assert_eq!(rgba_of(hsla_of(WHITE_FOR_TEST)), WHITE_FOR_TEST);
    }
    const WHITE_FOR_TEST: Rgba8 = [0xFF, 0xFF, 0xFF, 0xFF];

    #[test]
    fn clamp_position_respects_duration() {
        assert_eq!(clamp_position(-100, Some(10.0)), 0);
        assert_eq!(clamp_position(5_000, Some(10.0)), 5_000);
        assert_eq!(clamp_position(99_000, Some(10.0)), 10_000);
        assert_eq!(clamp_position(99_000, None), 99_000);
        assert_eq!(
            clamp_position(99_000, Some(0.0)),
            99_000,
            "时长 0 按未知处理"
        );
    }

    #[test]
    fn cue_search_hits_containment_then_previous_then_first() {
        let cues = vec![cue(0, 1_000), cue(1_000, 3_000), cue(5_000, 6_000)];
        assert_eq!(cue_ix_at(&cues, 500), Some(0));
        assert_eq!(cue_ix_at(&cues, 2_500), Some(1));
        assert_eq!(cue_ix_at(&cues, 4_000), Some(1), "间隙里用上一条");
        assert_eq!(cue_ix_at(&cues, 9_000), Some(2));
        assert_eq!(cue_ix_at(&[], 0), None);
    }

    #[test]
    fn neighbor_cue_jumps_rewind_then_previous() {
        let cues = vec![cue(0, 1_000), cue(2_000, 4_000), cue(6_000, 7_000)];
        assert_eq!(neighbor_cue_start(&cues, 2_500, true), Some(6_000));
        // 条中间偏后（本条始后 >1s）回本条开头。
        assert_eq!(neighbor_cue_start(&cues, 3_500, false), Some(2_000));
        // 本条靠初则跳上一条。
        assert_eq!(neighbor_cue_start(&cues, 2_200, false), Some(0));
        assert_eq!(neighbor_cue_start(&cues, 100, false), None);
        assert_eq!(neighbor_cue_start(&cues, 9_000, true), None);
    }

    #[test]
    fn burn_output_name_appends_hardsub_mp4() {
        assert_eq!(burn_output_name(Path::new("clip.mp4")), "clip-hardsub.mp4");
        assert_eq!(burn_output_name(Path::new("a.b.mkv")), "a.b-hardsub.mp4");
        assert_eq!(burn_output_name(Path::new("noext")), "noext-hardsub.mp4");
    }

    #[test]
    fn transport_clock_uses_the_same_precision_on_both_sides() {
        assert_eq!(
            format_transport_clock(0, 12_000, true),
            "0:00.000 / 0:12.000"
        );
        assert_eq!(format_transport_clock(1_250, 12_000, false), "0:01 / 0:12");
        assert_eq!(
            format_transport_clock(65_500, 125_250, true),
            "1:05.500 / 2:05.250"
        );
    }

    #[test]
    fn format_clock_is_minutes_colon_seconds() {
        assert_eq!(format_clock(0), "0:00");
        assert_eq!(format_clock(5_000), "0:05");
        assert_eq!(format_clock(65_000), "1:05");
        assert_eq!(format_clock(3_600_000), "60:00");
    }

    #[test]
    fn font_match_score_ranks_exact_prefix_boundary_then_substring() {
        let s = |v: &str| vec![v.to_string()];
        assert_eq!(font_match_score("", &s("Arial")), Some(0));
        assert_eq!(font_match_score("yahei", &s("YaHei")), Some(0));
        assert_eq!(font_match_score("yahei", &s("YaHei UI")), Some(1));
        assert_eq!(font_match_score("yahei", &s("Microsoft YaHei")), Some(2));
        assert_eq!(font_match_score("yahei", &s("Noto-YaHei")), Some(2));
        assert_eq!(font_match_score("yahei", &s("MyYaHei")), Some(3));
        assert_eq!(font_match_score("yahei", &s("Consolas")), None);
        assert_eq!(
            font_match_score("source", &["MySource".into(), "Source Han Sans".into()]),
            Some(1),
            "多别名取最佳命中分数"
        );
    }

    #[test]
    fn font_child_index_skips_pill_clip_headers_and_separators() {
        let entry = |label: &str| FontGroupEntry {
            label: label.into(),
            family: label.into(),
            preview: None,
            builtin: None,
            checked: false,
        };
        let groups = [
            FontGroup {
                title: "Builtin",
                items: vec![entry("B0"), entry("B1")],
            },
            FontGroup {
                title: "Custom",
                items: Vec::new(),
            },
            FontGroup {
                title: "System",
                items: vec![entry("S0")],
            },
        ];
        // child 0 = pill clip, 1 = Builtin hdr, 2 = B0, 3 = B1, 4 = sep, 5 = System hdr, 6 = S0
        assert_eq!(font_child_index_for_flat(&groups, 0), Some(2));
        assert_eq!(font_child_index_for_flat(&groups, 1), Some(3));
        assert_eq!(font_child_index_for_flat(&groups, 2), Some(6));
        assert_eq!(font_child_index_for_flat(&groups, 3), None);
    }

    #[test]
    fn default_preset_name_validation_and_suggestion_reject_blank_long_and_duplicate() {
        use super::{
            AssStyle, DefaultPresetNameError, UserStylePresetStore, suggest_default_preset_name,
            validate_default_preset_name,
        };
        use oneasr_core::subtitle::presets::MAX_PRESET_NAME_CHARS;
        let style = AssStyle::default();
        let mut store = UserStylePresetStore::default();
        store.add("My Preset", style.clone()).unwrap();
        store.add("经典副本", style.clone()).unwrap();

        assert_eq!(
            validate_default_preset_name("   ", &store),
            Err(DefaultPresetNameError::Empty)
        );
        assert_eq!(
            validate_default_preset_name(&"字".repeat(MAX_PRESET_NAME_CHARS + 1), &store),
            Err(DefaultPresetNameError::TooLong)
        );
        assert_eq!(
            validate_default_preset_name("  my preset ", &store),
            Err(DefaultPresetNameError::Duplicate),
            "首尾空白与大小写差异不得绕过同名校验"
        );
        assert_eq!(
            validate_default_preset_name(" 全新预设 ", &store).unwrap(),
            "全新预设"
        );

        let suggested = suggest_default_preset_name("经典", &store, "副本");
        assert_eq!(suggested, "经典副本 2");
        let long_source = "一个很长的来源预设名称".repeat(8);
        let long_name = suggest_default_preset_name(&long_source, &store, " 副本");
        assert!(long_name.chars().count() <= MAX_PRESET_NAME_CHARS);
        assert!(validate_default_preset_name(&long_name, &store).is_ok());
    }
}

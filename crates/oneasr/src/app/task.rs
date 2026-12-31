use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use oneasr_core::i18n::UiLang;
use oneasr_core::normalize_source_language;

/// 文稿匹配页可以先添加媒体，移除文稿也保留页面归属。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskPageKind {
    Auto,
    Script,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskStatus {
    Pending,

    Queued,

    Processing,

    Done,

    Error,
}

impl TaskStatus {
    pub fn locks_row_actions(self) -> bool {
        matches!(self, Self::Processing)
    }

    pub fn locks_transcript_actions(self) -> bool {
        matches!(self, Self::Queued | Self::Processing)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DurationState {
    Probing,

    Known(f64),

    Unknown,
}

impl DurationState {
    pub fn label(self) -> String {
        match self {
            Self::Probing => "…".into(),
            Self::Known(s) if s.is_finite() && s >= 0.0 => format_duration(s),
            Self::Known(_) | Self::Unknown => "—".into(),
        }
    }
}

/// 源文件可用性的运行时缓存态：不落盘、不参与任务 ID / 工作目录指纹，
/// 只在 from_path / restore / 显式重新检查 / 启动前复查时探测文件系统。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceAvailability {
    Available,
    Missing,
    Inaccessible,
}

impl SourceAvailability {
    pub fn is_missing(self) -> bool {
        matches!(self, Self::Missing)
    }

    pub fn is_unavailable(self) -> bool {
        self.is_missing() || matches!(self, Self::Inaccessible)
    }

    pub(crate) fn from_metadata_error(kind: std::io::ErrorKind) -> Self {
        if kind == std::io::ErrorKind::NotFound {
            Self::Missing
        } else {
            Self::Inaccessible
        }
    }

    pub(crate) fn label(self, lang: UiLang) -> Option<&'static str> {
        match self {
            Self::Available => None,
            Self::Missing => Some(crate::i18n::L::SOURCE_MISSING.get(lang)),
            Self::Inaccessible => Some(crate::i18n::L::SOURCE_INACCESSIBLE.get(lang)),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskModels {
    pub asr: oneasr_core::ModelId,
    pub aligner: oneasr_core::ModelId,
    pub native_timestamps: bool,
}

/// 与 worker 派发一致的实际 `PipelinePlan`：挂文稿（或 JobKind::Align）固定 CTC，
/// 普通转写走 `for_transcribe`，尊重输出格式与每张 ASR 卡的时间轴设置。
pub(crate) fn pipeline_plan_for(
    is_transcript: bool,
    settings: &oneasr_core::settings::Settings,
    export: &oneasr_core::asr::ProcessExportOptions,
) -> oneasr_core::PipelinePlan {
    if is_transcript {
        oneasr_core::PipelinePlan::for_transcript_with(settings)
    } else {
        oneasr_core::PipelinePlan::for_transcribe(settings, export)
    }
}

impl TaskModels {
    pub fn from_settings(settings: &oneasr_core::settings::Settings) -> Self {
        Self {
            asr: settings.selected_asr_id(),
            aligner: settings.timeline_aligner(),
            native_timestamps: settings.uses_native_timestamps(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Task {
    pub id: String,
    pub path: PathBuf,
    pub name: String,
    pub size_bytes: u64,
    pub source_availability: SourceAvailability,
    pub duration: DurationState,

    pub format: String,

    pub language: String,

    pub hotword_group: Option<String>,
    pub status: TaskStatus,

    pub status_changed_at: Option<Instant>,

    pub added_at: Option<Instant>,

    pub interrupted: bool,

    pub resume_hint: Option<String>,
    pub error: Option<String>,

    pub queue_seq: Option<u64>,

    pub output_file: Option<PathBuf>,

    pub timing: Option<TimingDetail>,

    pub models: Option<TaskModels>,

    pub page: TaskPageKind,
    pub transcript: Option<StagedTranscript>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TimingDetail {
    pub stages: Vec<(String, u64)>,

    pub total_ms: u64,
}

pub fn elapsed_ms(timing: Option<&TimingDetail>, fallback_ms: u64) -> u64 {
    timing
        .map(|t| t.total_ms)
        .filter(|ms| *ms > 0)
        .unwrap_or(fallback_ms)
}

impl TimingDetail {
    pub fn push_stage(&mut self, label: impl Into<String>, ms: u64) {
        self.stages.push((label.into(), ms));
    }

    #[cfg(test)]
    pub fn total_label(&self) -> String {
        oneasr_core::format_process_ms(self.total_ms)
    }

    #[cfg(test)]
    pub fn stage_rows(&self) -> Vec<String> {
        self.stages
            .iter()
            .map(|(label, ms)| format!("{label} {}", oneasr_core::format_process_ms(*ms)))
            .collect()
    }
}

pub(crate) fn realtime_factor_label(
    media_sec: Option<f64>,
    process_ms: u64,
    lang: UiLang,
) -> Option<String> {
    let media = media_sec.filter(|s| s.is_finite() && *s > 0.0)?;
    let wall = process_ms as f64 / 1000.0;
    if wall <= 0.0 {
        return None;
    }
    let factor = media / wall;
    let number = if factor >= 100.0 {
        format!("{factor:.0}")
    } else {
        format!("{factor:.1}")
    };
    Some(match lang {
        UiLang::Zh => format!("{number} 倍速"),
        UiLang::En => format!("{number}×"),
    })
}

/// 一次算清整份文稿的计量：量尺（`measure_text`）定一次，逐行单位数
/// （`count_line_units`）扫一遍，`stats.units` 直接取逐行之和——与
/// `text_stats_with_language` 逐行同口径（它对整份文本求和，逐行求和一致），
/// 不再对同一文本调两遍计量。`chars`/`lines` 的定义与 core 保持一致。
fn compute_measurement(
    text: &str,
    task_language: &str,
) -> (
    oneasr_core::sentence_boundary::TextMeasure,
    oneasr_core::transcript::TextStats,
    Rc<Vec<String>>,
) {
    let measure = oneasr_core::sentence_boundary::measure_text(text, task_language);
    let lines: Vec<String> = text.split('\n').map(ToOwned::to_owned).collect();
    let mut chars = 0usize;
    let mut line_count = 0usize;
    let mut units = 0usize;
    for line in &lines {
        let line_units = oneasr_core::sentence_boundary::count_line_units(line, &measure.language);
        units += line_units;
        chars += line.chars().filter(|c| !c.is_whitespace()).count();
        if !line.trim().is_empty() {
            line_count += 1;
        }
    }
    let stats = oneasr_core::transcript::TextStats {
        lines: line_count,
        chars,
        spaced: measure.spaced(),
        units,
    };
    (measure, stats, Rc::new(lines))
}

#[derive(Debug, Clone)]
pub struct StagedTranscript {
    text: String,

    stats: oneasr_core::transcript::TextStats,

    pub path: Option<PathBuf>,

    original: String,

    saved_text: String,

    cached_lines: Rc<Vec<String>>,

    /// 整份文稿的计量口径（主导文字系统定字/词，任务语言兜底），set_text 时
    /// 与文本一起重算；任务语言存下来，编辑后仍按同一兜底重定。
    measure: oneasr_core::sentence_boundary::TextMeasure,

    task_language: String,
}

impl StagedTranscript {
    #[cfg(test)]
    pub fn from_core(t: &oneasr_core::transcript::Transcript, path: Option<PathBuf>) -> Self {
        Self::from_core_with_language(t, path, "")
    }

    pub fn from_core_with_language(
        t: &oneasr_core::transcript::Transcript,
        path: Option<PathBuf>,
        task_language: &str,
    ) -> Self {
        let text = t.text.clone();
        let (measure, stats, cached_lines) = compute_measurement(&text, task_language);
        Self {
            text: text.clone(),
            stats,
            path,
            original: t.original.clone(),
            saved_text: text,
            cached_lines,
            measure,
            task_language: task_language.to_owned(),
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// 派生行（与 text 同步，set_text 时重建）。渲染借 Rc 克隆即可。
    pub fn lines(&self) -> &Rc<Vec<String>> {
        &self.cached_lines
    }

    pub fn dirty(&self) -> bool {
        self.text != self.saved_text
    }

    pub fn set_text(&mut self, text: String) {
        let (measure, stats, cached_lines) = compute_measurement(&text, &self.task_language);
        self.measure = measure;
        self.stats = stats;
        self.cached_lines = cached_lines;
        self.text = text;
    }

    /// 任务语言变了：量尺只在无信号/同脚本语言间兜底时才受影响，但缓存
    /// 必须跟着刷新——否则纯数字文稿切任务语言后列头/预算还停在旧口径。
    pub fn set_task_language(&mut self, task_language: &str) {
        if self.task_language == task_language {
            return;
        }
        let (measure, stats, cached_lines) = compute_measurement(&self.text, task_language);
        self.task_language = task_language.to_owned();
        self.measure = measure;
        self.stats = stats;
        self.cached_lines = cached_lines;
    }

    pub fn is_srt_line_count_mismatch(&self) -> bool {
        self.path
            .as_deref()
            .and_then(|p| p.extension())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("srt"))
            && srt_lines(&self.text).count() != srt_blocks(&normalize_srt(&self.original)).count()
    }

    pub fn can_save_in_place(&self) -> bool {
        use oneasr_core::transcript::TranscriptKind;
        matches!(
            self.path.as_deref().and_then(TranscriptKind::from_path),
            Some(TranscriptKind::Plain | TranscriptKind::SubRip)
        )
    }

    /// 先算好要写回的内容并做纯路径校验，不落盘。批量保存先全部校验，
    /// 再统一提交，避免前几份已经写下去、后一份才发现写不了。
    pub fn prepare_save(&self) -> Result<(PathBuf, String), String> {
        use oneasr_core::transcript::TranscriptKind;
        let Some(path) = self.path.as_deref() else {
            return Err(crate::i18n::t(crate::i18n::L::TR_SAVE_NO_PATH).to_owned());
        };
        if path.is_dir() {
            return Err(crate::i18n::transcript_save_failed(
                "destination is a directory",
            ));
        }
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty())
            && parent.exists()
            && !parent.is_dir()
        {
            return Err(crate::i18n::transcript_save_failed(
                "destination folder is not a directory",
            ));
        }
        let payload = match TranscriptKind::from_path(path) {
            Some(TranscriptKind::Plain) => self.text.clone(),
            Some(TranscriptKind::SubRip) => rewrite_srt(&self.original, &self.text)?,
            Some(TranscriptKind::WebVtt | TranscriptKind::Ass) => {
                return Err(crate::i18n::t(crate::i18n::L::TR_SAVE_READONLY_FORMAT).to_owned());
            }
            None => return Err(crate::i18n::t(crate::i18n::L::TR_SAVE_NO_PATH).to_owned()),
        };
        Ok((path.to_path_buf(), payload))
    }

    pub fn commit_save(&mut self, path: &Path, payload: String) -> Result<(), String> {
        oneasr_core::media::write_atomic(path, payload.as_bytes())
            .map_err(|e| crate::i18n::transcript_save_failed(&e.to_string()))?;
        self.original = payload;
        self.saved_text = self.text.clone();
        Ok(())
    }

    pub fn save(&mut self) -> Result<(), String> {
        let (path, payload) = self.prepare_save()?;
        self.commit_save(&path, payload)
    }

    #[cfg(test)]
    pub fn char_count(&self) -> usize {
        self.stats.chars
    }

    pub fn line_count(&self) -> usize {
        self.stats.lines
    }

    /// 整份文稿定下的计量语言键（`en`/`zh`/`ja`/`ko`/`th`/`fr`…/`default`），
    /// 预算与智能断句都拿它喂 core，任务语言与正文相反时这里已经是正文的语言。
    pub fn measure_language(&self) -> &str {
        &self.measure.language
    }

    pub fn is_char_based(&self) -> bool {
        self.measure.char_based
    }

    /// 计量单位总数（按词语言是词数、按字语言是字数），与逐行单位数之和一致。
    pub fn unit_count(&self) -> usize {
        self.stats.units
    }

    pub fn speech_rate(&self, audio_seconds: f64) -> Option<oneasr_core::transcript::SpeechRate> {
        self.stats.rate(audio_seconds)
    }
}

fn normalize_srt(original: &str) -> String {
    original
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n")
}

fn srt_blocks(norm: &str) -> impl Iterator<Item = &str> {
    norm.split("\n\n").map(str::trim).filter(|b| !b.is_empty())
}

fn srt_lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines().filter(|l| !l.trim().is_empty())
}

pub fn rewrite_srt(original: &str, text: &str) -> Result<String, String> {
    let norm = normalize_srt(original);
    let cues: Vec<_> = srt_lines(text).collect();
    let blocks: Vec<_> = srt_blocks(&norm).collect();
    if blocks.len() != cues.len() {
        return Err(crate::i18n::transcript_cue_mismatch(
            cues.len(),
            blocks.len(),
        ));
    }
    let mut out = String::new();
    for (block, cue) in blocks.iter().zip(cues) {
        let mut prefix: Vec<&str> = Vec::new();
        let mut has_timing = false;
        for line in block.lines() {
            prefix.push(line.trim_end());
            if line.contains("-->") {
                has_timing = true;
                break;
            }
        }
        if !has_timing {
            return Err(crate::i18n::t(crate::i18n::L::TR_BAD_SRT).to_owned());
        }
        for line in prefix {
            out.push_str(line);
            out.push('\n');
        }
        out.push_str(cue);
        out.push_str("\n\n");
    }
    Ok(out)
}

impl Task {
    pub fn script(&self) -> Option<&StagedTranscript> {
        self.transcript.as_ref()
    }

    pub fn has_script(&self) -> bool {
        self.transcript.is_some()
    }

    pub fn needs_script(&self) -> bool {
        self.page_kind() == TaskPageKind::Script && !self.has_script()
    }

    pub fn page_kind(&self) -> TaskPageKind {
        self.page
    }

    pub fn script_mut(&mut self) -> Option<&mut StagedTranscript> {
        self.transcript.as_mut()
    }

    pub fn duration_seconds(&self) -> Option<f64> {
        match self.duration {
            DurationState::Known(s) if s.is_finite() && s > 0.0 => Some(s),
            _ => None,
        }
    }

    pub fn from_path(path: impl Into<PathBuf>, language: impl Into<String>) -> Self {
        let path = path.into();
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        let format = path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_else(|| "—".into());
        let mut task = Self {
            id: new_id(),
            path,
            name,
            size_bytes: 0,
            source_availability: SourceAvailability::Available,
            duration: DurationState::Probing,
            format,
            language: normalize_source_language(&language.into()),
            hotword_group: None,
            status: TaskStatus::Pending,
            status_changed_at: None,
            added_at: None,
            interrupted: false,
            resume_hint: None,
            error: None,
            queue_seq: None,
            output_file: None,
            timing: None,
            models: None,
            page: TaskPageKind::Auto,
            transcript: None,
        };
        task.refresh_source_availability();
        task
    }

    /// 重新探测源文件元数据并更新缓存的 `source_availability`（渲染层不调它）。
    /// Available 以实际大小为准（含合法 0 字节）；Missing / Inaccessible 保留
    /// 原 `size_bytes`，不把不可用误写成 0 B。
    pub fn refresh_source_availability(&mut self) -> SourceAvailability {
        match std::fs::metadata(&self.path) {
            Ok(meta) if meta.is_file() => {
                self.size_bytes = meta.len();
                self.source_availability = SourceAvailability::Available;
            }
            Ok(_) => {
                self.source_availability = SourceAvailability::Inaccessible;
            }
            Err(err) => {
                self.source_availability = SourceAvailability::from_metadata_error(err.kind());
            }
        }
        self.source_availability
    }

    pub fn size_label(&self) -> String {
        format_bytes(self.size_bytes)
    }

    /// 行元信息里的尺寸位：源文件不可用时优先明确显示原因，而非 `0 B`。
    pub fn meta_size_label(&self, lang: UiLang) -> String {
        match self.source_availability.label(lang) {
            Some(label) => label.to_owned(),
            None => self.size_label(),
        }
    }

    /// 源文件门禁原因（缓存态，不访问磁盘）；可用时返回 `None`。
    pub fn source_blocker_in(&self, lang: UiLang) -> Option<String> {
        self.source_availability
            .label(lang)
            .map(|label| crate::i18n::source_unavailable_in(lang, label, &self.name))
    }

    pub fn set_status(&mut self, status: TaskStatus) {
        if self.status == status {
            return;
        }
        self.status = status;
        self.status_changed_at = Some(Instant::now());
    }
}

#[cfg(test)]
mod source_tests {
    use super::{SourceAvailability, Task, TaskTestDir};
    use oneasr_core::i18n::UiLang;

    #[test]
    fn metadata_error_kind_maps_to_missing_or_inaccessible() {
        use std::io::ErrorKind;
        assert_eq!(
            SourceAvailability::from_metadata_error(ErrorKind::NotFound),
            SourceAvailability::Missing
        );
        assert_eq!(
            SourceAvailability::from_metadata_error(ErrorKind::PermissionDenied),
            SourceAvailability::Inaccessible,
            "权限错误必须标 Inaccessible，不能误报文件已删除"
        );
        assert_eq!(
            SourceAvailability::from_metadata_error(ErrorKind::Other),
            SourceAvailability::Inaccessible
        );
        assert!(SourceAvailability::Missing.is_missing());
        assert!(SourceAvailability::Missing.is_unavailable());
        assert!(SourceAvailability::Inaccessible.is_unavailable());
        assert!(!SourceAvailability::Available.is_missing());
        assert!(!SourceAvailability::Available.is_unavailable());
    }

    #[test]
    fn from_path_distinguishes_zero_byte_file_from_missing_and_refreshes_self_heal() {
        let dir = TaskTestDir::new();
        let zero = dir.0.join("zero.wav");
        std::fs::write(&zero, b"").unwrap();
        let task_zero = Task::from_path(&zero, "zh");
        assert_eq!(task_zero.source_availability, SourceAvailability::Available);
        assert_eq!(task_zero.size_bytes, 0);
        assert_eq!(task_zero.meta_size_label(UiLang::En), "0 B");

        let file = dir.0.join("heal.wav");
        std::fs::write(&file, b"12345").unwrap();
        let mut task = Task::from_path(&file, "zh");
        assert_eq!(task.source_availability, SourceAvailability::Available);
        assert_eq!(task.size_bytes, 5);

        std::fs::remove_file(&file).unwrap();
        assert_eq!(
            task.refresh_source_availability(),
            SourceAvailability::Missing,
            "删除后复查应立即标 Missing，不用等重启"
        );
        assert_eq!(task.size_bytes, 5, "Missing 时保留原大小");
        assert_eq!(
            task.meta_size_label(UiLang::Zh),
            crate::i18n::L::SOURCE_MISSING.get(UiLang::Zh)
        );
        assert_eq!(
            task.meta_size_label(UiLang::En),
            "Source file missing",
            "缺失行元信息优先显示缺失文案而非 0 B"
        );

        std::fs::write(&file, b"123456789").unwrap();
        assert_eq!(
            task.refresh_source_availability(),
            SourceAvailability::Available,
            "文件重新出现后复查自愈"
        );
        assert_eq!(task.size_bytes, 9, "自愈后大小更新为最新实际大小");
        assert_eq!(task.meta_size_label(UiLang::En), task.size_label());

        task.source_availability = SourceAvailability::Inaccessible;
        assert_eq!(
            task.meta_size_label(UiLang::Zh),
            "无法访问源文件",
            "不可访问与已删除文案分开，不误报文件被删"
        );
        assert_eq!(task.meta_size_label(UiLang::En), "Source file inaccessible");
    }
}

#[cfg(test)]
mod snapshot_tests {
    use super::TaskModels;
    use oneasr_core::ModelId;
    use oneasr_core::settings::Settings;

    #[test]
    fn a_task_snapshot_does_not_follow_later_model_switches() {
        let mut settings = Settings {
            backend: "cpu".into(),
            ..Settings::default()
        };
        settings.select_asr_model(ModelId::Qwen3Asr06B);
        let snapshot = TaskModels::from_settings(&settings);

        settings.select_asr_model(ModelId::FluidSpeechPro);
        settings.select_aligner_model(ModelId::OmniAsrCtc300M);

        assert_eq!(snapshot.asr, ModelId::Qwen3Asr06B);
        assert_eq!(
            snapshot.aligner,
            ModelId::default_aligner(),
            "切默认对齐模型不该改写已经启动的任务"
        );
    }
}

static NEXT_TASK_ID: AtomicU64 = AtomicU64::new(1);

fn new_id() -> String {
    let n = NEXT_TASK_ID.fetch_add(1, Ordering::Relaxed);
    format!("t{n}")
}

pub(crate) fn bump_task_id_counter(restored_id: &str) {
    if let Some(n) = restored_id
        .strip_prefix('t')
        .and_then(|s| s.parse::<u64>().ok())
    {
        NEXT_TASK_ID.fetch_max(n.saturating_add(1), Ordering::Relaxed);
    }
}

pub(crate) fn format_bytes(n: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let x = n as f64;
    if x >= GB {
        format!("{:.2} GB", x / GB)
    } else if x >= MB {
        format!("{:.2} MB", x / MB)
    } else if x >= KB {
        format!("{:.1} KB", x / KB)
    } else {
        format!("{n} B")
    }
}

pub(crate) fn format_duration(sec: f64) -> String {
    let s = sec.max(0.0).round() as u64;
    let h = s / 3600;
    let m = (s % 3600) / 60;
    let r = s % 60;
    if h > 0 {
        format!("{h}:{m:02}:{r:02}")
    } else {
        format!("{m}:{r:02}")
    }
}

pub(crate) fn is_media_path(path: &Path) -> bool {
    oneasr_core::media::media_kind(path) != oneasr_core::media::MediaKind::Other
}

pub fn accept_input_path(path: &Path) -> bool {
    if !is_media_path(path) {
        return false;
    }
    if path.is_file() {
        return true;
    }
    std::fs::metadata(path)
        .map(|m| m.is_file())
        .unwrap_or(false)
}

#[cfg(test)]
pub(crate) struct TaskTestDir(pub PathBuf);

#[cfg(test)]
impl TaskTestDir {
    pub fn new() -> Self {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("oneasr-page-{}-{n}", std::process::id(),));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

#[cfg(test)]
impl Drop for TaskTestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipeline_plan_for_distinguishes_transcript_ctc_card_timing_and_txt() {
        use oneasr_core::settings::AsrTiming;
        let mut s = oneasr_core::settings::Settings::default();
        s.select_asr_model(oneasr_core::ModelId::Qwen3Asr06B);
        s.select_aligner_model(oneasr_core::ModelId::OmniAsrCtc300M);
        // 全局 aligner 选 CTC，但 Qwen 卡自己的 timing 配的是 Ultra：普通转写走卡片配置 Ultra。
        s.set_asr_timing(
            oneasr_core::ModelId::Qwen3Asr06B,
            AsrTiming::Aligner(oneasr_core::ModelId::QwenAlignUltra),
        );
        let plan = super::pipeline_plan_for(false, &s, &Default::default());
        assert_eq!(
            plan.timing(),
            oneasr_core::TimingSource::Aligner(oneasr_core::ModelId::QwenAlignUltra)
        );
        // 文稿固定 CTC，即使全局选 Ultra。
        s.select_aligner_model(oneasr_core::ModelId::QwenAlignUltra);
        let tplan = super::pipeline_plan_for(true, &s, &Default::default());
        assert_eq!(
            tplan.timing(),
            oneasr_core::TimingSource::Aligner(oneasr_core::ModelId::OmniAsrCtc300M)
        );
        // 纯 TXT 即使内置时间轴也无需时间轴产物。
        s.select_asr_model(oneasr_core::ModelId::CohereTranscribe2B);
        s.set_asr_timing(oneasr_core::ModelId::CohereTranscribe2B, AsrTiming::Builtin);
        s.output_srt = false;
        s.output_vtt = false;
        s.output_ass = false;
        s.output_lrc = false;
        s.output_json = false;
        s.output_txt = true;
        let txt = super::pipeline_plan_for(false, &s, &Default::default());
        assert!(!txt.wants_timed_output());
    }

    #[test]
    fn the_pipeline_total_is_the_one_number_for_a_run() {
        let mut timing = TimingDetail::default();
        assert_eq!(elapsed_ms(Some(&timing), 77_000), 77_000);
        assert_eq!(elapsed_ms(None, 77_000), 77_000);

        timing.total_ms = 75_000;
        assert_eq!(elapsed_ms(Some(&timing), 77_000), 75_000);
    }
    use std::path::Path;

    #[test]
    fn saving_an_srt_writes_the_edited_lines_with_the_original_timings() {
        let dir = std::env::temp_dir().join(format!("oneasr-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("a.srt");
        std::fs::write(
            &path,
            "1\n00:00:00,020 --> 00:00:01,040\n嗯。\n\n2\n00:00:01,200 --> 00:00:02,500\n好的。\n",
        )
        .expect("write fixture");

        let parsed = oneasr_core::transcript::read_transcript(&path).expect("read fixture");
        let mut staged = StagedTranscript::from_core(&parsed, Some(path.clone()));
        staged.set_text("第一句改过了\n好的。".into());
        staged.save().expect("save back");
        let written = std::fs::read_to_string(&path).expect("read back");
        let _ = std::fs::remove_dir_all(&dir);

        assert!(
            written.contains("00:00:00,020 --> 00:00:01,040"),
            "{written}"
        );
        assert!(
            written.contains("00:00:01,200 --> 00:00:02,500"),
            "{written}"
        );
        assert!(written.contains("第一句改过了"), "{written}");
        assert!(written.contains("好的。"), "{written}");
    }

    #[test]
    fn rewriting_an_srt_keeps_timings_and_refuses_a_moved_line_count() {
        let original = "1\r\n00:00:00,020 --> 00:00:01,040\r\n嗯。\r\n\r\n2\r\n00:00:01,200 --> 00:00:02,500\r\n好的。\r\n";
        let out = rewrite_srt(original, "第一句\n第二句").expect("两条对两条，应该能写回");
        assert!(out.contains("00:00:00,020 --> 00:00:01,040"));
        assert!(out.contains("00:00:01,200 --> 00:00:02,500"));
        assert!(out.contains("第一句") && out.contains("第二句"));
        assert!(!out.contains("嗯。") && !out.contains("好的。"));
        assert!(out.starts_with("1\n"), "序号被丢了：{out}");

        let err = rewrite_srt(original, "只剩一句").expect_err("行数不匹配时必须拒绝");
        assert!(
            err.contains('1') && err.contains('2'),
            "错误里要给出两边的行数：{err}"
        );
    }

    #[test]
    fn editing_text_refreshes_the_cached_counts() {
        let core = oneasr_core::transcript::Transcript {
            text: "第一句\n第二句".into(),
            kind: oneasr_core::transcript::TranscriptKind::Plain,
            original: "第一句\n第二句".into(),
            encoding: None,
        };
        let mut staged = StagedTranscript::from_core(&core, Some(PathBuf::from("a.txt")));
        assert!(!staged.dirty());
        let before = staged.char_count();
        staged.set_text("第一句\n第二句改长了很多".into());
        assert!(staged.dirty(), "改了正文却没标记未保存");
        assert!(staged.char_count() > before, "字数缓存没重算");
        assert!(staged.text().contains("第二句改长了很多"));
        // 派生行必须与正文同步：渲染直接读缓存，不再逐帧重扫/克隆。
        assert_eq!(staged.lines().as_slice(), ["第一句", "第二句改长了很多"]);
    }

    #[test]
    fn timing_detail_keeps_stage_order_and_formats_total() {
        let mut t = TimingDetail::default();
        t.push_stage("转写", 12_300);
        t.push_stage("打轴", 900);
        t.total_ms = 14_000;
        assert_eq!(t.stage_rows(), vec!["转写 12 s", "打轴 900 ms"]);
        assert_eq!(t.total_label(), "14 s");
    }

    #[test]
    fn realtime_factor_needs_usable_numbers() {
        assert_eq!(realtime_factor_label(None, 37_000, UiLang::Zh), None);
        assert_eq!(realtime_factor_label(Some(0.0), 37_000, UiLang::Zh), None);
        assert_eq!(
            realtime_factor_label(Some(f64::NAN), 37_000, UiLang::Zh),
            None
        );
        assert_eq!(realtime_factor_label(Some(239.0), 0, UiLang::Zh), None);
    }

    #[test]
    fn realtime_factor_is_media_over_the_same_wall_clock() {
        assert_eq!(
            realtime_factor_label(Some(239.0), 37_000, UiLang::Zh).as_deref(),
            Some("6.5 倍速")
        );
        assert_eq!(
            realtime_factor_label(Some(239.0), 37_000, UiLang::En).as_deref(),
            Some("6.5×")
        );

        assert_eq!(
            realtime_factor_label(Some(10_000.0), 10_000, UiLang::En).as_deref(),
            Some("1000×")
        );
    }

    #[test]
    fn rejects_srt_and_non_media() {
        assert!(!is_media_path(Path::new("a.srt")));
        assert!(!is_media_path(Path::new("notes.txt")));
        assert!(!accept_input_path(Path::new("a.srt")));
        assert!(is_media_path(Path::new("clip.WAV")));
        assert!(is_media_path(Path::new("v.mp4")));
    }

    #[test]
    fn is_media_path_accepts_the_whole_core_table() {
        for ext in ["flv", "ts", "3gp"] {
            let name = format!("x.{ext}");
            assert!(is_media_path(Path::new(&name)), "{name} 该被当成媒体");
        }
        assert!(!is_media_path(Path::new("x.txt")));

        for ext in oneasr_core::media::supported_exts() {
            let name = format!("x.{ext}");
            assert!(is_media_path(Path::new(&name)), "{name}");
        }
    }

    #[test]
    fn duration_labels() {
        assert_eq!(DurationState::Probing.label(), "…");
        assert_eq!(DurationState::Unknown.label(), "—");
        assert_eq!(DurationState::Known(90.0).label(), "1:30");
    }

    #[test]
    fn transcript_actions_lock_once_task_is_queued() {
        assert!(!TaskStatus::Pending.locks_transcript_actions());
        assert!(TaskStatus::Queued.locks_transcript_actions());
        assert!(TaskStatus::Processing.locks_transcript_actions());
        assert!(!TaskStatus::Done.locks_transcript_actions());
        assert!(!TaskStatus::Error.locks_transcript_actions());
    }

    #[test]
    fn task_ids_are_unique() {
        let a = Task::from_path("a.wav", "zh");
        let b = Task::from_path("b.wav", "en");
        let c = Task::from_path("c.wav", "ja");
        assert_ne!(a.id, b.id);
        assert_ne!(b.id, c.id);
        assert_ne!(a.id, c.id);
        assert_eq!(a.language, "zh");
        assert_eq!(b.language, "en");
    }
}

#[cfg(test)]
mod transcript_tests {
    use super::*;
    use oneasr_core::transcript::{TranscriptKind, parse_transcript};

    #[test]
    fn staged_save_protects_styled_sources() {
        let dir = super::TaskTestDir::new();
        let mut st = staged("original");
        assert!(!st.can_save_in_place());
        for ext in ["TXT", "srt", "VtT", "ass"] {
            let path = dir.0.join(format!("source.{ext}"));
            st.path = Some(path.clone());
            if matches!(ext, "TXT" | "srt") {
                assert!(st.can_save_in_place());
                continue;
            }
            std::fs::write(&path, "source").unwrap();
            st.set_text("edited".into());
            assert!(!st.can_save_in_place());
            assert_eq!(
                st.save().unwrap_err(),
                crate::i18n::t(crate::i18n::L::TR_SAVE_READONLY_FORMAT)
            );
            assert!(st.dirty());
            assert_eq!(st.text(), "edited");
            assert_eq!(std::fs::read_to_string(path).unwrap(), "source");
        }
    }

    fn staged(text: &str) -> StagedTranscript {
        let t = parse_transcript(TranscriptKind::Plain, text).expect("transcript");
        StagedTranscript::from_core(&t, None)
    }

    #[test]
    fn counts_match_what_the_card_shows() {
        let st = staged("第一行。\n第二行。");
        assert_eq!(st.char_count(), 8, "第一行。第二行。");
        assert_eq!(st.line_count(), 2);
    }

    #[test]
    fn set_text_refreshes_the_cached_counts() {
        let mut st = staged("第一行。\n第二行。");
        assert_eq!((st.line_count(), st.char_count()), (2, 8));

        st.set_text("第一行。\n第二行。\n第三行。\n".to_string());
        assert_eq!(st.line_count(), 3, "末尾换行不算新行");
        assert_eq!(st.char_count(), 12);
        assert_eq!(st.text(), "第一行。\n第二行。\n第三行。\n");

        st.set_text("one two three".to_string());
        assert_eq!(st.line_count(), 1);
        assert_eq!(st.char_count(), 11, "空格不算文字量");
        let rate = st.speech_rate(2.0).expect("rate");
        assert!((rate.per_second - 1.5).abs() < 1e-9, "3 词 / 2 秒");
        assert!(rate.spaced, "拉丁书写系统按词计");
    }

    #[test]
    fn cached_rate_matches_the_core_function() {
        for text in [
            "你好世界，这是一段中文。",
            "hello there world",
            "混合 mixed 文本 text",
        ] {
            for secs in [0.5_f64, 12.0, 3600.0] {
                let st = staged(text);
                assert_eq!(
                    st.speech_rate(secs),
                    oneasr_core::transcript::speech_rate(text, secs),
                    "text={text:?} secs={secs}"
                );
            }
        }
    }

    #[test]
    fn an_unknown_length_gives_no_rate_rather_than_a_zero_one() {
        assert_eq!(staged("第一行。").speech_rate(0.0), None);
        let r = staged("字字字字")
            .speech_rate(2.0)
            .expect("4 chars over 2 s");
        assert!((r.per_second - 2.0).abs() < 1e-9, "{r:?}");
        assert!(!r.spaced, "中文按字算");
    }

    #[test]
    fn english_script_is_cached_as_words_even_for_a_chinese_task() {
        let text = "Everybody has problems, even you.\n\
            But you have nice ocean and don't feel now.\n\
            But you will feel it in the future. God bless.";
        let t = parse_transcript(TranscriptKind::Plain, text).expect("transcript");
        let st = StagedTranscript::from_core_with_language(&t, None, "zh");
        assert!(!st.is_char_based(), "任务语言是中文但正文英文必须按词计");
        assert_eq!(st.measure_language(), "en");
        assert_eq!(st.unit_count(), 24, "右侧总数与三行词数之和一致");
        // 第一栏是原始字符数（只管视觉宽度），第二栏是计量单位数。
        // char_count 是非空白原始字符（122 个整行字符减 21 个行内空格）。
        assert_eq!(st.char_count(), 101, "char_count 仍是原始字符口径");
    }

    fn staged_with_language(text: &str, task_language: &str) -> StagedTranscript {
        let t = parse_transcript(TranscriptKind::Plain, text).expect("transcript");
        StagedTranscript::from_core_with_language(&t, None, task_language)
    }

    fn assert_matches_core(st: &StagedTranscript, text: &str, task_language: &str) {
        let core = oneasr_core::transcript::text_stats_with_language(text, task_language);
        assert_eq!(st.line_count(), core.lines, "{text:?} {task_language}");
        assert_eq!(st.char_count(), core.chars, "{text:?} {task_language}");
        assert_eq!(st.unit_count(), core.units, "{text:?} {task_language}");
        assert_eq!(st.is_char_based(), !core.spaced, "{text:?} {task_language}");
    }

    #[test]
    fn set_task_language_refreshes_letterless_measurement() {
        // 纯数字没有字母信号：计量完全靠任务语言兜底，切语言必须真刷新缓存。
        let mut st = staged_with_language("2025 1500", "zh");
        assert_eq!(st.measure_language(), "zh");
        assert!(st.is_char_based());
        assert_eq!(st.unit_count(), 2);
        assert_matches_core(&st, "2025 1500", "zh");

        st.set_task_language("en");
        assert_eq!(st.measure_language(), "en", "zh 切 en 后必须按词计");
        assert!(!st.is_char_based());
        assert_eq!(st.unit_count(), 2);
        assert_matches_core(&st, "2025 1500", "en");

        st.set_task_language("zh");
        assert_eq!(st.measure_language(), "zh");
        assert!(st.is_char_based());
        assert_matches_core(&st, "2025 1500", "zh");

        // 同值再设不改变任何缓存。
        let before = (st.unit_count(), st.measure_language().to_owned());
        st.set_task_language("zh");
        assert_eq!((st.unit_count(), st.measure_language().to_owned()), before);
    }

    #[test]
    fn set_task_language_distinguishes_pure_kanji_zh_from_ja() {
        let text = "纯汉字文本内容";
        let mut st = staged_with_language(text, "zh");
        assert_eq!(st.measure_language(), "zh");
        assert!(st.is_char_based());
        assert_matches_core(&st, text, "zh");

        st.set_task_language("ja");
        assert_eq!(st.measure_language(), "ja", "纯汉字靠任务语言分中/日");
        assert!(st.is_char_based());
        assert_matches_core(&st, text, "ja");
    }

    #[test]
    fn set_task_language_switches_latin_budget_en_to_fr() {
        let text = "hello there my friend how are you doing";
        let mut st = staged_with_language(text, "en");
        assert_eq!(st.measure_language(), "en");
        assert_eq!(
            oneasr_core::sentence_boundary::subtitle_line_budget("standard", st.measure_language())
                .limit,
            16,
            "英文标准档 16 词"
        );
        assert_matches_core(&st, text, "en");

        st.set_task_language("fr");
        assert_eq!(st.measure_language(), "fr");
        assert!(!st.is_char_based());
        assert_eq!(
            oneasr_core::sentence_boundary::subtitle_line_budget("standard", st.measure_language())
                .limit,
            14,
            "切到法语后标准档应是 14 词，不是英文的 16"
        );
        assert_eq!(st.unit_count(), 8);
        assert_matches_core(&st, text, "fr");
    }

    #[test]
    fn set_text_after_language_switch_uses_the_new_language() {
        let mut st = staged_with_language("2025 1500", "zh");
        st.set_task_language("en");
        st.set_text("2026 2000".to_string());
        assert_eq!(st.measure_language(), "en");
        assert!(!st.is_char_based());
        assert_matches_core(&st, "2026 2000", "en");
    }

    #[test]
    fn an_english_transcript_reports_words_not_letters() {
        let st = staged("hello there my friend how are you doing tonight");
        let r = st.speech_rate(4.0).expect("9 words over 4 s");
        assert!(r.spaced, "latin must be counted per word");
        assert!((r.per_second - 9.0 / 4.0).abs() < 1e-9, "{r:?}");
        assert!(r.plausible(), "2.25 words/s is normal English");
    }
}

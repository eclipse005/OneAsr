use export::{
    MIN_ALIGN_SEC, attach_transcript_punctuation, has_alignable_word, write_export_file,
    write_words_json,
};

mod export;
mod model_check;

pub use model_check::{
    ModelDirStatus, check_hotword_model_dir, check_model_dir, invalidate_model_check,
    model_dir_status,
};

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use crate::diagnostics::trace_log;
use crate::engine::{
    AlignRequest, AlignedToken, AsrEngine, BatchHooks, EngineError, EngineProvider,
    TranscribeRequest, Transcript, degenerate_transcript,
};
use crate::i18n::{self, UiLang, t};
use crate::lang::to_lang_key;
use crate::media::{MediaError, convert_to_16k_mono_wav_cancellable, slice_wav, wav_duration_sec};
use crate::paths::media_stem;
use crate::plan::{PipelinePlan, TimingSource};
use crate::settings::Settings;
use crate::subtitle::segmenter::{WordToken, normalize_word_tokens};
use crate::task::{
    AlignRecord, AlignToken as TaskAlignToken, ChunkRecord, ChunkSegment, PlanRecord, Producer,
    StageKey, StageName, TaskKind, WorkStore,
};
use crate::timeline::{self, RenderOptions, Timeline};
use crate::txt;
use crate::vad;

#[derive(Debug)]
pub enum AsrError {
    Io(std::io::Error),
    Media(MediaError),
    EmptyTranscribe(usize),
    EmptyAlignment,

    EmptyTranscript,

    Cancelled,

    TranscriptRequiresTimedOutput,
    EmptySentenceBoundary,

    EmptyTxtBody,
    LoadAsr(String),
    LoadAligner(String),

    LoadRoughAsr(String),
    TranscribeChunk(usize, String),
    AlignChunk(usize, String, String),
    ModelIncomplete {
        role: i18n::Str,
        missing: String,
        dir: String,
    },
    Other(String),
}

impl From<std::io::Error> for AsrError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<MediaError> for AsrError {
    fn from(e: MediaError) -> Self {
        Self::Media(e)
    }
}

impl fmt::Display for AsrError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "{}: {e}", t(i18n::ERR_IO)),
            Self::Media(e) => write!(f, "{}: {e}", t(i18n::ERR_MEDIA)),
            Self::EmptyTranscribe(n) => write!(f, "{}", i18n::empty_transcribe(*n)),
            Self::EmptyAlignment => write!(f, "{}", t(i18n::ERR_EMPTY_ALIGNMENT)),
            Self::EmptyTranscript => write!(f, "{}", t(i18n::ERR_EMPTY_TRANSCRIPT)),
            Self::Cancelled => write!(f, "{}", t(i18n::ERR_CANCELLED)),
            Self::TranscriptRequiresTimedOutput => {
                write!(f, "{}", t(i18n::ERR_TRANSCRIPT_REQUIRES_TIMED_OUTPUT))
            }
            Self::EmptySentenceBoundary => {
                write!(f, "{}", t(i18n::ERR_EMPTY_SENTENCE_BOUNDARY))
            }
            Self::EmptyTxtBody => write!(f, "{}", t(i18n::ERR_EMPTY_TXT_BODY)),
            Self::LoadAsr(e) => write!(f, "{}", i18n::load_asr_failed(e)),
            Self::LoadAligner(e) => write!(f, "{}", i18n::load_aligner_failed(e)),
            Self::LoadRoughAsr(e) => write!(f, "{}", i18n::load_rough_asr_failed(e)),
            Self::TranscribeChunk(i, e) => write!(f, "{}", i18n::transcribe_chunk(*i, e)),
            Self::AlignChunk(i, inner, e) => write!(f, "{}", i18n::align_chunk(*i, inner, e)),
            Self::ModelIncomplete { role, missing, dir } => {
                write!(f, "{}", i18n::model_incomplete(*role, missing, dir))
            }
            Self::Other(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for AsrError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::Media(e) => Some(e),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AsrStage {
    Converting,

    Planning,

    RoughTranscribing,

    LoadingAsr,

    Transcribing,

    LoadingAligner,

    Aligning,

    Exporting,

    Burning,
}

impl AsrStage {
    pub fn label(self, lang: UiLang) -> &'static str {
        match (self, lang) {
            (Self::Converting, UiLang::Zh) => "转码音频",
            (Self::Converting, UiLang::En) => "Converting audio",
            (Self::Planning, UiLang::Zh) => "分段规划",
            (Self::Planning, UiLang::En) => "Planning segments",
            (Self::RoughTranscribing, UiLang::Zh) => "热词提取",
            (Self::RoughTranscribing, UiLang::En) => "Extracting hotwords",
            (Self::LoadingAsr, UiLang::Zh) => "加载识别模型",
            (Self::LoadingAsr, UiLang::En) => "Loading ASR model",
            (Self::Transcribing, UiLang::Zh) => "转写",
            (Self::Transcribing, UiLang::En) => "Transcribing",
            (Self::LoadingAligner, UiLang::Zh) => "加载时间轴模型",
            (Self::LoadingAligner, UiLang::En) => "Loading aligner model",
            (Self::Aligning, UiLang::Zh) => "生成时间轴",
            (Self::Aligning, UiLang::En) => "Aligning",
            (Self::Exporting, UiLang::Zh) => "导出字幕",
            (Self::Exporting, UiLang::En) => "Exporting subtitles",
            (Self::Burning, UiLang::Zh) => "导出字幕视频",
            (Self::Burning, UiLang::En) => "Exporting subtitled video",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Converting => "converting",
            Self::Planning => "planning",
            Self::RoughTranscribing => "rough_transcribing",
            Self::LoadingAsr => "loading_asr",
            Self::Transcribing => "transcribing",
            Self::LoadingAligner => "loading_aligner",
            Self::Aligning => "aligning",
            Self::Exporting => "exporting",
            Self::Burning => "burning",
        }
    }
}

#[derive(Debug, Clone)]
pub struct StageUpdate {
    pub stage: AsrStage,
    pub chunk: Option<(usize, usize)>,
    /// 已完成音频秒数与总音频秒数：chunk 计数在各块时长不均时只是粗代理，
    /// 进度条按秒数算阶段内比例才是真实进度。没有它时上层回退 chunk 计数。
    pub audio: Option<(f64, f64)>,

    pub warning: Option<String>,
    /// 瞬时状态说明（如硬件加速回退 CPU、正在保存视频），不当作任务完成后的告警保留。
    pub status: Option<String>,
}

impl StageUpdate {
    pub fn new(stage: AsrStage) -> Self {
        Self {
            stage,
            chunk: None,
            audio: None,
            warning: None,
            status: None,
        }
    }

    pub fn with_chunk(stage: AsrStage, current: usize, total: usize) -> Self {
        Self {
            stage,
            chunk: Some((current, total)),
            audio: None,
            warning: None,
            status: None,
        }
    }

    pub fn with_audio(stage: AsrStage, audio_done_sec: f64, audio_total_sec: f64) -> Self {
        Self {
            stage,
            chunk: None,
            audio: Some((audio_done_sec, audio_total_sec)),
            warning: None,
            status: None,
        }
    }

    pub fn with_chunk_and_audio(
        stage: AsrStage,
        current: usize,
        total: usize,
        audio_done_sec: f64,
        audio_total_sec: f64,
    ) -> Self {
        Self {
            stage,
            chunk: Some((current, total)),
            audio: Some((audio_done_sec, audio_total_sec)),
            warning: None,
            status: None,
        }
    }

    pub fn with_warning(mut self, message: impl Into<String>) -> Self {
        self.warning = Some(message.into());
        self
    }

    pub fn with_status(mut self, message: impl Into<String>) -> Self {
        self.status = Some(message.into());
        self
    }

    pub fn label(&self, lang: UiLang) -> String {
        match self.chunk {
            Some((cur, total)) if total > 1 => {
                format!("{} {cur}/{total}", self.stage.label(lang))
            }
            _ => self.stage.label(lang).to_string(),
        }
    }
}

enum ChunkOutcome {
    Settled(Vec<ChunkSegment>),
    Repair(Transcript, bool),
    Failed(EngineError),
}

#[derive(Clone, Debug, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    pub fn check(&self) -> Result<(), AsrError> {
        if self.is_cancelled() {
            Err(AsrError::Cancelled)
        } else {
            Ok(())
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageTiming {
    pub stage: AsrStage,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TaskTiming {
    pub stages: Vec<StageTiming>,

    pub total_ms: u64,
}

impl TaskTiming {
    pub fn total_label(&self) -> String {
        format_process_ms(self.total_ms)
    }

    pub fn is_empty(&self) -> bool {
        self.stages.is_empty()
    }

    pub fn has_breakdown(&self) -> bool {
        !self.is_empty()
    }
}

pub fn accumulated_timing(work: &crate::task::WorkStore) -> TaskTiming {
    let timings = work.timings();
    let mut stages = Vec::new();
    for stage in [
        AsrStage::Converting,
        AsrStage::Planning,
        AsrStage::RoughTranscribing,
        AsrStage::LoadingAsr,
        AsrStage::Transcribing,
        AsrStage::LoadingAligner,
        AsrStage::Aligning,
        AsrStage::Exporting,
        AsrStage::Burning,
    ] {
        let ms = timings.stage(stage.key());
        if ms > 0 {
            stages.push(StageTiming {
                stage,
                elapsed_ms: ms,
            });
        }
    }
    TaskTiming {
        stages,
        total_ms: timings.attempts_ms,
    }
}

pub fn format_process_ms(ms: u64) -> String {
    if ms < 1000 {
        format!("{ms} ms")
    } else if ms < 60_000 {
        let s = ms as f64 / 1000.0;
        if s < 10.0 {
            format!("{s:.1} s")
        } else {
            format!("{} s", s.round() as u64)
        }
    } else {
        let total_s = (ms + 500) / 1000;
        let h = total_s / 3600;
        let m = (total_s % 3600) / 60;
        let s = total_s % 60;
        if h > 0 {
            format!("{h}:{m:02}:{s:02}")
        } else {
            format!("{m}:{s:02}")
        }
    }
}

#[derive(Debug)]
pub struct StageClock {
    wall_start: Instant,
    current: Option<(AsrStage, Instant)>,
    stages: Vec<StageTiming>,
}

impl Default for StageClock {
    fn default() -> Self {
        Self::new()
    }
}

impl StageClock {
    pub fn new() -> Self {
        Self {
            wall_start: Instant::now(),
            current: None,
            stages: Vec::new(),
        }
    }

    pub fn note(&mut self, update: &StageUpdate) {
        let stage = update.stage;
        match self.current {
            Some((cur, _)) if cur == stage => {}
            Some((cur, t0)) => {
                let elapsed_ms = t0.elapsed().as_millis() as u64;
                push_or_merge_stage(&mut self.stages, cur, elapsed_ms);
                self.current = Some((stage, Instant::now()));
            }
            None => {
                self.current = Some((stage, Instant::now()));
            }
        }
    }

    pub fn finish(mut self) -> TaskTiming {
        if let Some((stage, t0)) = self.current.take() {
            let elapsed_ms = t0.elapsed().as_millis() as u64;
            push_or_merge_stage(&mut self.stages, stage, elapsed_ms);
        }
        TaskTiming {
            stages: self.stages,
            total_ms: self.wall_start.elapsed().as_millis() as u64,
        }
    }
}

fn push_or_merge_stage(stages: &mut Vec<StageTiming>, stage: AsrStage, elapsed_ms: u64) {
    if let Some(last) = stages.last_mut()
        && last.stage == stage
    {
        last.elapsed_ms = last.elapsed_ms.saturating_add(elapsed_ms);
        return;
    }
    stages.push(StageTiming { stage, elapsed_ms });
}

fn clean_asr_text(raw: &str) -> String {
    let mut text = raw.trim();
    for marker in ["<asr_text>", "asr_text>"] {
        if let Some((_, rest)) = text.split_once(marker) {
            text = rest.trim();
        }
    }
    text.trim_matches(['<', '>']).trim().to_string()
}

/// 词级时间戳能不能用：词必须按顺序盖住文本的每一个字（标点、空白、大小写不算）。
///
/// 引擎只对齐上一部分词时（有的模型把没对齐上的词单独放在一边），拿这些词去切字幕
/// 会静默丢字——宁可整段退回一个词，也不能少字。词里多出来的字不算丢字，不因此丢词。
fn words_cover_text<'a>(text: &str, words: impl IntoIterator<Item = &'a str>) -> bool {
    let mut have = words
        .into_iter()
        .flat_map(|word| word.chars().filter(|c| c.is_alphanumeric()))
        .flat_map(char::to_lowercase);
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .all(|want| have.any(|c| c == want))
}

struct ChunkTranscript {
    start_sec: f64,
    end_sec: f64,
    text: String,
    language: String,

    words: Option<Vec<TaskAlignToken>>,
}

fn ms_of(started: std::time::Instant) -> u64 {
    started.elapsed().as_millis() as u64
}

/// 这一段用的语种：策略层统一用规范语种键（zh / ja / auto…），
/// 对齐器自己映射成它认识的名字。
fn segment_lang(force_lang: &str, report: &Transcript) -> String {
    if !crate::lang::is_auto_language(force_lang) {
        return force_lang.to_string();
    }
    report
        .detected_language
        .as_deref()
        .map(str::trim)
        .filter(|detected| !detected.is_empty())
        .map(to_lang_key)
        .unwrap_or_else(|| force_lang.to_string())
}

fn remove_owned_wavs(paths: &[PathBuf], master: &Path) {
    for path in paths {
        if path != master {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn materialize_group_size(width: usize) -> usize {
    if width <= 1 {
        1
    } else {
        (width * 4).clamp(8, 32)
    }
}

fn chunk_transcript(segment: ChunkSegment) -> ChunkTranscript {
    ChunkTranscript {
        start_sec: segment.start,
        end_sec: segment.end,
        text: segment.text,
        language: segment.lang,
        words: segment.words,
    }
}

const MIN_SPLIT_SEC: f32 = 6.0;

const MAX_SPLIT_DEPTH: u32 = 3;

const MAX_SPLIT_CALLS: usize = 14;

/// 单个退化分片递归切半重试的协同墙钟上限（秒）：不强杀 GPU 线程，
/// 只在两次同步解码之间收手并降级为不完整警告，防止慢卡/CPU 上单个死循环块拖死整片。
const MAX_SPLIT_WALL_SEC: u64 = 180;

/// 递归切半重试时按子段时长收紧 `max_new_tokens`，避免 7.5–30s 退化段仍傻跑满 2048。
/// 首轮转写与去热词重试保持原始上限，不截断正常长句。
fn split_retry_max_tokens(base_max: usize, duration_sec: f32) -> usize {
    let dur = if duration_sec.is_finite() {
        f64::from(duration_sec.max(0.0))
    } else {
        0.0
    };
    let scaled = 256usize.max(128usize.saturating_add((24.0 * dur).ceil() as usize));
    base_max.min(scaled)
}

type SplitPiece = (f32, f32, String);

fn recover_by_splitting<F, C>(
    decode: &mut F,
    is_cancelled: &C,
    remaining_calls: &mut usize,
    deadline: Option<std::time::Instant>,
    start: f32,
    end: f32,
    depth: u32,
) -> Result<Option<Vec<SplitPiece>>, AsrError>
where
    F: FnMut(f32, f32) -> Result<Transcript, AsrError>,
    C: Fn() -> bool,
{
    if is_cancelled() {
        return Err(AsrError::Cancelled);
    }
    if depth == 0 || end - start < MIN_SPLIT_SEC {
        return Ok(None);
    }
    if deadline.is_some_and(|d| std::time::Instant::now() >= d) {
        return Ok(None);
    }
    let mid = 0.5 * (start + end);
    let mut out = Vec::new();
    for (lo, hi) in [(start, mid), (mid, end)] {
        if is_cancelled() {
            return Err(AsrError::Cancelled);
        }
        if *remaining_calls == 0 || deadline.is_some_and(|d| std::time::Instant::now() >= d) {
            return Ok(None);
        }
        *remaining_calls -= 1;
        let report = decode(lo, hi)?;
        if is_cancelled() {
            return Err(AsrError::Cancelled);
        }
        if degenerate_transcript(&report) {
            let Some(children) = recover_by_splitting(
                decode,
                is_cancelled,
                remaining_calls,
                deadline,
                lo,
                hi,
                depth - 1,
            )?
            else {
                return Ok(None);
            };
            out.extend(children);
        } else {
            let text = clean_asr_text(&report.text);
            if !text.is_empty() {
                out.push((lo, hi, text));
            }
        }
    }
    Ok(Some(out))
}

#[derive(Debug, Clone, Default)]
pub struct ProcessExportOptions {
    pub words_json: Option<PathBuf>,

    pub timeline_json: bool,

    pub timeline_cache: Option<PathBuf>,
}

pub fn process_media_file_with_progress<'a>(
    input: &Path,
    media_name: &str,
    settings: &Settings,
    data_root: &Path,
    on_stage: impl FnMut(StageUpdate) + Send + 'a,
) -> Result<PathBuf, AsrError> {
    process_media_file_with_export(
        input,
        media_name,
        settings,
        data_root,
        on_stage,
        ProcessExportOptions::default(),
    )
}

pub fn process_media_file_with_export<'a>(
    input: &Path,
    media_name: &str,
    settings: &Settings,
    data_root: &Path,
    mut on_stage: impl FnMut(StageUpdate) + Send + 'a,
    export: ProcessExportOptions,
) -> Result<PathBuf, AsrError> {
    let last_stage = std::sync::Mutex::new(AsrStage::Converting);
    let mut forward = |update: StageUpdate| {
        *last_stage.lock().unwrap_or_else(|e| e.into_inner()) = update.stage;
        on_stage(update);
    };
    let mut effective_settings = settings.clone();
    if effective_settings.burn_style_snapshot.is_none() {
        effective_settings.burn_style_snapshot =
            snapshot_burn_style(&effective_settings, data_root);
    }
    run_local_with_device_loss_retry(
        &effective_settings,
        &mut forward,
        &last_stage,
        |settings, on_stage| {
            let provider = crate::engine::local::LocalEngineProvider::from_settings(settings)
                .map_err(|e| AsrError::Other(e.message().to_string()))?;
            process_media_file_with_provider(
                input,
                media_name,
                settings,
                data_root,
                &provider,
                on_stage,
                export.clone(),
            )
        },
    )
}

pub fn retry_on_cpu<T>(
    settings: &Settings,
    mut run: impl FnMut(&Settings) -> Result<T, AsrError>,
) -> Result<T, AsrError> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(settings))) {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => {
            if should_retry_on_cpu(&error.to_string(), settings) {
                run(&cpu_backend_settings(settings))
            } else {
                Err(error)
            }
        }
        Err(payload) => {
            let message = crate::engine::panic_message(&*payload);
            if should_retry_on_cpu(&message, settings) {
                run(&cpu_backend_settings(settings))
            } else {
                std::panic::resume_unwind(payload)
            }
        }
    }
}

fn run_local_with_device_loss_retry<T>(
    settings: &Settings,
    on_stage: &mut (dyn FnMut(StageUpdate) + Send),
    last_stage: &std::sync::Mutex<AsrStage>,
    run: impl Fn(&Settings, &mut (dyn FnMut(StageUpdate) + Send)) -> Result<T, AsrError>,
) -> Result<T, AsrError> {
    let mut first = true;
    retry_on_cpu(settings, |settings| {
        if !first {
            warn_device_lost_retry(on_stage, last_stage);
        }
        first = false;
        run(settings, &mut *on_stage)
    })
}

const MAX_DETAILED_STAGE_WARNINGS: usize = 3;

/// 同一阶段内的异常告警限流器：日志逐条落盘，界面最多吐前 3 条明细、收尾补 1 条汇总。
struct StageWarningLimiter {
    stage: AsrStage,
    total: usize,
    suppressed: usize,
    first_error: Option<String>,
}

impl StageWarningLimiter {
    fn new(stage: AsrStage) -> Self {
        Self {
            stage,
            total: 0,
            suppressed: 0,
            first_error: None,
        }
    }

    fn record(
        &mut self,
        pipeline: &Pipeline<'_>,
        settled: usize,
        total_items: usize,
        message: String,
        error: Option<&str>,
    ) -> Result<(), AsrError> {
        self.total += 1;
        if self.first_error.is_none()
            && let Some(err) = error
        {
            self.first_error = Some(err.to_owned());
        }
        if self.total <= MAX_DETAILED_STAGE_WARNINGS {
            pipeline.emit(
                StageUpdate::with_chunk(self.stage, settled, total_items).with_warning(message),
            );
            pipeline.cancel.check()?;
        } else {
            self.suppressed += 1;
        }
        Ok(())
    }

    fn finish(
        &self,
        pipeline: &Pipeline<'_>,
        settled: usize,
        total_items: usize,
        summary: impl FnOnce(usize, usize) -> String,
    ) -> Result<(), AsrError> {
        if self.suppressed > 0 {
            pipeline.emit(
                StageUpdate::with_chunk(self.stage, settled, total_items)
                    .with_warning(summary(self.suppressed, self.total)),
            );
            pipeline.cancel.check()?;
        }
        Ok(())
    }
}

struct RemoveOnDrop(Option<PathBuf>);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn is_gpu_fatal_error(message: &str) -> bool {
    crate::engine::is_device_lost(message) || crate::engine::is_out_of_device_memory(message)
}

pub fn snapshot_burn_style(
    settings: &Settings,
    data_root: &Path,
) -> Option<crate::subtitle::styled::AssStyle> {
    if !settings.output_burn_mp4 {
        return None;
    }
    let (user_presets, preset_err) =
        crate::subtitle::presets::UserStylePresetStore::load_from_data_root(data_root);
    if let Some(err) = preset_err {
        trace_log(format!(
            "burn: failed to load user style presets from {}: {err}",
            data_root.display()
        ));
    }
    Some(
        crate::subtitle::presets::resolve_style_preset(
            &settings.default_style_preset,
            &user_presets,
        )
        .style()
        .clone(),
    )
}

fn should_retry_on_cpu(message: &str, settings: &Settings) -> bool {
    // 资格表必须和 resolve_compute_backend 同一张：只有 "cpu" / "gpu" 是
    // 显式选择，其余（含 "auto" 与无法识别的字符串）都解析成 Auto。
    // 只认字面 "auto" 会让手改写错的后端在设备丢失时等不到 CPU 回退。
    let backend = settings.backend.trim().to_ascii_lowercase();
    backend != "gpu" && backend != "cpu" && is_gpu_fatal_error(message)
}

fn warn_device_lost_retry(
    on_stage: &mut (dyn FnMut(StageUpdate) + Send),
    last_stage: &std::sync::Mutex<AsrStage>,
) {
    let stage = *last_stage.lock().unwrap_or_else(|e| e.into_inner());
    on_stage(StageUpdate::new(stage).with_warning(crate::i18n::gpu_failed_retry_cpu()));
}

fn cpu_backend_settings(settings: &Settings) -> Settings {
    let mut cpu = settings.clone();
    cpu.backend = "cpu".into();
    cpu
}

pub fn process_media_file_with_provider<'a>(
    input: &Path,
    media_name: &str,
    settings: &Settings,
    data_root: &Path,
    provider: &dyn crate::engine::EngineProvider,
    on_stage: impl FnMut(StageUpdate) + Send + 'a,
    export: ProcessExportOptions,
) -> Result<PathBuf, AsrError> {
    Pipeline::new(settings, provider, on_stage).run(input, media_name, data_root, export)
}

#[allow(clippy::too_many_arguments)]
pub fn process_media_file_with_provider_cancel<'a>(
    input: &Path,
    media_name: &str,
    settings: &Settings,
    data_root: &Path,
    provider: &dyn crate::engine::EngineProvider,
    on_stage: impl FnMut(StageUpdate) + Send + 'a,
    export: ProcessExportOptions,
    cancel: &CancelToken,
) -> Result<PathBuf, AsrError> {
    Pipeline::new(settings, provider, on_stage)
        .with_cancel(cancel)
        .run(input, media_name, data_root, export)
}

#[allow(clippy::too_many_arguments)]
pub fn process_media_file_with_transcript_cancel<'a>(
    input: &Path,
    media_name: &str,
    transcript: &TranscriptInput,
    settings: &Settings,
    data_root: &Path,
    provider: &dyn crate::engine::EngineProvider,
    on_stage: impl FnMut(StageUpdate) + Send + 'a,
    export: ProcessExportOptions,
    cancel: &CancelToken,
) -> Result<PathBuf, AsrError> {
    Pipeline::new(settings, provider, on_stage)
        .with_cancel(cancel)
        .run_with_transcript(input, media_name, data_root, transcript, export)
}

#[derive(Debug, Clone, Default)]
pub struct TranscriptInput {
    pub text: String,

    pub path: Option<PathBuf>,
}

pub fn process_media_file_with_transcript_export<'a>(
    input: &Path,
    media_name: &str,
    transcript: &TranscriptInput,
    settings: &Settings,
    data_root: &Path,
    mut on_stage: impl FnMut(StageUpdate) + Send + 'a,
    export: ProcessExportOptions,
) -> Result<PathBuf, AsrError> {
    let last_stage = std::sync::Mutex::new(AsrStage::Converting);
    let mut forward = |update: StageUpdate| {
        *last_stage.lock().unwrap_or_else(|e| e.into_inner()) = update.stage;
        on_stage(update);
    };
    let mut effective_settings = settings.clone();
    if effective_settings.burn_style_snapshot.is_none() {
        effective_settings.burn_style_snapshot =
            snapshot_burn_style(&effective_settings, data_root);
    }
    run_local_with_device_loss_retry(
        &effective_settings,
        &mut forward,
        &last_stage,
        |settings, on_stage| {
            let provider = crate::engine::local::LocalEngineProvider::from_settings(settings)
                .map_err(|e| AsrError::Other(e.message().to_string()))?;
            process_media_file_with_transcript(
                input,
                media_name,
                transcript,
                settings,
                data_root,
                &provider,
                on_stage,
                export.clone(),
            )
        },
    )
}

#[allow(clippy::too_many_arguments)]
pub fn process_media_file_with_transcript<'a>(
    input: &Path,
    media_name: &str,
    transcript: &TranscriptInput,
    settings: &Settings,
    data_root: &Path,
    provider: &dyn crate::engine::EngineProvider,
    on_stage: impl FnMut(StageUpdate) + Send + 'a,
    export: ProcessExportOptions,
) -> Result<PathBuf, AsrError> {
    Pipeline::new(settings, provider, on_stage)
        .run_with_transcript(input, media_name, data_root, transcript, export)
}

fn quiet_finder<'a>(
    wav: &'a Path,
    hits: &'a std::cell::Cell<usize>,
) -> impl FnMut(f32) -> Option<f32> + 'a {
    move |around| {
        let point = crate::media::quiet_point_near(wav, around, vad::QUIET_SEARCH_HALF_SEC)
            .ok()
            .flatten();
        if point.is_some() {
            hits.set(hits.get() + 1);
        }
        point
    }
}

struct ConvertedAudio {
    work_dir: PathBuf,
    wav_path: PathBuf,
    duration: f32,
    chunk_sec: f32,

    owns_scratch: bool,
}

impl ConvertedAudio {
    fn chunk_tmp(&self) -> PathBuf {
        self.work_dir.join("chunk_tmp.wav")
    }
}

impl Drop for ConvertedAudio {
    fn drop(&mut self) {
        if !self.owns_scratch || crate::task::keep_scratch() {
            return;
        }
        let _ = std::fs::remove_dir_all(&self.work_dir);
    }
}

fn output_stem(media_stem: &str, transcript: Option<&TranscriptInput>) -> String {
    if transcript.is_some() {
        format!("{media_stem}.aligned")
    } else {
        media_stem.to_string()
    }
}
struct VadPlan {
    chunks: Vec<vad::Chunk>,
    speech_segments: Vec<(f64, f64)>,
    vad_refine: bool,
}

struct AsrOutput {
    transcripts: Vec<ChunkTranscript>,
}

struct AlignOutput {
    words: Vec<WordToken>,
    /// 与 `words` 等长：标记由错误或空对齐回落的整段粗时间词，避免 VAD 精修误删。
    protected: Vec<bool>,
}

struct ExportInput<'a> {
    input: &'a Path,
    media_name: &'a str,
    data_root: &'a Path,
    speech_segments: Vec<(f64, f64)>,
    vad_refine: bool,
    transcript: Option<&'a TranscriptInput>,

    /// 要不要 .txt（`None` = 这一趟不要）。转写路径只用它当开关，正文由句子流
    /// 生成（与字幕同源）；文稿匹配路径照抄这里的内容，因为它就是用户原稿。
    txt_body: Option<String>,
    /// 任务启动时固化的压制样式快照，避免长任务期间预设被删/复用 id 后烧错样式。
    burn_style: Option<crate::subtitle::styled::AssStyle>,
    /// 已测得的音频时长（秒），用于 LRC `[length:mm:ss]` 标签。
    duration_sec: Option<f64>,
}

struct BurnPlan {
    video: PathBuf,
    out_dir: PathBuf,
    stem: String,
    ass_text: String,
    fonts_dir: Option<PathBuf>,
    duration_sec: Option<f64>,
}

struct ProgressSink<'a> {
    inner: std::sync::Mutex<Box<dyn FnMut(StageUpdate) + Send + 'a>>,
}

impl<'a> ProgressSink<'a> {
    fn new(f: impl FnMut(StageUpdate) + Send + 'a) -> Self {
        Self {
            inner: std::sync::Mutex::new(Box::new(f)),
        }
    }

    fn send(&self, update: StageUpdate) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard(update);
    }
}

struct Pipeline<'a> {
    settings: &'a Settings,
    provider: &'a dyn EngineProvider,
    on_stage: ProgressSink<'a>,
    cancel: CancelToken,
}

impl<'a> Pipeline<'a> {
    fn new(
        settings: &'a Settings,
        provider: &'a dyn EngineProvider,
        on_stage: impl FnMut(StageUpdate) + Send + 'a,
    ) -> Self {
        Self {
            settings,
            provider,
            on_stage: ProgressSink::new(on_stage),
            cancel: CancelToken::default(),
        }
    }

    fn with_cancel(mut self, cancel: &CancelToken) -> Self {
        self.cancel = cancel.clone();
        self
    }

    fn emit(&self, update: StageUpdate) {
        self.on_stage.send(update);
    }

    fn run(
        self,
        input: &Path,
        media_name: &str,
        data_root: &Path,
        export: ProcessExportOptions,
    ) -> Result<PathBuf, AsrError> {
        let mut work = WorkStore::open(data_root, input, TaskKind::Transcribe, self.settings)?;
        let started = std::time::Instant::now();
        let outcome = self.run_inner(input, media_name, data_root, &mut work, export);

        work.add_attempt_ms(started.elapsed().as_millis() as u64);
        outcome
    }

    fn run_inner(
        &self,
        input: &Path,
        media_name: &str,
        data_root: &Path,
        work: &mut WorkStore,
        export: ProcessExportOptions,
    ) -> Result<PathBuf, AsrError> {
        let plan = PipelinePlan::for_transcribe(self.settings, &export);
        let burn_style = self
            .settings
            .burn_style_snapshot
            .clone()
            .or_else(|| snapshot_burn_style(self.settings, data_root));
        if plan.needs_aligner()
            && let Some(id) = self.settings.effective_aligner()
        {
            check_model_dir(id, &self.settings.aligner_model_dir)?;
        }

        if plan.runs_rough_transcribe() {
            check_hotword_model_dir(&self.settings.resolved_sensevoice_model_dir())?;
        }
        self.cancel.check()?;
        let t = std::time::Instant::now();
        let conv = self.stage_prepare(input, work)?;
        work.add_stage_ms(AsrStage::Converting.key(), ms_of(t));
        self.cancel.check()?;
        let t = std::time::Instant::now();
        let vad = self.stage_vad_plan(&conv, work)?;
        work.add_stage_ms(AsrStage::Planning.key(), ms_of(t));

        self.cancel.check()?;
        let t = std::time::Instant::now();
        let pending_chunks: Vec<usize> = (0..vad.chunks.len())
            .filter(|&i| !work.is_committed(StageKey::chunk(i)))
            .collect();
        let hotword_contexts = self.stage_rough_transcribe(&plan, &conv, &vad, &pending_chunks)?;
        if hotword_contexts.is_some() {
            work.add_stage_ms(AsrStage::RoughTranscribing.key(), ms_of(t));
        }
        self.cancel.check()?;
        let asr = self.stage_transcribe_all(&conv, &vad, hotword_contexts.as_ref(), work)?;
        let txt_body = self.txt_body(&asr);
        if !plan.wants_timed_output() {
            let t = std::time::Instant::now();
            let output = self.stage_export_txt_only(input, media_name, txt_body);
            work.add_stage_ms(AsrStage::Exporting.key(), ms_of(t));
            return output;
        }
        self.cancel.check()?;
        let mut align = match plan.timing() {
            TimingSource::Native => self.native_timeline(&asr),
            TimingSource::Aligner(id) => self.stage_align_all(id, &conv, &vad, &asr, work)?,
        };
        if vad.vad_refine {
            align.words = Self::refine_words_with_protected(
                align.words,
                &vad.speech_segments,
                &align.protected,
            );
        }
        self.cancel.check()?;
        let t = std::time::Instant::now();
        let (output, burn_plan) = self.stage_export_with_burn_plan(
            ExportInput {
                input,
                media_name,
                data_root,
                vad_refine: vad.vad_refine,
                speech_segments: vad.speech_segments,
                transcript: None,
                txt_body,
                burn_style,
                duration_sec: (conv.duration > 0.0).then_some(conv.duration as f64),
            },
            align,
            export,
        )?;
        work.add_stage_ms(AsrStage::Exporting.key(), ms_of(t));
        self.run_burn_plan(burn_plan, work)?;
        Ok(output)
    }

    /// 这段时间跨度是否就是整个文件（`[0, duration]`）。精修规划会把首尾
    /// 静音裁掉，一个块也可能整体平移；只有恰好覆盖全文件时，引擎拿到的
    /// 时间才能不切片直接用，否则必须切片并按块起点回偏移。
    fn span_is_whole_file(start_sec: f64, end_sec: f64, duration_sec: f64) -> bool {
        start_sec <= 1e-4 && end_sec >= duration_sec - 1e-4
    }

    /// 按压缩映射把一块音频拼成压缩 wav：保留片段照原样搬运，片段间填接缝静音。
    fn build_compressed_chunk_wav(
        src: &Path,
        map: &vad::CompressionMap,
        out_wav: &Path,
    ) -> Result<(), MediaError> {
        if let Some(parent) = out_wav.parent() {
            std::fs::create_dir_all(parent)?;
        }
        use std::io::{Seek, SeekFrom, Write};
        let (data_offset, total_samples) = crate::media::read_packed_pcm16_mono_span(src)?;
        let sr = f64::from(crate::media::TARGET_SAMPLE_RATE);
        // 映射表按块界建，块界超过了音频尾（多出的垫边）时音频会比映射表短，
        // 回映射后的词时间就会飘到媒体之外。这里直接报错，不静默写短文件。
        // 容差要跟块界的 f32 精度走：几小时的媒体上 f32 的 1 ulp 就超过 1ms，
        // 固定 1e-3 会误报这种舍入误差；容差内的超出量在写出时直接截到尾。
        let audio_end = total_samples as f64 / sr;
        let tol = (audio_end * f64::from(f32::EPSILON) * 4.0).max(1e-3);
        if let Some((_, oe, _)) = map.pieces().last()
            && *oe > audio_end + tol
        {
            return Err(MediaError::Wav(format!(
                "compressed chunk asks for {oe:.3}s but {} ends at {audio_end:.3}s",
                src.display()
            )));
        }
        let seam_samples = (vad::REFINE_SEAM_SEC * sr).round() as u64;
        let mut total_out_samples = 0u64;
        for (idx, (os, oe, _cs)) in map.pieces().iter().enumerate() {
            if idx > 0 {
                total_out_samples = total_out_samples
                    .checked_add(seam_samples)
                    .ok_or_else(|| MediaError::Wav("compressed chunk length overflow".into()))?;
            }
            let start_i = (os * sr).round() as u64;
            let remaining = total_samples.saturating_sub(start_i);
            let n = (((oe - os) * sr).round() as u64).min(remaining);
            total_out_samples = total_out_samples
                .checked_add(n)
                .ok_or_else(|| MediaError::Wav("compressed chunk length overflow".into()))?;
        }
        let total_out_u32 = u32::try_from(total_out_samples)
            .map_err(|_| MediaError::Wav("compressed chunk exceeds 4 GiB limit".into()))?;
        let file = std::fs::File::create(out_wav)
            .map_err(|e| MediaError::Wav(format!("create {}: {e}", out_wav.display())))?;
        let mut writer = std::io::BufWriter::with_capacity(crate::media::PCM_IO_BUF_BYTES, file);
        crate::media::write_pcm16_mono_wav_header(
            &mut writer,
            crate::media::TARGET_SAMPLE_RATE,
            total_out_u32,
        )?;
        let mut raw = std::fs::File::open(src)
            .map_err(|e| MediaError::Wav(format!("open {}: {e}", src.display())))?;
        let mut buf = vec![0u8; crate::media::PCM_IO_BUF_BYTES];
        for (idx, (os, oe, _cs)) in map.pieces().iter().enumerate() {
            if idx > 0 {
                crate::media::write_zero_pcm_samples(&mut writer, seam_samples)?;
            }
            let start_i = (os * sr).round() as u64;
            let remaining = total_samples.saturating_sub(start_i);
            let n = (((oe - os) * sr).round() as u64).min(remaining);
            if n == 0 {
                continue;
            }
            let offset = data_offset
                .checked_add(start_i * 2)
                .ok_or_else(|| MediaError::Wav("wav seek offset overflow".into()))?;
            raw.seek(SeekFrom::Start(offset))
                .map_err(|e| MediaError::Wav(format!("seek: {e}")))?;
            crate::media::copy_pcm_bytes(&mut raw, &mut writer, n * 2, &mut buf)?;
        }
        writer
            .flush()
            .map_err(|e| MediaError::Wav(format!("flush {}: {e}", out_wav.display())))?;
        Ok(())
    }

    /// 块内文本：按文字系统拼接（汉字之间不插空格，拉丁词之间插空格）。
    fn block_text(words: &[WordToken], idxs: &[usize]) -> String {
        crate::sentence_boundary::join_words(idxs.iter().map(|&wi| words[wi].word.as_str()))
    }

    /// 把粗对齐的词按中点归属到对齐块。
    ///
    /// 中点落在块内（含垫边）算锚点；块间空隙里的孤词归下一锚点块（在长静音里
    /// 被粗对齐提前停放的词，其真实归属是随后的语音块），末尾孤词归最后一块。
    /// 归属再按词序单调夹紧：不越过前一已归属块，也不越过下一锚点块。
    fn assign_words_to_blocks(words: &[WordToken], blocks: &[(f64, f64)]) -> Vec<Vec<usize>> {
        if blocks.is_empty() {
            return vec![(0..words.len()).collect()];
        }
        // 锚点：中点落在块垫边范围内的词。垫边是切块时给字头字尾留的上下文，
        // 粗时间落在垫边区里的词仍属于该块，不能当孤词推给下一块（否则会被
        // 强制对齐到下一块的音频上，条尾拉出整段静音）。
        let anchors: Vec<Option<usize>> = words
            .iter()
            .map(|w| {
                let mid = (w.start + w.end) / 2.0;
                blocks.iter().position(|(bs, be)| {
                    mid >= *bs - vad::REFINE_PAD_SEC && mid <= *be + vad::REFINE_PAD_SEC
                })
            })
            .collect();
        let mut next_anchor: Vec<Option<usize>> = vec![None; words.len()];
        let mut nxt: Option<usize> = None;
        for i in (0..words.len()).rev() {
            next_anchor[i] = nxt;
            if anchors[i].is_some() {
                nxt = anchors[i];
            }
        }
        let last = blocks.len() - 1;
        let mut groups: Vec<Vec<usize>> = vec![Vec::new(); blocks.len()];
        let mut prev_block = 0usize;
        for wi in 0..words.len() {
            let desired = anchors[wi].or(next_anchor[wi]).unwrap_or(last);
            let hi = next_anchor[wi].unwrap_or(last).max(prev_block);
            let b = desired.clamp(prev_block, hi);
            groups[b].push(wi);
            prev_block = b;
        }
        groups
    }

    /// VAD 精修（词级）：按规划阶段的语音段把词归属到窗口，丢弃落在长静音区
    /// 的词（多为幻觉），保留词的时间戳夹进窗口。无语音段时原样保留。
    #[cfg(test)]
    fn refine_words(words: Vec<WordToken>, segments: &[(f64, f64)]) -> Vec<WordToken> {
        Self::refine_words_with_protected(words, segments, &[])
    }

    fn refine_words_with_protected(
        words: Vec<WordToken>,
        segments: &[(f64, f64)],
        protected: &[bool],
    ) -> Vec<WordToken> {
        let total = words.len();
        let times: Vec<(f64, f64)> = words.iter().map(|w| (w.start, w.end)).collect();
        let refined = vad::refine_word_times(&times, segments);
        let kept: Vec<WordToken> = words
            .into_iter()
            .zip(refined)
            .enumerate()
            .filter_map(|(idx, (w, t))| {
                if protected.get(idx).copied().unwrap_or(false) {
                    return Some(w);
                }
                t.map(|(s, e)| WordToken {
                    word: w.word,
                    start: s,
                    end: e,
                })
            })
            .collect();
        let dropped = total - kept.len();
        if dropped > 0 {
            trace_log(format!(
                "vad refine: dropped {dropped} word(s) outside speech"
            ));
        }
        kept
    }

    fn native_timeline(&self, asr: &AsrOutput) -> AlignOutput {
        let mut words: Vec<WordToken> = Vec::new();
        for seg in &asr.transcripts {
            match seg.words.as_deref() {
                Some(tokens) if !tokens.is_empty() => {
                    words.extend(tokens.iter().map(|token| WordToken {
                        word: token.t.clone(),
                        start: token.s,
                        end: token.e,
                    }));
                }
                _ => {
                    let text = seg.text.trim();
                    if !text.is_empty() {
                        words.push(timeline::place_whole(text, seg.start_sec, seg.end_sec));
                    }
                }
            }
        }
        let protected = vec![false; words.len()];
        AlignOutput { words, protected }
    }

    fn txt_body(&self, asr: &AsrOutput) -> Option<String> {
        if !self.settings.output_txt {
            return None;
        }
        let body = txt::body_from_chunks(
            asr.transcripts.iter().map(|t| t.text.as_str()),
            self.settings
                .text_script_for(&to_lang_key(&self.settings.language))
                .unwrap_or(crate::text_script::TextScript::Original),
        );
        if !self.settings.subtitle_beautify {
            return Some(body);
        }
        // 美化作用于成稿文本，不该因为这条路径没有字幕就不生效。
        let mut polished = String::with_capacity(body.len());
        for line in body.lines() {
            polished.push_str(&crate::subtitle::polish::polish_text(line));
            polished.push('\n');
        }
        Some(polished)
    }

    fn stage_export_txt_only(
        &self,
        input: &Path,
        media_name: &str,
        txt_body: Option<String>,
    ) -> Result<PathBuf, AsrError> {
        self.emit(StageUpdate::new(AsrStage::Exporting));
        let body = txt_body.ok_or_else(|| AsrError::Other(t(i18n::ERR_NO_OUTPUT_FORMAT).into()))?;
        if body.trim().is_empty() {
            return Err(AsrError::EmptyTxtBody);
        }
        let fallback_dir = self.settings.resolved_output_dir();
        let target_dir = self.settings.srt_target_dir(input);
        let stem = media_stem(Path::new(media_name));
        let path = write_export_file(&target_dir, &fallback_dir, &stem, "txt", &body)?;
        if self.settings.output_burn_mp4
            && crate::media::media_kind(input) == crate::media::MediaKind::Video
        {
            self.emit(
                StageUpdate::new(AsrStage::Exporting).with_warning(i18n::burn_skipped_txt_only()),
            );
            self.cancel.check()?;
        }
        Ok(path)
    }

    fn run_with_transcript(
        &self,
        input: &Path,
        media_name: &str,
        data_root: &Path,
        transcript: &TranscriptInput,
        export: ProcessExportOptions,
    ) -> Result<PathBuf, AsrError> {
        let mut work = WorkStore::open(data_root, input, TaskKind::Transcript, self.settings)?;
        let started = std::time::Instant::now();
        let outcome = self
            .run_with_transcript_inner(input, media_name, data_root, &mut work, transcript, export);
        work.add_attempt_ms(started.elapsed().as_millis() as u64);
        outcome
    }

    fn run_with_transcript_inner(
        &self,
        input: &Path,
        media_name: &str,
        data_root: &Path,
        work: &mut WorkStore,
        transcript: &TranscriptInput,
        export: ProcessExportOptions,
    ) -> Result<PathBuf, AsrError> {
        if !crate::settings::timed_output_selected(
            self.settings.output_srt,
            self.settings.output_vtt,
            self.settings.output_ass,
            self.settings.output_lrc,
        ) {
            return Err(AsrError::TranscriptRequiresTimedOutput);
        }
        if transcript.text.trim().is_empty() {
            return Err(AsrError::EmptyTranscript);
        }
        let burn_style = self
            .settings
            .burn_style_snapshot
            .clone()
            .or_else(|| snapshot_burn_style(self.settings, data_root));

        check_model_dir(
            crate::plan::TRANSCRIPT_ALIGNER,
            &self.settings.transcript_aligner_dir(),
        )?;
        self.cancel.check()?;
        let t = std::time::Instant::now();
        let conv = self.stage_prepare(input, work)?;
        work.add_stage_ms(AsrStage::Converting.key(), ms_of(t));
        self.cancel.check()?;
        let speech_segments: Vec<(f64, f64)> = if self.settings.vad_refine {
            match vad::run_vad(&conv.wav_path) {
                Ok(speech) => speech
                    .iter()
                    .map(|(s, e)| (f64::from(*s), f64::from(*e)))
                    .collect(),
                Err(e) => {
                    trace_log(format!(
                        "vad refine: VAD failed, transcript align falls back to plain: {e}"
                    ));
                    Vec::new()
                }
            }
        } else {
            Vec::new()
        };
        let align = self.stage_align_transcript(&conv, &transcript.text, work, &speech_segments)?;
        // 文稿路径不做删词式后过滤：删掉的词会让「文稿行↔词」对齐错位、
        // 把后续条目整体拉长。块式对齐已把词压进片段，剩余越界只靠
        // 导出层的重叠钳制兜底。

        // 文稿匹配只加时间轴：正文照抄原稿（行尾统一、补结尾换行），
        // 不重排、不按句末标点重新断行，也不套美化。
        let txt_body = self
            .settings
            .output_txt
            .then(|| txt::verbatim(&transcript.text));

        let t = std::time::Instant::now();
        let (output, burn_plan) = self.stage_export_with_burn_plan(
            ExportInput {
                input,
                media_name,
                data_root,
                speech_segments,
                vad_refine: self.settings.vad_refine,
                transcript: Some(transcript),
                txt_body,
                burn_style,
                duration_sec: (conv.duration > 0.0).then_some(conv.duration as f64),
            },
            align,
            export,
        )?;
        work.add_stage_ms(AsrStage::Exporting.key(), ms_of(t));
        self.run_burn_plan(burn_plan, work)?;
        Ok(output)
    }

    fn stage_prepare(
        &self,
        input: &Path,
        work: &mut WorkStore,
    ) -> Result<ConvertedAudio, AsrError> {
        let mut conv = ConvertedAudio {
            work_dir: work.dir().to_path_buf(),
            wav_path: work.wav(),
            duration: 0.0,
            chunk_sec: self
                .settings
                .chunk_target_seconds_of(self.settings.selected_asr_id())
                as f32,
            owns_scratch: false,
        };

        self.emit(StageUpdate::new(AsrStage::Converting));

        if let Some((wav, duration)) = work.completed_wav() {
            trace_log(format!(
                "resume: reuse converted wav {:.3}s ({})",
                duration,
                wav.display()
            ));
            conv.duration = duration as f32;
            conv.wav_path = wav;
            return Ok(conv);
        }

        let wav_path = conv.wav_path.clone();
        convert_to_16k_mono_wav_cancellable(input, &wav_path, &|| self.cancel.is_cancelled())
            .map_err(|e| match e {
                MediaError::Cancelled => AsrError::Cancelled,
                other => AsrError::Media(other),
            })?;
        conv.duration = wav_duration_sec(&wav_path)
            .ok_or_else(|| AsrError::Other(t(i18n::ERR_READ_DURATION).into()))?
            as f32;
        conv.wav_path = wav_path;
        work.set_duration(conv.duration as f64);
        trace_log(format!(
            "converted: {:.3}s mono 16 kHz; work_dir={} keep_scratch={}",
            conv.duration,
            conv.work_dir.display(),
            crate::task::keep_scratch(),
        ));
        Ok(conv)
    }

    fn stage_vad_plan(
        &self,
        conv: &ConvertedAudio,
        work: &mut WorkStore,
    ) -> Result<VadPlan, AsrError> {
        self.emit(StageUpdate::new(AsrStage::Planning));
        if let Some(plan) = work.load_plan() {
            trace_log(format!(
                "resume: reuse plan ({} chunks) from {}",
                plan.chunks.len(),
                work.dir().display()
            ));
            return Ok(VadPlan {
                chunks: plan
                    .chunks
                    .into_iter()
                    .map(|(start, end)| vad::Chunk { start, end })
                    .collect(),
                speech_segments: plan.speech_segments,
                vad_refine: plan.vad_refine,
            });
        }

        let energy_cuts = std::cell::Cell::new(0usize);
        let mut quiet = quiet_finder(&conv.wav_path, &energy_cuts);

        let refine = self.settings.vad_refine;
        let (chunks, speech_segments) = if conv.duration > conv.chunk_sec || refine {
            let vad_res = if refine {
                vad::run_vad_with_aed(&conv.wav_path)
            } else {
                vad::run_vad(&conv.wav_path).map(|segments| vad::VadAedOutput {
                    segments,
                    dropped: 0,
                    dropped_sec: 0.0,
                })
            };
            match vad_res {
                Ok(vad::VadAedOutput {
                    segments: speech,
                    dropped: aed_dropped,
                    dropped_sec: aed_dropped_sec,
                }) => {
                    if refine {
                        trace_log(format!(
                            "aed refine: dropped={aed_dropped} ({aed_dropped_sec:.1}s)"
                        ));
                    }
                    let silences =
                        vad::speech_to_silences(&speech, conv.duration, vad::MIN_SILENCE_MICRO);
                    let planned = if refine {
                        vad::plan_chunks_refined(conv.duration, &speech, conv.chunk_sec)
                    } else {
                        vad::plan_chunks_with_quiet(
                            conv.duration,
                            &silences,
                            conv.chunk_sec,
                            &mut quiet,
                        )
                    };
                    trace_log(format!(
                        "vad: duration={:.1}s speech={} silence_gaps={} chunks={}",
                        conv.duration,
                        speech.len(),
                        silences.len(),
                        planned.len(),
                    ));
                    let pairs: Vec<(f64, f64)> =
                        speech.iter().map(|&(s, e)| (s as f64, e as f64)).collect();
                    (planned, pairs)
                }
                Err(e) => {
                    trace_log(format!(
                        "VAD failed, falling back to {:.0}s fixed chunks: {e}",
                        conv.chunk_sec
                    ));
                    (
                        vad::plan_chunks_with_quiet(conv.duration, &[], conv.chunk_sec, &mut quiet),
                        Vec::new(),
                    )
                }
            }
        } else {
            (
                vec![vad::Chunk {
                    start: 0.0,
                    end: conv.duration,
                }],
                vec![(0.0, conv.duration as f64)],
            )
        };

        let multi_chunk = chunks.len() > 1;

        trace_log(format!(
            "plan: duration={:.1}s chunk_target={:.0}s chunks={} energy_cuts={}",
            conv.duration,
            conv.chunk_sec,
            chunks.len(),
            energy_cuts.get(),
        ));
        for (i, c) in chunks.iter().enumerate() {
            trace_log(format!(
                "plan#{i} {:.3}-{:.3} ({:.1}s)",
                c.start,
                c.end,
                c.end - c.start
            ));
        }

        work.save_plan(&PlanRecord {
            duration_secs: conv.duration as f64,
            chunk_sec: self
                .settings
                .chunk_target_seconds_of(self.settings.selected_asr_id()),
            chunks: chunks.iter().map(|c| (c.start, c.end)).collect(),
            speech_segments: speech_segments.clone(),
            multi_chunk,
            vad_refine: refine,
        });
        Ok(VadPlan {
            chunks,
            speech_segments,
            vad_refine: refine,
        })
    }

    fn stage_rough_transcribe(
        &self,
        plan: &PipelinePlan,
        conv: &ConvertedAudio,
        vad: &VadPlan,
        pending_indices: &[usize],
    ) -> Result<Option<std::collections::HashMap<usize, String>>, AsrError> {
        if pending_indices.is_empty() || !plan.runs_rough_transcribe() {
            return Ok(None);
        }

        let Some(run) = self.settings.hotword_run.as_ref() else {
            return Ok(None);
        };
        let index = crate::hotword::HotwordIndex::new(&run.text, run.threshold);
        if index.is_empty() {
            return Ok(None);
        }
        self.emit(StageUpdate::new(AsrStage::RoughTranscribing));
        let mut rough = self
            .provider
            .load_rough_asr()
            .map_err(|e| AsrError::LoadRoughAsr(e.message().to_string()))?;
        let chunks: Vec<(f32, f32)> = pending_indices
            .iter()
            .map(|&i| {
                let chunk = &vad.chunks[i];
                (chunk.start, chunk.end)
            })
            .collect();
        let texts = rough
            .transcribe_chunks(&conv.wav_path, &chunks)
            .map_err(|e| AsrError::Other(e.message().to_string()))?;
        drop(rough);

        let top_k = run.top_k;
        let contexts: std::collections::HashMap<usize, String> = pending_indices
            .iter()
            .copied()
            .zip(texts.iter())
            .map(|(chunk_idx, text)| {
                let words: Vec<String> = index
                    .recall(text, top_k)
                    .into_iter()
                    .map(|(word, _score)| word)
                    .collect();
                (chunk_idx, crate::hotword::context_line(&words))
            })
            .collect();
        Ok(Some(contexts))
    }

    fn stage_transcribe_all(
        &self,
        conv: &ConvertedAudio,
        vad: &VadPlan,
        hotword_contexts: Option<&std::collections::HashMap<usize, String>>,
        work: &mut WorkStore,
    ) -> Result<AsrOutput, AsrError> {
        // 策略层只给规范语种键；每个引擎自己映射成它那套方言。
        let force_lang = to_lang_key(&self.settings.language);
        let total = vad.chunks.len().max(1);
        let producer = Producer {
            model: self.settings.selected_asr_id().as_str().to_owned(),
            backend: self.settings.backend.clone(),
            ms: 0,
        };
        let mut todo: Vec<usize> = Vec::new();
        let mut by_chunk: Vec<Vec<ChunkSegment>> = vec![Vec::new(); vad.chunks.len()];
        // 音频秒数口径的进度：chunk 时长不均，计数只是粗代理。
        let total_audio: f64 = vad.chunks.iter().map(|c| (c.end - c.start) as f64).sum();
        let mut audio_done: f64 = 0.0;
        for (i, slot) in by_chunk.iter_mut().enumerate() {
            self.cancel.check()?;
            match work.read_committed::<ChunkRecord>(StageKey::chunk(i)) {
                Some(record) => {
                    *slot = record.segments;
                    audio_done += (vad.chunks[i].end - vad.chunks[i].start) as f64;
                }
                None => todo.push(i),
            }
        }
        let resumed = vad.chunks.len() - todo.len();
        if todo.is_empty() {
            if resumed > 0 {
                trace_log(format!("resume: {resumed} chunk(s) already transcribed"));
                self.emit(StageUpdate::with_chunk_and_audio(
                    AsrStage::Transcribing,
                    resumed,
                    total,
                    audio_done,
                    total_audio,
                ));
                self.cancel.check()?;
            }
            let transcripts: Vec<ChunkTranscript> = by_chunk
                .into_iter()
                .flatten()
                .map(chunk_transcript)
                .collect();
            if transcripts.is_empty() {
                return Err(AsrError::EmptyTranscribe(total));
            }
            return Ok(AsrOutput { transcripts });
        }

        // 前序分块需要重算时，先把其展开偏移之后的旧对齐记录持久化作废，
        // 避免该分块变为空段后，后续真实语音前移并静默复用旧的幻觉对齐结果。
        let first_recomputed = todo[0];
        let stale_align_from: usize = by_chunk[..first_recomputed].iter().map(Vec::len).sum();
        work.clear_stage_from(StageName::Align, stale_align_from)?;

        self.cancel.check()?;
        self.emit(StageUpdate::new(AsrStage::LoadingAsr));
        self.cancel.check()?;
        check_model_dir(
            self.settings.selected_asr_id(),
            &self.settings.asr_model_dir,
        )?;

        let load_start = std::time::Instant::now();
        let asr = self
            .provider
            .load_asr()
            .map_err(|e| AsrError::LoadAsr(e.message().to_string()))?;
        trace_log(format!(
            "asr model loaded in {} ms",
            load_start.elapsed().as_millis()
        ));
        work.add_stage_ms(AsrStage::LoadingAsr.key(), ms_of(load_start));
        self.cancel.check()?;
        if resumed > 0 {
            trace_log(format!("resume: {resumed} chunk(s) already transcribed"));
            self.emit(StageUpdate::with_chunk_and_audio(
                AsrStage::Transcribing,
                resumed,
                total,
                audio_done,
                total_audio,
            ));
            self.cancel.check()?;
        }

        let width = if self.settings.backend.eq_ignore_ascii_case("cpu")
            || !self.settings.asr_supports_batch()
        {
            1
        } else {
            self.settings.asr_batch_clamped()
        };
        let take = materialize_group_size(width);
        let mut empty_chunks: Vec<usize> = Vec::new();
        let mut failed_chunks: Vec<usize> = Vec::new();
        let mut warning_limiter = StageWarningLimiter::new(AsrStage::Transcribing);
        let mut settled = resumed;
        // 精修压缩映射按块登记（下标=chunk 号），结算/修复时把压缩域时间映回原始域。
        let mut maps: Vec<Option<vad::CompressionMap>> = vec![None; vad.chunks.len()];

        for group in todo.chunks(take) {
            self.cancel.check()?;
            let group_started = std::time::Instant::now();
            let group_total = group.len();

            let mut active_indices: Vec<usize> = Vec::with_capacity(group_total);
            let mut wavs: Vec<PathBuf> = Vec::with_capacity(group_total);
            let mut contexts: Vec<Option<&str>> = Vec::with_capacity(group_total);
            for &i in group {
                let chunk = &vad.chunks[i];
                let map = if vad.vad_refine {
                    vad::build_compression_map(
                        f64::from(chunk.start),
                        f64::from(chunk.end),
                        &vad.speech_segments,
                    )
                } else {
                    None
                };
                // 块不等于整个文件（精修单块裁掉首尾静音、或恢复切分出的子段）
                // 就必须切片：喂整文件时引擎的时间以文件头为原点，再加块起点
                // 会把整条时间轴平移。不能再拿 multi_chunk 当「要不要切片」的代理。
                let whole_file = Self::span_is_whole_file(
                    f64::from(chunk.start),
                    f64::from(chunk.end),
                    f64::from(conv.duration),
                );
                let path = if map.is_some() || !whole_file {
                    let p = conv.work_dir.join(format!("chunk_{i}.wav"));
                    let res = match &map {
                        Some(m) => Self::build_compressed_chunk_wav(&conv.wav_path, m, &p),
                        None => slice_wav(&conv.wav_path, chunk.start, chunk.end, &p).map(|_| ()),
                    };
                    if let Err(e) = res {
                        let _ = std::fs::remove_file(&p);
                        remove_owned_wavs(&wavs, &conv.wav_path);
                        return Err(AsrError::from(e));
                    }
                    p
                } else {
                    conv.wav_path.clone()
                };
                // 全零/直流死线/空采样段直接按空段结算，避免送进自回归模型触发退化与反复切半重试。
                if crate::media::is_digital_silence_wav(&path) {
                    trace_log(format!(
                        "asr chunk {}/{} span {:.3}-{:.3}s skipped (digital silence)",
                        i + 1,
                        total,
                        chunk.start,
                        chunk.end,
                    ));
                    if path != conv.wav_path {
                        let _ = std::fs::remove_file(&path);
                    }
                    work.commit_bytes(
                        StageKey::chunk(i),
                        &ChunkRecord {
                            i,
                            segments: Vec::new(),
                        },
                        &producer,
                    );
                    empty_chunks.push(i);
                    settled += 1;
                    audio_done += (chunk.end - chunk.start) as f64;
                    self.emit(StageUpdate::with_chunk_and_audio(
                        AsrStage::Transcribing,
                        settled,
                        total,
                        audio_done,
                        total_audio,
                    ));
                    continue;
                }
                trace_log(format!(
                    "asr chunk {}/{} span {:.3}-{:.3}s ({:.1}s) wav={}",
                    i + 1,
                    total,
                    chunk.start,
                    chunk.end,
                    chunk.end - chunk.start,
                    path.display(),
                ));
                maps[i] = map;
                active_indices.push(i);
                wavs.push(path);
                contexts.push(
                    hotword_contexts
                        .and_then(|all| all.get(&i))
                        .map(String::as_str),
                );
            }

            if active_indices.is_empty() {
                work.add_stage_ms(AsrStage::Transcribing.key(), ms_of(group_started));
                self.cancel.check()?;
                continue;
            }
            let active_total = active_indices.len();
            let reqs: Vec<TranscribeRequest<'_>> = (0..active_total)
                .map(|at| TranscribeRequest {
                    wav: &wavs[at],
                    language: &force_lang,
                    max_new_tokens: self.settings.max_new_tokens,
                    context: contexts[at],
                })
                .collect();

            let mut slots: Vec<Option<ChunkOutcome>> = (0..active_total).map(|_| None).collect();
            let mut on_item = |at: usize, result: &Result<Transcript, EngineError>| {
                let i = active_indices[at];
                let chunk = &vad.chunks[i];
                slots[at] = Some(match result {
                    Ok(report) if degenerate_transcript(report) => {
                        let had_context = contexts[at].is_some_and(|c| !c.is_empty());
                        ChunkOutcome::Repair(report.clone(), had_context)
                    }
                    Ok(report) => {
                        let segments = self.settle_chunk(
                            work,
                            &producer,
                            i,
                            chunk,
                            &force_lang,
                            report,
                            maps[i].as_ref(),
                        );
                        if segments.is_empty() {
                            empty_chunks.push(i);
                        }
                        settled += 1;
                        audio_done += (chunk.end - chunk.start) as f64;
                        self.emit(StageUpdate::with_chunk_and_audio(
                            AsrStage::Transcribing,
                            settled,
                            total,
                            audio_done,
                            total_audio,
                        ));
                        ChunkOutcome::Settled(segments)
                    }
                    Err(e) => {
                        settled += 1;
                        audio_done += (chunk.end - chunk.start) as f64;
                        self.emit(StageUpdate::with_chunk_and_audio(
                            AsrStage::Transcribing,
                            settled,
                            total,
                            audio_done,
                            total_audio,
                        ));
                        ChunkOutcome::Failed(e.clone())
                    }
                });
            };
            let results = {
                let should_stop = || self.cancel.is_cancelled();
                asr.transcribe_batch_with(
                    &reqs,
                    BatchHooks {
                        width,
                        on_item: &mut on_item,
                        should_stop: &should_stop,
                    },
                )
            };

            let cancelled = self.cancel.is_cancelled();
            // 先整批扫描 GPU 致命错误（同时核查 slots 与返回值 results，防引擎漏调 on_item），
            // 确保修复或跳过单块之前就能把设备丢失/显存不足交回 retry_on_cpu。
            for (at, slot) in slots.iter().enumerate() {
                let i = active_indices[at];
                let gpu_err = match slot {
                    Some(ChunkOutcome::Failed(e)) if is_gpu_fatal_error(e.message()) => {
                        Some(e.message().to_string())
                    }
                    _ => match results.get(at) {
                        Some(Err(e)) if is_gpu_fatal_error(e.message()) => {
                            Some(e.message().to_string())
                        }
                        _ => None,
                    },
                };
                if let Some(msg) = gpu_err {
                    remove_owned_wavs(&wavs, &conv.wav_path);
                    self.cancel.check()?;
                    return Err(AsrError::TranscribeChunk(i + 1, msg));
                }
            }

            let mut failure: Option<AsrError> = None;
            for (at, slot) in slots.into_iter().enumerate() {
                let i = active_indices[at];
                match slot {
                    Some(ChunkOutcome::Settled(segments)) => by_chunk[i] = segments,
                    Some(ChunkOutcome::Repair(report, had_context)) if !cancelled => {
                        if let Err(err) = self.cancel.check() {
                            remove_owned_wavs(&wavs, &conv.wav_path);
                            return Err(err);
                        }
                        let segments = match self.repair_chunk(
                            asr.as_ref(),
                            conv,
                            work,
                            &producer,
                            i,
                            total,
                            settled,
                            audio_done,
                            total_audio,
                            &vad.chunks[i],
                            &force_lang,
                            report,
                            had_context,
                            &wavs[at],
                            maps[i].as_ref(),
                            vad.vad_refine,
                            &vad.speech_segments,
                            &mut warning_limiter,
                        ) {
                            Ok(segments) => segments,
                            Err(err) => {
                                remove_owned_wavs(&wavs, &conv.wav_path);
                                return Err(err);
                            }
                        };
                        if segments.is_empty() {
                            empty_chunks.push(i);
                        }
                        by_chunk[i] = segments;
                        settled += 1;
                        audio_done += (vad.chunks[i].end - vad.chunks[i].start) as f64;
                        self.emit(StageUpdate::with_chunk_and_audio(
                            AsrStage::Transcribing,
                            settled,
                            total,
                            audio_done,
                            total_audio,
                        ));
                    }
                    Some(ChunkOutcome::Repair(..)) => {}
                    Some(ChunkOutcome::Failed(e)) => {
                        if !cancelled {
                            let chunk = &vad.chunks[i];
                            let msg = e.message().to_string();
                            trace_log(format!(
                                "asr chunk {}/{} span {:.3}-{:.3}s failed and skipped: {msg}",
                                i + 1,
                                total,
                                chunk.start,
                                chunk.end,
                            ));
                            // 非致命单块错误只留空在内存、不落盘 commit：成功时 work 会被清理，
                            // 若后续取消或 GPU 故障触发续跑，跳过块仍有机会重试。
                            failed_chunks.push(i);
                            if let Err(err) = warning_limiter.record(
                                self,
                                settled,
                                total,
                                i18n::asr_chunk_skipped(
                                    f64::from(chunk.start),
                                    f64::from(chunk.end),
                                    &msg,
                                ),
                                Some(&msg),
                            ) {
                                remove_owned_wavs(&wavs, &conv.wav_path);
                                return Err(err);
                            }
                        }
                    }
                    None => {
                        if !cancelled && failure.is_none() {
                            failure = Some(AsrError::TranscribeChunk(
                                i + 1,
                                i18n::asr_batch_short(results.len(), active_total),
                            ));
                        }
                    }
                }
            }

            remove_owned_wavs(&wavs, &conv.wav_path);
            work.add_stage_ms(AsrStage::Transcribing.key(), ms_of(group_started));
            self.cancel.check()?;
            if let Some(error) = failure {
                return Err(error);
            }
        }

        self.cancel.check()?;
        let transcripts: Vec<ChunkTranscript> = by_chunk
            .into_iter()
            .flatten()
            .map(chunk_transcript)
            .collect();
        if transcripts.is_empty() {
            if let Some(first_error) = warning_limiter.first_error.as_deref() {
                self.emit(
                    StageUpdate::with_chunk(AsrStage::Transcribing, settled, total).with_warning(
                        i18n::asr_all_chunks_failed(warning_limiter.total, total, first_error),
                    ),
                );
                self.cancel.check()?;
            } else {
                warning_limiter.finish(self, settled, total, i18n::asr_chunks_skipped_more)?;
            }
            return Err(AsrError::EmptyTranscribe(total));
        }
        warning_limiter.finish(self, settled, total, i18n::asr_chunks_skipped_more)?;
        if !failed_chunks.is_empty() {
            failed_chunks.sort_unstable();
            trace_log(format!(
                "asr skipped failed chunks: {}/{} indices={failed_chunks:?}",
                failed_chunks.len(),
                total,
            ));
        }
        if !empty_chunks.is_empty() {
            empty_chunks.sort_unstable();
            trace_log(format!(
                "asr skipped empty chunks: {}/{} indices={empty_chunks:?}",
                empty_chunks.len(),
                total,
            ));
        }

        Ok(AsrOutput { transcripts })
    }

    #[allow(clippy::too_many_arguments)]
    fn settle_chunk(
        &self,
        work: &mut WorkStore,
        producer: &Producer,
        i: usize,
        chunk: &vad::Chunk,
        force_lang: &str,
        report: &Transcript,
        map: Option<&vad::CompressionMap>,
    ) -> Vec<ChunkSegment> {
        self.settle_chunk_with_commit(work, producer, i, chunk, force_lang, report, map, true)
    }

    #[allow(clippy::too_many_arguments)]
    fn settle_chunk_with_commit(
        &self,
        work: &mut WorkStore,
        producer: &Producer,
        i: usize,
        chunk: &vad::Chunk,
        force_lang: &str,
        report: &Transcript,
        map: Option<&vad::CompressionMap>,
        commit: bool,
    ) -> Vec<ChunkSegment> {
        let text = clean_asr_text(&report.text);
        if text.is_empty() {
            if commit {
                work.commit_bytes(
                    StageKey::chunk(i),
                    &ChunkRecord {
                        i,
                        segments: Vec::new(),
                    },
                    producer,
                );
            }
            return Vec::new();
        }
        trace_log(format!(
            "asr#{} {:.3}-{:.3}s ({:.1}s) chars={} stop={:?}",
            i + 1,
            chunk.start,
            chunk.end,
            chunk.end - chunk.start,
            text.chars().count(),
            report.stop_reason
        ));
        // 词没盖住文本就整段不用词级时间戳：少字比粗时间轴严重得多。
        let native = report.words.as_deref().unwrap_or_default();
        let words: Option<Vec<TaskAlignToken>> =
            if words_cover_text(&text, native.iter().map(|token| token.text.as_str())) {
                Some(
                    native
                        .iter()
                        .map(|token| {
                            let (rel_s, rel_e) = match map {
                                Some(m) => (
                                    m.map_start(token.start_sec) - f64::from(chunk.start),
                                    m.map_end(token.end_sec) - f64::from(chunk.start),
                                ),
                                None => (token.start_sec, token.end_sec),
                            };
                            let placed = timeline::place_aligned(
                                &token.text,
                                chunk.start as f64,
                                rel_s,
                                rel_e,
                            );
                            TaskAlignToken {
                                t: placed.word,
                                s: placed.start,
                                e: placed.end,
                            }
                        })
                        .collect(),
                )
            } else {
                if report.words.is_some() {
                    trace_log(format!(
                        "asr#{} native words miss part of the text → whole-span fallback",
                        i + 1
                    ));
                }
                None
            };
        let segment = ChunkSegment {
            start: chunk.start as f64,
            end: chunk.end as f64,
            text,
            lang: segment_lang(force_lang, report),
            words,
        };
        if commit {
            work.commit_bytes(
                StageKey::chunk(i),
                &ChunkRecord {
                    i,
                    segments: vec![segment.clone()],
                },
                producer,
            );
        }
        vec![segment]
    }

    #[allow(clippy::too_many_arguments)]
    fn repair_chunk(
        &self,
        asr: &dyn AsrEngine,
        conv: &ConvertedAudio,
        work: &mut WorkStore,
        producer: &Producer,
        i: usize,
        total: usize,
        settled: usize,
        audio_done: f64,
        total_audio: f64,
        chunk: &vad::Chunk,
        force_lang: &str,
        mut report: Transcript,
        had_context: bool,
        chunk_path: &Path,
        map: Option<&vad::CompressionMap>,
        vad_refine: bool,
        speech_segments: &[(f64, f64)],
        warning_limiter: &mut StageWarningLimiter,
    ) -> Result<Vec<ChunkSegment>, AsrError> {
        self.cancel.check()?;
        if had_context && degenerate_transcript(&report) {
            trace_log(format!(
                "asr#{} degenerate with context (stop={:?} raw={} chars) → retry without it",
                i + 1,
                report.stop_reason,
                report.raw_output.chars().count(),
            ));
            self.emit(StageUpdate::with_chunk_and_audio(
                AsrStage::Transcribing,
                settled,
                total,
                audio_done,
                total_audio,
            ));
            self.cancel.check()?;
            match asr.transcribe(TranscribeRequest {
                wav: chunk_path,
                language: force_lang,
                max_new_tokens: self.settings.max_new_tokens,
                context: None,
            }) {
                Ok(retry) if !degenerate_transcript(&retry) => {
                    self.cancel.check()?;
                    trace_log(format!("asr#{} recovered without context", i + 1));
                    report = retry;
                }
                Ok(_) => {
                    self.cancel.check()?;
                    trace_log(format!(
                        "asr#{} still degenerate without context; keeping the hotword result",
                        i + 1
                    ));
                }
                Err(e) => {
                    self.cancel.check()?;
                    let msg = e.message().to_string();
                    if is_gpu_fatal_error(&msg) {
                        return Err(AsrError::TranscribeChunk(i + 1, msg));
                    }
                    trace_log(format!(
                        "asr#{} hotword-free retry failed ({msg}); keeping initial text",
                        i + 1
                    ));
                    warning_limiter.record(
                        self,
                        settled,
                        total,
                        i18n::asr_hotword_retry_skipped(
                            f64::from(chunk.start),
                            f64::from(chunk.end),
                            &msg,
                        ),
                        Some(&msg),
                    )?;
                }
            }
            self.cancel.check()?;
        }
        let text = clean_asr_text(&report.text);
        let mut had_decode_error = false;

        if degenerate_transcript(&report) {
            let chunk_tmp = conv.chunk_tmp();
            let is_cancelled = || self.cancel.is_cancelled();
            let mut remaining = MAX_SPLIT_CALLS;
            let mut decode_span = |lo: f32, hi: f32| -> Result<Transcript, AsrError> {
                self.cancel.check()?;
                self.emit(StageUpdate::with_chunk_and_audio(
                    AsrStage::Transcribing,
                    settled,
                    total,
                    audio_done,
                    total_audio,
                ));
                let child_map = if vad_refine && !speech_segments.is_empty() {
                    let lo64 = f64::from(lo) - vad::REFINE_PAD_SEC;
                    let hi64 = f64::from(hi) + vad::REFINE_PAD_SEC;
                    if !speech_segments.iter().any(|(s, e)| *e > lo64 && *s < hi64) {
                        return Ok(Transcript {
                            text: String::new(),
                            raw_output: String::new(),
                            stop_reason: crate::engine::StopReason::Eos,
                            words: None,
                            detected_language: None,
                        });
                    }
                    vad::build_compression_map(f64::from(lo), f64::from(hi), speech_segments)
                } else {
                    None
                };
                match &child_map {
                    Some(cm) => Self::build_compressed_chunk_wav(&conv.wav_path, cm, &chunk_tmp)?,
                    None => slice_wav(&conv.wav_path, lo, hi, &chunk_tmp).map(|_| ())?,
                }
                if crate::media::is_digital_silence_wav(&chunk_tmp) {
                    trace_log(format!(
                        "asr#{} split span {:.3}-{:.3}s skipped (digital silence)",
                        i + 1,
                        lo,
                        hi,
                    ));
                    return Ok(Transcript {
                        text: String::new(),
                        raw_output: String::new(),
                        stop_reason: crate::engine::StopReason::Eos,
                        words: None,
                        detected_language: None,
                    });
                }
                let cap = split_retry_max_tokens(self.settings.max_new_tokens, hi - lo);
                self.cancel.check()?;
                let res = asr.transcribe(TranscribeRequest {
                    wav: chunk_tmp.as_path(),
                    language: force_lang,
                    max_new_tokens: cap,
                    context: None,
                });
                self.cancel.check()?;
                match res {
                    Ok(transcript) => Ok(transcript),
                    Err(e) => {
                        let msg = e.message().to_string();
                        if is_gpu_fatal_error(&msg) {
                            return Err(AsrError::TranscribeChunk(i + 1, msg));
                        }
                        had_decode_error = true;
                        trace_log(format!(
                            "asr#{} split span {:.3}-{:.3}s failed and skipped: {msg}",
                            i + 1,
                            lo,
                            hi,
                        ));
                        warning_limiter.record(
                            self,
                            settled,
                            total,
                            i18n::asr_chunk_skipped(f64::from(lo), f64::from(hi), &msg),
                            Some(&msg),
                        )?;
                        Ok(Transcript {
                            text: String::new(),
                            raw_output: String::new(),
                            stop_reason: crate::engine::StopReason::Eos,
                            words: None,
                            detected_language: None,
                        })
                    }
                }
            };
            let split_deadline =
                std::time::Instant::now() + std::time::Duration::from_secs(MAX_SPLIT_WALL_SEC);
            let split_res = recover_by_splitting(
                &mut decode_span,
                &is_cancelled,
                &mut remaining,
                Some(split_deadline),
                chunk.start,
                chunk.end,
                MAX_SPLIT_DEPTH,
            );
            let _ = std::fs::remove_file(&chunk_tmp);
            if let Some(parts) = split_res? {
                if !had_decode_error || !parts.is_empty() {
                    trace_log(format!(
                        "asr#{} degenerate (stop={:?}, {} chars) → recovered as {} piece(s) (partial_error={had_decode_error})",
                        i + 1,
                        report.stop_reason,
                        text.chars().count(),
                        parts.len(),
                    ));
                    let segments: Vec<ChunkSegment> = parts
                        .into_iter()
                        .map(|(lo, hi, piece)| ChunkSegment {
                            start: lo as f64,
                            end: hi as f64,
                            text: piece,
                            lang: segment_lang(force_lang, &report),
                            words: None,
                        })
                        .collect();
                    // 若切分途中丢过失败子段，仅在内存保留健康子段、不落盘 commit，
                    // 以免后续续跑把缺失子段永久固化。
                    if !had_decode_error {
                        work.commit_bytes(
                            StageKey::chunk(i),
                            &ChunkRecord {
                                i,
                                segments: segments.clone(),
                            },
                            producer,
                        );
                    }
                    return Ok(segments);
                }
                trace_log(format!(
                    "asr#{} all split children failed; retaining usable parent text ({} chars)",
                    i + 1,
                    text.chars().count(),
                ));
            }
            trace_log(format!(
                "asr#{} degenerate and unrecoverable (stop={:?}, {} chars)",
                i + 1,
                report.stop_reason,
                text.chars().count(),
            ));
            warning_limiter.record(
                self,
                settled,
                total,
                i18n::asr_span_incomplete(chunk.start as f64, chunk.end as f64),
                None,
            )?;
        }

        Ok(self.settle_chunk_with_commit(
            work,
            producer,
            i,
            chunk,
            force_lang,
            &report,
            map,
            !had_decode_error,
        ))
    }

    fn stage_align_all(
        &self,
        aligner_id: crate::model::ModelId,
        conv: &ConvertedAudio,
        vad: &VadPlan,
        asr: &AsrOutput,
        work: &mut WorkStore,
    ) -> Result<AlignOutput, AsrError> {
        let mut all_words: Vec<WordToken> = Vec::new();
        let mut protected: Vec<bool> = Vec::new();
        let mut preloaded: Vec<AlignRecord> = Vec::new();
        while preloaded.len() < asr.transcripts.len() {
            self.cancel.check()?;
            let idx = preloaded.len();
            match work.read_committed::<AlignRecord>(StageKey::align(idx)) {
                Some(record)
                    if !record.tokens.is_empty() || asr.transcripts[idx].text.trim().is_empty() =>
                {
                    preloaded.push(record)
                }
                _ => break,
            }
        }
        let done = preloaded.len();
        let producer = Producer {
            model: aligner_id.as_str().to_owned(),
            backend: self.settings.backend.clone(),
            ms: 0,
        };
        let needs_aligner = asr.transcripts.iter().skip(done).any(|seg| {
            let seg_dur = (seg.end_sec - seg.start_sec) as f32;
            seg_dur >= MIN_ALIGN_SEC && has_alignable_word(&seg.text)
        });
        let aligner = if needs_aligner {
            self.cancel.check()?;
            self.emit(StageUpdate::new(AsrStage::LoadingAligner));
            self.cancel.check()?;
            // 目录读运行期缓存：这条路径只会为「生效的对齐器」跑，缓存就是它的目录。
            check_model_dir(aligner_id, &self.settings.aligner_model_dir)?;
            let load_start = std::time::Instant::now();
            let aligner = self
                .provider
                .load_aligner(aligner_id)
                .map_err(|e| AsrError::LoadAligner(e.message().to_string()))?;
            trace_log(format!(
                "aligner model loaded in {} ms",
                load_start.elapsed().as_millis()
            ));
            work.add_stage_ms(AsrStage::LoadingAligner.key(), ms_of(load_start));
            self.cancel.check()?;
            Some(aligner)
        } else {
            None
        };
        if done > 0 {
            trace_log(format!("resume: {done} segment(s) already aligned"));
            self.emit(StageUpdate::with_chunk(
                AsrStage::Aligning,
                done,
                asr.transcripts.len().max(1),
            ));
            self.cancel.check()?;
        }
        for record in preloaded {
            self.cancel.check()?;
            let flag = record.whole_span_fallback;
            protected.extend(std::iter::repeat_n(flag, record.tokens.len()));
            all_words.extend(record.tokens.into_iter().map(|token| WordToken {
                word: token.t,
                start: token.s,
                end: token.e,
            }));
        }
        let mut align_limiter = StageWarningLimiter::new(AsrStage::Aligning);
        for (offset, seg) in asr.transcripts.iter().skip(done).enumerate() {
            let i = done + offset;
            self.cancel.check()?;
            // 报已完成数（段开始约等于 i）：段还在算时不能让比例先到 100%，
            // 否则剩余时间会被外推成 0。和转写「做完一块才报」同一语义。
            self.emit(StageUpdate::with_chunk(
                AsrStage::Aligning,
                i,
                asr.transcripts.len(),
            ));

            let seg_started = std::time::Instant::now();
            let seg_dur = (seg.end_sec - seg.start_sec) as f32;
            let seg_chars = seg.text.chars().count();
            trace_log(format!(
                "align#{} begin {:.3}-{:.3} ({:.1}s) chars={}",
                i + 1,
                seg.start_sec,
                seg.end_sec,
                seg_dur,
                seg_chars,
            ));

            let mut segment_words = Vec::new();
            let mut whole_span_fallback = false;
            if seg_dur < MIN_ALIGN_SEC || !has_alignable_word(&seg.text) {
                trace_log(format!(
                    "align#{} degenerate chunk → whole-span fallback",
                    i + 1
                ));
                let word = seg.text.trim();
                if !word.is_empty() {
                    segment_words.push(timeline::place_whole(word, seg.start_sec, seg.end_sec));
                }
            } else {
                let aligner = aligner
                    .as_ref()
                    .expect("aligner loaded when a segment needs alignment");
                let chunk_tmp = conv.chunk_tmp();
                let map = if vad.vad_refine {
                    vad::build_compression_map(seg.start_sec, seg.end_sec, &vad.speech_segments)
                } else {
                    None
                };
                let whole_file =
                    Self::span_is_whole_file(seg.start_sec, seg.end_sec, f64::from(conv.duration));
                let wrote_tmp = map.is_some() || !whole_file;
                let _cleanup = RemoveOnDrop(wrote_tmp.then(|| chunk_tmp.clone()));
                let chunk_path = if let Some(m) = &map {
                    Self::build_compressed_chunk_wav(&conv.wav_path, m, &chunk_tmp)?;
                    chunk_tmp.as_path()
                } else if !whole_file {
                    slice_wav(
                        &conv.wav_path,
                        seg.start_sec as f32,
                        seg.end_sec as f32,
                        &chunk_tmp,
                    )?;
                    chunk_tmp.as_path()
                } else {
                    conv.wav_path.as_path()
                };

                self.cancel.check()?;
                let aligned = aligner.align(
                    AlignRequest {
                        wav: chunk_path,
                        text: &seg.text,
                        language: &seg.language,
                    },
                    None,
                );
                self.cancel.check()?;
                match aligned {
                    Ok(result) => {
                        trace_log(format!("align#{} ok words={}", i + 1, result.len()));
                        for AlignedToken {
                            text,
                            start_sec,
                            end_sec,
                        } in result
                        {
                            let word = text.trim();
                            if word.is_empty() {
                                continue;
                            }
                            let (rel_s, rel_e) = match &map {
                                Some(m) => (
                                    m.map_start(start_sec) - seg.start_sec,
                                    m.map_end(end_sec) - seg.start_sec,
                                ),
                                None => (start_sec, end_sec),
                            };
                            segment_words.push(timeline::place_aligned(
                                word,
                                seg.start_sec,
                                rel_s,
                                rel_e,
                            ));
                        }
                        if segment_words.is_empty() && !seg.text.trim().is_empty() {
                            whole_span_fallback = true;
                            trace_log(format!(
                                "align#{} returned no usable words → whole-span fallback",
                                i + 1
                            ));
                            align_limiter.record(
                                self,
                                i,
                                asr.transcripts.len(),
                                i18n::align_chunk_fallback(seg.start_sec, seg.end_sec),
                                None,
                            )?;
                            segment_words.push(timeline::place_whole(
                                seg.text.trim(),
                                seg.start_sec,
                                seg.end_sec,
                            ));
                        }
                    }
                    Err(e) => {
                        let msg = e.message().to_string();
                        if is_gpu_fatal_error(&msg) {
                            return Err(AsrError::AlignChunk(i + 1, format!("{seg_dur:.1}s"), msg));
                        }
                        whole_span_fallback = true;
                        trace_log(format!(
                            "align#{} failed ({msg}) → whole-span fallback",
                            i + 1
                        ));
                        align_limiter.record(
                            self,
                            i,
                            asr.transcripts.len(),
                            i18n::align_chunk_fallback(seg.start_sec, seg.end_sec),
                            Some(&msg),
                        )?;
                        let word = seg.text.trim();
                        if !word.is_empty() {
                            segment_words.push(timeline::place_whole(
                                word,
                                seg.start_sec,
                                seg.end_sec,
                            ));
                        }
                    }
                }
            }

            let restored = if !whole_span_fallback && self.settings.aligner_strips_punctuation() {
                attach_transcript_punctuation(&seg.text, &segment_words)
            } else {
                segment_words
            };
            self.cancel.check()?;
            work.commit_bytes(
                StageKey::align(i),
                &AlignRecord {
                    i,
                    tokens: restored
                        .iter()
                        .map(|word| TaskAlignToken {
                            t: word.word.clone(),
                            s: word.start,
                            e: word.end,
                        })
                        .collect(),
                    whole_span_fallback,
                },
                &producer,
            );
            protected.extend(std::iter::repeat_n(whole_span_fallback, restored.len()));
            all_words.extend(restored);
            work.add_stage_ms(AsrStage::Aligning.key(), ms_of(seg_started));
        }

        self.cancel.check()?;
        align_limiter.finish(
            self,
            asr.transcripts.len(),
            asr.transcripts.len(),
            i18n::align_chunks_fallback_more,
        )?;
        Ok(AlignOutput {
            words: all_words,
            protected,
        })
    }

    /// 精修二遍对齐：粗对齐只用来定词序和块归属，每块用原始音频切片和块内文本
    /// 重新对齐（路径每块重置、漂移被块界兜住），块对齐失败/为空时回落该块粗词
    /// 并夹进块界。块由 `vad::transcript_align_blocks` 规划（调用方已处理
    /// 「只有一个块就直接用粗结果」）。
    fn realign_transcript_blocks(
        &self,
        aligner: &dyn crate::engine::Aligner,
        conv: &ConvertedAudio,
        rough_words: Vec<WordToken>,
        blocks: &[(f64, f64)],
        sink: &mut dyn FnMut(usize),
    ) -> Result<Vec<WordToken>, AsrError> {
        let groups = Self::assign_words_to_blocks(&rough_words, blocks);
        let chunk_tmp = conv.chunk_tmp();
        let mut out: Vec<WordToken> = Vec::with_capacity(rough_words.len());
        let mut fallback_blocks = 0usize;
        for (bi, idxs) in groups.iter().enumerate() {
            self.cancel.check()?;
            if idxs.is_empty() {
                continue;
            }
            let &(bs, be) = &blocks[bi];
            let slice_start = (bs - vad::REFINE_PAD_SEC).max(0.0);
            let slice_end = (be + vad::REFINE_PAD_SEC).min(f64::from(conv.duration));
            // 块文本按文字系统拼：汉字上插空格会让对齐器看到原稿没有的字符。
            let text_b = Self::block_text(&rough_words, idxs);
            // 错误不能在这里一律吞掉：切音频/对齐失败的原因要留痕，
            // 设备丢失/显存不足这类 GPU 错误更要原样抛出去，让上层
            // retry_on_cpu 能改用 CPU 重跑（和粗对齐失败同等对待）。
            let refined: Result<Option<Vec<WordToken>>, String> = (|| {
                slice_wav(
                    &conv.wav_path,
                    slice_start as f32,
                    slice_end as f32,
                    &chunk_tmp,
                )
                .map_err(|e| e.to_string())?;
                let tokens = aligner
                    .align(
                        AlignRequest {
                            wav: chunk_tmp.as_path(),
                            text: &text_b,
                            language: &self.settings.language,
                        },
                        None,
                    )
                    .map_err(|e| e.message().to_string())?;
                if tokens.is_empty() {
                    return Ok(None);
                }
                Ok(Some(
                    tokens
                        .into_iter()
                        .filter_map(
                            |AlignedToken {
                                 text,
                                 start_sec,
                                 end_sec,
                             }| {
                                let word = text.trim();
                                (!word.is_empty()).then(|| {
                                    timeline::place_aligned(word, slice_start, start_sec, end_sec)
                                })
                            },
                        )
                        .collect(),
                ))
            })();
            let _ = std::fs::remove_file(&chunk_tmp);
            let mut use_rough = false;
            match refined {
                Ok(Some(ws)) if !ws.is_empty() => out.extend(ws),
                Ok(_) => {
                    fallback_blocks += 1;
                    trace_log(format!(
                        "align#transcript block {bi} refine returned no words; fallback to rough words"
                    ));
                    use_rough = true;
                }
                Err(msg) if is_gpu_fatal_error(&msg) => {
                    return Err(AsrError::AlignChunk(
                        bi + 1,
                        format!("{:.1}s", be - bs),
                        msg,
                    ));
                }
                Err(msg) => {
                    fallback_blocks += 1;
                    trace_log(format!(
                        "align#transcript block {bi} refine failed ({msg}); fallback to rough words"
                    ));
                    use_rough = true;
                }
            }
            if use_rough {
                for &wi in idxs {
                    let w = &rough_words[wi];
                    let s = w.start.max(bs);
                    let e = w.end.min(be).max(s);
                    out.push(WordToken {
                        word: w.word.clone(),
                        start: s,
                        end: e,
                    });
                }
            }
            sink(bi + 1);
        }
        if fallback_blocks > 0 {
            trace_log(format!(
                "align#transcript refine fallback blocks={fallback_blocks}/{}",
                blocks.len()
            ));
            self.emit(StageUpdate::new(AsrStage::Aligning).with_warning(
                i18n::transcript_refine_fallback(fallback_blocks, blocks.len()),
            ));
        }
        Ok(if out.is_empty() { rough_words } else { out })
    }

    /// 文稿精修进度合成一根尺：粗对齐的 tick 占前 `rough_total` 格，
    /// 逐块重对齐的每一块各占一格。粗对齐是最长的一遍，不能让它整段
    /// 时间都钉在 `1/steps` 上。`rough_total` 还没出现（0）时退回旧口径。
    fn transcript_refine_progress(
        rough_done: usize,
        rough_total: usize,
        refine_done: usize,
        blocks: usize,
    ) -> (usize, usize) {
        if rough_total == 0 || blocks == 0 {
            return (1 + refine_done, 1 + blocks);
        }
        let total = rough_total + blocks;
        ((rough_done + refine_done).clamp(1, total), total)
    }

    fn stage_align_transcript(
        &self,
        conv: &ConvertedAudio,
        transcript: &str,
        work: &mut WorkStore,
        speech_segments: &[(f64, f64)],
    ) -> Result<AlignOutput, AsrError> {
        self.emit(StageUpdate::new(AsrStage::LoadingAligner));
        check_model_dir(
            crate::plan::TRANSCRIPT_ALIGNER,
            &self.settings.transcript_aligner_dir(),
        )?;
        let t = std::time::Instant::now();
        let aligner = self
            .provider
            .load_transcript_aligner()
            .map_err(|e| AsrError::LoadAligner(e.message().to_string()))?;
        work.add_stage_ms(AsrStage::LoadingAligner.key(), ms_of(t));

        let t = std::time::Instant::now();
        self.emit(StageUpdate::new(AsrStage::Aligning));

        // 精修时粗对齐只是第二遍（逐块重对齐）的起点，块数决定总步数；关精修时
        // 它就是最终结果，进度原样转述对齐器自己的 tick。
        let blocks = if self.settings.vad_refine && !speech_segments.is_empty() {
            vad::transcript_align_blocks(speech_segments)
        } else {
            Vec::new()
        };
        let progress = &self.on_stage;
        // 粗对齐的最新 tick 留下来，合成总进度时要用（见 transcript_refine_progress）。
        // sink 要 Send，Cell 跨不了线程，用原子量。
        let rough_done = std::sync::atomic::AtomicUsize::new(0);
        let rough_total = std::sync::atomic::AtomicUsize::new(0);
        let mut sink = |done: usize, total: usize| {
            let update = if blocks.is_empty() {
                StageUpdate::with_chunk(AsrStage::Aligning, done, total)
            } else {
                rough_done.store(done, std::sync::atomic::Ordering::Relaxed);
                rough_total.store(total, std::sync::atomic::Ordering::Relaxed);
                let (current, whole) =
                    Self::transcript_refine_progress(done, total, 0, blocks.len());
                StageUpdate::with_chunk(AsrStage::Aligning, current, whole)
            };
            progress.send(update);
        };
        let rough_result = aligner
            .align(
                AlignRequest {
                    wav: conv.wav_path.as_path(),
                    text: transcript,
                    language: &self.settings.language,
                },
                Some(&mut sink),
            )
            .map_err(|e| {
                AsrError::AlignChunk(1, format!("{:.1}s", conv.duration), e.message().to_string())
            })?;
        trace_log(format!(
            "align#transcript rough words={}",
            rough_result.len()
        ));
        let rough_words: Vec<WordToken> = rough_result
            .into_iter()
            .filter_map(
                |AlignedToken {
                     text,
                     start_sec,
                     end_sec,
                 }| {
                    let word = text.trim();
                    (!word.is_empty())
                        .then(|| timeline::place_aligned(word, 0.0, start_sec, end_sec))
                },
            )
            .collect();
        // 粗对齐跑完就把它的格数占满，逐块进度从这里往上加。
        rough_done.store(
            rough_total.load(std::sync::atomic::Ordering::Relaxed),
            std::sync::atomic::Ordering::Relaxed,
        );
        let words = if blocks.len() > 1 {
            self.realign_transcript_blocks(&*aligner, conv, rough_words, &blocks, &mut |done| {
                let (current, whole) = Self::transcript_refine_progress(
                    rough_done.load(std::sync::atomic::Ordering::Relaxed),
                    rough_total.load(std::sync::atomic::Ordering::Relaxed),
                    done,
                    blocks.len(),
                );
                progress.send(StageUpdate::with_chunk(AsrStage::Aligning, current, whole));
            })?
        } else {
            rough_words
        };
        if words.is_empty() {
            return Err(AsrError::EmptyAlignment);
        }
        work.add_stage_ms(AsrStage::Aligning.key(), ms_of(t));
        let protected = vec![false; words.len()];
        Ok(AlignOutput { words, protected })
    }

    /// 正文：断句后的句子文本按句末标点分行（一句一行），与字幕同源、同字符。
    fn txt_from_sentence_texts<'w>(texts: impl Iterator<Item = &'w str>) -> String {
        txt::body_from_parts(texts)
    }

    #[cfg(test)]
    fn stage_export(
        &self,
        src: ExportInput<'_>,
        align: AlignOutput,
        export: ProcessExportOptions,
    ) -> Result<PathBuf, AsrError> {
        self.stage_export_with_burn_plan(src, align, export)
            .map(|(primary, _)| primary)
    }

    fn stage_export_with_burn_plan(
        &self,
        src: ExportInput<'_>,
        align: AlignOutput,
        export: ProcessExportOptions,
    ) -> Result<(PathBuf, Option<BurnPlan>), AsrError> {
        let ExportInput {
            input,
            media_name,
            data_root,
            speech_segments,
            vad_refine,
            transcript,
            txt_body,
            burn_style,
            duration_sec,
        } = src;
        let stem = media_stem(Path::new(media_name));
        self.emit(StageUpdate::new(AsrStage::Exporting));

        let words = normalize_word_tokens(align.words);
        if words.is_empty() {
            return Err(AsrError::EmptyAlignment);
        }

        let source_lang_key = to_lang_key(&self.settings.language);
        let measured = Timeline::from_words(
            media_name,
            source_lang_key.clone(),
            self.settings.subtitle_length_preset.clone(),
            speech_segments,
            vad_refine,
            words.clone(),
        );
        let lrc_length_ms = duration_sec
            .filter(|d| d.is_finite() && *d > 0.0)
            .map(|d| (d * 1000.0).round() as u64);
        let rendered = timeline::render(
            &measured,
            &RenderOptions {
                preset: None,

                transcript: transcript.map(|t| t.text.clone()),

                script: self
                    .settings
                    .text_script_for(&source_lang_key)
                    .unwrap_or(crate::text_script::TextScript::Original),
                srt: self.settings.output_srt,
                vtt: self.settings.output_vtt,
                ass: self.settings.output_ass,
                lrc: self.settings.output_lrc,
                lrc_length_ms,
                json: self.settings.output_json,
                min_cue_duration_ms: Some(crate::timeline::DEFAULT_MIN_CUE_DURATION_MS),
                beautify: self.settings.subtitle_beautify,
            },
        )
        .map_err(AsrError::Other)?;
        let srt_body = rendered.srt.as_deref();
        let vtt_body = rendered.vtt.as_deref();
        let ass_body = rendered.ass.as_deref();
        let lrc_body = rendered.lrc.as_deref();
        let json_body = rendered.json.as_deref();
        // 正文和字幕必须是同一份文本：有词流时 txt 也从断句后的句子流取（只是换行
        // 按句末标点、一句一行），精修的删词、美化、字形转换因此两边一起生效。
        // 文稿匹配路径的 txt 是用户原稿，纯转录模式没有词流，两者都不走这里。
        let txt_body = if txt_body.is_some() && transcript.is_none() {
            Some(Self::txt_from_sentence_texts(
                rendered
                    .sentences
                    .translation_sentences
                    .iter()
                    .map(|sentence| sentence.text.as_str()),
            ))
        } else {
            txt_body
        };
        if srt_body.is_some_and(|b| b.trim().is_empty())
            || ass_body.is_some_and(|b| b.trim().is_empty())
            || lrc_body.is_some_and(|b| b.trim().is_empty())
        {
            return Err(AsrError::EmptySentenceBoundary);
        }

        if txt_body.as_deref().is_some_and(|b| b.trim().is_empty()) {
            return Err(AsrError::EmptyTxtBody);
        }

        let fallback_dir = self.settings.resolved_output_dir();
        let target_dir = self.settings.srt_target_dir(input);

        let stem = output_stem(&stem, transcript);

        let mut primary: Option<PathBuf> = None;
        if let Some(body) = srt_body {
            primary = Some(write_export_file(
                &target_dir,
                &fallback_dir,
                &stem,
                "srt",
                body,
            )?);
        }
        if let Some(body) = vtt_body {
            let path = write_export_file(&target_dir, &fallback_dir, &stem, "vtt", body)?;
            if primary.is_none() {
                primary = Some(path);
            }
        }
        if let Some(body) = txt_body.as_deref() {
            let path = write_export_file(&target_dir, &fallback_dir, &stem, "txt", body)?;
            if primary.is_none() {
                primary = Some(path);
            }
        }
        if let Some(body) = ass_body {
            let path = write_export_file(&target_dir, &fallback_dir, &stem, "ass", body)?;
            if primary.is_none() {
                primary = Some(path);
            }
        }
        if let Some(body) = lrc_body {
            let path = write_export_file(&target_dir, &fallback_dir, &stem, "lrc", body)?;
            if primary.is_none() {
                primary = Some(path);
            }
        }
        if let Some(body) = json_body {
            let path = write_export_file(&target_dir, &fallback_dir, &stem, "json", body)?;
            if primary.is_none() {
                primary = Some(path);
            }
        }
        let primary =
            primary.ok_or_else(|| AsrError::Other(t(i18n::ERR_NO_OUTPUT_FORMAT).into()))?;

        if export.timeline_json || export.timeline_cache.is_some() {
            match serde_json::to_string_pretty(&measured) {
                Ok(body) => {
                    if let Some(cache) = export.timeline_cache.as_ref() {
                        if let Some(parent) = cache.parent() {
                            let _ = std::fs::create_dir_all(parent);
                        }
                        if let Err(e) = std::fs::write(cache, &body) {
                            trace_log(format!(
                                "timeline cache write failed: {} — {e}",
                                cache.display()
                            ));
                        }
                    }
                    if export.timeline_json {
                        match write_export_file(
                            &target_dir,
                            &fallback_dir,
                            &stem,
                            "timeline.json",
                            &body,
                        ) {
                            Ok(path) => trace_log(format!("timeline={}", path.display())),
                            Err(e) => {
                                eprintln!(
                                    "warning: timeline write failed (subtitle still OK): {e}"
                                );
                                trace_log(format!("timeline write failed (non-fatal): {e}"));
                            }
                        }
                    }
                }
                Err(e) => {
                    eprintln!("warning: timeline serialize failed (subtitle still OK): {e}");
                }
            }
        }

        if let Some(words_path) = export.words_json.as_ref() {
            match write_words_json(
                words_path,
                &stem,
                media_name,
                &source_lang_key,
                &words,
                self.settings.uses_native_timestamps(),
            ) {
                Ok(()) => trace_log(format!("words_json={}", words_path.display())),
                Err(e) => {
                    eprintln!(
                        "warning: words-json write failed (SRT still OK): {} — {e}",
                        words_path.display()
                    );
                    trace_log(format!(
                        "words_json failed (non-fatal): {} — {e}",
                        words_path.display()
                    ));
                }
            }
        }

        let burn_plan = self.build_burn_plan(
            input,
            data_root,
            primary.parent().unwrap_or(&target_dir),
            &stem,
            &measured,
            &rendered,
            self.settings
                .text_script_for(&source_lang_key)
                .unwrap_or(crate::text_script::TextScript::Original),
            transcript.map(|t| t.text.as_str()),
            burn_style.as_ref(),
        )?;

        Ok((primary, burn_plan))
    }

    fn snapshot_burn_style(&self, data_root: &Path) -> Option<crate::subtitle::styled::AssStyle> {
        snapshot_burn_style(self.settings, data_root)
    }

    #[allow(clippy::too_many_arguments)]
    fn build_burn_plan(
        &self,
        input: &Path,
        data_root: &Path,
        out_dir: &Path,
        stem: &str,
        measured: &Timeline,
        rendered: &crate::timeline::Rendered,
        script: crate::text_script::TextScript,
        transcript: Option<&str>,
        burn_style: Option<&crate::subtitle::styled::AssStyle>,
    ) -> Result<Option<BurnPlan>, AsrError> {
        self.build_burn_plan_with_dims(
            input,
            data_root,
            out_dir,
            stem,
            measured,
            rendered,
            script,
            transcript,
            burn_style,
            crate::media::probe_video_info,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn build_burn_plan_with_dims(
        &self,
        input: &Path,
        data_root: &Path,
        out_dir: &Path,
        stem: &str,
        measured: &Timeline,
        rendered: &crate::timeline::Rendered,
        script: crate::text_script::TextScript,
        transcript: Option<&str>,
        burn_style: Option<&crate::subtitle::styled::AssStyle>,
        probe_video: impl FnOnce(&Path) -> crate::media::VideoProbeInfo,
    ) -> Result<Option<BurnPlan>, AsrError> {
        if !self.settings.output_burn_mp4
            || crate::media::media_kind(input) != crate::media::MediaKind::Video
        {
            return Ok(None);
        }
        let info = probe_video(input);
        let dimensions = match info.has_video {
            Some(false) => {
                trace_log(format!(
                    "burn: skipped (no video stream detected) for {}",
                    input.display()
                ));
                return Ok(None);
            }
            Some(true) => info.width.zip(info.height),
            None => {
                trace_log(format!(
                    "burn: video probe unavailable for {}; proceeding with -map 0:V:0",
                    input.display()
                ));
                None
            }
        };
        let owned_style;
        let style = match burn_style {
            Some(s) => s,
            None => {
                owned_style = self.snapshot_burn_style(data_root);
                let Some(s) = owned_style.as_ref() else {
                    return Ok(None);
                };
                s
            }
        };
        let entries = if style.karaoke_enabled && rendered.ass.is_none() {
            crate::subtitle::finished::cues_and_karaoke_from_timeline(
                measured,
                None,
                script,
                transcript,
                self.settings.subtitle_beautify,
            )
            .unwrap_or_else(|_| crate::subtitle::finished::cues_and_karaoke_from_rendered(rendered))
        } else {
            crate::subtitle::finished::cues_and_karaoke_from_rendered(rendered)
        };
        if entries.is_empty() {
            self.emit(
                StageUpdate::new(AsrStage::Exporting).with_warning(i18n::burn_skipped_no_cues()),
            );
            self.cancel.check()?;
            return Ok(None);
        }
        let mut cues = Vec::with_capacity(entries.len());
        let mut karaoke_map: std::collections::HashMap<
            (u64, u64, String),
            std::sync::Arc<[crate::subtitle::finished::KaraokeSegment]>,
        > = std::collections::HashMap::new();
        for (cue, segs) in entries {
            if !segs.is_empty() {
                karaoke_map.insert(
                    (cue.start_ms, cue.end_ms, cue.text.clone()),
                    std::sync::Arc::from(segs),
                );
            }
            cues.push(cue);
        }
        let ass_text = crate::subtitle::styled::render_styled_ass_for_video(
            &cues,
            style,
            &[],
            &move |cue: &crate::Cue| {
                karaoke_map
                    .get(&(cue.start_ms, cue.end_ms, cue.text.clone()))
                    .cloned()
            },
            dimensions,
        );
        let fonts_dir =
            crate::paths::resolve_fonts_dir(crate::media::resolve_app_root().as_deref(), data_root);
        let fonts_dir = fonts_dir.is_dir().then_some(fonts_dir);
        Ok(Some(BurnPlan {
            video: input.to_path_buf(),
            out_dir: out_dir.to_path_buf(),
            stem: stem.to_owned(),
            ass_text,
            fonts_dir,
            duration_sec: info.duration_sec,
        }))
    }

    fn run_burn_plan(&self, plan: Option<BurnPlan>, work: &mut WorkStore) -> Result<(), AsrError> {
        self.run_burn_plan_with(plan, work, |burn, cancelled, on_progress| {
            let Some(cand) = crate::subtitle::burn::resolve_video_ffmpeg() else {
                return Err(crate::subtitle::burn::BurnError::Failed(
                    i18n::burn_ffmpeg_unavailable(),
                ));
            };
            let Some(caps) = cand.caps.filter(|c| c.ready()) else {
                return Err(crate::subtitle::burn::BurnError::Failed(
                    i18n::burn_ffmpeg_unavailable(),
                ));
            };
            crate::subtitle::burn::burn_mp4_with_options(
                &cand.path,
                caps,
                &burn.video,
                &burn.ass_text,
                crate::subtitle::burn::BurnOutputMode::AutoNoClobber {
                    dir: &burn.out_dir,
                    stem: &burn.stem,
                },
                burn.fonts_dir.as_deref(),
                burn.duration_sec,
                cancelled,
                on_progress,
            )
            .map(|out| out.output_path)
        })
    }

    fn run_burn_plan_with(
        &self,
        plan: Option<BurnPlan>,
        work: &mut WorkStore,
        burner: impl FnOnce(
            &BurnPlan,
            &dyn Fn() -> bool,
            &mut dyn FnMut(crate::subtitle::burn::BurnProgress),
        ) -> Result<PathBuf, crate::subtitle::burn::BurnError>,
    ) -> Result<(), AsrError> {
        let Some(plan) = plan else {
            return Ok(());
        };
        self.cancel.check()?;
        self.emit(StageUpdate::new(AsrStage::Burning));
        let burn_t = std::time::Instant::now();
        let is_cancelled = || self.cancel.is_cancelled();
        let mut last_emit: Option<(std::time::Instant, f32)> = None;
        let mut need_resume_stage = false;
        let mut on_progress = |p: crate::subtitle::burn::BurnProgress| match p.phase {
            crate::subtitle::burn::BurnPhase::RetryingCpu => {
                last_emit = None;
                need_resume_stage = true;
                self.emit(
                    StageUpdate::new(AsrStage::Burning).with_status(i18n::burn_retrying_cpu()),
                );
            }
            crate::subtitle::burn::BurnPhase::Saving => {
                last_emit = None;
                need_resume_stage = false;
                self.emit(StageUpdate::new(AsrStage::Burning).with_status(i18n::burn_saving()));
            }
            crate::subtitle::burn::BurnPhase::Encoding => {
                if let Some(dur) = p.duration_sec.filter(|d| d.is_finite() && *d > 0.0) {
                    let frac = (p.out_sec / dur).clamp(0.0, 0.99) as f32;
                    let now = std::time::Instant::now();
                    let should_emit = match last_emit {
                        None => true,
                        Some((prev_at, prev_frac)) => {
                            now.saturating_duration_since(prev_at)
                                >= std::time::Duration::from_millis(150)
                                || (frac - prev_frac).abs() >= 0.005
                        }
                    };
                    if should_emit {
                        last_emit = Some((now, frac));
                        need_resume_stage = false;
                        self.emit(StageUpdate::with_audio(
                            AsrStage::Burning,
                            p.out_sec.min(dur * 0.99),
                            dur,
                        ));
                    }
                } else if need_resume_stage {
                    need_resume_stage = false;
                    self.emit(StageUpdate::new(AsrStage::Burning));
                }
            }
        };
        let outcome = burner(&plan, &is_cancelled, &mut on_progress);
        work.add_stage_ms(AsrStage::Burning.key(), ms_of(burn_t));
        match outcome {
            Ok(path) => {
                trace_log(format!("burned mp4={}", path.display()));
                Ok(())
            }
            Err(crate::subtitle::burn::BurnError::Cancelled) => Err(AsrError::Cancelled),
            Err(err) => {
                self.cancel.check()?;
                let msg = match err {
                    crate::subtitle::burn::BurnError::Failed(m)
                    | crate::subtitle::burn::BurnError::Io(m) => m,
                    crate::subtitle::burn::BurnError::Cancelled => unreachable!(),
                };
                trace_log(format!("burn failed (subtitles preserved): {msg}"));
                let warning = if msg == i18n::burn_ffmpeg_unavailable() {
                    msg
                } else {
                    i18n::burn_auto_failed()
                };
                self.emit(StageUpdate::new(AsrStage::Burning).with_warning(warning));
                self.cancel.check()?;
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::StopReason;
    use crate::paths::output_srt_path;

    #[test]
    fn refine_words_drops_silence_words_and_clamps_stretched() {
        let words = vec![
            WordToken {
                word: "hello".into(),
                start: 10.2,
                end: 10.8,
            },
            WordToken {
                word: "ghost".into(),
                start: 100.0,
                end: 108.0,
            },
            WordToken {
                word: "long".into(),
                start: 11.0,
                end: 15.0,
            },
        ];
        let kept = Pipeline::refine_words(words, &[(10.0, 12.0), (20.0, 22.0)]);
        let texts: Vec<&str> = kept.iter().map(|w| w.word.as_str()).collect();
        assert_eq!(texts, vec!["hello", "long"]);
        assert!(
            (kept[1].end - 12.4).abs() < 0.01,
            "拉长结尾应夹进窗口，实际 {}",
            kept[1].end
        );
        // 无 VAD 段时原样保留（短音频/回落路径不能误删整份转录）。
        let words = vec![WordToken {
            word: "x".into(),
            start: 100.0,
            end: 200.0,
        }];
        let kept = Pipeline::refine_words(words, &[]);
        assert_eq!(kept.len(), 1);
        assert_eq!((kept[0].start, kept[0].end), (100.0, 200.0));
    }

    #[test]
    fn assign_words_to_blocks_by_midpoint_with_nearest_orphans() {
        let words = vec![
            WordToken {
                word: "a".into(),
                start: 4.0,
                end: 6.0,
            },
            WordToken {
                word: "b".into(),
                start: 14.0,
                end: 16.0,
            },
            WordToken {
                word: "c".into(),
                start: 25.0,
                end: 26.0,
            },
            WordToken {
                word: "d".into(),
                start: 100.0,
                end: 101.0,
            },
        ];
        let blocks = [(0.0, 10.0), (20.0, 30.0), (40.0, 50.0)];
        let groups = Pipeline::assign_words_to_blocks(&words, &blocks);
        // a 在块0内；b 落在块间空隙且与两块等距→归下一块；c 在块1内；d 远在最后归末块。
        assert_eq!(groups, vec![vec![0], vec![1, 2], vec![3]]);
        // 无块时全归一组（调用方据此走整段路径）。
        let groups = Pipeline::assign_words_to_blocks(&words, &[]);
        assert_eq!(groups, vec![vec![0, 1, 2, 3]]);
    }

    #[test]
    fn assign_words_to_blocks_clamps_unanchored_between_anchors() {
        // 词序：a 锚在块0，m 粗时间落在块1但前后锚都在块0 → 夹回块0；
        // n 锚在块1。孤立词（无锚）归下一锚点块。
        let words = vec![
            WordToken {
                word: "a".into(),
                start: 4.0,
                end: 6.0,
            },
            WordToken {
                word: "m".into(),
                start: 21.0,
                end: 22.0,
            },
            WordToken {
                word: "n".into(),
                start: 8.0,
                end: 9.0,
            },
            WordToken {
                word: "z".into(),
                start: 100.0,
                end: 101.0,
            },
        ];
        let blocks = [(0.0, 10.0), (20.0, 30.0)];
        let groups = Pipeline::assign_words_to_blocks(&words, &blocks);
        assert_eq!(groups, vec![vec![0, 1, 2], vec![3]], "{groups:?}");
    }

    #[test]
    fn block_text_keeps_cjk_tight_and_spaces_latin_words() {
        let cjk = vec![
            WordToken {
                word: "我们".into(),
                start: 0.0,
                end: 0.4,
            },
            WordToken {
                word: "去".into(),
                start: 0.4,
                end: 0.6,
            },
        ];
        assert_eq!(Pipeline::block_text(&cjk, &[0, 1]), "我们去");
        let latin = vec![
            WordToken {
                word: "don't".into(),
                start: 0.0,
                end: 0.3,
            },
            WordToken {
                word: "know".into(),
                start: 0.3,
                end: 0.5,
            },
        ];
        assert_eq!(Pipeline::block_text(&latin, &[0, 1]), "don't know");
    }

    #[test]
    fn transcript_refine_progress_spans_both_passes() {
        // 粗对齐 4 格 + 重对齐 3 块 = 7 格：粗对齐期间进度要跟着 tick 走，
        // 不是钉在 1/4（旧口径 steps=1+blocks）。
        assert_eq!(Pipeline::transcript_refine_progress(0, 4, 0, 3), (1, 7));
        assert_eq!(Pipeline::transcript_refine_progress(2, 4, 0, 3), (2, 7));
        assert_eq!(Pipeline::transcript_refine_progress(4, 4, 0, 3), (4, 7));
        assert_eq!(Pipeline::transcript_refine_progress(4, 4, 2, 3), (6, 7));
        assert_eq!(Pipeline::transcript_refine_progress(4, 4, 3, 3), (7, 7));
        // 还没有 tick 时退回旧口径。
        assert_eq!(Pipeline::transcript_refine_progress(0, 0, 0, 3), (1, 4));
    }

    #[test]
    fn resume_plan_keeps_the_refine_flag_it_was_built_with() {
        use crate::engine::testing::FakeProvider;
        use crate::task::{PlanRecord, TaskKind, WorkStore};

        let dir = TmpDir::new("plan_refine");
        let src = dir.0.join("clip.mp4");
        std::fs::write(&src, b"stub").unwrap();
        let data_root = dir.0.join("data");
        std::fs::create_dir_all(&data_root).unwrap();
        // 当前设置是关，计划记录里是开：续跑必须沿用建计划时的值，不能两种流程混跑。
        let settings = Settings::default();
        let mut store = WorkStore::open(&data_root, &src, TaskKind::Transcribe, &settings).unwrap();
        store.set_duration(10.0);
        store.save_plan(&PlanRecord {
            duration_secs: 10.0,
            chunk_sec: settings.chunk_target_seconds_of(settings.selected_asr_id()),
            chunks: vec![(0.0, 10.0)],
            speech_segments: vec![(0.5, 9.5)],
            multi_chunk: false,
            vad_refine: true,
        });

        let provider = FakeProvider::new("", Vec::new());
        let pipeline = Pipeline::new(&settings, &provider, |_| {});
        let conv = ConvertedAudio {
            work_dir: store.dir().join("conv"),
            wav_path: dir.0.join("unused.wav"),
            duration: 10.0,
            chunk_sec: 60.0,
            owns_scratch: false,
        };
        let plan = pipeline
            .stage_vad_plan(&conv, &mut store)
            .expect("resume from plan");
        assert!(plan.vad_refine, "续跑必须沿用计划里的精修开关");
        assert_eq!(plan.chunks.len(), 1);
        assert_eq!(plan.speech_segments, vec![(0.5, 9.5)]);
    }

    #[test]
    fn compressed_chunk_wav_refuses_a_map_past_the_audio_end() {
        let dir = TmpDir::new("compressed_short");
        let src = dir.0.join("src.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        // 只有 50 s 音频，映射表按 100 s 的块界建（第二片段到 60.4 s）。
        let mut w = hound::WavWriter::create(&src, spec).unwrap();
        for _ in 0..(50 * 16_000) {
            w.write_sample(0i16).unwrap();
        }
        w.finalize().unwrap();
        let map = vad::build_compression_map(0.0, 100.0, &[(10.0, 20.0), (30.0, 60.0)])
            .expect("compression map");
        let err = Pipeline::build_compressed_chunk_wav(&src, &map, &dir.0.join("out.wav"))
            .expect_err("映射超出音频尾必须报错，不能静默写出短文件");
        assert!(err.to_string().contains("60.400"), "{err}");
    }

    #[test]
    fn compressed_chunk_wav_keeps_pieces_and_seam_silence() {
        let dir = TmpDir::new("compressed_wav");
        let src = dir.0.join("src.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        // 源波形按原始时间分区填值：两个保留片段区分别填 1000/2000，其余静音 0。
        let mut w = hound::WavWriter::create(&src, spec).unwrap();
        for i in 0..(100 * 16_000) {
            let t = i as f64 / 16_000.0;
            let v: i16 = if (9.6..20.4).contains(&t) {
                1000
            } else if (29.6..40.4).contains(&t) {
                2000
            } else {
                0
            };
            w.write_sample(v).unwrap();
        }
        w.finalize().unwrap();

        let map = vad::build_compression_map(0.0, 100.0, &[(10.0, 20.0), (30.0, 40.0)]).unwrap();
        let out = dir.0.join("out.wav");
        Pipeline::build_compressed_chunk_wav(&src, &map, &out).unwrap();

        let mut reader = hound::WavReader::open(&out).unwrap();
        let samples: Vec<i16> = reader.samples::<i16>().map(|s| s.unwrap()).collect();
        assert!(
            (samples.len() as f64 / 16_000.0 - map.compressed_duration()).abs() < 0.01,
            "压缩后总长 {} samples",
            samples.len()
        );
        let at = |sec: f64| samples[(sec * 16_000.0) as usize];
        assert_eq!(at(5.0), 1000, "第一片段内容原样搬运");
        assert_eq!(at(10.95), 0, "接缝是静音");
        assert_eq!(at(15.0), 2000, "第二片段内容原样搬运");
    }

    struct TmpDir(PathBuf);
    impl TmpDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("oneasr_{tag}_{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }
    impl Drop for TmpDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn cancel_token_is_shared_and_idempotent() {
        let token = super::CancelToken::new();
        let clone = token.clone();
        assert!(token.check().is_ok());
        clone.cancel();
        assert!(token.is_cancelled());
        assert!(matches!(token.check(), Err(super::AsrError::Cancelled)));

        token.cancel();
        assert!(token.check().is_err());
    }

    #[test]
    fn quiet_finder_reads_the_wav_and_counts_hits() {
        let dir = TmpDir::new("finder");
        let src = dir.0.join("tone.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: crate::media::TARGET_SAMPLE_RATE,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        {
            let mut w = hound::WavWriter::create(&src, spec).unwrap();
            for _ in 0..crate::media::TARGET_SAMPLE_RATE {
                w.write_sample(0i16).unwrap();
            }
            w.finalize().unwrap();
        }

        let hits = std::cell::Cell::new(0usize);
        let mut finder = quiet_finder(&src, &hits);
        assert!(finder(0.5).is_some(), "1 s 的素材里该找得到能量点");
        assert_eq!(hits.get(), 1);

        let missing = dir.0.join("missing.wav");
        let mut finder = quiet_finder(&missing, &hits);
        assert_eq!(finder(0.5), None);
        assert_eq!(hits.get(), 1);
    }

    #[test]
    fn resume_skips_committed_chunks() {
        use crate::engine::testing::FakeProvider;
        use crate::task::{TaskKind, WorkStore};

        let dir = TmpDir::new("resume_chunks");
        let src = dir.0.join("tone.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: crate::media::TARGET_SAMPLE_RATE,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        {
            let mut w = hound::WavWriter::create(&src, spec).unwrap();

            for i in 0..(crate::media::TARGET_SAMPLE_RATE as u64 * 70) {
                let v = ((i as f32 * 0.01).sin() * 200.0) as i16;
                w.write_sample(v).unwrap();
            }
            w.finalize().unwrap();
        }

        let data_root = dir.0.join("data");
        std::fs::create_dir_all(&data_root).unwrap();
        // 模型目录按注册表造：这条测试验的是断点续跑，不该因为本机（或 CI）有没有
        // models/ 而变红。
        let aligner_dir = crate::model::testing::install_catalog_dir(
            crate::model::ModelId::QwenAlignUltra,
            &dir.0,
        );
        let asr_dir =
            crate::model::testing::install_catalog_dir(crate::model::ModelId::Qwen3Asr06B, &dir.0);
        let settings = Settings {
            asr_model: crate::model::QWEN3_ASR_06B.into(),
            language: "zh".into(),
            output_srt: true,
            save_next_to_source: true,
            asr_model_dir: asr_dir,
            aligner_model_dir: aligner_dir,
            ..Settings::default()
        };

        let tokens = vec![crate::engine::AlignedToken {
            text: "你好".into(),
            start_sec: 0.0,
            end_sec: 1.0,
        }];
        let run = |provider: &FakeProvider| {
            process_media_file_with_provider(
                &src,
                "tone.wav",
                &settings,
                &data_root,
                provider,
                |_: StageUpdate| {},
                ProcessExportOptions::default(),
            )
        };

        let first = FakeProvider::new("你好。", tokens.clone());
        run(&first).expect("第一次运行应成功");
        let first_calls = first
            .log()
            .entries()
            .iter()
            .filter(|e| *e == "asr.transcribe")
            .count();
        assert!(first_calls >= 2, "需要多块才能验证续跑，实际 {first_calls}");

        let first_timing = WorkStore::open(&data_root, &src, TaskKind::Transcribe, &settings)
            .unwrap()
            .timings();
        assert!(
            first_timing.stage("transcribing") > 0,
            "转录耗时应该已经记账"
        );

        let work_dir = WorkStore::open(&data_root, &src, TaskKind::Transcribe, &settings)
            .unwrap()
            .dir()
            .to_path_buf();
        let journal = work_dir.join("journal.jsonl");

        let kept: Vec<String> = {
            let text = std::fs::read_to_string(&journal).unwrap();
            let mut chunks = Vec::new();
            let mut aligns = Vec::new();
            for line in text.lines() {
                if line.contains("\"stage\":\"chunk\"") && line.contains("\"index\":0") {
                    chunks.push(line.to_owned());
                } else if line.contains("\"stage\":\"align\"") {
                    if aligns.is_empty() {
                        aligns.push(line.to_owned());
                    }
                } else if line.contains("\"stage\":\"chunk\"") {
                }
            }
            chunks.extend(aligns);
            chunks
        };
        std::fs::write(
            &journal,
            format!(
                "{}
",
                kept.join(
                    "
"
                )
            ),
        )
        .unwrap();
        for dir in ["chunks", "aligns"] {
            let path = work_dir.join(dir);
            if let Ok(entries) = std::fs::read_dir(&path) {
                for entry in entries.flatten() {
                    if entry.file_name().to_string_lossy().as_ref() > "0000.json" {
                        let _ = std::fs::remove_file(entry.path());
                    }
                }
            }
        }

        let updates = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let second = FakeProvider::new("你好。", tokens);
        process_media_file_with_provider(
            &src,
            "tone.wav",
            &settings,
            &data_root,
            &second,
            {
                let updates = updates.clone();
                move |update: StageUpdate| {
                    updates.lock().unwrap().push(update);
                }
            },
            ProcessExportOptions::default(),
        )
        .expect("续跑应成功");
        let count = |provider: &FakeProvider, event: &str| {
            provider
                .log()
                .entries()
                .iter()
                .filter(|e| *e == event)
                .count()
        };
        assert_eq!(
            count(&second, "asr.transcribe"),
            first_calls - 1,
            "已提交的块不该重算（第一次 {first_calls}，续跑 {}）",
            count(&second, "asr.transcribe")
        );
        assert_eq!(
            count(&second, "aligner.align"),
            first_calls - 1,
            "已提交的段不该重新对齐"
        );

        let after = WorkStore::open(&data_root, &src, TaskKind::Transcribe, &settings)
            .unwrap()
            .timings();
        assert!(
            after.stage("transcribing") >= first_timing.stage("transcribing"),
            "续跑后转录耗时只能增加：{} vs {}",
            after.stage("transcribing"),
            first_timing.stage("transcribing")
        );
        assert!(
            after.attempts_ms > 0,
            "总耗时应该跨 attempt 累加，实际 {}",
            after.attempts_ms
        );

        let first_transcribing = updates
            .lock()
            .unwrap()
            .iter()
            .find(|u| u.stage == AsrStage::Transcribing)
            .cloned()
            .expect("续跑也要发转写进度");
        assert_eq!(first_transcribing.chunk, Some((1, first_calls)));
    }

    fn ok_transcript(text: &str) -> Transcript {
        Transcript {
            text: text.to_string(),
            raw_output: text.to_string(),
            stop_reason: StopReason::Eos,
            words: None,
            detected_language: None,
        }
    }

    fn degenerate() -> Transcript {
        Transcript {
            text: "ああ".to_string(),
            raw_output: "ああ".to_string(),
            stop_reason: StopReason::MaxTokens,
            words: None,
            detected_language: None,
        }
    }

    #[test]
    fn segment_lang_hands_the_detected_language_downstream() {
        // 非 auto 原样交给下游：策略层给的本来就是规范语种键。
        let forced = ok_transcript("x");
        assert_eq!(segment_lang("ja", &forced), "ja");

        // 检测到的语种统一收成规范键，引擎报的标签名不许漏到策略层。
        let detected = Transcript {
            detected_language: Some("ja".into()),
            ..ok_transcript("x")
        };
        assert_eq!(segment_lang(crate::lang::LANG_AUTO, &detected), "ja");

        let by_name = Transcript {
            detected_language: Some(" Thai ".into()),
            ..ok_transcript("x")
        };
        assert_eq!(segment_lang("auto", &by_name), "th");

        assert_eq!(segment_lang(crate::lang::LANG_AUTO, &forced), "auto");
        let blank = Transcript {
            detected_language: Some("  ".into()),
            ..ok_transcript("x")
        };
        assert_eq!(segment_lang(crate::lang::LANG_AUTO, &blank), "auto");
    }

    #[test]
    fn words_must_cover_every_character_of_the_text() {
        // 标点、空白、大小写不算字。
        assert!(words_cover_text("Hello, world!", ["Hello", "world"]));
        assert!(words_cover_text("你好世界。", ["你好", "世界"]));
        assert!(words_cover_text("HELLO", ["hello"]));
        // 少字就是丢字：尾部、中间、乱序都不行。
        assert!(!words_cover_text("Hello world.", ["Hello"]));
        assert!(!words_cover_text("你好世界", ["你好", "界"]));
        assert!(!words_cover_text("你好世界", ["世界", "你好"]));
        assert!(!words_cover_text("你好", Vec::new()));
        // 词里多出来的字不算丢字，不因此丢词。
        assert!(words_cover_text("你好", ["你好", "啊"]));
        // 文本里没有字可丢。
        assert!(words_cover_text("。。。", Vec::new()));
    }

    #[test]
    fn split_retry_max_tokens_scales_with_duration_and_respects_ceiling() {
        assert_eq!(split_retry_max_tokens(2048, 60.0), 1568);
        assert_eq!(split_retry_max_tokens(2048, 30.0), 848);
        assert_eq!(split_retry_max_tokens(2048, 15.0), 488);
        assert_eq!(split_retry_max_tokens(2048, 7.5), 308);
        assert_eq!(split_retry_max_tokens(2048, 3.0), 256);
        assert_eq!(split_retry_max_tokens(2048, f32::NAN), 256);
        assert_eq!(split_retry_max_tokens(128, 30.0), 128);
    }

    #[test]
    fn degenerate_chunk_is_recovered_by_splitting() {
        let mut decode = |lo: f32, hi: f32| -> Result<Transcript, AsrError> {
            if hi - lo > 25.0 {
                Ok(degenerate())
            } else {
                Ok(ok_transcript(&format!("piece {lo:.1}-{hi:.1}")))
            }
        };
        let mut remaining = MAX_SPLIT_CALLS;
        let parts = recover_by_splitting(
            &mut decode,
            &|| false,
            &mut remaining,
            None,
            0.0,
            60.0,
            MAX_SPLIT_DEPTH,
        )
        .unwrap()
        .expect("60s 块对半切后应该全部收敛为正常窗口");
        assert!(
            parts.len() >= 4,
            "60s → 15s 应为 4 片，实际 {}",
            parts.len()
        );

        assert!((parts[0].0 - 0.0).abs() < 1e-3);
        assert!((parts.last().unwrap().1 - 60.0).abs() < 1e-3);
        for w in parts.windows(2) {
            assert!((w[0].1 - w[1].0).abs() < 1e-3, "子窗口不连续");
        }
        for (_, _, text) in &parts {
            assert!(text.starts_with("piece "), "子窗口文字丢了: {text}");
        }
    }

    #[test]
    fn unrecoverable_chunk_returns_none() {
        let mut decode = |_: f32, _: f32| -> Result<Transcript, AsrError> { Ok(degenerate()) };
        let mut remaining = MAX_SPLIT_CALLS;
        assert!(
            recover_by_splitting(
                &mut decode,
                &|| false,
                &mut remaining,
                None,
                0.0,
                60.0,
                MAX_SPLIT_DEPTH,
            )
            .unwrap()
            .is_none()
        );
    }

    #[test]
    fn depth_zero_never_splits() {
        let mut decode = |_: f32, _: f32| -> Result<Transcript, AsrError> { Ok(degenerate()) };
        let mut remaining = MAX_SPLIT_CALLS;
        assert!(
            recover_by_splitting(&mut decode, &|| false, &mut remaining, None, 0.0, 60.0, 0)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn recover_by_splitting_propagates_cancel_without_calling_next_sibling() {
        let cancelled = std::cell::Cell::new(false);
        let calls = std::cell::Cell::new(0usize);
        let mut decode = |_: f32, _: f32| -> Result<Transcript, AsrError> {
            calls.set(calls.get() + 1);
            cancelled.set(true);
            Ok(ok_transcript("first"))
        };
        let mut remaining = MAX_SPLIT_CALLS;
        let res = recover_by_splitting(
            &mut decode,
            &|| cancelled.get(),
            &mut remaining,
            None,
            0.0,
            60.0,
            MAX_SPLIT_DEPTH,
        );
        assert!(matches!(res, Err(AsrError::Cancelled)));
        assert_eq!(calls.get(), 1, "取消后不得再解右半段");
    }

    #[test]
    fn recover_by_splitting_honors_shared_retry_budget() {
        let calls = std::cell::Cell::new(0usize);
        let mut decode = |_: f32, _: f32| -> Result<Transcript, AsrError> {
            calls.set(calls.get() + 1);
            Ok(degenerate())
        };
        let mut remaining = 2usize;
        let res = recover_by_splitting(
            &mut decode,
            &|| false,
            &mut remaining,
            None,
            0.0,
            60.0,
            MAX_SPLIT_DEPTH,
        )
        .unwrap();
        assert!(res.is_none());
        assert_eq!(calls.get(), 2, "预算用尽后必须立刻停止递归");
    }

    #[test]
    fn recover_by_splitting_propagates_engine_and_io_errors() {
        let calls = std::cell::Cell::new(0usize);
        let mut decode = |_: f32, _: f32| -> Result<Transcript, AsrError> {
            calls.set(calls.get() + 1);
            Err(AsrError::Other("gpu device lost".into()))
        };
        let mut remaining = MAX_SPLIT_CALLS;
        let res = recover_by_splitting(
            &mut decode,
            &|| false,
            &mut remaining,
            None,
            0.0,
            60.0,
            MAX_SPLIT_DEPTH,
        );
        let err = res.expect_err("真实引擎/I/O 错误必须透传，不得吞成 Ok(None)");
        assert!(err.to_string().contains("gpu device lost"), "{err}");
        assert_eq!(calls.get(), 1, "出错后不得继续解右半段");
    }

    #[test]
    fn recover_by_splitting_stops_when_deadline_expires() {
        let calls = std::cell::Cell::new(0usize);
        let mut decode = |_: f32, _: f32| -> Result<Transcript, AsrError> {
            calls.set(calls.get() + 1);
            Ok(degenerate())
        };
        let mut remaining = MAX_SPLIT_CALLS;
        let expired = std::time::Instant::now()
            .checked_sub(std::time::Duration::from_secs(1))
            .unwrap();
        let res = recover_by_splitting(
            &mut decode,
            &|| false,
            &mut remaining,
            Some(expired),
            0.0,
            60.0,
            MAX_SPLIT_DEPTH,
        )
        .unwrap();
        assert!(res.is_none());
        assert_eq!(calls.get(), 0, "墙钟预算耗尽后不得再发起子段推理");
    }

    #[test]
    fn recover_by_splitting_checks_deadline_between_siblings_and_cancel_wins() {
        // 兄弟之间超时：第 1 段返回后越过截止时间，不得再解第 2 段。
        let calls = std::cell::Cell::new(0usize);
        let mut decode = |_: f32, _: f32| -> Result<Transcript, AsrError> {
            calls.set(calls.get() + 1);
            std::thread::sleep(std::time::Duration::from_millis(25));
            Ok(ok_transcript("left"))
        };
        let mut remaining = MAX_SPLIT_CALLS;
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(10);
        let res = recover_by_splitting(
            &mut decode,
            &|| false,
            &mut remaining,
            Some(deadline),
            0.0,
            60.0,
            MAX_SPLIT_DEPTH,
        )
        .unwrap();
        assert!(res.is_none());
        assert_eq!(calls.get(), 1, "左半段已越过截止时间，右半段不得再启动");
        assert_eq!(remaining, MAX_SPLIT_CALLS - 1);

        // 同时取消与超时：Cancelled 必须优先于 Ok(None)。
        let cancelled = true;
        let expired = std::time::Instant::now()
            .checked_sub(std::time::Duration::from_secs(1))
            .unwrap();
        let mut unused = |_: f32, _: f32| -> Result<Transcript, AsrError> {
            panic!("不得在取消+超时后调用 decode")
        };
        let res = recover_by_splitting(
            &mut unused,
            &|| cancelled,
            &mut remaining,
            Some(expired),
            0.0,
            60.0,
            MAX_SPLIT_DEPTH,
        );
        assert!(matches!(res, Err(AsrError::Cancelled)));
    }

    #[test]
    fn refine_words_with_protected_keeps_fallback_outside_speech() {
        let words = vec![
            WordToken {
                word: "fallback".into(),
                start: 10.0,
                end: 15.0,
            },
            WordToken {
                word: "hallucination".into(),
                start: 10.0,
                end: 15.0,
            },
            WordToken {
                word: "spanning".into(),
                start: 0.0,
                end: 10.0,
            },
            WordToken {
                word: "speech".into(),
                start: 20.2,
                end: 21.0,
            },
        ];
        let kept = Pipeline::refine_words_with_protected(
            words,
            &[(0.0, 2.0), (4.0, 6.0), (20.0, 22.0)],
            &[true, false, true, false],
        );
        let texts: Vec<&str> = kept.iter().map(|w| w.word.as_str()).collect();
        assert_eq!(texts, vec!["fallback", "spanning", "speech"]);
        assert_eq!((kept[0].start, kept[0].end), (10.0, 15.0));
        assert_eq!(
            (kept[1].start, kept[1].end),
            (0.0, 10.0),
            "跨多个语音窗的兜底词不得被压缩进中点所在单个窗口"
        );
    }

    #[test]
    fn stage_warning_limiter_caps_detailed_warnings_and_summarizes() {
        let updates = std::sync::Mutex::new(Vec::new());
        let cancel = CancelToken::new();
        let settings = Settings::default();
        let sink = |u: StageUpdate| updates.lock().unwrap().push(u);
        let provider = crate::engine::testing::FakeProvider::new("", Vec::new());
        let pipeline = Pipeline::new(&settings, &provider, sink).with_cancel(&cancel);
        let mut limiter = StageWarningLimiter::new(AsrStage::Transcribing);
        for i in 0..5 {
            limiter
                .record(&pipeline, i, 5, format!("warn {i}"), Some("boom"))
                .unwrap();
        }
        limiter
            .finish(&pipeline, 5, 5, i18n::asr_chunks_skipped_more)
            .unwrap();
        drop(pipeline);
        let list = updates.into_inner().unwrap();
        assert_eq!(list.len(), 4, "3 条明细 + 1 条汇总");
        assert_eq!(limiter.total, 5);
        assert_eq!(limiter.suppressed, 2);
        assert!(
            list[3].warning.as_deref().unwrap_or("").contains('2'),
            "汇总告警需包含被合并数量: {:?}",
            list[3].warning
        );
    }

    #[test]
    fn repair_chunk_partial_and_total_split_errors_keep_usable_text_without_committing() {
        struct ScriptedAsr {
            calls: std::sync::atomic::AtomicUsize,
            fail_both: bool,
        }
        impl AsrEngine for ScriptedAsr {
            fn transcribe(&self, _req: TranscribeRequest<'_>) -> Result<Transcript, EngineError> {
                let n = self
                    .calls
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if self.fail_both || n == 0 {
                    return Err(EngineError::new("bad audio span"));
                }
                Ok(ok_transcript("健康右半段"))
            }
        }
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let dir = std::env::temp_dir().join(format!(
            "oneasr_repair_skip_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let _cleanup = Cleanup(dir.clone());
        let master = dir.join("master.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::create(&master, spec).unwrap();
        for i in 0..(16_000 * 30) {
            let s = ((i as f32 * 0.05).sin() * 4000.0) as i16;
            w.write_sample(s).unwrap();
        }
        w.finalize().unwrap();
        let conv = ConvertedAudio {
            wav_path: master.clone(),
            duration: 30.0,
            work_dir: dir.clone(),
            chunk_sec: 30.0,
            owns_scratch: false,
        };
        let chunk = vad::Chunk {
            start: 0.0,
            end: 30.0,
        };
        let parent = Transcript {
            text: "可用父文本".into(),
            raw_output: "x ".repeat(200),
            stop_reason: crate::engine::StopReason::MaxTokens,
            words: None,
            detected_language: None,
        };
        let settings = Settings::default();
        let cancel = CancelToken::new();
        let warnings = std::sync::Mutex::new(Vec::new());
        let sink = |u: StageUpdate| {
            if let Some(msg) = u.warning {
                warnings.lock().unwrap().push(msg);
            }
        };
        let provider = crate::engine::testing::FakeProvider::new("", Vec::new());
        let pipeline = Pipeline::new(&settings, &provider, sink).with_cancel(&cancel);
        let producer = Producer::default();

        // 1. 左半段非致命失败，右半段健康：保留健康右半段，但不落盘 commit。
        let mut work1 =
            WorkStore::open(&dir, &master, crate::task::TaskKind::Transcribe, &settings).unwrap();
        let asr_partial = ScriptedAsr {
            calls: std::sync::atomic::AtomicUsize::new(0),
            fail_both: false,
        };
        let mut lim1 = StageWarningLimiter::new(AsrStage::Transcribing);
        let segs1 = pipeline
            .repair_chunk(
                &asr_partial,
                &conv,
                &mut work1,
                &producer,
                0,
                1,
                0,
                0.0,
                30.0,
                &chunk,
                "zh",
                parent.clone(),
                false,
                &master,
                None,
                false,
                &[],
                &mut lim1,
            )
            .unwrap();
        assert_eq!(segs1.len(), 1);
        assert_eq!(segs1[0].text, "健康右半段");
        assert!(
            work1
                .read_committed::<ChunkRecord>(StageKey::chunk(0))
                .is_none(),
            "切分丢过失败子段时不得持久化固化缺失"
        );

        // 2. 左右两半均非致命失败：保留可用的父文本，同样不落盘 commit。
        let mut work2 =
            WorkStore::open(&dir, &master, crate::task::TaskKind::Transcribe, &settings).unwrap();
        let asr_total = ScriptedAsr {
            calls: std::sync::atomic::AtomicUsize::new(0),
            fail_both: true,
        };
        let mut lim2 = StageWarningLimiter::new(AsrStage::Transcribing);
        let segs2 = pipeline
            .repair_chunk(
                &asr_total,
                &conv,
                &mut work2,
                &producer,
                0,
                1,
                0,
                0.0,
                30.0,
                &chunk,
                "zh",
                parent,
                false,
                &master,
                None,
                false,
                &[],
                &mut lim2,
            )
            .unwrap();
        assert_eq!(segs2.len(), 1);
        assert_eq!(segs2[0].text, "可用父文本");
        assert!(
            work2
                .read_committed::<ChunkRecord>(StageKey::chunk(0))
                .is_none(),
            "全部子段失败回落父文本时也不得固化缺失"
        );
        assert!(!warnings.lock().unwrap().is_empty());
    }

    #[test]
    fn burn_plan_skips_audio_preserves_subtitles_on_error_and_propagates_cancel() {
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let dir = std::env::temp_dir().join(format!(
            "oneasr_burn_plan_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let _cleanup = Cleanup(dir.clone());

        let mut store = crate::subtitle::presets::UserStylePresetStore::default();
        store
            .add(
                "品牌黄",
                crate::subtitle::styled::AssStyle {
                    font_name: "BrandFont".into(),
                    karaoke_enabled: false,
                    ..Default::default()
                },
            )
            .unwrap();
        store.save_to(&dir.join("subtitle_presets.json")).unwrap();

        let settings = Settings {
            output_burn_mp4: true,
            default_style_preset: "user:user-1".into(),
            ..Settings::default()
        };
        let cancel = CancelToken::new();
        let warnings = std::sync::Mutex::new(Vec::new());
        let sink = |u: StageUpdate| {
            if let Some(msg) = u.warning {
                warnings.lock().unwrap().push((u.stage, msg));
            }
        };
        let provider = crate::engine::testing::FakeProvider::new("", Vec::new());
        let pipeline = Pipeline::new(&settings, &provider, sink).with_cancel(&cancel);
        let measured = Timeline::from_words(
            "clip.mp4",
            "zh",
            "normal",
            Vec::new(),
            false,
            vec![WordToken {
                word: "你好".into(),
                start: 0.0,
                end: 1.0,
            }],
        );
        let rendered = timeline::render(
            &measured,
            &RenderOptions {
                preset: None,
                transcript: None,
                script: crate::text_script::TextScript::Original,
                srt: true,
                vtt: false,
                ass: false,
                lrc: false,
                lrc_length_ms: None,
                json: false,
                min_cue_duration_ms: Some(crate::timeline::DEFAULT_MIN_CUE_DURATION_MS),
                beautify: false,
            },
        )
        .unwrap();

        // 1. 音频文件与确认无视频流的纯音频 MP4 容器均静默跳过；
        // 探测失败/超时（has_video == None）不静默跳过，仍交给 ffmpeg（-map 0:V:0）兜底。
        let video_ok = crate::media::VideoProbeInfo {
            width: Some(1920),
            height: Some(1080),
            has_video: Some(true),
            ..Default::default()
        };
        let no_video = crate::media::VideoProbeInfo {
            has_video: Some(false),
            ..Default::default()
        };
        assert!(
            pipeline
                .build_burn_plan_with_dims(
                    Path::new("clip.wav"),
                    &dir,
                    &dir,
                    "clip",
                    &measured,
                    &rendered,
                    crate::text_script::TextScript::Original,
                    None,
                    None,
                    |_| video_ok,
                )
                .unwrap()
                .is_none()
        );
        assert!(
            pipeline
                .build_burn_plan_with_dims(
                    Path::new("audio_only.mp4"),
                    &dir,
                    &dir,
                    "audio_only",
                    &measured,
                    &rendered,
                    crate::text_script::TextScript::Original,
                    None,
                    None,
                    |_| no_video,
                )
                .unwrap()
                .is_none(),
            "确认无视频流的 MP4 容器不得进入压制"
        );
        assert!(
            pipeline
                .build_burn_plan_with_dims(
                    Path::new("probe_timeout.mp4"),
                    &dir,
                    &dir,
                    "probe_timeout",
                    &measured,
                    &rendered,
                    crate::text_script::TextScript::Original,
                    None,
                    None,
                    |_| crate::media::VideoProbeInfo::default(),
                )
                .unwrap()
                .is_some(),
            "探测失败/超时不得静默跳过有效视频压制"
        );

        // 2. 启动时固化样式快照：任务中途删除并复用 user-1 后仍须使用启动时的 BrandFont。
        let snap = pipeline.snapshot_burn_style(&dir);
        store.remove("user-1");
        store
            .add(
                "被替换",
                crate::subtitle::styled::AssStyle {
                    font_name: "WrongFont".into(),
                    karaoke_enabled: false,
                    ..Default::default()
                },
            )
            .unwrap();
        store.save_to(&dir.join("subtitle_presets.json")).unwrap();
        let plan = pipeline
            .build_burn_plan_with_dims(
                Path::new("clip.mp4"),
                &dir,
                &dir,
                "clip",
                &measured,
                &rendered,
                crate::text_script::TextScript::Original,
                None,
                snap.as_ref(),
                |_| video_ok,
            )
            .unwrap()
            .expect("video should produce burn plan");
        assert!(
            plan.ass_text.contains("BrandFont") && !plan.ass_text.contains("WrongFont"),
            "ASS 必须使用启动时固化的自定义预设快照: {}",
            plan.ass_text
        );

        // 3. 压制失败仅发告警、保留已导出字幕并记录 Burning 耗时。
        let srt = dir.join("clip.srt");
        std::fs::write(&srt, b"keep").unwrap();
        let mut work =
            WorkStore::open(&dir, &srt, crate::task::TaskKind::Transcribe, &settings).unwrap();
        let err_res = pipeline.run_burn_plan_with(Some(plan), &mut work, |_, _, _| {
            Err(crate::subtitle::burn::BurnError::Failed("x264 boom".into()))
        });
        assert!(err_res.is_ok(), "burn failure must not fail the task");
        assert!(srt.is_file(), "exported SRT must survive burn failure");
        let recorded = warnings.lock().unwrap();
        assert!(
            recorded
                .iter()
                .any(|(stage, msg)| *stage == AsrStage::Burning
                    && msg == &i18n::burn_auto_failed()
                    && !msg.contains("x264 boom")),
            "自动导出失败提示须对用户友好且不泄露底层报错: {recorded:?}"
        );

        // 4. 压制被取消必须透传 Cancelled。
        let plan2 = pipeline
            .build_burn_plan_with_dims(
                Path::new("clip.mp4"),
                &dir,
                &dir,
                "clip",
                &measured,
                &rendered,
                crate::text_script::TextScript::Original,
                None,
                snap.as_ref(),
                |_| video_ok,
            )
            .unwrap();
        let cancel_res = pipeline.run_burn_plan_with(plan2, &mut work, |_, _, _| {
            Err(crate::subtitle::burn::BurnError::Cancelled)
        });
        assert!(matches!(cancel_res, Err(AsrError::Cancelled)));
    }

    #[test]
    fn subtitle_output_stem_distinguishes_transcription_from_matching() {
        let transcript = TranscriptInput::default();
        assert_eq!(output_stem("clip", None), "clip");
        assert_eq!(output_stem("clip", Some(&transcript)), "clip.aligned");
    }

    #[test]
    fn empty_txt_body_message_is_bilingual_and_not_about_subtitles() {
        for (lang, expected) in [
            (UiLang::Zh, i18n::ERR_EMPTY_TXT_BODY.zh),
            (UiLang::En, i18n::ERR_EMPTY_TXT_BODY.en),
        ] {
            crate::i18n::with_ui_lang(lang, || {
                assert_eq!(AsrError::EmptyTxtBody.to_string(), expected);
            });
        }
        assert_ne!(
            i18n::ERR_EMPTY_TXT_BODY.zh,
            i18n::ERR_EMPTY_SENTENCE_BOUNDARY.zh
        );
        assert_ne!(
            i18n::ERR_EMPTY_TXT_BODY.en,
            i18n::ERR_EMPTY_SENTENCE_BOUNDARY.en
        );
    }

    #[test]
    fn txt_only_empty_body_returns_empty_txt_body_error() {
        let settings = Settings::default();
        let provider = crate::engine::testing::FakeProvider::new("", Vec::new());
        let pipeline = Pipeline::new(&settings, &provider, |_| {});
        let err = pipeline
            .stage_export_txt_only(Path::new("clip.mp4"), "clip.mp4", Some(String::new()))
            .expect_err("空 TXT 正文必须报错");
        assert!(matches!(err, AsrError::EmptyTxtBody), "{err:?}");
    }

    #[test]
    fn export_txt_takes_the_sentence_text_not_the_asr_body() {
        let dir = TmpDir::new("txt_sentences");
        let settings = Settings {
            output_srt: true,
            output_txt: true,
            output_dir: dir.0.join("out"),
            save_next_to_source: false,
            ..Settings::default()
        };
        let provider = crate::engine::testing::FakeProvider::new("", Vec::new());
        let pipeline = Pipeline::new(&settings, &provider, |_| {});
        let written = pipeline
            .stage_export(
                ExportInput {
                    input: Path::new("clip.mp4"),
                    media_name: "clip.mp4",
                    data_root: &dir.0,
                    speech_segments: Vec::new(),
                    vad_refine: false,
                    transcript: None,
                    txt_body: Some("旧的 ASR 原文".into()),
                    burn_style: None,
                    duration_sec: None,
                },
                AlignOutput {
                    words: vec![
                        WordToken {
                            word: "你好".into(),
                            start: 0.0,
                            end: 0.5,
                        },
                        WordToken {
                            word: "世界".into(),
                            start: 0.5,
                            end: 1.0,
                        },
                    ],
                    protected: vec![false; 2],
                },
                ProcessExportOptions::default(),
            )
            .expect("export");
        let srt = std::fs::read_to_string(&written).expect("srt");
        let txt = std::fs::read_to_string(written.with_file_name("clip.txt")).expect("txt");
        assert!(srt.contains("你好世界"), "{srt}");
        assert_eq!(
            txt, "你好世界\n",
            "正文必须来自句子流（与字幕同源），不是调用方塞进来的 ASR 原文"
        );
    }

    #[test]
    fn output_path_uses_stem() {
        let out = Path::new("Install").join("OneAsr").join("output");
        let input = Path::new("clips").join("lecture_01.mp4");
        assert_eq!(
            output_srt_path(&out, &media_stem(&input)),
            out.join("lecture_01.srt")
        );
    }

    #[test]
    fn check_model_dir_rejects_an_empty_dir() {
        let dir =
            std::env::temp_dir().join(format!("oneasr_empty_model_probe_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let err = check_model_dir(crate::model::ModelId::Qwen3Asr06B, &dir)
            .unwrap_err()
            .to_string();
        assert!(err.contains("不完整"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn format_process_ms_buckets() {
        assert_eq!(format_process_ms(420), "420 ms");
        assert_eq!(format_process_ms(1500), "1.5 s");
        assert_eq!(format_process_ms(12_400), "12 s");
        assert_eq!(format_process_ms(68_000), "1:08");
        assert_eq!(format_process_ms(3_725_000), "1:02:05");
    }

    #[test]
    fn stage_clock_keeps_same_stage_across_chunks() {
        let mut clock = StageClock::new();
        clock.note(&StageUpdate::new(AsrStage::Converting));
        clock.note(&StageUpdate::with_chunk(AsrStage::Transcribing, 1, 3));
        clock.note(&StageUpdate::with_chunk(AsrStage::Transcribing, 2, 3));
        clock.note(&StageUpdate::with_chunk(AsrStage::Transcribing, 3, 3));
        clock.note(&StageUpdate::new(AsrStage::Exporting));
        let timing = clock.finish();
        assert_eq!(timing.stages.len(), 3);
        assert_eq!(timing.stages[0].stage, AsrStage::Converting);
        assert_eq!(timing.stages[1].stage, AsrStage::Transcribing);
        assert_eq!(timing.stages[2].stage, AsrStage::Exporting);
    }

    #[test]
    fn stage_clock_full_pipeline_order() {
        let mut clock = StageClock::new();
        for stage in [
            AsrStage::Converting,
            AsrStage::Planning,
            AsrStage::LoadingAsr,
            AsrStage::Transcribing,
            AsrStage::LoadingAligner,
            AsrStage::Aligning,
            AsrStage::Exporting,
        ] {
            clock.note(&StageUpdate::new(stage));
        }

        let timing = clock.finish();
        let stages: Vec<_> = timing.stages.iter().map(|s| s.stage).collect();
        assert_eq!(
            stages,
            vec![
                AsrStage::Converting,
                AsrStage::Planning,
                AsrStage::LoadingAsr,
                AsrStage::Transcribing,
                AsrStage::LoadingAligner,
                AsrStage::Aligning,
                AsrStage::Exporting,
            ]
        );
        assert_ne!(
            AsrStage::LoadingAsr.label(UiLang::Zh),
            AsrStage::LoadingAligner.label(UiLang::Zh)
        );
        assert_eq!(AsrStage::Planning.label(UiLang::Zh), "分段规划");
        assert_eq!(
            AsrStage::RoughTranscribing.label(UiLang::Zh),
            "热词提取",
            "这一步对外的名字是「热词提取」——「粗转」是内部机制名，不进界面"
        );

        assert_eq!(AsrStage::Transcribing.label(UiLang::Zh), "转写");
        assert_eq!(AsrStage::Aligning.label(UiLang::Zh), "生成时间轴");
        assert!(timing.has_breakdown());
    }

    #[test]
    fn every_stage_has_a_distinct_machine_key() {
        let keys: Vec<&str> = [
            AsrStage::Converting,
            AsrStage::Planning,
            AsrStage::RoughTranscribing,
            AsrStage::LoadingAsr,
            AsrStage::Transcribing,
            AsrStage::LoadingAligner,
            AsrStage::Aligning,
            AsrStage::Exporting,
        ]
        .into_iter()
        .map(AsrStage::key)
        .collect();
        assert_eq!(keys.len(), 8);
        for key in &keys {
            assert!(
                !key.is_empty()
                    && key.chars().all(|c| c.is_ascii_lowercase() || c == '_')
                    && !key.starts_with('_'),
                "key 必须是英文小写蛇形名: {key}"
            );
        }
        let mut sorted = keys.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), keys.len(), "阶段 key 不能重名: {keys:?}");
        assert_eq!(AsrStage::Transcribing.key(), "transcribing");
        assert_eq!(AsrStage::RoughTranscribing.key(), "rough_transcribing");
    }

    #[test]
    fn finish_without_notes_is_empty_for_ui() {
        let timing = StageClock::new().finish();
        assert!(timing.stages.is_empty());
        assert!(timing.is_empty());
        assert!(!timing.has_breakdown());
    }

    #[test]
    fn push_or_merge_combines_adjacent_same_stage() {
        let mut stages = Vec::new();
        push_or_merge_stage(&mut stages, AsrStage::Transcribing, 10);
        push_or_merge_stage(&mut stages, AsrStage::Transcribing, 5);
        assert_eq!(stages.len(), 1);
        assert_eq!(stages[0].elapsed_ms, 15);
    }

    #[test]
    fn model_validation_cache_returns_consistent_results() {
        let root = std::env::temp_dir().join(format!("oneasr_cache_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir =
            crate::model::testing::install_catalog_dir(crate::model::ModelId::Qwen3Asr06B, &root);

        let r1 = check_model_dir(crate::model::ModelId::Qwen3Asr06B, &dir);
        let r2 = check_model_dir(crate::model::ModelId::Qwen3Asr06B, &dir);
        assert!(r1.is_ok(), "first call failed: {r1:?}");
        assert!(r2.is_ok(), "second call failed: {r2:?}");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn device_loss_panic_retries_once_on_cpu() {
        let settings = Settings {
            backend: "auto".into(),
            ..Settings::default()
        };
        let updates = std::sync::Mutex::new(Vec::new());
        let mut on_stage = |update: StageUpdate| {
            updates
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(update);
        };
        let calls = std::cell::Cell::new(0usize);

        let hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let result = run_local_with_device_loss_retry::<()>(
            &settings,
            &mut on_stage,
            &std::sync::Mutex::new(AsrStage::Transcribing),
            |settings, _| {
                calls.set(calls.get() + 1);
                if calls.get() == 1 {
                    panic!(
                        "Error in Device::poll: Validation Error\n\nCaused by:\n  Parent device is lost"
                    );
                }
                assert_eq!(settings.backend, "cpu", "重跑必须换成 CPU");
                Ok(())
            },
        );
        std::panic::set_hook(hook);

        assert!(result.is_ok());
        assert_eq!(calls.get(), 2, "设备丢失恰好重跑一次");
        let updates = updates.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(updates.len(), 1, "只该有重跑那一条 warning 更新");
        assert_eq!(updates[0].stage, AsrStage::Transcribing);
        assert!(updates[0].warning.is_some(), "用户要被告知已改 CPU");
    }

    #[test]
    fn device_loss_error_also_retries_on_cpu() {
        let settings = Settings {
            backend: "auto".into(),
            ..Settings::default()
        };
        let mut on_stage = |_: StageUpdate| {};
        let calls = std::cell::Cell::new(0usize);
        let result = run_local_with_device_loss_retry::<()>(
            &settings,
            &mut on_stage,
            &std::sync::Mutex::new(AsrStage::Aligning),
            |settings, _| {
                calls.set(calls.get() + 1);
                if calls.get() == 1 {
                    return Err(AsrError::Other("dxgi_error_device_removed".into()));
                }
                assert_eq!(settings.backend, "cpu");
                Ok(())
            },
        );
        assert!(result.is_ok());
        assert_eq!(calls.get(), 2);
    }

    #[test]
    fn an_unrecognized_backend_resolves_to_auto_and_falls_back() {
        // resolve_compute_backend 把无法识别的字符串解析成 Auto；回退资格
        // 表必须与它同一张——否则手改 settings.json 写错一个字母，GPU
        // 设备丢失就只会如实报错、永远等不到 CPU 回退。
        let settings = Settings {
            backend: "gou".into(),
            ..Settings::default()
        };
        let mut on_stage = |_: StageUpdate| {};
        let calls = std::cell::Cell::new(0usize);
        let result = run_local_with_device_loss_retry::<()>(
            &settings,
            &mut on_stage,
            &std::sync::Mutex::new(AsrStage::Aligning),
            |settings, _| {
                calls.set(calls.get() + 1);
                if calls.get() == 1 {
                    return Err(AsrError::Other("dxgi_error_device_removed".into()));
                }
                assert_eq!(settings.backend, "cpu");
                Ok(())
            },
        );
        assert!(result.is_ok(), "解析成 Auto 的后端必须能走 CPU 回退");
        assert_eq!(calls.get(), 2);
    }

    #[test]
    fn an_explicit_gpu_backend_surfaces_the_failure_instead_of_falling_back() {
        let settings = Settings {
            backend: "gpu".into(),
            ..Settings::default()
        };
        let updates = std::sync::Mutex::new(Vec::new());
        let mut on_stage = |update: StageUpdate| {
            updates
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(update);
        };
        let calls = std::cell::Cell::new(0usize);
        let result = run_local_with_device_loss_retry::<()>(
            &settings,
            &mut on_stage,
            &std::sync::Mutex::new(AsrStage::Transcribing),
            |_, _| {
                calls.set(calls.get() + 1);
                Err(AsrError::Other("Parent device is lost".into()))
            },
        );

        assert!(result.is_err(), "显式 GPU 要如实报错");
        assert_eq!(calls.get(), 1, "显式 GPU 不该重跑");
        assert!(
            updates.lock().unwrap_or_else(|e| e.into_inner()).is_empty(),
            "也不该报「已改用 CPU」"
        );
    }

    #[test]
    fn vram_exhaustion_also_falls_back_in_auto() {
        let settings = Settings {
            backend: "auto".into(),
            ..Settings::default()
        };
        let mut on_stage = |_: StageUpdate| {};
        let calls = std::cell::Cell::new(0usize);
        let result = run_local_with_device_loss_retry::<()>(
            &settings,
            &mut on_stage,
            &std::sync::Mutex::new(AsrStage::Transcribing),
            |settings, _| {
                calls.set(calls.get() + 1);
                if calls.get() == 1 {
                    return Err(AsrError::Other("CUDA_ERROR_OUT_OF_MEMORY".into()));
                }
                assert_eq!(settings.backend, "cpu");
                Ok(())
            },
        );
        assert!(result.is_ok());
        assert_eq!(calls.get(), 2);
    }

    #[test]
    fn non_device_loss_panic_is_resumed_not_retried() {
        let settings = Settings {
            backend: "gpu".into(),
            ..Settings::default()
        };
        let mut on_stage = |_: StageUpdate| {};
        let calls = std::cell::Cell::new(0usize);
        let hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run_local_with_device_loss_retry::<()>(
                &settings,
                &mut on_stage,
                &std::sync::Mutex::new(AsrStage::Exporting),
                |_, _| {
                    calls.set(calls.get() + 1);
                    panic!("decode blew up");
                },
            )
        }));
        std::panic::set_hook(hook);

        let payload = outcome.expect_err("panic 必须继续往外传");
        assert_eq!(crate::engine::panic_message(&*payload), "decode blew up");
        assert_eq!(calls.get(), 1, "非设备丢失不许重跑");
    }

    #[test]
    fn device_loss_on_cpu_does_not_rerun() {
        let settings = Settings {
            backend: "cpu".into(),
            ..Settings::default()
        };
        let mut on_stage = |_: StageUpdate| {};
        let calls = std::cell::Cell::new(0usize);
        let result = run_local_with_device_loss_retry::<()>(
            &settings,
            &mut on_stage,
            &std::sync::Mutex::new(AsrStage::Transcribing),
            |_, _| {
                calls.set(calls.get() + 1);
                Err(AsrError::Other("Parent device is lost".into()))
            },
        );
        assert!(result.is_err());
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn device_lost_retry_warning_is_bilingual() {
        let zh = i18n::with_ui_lang(UiLang::Zh, i18n::gpu_failed_retry_cpu);
        let en = i18n::with_ui_lang(UiLang::En, i18n::gpu_failed_retry_cpu);
        assert!(zh.contains("CPU"), "{zh}");
        assert!(en.contains("CPU"), "{en}");
        assert_ne!(zh, en);
    }

    #[test]
    fn single_width_decode_materializes_one_chunk_at_a_time() {
        assert_eq!(materialize_group_size(0), 1);
        assert_eq!(materialize_group_size(1), 1);
        assert_eq!(materialize_group_size(2), 8);
        assert_eq!(materialize_group_size(4), 16);
        assert_eq!(materialize_group_size(16), 32);
    }

    #[test]
    fn vtt_and_json_require_timed_output_path() {
        let export = ProcessExportOptions::default();
        let vtt_only = Settings {
            output_srt: false,
            output_txt: false,
            output_vtt: true,
            output_ass: false,
            output_json: false,
            ..Settings::default()
        };
        assert!(PipelinePlan::for_transcribe(&vtt_only, &export).wants_timed_output());

        let json_and_txt = Settings {
            output_srt: false,
            output_txt: true,
            output_vtt: false,
            output_ass: false,
            output_json: true,
            ..Settings::default()
        };
        assert!(PipelinePlan::for_transcribe(&json_and_txt, &export).wants_timed_output());
    }
}

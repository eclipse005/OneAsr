use export::{
    MIN_ALIGN_SEC, attach_transcript_punctuation, has_alignable_word, write_export_file,
    write_words_json,
};

mod export;
mod model_check;

pub use model_check::{
    ModelDirStatus, check_aligner_model_dir, check_asr_model_dir, check_model_dir,
    check_sensevoice_model_dir, invalidate_model_check, model_dir_status, resolve_nemo_file,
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
use crate::hotword::HotwordRun;
use crate::i18n::{self, UiLang, t};
use crate::lang::{to_lang_key, to_qwen_language_label};
use crate::media::{MediaError, convert_to_16k_mono_wav_cancellable, slice_wav, wav_duration_sec};
use crate::model::AdapterKind;
use crate::paths::media_stem;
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
        }
    }
}

#[derive(Debug, Clone)]
pub struct StageUpdate {
    pub stage: AsrStage,
    pub chunk: Option<(usize, usize)>,

    pub warning: Option<String>,
}

impl StageUpdate {
    pub fn new(stage: AsrStage) -> Self {
        Self {
            stage,
            chunk: None,
            warning: None,
        }
    }

    pub fn with_chunk(stage: AsrStage, current: usize, total: usize) -> Self {
        Self {
            stage,
            chunk: Some((current, total)),
            warning: None,
        }
    }

    pub fn with_warning(mut self, message: impl Into<String>) -> Self {
        self.warning = Some(message.into());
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

/// 一段在一次批解码里的结局。解码回调只填它，接入顺序由组内下标决定。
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

/// 从断点续跑账本累计各阶段用时：任务断过也报完整开销。
/// GUI 与 CLI 共用这一个口径，不要在两处各写一份。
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

struct ChunkTranscript {
    start_sec: f64,
    end_sec: f64,
    text: String,
    language: String,

    /// 自带时间轴的 ASR 段内的词级时间轴；外挂对齐的路线里是 `None`。
    words: Option<Vec<TaskAlignToken>>,
}

fn ms_of(started: std::time::Instant) -> u64 {
    started.elapsed().as_millis() as u64
}

/// 一段定稿时要记哪个语种。
///
/// auto 模式（`force_lang == "auto"`）下强制语种不是一种语言，不能原样落盘：
/// 模型自报了就直接用它的（换成 Qwen 的英文名，下游对齐模型与 CTC 的日文切词
/// 都吃这个），模型没报则保留 `auto`，由对齐层退到它自己的默认切分。
fn segment_lang(force_lang: &str, report: &Transcript) -> String {
    if !crate::lang::is_auto_language(force_lang) {
        return force_lang.to_string();
    }
    report
        .detected_language
        .as_deref()
        .map(str::trim)
        .filter(|detected| !detected.is_empty())
        .map(to_qwen_language_label)
        .unwrap_or_else(|| force_lang.to_string())
}

/// 从 `start` 起连续还没落账的段，最多 `limit` 段。不足 2 段时没有东西可并。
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

fn recover_by_splitting<F>(
    decode: &F,
    start: f32,
    end: f32,
    depth: u32,
) -> Option<Vec<(f32, f32, String)>>
where
    F: Fn(f32, f32) -> Result<Transcript, AsrError>,
{
    if depth == 0 || end - start < MIN_SPLIT_SEC {
        return None;
    }
    let mid = 0.5 * (start + end);
    let mut out = Vec::new();
    for (lo, hi) in [(start, mid), (mid, end)] {
        let report = decode(lo, hi).ok()?;
        if degenerate_transcript(&report) {
            out.extend(recover_by_splitting(decode, lo, hi, depth - 1)?);
        } else {
            let text = clean_asr_text(&report.text);
            if !text.is_empty() {
                out.push((lo, hi, text));
            }
        }
    }
    Some(out)
}

#[derive(Debug, Clone, Default)]
pub struct ProcessExportOptions {
    pub words_json: Option<PathBuf>,

    pub timeline_json: bool,

    /// 内部时间轴缓存路径：无论用户是否导出 JSON，都写一份给历史记录用。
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
    run_local_with_device_loss_retry(settings, &mut forward, &last_stage, |settings, on_stage| {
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
    })
}

/// 跑一趟管线；若这一趟因为显卡出错失败（且后端是 `auto`），整趟改用 CPU 再跑一次。
///
/// 两种表现形式都要接住：返回错误，或者在引擎线程里 panic 展开。只接住其中一种，
/// 任务就会停在半路（2026-10-17 用户报告的就是后者）。所以判定与重试只在这里写
/// 一份，CLI 与 GUI 都走它；持有自己的 provider 的前端（GUI 的常驻模型）也能用，
/// 因为这里只管「换一套 settings 再调一次 `run`」。
///
/// **只在 `backend = auto` 下重跑。** 显式选了 `gpu` 的用户要的是「出问题就报错」，
/// 悄悄换成 CPU 会把一次明确的配置失败变成一条跑了半小时才发现的慢任务。
///
/// 重跑时 backend 被换掉，调用方的 provider 工厂据此换一套 provider：后端进了
/// 指纹，工厂会自然重建，不需要额外的 release 协议。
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

/// 这一次失败值不值得整趟改用 CPU 重跑。
///
/// `auto` 的含义是「能 GPU 就 GPU，出问题降级」；`cpu` 本来就在 CPU 上，没有
/// 再降级的余地；`gpu` 是用户的显式选择，不替他改主意。
fn should_retry_on_cpu(message: &str, settings: &Settings) -> bool {
    settings.backend.trim().eq_ignore_ascii_case("auto")
        && (crate::engine::is_device_lost(message)
            || crate::engine::is_out_of_device_memory(message))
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
    run_local_with_device_loss_retry(settings, &mut forward, &last_stage, |settings, on_stage| {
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
    })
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
    multi_chunk: bool,
}

pub fn needs_alignment(settings: &Settings, export: &ProcessExportOptions) -> bool {
    settings.needs_external_aligner(Some(export))
}

/// 这一趟要不要带时间轴的输出（SRT / ASS / 词级 JSON / 内部时间轴）。
///
/// 与 [`needs_alignment`] 的区别是它**不**看谁来产时间轴：自带时间轴的模型
/// 也算「要」，只是不用外挂对齐模型。两者都只看同一个出口列表，不各写一份。
fn wants_timed_output(settings: &Settings, export: &ProcessExportOptions) -> bool {
    settings.output_srt
        || settings.output_vtt
        || settings.output_ass
        || settings.output_json
        || export.words_json.is_some()
        || export.timeline_json
}

struct AsrOutput {
    transcripts: Vec<ChunkTranscript>,
}

struct AlignOutput {
    words: Vec<WordToken>,
}

struct ExportInput<'a> {
    input: &'a Path,
    media_name: &'a str,
    speech_segments: Vec<(f64, f64)>,
    transcript: Option<&'a TranscriptInput>,

    txt_body: Option<String>,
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
        let outcome = self.run_inner(input, media_name, &mut work, export);

        work.add_attempt_ms(started.elapsed().as_millis() as u64);
        outcome
    }

    fn run_inner(
        &self,
        input: &Path,
        media_name: &str,
        work: &mut WorkStore,
        export: ProcessExportOptions,
    ) -> Result<PathBuf, AsrError> {
        if needs_alignment(self.settings, &export) {
            check_aligner_model_dir(&self.settings.aligner_model_dir)?;
        }

        if self.settings.needs_sensevoice_for(&self.settings.language)
            && self
                .settings
                .hotword_run
                .as_ref()
                .is_some_and(HotwordRun::is_usable)
        {
            check_sensevoice_model_dir(&self.settings.resolved_sensevoice_model_dir())?;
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
        let hotword_contexts = self.stage_rough_transcribe(&conv, &vad, &pending_chunks)?;
        if hotword_contexts.is_some() {
            work.add_stage_ms(AsrStage::RoughTranscribing.key(), ms_of(t));
        }
        self.cancel.check()?;
        let asr = self.stage_transcribe_all(&conv, &vad, hotword_contexts.as_ref(), work)?;
        let txt_body = self.txt_body(&asr);
        if !wants_timed_output(self.settings, &export) {
            let t = std::time::Instant::now();
            let output = self.stage_export_txt_only(input, media_name, txt_body);
            work.add_stage_ms(AsrStage::Exporting.key(), ms_of(t));
            return output;
        }
        self.cancel.check()?;
        // 自带时间轴的模型（Fluid Speech Pro）不需要外挂对齐：整条
        // `stage_align_all` 连同对齐模型的加载、目录校验与阶段耗时都跳过。
        let align = if self.settings.uses_native_timestamps() {
            self.native_timeline(&asr)
        } else {
            self.stage_align_all(&conv, &vad, &asr, work)?
        };
        let t = std::time::Instant::now();
        let output = self.stage_export(
            ExportInput {
                input,
                media_name,
                speech_segments: vad.speech_segments,
                transcript: None,
                txt_body,
            },
            align,
            export,
        );
        work.add_stage_ms(AsrStage::Exporting.key(), ms_of(t));
        output
    }

    /// 把 ASR 自报的词级时间轴直接拼成 `AlignOutput`：不加载任何对齐模型。
    ///
    /// 某段非空却没有词级时间轴（例如退化段拆开重解之后）就退到
    /// `place_whole`：整段一个词，总比把整条任务弄失败好。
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
        AlignOutput { words }
    }

    fn txt_body(&self, asr: &AsrOutput) -> Option<String> {
        if !self.settings.output_txt {
            return None;
        }
        Some(txt::body_from_chunks(
            asr.transcripts.iter().map(|t| t.text.as_str()),
            self.settings
                .text_script_for(&to_lang_key(&self.settings.language))
                .unwrap_or(crate::text_script::TextScript::Original),
        ))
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
        write_export_file(&target_dir, &fallback_dir, &stem, "txt", &body)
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
        let outcome =
            self.run_with_transcript_inner(input, media_name, &mut work, transcript, export);
        work.add_attempt_ms(started.elapsed().as_millis() as u64);
        outcome
    }

    fn run_with_transcript_inner(
        &self,
        input: &Path,
        media_name: &str,
        work: &mut WorkStore,
        transcript: &TranscriptInput,
        export: ProcessExportOptions,
    ) -> Result<PathBuf, AsrError> {
        if !crate::settings::timed_output_selected(
            self.settings.output_srt,
            self.settings.output_vtt,
            self.settings.output_ass,
        ) {
            return Err(AsrError::TranscriptRequiresTimedOutput);
        }
        if transcript.text.trim().is_empty() {
            return Err(AsrError::EmptyTranscript);
        }

        check_aligner_model_dir(&self.settings.aligner_model_dir)?;
        self.cancel.check()?;
        let t = std::time::Instant::now();
        let conv = self.stage_prepare(input, work)?;
        work.add_stage_ms(AsrStage::Converting.key(), ms_of(t));
        self.cancel.check()?;
        let align = self.stage_align_transcript(&conv, &transcript.text, work)?;

        let txt_body = self
            .settings
            .output_txt
            .then(|| txt::body(&transcript.text));

        self.stage_export(
            ExportInput {
                input,
                media_name,
                speech_segments: Vec::new(),
                transcript: Some(transcript),
                txt_body,
            },
            align,
            export,
        )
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
            chunk_sec: self.settings.chunk_target_seconds_clamped() as f32,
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
                multi_chunk: plan.multi_chunk,
            });
        }

        let energy_cuts = std::cell::Cell::new(0usize);
        let mut quiet = quiet_finder(&conv.wav_path, &energy_cuts);

        let (chunks, speech_segments) = if conv.duration > conv.chunk_sec {
            match vad::run_vad(&conv.wav_path) {
                Ok(speech) => {
                    let silences =
                        vad::speech_to_silences(&speech, conv.duration, vad::MIN_SILENCE_MICRO);
                    let planned = vad::plan_chunks_with_quiet(
                        conv.duration,
                        &silences,
                        conv.chunk_sec,
                        &mut quiet,
                    );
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
            chunk_sec: self.settings.chunk_target_seconds_clamped(),
            chunks: chunks.iter().map(|c| (c.start, c.end)).collect(),
            speech_segments: speech_segments.clone(),
            multi_chunk,
        });
        Ok(VadPlan {
            chunks,
            speech_segments,
            multi_chunk,
        })
    }

    fn stage_rough_transcribe(
        &self,
        conv: &ConvertedAudio,
        vad: &VadPlan,
        pending_indices: &[usize],
    ) -> Result<Option<std::collections::HashMap<usize, String>>, AsrError> {
        if pending_indices.is_empty() {
            return Ok(None);
        }

        if !self.settings.needs_sensevoice_for(&self.settings.language) {
            return Ok(None);
        }

        let Some(run) = self
            .settings
            .hotword_run
            .as_ref()
            .filter(|run| run.is_usable())
        else {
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
        // 按绝对 chunk 下标建表：即使续跑跳过前面已提交的分块，或批次乱序提交，
        // 每块拿到的仍然是自己的热词上下文，不会整体错位。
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
        self.emit(StageUpdate::new(AsrStage::LoadingAsr));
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
        // 语种提示的格式跟架构走：Qwen 只认它那套英文名（`Chinese`），
        // Fluid 收的是语言 key（`zh`）。auto 模式不编一个具体语种：Qwen 拿
        // `auto` 时 `options_for` 根本不会带语种（走它自己的检测），而逐段定稿时
        // 用的是模型自报的那个语种（见 `segment_lang`）。
        let force_lang = match self.settings.selected_asr_id().adapter() {
            AdapterKind::QwenAsr if crate::lang::is_auto_language(&self.settings.language) => {
                crate::lang::LANG_AUTO.to_string()
            }
            AdapterKind::QwenAsr => to_qwen_language_label(&self.settings.language),
            AdapterKind::FluidSpeech
            | AdapterKind::QwenAligner
            | AdapterKind::CtcAligner
            | AdapterKind::SenseVoiceAsr
            | AdapterKind::SenseVoiceRough => to_lang_key(&self.settings.language),
        };

        let total = vad.chunks.len().max(1);
        let producer = Producer {
            model: self.settings.selected_asr_id().as_str().to_owned(),
            backend: self.settings.backend.clone(),
            ms: 0,
        };
        // 落过盘的段直接接回来，没落盘的排进这一趟——续跑就是"只把剩下的送进去"。
        // 按段下标先摆好：停止之后落盘的段可能和没落盘的交错（库按完成序回调），
        // 顺序靠这个数组恢复，而不是靠"谁先解完"。
        let mut todo: Vec<usize> = Vec::new();
        let mut by_chunk: Vec<Vec<ChunkSegment>> = vec![Vec::new(); vad.chunks.len()];
        for (i, slot) in by_chunk.iter_mut().enumerate() {
            match work.read_committed::<ChunkRecord>(StageKey::chunk(i)) {
                Some(record) => *slot = record.segments,
                None => todo.push(i),
            }
        }
        let resumed = vad.chunks.len() - todo.len();
        if resumed > 0 {
            trace_log(format!("resume: {resumed} chunk(s) already transcribed"));
            self.emit(StageUpdate::with_chunk(
                AsrStage::Transcribing,
                resumed,
                total,
            ));
        }

        // CPU 解码器不能一次多段；模型自己声明不支持批解码（Fluid）也一样。
        // 1 仍走逐段路径，和没开批解码时一样。
        let width = if self.settings.backend.eq_ignore_ascii_case("cpu")
            || !self.settings.asr_supports_batch()
        {
            1
        } else {
            self.settings.asr_batch_clamped()
        };
        // 一次材料化多少段，和"同时解码几段"是两件事：槽位空了要能从后面补，
        // 组太小就没有可补的；组太大则一次切太多 wav、白占一会儿磁盘。
        // 宽度为 1（Fluid、CPU 或批大小=1）时本来就是逐段顺序解码，不存在空槽补位，
        // 一次只切当前这一段，避免 8 份临时 wav 悬在盘上，取消时也不白切后面的段。
        let take = materialize_group_size(width);
        let mut empty_chunks: Vec<usize> = Vec::new();
        let mut settled = resumed;

        for group in todo.chunks(take) {
            self.cancel.check()?;
            let group_started = std::time::Instant::now();
            let group_total = group.len();

            let mut wavs: Vec<PathBuf> = Vec::with_capacity(group_total);
            let mut contexts: Vec<Option<&str>> = Vec::with_capacity(group_total);
            for &i in group {
                let chunk = &vad.chunks[i];
                let path = if vad.multi_chunk {
                    conv.work_dir.join(format!("chunk_{i}.wav"))
                } else {
                    conv.wav_path.clone()
                };
                trace_log(format!(
                    "asr chunk {}/{} span {:.3}-{:.3}s ({:.1}s) wav={}",
                    i + 1,
                    total,
                    chunk.start,
                    chunk.end,
                    chunk.end - chunk.start,
                    path.display(),
                ));
                if vad.multi_chunk
                    && let Err(e) = slice_wav(&conv.wav_path, chunk.start, chunk.end, &path)
                {
                    let _ = std::fs::remove_file(&path);
                    remove_owned_wavs(&wavs, &conv.wav_path);
                    return Err(AsrError::from(e));
                }
                wavs.push(path);
                contexts.push(
                    hotword_contexts
                        .and_then(|all| all.get(&i))
                        .map(String::as_str),
                );
            }

            let reqs: Vec<TranscribeRequest<'_>> = (0..group_total)
                .map(|at| TranscribeRequest {
                    wav: &wavs[at],
                    language: &force_lang,
                    max_new_tokens: self.settings.max_new_tokens,
                    context: contexts[at],
                })
                .collect();

            // 每段的结局先放这里，按组内顺序接进 transcripts：库按完成序回调，
            // 而下游打轴按段序落盘，顺序不能乱。
            let mut slots: Vec<Option<ChunkOutcome>> = (0..group_total).map(|_| None).collect();
            let mut on_item = |at: usize, result: &Result<Transcript, EngineError>| {
                let i = group[at];
                let chunk = &vad.chunks[i];
                slots[at] = Some(match result {
                    Ok(report) if degenerate_transcript(report) => {
                        let had_context = contexts[at].is_some_and(|c| !c.is_empty());
                        ChunkOutcome::Repair(report.clone(), had_context)
                    }
                    Ok(report) => {
                        // 干净的段当场落盘：进程被杀也不丢已经解出来的东西。
                        let segments =
                            self.settle_chunk(work, &producer, i, chunk, &force_lang, report);
                        if segments.is_empty() {
                            empty_chunks.push(i);
                        }
                        ChunkOutcome::Settled(segments)
                    }
                    Err(e) => ChunkOutcome::Failed(e.clone()),
                });
                settled += 1;
                self.emit(StageUpdate::with_chunk(
                    AsrStage::Transcribing,
                    settled,
                    total,
                ));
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

            // 取消之后不再修退化段，也不再报错：已经落盘的段都在，剩下的下次再来。
            let cancelled = self.cancel.is_cancelled();
            let mut failure: Option<AsrError> = None;
            for (at, slot) in slots.into_iter().enumerate() {
                let i = group[at];
                match slot {
                    Some(ChunkOutcome::Settled(segments)) => by_chunk[i] = segments,
                    Some(ChunkOutcome::Repair(report, had_context)) if !cancelled => {
                        let segments = self.repair_chunk(
                            asr.as_ref(),
                            conv,
                            work,
                            &producer,
                            i,
                            total,
                            &vad.chunks[i],
                            &force_lang,
                            report,
                            had_context,
                            &wavs[at],
                        )?;
                        if segments.is_empty() {
                            empty_chunks.push(i);
                        }
                        by_chunk[i] = segments;
                    }
                    Some(ChunkOutcome::Repair(..)) => {}
                    Some(ChunkOutcome::Failed(e)) => {
                        if !cancelled && failure.is_none() {
                            failure =
                                Some(AsrError::TranscribeChunk(i + 1, e.message().to_string()));
                        }
                    }
                    None => {
                        if !cancelled && failure.is_none() {
                            failure = Some(AsrError::TranscribeChunk(
                                i + 1,
                                i18n::asr_batch_short(results.len(), group_total),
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

        let transcripts: Vec<ChunkTranscript> = by_chunk
            .into_iter()
            .flatten()
            .map(chunk_transcript)
            .collect();
        if transcripts.is_empty() {
            return Err(AsrError::EmptyTranscribe(total));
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

    /// 把一段干净的结果落盘，返回它贡献的段（空文本返回空）。
    ///
    /// 不含任何引擎调用：它跑在一次批解码的回调里，那时引擎的锁还握着。
    fn settle_chunk(
        &self,
        work: &mut WorkStore,
        producer: &Producer,
        i: usize,
        chunk: &vad::Chunk,
        force_lang: &str,
        report: &Transcript,
    ) -> Vec<ChunkSegment> {
        let text = clean_asr_text(&report.text);
        if text.is_empty() {
            work.commit_bytes(
                StageKey::chunk(i),
                &ChunkRecord {
                    i,
                    segments: Vec::new(),
                },
                producer,
            );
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
        // 模型自报的词级时间轴是相对本段音频起点的：换成绝对秒数再落盘，
        // 续跑时不用再知道当时切在哪儿。
        let words: Option<Vec<TaskAlignToken>> = report.words.as_ref().map(|tokens| {
            tokens
                .iter()
                .map(|token| {
                    let placed = timeline::place_aligned(
                        &token.text,
                        chunk.start as f64,
                        token.start_sec,
                        token.end_sec,
                    );
                    TaskAlignToken {
                        t: placed.word,
                        s: placed.start,
                        e: placed.end,
                    }
                })
                .collect()
        });
        let segment = ChunkSegment {
            start: chunk.start as f64,
            end: chunk.end as f64,
            text,
            lang: segment_lang(force_lang, report),
            words,
        };
        work.commit_bytes(
            StageKey::chunk(i),
            &ChunkRecord {
                i,
                segments: vec![segment.clone()],
            },
            producer,
        );
        vec![segment]
    }

    /// 退化段的补救：先去 context 重解一次，再不行按切点拆开重解。
    ///
    /// 只在整批返回之后调用——这里要再用一次引擎，放进回调会死锁。
    #[allow(clippy::too_many_arguments)]
    fn repair_chunk(
        &self,
        asr: &dyn AsrEngine,
        conv: &ConvertedAudio,
        work: &mut WorkStore,
        producer: &Producer,
        i: usize,
        total: usize,
        chunk: &vad::Chunk,
        force_lang: &str,
        mut report: Transcript,
        had_context: bool,
        chunk_path: &Path,
    ) -> Result<Vec<ChunkSegment>, AsrError> {
        if had_context && degenerate_transcript(&report) {
            trace_log(format!(
                "asr#{} degenerate with context (stop={:?} raw={} chars) → retry without it",
                i + 1,
                report.stop_reason,
                report.raw_output.chars().count(),
            ));
            match asr.transcribe(TranscribeRequest {
                wav: chunk_path,
                language: force_lang,
                max_new_tokens: self.settings.max_new_tokens,
                context: None,
            }) {
                Ok(retry) if !degenerate_transcript(&retry) => {
                    trace_log(format!("asr#{} recovered without context", i + 1));
                    report = retry;
                }
                Ok(_) => trace_log(format!(
                    "asr#{} still degenerate without context; keeping the hotword result",
                    i + 1
                )),
                Err(e) => trace_log(format!(
                    "asr#{} retry failed ({}); keeping the hotword result",
                    i + 1,
                    e.message()
                )),
            }
        }
        let text = clean_asr_text(&report.text);

        if degenerate_transcript(&report) {
            let chunk_tmp = conv.chunk_tmp();
            let decode_span = |lo: f32, hi: f32| -> Result<Transcript, AsrError> {
                slice_wav(&conv.wav_path, lo, hi, &chunk_tmp)?;
                asr.transcribe(TranscribeRequest {
                    wav: chunk_tmp.as_path(),
                    language: force_lang,
                    max_new_tokens: self.settings.max_new_tokens,
                    context: None,
                })
                .map_err(|e| AsrError::TranscribeChunk(i + 1, e.message().to_string()))
            };
            if let Some(parts) =
                recover_by_splitting(&decode_span, chunk.start, chunk.end, MAX_SPLIT_DEPTH)
            {
                let _ = std::fs::remove_file(&chunk_tmp);
                trace_log(format!(
                    "asr#{} degenerate (stop={:?}, {} chars) → recovered as {} piece(s)",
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
                        // 拆开重解的那几段没有词级时间轴：出口退到整段一个词。
                        words: None,
                    })
                    .collect();
                work.commit_bytes(
                    StageKey::chunk(i),
                    &ChunkRecord {
                        i,
                        segments: segments.clone(),
                    },
                    producer,
                );
                return Ok(segments);
            }
            let _ = std::fs::remove_file(&chunk_tmp);
            trace_log(format!(
                "asr#{} degenerate and unrecoverable (stop={:?}, {} chars)",
                i + 1,
                report.stop_reason,
                text.chars().count(),
            ));
            self.emit(
                StageUpdate::with_chunk(AsrStage::Transcribing, i + 1, total).with_warning(
                    i18n::asr_span_incomplete(chunk.start as f64, chunk.end as f64),
                ),
            );
        }

        Ok(self.settle_chunk(work, producer, i, chunk, force_lang, &report))
    }

    fn stage_align_all(
        &self,
        conv: &ConvertedAudio,
        vad: &VadPlan,
        asr: &AsrOutput,
        work: &mut WorkStore,
    ) -> Result<AlignOutput, AsrError> {
        self.emit(StageUpdate::new(AsrStage::LoadingAligner));
        check_aligner_model_dir(&self.settings.aligner_model_dir)?;
        let load_start = std::time::Instant::now();
        let aligner = self
            .provider
            .load_aligner()
            .map_err(|e| AsrError::LoadAligner(e.message().to_string()))?;
        trace_log(format!(
            "aligner model loaded in {} ms",
            load_start.elapsed().as_millis()
        ));
        work.add_stage_ms(AsrStage::LoadingAligner.key(), ms_of(load_start));

        let mut all_words: Vec<WordToken> = Vec::new();
        let done = work.committed_count(StageName::Align);
        let producer = Producer {
            model: self.settings.selected_aligner_id().as_str().to_owned(),
            backend: self.settings.backend.clone(),
            ms: 0,
        };
        if done > 0 {
            trace_log(format!("resume: {done} segment(s) already aligned"));
            self.emit(StageUpdate::with_chunk(
                AsrStage::Aligning,
                done,
                asr.transcripts.len().max(1),
            ));
        }
        for (i, seg) in asr.transcripts.iter().enumerate() {
            self.cancel.check()?;
            if i < done
                && let Some(record) = work.read_committed::<AlignRecord>(StageKey::align(i))
            {
                all_words.extend(record.tokens.into_iter().map(|token| WordToken {
                    word: token.t,
                    start: token.s,
                    end: token.e,
                }));
                continue;
            }
            self.emit(StageUpdate::with_chunk(
                AsrStage::Aligning,
                i + 1,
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
                let chunk_tmp = conv.chunk_tmp();
                let chunk_path = if vad.multi_chunk {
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

                let result = aligner
                    .align(
                        AlignRequest {
                            wav: chunk_path,
                            text: &seg.text,
                            language: &seg.language,
                        },
                        None,
                    )
                    .map_err(|e| {
                        AsrError::AlignChunk(
                            i + 1,
                            format!("{seg_dur:.1}s"),
                            e.message().to_string(),
                        )
                    })?;
                trace_log(format!("align#{} ok words={}", i + 1, result.len()));

                if vad.multi_chunk {
                    let _ = std::fs::remove_file(chunk_path);
                }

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
                    segment_words.push(timeline::place_aligned(
                        word,
                        seg.start_sec,
                        start_sec,
                        end_sec,
                    ));
                }
            }

            let restored = if self.settings.aligner_strips_punctuation() {
                attach_transcript_punctuation(&seg.text, &segment_words)
            } else {
                segment_words
            };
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
                },
                &producer,
            );
            all_words.extend(restored);
            work.add_stage_ms(AsrStage::Aligning.key(), ms_of(seg_started));
        }

        Ok(AlignOutput { words: all_words })
    }

    fn stage_align_transcript(
        &self,
        conv: &ConvertedAudio,
        transcript: &str,
        work: &mut WorkStore,
    ) -> Result<AlignOutput, AsrError> {
        self.emit(StageUpdate::new(AsrStage::LoadingAligner));
        check_aligner_model_dir(&self.settings.aligner_model_dir)?;
        let t = std::time::Instant::now();
        let aligner = self
            .provider
            .load_aligner()
            .map_err(|e| AsrError::LoadAligner(e.message().to_string()))?;
        work.add_stage_ms(AsrStage::LoadingAligner.key(), ms_of(t));

        let t = std::time::Instant::now();
        self.emit(StageUpdate::new(AsrStage::Aligning));

        let progress = &self.on_stage;
        let mut sink = |done: usize, total: usize| {
            progress.send(StageUpdate::with_chunk(AsrStage::Aligning, done, total));
        };
        let result = aligner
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
        trace_log(format!("align#transcript ok words={}", result.len()));

        let words: Vec<WordToken> = result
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
        if words.is_empty() {
            return Err(AsrError::EmptyAlignment);
        }
        work.add_stage_ms(AsrStage::Aligning.key(), ms_of(t));
        Ok(AlignOutput { words })
    }

    fn stage_export(
        &self,
        src: ExportInput<'_>,
        align: AlignOutput,
        export: ProcessExportOptions,
    ) -> Result<PathBuf, AsrError> {
        let ExportInput {
            input,
            media_name,
            speech_segments,
            transcript,
            txt_body,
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
            words.clone(),
        );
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
                json: self.settings.output_json,
                min_cue_duration_ms: None,
                beautify: self.settings.subtitle_beautify,
            },
        )
        .map_err(AsrError::Other)?;
        let srt_body = rendered.srt;
        let vtt_body = rendered.vtt;
        let ass_body = rendered.ass;
        let json_body = rendered.json;
        if srt_body.as_deref().is_some_and(|b| b.trim().is_empty())
            || ass_body.as_deref().is_some_and(|b| b.trim().is_empty())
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
        if let Some(body) = srt_body.as_deref() {
            primary = Some(write_export_file(
                &target_dir,
                &fallback_dir,
                &stem,
                "srt",
                body,
            )?);
        }
        if let Some(body) = vtt_body.as_deref() {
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
        if let Some(body) = ass_body.as_deref() {
            let path = write_export_file(&target_dir, &fallback_dir, &stem, "ass", body)?;
            if primary.is_none() {
                primary = Some(path);
            }
        }
        if let Some(body) = json_body.as_deref() {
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
                    // 用户勾了 JSON 才在输出目录留一份；否则只写内部缓存。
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

        Ok(primary)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::StopReason;
    use crate::paths::output_srt_path;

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

            for _ in 0..(crate::media::TARGET_SAMPLE_RATE as u64 * 70) {
                w.write_sample(0i16).unwrap();
            }
            w.finalize().unwrap();
        }

        let data_root = dir.0.join("data");
        std::fs::create_dir_all(&data_root).unwrap();
        let settings = Settings {
            language: "zh".into(),
            output_srt: true,
            save_next_to_source: true,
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
        // 非 auto：照抄强制语种（已经是 Qwen 的英文名）。
        let forced = ok_transcript("x");
        assert_eq!(segment_lang("Japanese", &forced), "Japanese");

        // auto + 模型自报了日语：落盘的就是英文名，对齐模型才认得。
        let detected = Transcript {
            detected_language: Some("ja".into()),
            ..ok_transcript("x")
        };
        assert_eq!(segment_lang(crate::lang::LANG_AUTO, &detected), "Japanese");

        // 模型报的是名字而不是 key，同样归一。
        let by_name = Transcript {
            detected_language: Some(" Thai ".into()),
            ..ok_transcript("x")
        };
        assert_eq!(segment_lang("auto", &by_name), "Thai");

        // auto 但模型没报：保留 auto，交给对齐层自己退到默认切分。
        assert_eq!(segment_lang(crate::lang::LANG_AUTO, &forced), "auto");
        let blank = Transcript {
            detected_language: Some("  ".into()),
            ..ok_transcript("x")
        };
        assert_eq!(segment_lang(crate::lang::LANG_AUTO, &blank), "auto");
    }

    #[test]
    fn degenerate_chunk_is_recovered_by_splitting() {
        let decode = |lo: f32, hi: f32| -> Result<Transcript, AsrError> {
            if hi - lo > 25.0 {
                Ok(degenerate())
            } else {
                Ok(ok_transcript(&format!("piece {lo:.1}-{hi:.1}")))
            }
        };
        let parts = recover_by_splitting(&decode, 0.0, 60.0, MAX_SPLIT_DEPTH)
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
        let decode = |_: f32, _: f32| -> Result<Transcript, AsrError> { Ok(degenerate()) };
        assert!(recover_by_splitting(&decode, 0.0, 60.0, MAX_SPLIT_DEPTH).is_none());
    }

    #[test]
    fn depth_zero_never_splits() {
        let decode = |_: f32, _: f32| -> Result<Transcript, AsrError> { Ok(degenerate()) };
        assert!(recover_by_splitting(&decode, 0.0, 60.0, 0).is_none());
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
    fn mixed_export_empty_txt_body_returns_empty_txt_body_error() {
        let settings = Settings {
            output_srt: false,
            output_ass: false,
            output_txt: true,
            ..Settings::default()
        };
        let provider = crate::engine::testing::FakeProvider::new("", Vec::new());
        let pipeline = Pipeline::new(&settings, &provider, |_| {});
        let err = pipeline
            .stage_export(
                ExportInput {
                    input: Path::new("clip.mp4"),
                    media_name: "clip.mp4",
                    speech_segments: Vec::new(),
                    transcript: None,
                    txt_body: Some(String::new()),
                },
                AlignOutput {
                    words: vec![WordToken {
                        start: 0.0,
                        end: 1.0,
                        word: "你好".into(),
                    }],
                },
                ProcessExportOptions::default(),
            )
            .expect_err("空 TXT 正文必须报错");
        assert!(matches!(err, AsrError::EmptyTxtBody), "{err:?}");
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
    fn check_asr_model_dir_rejects_missing() {
        let dir =
            std::env::temp_dir().join(format!("oneasr_empty_model_probe_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let err = check_asr_model_dir(&dir).unwrap_err().to_string();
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
        let dir = std::env::temp_dir().join(format!("oneasr_cache_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("config.json"), b"{}").unwrap();
        std::fs::write(dir.join("tokenizer.json"), b"{}").unwrap();

        let big = vec![0u8; 2048];
        std::fs::write(dir.join("model.safetensors"), &big).unwrap();

        let r1 = check_asr_model_dir(&dir);
        let r2 = check_asr_model_dir(&dir);
        assert!(r1.is_ok(), "first call failed: {r1:?}");
        assert!(r2.is_ok(), "second call failed: {r2:?}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn check_asr_model_dir_uses_shard_filenames_not_tensor_names() {
        let dir = std::env::temp_dir().join(format!("oneasr_shard_index_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("config.json"), b"{}").unwrap();
        std::fs::write(dir.join("tokenizer.json"), b"{}").unwrap();
        std::fs::write(
            dir.join("model.safetensors.index.json"),
            br#"{"weight_map":{"thinker.audio_tower.conv2d1.bias":"model-00001-of-00001.safetensors"}}"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("model-00001-of-00001.safetensors"),
            vec![0u8; 2048],
        )
        .unwrap();

        let err_before = check_asr_model_dir(&dir);
        assert!(err_before.is_ok(), "{err_before:?}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn check_asr_model_dir_names_missing_shard() {
        let dir = std::env::temp_dir().join(format!("oneasr_missing_shard_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("config.json"), b"{}").unwrap();
        std::fs::write(dir.join("tokenizer.json"), b"{}").unwrap();
        std::fs::write(
            dir.join("model.safetensors.index.json"),
            br#"{"weight_map":{"t":"model-00001-of-00001.safetensors"}}"#,
        )
        .unwrap();

        let err = i18n::with_ui_lang(UiLang::Zh, || {
            check_asr_model_dir(&dir).unwrap_err().to_string()
        });
        assert!(err.contains("model-00001-of-00001.safetensors"), "{err}");
        assert!(err.contains("不完整"), "{err}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn asr_and_aligner_ready_caches_do_not_alias() {
        let dir = std::env::temp_dir().join(format!("oneasr_role_cache_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("config.json"), b"{}").unwrap();
        std::fs::write(dir.join("tokenizer.json"), vec![0u8; 2048]).unwrap();
        std::fs::write(dir.join("model.safetensors"), vec![0u8; 2048]).unwrap();

        assert!(check_asr_model_dir(&dir).is_ok());
        let err = check_aligner_model_dir(&dir).unwrap_err().to_string();
        assert!(err.contains("tokenizer_config.json"), "{err}");

        let _ = std::fs::remove_dir_all(&dir);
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
    fn an_explicit_gpu_backend_surfaces_the_failure_instead_of_falling_back() {
        // 选了 GPU 就是要 GPU：出错就报错，别悄悄换成 CPU 跑完再让人以为一切正常。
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
        // 显存不够与设备丢失是两种故障，但动作一样：auto 下降级到 CPU。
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

    /// VTT 与 JSON 输出都必须走带时间轴的管线出口，避免 `can_start()` 放行后运行期误报无输出格式
    /// （TLA+ `WorkStorePipeline::InvFormatGateConsistent`）。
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
        assert!(wants_timed_output(&vtt_only, &export));

        let json_and_txt = Settings {
            output_srt: false,
            output_txt: true,
            output_vtt: false,
            output_ass: false,
            output_json: true,
            ..Settings::default()
        };
        assert!(wants_timed_output(&json_and_txt, &export));
    }
}

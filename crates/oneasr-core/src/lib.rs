pub mod asr;
mod diagnostics;
pub mod engine;
pub mod hotword;
pub mod i18n;
pub mod lang;
pub mod media;
pub mod model;
pub mod paths;
pub mod plan;
pub mod runtime;
pub mod sentence_boundary;
pub mod settings;
pub mod stats;
pub mod subtitle;
pub mod task;
pub mod text_decode;
pub mod text_script;
pub mod timeline;
pub mod transcript;
pub mod txt;
pub mod update;
pub mod vad;

pub use asr::{
    AsrError, AsrStage, ProcessExportOptions, StageClock, StageTiming, StageUpdate, TaskTiming,
    TranscriptInput, accumulated_timing, check_hotword_model_dir, check_model_dir,
    format_process_ms, invalidate_model_check, model_dir_status, process_media_file_with_export,
    process_media_file_with_progress, process_media_file_with_provider,
    process_media_file_with_transcript, process_media_file_with_transcript_export, retry_on_cpu,
};
pub use diagnostics::take_trace;
pub use engine::{
    AlignRequest, AlignedToken, Aligner, AsrEngine, EngineError, EngineProvider, TranscribeRequest,
    Transcript,
};
pub use hotword::{DEFAULT_HOTWORD_GROUP_ID, GroupLookup, HotwordGroup, HotwordRun, HotwordStore};
pub use lang::{
    ALL_LANGUAGES, FLUID_LANGUAGE_IDS, LANG_AUTO, QWEN_ALIGN_LANGUAGE_IDS, QWEN_ASR_LANGUAGE_IDS,
    SENSEVOICE_LANGUAGE_IDS, SOURCE_LANGUAGES, SourceLanguage, is_auto_language,
    normalize_source_language, source_language_by_id,
};
pub use media::{
    AUDIO_EXTS, FfmpegSource, MediaKind, VIDEO_EXTS, ffmpeg_source, is_audio_ext, is_video_ext,
    media_kind, probe_duration_async, probe_duration_sec, resolve_app_root, supported_exts,
};
pub use model::{
    AvailableLanguages, COHERE_TRANSCRIBE_2B, COHERE_TRANSCRIBE_NANO, DownloadHandle,
    DownloadOutcome, DownloadProgress, DownloadState, FLUID_SPEECH_PRO, HotwordCapability,
    LanguageCapability, LanguageSet, ModelCapabilities, ModelId, ModelKind, QWEN_ALIGN_LEGACY,
    QWEN_ALIGN_ULTRA, QWEN3_ASR_06B, QWEN3_ASR_17B, SENSEVOICE_SMALL, available_languages_for,
    available_languages_for_transcript, default_aligner_model_dir, default_asr_model_dir,
    default_sensevoice_model_dir, download_model, probe_writable, resolve_app_root_dir,
    resolve_models_root,
};
pub use paths::{
    DataEnv, DataRoot, DataRootError, DataRootSource, FONTS_DIR, Platform, data_dir, data_root,
    data_root_log_line, default_output_dir, ensure_fonts_dir, fonts_dir, hotwords_path,
    install_settings_path, redact_home, resolve_data_root, resolve_fonts_dir,
    set_data_root_override, settings_path, user_data_base,
};
pub use plan::{PipelinePlan, TRANSCRIPT_ALIGNER, TimingSource};
pub use runtime::init_runtime;
pub use settings::{
    ASR_BATCH_DEFAULT, ASR_BATCH_MAX, ASR_BATCH_MIN, CHUNK_TARGET_DEFAULT_SEC,
    CHUNK_TARGET_MAX_SEC, CHUNK_TARGET_MIN_SEC, CHUNK_TARGET_PRESETS, Settings, SettingsLoadReport,
    clamp_asr_batch, clamp_chunk_target_seconds,
};
pub use text_script::{TextScript, applies_to_language as script_applies_to_language};
pub use timeline::{Cue, RenderOptions, Rendered, Timeline, TimelineWord, read_timeline, render};

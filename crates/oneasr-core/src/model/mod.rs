mod catalog;
pub(crate) mod download;
pub(crate) mod http;
mod path;
mod ready;
#[cfg(any(test, debug_assertions))]
pub mod testing;

pub use catalog::{
    AdapterKind, AvailableLanguages, COHERE_TRANSCRIBE_2B, COHERE_TRANSCRIBE_NANO,
    FLUID_SPEECH_PRO, HotwordCapability, LanguageCapability, LanguageSet, MODELS,
    ModelCapabilities, ModelDefinition, ModelDownloadFile, ModelId, ModelKind, ModelSpec,
    OMNI_ASR_CTC_300M, QWEN_ALIGN_LEGACY, QWEN_ALIGN_ULTRA, QWEN3_ASR_06B, QWEN3_ASR_06B_INT8,
    QWEN3_ASR_17B, QWEN3_ASR_17B_INT8, SENSEVOICE_SMALL, available_languages_for,
    available_languages_for_transcript, model_definition, model_required_files, model_total_bytes,
    spec,
};
pub use download::{
    DownloadHandle, DownloadOutcome, DownloadProgress, DownloadState, download_model,
};
pub use path::{
    default_aligner_model_dir, default_asr_model_dir, default_sensevoice_model_dir,
    resolve_app_root_dir, resolve_exe_dir, resolve_model_dir, resolve_models_root,
};
pub use ready::{file_meets_ready_threshold, probe_writable};

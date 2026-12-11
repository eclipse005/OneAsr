use std::path::PathBuf;

use crate::media::resolve_app_root;
use crate::paths::{DataRootSource, MODELS_DIR, choose_model_dir, data_root};

use super::catalog::ModelId;

pub fn resolve_exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn resolve_app_root_dir() -> PathBuf {
    if let Some(root) = resolve_app_root() {
        return root;
    }
    resolve_exe_dir()
}

pub fn resolve_models_root() -> PathBuf {
    crate::paths::models_root()
}

pub fn resolve_model_dir(model_name: &str) -> PathBuf {
    let install = resolve_app_root_dir();
    let data = crate::paths::data_dir();
    let source = data_root()
        .as_ref()
        .map(|root| root.source)
        .unwrap_or(DataRootSource::Portable);
    let has = |root: &PathBuf| root.join(MODELS_DIR).join(model_name).is_dir();
    choose_model_dir(
        &data,
        &install,
        source,
        model_name,
        has(&data),
        has(&install),
    )
}

pub fn default_asr_model_dir() -> PathBuf {
    resolve_model_dir(ModelId::default_asr().as_str())
}

pub fn default_aligner_model_dir() -> PathBuf {
    resolve_model_dir(ModelId::default_aligner().as_str())
}

pub fn default_sensevoice_model_dir() -> PathBuf {
    resolve_model_dir(crate::model::SENSEVOICE_SMALL)
}

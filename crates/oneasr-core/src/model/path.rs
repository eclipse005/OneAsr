use std::path::PathBuf;

use crate::media::resolve_app_root;
use crate::paths::{MODELS_DIR, choose_model_dir, effective_data_root_source};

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
    let source = effective_data_root_source();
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::{DataRootSource, run_with_scoped_data_root};

    #[test]
    fn scoped_data_root_never_falls_back_to_install_models() {
        let scoped =
            std::env::temp_dir().join(format!("oneasr-scoped-model-{}", std::process::id()));
        let name = crate::model::OMNI_ASR_CTC_300M;
        run_with_scoped_data_root(Some(scoped.clone()), || {
            assert_eq!(effective_data_root_source(), DataRootSource::Explicit);
            assert_eq!(
                resolve_model_dir(name),
                scoped.join(MODELS_DIR).join(name),
                "作用域数据根下解析模型目录绝不能回退到安装目录或本机 models/"
            );
            let install = std::env::temp_dir().join("oneasr-fake-install");
            assert_eq!(
                choose_model_dir(
                    &scoped,
                    &install,
                    effective_data_root_source(),
                    name,
                    false,
                    true,
                ),
                scoped.join(MODELS_DIR).join(name),
                "即便安装目录存在同名模型，作用域隔离下也必须只认作用域目录"
            );
        });
    }
}

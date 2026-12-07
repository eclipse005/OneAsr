use std::path::Path;
use std::sync::Mutex;

use super::backend::ComputeBackend;

use qwen3_aligner_wgpu::align_inference::Aligner as WgpuAligner;
use qwen3_aligner_wgpu::gpu::Backend as AlignerBackend;

use crate::engine::{AlignProgress, AlignRequest, AlignedToken, Aligner, EngineError};

pub(super) struct QwenAlignerAdapter {
    inner: Mutex<WgpuAligner>,
}

impl QwenAlignerAdapter {
    pub(super) fn load(model_dir: &Path, backend: ComputeBackend) -> Result<Self, EngineError> {
        let policy = match backend {
            ComputeBackend::Cpu => AlignerBackend::Cpu,
            ComputeBackend::Gpu => AlignerBackend::Gpu(super::device::aligner_selector_from_env()?),
            ComputeBackend::Auto if super::device::device_pinned() => {
                AlignerBackend::Gpu(super::device::aligner_selector_from_env()?)
            }
            ComputeBackend::Auto => AlignerBackend::Auto,
        };
        WgpuAligner::load_backend(policy, model_dir)
            .map(|inner| Self {
                inner: Mutex::new(inner),
            })
            .map_err(|e| EngineError::new(format!("{e:#}")))
    }

    pub(super) fn backend_name(&self) -> &'static str {
        self.inner
            .lock()
            .map(|inner| inner.backend_name())
            .unwrap_or("unknown")
    }

    pub(super) fn device_desc(&self) -> String {
        self.inner
            .lock()
            .map(|inner| inner.describe())
            .unwrap_or_else(|_| "unavailable".into())
    }
}

impl Aligner for QwenAlignerAdapter {
    fn align(
        &self,
        req: AlignRequest<'_>,
        _on_progress: Option<AlignProgress<'_>>,
    ) -> Result<Vec<AlignedToken>, EngineError> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| EngineError::new(crate::i18n::aligner_busy()))?;
        let hint = language_hint(req.language);
        let items = inner
            .align(req.wav, req.text, hint.as_deref())
            .map_err(|e| EngineError::new(format!("{e:#}")))?;
        Ok(items
            .into_iter()
            .map(|item| AlignedToken {
                text: item.text,
                start_sec: item.start_time,
                end_sec: item.end_time,
            })
            .collect())
    }
}

fn language_hint(language: &str) -> Option<String> {
    let trimmed = language.trim();
    if trimmed.is_empty() || crate::lang::is_auto_language(trimmed) {
        return None;
    }
    Some(crate::lang::to_qwen_language_label(trimmed))
}

#[cfg(test)]
mod tests {
    use super::language_hint;

    #[test]
    fn auto_and_blank_mean_no_hint() {
        assert_eq!(language_hint(""), None);
        assert_eq!(language_hint("   "), None);
        assert_eq!(language_hint("auto"), None);
        assert_eq!(language_hint(" AUTO "), None);
    }

    #[test]
    fn concrete_languages_become_the_aligners_own_names() {
        assert_eq!(language_hint("Japanese").as_deref(), Some("Japanese"));
        assert_eq!(language_hint("ja").as_deref(), Some("Japanese"));
        assert_eq!(language_hint("zh").as_deref(), Some("Chinese"));
        assert_eq!(language_hint("English").as_deref(), Some("English"));
        assert_eq!(language_hint("th").as_deref(), Some("Thai"));
    }
}

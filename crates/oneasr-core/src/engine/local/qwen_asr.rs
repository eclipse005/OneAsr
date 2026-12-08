use super::backend::ComputeBackend;
use std::path::Path;

use qwen3_asr_wgpu::{
    AsrInference, AudioSpec, Backend as AsrBackend, BatchEvents, TranscribeOptions,
    TranscribeResult,
};

use crate::engine::{
    AsrEngine, BatchHooks, EngineError, StopReason, TranscribeRequest, Transcript,
};

pub(super) struct QwenAsrAdapter {
    inner: AsrInference,
}

impl QwenAsrAdapter {
    pub(super) fn load(model_dir: &Path, backend: ComputeBackend) -> Result<Self, EngineError> {
        let pinned = super::device::device_pinned();

        let inner = match (backend, pinned) {
            (ComputeBackend::Cpu, _) => AsrInference::load(model_dir, AsrBackend::Cpu),
            (ComputeBackend::Gpu, false) => AsrInference::load(model_dir, AsrBackend::Gpu),
            (ComputeBackend::Auto, false) => AsrInference::load(model_dir, AsrBackend::Auto),
            (ComputeBackend::Gpu | ComputeBackend::Auto, true) => {
                AsrInference::load_on(model_dir, super::device::asr_selector_from_env()?)
            }
        };
        inner
            .map(|inner| Self { inner })
            .map_err(|e| EngineError::new(format!("{e:#}")))
    }

    pub(super) fn device_description(&self) -> String {
        self.inner.device_description()
    }
}

fn transcript_from(report: TranscribeResult) -> Transcript {
    Transcript {
        detected_language: detected_language(&report.language),
        text: report.text,
        raw_output: report.raw_output,
        stop_reason: match report.stop_reason {
            qwen3_asr_wgpu::StopReason::Eos => StopReason::Eos,
            qwen3_asr_wgpu::StopReason::MaxTokens => StopReason::MaxTokens,
        },
        words: None,
    }
}

fn detected_language(reported: &str) -> Option<String> {
    let trimmed = reported.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(crate::lang::to_lang_key(trimmed))
}

fn options_for(req: TranscribeRequest<'_>) -> TranscribeOptions {
    let mut opts = TranscribeOptions::default().with_max_new_tokens(req.max_new_tokens);
    if !req.language.trim().is_empty() && !crate::lang::is_auto_language(req.language) {
        // 策略层只给规范语种键（zh / ja / auto…）；Qwen 要的是它自己那套标签名。
        opts = opts.with_language(crate::lang::to_qwen_language_label(req.language));
    }
    if let Some(context) = req.context.filter(|c| !c.is_empty()) {
        opts = opts.with_context(context.to_string());
    }
    opts
}

impl AsrEngine for QwenAsrAdapter {
    fn transcribe(&self, req: TranscribeRequest<'_>) -> Result<Transcript, EngineError> {
        let path = req
            .wav
            .to_str()
            .ok_or_else(|| EngineError::new(crate::i18n::audio_path_not_utf8()))?;
        self.inner
            .transcribe(path, options_for(req))
            .map(transcript_from)
            .map_err(|e| EngineError::new(format!("{e:#}")))
    }

    fn transcribe_batch_with(
        &self,
        items: &[TranscribeRequest<'_>],
        hooks: BatchHooks<'_>,
    ) -> Vec<Result<Transcript, EngineError>> {
        let BatchHooks {
            width,
            on_item,
            should_stop,
        } = hooks;
        if items.is_empty() {
            return Vec::new();
        }
        let specs: Vec<AudioSpec> = items.iter().copied().map(spec_for).collect();
        let mut bridge = Bridge {
            on_item,
            should_stop,
        };
        self.inner
            .transcribe_specs_with(
                &specs,
                &TranscribeOptions::default(),
                width.max(1),
                &mut bridge,
            )
            .into_iter()
            .map(|outcome| outcome.result.map(transcript_from).map_err(engine_error))
            .collect()
    }
}

fn transcript_from_ref(report: &TranscribeResult) -> Transcript {
    Transcript {
        detected_language: detected_language(&report.language),
        text: report.text.clone(),
        raw_output: report.raw_output.clone(),
        stop_reason: match report.stop_reason {
            qwen3_asr_wgpu::StopReason::Eos => StopReason::Eos,
            qwen3_asr_wgpu::StopReason::MaxTokens => StopReason::MaxTokens,
        },
        words: None,
    }
}

fn engine_error(e: qwen3_asr_wgpu::AsrError) -> EngineError {
    EngineError::new(format!("{e:#}"))
}

fn spec_for(req: TranscribeRequest<'_>) -> AudioSpec {
    let opts = options_for(req);
    AudioSpec {
        audio: req.wav.to_path_buf(),
        language: opts.language,
        context: opts.context,
        max_new_tokens: opts.max_new_tokens,
    }
}

struct Bridge<'a> {
    on_item: &'a mut (dyn FnMut(usize, &Result<Transcript, EngineError>) + 'a),
    should_stop: &'a (dyn Fn() -> bool + 'a),
}

impl BatchEvents for Bridge<'_> {
    fn on_item(&mut self, index: usize, result: &qwen3_asr_wgpu::Result<TranscribeResult>) {
        let ours = match result {
            Ok(report) => Ok(transcript_from_ref(report)),
            Err(e) => Err(EngineError::new(format!("{e:#}"))),
        };
        (self.on_item)(index, &ours);
    }

    fn should_stop(&mut self) -> bool {
        (self.should_stop)()
    }
}

#[cfg(test)]
mod tests {
    use super::{detected_language, options_for};
    use crate::engine::TranscribeRequest;
    use std::path::Path;

    fn opts(language: &str) -> qwen3_asr_wgpu::TranscribeOptions {
        options_for(TranscribeRequest {
            wav: Path::new("chunk.wav"),
            language,
            max_new_tokens: 128,
            context: Some("窦神归来"),
        })
    }

    #[test]
    fn auto_and_blank_leave_the_language_unset() {
        assert_eq!(opts("auto").language, None);
        assert_eq!(opts(" AUTO ").language, None);
        assert_eq!(opts("").language, None);
        assert_eq!(opts("   ").language, None);
    }

    #[test]
    fn concrete_languages_become_qwens_own_labels() {
        assert_eq!(opts("zh").language.as_deref(), Some("Chinese"));
        assert_eq!(opts("Chinese").language.as_deref(), Some("Chinese"));
        assert_eq!(opts("th").language.as_deref(), Some("Thai"));
        assert_eq!(opts("ja").language.as_deref(), Some("Japanese"));

        let forced = opts("th");
        assert_eq!(forced.max_new_tokens, 128);
        assert_eq!(forced.context, "窦神归来");
    }

    #[test]
    fn detected_language_is_normalised_to_a_key() {
        assert_eq!(detected_language("Chinese").as_deref(), Some("zh"));
        assert_eq!(detected_language("Japanese").as_deref(), Some("ja"));
        assert_eq!(detected_language(" Thai ").as_deref(), Some("th"));
        assert_eq!(detected_language(""), None);
        assert_eq!(detected_language("   "), None);
    }
}

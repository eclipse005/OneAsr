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
        // Qwen3-ASR 不自报时间轴：仍由外挂对齐模型产出。
        words: None,
    }
}

/// 库交回的语种名（`"Japanese"` / `"Chinese"`）→ 归一后的 key（`"ja"` / `"zh"`）。
///
/// 存 key 而不是名字：管线只拿它当「要不要给它配的语种提示」的证据，下游
/// 真要用名字时会自己经 `to_qwen_language_label` 转一次。空串（模型没报）→ `None`，
/// 不在这里编一个默认语种。
fn detected_language(reported: &str) -> Option<String> {
    let trimmed = reported.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(crate::lang::to_lang_key(trimmed))
}

fn options_for(req: TranscribeRequest<'_>) -> TranscribeOptions {
    let mut opts = TranscribeOptions::default().with_max_new_tokens(req.max_new_tokens);
    // `auto` / 空串一律**不**调 `with_language`：那才是库的原生自动检测路径
    // （它会把检测到的语种写进 `TranscribeResult::language`，管线靠它给下游
    // 对齐模型补提示）。写成 `with_language("auto")` 会直接报 unsupported language。
    if !req.language.trim().is_empty() && !crate::lang::is_auto_language(req.language) {
        opts = opts.with_language(req.language.to_string());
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

/// 库的逐条结果 → 本项目的 `Transcript`：拷贝四个字段（文本很短），不动原始 `Result`。
fn transcript_from_ref(report: &TranscribeResult) -> Transcript {
    Transcript {
        detected_language: detected_language(&report.language),
        text: report.text.clone(),
        raw_output: report.raw_output.clone(),
        stop_reason: match report.stop_reason {
            qwen3_asr_wgpu::StopReason::Eos => StopReason::Eos,
            qwen3_asr_wgpu::StopReason::MaxTokens => StopReason::MaxTokens,
        },
        // Qwen3-ASR 不自报时间轴：仍由外挂对齐模型产出。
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

/// 库的 `BatchEvents` 桥：逐条回调换成项目的回调，取消问项目的标记。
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
        // 不带语种才是库的原生自动检测路径：检测到的语种会写进
        // `TranscribeResult::language`，管线靠它给下游对齐模型补提示。
        assert_eq!(opts("auto").language, None);
        assert_eq!(opts(" AUTO ").language, None);
        assert_eq!(opts("").language, None);
        assert_eq!(opts("   ").language, None);
    }

    #[test]
    fn concrete_languages_are_forced_through_untouched() {
        assert_eq!(opts("Chinese").language.as_deref(), Some("Chinese"));
        assert_eq!(opts("Thai").language.as_deref(), Some("Thai"));
        // 库自己会把 code 归一成名字，这里不替它做。
        assert_eq!(opts("ja").language.as_deref(), Some("ja"));

        // 语种开关不该顺手动到别的东西。
        let forced = opts("Thai");
        assert_eq!(forced.max_new_tokens, 128);
        assert_eq!(forced.context, "窦神归来");
    }

    #[test]
    fn detected_language_is_normalised_to_a_key() {
        assert_eq!(detected_language("Chinese").as_deref(), Some("zh"));
        assert_eq!(detected_language("Japanese").as_deref(), Some("ja"));
        assert_eq!(detected_language(" Thai ").as_deref(), Some("th"));
        // 模型没报就留空：不在这里编一个默认语种。
        assert_eq!(detected_language(""), None);
        assert_eq!(detected_language("   "), None);
    }
}

use super::backend::ComputeBackend;
use std::path::Path;

use qwen3_asr_wgpu::{
    AsrInference, AudioSpec, Backend as AsrBackend, TranscribeOptions, TranscribeResult,
};

use crate::diagnostics::trace_log;
use crate::engine::{AsrEngine, EngineError, StopReason, TranscribeRequest, Transcript};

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
        text: report.text,
        raw_output: report.raw_output,
        stop_reason: match report.stop_reason {
            qwen3_asr_wgpu::StopReason::Eos => StopReason::Eos,
            qwen3_asr_wgpu::StopReason::MaxTokens => StopReason::MaxTokens,
        },
    }
}

fn options_for(req: TranscribeRequest<'_>) -> TranscribeOptions {
    let mut opts = TranscribeOptions::default()
        .with_max_new_tokens(req.max_new_tokens)
        .with_language(req.language.to_string());
    if let Some(context) = req.context.filter(|c| !c.is_empty()) {
        opts = opts.with_context(context.to_string());
    }
    opts
}

/// 引擎在 CPU 解码器上拒绝 batch>1，原文是这一句。命中就退回逐段，不把整趟任务打死。
const GPU_BATCH_REQUIRED: &str = "batch decode needs the GPU decoder";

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

    fn transcribe_batch(
        &self,
        items: &[TranscribeRequest<'_>],
    ) -> Result<Vec<Transcript>, EngineError> {
        if items.len() < 2 {
            return items
                .iter()
                .copied()
                .map(|req| self.transcribe(req))
                .collect();
        }
        let specs: Vec<AudioSpec> = items
            .iter()
            .copied()
            .map(|req| {
                let opts = options_for(req);
                AudioSpec {
                    audio: req.wav.to_path_buf(),
                    language: opts.language,
                    context: opts.context,
                    max_new_tokens: opts.max_new_tokens,
                }
            })
            .collect();
        match self
            .inner
            .transcribe_specs(&specs, &TranscribeOptions::default(), items.len())
        {
            Ok(reports) => Ok(reports.into_iter().map(transcript_from).collect()),
            Err(e) if format!("{e:#}").contains(GPU_BATCH_REQUIRED) => {
                trace_log("asr batch needs the GPU decoder; decoding one segment at a time");
                items
                    .iter()
                    .copied()
                    .map(|req| self.transcribe(req))
                    .collect()
            }
            Err(e) => Err(EngineError::new(format!("{e:#}"))),
        }
    }
}

//! Fluid Speech Pro（NeMo `.nemo` 单文件权重）的 ASR 适配器。
//!
//! 它是 `AdapterKind::FluidSpeech` 的实现，与 `QwenAsrAdapter` 并列：Qwen 那一路
//! 交出的 `words` 是 `None`，时间轴全靠外挂对齐模型；这一路自带词级时间轴，
//! 打开 `fluid_native_timestamps` 时整条外挂对齐链路都不需要跑。

use super::backend::ComputeBackend;
use std::path::Path;
use std::sync::Mutex;

use fluid_speech_pro::api::{
    Backend as FluidBackend, LoadOptions, TimestampConfig, TimestampType, TranscribeOptions,
    Transcriber,
};

use crate::diagnostics::trace_log;
use crate::engine::{
    AlignedToken, AsrEngine, EngineError, StopReason, TranscribeRequest, Transcript,
};

pub(super) struct FluidAsrAdapter {
    /// `Transcriber::transcribe_file_with` 要 `&mut self`，而 `AsrEngine` 的
    /// 方法都是 `&self`：一把锁把调用串起来，也顺带保证同一份 GPU 暂存区不被并发用。
    inner: Mutex<Transcriber>,
    device_desc: String,
}

impl FluidAsrAdapter {
    pub(super) fn load(
        model_dir: &Path,
        backend: ComputeBackend,
        clean_mode: bool,
    ) -> Result<Self, EngineError> {
        // 权重就在模型目录里，具体文件名由目录内容决定（规范名或唯一的 `.nemo`）。
        let nemo = crate::asr::resolve_nemo_file(model_dir).map_err(EngineError::new)?;
        let pinned = super::device::device_pinned();

        let inner = match (backend, pinned) {
            (ComputeBackend::Cpu, _) => Transcriber::load_with(
                &nemo,
                LoadOptions::new(FluidBackend::Cpu).with_clean_mode(clean_mode),
            ),
            // 钉了设备却装不上就必须失败：让 `LocalEngineProvider` 按 Qwen 的老路
            // 回落到 CPU，而不是自己悄悄降级。
            (ComputeBackend::Gpu, _) | (ComputeBackend::Auto, true) => {
                let options = LoadOptions::new(FluidBackend::Gpu)
                    .with_device_selector(super::device::fluid_selector_from_env()?)
                    .with_clean_mode(clean_mode);
                Transcriber::load_with(&nemo, options)
            }
            // 没钉设备：先试 GPU，装不上就退回 CPU（与 Qwen 的 Auto 语义一致）。
            (ComputeBackend::Auto, false) => {
                match Transcriber::load_with(
                    &nemo,
                    LoadOptions::new(FluidBackend::Gpu).with_clean_mode(clean_mode),
                ) {
                    Ok(inner) => Ok(inner),
                    Err(e) => {
                        trace_log(format!(
                            "fluid gpu load failed ({e:#}), falling back to cpu"
                        ));
                        Transcriber::load_with(
                            &nemo,
                            LoadOptions::new(FluidBackend::Cpu).with_clean_mode(clean_mode),
                        )
                    }
                }
            }
        };
        inner
            .map(|inner| Self {
                device_desc: inner.device_description(),
                inner: Mutex::new(inner),
            })
            .map_err(|e| EngineError::new(format!("{e:#}")))
    }

    pub(super) fn device_description(&self) -> &str {
        &self.device_desc
    }
}

/// 词级时间轴始终要：它只是解码之后的 CPU 后处理（<0.1 ms），
/// 不是模型配置。这样切换 `fluid_native_timestamps` 永远不用重装 GPU 权重。
fn options() -> TranscribeOptions {
    TranscribeOptions {
        timestamps: TimestampConfig {
            timestamp_type: TimestampType::Word,
            ..TimestampConfig::default()
        },
        ..TranscribeOptions::default()
    }
}

fn transcript_from(out: fluid_speech_pro::api::Transcript) -> Transcript {
    let words: Vec<AlignedToken> = out
        .words
        .iter()
        .map(|w| AlignedToken {
            text: w.word.clone(),
            start_sec: f64::from(w.start),
            end_sec: f64::from(w.end),
        })
        .collect();
    Transcript {
        text: out.text.clone(),
        raw_output: out.text,
        stop_reason: StopReason::Eos,
        words: Some(words),
        // Fluid 不回报检测到的语种：`reports_language` 就是 false，
        // 搭 ForcedAligner Ultra 时拿不到逐段语种提示。
        detected_language: None,
    }
}

impl AsrEngine for FluidAsrAdapter {
    fn transcribe(&self, req: TranscribeRequest<'_>) -> Result<Transcript, EngineError> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| EngineError::new(crate::i18n::t(crate::i18n::ERR_IO)))?;
        inner
            .transcribe_file_with(req.wav, &options())
            .map(transcript_from)
            .map_err(|e| EngineError::new(format!("{e:#}")))
    }

    // `transcribe_batch_with` 走 `AsrEngine` 的默认实现：Fluid 的 `batch_decode`
    // 是 false，`stage_transcribe_all` 会把宽度压到 1，逐段解就对了。
}

#[cfg(test)]
mod tests {
    use super::options;
    use fluid_speech_pro::api::{TimestampConfig, TimestampType};

    #[test]
    fn word_timestamps_are_always_requested() {
        // 只要词级时间轴就够：段级 / 字级等于多做一遍分组，而 SRT 与 words.json
        // 都按词走。切换 `fluid_native_timestamps` 不该影响这里，否则就得重装权重。
        assert_eq!(options().timestamps.timestamp_type, TimestampType::Word);
        assert_eq!(
            options().timestamps,
            TimestampConfig {
                timestamp_type: TimestampType::Word,
                ..TimestampConfig::default()
            }
        );
    }
}

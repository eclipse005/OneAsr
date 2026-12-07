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
    inner: Mutex<Transcriber>,
    device_desc: String,
}

impl FluidAsrAdapter {
    pub(super) fn load(
        model_dir: &Path,
        backend: ComputeBackend,
        clean_mode: bool,
    ) -> Result<Self, EngineError> {
        let nemo = crate::asr::resolve_nemo_file(model_dir).map_err(EngineError::new)?;
        let pinned = super::device::device_pinned();

        let inner = match (backend, pinned) {
            (ComputeBackend::Cpu, _) => Transcriber::load_with(
                &nemo,
                LoadOptions::new(FluidBackend::Cpu).with_clean_mode(clean_mode),
            ),
            (ComputeBackend::Gpu, _) | (ComputeBackend::Auto, true) => {
                let options = LoadOptions::new(FluidBackend::Gpu)
                    .with_device_selector(super::device::fluid_selector_from_env()?)
                    .with_clean_mode(clean_mode);
                Transcriber::load_with(&nemo, options)
            }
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
}

#[cfg(test)]
mod tests {
    use super::options;
    use fluid_speech_pro::api::{TimestampConfig, TimestampType};

    #[test]
    fn word_timestamps_are_always_requested() {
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

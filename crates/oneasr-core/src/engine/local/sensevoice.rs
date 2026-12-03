use std::path::Path;
use std::sync::Mutex;

use sensevoice_small_wgpu::{Model, Options as SenseOptions, VadSegment};

use super::backend::ComputeBackend;
use crate::engine::{AsrEngine, EngineError, RoughAsr, StopReason, TranscribeRequest, Transcript};

const SAMPLES_PER_MS: f64 = 16.0;

pub const REQUIRED_FILES: [&str; 4] = [
    "model.pt",
    "chn_jpn_yue_eng_ko_spectok.bpe.model",
    "tokens.json",
    "am.mvn",
];

pub(super) struct SenseVoiceRoughAdapter {
    inner: Model,
}

/// SenseVoiceSmall 当正式 ASR 用：一段音频进去，一整段文本出来。
///
/// `AsrEngine::transcribe` 收的是 `&self`，而库的推理要 `&mut Model`：用 `Mutex`
/// 把 `&self` 这一层接住。管线对不支持批解码的模型按段顺序调用，不存在并发争用。
pub(super) struct SenseVoiceAsrAdapter {
    inner: Mutex<Model>,
    /// 装载时就定下的设备串：锁定一次就能拿到，不必为了一行日志再抢锁。
    device: String,
}

impl SenseVoiceAsrAdapter {
    pub(super) fn load(model_dir: &Path, backend: ComputeBackend) -> Result<Self, EngineError> {
        let device = match backend {
            ComputeBackend::Cpu => "cpu".to_string(),
            _ => super::device::sensevoice_device_from_env(),
        };
        Model::load(model_dir, &device)
            .map(|inner| Self {
                device: inner.device().to_string(),
                inner: Mutex::new(inner),
            })
            .map_err(|e| EngineError::new(format!("{e:#}")))
    }

    pub(super) fn device_description(&self) -> String {
        self.device.clone()
    }
}

impl AsrEngine for SenseVoiceAsrAdapter {
    fn transcribe(&self, req: TranscribeRequest<'_>) -> Result<Transcript, EngineError> {
        let samples = sensevoice_small_wgpu::load_audio(req.wav)
            .map_err(|e| EngineError::new(format!("{e:#}")))?;
        // 锁中毒（别的线程在持锁时 panic）不该让转写永远报错：拿回里面的模型继续用。
        let mut model = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        model
            .reserve_samples(samples.len())
            .map_err(|e| EngineError::new(format!("{e:#}")))?;
        let report = model
            .transcribe(
                &samples,
                &SenseOptions {
                    // 库只认 auto|zh|en|yue|ja|ko：传 key，不传界面上的语言名。
                    language: crate::lang::to_lang_key(req.language),
                    use_itn: true,
                    ban_emo_unk: false,
                    // 整段就是一段：不切段、不合并。
                    segments: Vec::new(),
                    merge_ms: 0.0,
                },
            )
            .map_err(|e| EngineError::new(format!("{e:#}")))?;
        Ok(Transcript {
            // 库交出的 `text` 已经去过标签（`rich_post`）；`raw` 是带标签的原串。
            text: report.text,
            raw_output: report.raw,
            stop_reason: StopReason::Eos,
            // SenseVoice 不自报词级时间轴，也不在能力表里声明自报语种：
            // 时间轴仍由外挂对齐模型出。
            words: None,
            detected_language: None,
        })
    }
}

impl SenseVoiceRoughAdapter {
    pub(super) fn load(model_dir: &Path, backend: ComputeBackend) -> Result<Self, EngineError> {
        let device = match backend {
            ComputeBackend::Cpu => "cpu".to_string(),
            _ => super::device::sensevoice_device_from_env(),
        };
        Model::load(model_dir, &device)
            .map(|inner| Self { inner })
            .map_err(|e| EngineError::new(format!("{e:#}")))
    }

    pub(super) fn device_description(&self) -> String {
        self.inner.device().to_string()
    }
}

impl RoughAsr for SenseVoiceRoughAdapter {
    fn transcribe_chunks(
        &mut self,
        wav: &Path,
        chunks: &[(f32, f32)],
    ) -> Result<Vec<String>, EngineError> {
        if chunks.is_empty() {
            return Ok(Vec::new());
        }
        let samples = sensevoice_small_wgpu::load_audio(wav)
            .map_err(|e| EngineError::new(format!("{e:#}")))?;
        let segments: Vec<VadSegment> = chunks
            .iter()
            .map(|(start, end)| VadSegment {
                start_ms: f64::from(*start) * 1000.0,
                end_ms: f64::from(*end) * 1000.0,
            })
            .collect();

        let longest = segments
            .iter()
            .map(|seg| ((seg.end_ms - seg.start_ms) * SAMPLES_PER_MS) as usize)
            .max()
            .unwrap_or(0);
        self.inner
            .reserve_samples(longest)
            .map_err(|e| EngineError::new(format!("{e:#}")))?;

        let report = self
            .inner
            .transcribe(
                &samples,
                &SenseOptions {
                    language: "auto".to_string(),
                    use_itn: true,
                    ban_emo_unk: false,
                    segments: segments.clone(),
                    merge_ms: 0.0,
                },
            )
            .map_err(|e| EngineError::new(format!("{e:#}")))?;

        let mut texts = vec![String::new(); segments.len()];
        for out in &report.segments {
            if let Some(i) = segments
                .iter()
                .position(|seg| (seg.start_ms - out.start_ms).abs() < 1e-6)
                && let Some(slot) = texts.get_mut(i)
            {
                *slot = strip_tags(&out.raw);
            }
        }
        Ok(texts)
    }
}

fn strip_tags(raw: &str) -> String {
    let mut rest = raw;
    for _ in 0..4 {
        let Some(stripped) = rest.strip_prefix("<|") else {
            break;
        };
        let Some(end) = stripped.find("|>") else {
            break;
        };
        rest = &stripped[end + 2..];
    }
    rest.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::strip_tags;

    #[test]
    fn strips_the_four_sensevoice_tags() {
        assert_eq!(
            strip_tags("<|zh|><|NEUTRAL|><|Speech|><|woitn|>今天讲窦神归来"),
            "今天讲窦神归来"
        );
    }

    #[test]
    fn tolerates_fewer_tags_and_plain_text() {
        assert_eq!(strip_tags("<|zh|>你好"), "你好");
        assert_eq!(strip_tags("没有标签"), "没有标签");
        assert_eq!(strip_tags(""), "");
    }
}

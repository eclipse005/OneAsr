use std::fmt;
use std::path::Path;

pub mod local;

#[cfg(any(test, debug_assertions))]
pub mod testing;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineError(pub String);

impl EngineError {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }

    pub fn message(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for EngineError {}

impl From<String> for EngineError {
    fn from(value: String) -> Self {
        Self(value)
    }
}

pub fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        String::new()
    }
}

pub fn is_device_lost(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    const NEEDLES: [&str; 12] = [
        "parent device is lost",
        "device is lost",
        "gpu device is lost",
        "gpu device was lost",
        "device lost",
        "device_lost",
        "device removed",
        "device_removed",
        "device hung",
        "device_hung",
        "dxgi_error_device_removed",
        "dxgi_error_device_hung",
    ];
    NEEDLES.iter().any(|needle| lower.contains(needle))
}

pub fn is_out_of_device_memory(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    const NEEDLES: [&str; 9] = [
        "out of memory",
        "out_of_memory",
        "outofmemory",
        "cuda_error_out_of_memory",
        "vk_error_out_of_device_memory",
        "dxgi_error_outofmemory",
        "not enough memory",
        "insufficient memory",
        "failed to allocate",
    ];
    NEEDLES.iter().any(|needle| lower.contains(needle))
}

#[derive(Debug, Clone, Copy)]
pub struct TranscribeRequest<'a> {
    pub wav: &'a Path,
    pub language: &'a str,
    pub max_new_tokens: usize,

    pub context: Option<&'a str>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Transcript {
    pub text: String,

    pub raw_output: String,

    pub stop_reason: StopReason,

    pub words: Option<Vec<AlignedToken>>,

    pub detected_language: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StopReason {
    #[default]
    Eos,
    MaxTokens,
}

pub fn degenerate_transcript(t: &Transcript) -> bool {
    if t.stop_reason == StopReason::MaxTokens {
        return true;
    }
    let raw = t.raw_output.chars().count();
    let clean = t.text.chars().count();
    raw.saturating_sub(clean) >= 128 && raw >= clean.saturating_mul(4)
}

#[derive(Debug, Clone, Copy)]
pub struct AlignRequest<'a> {
    pub wav: &'a Path,
    pub text: &'a str,
    pub language: &'a str,
}

pub type AlignProgress<'a> = &'a mut (dyn FnMut(usize, usize) + Send);

#[derive(Debug, Clone, PartialEq)]
pub struct AlignedToken {
    pub text: String,
    pub start_sec: f64,
    pub end_sec: f64,
}

pub struct BatchHooks<'a> {
    pub width: usize,
    pub on_item: &'a mut (dyn FnMut(usize, &Result<Transcript, EngineError>) + 'a),
    pub should_stop: &'a (dyn Fn() -> bool + 'a),
}

pub fn cancelled() -> EngineError {
    EngineError::new("cancelled")
}

pub trait AsrEngine {
    fn transcribe(&self, req: TranscribeRequest<'_>) -> Result<Transcript, EngineError>;

    fn transcribe_batch_with(
        &self,
        items: &[TranscribeRequest<'_>],
        hooks: BatchHooks<'_>,
    ) -> Vec<Result<Transcript, EngineError>> {
        let mut out = Vec::with_capacity(items.len());
        for (i, req) in items.iter().copied().enumerate() {
            let result = if (hooks.should_stop)() {
                Err(cancelled())
            } else {
                self.transcribe(req)
            };
            (hooks.on_item)(i, &result);
            out.push(result);
        }
        out
    }
}

pub trait RoughAsr {
    fn transcribe_chunks(
        &mut self,
        wav: &Path,
        chunks: &[(f32, f32)],
    ) -> Result<Vec<String>, EngineError>;
}

pub trait Aligner {
    fn align(
        &self,
        req: AlignRequest<'_>,
        on_progress: Option<AlignProgress<'_>>,
    ) -> Result<Vec<AlignedToken>, EngineError>;
}

pub trait EngineProvider {
    fn load_asr(&self) -> Result<Box<dyn AsrEngine>, EngineError>;

    /// 打轴用的对齐器。用哪个由计划给出——时间轴来源是策略层的决定，
    /// 引擎层只负责把那个模型加载起来。
    fn load_aligner(&self, id: crate::model::ModelId) -> Result<Box<dyn Aligner>, EngineError>;

    /// 文稿对齐用的对齐器：固定 CTC。
    ///
    /// 与「打轴用哪个对齐器」无关：这条路径喂的是整篇音频，只有 CTC 能吃下。
    /// 分成两个方法，调用方就不必再靠改全局设置来表达这件事。
    fn load_transcript_aligner(&self) -> Result<Box<dyn Aligner>, EngineError>;

    fn load_rough_asr(&self) -> Result<Box<dyn RoughAsr>, EngineError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn transcript(text: &str, raw: &str, stop_reason: StopReason) -> Transcript {
        Transcript {
            text: text.into(),
            raw_output: raw.into(),
            stop_reason,
            words: None,
            detected_language: None,
        }
    }

    #[test]
    fn a_normal_transcript_is_not_degenerate() {
        let t = transcript("你好世界。", "你好世界。", StopReason::Eos);
        assert!(!degenerate_transcript(&t));
    }

    #[test]
    fn hitting_the_token_ceiling_is_degenerate_on_its_own() {
        let t = transcript(
            "像是正常的一句话",
            "像是正常的一句话",
            StopReason::MaxTokens,
        );
        assert!(degenerate_transcript(&t));
    }

    #[test]
    fn a_collapsed_loop_is_degenerate_even_with_eos() {
        let t = transcript("真正的文本", &"lower ".repeat(2000), StopReason::Eos);
        assert!(degenerate_transcript(&t));
    }

    #[test]
    fn small_collapses_stay_below_the_threshold() {
        let t = transcript("", &"a".repeat(120), StopReason::Eos);
        assert!(!degenerate_transcript(&t));
    }

    #[test]
    fn a_big_but_short_ratio_is_not_degenerate() {
        let raw = "b".repeat(200) + &"a".repeat(200);
        let t = transcript(&"b".repeat(200), &raw, StopReason::Eos);
        assert!(!degenerate_transcript(&t));
    }

    #[test]
    fn the_threshold_itself_is_degenerate() {
        let t = transcript(&"字".repeat(128), &"字".repeat(512), StopReason::Eos);
        assert!(degenerate_transcript(&t));
    }

    #[test]
    fn device_loss_messages_are_recognized() {
        for message in [
            "Error in Device::poll: Validation Error\n\nCaused by:\n  Parent device is lost\n",
            "wgpu error: Validation Error\n\nCaused by:\n    Parent device is lost",
            "DXGI_ERROR_DEVICE_REMOVED",
            "dxgi_error_device_hung",
            "VK_ERROR_DEVICE_LOST",
            "The GPU device was lost",
            "queue submit failed: device removed",
            "the device hung and the driver was reset",
        ] {
            assert!(is_device_lost(message), "not recognized: {message}");
        }
    }

    #[test]
    fn vram_exhaustion_messages_are_recognized() {
        for message in [
            "CUDA_ERROR_OUT_OF_MEMORY",
            "vk_error_out_of_device_memory",
            "DXGI_ERROR_OUTOFMEMORY",
            "cuDNN error: out of memory while allocating 2 GiB",
            "Failed to allocate memory for tensor",
            "not enough memory to load the model",
        ] {
            assert!(
                is_out_of_device_memory(message),
                "not recognized: {message}"
            );
        }
    }

    #[test]
    fn device_loss_and_vram_exhaustion_stay_distinct() {
        assert!(!is_out_of_device_memory("Parent device is lost"));
        assert!(!is_device_lost("CUDA_ERROR_OUT_OF_MEMORY"));
        assert!(
            !is_out_of_device_memory("broom closet"),
            "子串 oom 不是词边界的 oom"
        );
        assert!(!is_out_of_device_memory("audio path is not valid UTF-8"));
    }

    #[test]
    fn ordinary_failures_are_not_device_loss() {
        for message in [
            "加载语音识别模型失败: no such file or directory",
            "转写第 3 段失败: audio path is not valid UTF-8",
            "EmptyTranscribe: all chunks were empty",
            "seq 2048 + max_new 2048 exceeds decoder max_seq",
        ] {
            assert!(!is_device_lost(message), "false positive: {message}");
        }
    }

    #[test]
    fn unknown_panic_payload_is_not_device_loss() {
        let payload: Box<dyn std::any::Any + Send> = Box::new(42u32);
        assert_eq!(panic_message(&*payload), "");
        assert!(!is_device_lost(&panic_message(&*payload)));

        let text: Box<dyn std::any::Any + Send> = Box::new("Parent device is lost".to_string());
        assert_eq!(panic_message(&*text), "Parent device is lost");

        let borrowed: Box<dyn std::any::Any + Send> = Box::new("dxgi_error_device_removed");
        assert_eq!(panic_message(&*borrowed), "dxgi_error_device_removed");
    }
}

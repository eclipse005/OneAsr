//! In-memory engine doubles.
//!
//! Pipeline behaviour — stage order, engine lifetime (the "one model resident
//! at a time" rule), export formats, script conversion, warnings — can be
//! exercised end to end with these, without weights, a GPU or ffmpeg. See
//! `tests/pipeline_behaviour.rs`.

use std::sync::{Arc, Mutex};

use crate::engine::{
    AlignProgress, AlignRequest, AlignedToken, Aligner, AsrEngine, EngineError, EngineProvider,
    StopReason, TranscribeRequest, Transcript,
};

/// Shared, ordered record of engine lifecycle events (`asr.load`, `asr.drop`, …).
#[derive(Clone, Default)]
pub struct EngineLog(Arc<Mutex<Vec<String>>>);

impl EngineLog {
    pub fn push(&self, event: impl Into<String>) {
        self.0.lock().unwrap().push(event.into());
    }

    pub fn entries(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }

    /// Index of the first entry equal to `event`, if any.
    pub fn position(&self, event: &str) -> Option<usize> {
        self.entries().iter().position(|e| e == event)
    }
}

/// 假 ASR 的退化剧本（测试自愈重试用）。
///
/// - `WithContext`：带 context 的调用返回退化结果（撞顶 + 复读被折叠），
///   去掉 context 的重试恢复正常——模拟「热词提示引发的跑飞」；
/// - `Always`：两种调用都退化——管线必须保留原结果，不许把内容弄丢。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FakeDegeneration {
    WithContext,
    Always,
}

/// `FakeDegeneration` 开启时，假 ASR 返回的短文本；测试用它断言**最终结果里的
/// 是哪一个**：带 context 的第一跑用 `FAKE_DEGENERATE_TEXT`，不带 context 的重试
/// 用 `FAKE_DEGENERATE_RETRY_TEXT`（两者必须不同——否则「保留原结果」和「盲目
/// 换成重试结果」在断言上无从区分）。
pub const FAKE_DEGENERATE_TEXT: &str = "假退化带提示";
pub const FAKE_DEGENERATE_RETRY_TEXT: &str = "假退化无提示";

/// Engine provider returning recording fakes.
pub struct FakeProvider {
    log: EngineLog,
    transcript: String,
    /// 粗转（热词第一趟）的假文本；默认空串。
    rough_text: String,
    tokens: Vec<AlignedToken>,
    align_progress_total: usize,
    align_inputs: Arc<Mutex<Vec<String>>>,
    /// 每次 `transcribe` 收到的热词 `context`（`None` = 没给提示）。
    asr_contexts: Arc<Mutex<Vec<Option<String>>>>,
    /// 假 ASR 的退化剧本；`None` = 永远正常。
    asr_degeneration: Option<FakeDegeneration>,
}

impl FakeProvider {
    /// Fake ASR always returns `transcript`; fake aligner always returns `tokens`.
    pub fn new(transcript: impl Into<String>, tokens: Vec<AlignedToken>) -> Self {
        Self {
            log: EngineLog::default(),
            transcript: transcript.into(),
            rough_text: String::new(),
            tokens,
            align_progress_total: 0,
            align_inputs: Arc::new(Mutex::new(Vec::new())),
            asr_contexts: Arc::new(Mutex::new(Vec::new())),
            asr_degeneration: None,
        }
    }

    /// 让假 ASR 按 [`FakeDegeneration`] 的剧本回答（自愈重试测试用）。
    pub fn with_degenerate_asr(mut self, mode: FakeDegeneration) -> Self {
        self.asr_degeneration = Some(mode);
        self
    }

    /// Make the fake aligner report `1..=total` against the sink it is handed,
    /// the way the CTC crate reports its encoded windows. `0` = report nothing.
    pub fn with_align_progress(mut self, total: usize) -> Self {
        self.align_progress_total = total;
        self
    }

    pub fn log(&self) -> &EngineLog {
        &self.log
    }

    /// Texts handed to the aligner, in call order — lets a test prove that
    /// alignment saw the *raw* transcript even when the subtitle is converted.
    pub fn align_inputs(&self) -> Vec<String> {
        self.align_inputs.lock().unwrap().clone()
    }

    /// 每次 ASR 调用收到的热词 `context`，按调用顺序——让测试能证明召回结果真的
    /// 进到了正式 ASR，而不是只跑了一趟粗转。
    pub fn asr_contexts(&self) -> Vec<Option<String>> {
        self.asr_contexts.lock().unwrap().clone()
    }

    /// 让假粗转引擎对**每个**分块都返回这段文本。
    ///
    /// 有了它，管线测试才能在没有 SenseVoice 权重的情况下走到「逐块召回 → 注入
    /// context」那一段。
    pub fn with_rough_text(mut self, text: impl Into<String>) -> Self {
        self.rough_text = text.into();
        self
    }
}

impl EngineProvider for FakeProvider {
    fn load_asr(&self) -> Result<Box<dyn AsrEngine>, EngineError> {
        self.log.push("asr.load");
        Ok(Box::new(FakeAsr {
            log: self.log.clone(),
            text: self.transcript.clone(),
            contexts: self.asr_contexts.clone(),
            degeneration: self.asr_degeneration,
        }))
    }

    fn load_aligner(&self) -> Result<Box<dyn Aligner>, EngineError> {
        self.log.push("aligner.load");
        Ok(Box::new(FakeAligner {
            log: self.log.clone(),
            tokens: self.tokens.clone(),
            inputs: self.align_inputs.clone(),
            progress_total: self.align_progress_total,
        }))
    }

    fn load_rough_asr(&self) -> Result<Box<dyn crate::engine::RoughAsr>, EngineError> {
        self.log.push("rough.load");
        Ok(Box::new(FakeRough {
            log: self.log.clone(),
            text: self.rough_text.clone(),
        }))
    }
}

struct FakeRough {
    log: EngineLog,
    text: String,
}

impl crate::engine::RoughAsr for FakeRough {
    fn transcribe_chunks(
        &mut self,
        _wav: &std::path::Path,
        chunks: &[(f32, f32)],
    ) -> Result<Vec<String>, EngineError> {
        self.log.push("rough.transcribe");
        Ok(vec![self.text.clone(); chunks.len()])
    }
}

struct FakeAsr {
    log: EngineLog,
    text: String,
    contexts: Arc<Mutex<Vec<Option<String>>>>,
    degeneration: Option<FakeDegeneration>,
}

/// 退化剧本里的「原始输出」：一段复读，折叠器会把它折成短文本。
const FAKE_DEGENERATE_RAW: &str = "lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower ";

impl AsrEngine for FakeAsr {
    fn transcribe(&self, req: TranscribeRequest<'_>) -> Result<Transcript, EngineError> {
        self.log.push("asr.transcribe");
        self.contexts
            .lock()
            .unwrap()
            .push(req.context.map(str::to_owned));
        let has_context = req.context.is_some_and(|c| !c.is_empty());
        let degenerate = match self.degeneration {
            None => false,
            Some(FakeDegeneration::WithContext) => has_context,
            Some(FakeDegeneration::Always) => true,
        };
        if degenerate {
            let text = if has_context {
                FAKE_DEGENERATE_TEXT
            } else {
                FAKE_DEGENERATE_RETRY_TEXT
            };
            return Ok(Transcript {
                text: text.into(),
                raw_output: FAKE_DEGENERATE_RAW.into(),
                stop_reason: StopReason::MaxTokens,
            });
        }
        Ok(Transcript {
            text: self.text.clone(),
            raw_output: self.text.clone(),
            stop_reason: StopReason::Eos,
        })
    }
}

impl Drop for FakeAsr {
    fn drop(&mut self) {
        self.log.push("asr.drop");
    }
}

struct FakeAligner {
    log: EngineLog,
    tokens: Vec<AlignedToken>,
    inputs: Arc<Mutex<Vec<String>>>,
    /// `0` = 一个刻度都不发（引擎没有分母）；否则发 `1..=progress_total`。
    progress_total: usize,
}

impl Aligner for FakeAligner {
    /// 假引擎默认**不发**进度：它没有窗口可数。`stage_align_transcript` 那条路
    /// 要在没有进度的情况下也跑通（界面退回「打轴」文字），所以默认值是 0，
    /// 要测进度接线就 `FakeProvider::with_align_progress`。
    fn align(
        &self,
        req: AlignRequest<'_>,
        on_progress: Option<AlignProgress<'_>>,
    ) -> Result<Vec<AlignedToken>, EngineError> {
        self.log.push("aligner.align");
        self.inputs.lock().unwrap().push(req.text.to_string());
        if let Some(sink) = on_progress {
            for done in 1..=self.progress_total {
                sink(done, self.progress_total);
            }
        }
        Ok(self.tokens.clone())
    }
}

impl Drop for FakeAligner {
    fn drop(&mut self) {
        self.log.push("aligner.drop");
    }
}

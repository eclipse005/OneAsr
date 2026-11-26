use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use crate::engine::{
    AlignProgress, AlignRequest, AlignedToken, Aligner, AsrEngine, EngineError, EngineProvider,
    StopReason, TranscribeRequest, Transcript,
};

#[derive(Clone, Default)]
pub struct EngineLog(Arc<Mutex<Vec<String>>>);

impl EngineLog {
    pub fn push(&self, event: impl Into<String>) {
        self.0.lock().unwrap().push(event.into());
    }

    pub fn entries(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }

    pub fn position(&self, event: &str) -> Option<usize> {
        self.entries().iter().position(|e| e == event)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FakeDegeneration {
    WithContext,
    Always,
}

pub const FAKE_DEGENERATE_TEXT: &str = "假退化带提示";
pub const FAKE_DEGENERATE_RETRY_TEXT: &str = "假退化无提示";

pub struct FakeProvider {
    log: EngineLog,
    transcript: String,

    rough_text: String,
    tokens: Vec<AlignedToken>,
    align_progress_total: usize,
    align_inputs: Arc<Mutex<Vec<String>>>,
    align_languages: Arc<Mutex<Vec<String>>>,

    asr_contexts: Arc<Mutex<Vec<Option<String>>>>,

    asr_degeneration: Option<FakeDegeneration>,
    asr_fail_chunk: Option<usize>,
    asr_cancel_after: Option<(crate::asr::CancelToken, usize)>,

    /// 自带时间轴的 ASR（Fluid Speech Pro）每次解码交回的词级时间轴：
    /// 相对本段音频起点的秒数，跟真实引擎的 `Transcript::words` 同形状。
    native_words: Option<Vec<AlignedToken>>,

    /// 假 ASR 自报的检测语种（Qwen3-ASR 的 auto 路径），归一后的 key。
    detected_language: Option<String>,
}

impl FakeProvider {
    pub fn new(transcript: impl Into<String>, tokens: Vec<AlignedToken>) -> Self {
        Self {
            log: EngineLog::default(),
            transcript: transcript.into(),
            rough_text: String::new(),
            tokens,
            align_progress_total: 0,
            align_inputs: Arc::new(Mutex::new(Vec::new())),
            align_languages: Arc::new(Mutex::new(Vec::new())),
            asr_contexts: Arc::new(Mutex::new(Vec::new())),
            asr_degeneration: None,
            asr_fail_chunk: None,
            asr_cancel_after: None,
            native_words: None,
            detected_language: None,
        }
    }

    /// 让假 ASR 像自带时间轴的模型那样交回词级时间轴。
    pub fn with_native_words(mut self, words: Vec<AlignedToken>) -> Self {
        self.native_words = Some(words);
        self
    }

    /// 让假 ASR 像 Qwen3-ASR 那样自报检测到的语种（`auto` 模式下管线会把它
    /// 交给下游对齐模型）。
    pub fn with_detected_language(mut self, lang: impl Into<String>) -> Self {
        self.detected_language = Some(lang.into());
        self
    }

    pub fn with_degenerate_asr(mut self, mode: FakeDegeneration) -> Self {
        self.asr_degeneration = Some(mode);
        self
    }

    /// 让批里第 `index` 段（组内下标）解码失败，其它段照常。
    pub fn with_failing_chunk(mut self, index: usize) -> Self {
        self.asr_fail_chunk = Some(index);
        self
    }

    /// 解到第 `after` 段时把 `token` 取消，模拟上游按停止。
    pub fn with_cancel_after(mut self, token: crate::asr::CancelToken, after: usize) -> Self {
        self.asr_cancel_after = Some((token, after));
        self
    }

    pub fn with_align_progress(mut self, total: usize) -> Self {
        self.align_progress_total = total;
        self
    }

    pub fn log(&self) -> &EngineLog {
        &self.log
    }

    pub fn align_inputs(&self) -> Vec<String> {
        self.align_inputs.lock().unwrap().clone()
    }

    /// 每次 `align` 收到的语种提示，按调用顺序。
    pub fn align_languages(&self) -> Vec<String> {
        self.align_languages.lock().unwrap().clone()
    }

    pub fn asr_contexts(&self) -> Vec<Option<String>> {
        self.asr_contexts.lock().unwrap().clone()
    }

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
            fail_chunk: self.asr_fail_chunk,
            cancel_after: self.asr_cancel_after.clone(),
            native_words: self.native_words.clone(),
            detected_language: self.detected_language.clone(),
            seen: AtomicUsize::new(0),
        }))
    }

    fn load_aligner(&self) -> Result<Box<dyn Aligner>, EngineError> {
        self.log.push("aligner.load");
        Ok(Box::new(FakeAligner {
            log: self.log.clone(),
            tokens: self.tokens.clone(),
            inputs: self.align_inputs.clone(),
            languages: self.align_languages.clone(),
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
    fail_chunk: Option<usize>,
    cancel_after: Option<(crate::asr::CancelToken, usize)>,
    native_words: Option<Vec<AlignedToken>>,
    detected_language: Option<String>,
    seen: AtomicUsize,
}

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
                words: None,
                detected_language: self.detected_language.clone(),
            });
        }
        Ok(Transcript {
            text: self.text.clone(),
            raw_output: self.text.clone(),
            stop_reason: StopReason::Eos,
            words: self.native_words.clone(),
            detected_language: self.detected_language.clone(),
        })
    }

    fn transcribe_batch(
        &self,
        items: &[TranscribeRequest<'_>],
        width: usize,
    ) -> Vec<Result<Transcript, EngineError>> {
        let mut ignore = |_: usize, _: &Result<Transcript, EngineError>| {};
        let never = || false;
        self.transcribe_batch_with(
            items,
            crate::engine::BatchHooks {
                width,
                on_item: &mut ignore,
                should_stop: &never,
            },
        )
    }

    fn transcribe_batch_with(
        &self,
        items: &[TranscribeRequest<'_>],
        hooks: crate::engine::BatchHooks<'_>,
    ) -> Vec<Result<Transcript, EngineError>> {
        let crate::engine::BatchHooks {
            width,
            on_item,
            should_stop,
        } = hooks;
        // 真正并起来解才算一次批：宽度 1 就是逐段，和没开批解码一样。
        if items.len() > 1 && width > 1 {
            self.log.push(format!("asr.batch {}", items.len()));
        }
        let mut out = Vec::with_capacity(items.len());
        for (i, req) in items.iter().copied().enumerate() {
            let ordinal = self.seen.fetch_add(1, Ordering::Relaxed);
            if let Some((token, after)) = &self.cancel_after
                && ordinal >= *after
            {
                token.cancel();
            }
            let result = if should_stop() {
                Err(crate::engine::cancelled())
            } else if self.fail_chunk == Some(ordinal) {
                Err(EngineError::new("fake asr failure"))
            } else {
                self.transcribe(req)
            };
            on_item(i, &result);
            out.push(result);
        }
        out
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
    languages: Arc<Mutex<Vec<String>>>,

    progress_total: usize,
}

impl Aligner for FakeAligner {
    fn align(
        &self,
        req: AlignRequest<'_>,
        on_progress: Option<AlignProgress<'_>>,
    ) -> Result<Vec<AlignedToken>, EngineError> {
        self.log.push("aligner.align");
        self.inputs.lock().unwrap().push(req.text.to_string());
        self.languages
            .lock()
            .unwrap()
            .push(req.language.to_string());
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

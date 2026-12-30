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
    aligner_ids: Arc<Mutex<Vec<String>>>,

    asr_contexts: Arc<Mutex<Vec<Option<String>>>>,
    asr_wav_durations: Arc<Mutex<Vec<f64>>>,
    align_wav_durations: Arc<Mutex<Vec<f64>>>,

    asr_degeneration: Option<FakeDegeneration>,
    asr_fail_chunk: Option<usize>,
    asr_fail_all_message: Option<String>,
    asr_fail_transcribe_at: Option<(usize, String)>,
    asr_cancel_after: Option<(crate::asr::CancelToken, usize)>,
    align_fail_at: Option<(usize, String)>,
    align_tokens_at: Option<(usize, Vec<AlignedToken>)>,

    native_words: Option<Vec<AlignedToken>>,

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
            aligner_ids: Arc::new(Mutex::new(Vec::new())),
            asr_contexts: Arc::new(Mutex::new(Vec::new())),
            asr_wav_durations: Arc::new(Mutex::new(Vec::new())),
            align_wav_durations: Arc::new(Mutex::new(Vec::new())),
            asr_degeneration: None,
            asr_fail_chunk: None,
            asr_fail_all_message: None,
            asr_fail_transcribe_at: None,
            asr_cancel_after: None,
            align_fail_at: None,
            align_tokens_at: None,
            native_words: None,
            detected_language: None,
        }
    }

    pub fn with_native_words(mut self, words: Vec<AlignedToken>) -> Self {
        self.native_words = Some(words);
        self
    }

    pub fn with_detected_language(mut self, lang: impl Into<String>) -> Self {
        self.detected_language = Some(lang.into());
        self
    }

    pub fn with_degenerate_asr(mut self, mode: FakeDegeneration) -> Self {
        self.asr_degeneration = Some(mode);
        self
    }

    pub fn with_failing_chunk(mut self, index: usize) -> Self {
        self.asr_fail_chunk = Some(index);
        self
    }

    pub fn with_fail_all_chunks(mut self, message: impl Into<String>) -> Self {
        self.asr_fail_all_message = Some(message.into());
        self
    }

    pub fn with_fail_transcribe_at(
        mut self,
        call_index: usize,
        message: impl Into<String>,
    ) -> Self {
        self.asr_fail_transcribe_at = Some((call_index, message.into()));
        self
    }

    pub fn with_fail_align_at(mut self, call_index: usize, message: impl Into<String>) -> Self {
        self.align_fail_at = Some((call_index, message.into()));
        self
    }

    pub fn with_align_tokens_at(mut self, call_index: usize, tokens: Vec<AlignedToken>) -> Self {
        self.align_tokens_at = Some((call_index, tokens));
        self
    }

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

    pub fn align_languages(&self) -> Vec<String> {
        self.align_languages.lock().unwrap().clone()
    }

    /// 每次加载对齐器时记下模型 id：用来断言「文稿对齐钉死 CTC」。
    pub fn aligner_ids(&self) -> Vec<String> {
        self.aligner_ids.lock().unwrap().clone()
    }

    pub fn asr_contexts(&self) -> Vec<Option<String>> {
        self.asr_contexts.lock().unwrap().clone()
    }

    /// 每次转写实际拿到的 wav 时长（秒）：用来断言管线喂的是切片还是整文件。
    pub fn asr_wav_durations(&self) -> Vec<f64> {
        self.asr_wav_durations.lock().unwrap().clone()
    }

    /// 每次对齐实际拿到的 wav 时长（秒）。
    pub fn align_wav_durations(&self) -> Vec<f64> {
        self.align_wav_durations.lock().unwrap().clone()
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
            wav_durations: self.asr_wav_durations.clone(),
            degeneration: self.asr_degeneration,
            fail_chunk: self.asr_fail_chunk,
            fail_all_message: self.asr_fail_all_message.clone(),
            fail_transcribe_at: self.asr_fail_transcribe_at.clone(),
            cancel_after: self.asr_cancel_after.clone(),
            native_words: self.native_words.clone(),
            detected_language: self.detected_language.clone(),
            seen: AtomicUsize::new(0),
            transcribe_calls: AtomicUsize::new(0),
        }))
    }

    fn load_aligner(&self, id: crate::model::ModelId) -> Result<Box<dyn Aligner>, EngineError> {
        self.log.push("aligner.load");
        self.aligner_ids
            .lock()
            .unwrap()
            .push(id.as_str().to_owned());
        Ok(Box::new(FakeAligner {
            log: self.log.clone(),
            tokens: self.tokens.clone(),
            inputs: self.align_inputs.clone(),
            languages: self.align_languages.clone(),
            wav_durations: self.align_wav_durations.clone(),
            progress_total: self.align_progress_total,
            fail_at: self.align_fail_at.clone(),
            tokens_at: self.align_tokens_at.clone(),
            calls: AtomicUsize::new(0),
        }))
    }

    fn load_transcript_aligner(&self) -> Result<Box<dyn Aligner>, EngineError> {
        self.load_aligner(crate::plan::TRANSCRIPT_ALIGNER)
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

fn wav_duration_sec(path: &std::path::Path) -> f64 {
    hound::WavReader::open(path).map_or(-1.0, |r| {
        f64::from(r.duration()) / f64::from(r.spec().sample_rate.max(1))
    })
}

struct FakeAsr {
    log: EngineLog,
    text: String,
    contexts: Arc<Mutex<Vec<Option<String>>>>,
    wav_durations: Arc<Mutex<Vec<f64>>>,
    degeneration: Option<FakeDegeneration>,
    fail_chunk: Option<usize>,
    fail_all_message: Option<String>,
    fail_transcribe_at: Option<(usize, String)>,
    cancel_after: Option<(crate::asr::CancelToken, usize)>,
    native_words: Option<Vec<AlignedToken>>,
    detected_language: Option<String>,
    seen: AtomicUsize,
    transcribe_calls: AtomicUsize,
}

const FAKE_DEGENERATE_RAW: &str = "lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower lower ";

impl AsrEngine for FakeAsr {
    fn transcribe(&self, req: TranscribeRequest<'_>) -> Result<Transcript, EngineError> {
        let call = self.transcribe_calls.fetch_add(1, Ordering::Relaxed);
        self.log.push("asr.transcribe");
        self.wav_durations
            .lock()
            .unwrap()
            .push(wav_duration_sec(req.wav));
        self.contexts
            .lock()
            .unwrap()
            .push(req.context.map(str::to_owned));
        if let Some((target, msg)) = &self.fail_transcribe_at
            && call == *target
        {
            return Err(EngineError::new(msg.clone()));
        }
        if let Some(msg) = &self.fail_all_message {
            return Err(EngineError::new(msg.clone()));
        }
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
    wav_durations: Arc<Mutex<Vec<f64>>>,

    progress_total: usize,
    fail_at: Option<(usize, String)>,
    tokens_at: Option<(usize, Vec<AlignedToken>)>,
    calls: AtomicUsize,
}

impl Aligner for FakeAligner {
    fn align(
        &self,
        req: AlignRequest<'_>,
        on_progress: Option<AlignProgress<'_>>,
    ) -> Result<Vec<AlignedToken>, EngineError> {
        let call = self.calls.fetch_add(1, Ordering::Relaxed);
        self.log.push("aligner.align");
        self.wav_durations
            .lock()
            .unwrap()
            .push(wav_duration_sec(req.wav));
        self.inputs.lock().unwrap().push(req.text.to_string());
        self.languages
            .lock()
            .unwrap()
            .push(req.language.to_string());
        if let Some((target, msg)) = &self.fail_at
            && call == *target
        {
            return Err(EngineError::new(msg.clone()));
        }
        if let Some(sink) = on_progress {
            for done in 1..=self.progress_total {
                sink(done, self.progress_total);
            }
        }
        if let Some((target, tokens)) = &self.tokens_at
            && call == *target
        {
            return Ok(tokens.clone());
        }
        Ok(self.tokens.clone())
    }
}

impl Drop for FakeAligner {
    fn drop(&mut self) {
        self.log.push("aligner.drop");
    }
}

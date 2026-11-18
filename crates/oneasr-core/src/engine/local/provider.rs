//! The concrete [`EngineProvider`] the pipeline is handed.

use super::aligner::QwenAlignerAdapter;
use super::backend::{ComputeBackend, gpu_load_failure_msg, resolve_compute_backend};
use super::ctc_aligner::CtcAlignerAdapter;
use super::qwen_asr::QwenAsrAdapter;
use super::sensevoice::SenseVoiceRoughAdapter;
use crate::model::ModelId;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

#[cfg(debug_assertions)]
use crate::diagnostics::pipeline_trace;
use crate::diagnostics::trace_log;
use crate::engine::{
    AlignProgress, AlignRequest, AlignedToken, Aligner, AsrEngine, EngineError, EngineProvider,
    RoughAsr, TranscribeRequest, Transcript,
};
use crate::settings::Settings;

/// Real engines backed by local weights, with the product's backend policy.
///
/// The resolved backend is remembered after the ASR load: when a GPU load
/// falls back to CPU, the aligner must follow (one policy per run).
pub struct LocalEngineProvider {
    asr_model_dir: PathBuf,
    aligner_model_dir: PathBuf,
    /// Which aligner engine the settings selected (`CTC` | `Qwen`).
    aligner: ModelId,
    /// 热词粗转（SenseVoice）的目录。只有选了热词组的运行才会读它。
    rough_model_dir: PathBuf,
    resolved: Cell<ComputeBackend>,
}

impl LocalEngineProvider {
    /// Resolve the compute backend for this run (cheap; no weights are read).
    pub fn from_settings(settings: &Settings) -> Result<Self, EngineError> {
        let resolved = resolve_compute_backend(&settings.backend)?;
        let gpu = match super::backend::probe_gpu_device() {
            Ok(p) => p.description.as_str(),
            Err(_) => "none",
        };
        let summary = format!(
            "setting={} resolved={} gpu={gpu}",
            settings.backend,
            resolved.label(),
        );
        trace_log(format!("backend {summary}"));
        #[cfg(debug_assertions)]
        if !pipeline_trace() {
            eprintln!("[backend] {summary}");
        }
        Ok(Self {
            asr_model_dir: settings.asr_model_dir.clone(),
            aligner_model_dir: settings.aligner_model_dir.clone(),
            aligner: settings.selected_aligner_id(),
            rough_model_dir: settings.resolved_sensevoice_model_dir(),
            resolved: Cell::new(resolved),
        })
    }

    /// Backend currently in use (after any fallback).
    pub fn resolved_backend(&self) -> &'static str {
        self.resolved.get().label()
    }
}

impl LocalEngineProvider {
    /// A pinned `ONEASR_DEVICE` that does not parse is a user error. Check it
    /// before any CPU retry, so a typo cannot land on another GPU or on CPU.
    fn reject_bad_device_pin(&self, check: Result<(), EngineError>) -> Result<(), EngineError> {
        if self.resolved.get() == ComputeBackend::Cpu || !super::device::device_pinned() {
            return Ok(());
        }
        check
    }

    fn open_aligner(&self, backend: ComputeBackend) -> Result<Box<dyn Aligner>, EngineError> {
        match self.aligner {
            ModelId::OmniAsrCtc300M => CtcAlignerAdapter::load(&self.aligner_model_dir, backend)
                .map(|engine| {
                    let summary = format!(
                        "aligner backend={} device={}",
                        engine.backend_name(),
                        engine.device_desc()
                    );
                    trace_log(summary.clone());
                    #[cfg(debug_assertions)]
                    if !pipeline_trace() {
                        eprintln!("[{summary}]");
                    }
                    Box::new(engine) as Box<dyn Aligner>
                }),
            _ => QwenAlignerAdapter::load(&self.aligner_model_dir, backend).map(|engine| {
                let summary = format!(
                    "aligner backend={} device={}",
                    engine.backend_name(),
                    engine.device_desc()
                );
                trace_log(summary.clone());
                #[cfg(debug_assertions)]
                if !pipeline_trace() {
                    eprintln!("[{summary}]");
                }
                Box::new(engine) as Box<dyn Aligner>
            }),
        }
    }
}

impl EngineProvider for LocalEngineProvider {
    fn load_asr(&self) -> Result<Box<dyn AsrEngine>, EngineError> {
        let dir = &self.asr_model_dir;
        let first = self.resolved.get();
        self.reject_bad_device_pin(super::device::asr_selector_from_env().map(|_| ()))?;
        match QwenAsrAdapter::load(dir, first) {
            Ok(engine) => {
                trace_log(format!("asr device={}", engine.device_description()));
                Ok(Box::new(engine))
            }
            // Pinned auto: that card failed. Retry CPU, not a different GPU.
            Err(e) if first == ComputeBackend::Auto && super::device::device_pinned() => {
                trace_log(format!("pinned gpu load failed, falling back to cpu: {e}"));
                self.resolved.set(ComputeBackend::Cpu);
                QwenAsrAdapter::load(dir, ComputeBackend::Cpu)
                    .map(|engine| Box::new(engine) as Box<dyn AsrEngine>)
            }
            Err(e) if first == ComputeBackend::Gpu => {
                Err(EngineError::new(gpu_load_failure_msg(&e)))
            }
            Err(e) => Err(e),
        }
    }

    fn load_aligner(&self) -> Result<Box<dyn Aligner>, EngineError> {
        let backend = self.resolved.get();
        let pin_ok = match self.aligner {
            ModelId::OmniAsrCtc300M => super::device::ctc_selector_from_env().map(|_| ()),
            _ => super::device::aligner_selector_from_env().map(|_| ()),
        };
        self.reject_bad_device_pin(pin_ok)?;
        match self.open_aligner(backend) {
            Ok(engine) => Ok(engine),
            Err(e) if backend == ComputeBackend::Auto && super::device::device_pinned() => {
                trace_log(format!(
                    "pinned aligner gpu failed, falling back to cpu: {e}"
                ));
                self.resolved.set(ComputeBackend::Cpu);
                self.open_aligner(ComputeBackend::Cpu)
            }
            Err(e) if backend == ComputeBackend::Gpu => {
                Err(EngineError::new(gpu_load_failure_msg(&e)))
            }
            Err(e) => Err(e),
        }
    }

    fn load_rough_asr(&self) -> Result<Box<dyn RoughAsr>, EngineError> {
        // 粗转跑在正式 ASR 之前，所以这里看到的是本次运行「已定下」的后端：
        // 若本机已定成 CPU（钉卡失败回落），这趟也走 CPU，与「一次运行一套后端
        // 策略」一致。粗转不做 GPU/CPU 之间的二次回落——加载失败就报错。
        let engine = SenseVoiceRoughAdapter::load(&self.rough_model_dir, self.resolved.get())?;
        trace_log(format!("rough device={}", engine.device_description()));
        Ok(Box::new(engine))
    }
}

/// 常驻模式：模型第一次被用到时加载，之后一直留在显存里。
///
/// 与 [`LocalEngineProvider`] 的唯一差别是**缓存**。管线拿到的仍是
/// `Box<dyn AsrEngine>`，但里面只是 `Rc` 的克隆——丢掉的只是句柄，权重还在。
/// 这也是为什么不需要改上游：`AsrEngine::transcribe` / `Aligner::align` 都是
/// `&self`，共享引用就够。
/// 驻留状态变化时的回调：`(asr 已加载, aligner 已加载)`。
type ResidentHook = Rc<dyn Fn(bool, bool)>;

pub struct ResidentProvider {
    inner: LocalEngineProvider,
    asr: RefCell<Option<Rc<dyn AsrEngine>>>,
    aligner: RefCell<Option<Rc<dyn Aligner>>>,
    /// 驻留状态一变就回调一次（`(asr, aligner)`）。
    ///
    /// 界面要在**加载完成的那一刻**就看到「驻留」，而不是等这条任务跑完；
    /// 由 provider 自己通知，比在外面轮询或补事件可靠。
    on_change: RefCell<Option<ResidentHook>>,
}

impl ResidentProvider {
    pub fn new(settings: &Settings) -> Result<Self, EngineError> {
        Ok(Self {
            inner: LocalEngineProvider::from_settings(settings)?,
            asr: RefCell::new(None),
            aligner: RefCell::new(None),
            on_change: RefCell::new(None),
        })
    }

    /// 驻留状态变化的回调（`serve` 用它发 `resident` 事件）。
    pub fn set_on_change(&self, callback: ResidentHook) {
        self.on_change.borrow_mut().replace(callback);
    }

    /// 释放全部常驻模型（幂等）。
    pub fn release(&self) {
        let had = self.resident();
        self.asr.borrow_mut().take();
        self.aligner.borrow_mut().take();
        if had != (false, false) {
            self.notify();
        }
    }

    fn notify(&self) {
        let (asr, aligner) = self.resident();
        if let Some(callback) = self.on_change.borrow().as_ref() {
            callback(asr, aligner);
        }
    }

    /// `(asr 已驻留, aligner 已驻留)`。
    pub fn resident(&self) -> (bool, bool) {
        (self.asr.borrow().is_some(), self.aligner.borrow().is_some())
    }
}

impl EngineProvider for ResidentProvider {
    fn load_asr(&self) -> Result<Box<dyn AsrEngine>, EngineError> {
        if let Some(engine) = self.asr.borrow().as_ref() {
            return Ok(Box::new(SharedAsr(engine.clone())));
        }
        let engine: Rc<dyn AsrEngine> = Rc::from(self.inner.load_asr()?);
        self.asr.borrow_mut().replace(engine.clone());
        self.notify();
        Ok(Box::new(SharedAsr(engine)))
    }

    fn load_aligner(&self) -> Result<Box<dyn Aligner>, EngineError> {
        if let Some(engine) = self.aligner.borrow().as_ref() {
            return Ok(Box::new(SharedAligner(engine.clone())));
        }
        let engine: Rc<dyn Aligner> = Rc::from(self.inner.load_aligner()?);
        self.aligner.borrow_mut().replace(engine.clone());
        self.notify();
        Ok(Box::new(SharedAligner(engine)))
    }

    /// 热词粗转不常驻：它一次吃整批分块、用完即弃（`drop(rough)` 就在管线里），
    /// 留着只是白占 894 MB。
    fn load_rough_asr(&self) -> Result<Box<dyn crate::engine::RoughAsr>, EngineError> {
        self.inner.load_rough_asr()
    }
}

/// 已加载模型的一个句柄：drop 它只减引用计数。
struct SharedAsr(Rc<dyn AsrEngine>);

impl AsrEngine for SharedAsr {
    fn transcribe(&self, req: TranscribeRequest<'_>) -> Result<Transcript, EngineError> {
        self.0.transcribe(req)
    }
}

struct SharedAligner(Rc<dyn Aligner>);

impl Aligner for SharedAligner {
    fn align(
        &self,
        req: AlignRequest<'_>,
        on_progress: Option<AlignProgress<'_>>,
    ) -> Result<Vec<AlignedToken>, EngineError> {
        self.0.align(req, on_progress)
    }
}

/// 驻留指纹：这几项一变，已加载的模型就不再对应当前设置。
///
/// 只收"决定加载什么"的字段；语言、输出格式这些不影响模型本身的不进来。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResidentFingerprint {
    asr_dir: PathBuf,
    aligner_dir: PathBuf,
    aligner: String,
    backend: String,
}

impl ResidentFingerprint {
    pub fn of(settings: &Settings) -> Self {
        Self {
            asr_dir: settings.asr_model_dir.clone(),
            aligner_dir: settings.aligner_model_dir.clone(),
            aligner: settings.selected_aligner_id().as_str().to_owned(),
            backend: settings.backend.clone(),
        }
    }
}

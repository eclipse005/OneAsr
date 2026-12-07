use super::aligner::QwenAlignerAdapter;
use super::backend::{ComputeBackend, gpu_load_failure_msg, resolve_compute_backend};
use super::ctc_aligner::CtcAlignerAdapter;
use super::fluid_asr::FluidAsrAdapter;
use super::qwen_asr::QwenAsrAdapter;
use super::sensevoice::{SenseVoiceAsrAdapter, SenseVoiceRoughAdapter};
use crate::model::{AdapterKind, ModelId};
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

pub struct LocalEngineProvider {
    asr_model_dir: PathBuf,
    aligner_model_dir: PathBuf,

    asr: ModelId,

    fluid_clean_mode: bool,

    aligner: ModelId,

    rough_model_dir: PathBuf,
    resolved: Cell<ComputeBackend>,
}

impl LocalEngineProvider {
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
            asr: settings.selected_asr_id(),
            fluid_clean_mode: settings.fluid_clean_mode && settings.asr_supports_clean_mode(),
            aligner: settings.selected_aligner_id(),
            rough_model_dir: settings.resolved_sensevoice_model_dir(),
            resolved: Cell::new(resolved),
        })
    }

    pub fn resolved_backend(&self) -> &'static str {
        self.resolved.get().label()
    }
}

impl LocalEngineProvider {
    fn reject_bad_device_pin(&self, check: Result<(), EngineError>) -> Result<(), EngineError> {
        if self.resolved.get() == ComputeBackend::Cpu || !super::device::device_pinned() {
            return Ok(());
        }
        check
    }

    fn open_aligner(&self, backend: ComputeBackend) -> Result<Box<dyn Aligner>, EngineError> {
        match self.aligner.adapter() {
            AdapterKind::QwenAligner => QwenAlignerAdapter::load(&self.aligner_model_dir, backend)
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
            AdapterKind::CtcAligner => CtcAlignerAdapter::load(&self.aligner_model_dir, backend)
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
            AdapterKind::QwenAsr
            | AdapterKind::FluidSpeech
            | AdapterKind::SenseVoiceAsr
            | AdapterKind::SenseVoiceRough => Err(EngineError::new(
                crate::i18n::not_an_aligner_model(self.aligner.as_str()),
            )),
        }
    }

    fn asr_pin_check(&self) -> Result<(), EngineError> {
        match self.asr.adapter() {
            AdapterKind::QwenAsr => super::device::asr_selector_from_env().map(|_| ()),
            AdapterKind::FluidSpeech => super::device::fluid_selector_from_env().map(|_| ()),
            AdapterKind::SenseVoiceAsr => Ok(()),
            AdapterKind::QwenAligner | AdapterKind::CtcAligner | AdapterKind::SenseVoiceRough => {
                Ok(())
            }
        }
    }
}

impl EngineProvider for LocalEngineProvider {
    fn load_asr(&self) -> Result<Box<dyn AsrEngine>, EngineError> {
        let dir = &self.asr_model_dir;
        let first = self.resolved.get();
        let open = |backend: ComputeBackend| -> Result<Box<dyn AsrEngine>, EngineError> {
            match self.asr.adapter() {
                AdapterKind::QwenAsr => QwenAsrAdapter::load(dir, backend).map(|engine| {
                    trace_log(format!("asr device={}", engine.device_description()));
                    Box::new(engine) as Box<dyn AsrEngine>
                }),
                AdapterKind::FluidSpeech => {
                    FluidAsrAdapter::load(dir, backend, self.fluid_clean_mode).map(|engine| {
                        trace_log(format!("asr device={}", engine.device_description()));
                        Box::new(engine) as Box<dyn AsrEngine>
                    })
                }
                AdapterKind::SenseVoiceAsr => {
                    SenseVoiceAsrAdapter::load(dir, backend).map(|engine| {
                        trace_log(format!("asr device={}", engine.device_description()));
                        Box::new(engine) as Box<dyn AsrEngine>
                    })
                }
                AdapterKind::QwenAligner
                | AdapterKind::CtcAligner
                | AdapterKind::SenseVoiceRough => Err(EngineError::new(
                    crate::i18n::not_an_asr_model(self.asr.as_str()),
                )),
            }
        };
        self.reject_bad_device_pin(self.asr_pin_check())?;
        match open(first) {
            Ok(engine) => Ok(engine),

            Err(e) if first == ComputeBackend::Auto && super::device::device_pinned() => {
                trace_log(format!("pinned gpu load failed, falling back to cpu: {e}"));
                self.resolved.set(ComputeBackend::Cpu);
                open(ComputeBackend::Cpu)
            }
            Err(e) if first == ComputeBackend::Gpu => {
                Err(EngineError::new(gpu_load_failure_msg(&e)))
            }
            Err(e) => Err(e),
        }
    }

    fn load_aligner(&self) -> Result<Box<dyn Aligner>, EngineError> {
        let backend = self.resolved.get();
        let pin_ok = match self.aligner.adapter() {
            AdapterKind::QwenAligner => super::device::aligner_selector_from_env().map(|_| ()),
            AdapterKind::CtcAligner => super::device::ctc_selector_from_env().map(|_| ()),
            AdapterKind::QwenAsr
            | AdapterKind::FluidSpeech
            | AdapterKind::SenseVoiceAsr
            | AdapterKind::SenseVoiceRough => Ok(()),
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
        let engine = SenseVoiceRoughAdapter::load(&self.rough_model_dir, self.resolved.get())?;
        trace_log(format!("rough device={}", engine.device_description()));
        Ok(Box::new(engine))
    }
}

type ResidentHook = Rc<dyn Fn(bool, bool)>;

pub struct ResidentProvider {
    inner: LocalEngineProvider,
    asr: RefCell<Option<Rc<dyn AsrEngine>>>,
    aligner: RefCell<Option<Rc<dyn Aligner>>>,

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

    pub fn set_on_change(&self, callback: ResidentHook) {
        self.on_change.borrow_mut().replace(callback);
    }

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

    fn load_rough_asr(&self) -> Result<Box<dyn crate::engine::RoughAsr>, EngineError> {
        self.inner.load_rough_asr()
    }
}

struct SharedAsr(Rc<dyn AsrEngine>);

impl AsrEngine for SharedAsr {
    fn transcribe(&self, req: TranscribeRequest<'_>) -> Result<Transcript, EngineError> {
        self.0.transcribe(req)
    }

    fn transcribe_batch_with(
        &self,
        items: &[TranscribeRequest<'_>],
        hooks: crate::engine::BatchHooks<'_>,
    ) -> Vec<Result<Transcript, EngineError>> {
        self.0.transcribe_batch_with(items, hooks)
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResidentFingerprint {
    asr_dir: PathBuf,
    aligner_dir: PathBuf,
    rough_dir: PathBuf,

    asr_model: String,

    fluid_clean_mode: bool,

    aligner: String,
    backend: String,
}

impl ResidentFingerprint {
    pub fn of(settings: &Settings) -> Self {
        Self {
            asr_dir: settings.asr_model_dir.clone(),
            aligner_dir: settings.aligner_model_dir.clone(),
            rough_dir: settings.resolved_sensevoice_model_dir(),
            asr_model: settings.selected_asr_id().as_str().to_owned(),
            fluid_clean_mode: settings.fluid_clean_mode && settings.asr_supports_clean_mode(),
            aligner: settings.selected_aligner_id().as_str().to_owned(),
            backend: settings.backend.clone(),
        }
    }
}

use std::path::Path;
use std::sync::Mutex;

use super::backend::ComputeBackend;
use ctc_forced_aligner_wgpu::{
    AlignOutput, Aligner as CtcAligner, Backend as CtcBackend, Progress,
};

use crate::engine::{AlignProgress, AlignRequest, AlignedToken, Aligner, EngineError};

pub(super) struct CtcAlignerAdapter {
    inner: CtcAligner,
}

impl CtcAlignerAdapter {
    pub(super) fn load(model_dir: &Path, backend: ComputeBackend) -> Result<Self, EngineError> {
        let policy = match backend {
            ComputeBackend::Cpu => CtcBackend::Cpu,
            ComputeBackend::Gpu => CtcBackend::Gpu(super::device::ctc_selector_from_env()?),
            ComputeBackend::Auto if super::device::device_pinned() => {
                CtcBackend::Gpu(super::device::ctc_selector_from_env()?)
            }
            ComputeBackend::Auto => CtcBackend::Auto,
        };
        CtcAligner::load_with(model_dir, policy)
            .map(|inner| Self { inner })
            .map_err(|e| EngineError::new(format!("{e:#}")))
    }

    pub(super) fn backend_name(&self) -> &'static str {
        self.inner.backend_name()
    }

    pub(super) fn device_desc(&self) -> String {
        self.inner.device_desc()
    }
}

impl Aligner for CtcAlignerAdapter {
    fn align(
        &self,
        req: AlignRequest<'_>,
        on_progress: Option<AlignProgress<'_>>,
    ) -> Result<Vec<AlignedToken>, EngineError> {
        let language = req.language;
        let text = req.text;
        let out = match on_progress {
            None => self.align_inner(req, None)?,
            Some(sink) => {
                let guarded: Mutex<&mut (dyn FnMut(usize, usize) + Send)> = Mutex::new(sink);
                self.align_inner(
                    req,
                    Some(&|tick: Progress| {
                        let mut guard = guarded.lock().unwrap_or_else(|e| e.into_inner());
                        guard(tick.done, tick.total);
                    }),
                )?
            }
        };
        let units: Vec<AlignedToken> = out
            .words
            .into_iter()
            .map(|w| AlignedToken {
                text: w.text,
                start_sec: w.start,
                end_sec: w.end,
            })
            .collect();

        Ok(super::ja_units::apply(language, text, units))
    }
}

impl CtcAlignerAdapter {
    fn align_inner(
        &self,
        req: AlignRequest<'_>,
        on_progress: Option<&(dyn Fn(Progress) + Send + Sync)>,
    ) -> Result<AlignOutput, EngineError> {
        const WINDOW_SEC: f64 = 30.0;
        const CONTEXT_SEC: f64 = 2.0;
        self.inner
            .align(
                req.wav,
                req.text,
                Some(WINDOW_SEC),
                CONTEXT_SEC,
                on_progress,
            )
            .map_err(|e| EngineError::new(format!("{e:#}")))
    }
}

use crate::engine::EngineError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ComputeBackend {
    Cpu,
    Auto,
    Gpu,
}

impl ComputeBackend {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Cpu => "cpu",
            Self::Auto => "auto",
            Self::Gpu => "gpu",
        }
    }
}

pub(crate) struct GpuProbe {
    pub(crate) description: String,

    pub(crate) report: String,

    pub(crate) vulkan_adapters: usize,
}

fn format_gpu_report(descriptions: &[String], chosen: Option<&str>) -> String {
    let mut report = String::from("adapters (auto order):");
    if descriptions.is_empty() {
        report.push_str("\n  <none>");
    } else {
        for line in descriptions {
            report.push_str("\n  ");
            report.push_str(line);
        }
    }
    match chosen {
        Some(spec) => {
            report.push_str("\nchosen: ");
            report.push_str(spec);
        }
        None => report.push_str("\nchosen: <none>"),
    }
    report
}

pub fn gpu_report() -> String {
    match probe_gpu_device() {
        Ok(probe) => probe.report.clone(),
        Err(error) => format!("unavailable ({error})"),
    }
}

pub fn vulkan_adapter_count() -> usize {
    probe_gpu_device().map_or(0, |probe| probe.vulkan_adapters)
}

pub(super) fn probe_gpu_device() -> Result<&'static GpuProbe, String> {
    static PROBE: std::sync::OnceLock<GpuProbe> = std::sync::OnceLock::new();
    if let Some(probe) = PROBE.get() {
        return Ok(probe);
    }
    let targets = qwen3_asr_wgpu::AsrInference::device_targets();

    let gpu = targets.iter().find(|t| t.is_default).or_else(|| {
        targets
            .iter()
            .find(|t| format!("{:?}", t.info.device_type) != "Cpu")
    });
    match gpu {
        Some(t) => {
            let descriptions: Vec<String> = targets
                .iter()
                .map(|target| {
                    let mut line = target.describe();

                    let driver_info = target
                        .info
                        .driver_info
                        .replace(['\n', '\r'], " ")
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ");
                    if !driver_info.is_empty() && !line.contains(&driver_info) {
                        line.push_str(" | ");
                        line.push_str(&driver_info);
                    }
                    line
                })
                .collect();
            Ok(PROBE.get_or_init(|| GpuProbe {
                description: t.describe(),
                report: format_gpu_report(&descriptions, Some(t.spec.as_str())),
                vulkan_adapters: targets
                    .iter()
                    .filter(|t| t.spec.starts_with("vulkan:"))
                    .count(),
            }))
        }
        None => Err(crate::i18n::no_gpu_detected()),
    }
}

pub(super) fn resolve_compute_backend(backend: &str) -> Result<ComputeBackend, EngineError> {
    match backend.trim().to_ascii_lowercase().as_str() {
        "cpu" => Ok(ComputeBackend::Cpu),
        "gpu" => match probe_gpu_device() {
            Ok(_) => Ok(ComputeBackend::Gpu),
            Err(e) => Err(EngineError::new(crate::i18n::gpu_forced_but_unavailable(
                &e,
            ))),
        },
        _ => Ok(ComputeBackend::Auto),
    }
}

#[cfg(test)]
pub(super) fn is_forced_gpu(backend: &str) -> bool {
    backend.trim().eq_ignore_ascii_case("gpu")
}

pub(super) fn gpu_load_failure_msg(e: &impl std::fmt::Display) -> String {
    let probe_hint = match probe_gpu_device() {
        Ok(p) => crate::i18n::gpu_probe_hint(&p.description),
        Err(_) => String::new(),
    };
    crate::i18n::asr_gpu_load_failed(&format!("{e:#}"), &probe_hint)
}

#[cfg(test)]
mod tests {
    use super::format_gpu_report;

    #[test]
    fn gpu_report_lists_adapters_and_choice() {
        let report = format_gpu_report(
            &[
                "* vulkan:0  NVIDIA GeForce RTX 3060 (Vulkan, DiscreteGpu, driver 580.88)".into(),
                "  dx12:1  Intel UHD Graphics 770 (Dx12, IntegratedGpu, driver 31.0.101.5333)"
                    .into(),
            ],
            Some("vulkan:0"),
        );
        assert!(report.starts_with("adapters (auto order):"), "{report}");
        assert!(report.contains("vulkan:0"), "{report}");
        assert!(report.contains("NVIDIA GeForce RTX 3060"), "{report}");
        assert!(report.contains("Intel UHD Graphics 770"), "{report}");
        assert!(report.contains("chosen: vulkan:0"), "{report}");
    }

    #[test]
    fn gpu_report_records_absence() {
        let report = format_gpu_report(&[], None);
        assert!(report.contains("<none>"), "{report}");
        assert!(report.contains("chosen: <none>"), "{report}");
    }
}

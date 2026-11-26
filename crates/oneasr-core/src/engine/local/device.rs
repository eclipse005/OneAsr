use crate::diagnostics::trace_log;
use crate::engine::EngineError;

fn normalize_device_spec(raw: Option<&str>) -> Option<String> {
    let s = raw?.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("auto") {
        return None;
    }
    Some(s.to_string())
}

fn oneasr_device_spec() -> Option<String> {
    normalize_device_spec(std::env::var("ONEASR_DEVICE").ok().as_deref())
}

pub(super) fn device_pinned() -> bool {
    oneasr_device_spec().is_some()
}

pub(super) fn asr_selector_from_env() -> Result<qwen3_asr_wgpu::DeviceSelector, EngineError> {
    let Some(spec) = oneasr_device_spec() else {
        return Ok(qwen3_asr_wgpu::DeviceSelector::Auto);
    };
    let selector = qwen3_asr_wgpu::DeviceSelector::parse(&spec)
        .map_err(|e| EngineError::new(crate::i18n::device_spec_invalid(&spec, &e.to_string())))?;
    trace_log(format!("ONEASR_DEVICE={spec} → Qwen3-ASR wgpu selector"));
    Ok(selector)
}

pub(super) fn aligner_selector_from_env()
-> Result<qwen3_aligner_wgpu::gpu::DeviceSelector, EngineError> {
    let Some(spec) = oneasr_device_spec() else {
        return Ok(qwen3_aligner_wgpu::gpu::DeviceSelector::Auto);
    };
    let selector = qwen3_aligner_wgpu::gpu::DeviceSelector::parse(&spec)
        .map_err(|e| EngineError::new(crate::i18n::device_spec_invalid(&spec, &e.to_string())))?;
    trace_log(format!(
        "ONEASR_DEVICE={spec} → ForcedAligner wgpu selector"
    ));
    Ok(selector)
}

pub(super) fn ctc_selector_from_env() -> Result<ctc_forced_aligner_wgpu::DeviceSelector, EngineError>
{
    let Some(spec) = oneasr_device_spec() else {
        return Ok(ctc_forced_aligner_wgpu::DeviceSelector::Auto);
    };
    let selector = ctc_forced_aligner_wgpu::DeviceSelector::parse(&spec)
        .map_err(|e| EngineError::new(crate::i18n::device_spec_invalid(&spec, &e.to_string())))?;
    trace_log(format!("ONEASR_DEVICE={spec} → CTC aligner wgpu selector"));
    Ok(selector)
}

pub(super) fn fluid_selector_from_env() -> Result<fluid_speech_pro::api::DeviceSelector, EngineError>
{
    let Some(spec) = oneasr_device_spec() else {
        return Ok(fluid_speech_pro::api::DeviceSelector::Auto);
    };
    let selector = fluid_speech_pro::api::DeviceSelector::parse(&spec)
        .map_err(|e| EngineError::new(crate::i18n::device_spec_invalid(&spec, &e.to_string())))?;
    trace_log(format!(
        "ONEASR_DEVICE={spec} → Fluid Speech Pro wgpu selector"
    ));
    Ok(selector)
}

pub(super) fn sensevoice_device_from_env() -> String {
    match oneasr_device_spec() {
        Some(spec) => {
            trace_log(format!("ONEASR_DEVICE={spec} → SenseVoice wgpu selector"));
            spec
        }
        None => "auto".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::normalize_device_spec;

    #[test]
    fn empty_blank_and_auto_mean_engine_default() {
        assert_eq!(normalize_device_spec(None), None);
        assert_eq!(normalize_device_spec(Some("")), None);
        assert_eq!(normalize_device_spec(Some("   ")), None);
        assert_eq!(normalize_device_spec(Some("auto")), None);
        assert_eq!(normalize_device_spec(Some("Auto")), None);
        assert_eq!(normalize_device_spec(Some(" AUTO ")), None);
    }

    #[test]
    fn spec_passes_through_trimmed() {
        assert_eq!(
            normalize_device_spec(Some("nvidia")).as_deref(),
            Some("nvidia")
        );
        assert_eq!(
            normalize_device_spec(Some(" vulkan:1 ")).as_deref(),
            Some("vulkan:1")
        );
        assert_eq!(normalize_device_spec(Some("#1")).as_deref(), Some("#1"));
    }

    #[test]
    fn gpu_and_cpu_words_stay_pins_so_parse_can_reject_them() {
        assert_eq!(normalize_device_spec(Some("gpu")).as_deref(), Some("gpu"));
        assert_eq!(normalize_device_spec(Some("cpu")).as_deref(), Some("cpu"));
    }
}

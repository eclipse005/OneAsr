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

/// Cohere 要走哪条后端。
///
/// 上游的 `DeviceSelector` 没有「CPU」这一档（只有 Auto / Backend / Index /
/// Name），而 OneAsr 的设备词汇里有 `cpu`（见 docs/segment-length-accuracy.md：
/// auto | cpu | vulkan:1 | #1 | 适配器名子串）。这一档得由我们自己翻译成
/// 「走 CPU 引擎」，否则上游会把它当适配器名去找，叫不出任何一张卡。
pub(super) enum CohereDevice {
    Cpu,
    Gpu(cohere_transcribe_wgpu::DeviceSelector),
}

pub(super) fn cohere_device_from_env() -> Result<CohereDevice, EngineError> {
    cohere_device_for_spec(oneasr_device_spec().as_deref())
}

/// 纯函数：把 OneAsr 的设备词汇翻译成 Cohere 的后端选择。
///
/// `gpu` 不是适配器名（兄弟引擎把它当非法 spec 直接报错），这里也一样：
/// 报错要出现在装载之前，不然上层会把它当成「GPU 起不来」悄悄换成 CPU。
pub(super) fn cohere_device_for_spec(spec: Option<&str>) -> Result<CohereDevice, EngineError> {
    let Some(spec) = spec else {
        return Ok(CohereDevice::Gpu(
            cohere_transcribe_wgpu::DeviceSelector::Auto,
        ));
    };
    if spec.eq_ignore_ascii_case("cpu") {
        trace_log("ONEASR_DEVICE=cpu → Cohere Transcribe CPU engine");
        return Ok(CohereDevice::Cpu);
    }
    if spec.eq_ignore_ascii_case("gpu") {
        return Err(EngineError::new(crate::i18n::device_spec_invalid(
            spec,
            crate::i18n::device_spec_gpu_is_not_an_adapter(),
        )));
    }
    let selector = cohere_transcribe_wgpu::DeviceSelector::parse(spec)
        .map_err(|e| EngineError::new(crate::i18n::device_spec_invalid(spec, &e.to_string())))?;
    trace_log(format!(
        "ONEASR_DEVICE={spec} → Cohere Transcribe wgpu selector"
    ));
    Ok(CohereDevice::Gpu(selector))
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
    use super::{CohereDevice, cohere_device_for_spec, normalize_device_spec};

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

    #[test]
    fn cohere_takes_cpu_and_gpu_words_in_its_own_way() {
        // cpu：上游的选择器没有这一档，自己翻译成「走 CPU 引擎」。
        assert!(matches!(
            cohere_device_for_spec(Some("cpu")),
            Ok(CohereDevice::Cpu)
        ));
        // gpu：不是适配器名，装载前就报错，别拖到装载失败再被悄悄换成 CPU。
        assert!(cohere_device_for_spec(Some("gpu")).is_err());
        // 没钉设备 / 钉了适配器名：交给上游解析。
        assert!(matches!(
            cohere_device_for_spec(None),
            Ok(CohereDevice::Gpu(_))
        ));
        assert!(matches!(
            cohere_device_for_spec(Some("nvidia")),
            Ok(CohereDevice::Gpu(_))
        ));
    }
}

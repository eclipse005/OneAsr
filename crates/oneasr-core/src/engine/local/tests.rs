//! Adapter and backend-policy tests.

use super::backend::{ComputeBackend, is_forced_gpu, resolve_compute_backend};
use super::provider::LocalEngineProvider;
use crate::settings::Settings;

#[test]
fn forced_gpu_is_recognized() {
    assert!(is_forced_gpu("gpu"));
    assert!(is_forced_gpu(" GPU "));
    assert!(!is_forced_gpu("auto"));
    assert!(!is_forced_gpu("cpu"));
}

#[test]
fn auto_is_not_collapsed_before_the_engine_opens() {
    assert_eq!(
        resolve_compute_backend("auto").unwrap(),
        ComputeBackend::Auto
    );
    assert_eq!(
        resolve_compute_backend(" AUTO ").unwrap(),
        ComputeBackend::Auto
    );
    assert_eq!(resolve_compute_backend("").unwrap(), ComputeBackend::Auto);
    assert_eq!(resolve_compute_backend("cpu").unwrap(), ComputeBackend::Cpu);
    assert_eq!(ComputeBackend::Auto.label(), "auto");
    assert_eq!(ComputeBackend::Gpu.label(), "gpu");
}

#[test]
fn provider_resolves_cpu_when_asked() {
    let settings = Settings {
        backend: "cpu".into(),
        ..Settings::default()
    };
    let provider = LocalEngineProvider::from_settings(&settings).unwrap();
    assert_eq!(provider.resolved_backend(), "cpu");
}

/// GPU smoke: exercise the real adapter probe used by backend resolution.
/// Skips gracefully on machines without a wgpu device/driver.
#[test]
fn probe_gpu_device_smoke() {
    match super::backend::probe_gpu_device() {
        Ok(p) => eprintln!("probe: {}", p.description),
        Err(e) => eprintln!("no usable GPU: {e}"),
    }
}

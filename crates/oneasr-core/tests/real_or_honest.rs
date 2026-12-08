use oneasr_core::{ModelId, Settings, check_hotword_model_dir, check_model_dir};

#[test]
fn default_settings_have_distinct_asr_and_aligner_dirs() {
    let s = Settings::default();
    assert_ne!(s.asr_model_dir, s.aligner_model_dir);
    assert!(!s.asr_model_dir.as_os_str().is_empty());
    assert!(!s.aligner_model_dir.as_os_str().is_empty());
}

#[test]
fn check_dirs_honest_on_missing() {
    let missing = std::env::temp_dir().join("__oneasr_no_such_model__");
    assert!(check_model_dir(ModelId::Qwen3Asr06B, &missing).is_err());
    assert!(check_model_dir(ModelId::QwenAlignUltra, &missing).is_err());
    assert!(check_hotword_model_dir(&missing).is_err());
}

use crate::i18n::{self, ROLE_ALIGNER, ROLE_ASR, ROLE_HOTWORD};
use crate::model::{ModelId, ModelKind};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use super::AsrError;

static MODEL_DIR_READY: OnceLock<Mutex<HashSet<(ModelId, PathBuf)>>> = OnceLock::new();

fn model_dir_ready_cache() -> &'static Mutex<HashSet<(ModelId, PathBuf)>> {
    MODEL_DIR_READY.get_or_init(|| Mutex::new(HashSet::new()))
}

fn cached_ready_hit(id: ModelId, canonical: &Path) -> bool {
    if !canonical.is_dir() {
        invalidate_model_check(canonical);
        return false;
    }
    match model_dir_ready_cache().lock() {
        Ok(guard) => guard.contains(&(id, canonical.to_path_buf())),
        Err(_) => false,
    }
}

fn cached_ready_store(id: ModelId, canonical: PathBuf) {
    if let Ok(mut guard) = model_dir_ready_cache().lock() {
        guard.insert((id, canonical));
    }
}

pub fn invalidate_model_check(model_dir: &Path) {
    let canonical = std::fs::canonicalize(model_dir).ok();
    if let Ok(mut guard) = model_dir_ready_cache().lock() {
        guard.retain(|(_, dir)| {
            if !dir.is_dir() {
                return false;
            }
            if let Some(canon) = canonical.as_ref()
                && dir == canon
            {
                return false;
            }
            dir != model_dir
        });
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelDirStatus {
    Ready,
    Incomplete,
    Absent,
}

pub fn model_dir_status(id: ModelId, dir: &Path) -> ModelDirStatus {
    match check_model_dir(id, dir) {
        Ok(()) => ModelDirStatus::Ready,
        Err(_) if dir.is_dir() => ModelDirStatus::Incomplete,
        Err(_) => ModelDirStatus::Absent,
    }
}

/// 目录校验的唯一入口：按注册表核对这个 `id` 的目录。
///
/// 校验的是**你问的那个模型**，不是目录名反推出来的模型——以前按目录名反查，
/// 把 0.6B 的目录挂到 1.7B 上会静默通过。
///
/// 只查「注册表登记的文件在不在、是不是空文件」，不比字节数：权重允许用户从
/// 任何地方下载，下载器自己会验大小与哈希，运行期不去当警察。
pub fn check_model_dir(id: ModelId, dir: &Path) -> Result<(), AsrError> {
    let role = match id.kind() {
        ModelKind::Asr => ROLE_ASR,
        ModelKind::Align => ROLE_ALIGNER,
        ModelKind::Hotword => ROLE_HOTWORD,
    };
    check_model_dir_as(id, role, dir)
}

/// 热词粗转写用的 SenseVoice：文件与 ASR 用的是同一份，报错要说「热词模型」。
pub fn check_hotword_model_dir(dir: &Path) -> Result<(), AsrError> {
    check_model_dir_as(ModelId::SenseVoiceSmall, ROLE_HOTWORD, dir)
}

fn check_model_dir_as(id: ModelId, role: i18n::Str, dir: &Path) -> Result<(), AsrError> {
    if let Ok(canonical) = std::fs::canonicalize(dir) {
        if cached_ready_hit(id, &canonical) {
            return Ok(());
        }
        check_against_catalog(role, dir, id)?;
        cached_ready_store(id, canonical);
        return Ok(());
    }
    check_against_catalog(role, dir, id)
}

/// 小于这个字节数的文件算「没下载完」，不算就位。
const MIN_FILE_BYTES: u64 = 1024;

fn check_against_catalog(role: i18n::Str, dir: &Path, id: ModelId) -> Result<(), AsrError> {
    if !dir.is_dir() {
        return Err(AsrError::Other(i18n::model_dir_missing(role, dir)));
    }
    let definition = crate::model::model_definition(id);
    let missing: Vec<String> = definition
        .download_files
        .iter()
        .filter_map(|file| {
            let path = dir.join(&file.file_name);
            match std::fs::metadata(&path) {
                Ok(meta) if meta.is_file() && meta.len() >= MIN_FILE_BYTES => None,
                Ok(meta) if meta.is_file() => {
                    Some(i18n::file_too_small(&file.file_name, meta.len()))
                }
                _ => Some(i18n::file_missing(&file.file_name)),
            }
        })
        .collect();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(AsrError::ModelIncomplete {
            role,
            missing: join_missing(&missing),
            dir: dir.display().to_string(),
        })
    }
}

fn join_missing(names: &[String]) -> String {
    const SHOW: usize = 12;
    if names.len() <= SHOW {
        names.join(", ")
    } else {
        i18n::missing_summary(&names[..SHOW].join(", "), names.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::testing::install_catalog_dir;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "oneasr_model_check_{}_{}_{tag}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0)
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("create temp dir");
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_truncated_weight_names_the_file() {
        let tmp = TempDir::new("truncated");
        let dir = install_catalog_dir(ModelId::FluidSpeechPro, &tmp.0);
        std::fs::write(dir.join("fluid-speech-pro.nemo"), vec![0u8; 16]).unwrap();
        invalidate_model_check(&dir);

        let err = check_model_dir(ModelId::FluidSpeechPro, &dir).expect_err("没下完的权重必须报错");
        match err {
            AsrError::ModelIncomplete { missing, .. } => {
                assert!(
                    missing.contains("fluid-speech-pro.nemo"),
                    "报错要点名缺的是哪个文件：{missing}"
                );
            }
            other => panic!("应当是 ModelIncomplete，实际 {other:?}"),
        }
    }

    #[test]
    fn a_missing_dir_reports_the_role_of_the_asked_model() {
        let tmp = TempDir::new("role");
        let dir = tmp.0.join("missing-sensevoice");
        let err = check_model_dir(ModelId::SenseVoiceSmall, &dir).expect_err("缺目录必须失败");
        let message = err.to_string();
        assert!(
            message.contains(ROLE_ASR.get(crate::i18n::ui_lang())),
            "当 ASR 用时报错要说识别模型: {message}"
        );
        assert!(
            !message.contains(ROLE_HOTWORD.get(crate::i18n::ui_lang())),
            "不该再说热词模型: {message}"
        );

        let err = check_hotword_model_dir(&dir).expect_err("缺目录必须失败");
        assert!(
            err.to_string()
                .contains(ROLE_HOTWORD.get(crate::i18n::ui_lang())),
            "当热词模型用时报错要说热词模型"
        );
    }

    #[test]
    fn invalidate_after_dir_deletion_prevents_false_ready_on_recreated_empty_dir() {
        let tmp = TempDir::new("cache_delete_recreate");
        let dir = install_catalog_dir(ModelId::Qwen3Asr06B, &tmp.0);
        check_model_dir(ModelId::Qwen3Asr06B, &dir).expect("首次校验应通过并写入缓存");

        std::fs::remove_dir_all(&dir).unwrap();
        invalidate_model_check(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        assert!(
            check_model_dir(ModelId::Qwen3Asr06B, &dir).is_err(),
            "删掉并重建空目录后绝不能返回 Ready"
        );
    }

    #[test]
    fn the_ready_cache_is_per_model_not_per_directory() {
        let tmp = TempDir::new("cache_per_model");
        let dir = install_catalog_dir(ModelId::Qwen3Asr06B, &tmp.0);
        assert!(check_model_dir(ModelId::Qwen3Asr06B, &dir).is_ok());
        assert!(
            check_model_dir(ModelId::FluidSpeechPro, &dir).is_err(),
            "同一个目录换一个模型问，不能命中上一个模型的缓存"
        );
    }
}

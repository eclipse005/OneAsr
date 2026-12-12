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
    // 一个模型可以同时是 ASR 和对齐器：报错里的角色名取它登记的第一个角色。
    let role = match id.roles().first() {
        Some(ModelKind::Align) => ROLE_ALIGNER,
        Some(ModelKind::Hotword) => ROLE_HOTWORD,
        _ => ROLE_ASR,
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
            // 缓存只记「这个目录曾经就绪」；目录还在不等于文件还在。
            // 权重文件被删/被换走时不许继续报 Ready——那和删目录后
            // 重建空目录是同一种假绿。
            if catalog_files_present(id, dir) {
                return Ok(());
            }
            invalidate_model_check(dir);
        }
        check_against_catalog(role, dir, id)?;
        cached_ready_store(id, canonical);
        return Ok(());
    }
    check_against_catalog(role, dir, id)
}

fn catalog_files_present(id: ModelId, dir: &Path) -> bool {
    let definition = crate::model::model_definition(id);
    definition
        .download_files
        .iter()
        .all(|file| dir.join(&file.file_name).is_file())
}

/// 只查「注册表登记的文件在不在」，不比大小也不看内容。
///
/// 权重允许用户从任何地方下载：下载器是写完 `.part`、验过大小与哈希才改名成正式
/// 文件名的，所以文件存在就等于下载完整；手工放错或放坏的权重，引擎加载时会自己
/// 报错。运行期只负责发现「文件根本没放进来」。
fn check_against_catalog(role: i18n::Str, dir: &Path, id: ModelId) -> Result<(), AsrError> {
    if !dir.is_dir() {
        return Err(AsrError::Other(i18n::model_dir_missing(role, dir)));
    }
    let definition = crate::model::model_definition(id);
    let missing: Vec<String> = definition
        .download_files
        .iter()
        .filter(|file| !dir.join(&file.file_name).is_file())
        .map(|file| i18n::file_missing(&file.file_name))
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
    fn presence_is_the_only_rule() {
        let tmp = TempDir::new("presence_only");
        let dir = install_catalog_dir(ModelId::FluidSpeechPro, &tmp.0);
        // 权重被截成 1 字节也照样通过：内容对不对是引擎加载时的事。
        std::fs::write(dir.join("fluid-speech-pro.nemo"), b"x").unwrap();
        invalidate_model_check(&dir);
        assert!(
            check_model_dir(ModelId::FluidSpeechPro, &dir).is_ok(),
            "校验只看文件在不在"
        );
    }

    #[test]
    fn a_missing_dir_reports_the_role_of_the_asked_model() {
        // 报错文案按全局界面语言生成，而别的语言用例会临时把它换掉。
        // 这里拿同一把锁把语言钉住：不然并行的语言用例在「生成文案」与
        // 「比对文案」之间换语言，断言就会拿另一种语言的词去比，偶发红。
        i18n::with_ui_lang(i18n::ui_lang(), || {
            let tmp = TempDir::new("role");
            let dir = tmp.0.join("missing-sensevoice");
            let err = check_model_dir(ModelId::SenseVoiceSmall, &dir).expect_err("缺目录必须失败");
            let message = err.to_string();
            assert!(
                message.contains(ROLE_ASR.get(i18n::ui_lang())),
                "当 ASR 用时报错要说识别模型: {message}"
            );
            assert!(
                !message.contains(ROLE_HOTWORD.get(i18n::ui_lang())),
                "不该再说热词模型: {message}"
            );

            let err = check_hotword_model_dir(&dir).expect_err("缺目录必须失败");
            assert!(
                err.to_string().contains(ROLE_HOTWORD.get(i18n::ui_lang())),
                "当热词模型用时报错要说热词模型"
            );
        });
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
    fn ready_cache_does_not_mask_a_deleted_weight_file() {
        let tmp = TempDir::new("cache_file_deleted");
        let dir = install_catalog_dir(ModelId::Qwen3Asr06B, &tmp.0);
        check_model_dir(ModelId::Qwen3Asr06B, &dir).expect("首次校验应通过并写入缓存");

        // 目录还在、只是被删掉一个权重文件：缓存命中时若只看目录存在，
        // 会继续报 Ready，直到引擎加载才爆出难懂的错。
        let definition = crate::model::model_definition(ModelId::Qwen3Asr06B);
        let victim = dir.join(&definition.download_files[0].file_name);
        std::fs::remove_file(&victim).expect("删掉一个权重文件");

        assert!(
            check_model_dir(ModelId::Qwen3Asr06B, &dir).is_err(),
            "缓存不许掩盖已删的权重文件"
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

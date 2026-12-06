use super::AsrError;
use crate::i18n::{self, ROLE_ALIGNER, ROLE_ASR, ROLE_HOTWORD};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use serde::Deserialize;

use crate::model::{ModelId, ModelKind};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum ModelRole {
    Asr,
    Aligner,

    Rough,
}

static MODEL_DIR_READY: OnceLock<Mutex<HashSet<(ModelRole, PathBuf)>>> = OnceLock::new();

fn model_dir_ready_cache() -> &'static Mutex<HashSet<(ModelRole, PathBuf)>> {
    MODEL_DIR_READY.get_or_init(|| Mutex::new(HashSet::new()))
}

fn cached_ready_hit(role: ModelRole, canonical: &Path) -> bool {
    if !canonical.is_dir() {
        invalidate_model_check(canonical);
        return false;
    }
    match model_dir_ready_cache().lock() {
        Ok(guard) => guard.contains(&(role, canonical.to_path_buf())),
        Err(_) => false,
    }
}

fn cached_ready_store(role: ModelRole, canonical: PathBuf) {
    if let Ok(mut guard) = model_dir_ready_cache().lock() {
        guard.insert((role, canonical));
    }
}

pub fn invalidate_model_check(model_dir: &Path) {
    // 目录已经被删除时 canonicalize 会失败：仍须按原路径与「不存在即失效」清掉缓存，
    // 防止删目录→重建空目录后继续命中旧的 Ready 缓存。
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

/// 模型目录的结构化状态。UI 靠它画状态列，不解析校验器返回的本地化文案。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelDirStatus {
    Ready,
    /// 目录在，但文件缺失或字节数不对。
    Incomplete,
    /// 目录不存在（或者根本没下载过）。
    Absent,
}

pub fn model_dir_status(id: ModelId, dir: &Path) -> ModelDirStatus {
    let checked = check_model_dir(id, dir);
    match checked {
        Ok(()) => ModelDirStatus::Ready,
        Err(_) if dir.is_dir() => ModelDirStatus::Incomplete,
        Err(_) => ModelDirStatus::Absent,
    }
}

/// 这个模型的目录检查器：先认按 `ModelId` 标出的特例，其余按 `kind` 分派。
///
/// 单看 `kind` 不够：SenseVoiceSmall 既当 ASR 也当热词粗转模型，它的四件套
/// （`model.pt` / `*.bpe.model` / `tokens.json` / `am.mvn`）跟 safetensors 那套不同，
/// 落到 `check_asr_model_dir` 的通用分支会把一个完好的自定义目录判成就绪失败。
pub fn check_model_dir(id: ModelId, dir: &Path) -> Result<(), AsrError> {
    match id {
        ModelId::SenseVoiceSmall => check_sensevoice_model_dir_with_role(dir, ROLE_ASR),
        _ => match id.kind() {
            ModelKind::Asr => check_asr_model_dir(dir),
            ModelKind::Align => check_aligner_model_dir(dir),
            ModelKind::Hotword => check_sensevoice_model_dir(dir),
        },
    }
}

pub fn check_asr_model_dir(model_dir: &Path) -> Result<(), AsrError> {
    run_cached_model_check(ModelRole::Asr, model_dir, || {
        match crate::model::ModelId::try_from_asr_dir(model_dir) {
            Some(id) => check_model_dir_against_catalog(ROLE_ASR, model_dir, id),
            // 自定义目录名（如 `D:\models\MyFluid`）：里面是 `.nemo` 单文件权重就
            // 按权重查，否则按 safetensors。判据是目录里有没有 `.nemo`，不是猜模型名。
            None if !nemo_files_in(model_dir).is_empty() => {
                check_nemo_model_dir(ROLE_ASR, model_dir)
            }
            None => check_model_dir_inner(ROLE_ASR, model_dir, &["config.json", "tokenizer.json"]),
        }
    })
}

/// 目录里那个 `.nemo` 权重文件的规范文件名。
const NEMO_DEFAULT_FILE: &str = "fluid-speech-pro.nemo";

/// 找出 `model_dir` 里要用的 `.nemo` 权重（Fluid Speech Pro 的单文件模型）。
///
/// 先认规范文件名；否则按扩展名扫（大小写不敏感），必须**恰好一个** ——
/// 两个以上就说明用户把不同模型的权重摆在了一层，猜哪个都会误导。
pub fn resolve_nemo_file(model_dir: &Path) -> Result<PathBuf, String> {
    let canonical = model_dir.join(NEMO_DEFAULT_FILE);
    if canonical.is_file() {
        return Ok(canonical);
    }
    let mut found = nemo_files_in(model_dir);
    match found.len() {
        1 => Ok(found.remove(0)),
        0 => Err(i18n::nemo_weight_missing(model_dir)),
        _ => Err(i18n::nemo_weight_ambiguous(model_dir, &found)),
    }
}

/// 目录里所有 `.nemo` 文件，排序后返回（错误文案要稳定，不能靠 readdir 顺序）。
fn nemo_files_in(model_dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    let Ok(entries) = std::fs::read_dir(model_dir) else {
        return found;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let is_nemo = path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("nemo"));
        if is_nemo && path.is_file() {
            found.push(path);
        }
    }
    found.sort();
    found
}

fn check_nemo_model_dir(role: i18n::Str, model_dir: &Path) -> Result<(), AsrError> {
    if !model_dir.is_dir() {
        return Err(AsrError::Other(i18n::model_dir_missing(role, model_dir)));
    }
    let path = resolve_nemo_file(model_dir).map_err(AsrError::Other)?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut missing = Vec::new();
    check_weight_file(model_dir, &name, &mut missing);
    if missing.is_empty() {
        Ok(())
    } else {
        Err(AsrError::ModelIncomplete {
            role,
            missing: join_missing(&missing),
            dir: model_dir.display().to_string(),
        })
    }
}

pub fn check_aligner_model_dir(model_dir: &Path) -> Result<(), AsrError> {
    run_cached_model_check(ModelRole::Aligner, model_dir, || {
        match crate::model::ModelId::try_from_aligner_dir(model_dir) {
            Some(id) => check_model_dir_against_catalog(ROLE_ALIGNER, model_dir, id),
            None => {
                if model_dir.join("vocab.json").is_file() {
                    check_model_dir_inner(ROLE_ALIGNER, model_dir, &["config.json", "vocab.json"])
                } else {
                    check_model_dir_inner(
                        ROLE_ALIGNER,
                        model_dir,
                        &["config.json", "tokenizer.json", "tokenizer_config.json"],
                    )
                }
            }
        }
    })
}

pub fn check_sensevoice_model_dir(model_dir: &Path) -> Result<(), AsrError> {
    check_sensevoice_model_dir_with_role(model_dir, ROLE_HOTWORD)
}

/// 同一个四件套检查，报错角色按使用方传：当 ASR 时说「识别模型」，跑热词时说「热词模型」。
/// 校验内容与缓存键不变，只有错误文案里的 role 随调用方变化。
pub fn check_sensevoice_model_dir_with_role(
    model_dir: &Path,
    role: i18n::Str,
) -> Result<(), AsrError> {
    run_cached_model_check(ModelRole::Rough, model_dir, || {
        let is_install_layout = model_dir
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case(crate::model::SENSEVOICE_SMALL));
        if is_install_layout {
            return check_model_dir_against_catalog(
                role,
                model_dir,
                crate::model::ModelId::SenseVoiceSmall,
            );
        }
        if !model_dir.is_dir() {
            return Err(AsrError::Other(i18n::model_dir_missing(role, model_dir)));
        }
        let mut missing = Vec::new();
        for file in crate::engine::local::SENSEVOICE_REQUIRED_FILES {
            check_weight_file(model_dir, file, &mut missing);
        }
        if missing.is_empty() {
            Ok(())
        } else {
            Err(AsrError::ModelIncomplete {
                role,
                missing: join_missing(&missing),
                dir: model_dir.display().to_string(),
            })
        }
    })
}

fn run_cached_model_check(
    role: ModelRole,
    model_dir: &Path,
    check: impl FnOnce() -> Result<(), AsrError>,
) -> Result<(), AsrError> {
    if let Ok(canonical) = std::fs::canonicalize(model_dir) {
        if cached_ready_hit(role, &canonical) {
            return Ok(());
        }
        check()?;
        cached_ready_store(role, canonical);
        return Ok(());
    }
    check()
}

fn check_model_dir_against_catalog(
    role: i18n::Str,
    model_dir: &Path,
    id: crate::model::ModelId,
) -> Result<(), AsrError> {
    if !model_dir.is_dir() {
        return Err(AsrError::Other(i18n::model_dir_missing(role, model_dir)));
    }
    let definition = crate::model::model_definition(id);
    let missing: Vec<String> = definition
        .download_files
        .iter()
        .filter_map(|file| {
            let path = model_dir.join(&file.file_name);
            if crate::model::file_meets_ready_threshold(&path, file.expected_size) {
                return None;
            }
            let actual = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            Some(if actual == 0 {
                i18n::file_missing(&file.file_name)
            } else {
                i18n::file_size_mismatch(&file.file_name, actual, file.expected_size)
            })
        })
        .collect();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(AsrError::ModelIncomplete {
            role,
            missing: join_missing(&missing),
            dir: model_dir.display().to_string(),
        })
    }
}

fn check_model_dir_inner(
    role: i18n::Str,
    model_dir: &Path,
    required: &[&str],
) -> Result<(), AsrError> {
    if !model_dir.is_dir() {
        return Err(AsrError::Other(i18n::model_dir_missing(role, model_dir)));
    }
    let mut missing = Vec::new();
    for name in required {
        if !model_dir.join(name).is_file() {
            missing.push((*name).to_string());
        }
    }
    match weight_filenames(model_dir) {
        Ok(files) => {
            for name in files {
                check_weight_file(model_dir, &name, &mut missing);
            }
        }
        Err(item) => missing.push(item),
    }
    if missing.is_empty() {
        Ok(())
    } else {
        Err(AsrError::ModelIncomplete {
            role,
            missing: join_missing(&missing),
            dir: model_dir.display().to_string(),
        })
    }
}

#[derive(Deserialize)]
struct SafetensorsIndex {
    weight_map: HashMap<String, String>,
}

fn weight_filenames(model_dir: &Path) -> Result<Vec<String>, String> {
    let index = model_dir.join("model.safetensors.index.json");
    let single = model_dir.join("model.safetensors");
    if index.is_file() {
        shard_names_from_index(&index)
    } else if single.is_file() {
        Ok(vec!["model.safetensors".into()])
    } else {
        Err(i18n::weight_file_missing())
    }
}

fn shard_names_from_index(index: &Path) -> Result<Vec<String>, String> {
    let text = std::fs::read_to_string(index)
        .map_err(|e| format!("model.safetensors.index.json ({e})"))?;
    let parsed: SafetensorsIndex =
        serde_json::from_str(&text).map_err(|e| format!("model.safetensors.index.json ({e})"))?;
    let mut names: Vec<String> = parsed.weight_map.into_values().collect();
    names.sort();
    names.dedup();
    if names.is_empty() {
        Err(i18n::weight_map_empty())
    } else {
        Ok(names)
    }
}

const MIN_WEIGHT_FILE_BYTES: u64 = 1024;

fn check_weight_file(dir: &Path, name: &str, missing: &mut Vec<String>) {
    let path = dir.join(name);
    match std::fs::metadata(&path) {
        Ok(meta) if meta.is_file() && meta.len() >= MIN_WEIGHT_FILE_BYTES => {}
        Ok(meta) if meta.is_file() => missing.push(i18n::file_too_small(name, meta.len())),
        _ => missing.push(i18n::file_absent(name)),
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

    /// 临时目录加 Drop 兜底：断言失败也要把树删掉。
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

        /// 建一个子目录并写一个指定字节数的文件。
        fn with_file(&self, dir_name: &str, file_name: &str, bytes: usize) -> PathBuf {
            let dir = self.0.join(dir_name);
            std::fs::create_dir_all(&dir).expect("create model dir");
            std::fs::write(dir.join(file_name), vec![0u8; bytes]).expect("write file");
            dir
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn weights_size() -> u64 {
        crate::model::model_definition(ModelId::FluidSpeechPro).download_files[0].expected_size
    }

    #[test]
    fn canonical_nemo_dir_is_checked_against_the_catalog_size() {
        // 目录叫规范名就走注册表：它比的是 `fluid-speech-pro.nemo` 的精确字节数，
        // 不是"有没有 config.json / model.safetensors"。
        let tmp = TempDir::new("canonical_nemo");
        let dir = tmp.with_file(
            crate::model::FLUID_SPEECH_PRO,
            "fluid-speech-pro.nemo",
            4096,
        );
        let err = check_asr_model_dir(&dir).expect_err("块大小不对必须报错");
        match err {
            AsrError::ModelIncomplete { missing, .. } => {
                assert!(
                    missing.contains("fluid-speech-pro.nemo"),
                    "报错要点名缺的是哪个文件：{missing}"
                );
                assert!(
                    missing.contains(&weights_size().to_string()),
                    "报错里要出现注册表的精确字节数 {}，说明走的是目录清单：{missing}",
                    weights_size()
                );
            }
            other => panic!("应当是 ModelIncomplete，实际 {other:?}"),
        }

        // safetensors 那套文件齐了也没用：规范名目录只认注册表里的文件。
        std::fs::write(dir.join("config.json"), vec![0u8; 4096]).unwrap();
        std::fs::write(dir.join("tokenizer.json"), vec![0u8; 4096]).unwrap();
        std::fs::write(dir.join("model.safetensors"), vec![0u8; 4096]).unwrap();
        invalidate_model_check(&dir);
        assert!(
            check_asr_model_dir(&dir).is_err(),
            "规范名目录不能退到 safetensors 检查"
        );
    }

    #[test]
    fn a_custom_dir_with_one_nemo_file_passes() {
        // 自定义目录名（`D:\models\MyFluid` 这种）从来反推不出模型，旧实现会去
        // 找 config.json + tokenizer.json + model.safetensors 而必然失败。
        let tmp = TempDir::new("custom_nemo_ok");
        let dir = tmp.with_file("my-custom-fluid", "fluid-speech-pro.nemo", 4096);
        check_asr_model_dir(&dir).expect("自定义目录里的 .nemo 应当直接通过");
        assert_eq!(
            resolve_nemo_file(&dir).unwrap(),
            dir.join("fluid-speech-pro.nemo")
        );

        // 扩展名大小写不敏感，文件名也不用叫规范名。
        let tmp = TempDir::new("custom_nemo_case");
        let dir = tmp.with_file("my-custom-fluid", "My-Nemo-Export.NEMO", 4096);
        assert_eq!(
            resolve_nemo_file(&dir).unwrap(),
            dir.join("My-Nemo-Export.NEMO")
        );
        check_asr_model_dir(&dir).expect("大写扩展名同样认");
    }

    #[test]
    fn sensevoice_asr_missing_dir_reports_the_asr_role() {
        let tmp = TempDir::new("sensevoice_asr_role");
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
    }

    #[test]
    fn a_custom_dir_with_a_tiny_nemo_file_fails() {
        let tmp = TempDir::new("custom_nemo_small");
        let dir = tmp.with_file("my-custom-fluid", "fluid-speech-pro.nemo", 512);
        let err = check_asr_model_dir(&dir).expect_err("小于 1024 字节的权重不算就位");
        match err {
            AsrError::ModelIncomplete { missing, .. } => {
                assert!(missing.contains("fluid-speech-pro.nemo"), "{missing}");
            }
            other => panic!("应当是 ModelIncomplete，实际 {other:?}"),
        }
    }

    #[test]
    fn a_custom_dir_with_two_nemo_files_is_ambiguous() {
        let tmp = TempDir::new("custom_nemo_two");
        let dir = tmp.with_file("my-custom-fluid", "a.nemo", 4096);
        std::fs::write(dir.join("b.nemo"), vec![0u8; 4096]).unwrap();
        let err = resolve_nemo_file(&dir).expect_err("两个 .nemo 不能猜");
        assert!(err.contains("a.nemo"), "{err}");
        assert!(err.contains("b.nemo"), "{err}");
        assert!(check_asr_model_dir(&dir).is_err());
    }

    #[test]
    fn a_custom_dir_without_nemo_keeps_the_safetensors_check() {
        // 回归护栏：没有 .nemo 的自定义目录不能掉进 `.nemo` 分支。
        let tmp = TempDir::new("custom_safetensors");
        let dir = tmp.with_file("my-custom-qwen", "config.json", 4096);
        std::fs::write(dir.join("tokenizer.json"), vec![0u8; 4096]).unwrap();
        std::fs::write(dir.join("model.safetensors"), vec![0u8; 4096]).unwrap();
        check_asr_model_dir(&dir).expect("safetensors 布局照旧通过");
        assert!(resolve_nemo_file(&dir).is_err(), "没有 .nemo 就该报错");
    }

    /// 目录删除后调用 invalidate 再重建空目录，不能继续命中旧的 Ready 缓存
    /// （TLA+ `WorkStorePipeline::InvModelCacheSound`）。
    #[test]
    fn invalidate_after_dir_deletion_prevents_false_ready_on_recreated_empty_dir() {
        let tmp = TempDir::new("cache_delete_recreate");
        let dir = tmp.with_file("my-qwen", "config.json", 4096);
        std::fs::write(dir.join("tokenizer.json"), vec![0u8; 4096]).unwrap();
        std::fs::write(dir.join("model.safetensors"), vec![0u8; 4096]).unwrap();
        check_asr_model_dir(&dir).expect("首次校验应通过并写入缓存");

        std::fs::remove_dir_all(&dir).unwrap();
        invalidate_model_check(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        assert!(
            check_asr_model_dir(&dir).is_err(),
            "删掉并重建空目录后绝不能返回 Ready"
        );
    }
}

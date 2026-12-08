//! 测试杠杆：按注册表给某个模型造一个文件齐全的目录。
//!
//! 校验只看「注册表登记的文件在不在、是不是空文件」，所以测试可以写几个小文件
//! 就断言真实规则——不必真的落几 GB 权重（那样并行跑测试会把磁盘撑爆）。

use super::{ModelId, model_definition};
use std::path::{Path, PathBuf};

/// 造的假权重字节数：远大于「空文件」的下限，又小到可以随便写。
const STUB_BYTES: u64 = 2048;

/// 在 `root` 下造一个 `id` 的完整模型目录（文件齐全，尺寸是占位值）。
pub fn install_catalog_dir(id: ModelId, root: &Path) -> PathBuf {
    let dir = root.join(id.as_str());
    std::fs::create_dir_all(&dir).expect("create model dir");
    for file in model_definition(id).download_files {
        let path = dir.join(&file.file_name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create nested model dir");
        }
        std::fs::write(&path, vec![0u8; STUB_BYTES as usize]).expect("write model file");
    }
    dir
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("oneasr-catalog-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_catalog_dir_passes_its_own_models_check() {
        let root = root("own");
        let dir = install_catalog_dir(ModelId::FluidSpeechPro, &root);
        assert!(
            crate::asr::check_model_dir(ModelId::FluidSpeechPro, &dir).is_ok(),
            "按注册表造出来的目录必须通过同一个模型的校验"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_dir_missing_a_registered_file_fails() {
        let root = root("missing");
        let dir = install_catalog_dir(ModelId::Qwen3Asr06B, &root);
        std::fs::remove_file(dir.join("tokenizer.json")).unwrap();
        let err = crate::asr::check_model_dir(ModelId::Qwen3Asr06B, &dir)
            .expect_err("缺一个登记的文件必须报错");
        assert!(
            err.to_string().contains("tokenizer.json"),
            "报错要点名缺的是哪个文件：{err}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_dir_of_another_model_is_rejected() {
        let root = root("other");
        let dir = install_catalog_dir(ModelId::Qwen3Asr06B, &root);
        assert!(
            crate::asr::check_model_dir(ModelId::FluidSpeechPro, &dir).is_err(),
            "0.6B 的目录没有 .nemo，被当成 Fluid 用必须报错"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn presence_is_the_only_rule() {
        let root = root("presence");
        let dir = install_catalog_dir(ModelId::Qwen3Asr06B, &root);
        std::fs::write(dir.join("model.safetensors"), b"").unwrap();
        assert!(
            crate::asr::check_model_dir(ModelId::Qwen3Asr06B, &dir).is_ok(),
            "0 字节也算文件在——内容对不对交给引擎加载时判"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}

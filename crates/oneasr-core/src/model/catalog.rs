pub const QWEN3_ASR_06B: &str = "Qwen3-ASR-0.6B-hf";
pub const QWEN3_ASR_17B: &str = "Qwen3-ASR-1.7B-hf";

pub const QWEN3_ASR_06B_INT8: &str = "Qwen3-ASR-0.6B-int8";
pub const QWEN3_ASR_17B_INT8: &str = "Qwen3-ASR-1.7B-int8";

pub const QWEN_ALIGN_ULTRA: &str = "Qwen3-ForcedAligner-Ultra";

pub const QWEN_ALIGN_LEGACY: &str = "Qwen3-ForcedAligner-0.6B-hf";

pub const OMNI_ASR_CTC_300M: &str = "omniASR-CTC-300M-v2-hf";

pub const SENSEVOICE_SMALL: &str = "SenseVoiceSmall";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelKind {
    Asr,
    Align,

    Hotword,
}

impl ModelKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Asr => "asr",
            Self::Align => "aligner",
            Self::Hotword => "sensevoice",
        }
    }
}

/// 推理侧的分派单位：同架构多一个尺寸只多一行注册表。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdapterKind {
    QwenAsr,
    QwenAligner,
    CtcAligner,
    SenseVoiceRough,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModelId {
    Qwen3Asr06B,
    Qwen3Asr17B,
    Qwen3Asr06BInt8,
    Qwen3Asr17BInt8,
    QwenAlignUltra,
    OmniAsrCtc300M,

    SenseVoiceSmall,
}

impl ModelId {
    pub fn as_str(self) -> &'static str {
        // 完全穷尽的 match：新增变体不在这里出现就编不过，这是「加模型不会漏登记」的编译期保险。
        match self {
            Self::Qwen3Asr06B => QWEN3_ASR_06B,
            Self::Qwen3Asr17B => QWEN3_ASR_17B,
            Self::Qwen3Asr06BInt8 => QWEN3_ASR_06B_INT8,
            Self::Qwen3Asr17BInt8 => QWEN3_ASR_17B_INT8,
            Self::QwenAlignUltra => QWEN_ALIGN_ULTRA,
            Self::OmniAsrCtc300M => OMNI_ASR_CTC_300M,
            Self::SenseVoiceSmall => SENSEVOICE_SMALL,
        }
    }

    /// 推理侧按适配器分派，不按具体模型分派：同架构多一个尺寸只多一行注册表。
    pub fn adapter(self) -> AdapterKind {
        spec(self).adapter
    }

    /// 时间轴模型是否在出字幕前剥标点（Qwen 强制对齐需要，CTC 不需要）。
    pub fn strips_punctuation(self) -> bool {
        spec(self).strips_punctuation
    }

    pub fn kind(self) -> ModelKind {
        spec(self).kind
    }

    pub fn label(self, lang: crate::i18n::UiLang) -> &'static str {
        spec(self).label.get(lang)
    }

    pub fn short_label(self) -> &'static str {
        spec(self).short_label
    }

    pub fn asr_base(self) -> ModelId {
        spec(self).base.unwrap_or(self)
    }

    pub fn is_quantized(self) -> bool {
        spec(self).base.is_some()
    }

    pub fn with_quant(self, quantized: bool) -> ModelId {
        let base = self.asr_base();
        if !quantized {
            return base;
        }
        MODELS
            .iter()
            .find(|spec| spec.base == Some(base))
            .map(|spec| spec.id)
            .unwrap_or(base)
    }

    /// 注册表就是清单：加模型只改 `MODELS`，清单跟着走。
    pub fn all() -> impl Iterator<Item = ModelId> {
        MODELS.iter().map(|spec| spec.id)
    }

    pub fn of_kind(kind: ModelKind) -> impl Iterator<Item = ModelId> {
        ModelId::all().filter(move |id| id.kind() == kind)
    }

    /// 设置屏的尺寸选择器只列原版（量化是同一尺寸的开关）。顺序是产品顺序，
    /// 和注册表顺序解耦；单测保证两边同集合。
    pub const ASR_CHOICES: [ModelId; 2] = [ModelId::Qwen3Asr06B, ModelId::Qwen3Asr17B];

    pub const ALIGNER_CHOICES: [ModelId; 2] = [ModelId::OmniAsrCtc300M, ModelId::QwenAlignUltra];

    pub fn default_aligner() -> Self {
        Self::QwenAlignUltra
    }

    pub fn parse_aligner(raw: &str) -> Self {
        Self::try_parse_aligner(raw).unwrap_or(Self::default_aligner())
    }

    pub fn try_parse_aligner(raw: &str) -> Option<Self> {
        Self::try_parse_of_kind(raw, ModelKind::Align)
    }

    pub fn is_legacy_aligner_name(raw: &str) -> bool {
        let name = raw.trim();
        spec(Self::QwenAlignUltra)
            .legacy_names
            .iter()
            .any(|legacy| name.eq_ignore_ascii_case(legacy))
    }

    /// 按注册表解析：规范名与 `legacy_names` 都算，大小写不敏感。
    pub fn try_parse_of_kind(raw: &str, kind: ModelKind) -> Option<Self> {
        let name = raw.trim();
        Self::of_kind(kind).find(|id| {
            let spec = spec(*id);
            spec.canonical.eq_ignore_ascii_case(name)
                || spec
                    .legacy_names
                    .iter()
                    .any(|legacy| legacy.eq_ignore_ascii_case(name))
        })
    }

    pub fn parse_asr(raw: &str) -> Self {
        Self::try_parse_asr(raw).unwrap_or(Self::Qwen3Asr06B)
    }

    pub fn try_parse_asr(raw: &str) -> Option<Self> {
        Self::try_parse_of_kind(raw, ModelKind::Asr)
    }

    pub fn try_from_asr_dir(path: &std::path::Path) -> Option<Self> {
        path.file_name()
            .and_then(|n| n.to_str())
            .and_then(Self::try_parse_asr)
    }

    pub fn try_from_aligner_dir(path: &std::path::Path) -> Option<Self> {
        path.file_name()
            .and_then(|n| n.to_str())
            .and_then(Self::try_parse_aligner)
    }
}

#[derive(Debug, Clone)]
pub struct ModelDownloadFile {
    pub file_name: String,
    pub url: String,

    pub expected_size: u64,

    pub sha256: &'static str,
}

#[derive(Debug, Clone)]
pub struct ModelDefinition {
    pub id: ModelId,
    pub required_files: Vec<String>,
    pub download_files: Vec<ModelDownloadFile>,
}

struct CatalogFile {
    file_name: &'static str,
    size: u64,
    sha256: &'static str,
    revision: &'static str,
}

/// 一个模型的全部静态事实。加模型 = 加一个 `ModelId` 变体 + 这里一行。
pub struct ModelSpec {
    pub id: ModelId,
    /// 落盘与 CLI 用的规范名，也是默认子目录名。
    pub canonical: &'static str,
    /// 旧名字，读旧配置 / 认旧目录时归一到 `canonical`。
    pub legacy_names: &'static [&'static str],
    pub kind: ModelKind,
    pub adapter: AdapterKind,
    /// 量化版指回原版；原版为 `None`。
    pub base: Option<ModelId>,
    pub owner: &'static str,
    pub repo: &'static str,
    pub label: crate::i18n::Str,
    pub short_label: &'static str,
    /// 时间轴模型出字幕前是否剥标点。
    pub strips_punctuation: bool,
    files: fn() -> Vec<CatalogFile>,
}

const fn label(zh: &'static str, en: &'static str) -> crate::i18n::Str {
    crate::i18n::Str::new(zh, en)
}

/// 唯一的模型清单。顺序就是对外展示顺序。
pub const MODELS: &[ModelSpec] = &[
    ModelSpec {
        id: ModelId::Qwen3Asr06B,
        canonical: QWEN3_ASR_06B,
        legacy_names: &[],
        kind: ModelKind::Asr,
        adapter: AdapterKind::QwenAsr,
        base: None,
        owner: "Qwen",
        repo: QWEN3_ASR_06B,
        label: label("Qwen3-ASR 0.6B", "Qwen3-ASR 0.6B"),
        short_label: "0.6B",
        strips_punctuation: false,
        files: qwen3_asr_06b_files,
    },
    ModelSpec {
        id: ModelId::Qwen3Asr06BInt8,
        canonical: QWEN3_ASR_06B_INT8,
        legacy_names: &[],
        kind: ModelKind::Asr,
        adapter: AdapterKind::QwenAsr,
        base: Some(ModelId::Qwen3Asr06B),
        owner: "eclipse005",
        repo: QWEN3_ASR_06B_INT8,
        label: label("Qwen3-ASR 0.6B int8", "Qwen3-ASR 0.6B int8"),
        short_label: "0.6B int8",
        strips_punctuation: false,
        files: qwen3_asr_06b_int8_files,
    },
    ModelSpec {
        id: ModelId::Qwen3Asr17B,
        canonical: QWEN3_ASR_17B,
        legacy_names: &[],
        kind: ModelKind::Asr,
        adapter: AdapterKind::QwenAsr,
        base: None,
        owner: "Qwen",
        repo: QWEN3_ASR_17B,
        label: label("Qwen3-ASR 1.7B", "Qwen3-ASR 1.7B"),
        short_label: "1.7B",
        strips_punctuation: false,
        files: qwen3_asr_17b_files,
    },
    ModelSpec {
        id: ModelId::Qwen3Asr17BInt8,
        canonical: QWEN3_ASR_17B_INT8,
        legacy_names: &[],
        kind: ModelKind::Asr,
        adapter: AdapterKind::QwenAsr,
        base: Some(ModelId::Qwen3Asr17B),
        owner: "eclipse005",
        repo: QWEN3_ASR_17B_INT8,
        label: label("Qwen3-ASR 1.7B int8", "Qwen3-ASR 1.7B int8"),
        short_label: "1.7B int8",
        strips_punctuation: false,
        files: qwen3_asr_17b_int8_files,
    },
    ModelSpec {
        id: ModelId::QwenAlignUltra,
        canonical: QWEN_ALIGN_ULTRA,
        legacy_names: &[QWEN_ALIGN_LEGACY],
        kind: ModelKind::Align,
        adapter: AdapterKind::QwenAligner,
        base: None,
        owner: "eclipse005",
        repo: QWEN_ALIGN_ULTRA,
        label: label("ForcedAligner Ultra", "ForcedAligner Ultra"),
        short_label: "Qwen",
        strips_punctuation: true,
        files: qwen_align_files,
    },
    ModelSpec {
        id: ModelId::OmniAsrCtc300M,
        canonical: OMNI_ASR_CTC_300M,
        legacy_names: &[],
        kind: ModelKind::Align,
        adapter: AdapterKind::CtcAligner,
        base: None,
        owner: "eclipse005",
        repo: "omniASR-CTC-300M-v2",
        label: label("omniASR-CTC 300M", "omniASR-CTC 300M"),
        short_label: "CTC",
        strips_punctuation: false,
        files: omni_asr_ctc_300m_files,
    },
    ModelSpec {
        id: ModelId::SenseVoiceSmall,
        canonical: SENSEVOICE_SMALL,
        legacy_names: &[],
        kind: ModelKind::Hotword,
        adapter: AdapterKind::SenseVoiceRough,
        base: None,
        owner: "iic",
        repo: SENSEVOICE_SMALL,
        label: label("SenseVoice", "SenseVoice"),
        short_label: "SenseVoice",
        strips_punctuation: false,
        files: sensevoice_small_files,
    },
];

pub fn spec(id: ModelId) -> &'static ModelSpec {
    let canonical = id.as_str();
    MODELS
        .iter()
        .find(|spec| spec.canonical == canonical)
        .expect("MODELS 必须登记每个 ModelId：as_str 的对侧必须有一行")
}

/// 这个模型下载下来一共多大（字节）。UI 的体积列只读这里，不再自己求和。
pub fn model_total_bytes(id: ModelId) -> u64 {
    (spec(id).files)().iter().map(|file| file.size).sum()
}

pub fn model_definition(id: ModelId) -> ModelDefinition {
    let spec = spec(id);
    let files = (spec.files)();
    ModelDefinition {
        id,
        required_files: files.iter().map(|f| f.file_name.to_string()).collect(),
        download_files: files
            .iter()
            .map(|f| ModelDownloadFile {
                file_name: f.file_name.to_string(),
                url: format!(
                    "https://modelscope.cn/models/{owner}/{repo}/resolve/{revision}/{file}",
                    owner = spec.owner,
                    repo = spec.repo,
                    revision = f.revision,
                    file = f.file_name
                ),
                expected_size: f.size,
                sha256: f.sha256,
            })
            .collect(),
    }
}

fn sensevoice_small_files() -> Vec<CatalogFile> {
    const WEIGHTS_REV: &str = "70514a3da51f1160f51d18449dab6128bbd4928b";
    const TOKENS_REV: &str = "43d0ed61231c41f8393fa347b838a1f6e2d264f6";
    vec![
        CatalogFile {
            file_name: "model.pt",
            size: 936_291_369,
            sha256: "833ca2dcfdf8ec91bd4f31cfac36d6124e0c459074d5e909aec9cabe6204a3ea",
            revision: WEIGHTS_REV,
        },
        CatalogFile {
            file_name: "chn_jpn_yue_eng_ko_spectok.bpe.model",
            size: 377_341,
            sha256: "aa87f86064c3730d799ddf7af3c04659151102cba548bce325cf06ba4da4e6a8",
            revision: WEIGHTS_REV,
        },
        CatalogFile {
            file_name: "am.mvn",
            size: 11_203,
            sha256: "29b3c740a2c0cfc6b308126d31d7f265fa2be74f3bb095cd2f143ea970896ae5",
            revision: WEIGHTS_REV,
        },
        CatalogFile {
            file_name: "tokens.json",
            size: 352_064,
            sha256: "a2594fc1474e78973149cba8cd1f603ebed8c39c7decb470631f66e70ce58e97",
            revision: TOKENS_REV,
        },
    ]
}

fn qwen3_asr_06b_files() -> Vec<CatalogFile> {
    const REV: &str = "c4650525d0d40f32f1517abe624a89be04386bef";
    vec![
        CatalogFile {
            file_name: "config.json",
            size: 2_398,
            sha256: "9eecf6f1b383e343889c2e6010e632590fa57d4bc678e151c7d6a160a0dfb04a",
            revision: REV,
        },
        CatalogFile {
            file_name: "model.safetensors",
            size: 1_564_928_088,
            sha256: "d3f212dd20abecd315d830bc54ae3865e56ebfc3276484e57b771288ba27fd35",
            revision: REV,
        },
        CatalogFile {
            file_name: "tokenizer.json",
            size: 11_429_653,
            sha256: "fe1fad59be22a41ee293363fcf95fdedbc7c93f3b49270b1d2e18bd1399a7a05",
            revision: REV,
        },
    ]
}

fn qwen3_asr_17b_files() -> Vec<CatalogFile> {
    const REV: &str = "d4c6c75bbebe9a9730445a33b6cc105dd9873c90";
    vec![
        CatalogFile {
            file_name: "config.json",
            size: 2_399,
            sha256: "117ac8e63e2af7cae3665e5a632d6eb03f5f384915519ceb6403c15ec6533f63",
            revision: REV,
        },
        CatalogFile {
            file_name: "model.safetensors",
            size: 4_076_193_080,
            sha256: "2db53c7d81bd9b8cbc6a074e89be2c968a0d373fb4ee68bb1b1e14f7042dfee1",
            revision: REV,
        },
        CatalogFile {
            file_name: "tokenizer.json",
            size: 11_429_653,
            sha256: "fe1fad59be22a41ee293363fcf95fdedbc7c93f3b49270b1d2e18bd1399a7a05",
            revision: REV,
        },
    ]
}

fn qwen3_asr_06b_int8_files() -> Vec<CatalogFile> {
    const REV: &str = "54da0afa3013767ac2b2f2ad69845510e5a099e2";
    vec![
        CatalogFile {
            file_name: "config.json",
            size: 2_398,
            sha256: "9eecf6f1b383e343889c2e6010e632590fa57d4bc678e151c7d6a160a0dfb04a",
            revision: REV,
        },
        CatalogFile {
            file_name: "model.safetensors",
            size: 1_125_925_928,
            sha256: "bdcf3ec8bb76d3a6f28943ef65867002f6843e7727ce5f528eb70bf738537e3b",
            revision: REV,
        },
        CatalogFile {
            file_name: "tokenizer.json",
            size: 11_429_653,
            sha256: "fe1fad59be22a41ee293363fcf95fdedbc7c93f3b49270b1d2e18bd1399a7a05",
            revision: REV,
        },
    ]
}

fn qwen3_asr_17b_int8_files() -> Vec<CatalogFile> {
    const REV: &str = "333ad56f31ba89e158c083a61bfb51d1381c0848";
    vec![
        CatalogFile {
            file_name: "config.json",
            size: 2_399,
            sha256: "117ac8e63e2af7cae3665e5a632d6eb03f5f384915519ceb6403c15ec6533f63",
            revision: REV,
        },
        CatalogFile {
            file_name: "model.safetensors",
            size: 2_669_224_624,
            sha256: "7b015318ff478ba90472fcc831763f8659c5e04ea466d96c92e45232addce010",
            revision: REV,
        },
        CatalogFile {
            file_name: "tokenizer.json",
            size: 11_429_653,
            sha256: "fe1fad59be22a41ee293363fcf95fdedbc7c93f3b49270b1d2e18bd1399a7a05",
            revision: REV,
        },
    ]
}

fn omni_asr_ctc_300m_files() -> Vec<CatalogFile> {
    const REV: &str = "ecd67cd0a814c13b3a0e9314c4a12037f60bc052";
    vec![
        CatalogFile {
            file_name: "config.json",
            size: 1_968,
            sha256: "a78b50a52e4e067bd5e502c33447dc556db1dd08f5286bb5ece49b61d522b194",
            revision: REV,
        },
        CatalogFile {
            file_name: "preprocessor_config.json",
            size: 187,
            sha256: "06cd0728688a41b0d4ff87a7eb08479b2fdae9a9521fb1c328bc8c4230a4f6f7",
            revision: REV,
        },
        CatalogFile {
            file_name: "special_tokens_map.json",
            size: 93,
            sha256: "d9a757b89920ad7c0cd8329f2320709943c21d96c1ab7bce56c258930f6b07b7",
            revision: REV,
        },
        CatalogFile {
            file_name: "tokenizer_config.json",
            size: 233,
            sha256: "413ddc3802665f3b11a96161b565e38644750fdb592c325564ddd75d6cf6b8bf",
            revision: REV,
        },
        CatalogFile {
            file_name: "vocab.json",
            size: 152_362,
            sha256: "4568040d826f2584ca2b76ed10c679dd051e7e1df9742acb5285370cd16a331f",
            revision: REV,
        },
        CatalogFile {
            file_name: "model.safetensors",
            size: 1_303_988_352,
            sha256: "606d849a55b746e698976b8a979b597f4902be7a799ecf723dd283d6210e5871",
            revision: REV,
        },
    ]
}

fn qwen_align_files() -> Vec<CatalogFile> {
    const REV: &str = "2088fd62a25efd6d0949ed1ffe08356596742f18";
    vec![
        CatalogFile {
            file_name: "config.json",
            size: 5_632,
            sha256: "a2521a05badbd1ab064dbc1645579b99e3ed5e31a317650753ded6a0bd4d1298",
            revision: REV,
        },
        CatalogFile {
            file_name: "model.safetensors",
            size: 1_835_544_544,
            sha256: "e6fcf5be2c11b265f7217ba6102917a7fe64438506357be6999f6ad5a707cb5f",
            revision: REV,
        },
        CatalogFile {
            file_name: "tokenizer.json",
            size: 11_429_688,
            sha256: "90934377d8ceace196d3c8f872df96c8b48c6206f019b65e4ac631c04ee18f59",
            revision: REV,
        },
        CatalogFile {
            file_name: "tokenizer_config.json",
            size: 12_696,
            sha256: "bee4786e25db33d3e8acb4c7a37c4ccf8d5a3d843b9cafb75a91d4ba774ad38f",
            revision: REV,
        },
        CatalogFile {
            file_name: "local_head/config.json",
            size: 1_150,
            sha256: "d3bb91b1c29742f4d5e71507d61e52754d8ee237dc3b2e92500e61c4aa0e3f8e",
            revision: REV,
        },
        CatalogFile {
            file_name: "local_head/model.safetensors",
            size: 1_623_376,
            sha256: "50a70d6ed969446770fb9dc1063f5f4e6e4c86eac05fd3efb637492407d0e2ac",
            revision: REV,
        },
        CatalogFile {
            file_name: "local_head/normalizer.json",
            size: 4_370,
            sha256: "24f6d4fa08dd78e12f7d15a75b0d8b0cd3172bbdfdaa7ae055ca2c64db660ae7",
            revision: REV,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asr_and_align_catalogs_pin_their_repos() {
        let asr = model_definition(ModelId::Qwen3Asr06B);
        let align = model_definition(ModelId::QwenAlignUltra);
        assert!(
            asr.download_files
                .iter()
                .all(|f| f.url.contains("models/Qwen/Qwen3-ASR-0.6B-hf/"))
        );
        assert!(align.download_files.iter().all(|f| {
            f.url
                .contains("models/eclipse005/Qwen3-ForcedAligner-Ultra/")
        }));
        let asr17 = model_definition(ModelId::Qwen3Asr17B);
        assert!(
            asr17
                .download_files
                .iter()
                .all(|f| f.url.contains("models/Qwen/Qwen3-ASR-1.7B-hf/"))
        );

        let asr06_int8 = model_definition(ModelId::Qwen3Asr06BInt8);
        assert!(
            asr06_int8
                .download_files
                .iter()
                .all(|f| f.url.contains("models/eclipse005/Qwen3-ASR-0.6B-int8/"))
        );
        let asr17_int8 = model_definition(ModelId::Qwen3Asr17BInt8);
        assert!(
            asr17_int8
                .download_files
                .iter()
                .all(|f| f.url.contains("models/eclipse005/Qwen3-ASR-1.7B-int8/"))
        );

        let fp16 = model_definition(ModelId::Qwen3Asr06B);
        let int8_size = asr06_int8
            .download_files
            .iter()
            .find(|f| f.file_name == "model.safetensors")
            .unwrap()
            .expected_size;
        let fp16_size = fp16
            .download_files
            .iter()
            .find(|f| f.file_name == "model.safetensors")
            .unwrap()
            .expected_size;
        assert!(int8_size < fp16_size, "{int8_size} vs {fp16_size}");
    }

    #[test]
    fn every_catalog_file_is_revision_pinned_and_hashed() {
        for id in ModelId::all() {
            let def = model_definition(id);
            assert!(!def.download_files.is_empty(), "{id:?}");
            for file in &def.download_files {
                assert!(
                    file.url.contains("/resolve/") && !file.url.contains("/resolve/master/"),
                    "{id:?} {} is not revision-pinned: {}",
                    file.file_name,
                    file.url
                );
                assert_eq!(
                    file.sha256.len(),
                    64,
                    "{id:?} {} sha256 must be 64 hex chars",
                    file.file_name
                );
                assert!(
                    file.sha256.chars().all(|c| c.is_ascii_hexdigit()),
                    "{id:?} {} sha256 must be hex",
                    file.file_name
                );
                assert!(file.expected_size > 0, "{id:?} {}", file.file_name);
            }
        }
    }

    #[test]
    fn ctc_aligner_catalog_is_the_local_upload() {
        let def = model_definition(ModelId::OmniAsrCtc300M);
        assert_eq!(
            def.required_files,
            [
                "config.json",
                "preprocessor_config.json",
                "special_tokens_map.json",
                "tokenizer_config.json",
                "vocab.json",
                "model.safetensors",
            ]
        );

        assert!(
            def.download_files
                .iter()
                .all(|f| f.url.contains("models/eclipse005/omniASR-CTC-300M-v2/")),
            "{:?}",
            def.download_files[0].url
        );
        let weights = def
            .download_files
            .iter()
            .find(|f| f.file_name == "model.safetensors")
            .unwrap();
        assert_eq!(weights.expected_size, 1_303_988_352);
        assert_eq!(
            weights.sha256,
            "606d849a55b746e698976b8a979b597f4902be7a799ecf723dd283d6210e5871"
        );
    }

    #[test]
    fn parse_aligner_is_exact_catalog_name_only() {
        assert_eq!(ModelId::ALIGNER_CHOICES[0], ModelId::OmniAsrCtc300M);
        assert_eq!(ModelId::default_aligner(), ModelId::QwenAlignUltra);
        assert_eq!(
            ModelId::parse_aligner(OMNI_ASR_CTC_300M),
            ModelId::OmniAsrCtc300M
        );
        assert_eq!(
            ModelId::parse_aligner(QWEN_ALIGN_ULTRA),
            ModelId::QwenAlignUltra
        );

        assert_eq!(
            ModelId::parse_aligner(QWEN_ALIGN_LEGACY),
            ModelId::QwenAlignUltra
        );
        assert!(ModelId::is_legacy_aligner_name(QWEN_ALIGN_LEGACY));
        assert!(!ModelId::is_legacy_aligner_name(QWEN_ALIGN_ULTRA));
        assert_eq!(ModelId::try_parse_aligner("ctc"), None);
        assert_eq!(
            ModelId::parse_aligner("something-else"),
            ModelId::QwenAlignUltra
        );
        assert_eq!(
            ModelId::try_from_aligner_dir(
                &std::path::Path::new("m").join("omniASR-CTC-300M-v2-hf")
            ),
            Some(ModelId::OmniAsrCtc300M)
        );
        assert_eq!(
            ModelId::try_from_aligner_dir(&std::path::Path::new("m").join(QWEN_ALIGN_ULTRA)),
            Some(ModelId::QwenAlignUltra)
        );
        assert_eq!(
            ModelId::try_from_aligner_dir(&std::path::Path::new("m").join(QWEN_ALIGN_LEGACY)),
            Some(ModelId::QwenAlignUltra)
        );
        assert_eq!(
            ModelId::try_from_aligner_dir(&std::path::Path::new("m").join("custom")),
            None
        );
    }

    #[test]
    fn qwen_align_catalog_is_the_ultra_checkpoint() {
        let def = model_definition(ModelId::QwenAlignUltra);
        assert_eq!(
            def.required_files,
            [
                "config.json",
                "model.safetensors",
                "tokenizer.json",
                "tokenizer_config.json",
                "local_head/config.json",
                "local_head/model.safetensors",
                "local_head/normalizer.json",
            ]
        );

        assert!(def.download_files.iter().all(|f| {
            f.url
                .contains("models/eclipse005/Qwen3-ForcedAligner-Ultra/")
        }));
        assert!(def.download_files.iter().all(|f| {
            f.url
                .contains("/resolve/2088fd62a25efd6d0949ed1ffe08356596742f18/")
        }));
        let weights = def
            .download_files
            .iter()
            .find(|f| f.file_name == "model.safetensors")
            .unwrap();
        assert_eq!(weights.expected_size, 1_835_544_544);
        assert_eq!(
            weights.sha256,
            "e6fcf5be2c11b265f7217ba6102917a7fe64438506357be6999f6ad5a707cb5f"
        );
        let head = def
            .download_files
            .iter()
            .find(|f| f.file_name == "local_head/model.safetensors")
            .unwrap();
        assert_eq!(head.expected_size, 1_623_376);
        assert_eq!(
            head.sha256,
            "50a70d6ed969446770fb9dc1063f5f4e6e4c86eac05fd3efb637492407d0e2ac"
        );
    }

    #[test]
    fn parse_asr_is_exact_catalog_name_only() {
        assert_eq!(ModelId::parse_asr(QWEN3_ASR_17B), ModelId::Qwen3Asr17B);
        assert_eq!(ModelId::parse_asr(QWEN3_ASR_06B), ModelId::Qwen3Asr06B);
        assert_eq!(
            ModelId::parse_asr(QWEN3_ASR_06B_INT8),
            ModelId::Qwen3Asr06BInt8
        );
        assert_eq!(
            ModelId::parse_asr(QWEN3_ASR_17B_INT8),
            ModelId::Qwen3Asr17BInt8
        );

        assert_eq!(ModelId::try_parse_asr("1.7"), None);
        assert_eq!(
            ModelId::parse_asr("something-1.7-else"),
            ModelId::Qwen3Asr06B
        );
        assert_eq!(
            ModelId::try_from_asr_dir(&std::path::Path::new("m").join("Qwen3-ASR-1.7B-hf")),
            Some(ModelId::Qwen3Asr17B)
        );
        assert_eq!(
            ModelId::try_from_asr_dir(&std::path::Path::new("m").join("Qwen3-ASR-0.6B-int8")),
            Some(ModelId::Qwen3Asr06BInt8)
        );
        assert_eq!(
            ModelId::try_from_aligner_dir(&std::path::Path::new("m").join(QWEN_ALIGN_ULTRA)),
            Some(ModelId::QwenAlignUltra)
        );
    }

    #[test]
    fn quant_helpers_map_between_fp16_and_int8() {
        assert!(!ModelId::Qwen3Asr06B.is_quantized());
        assert!(ModelId::Qwen3Asr06BInt8.is_quantized());
        assert_eq!(ModelId::Qwen3Asr06BInt8.asr_base(), ModelId::Qwen3Asr06B);
        assert_eq!(ModelId::Qwen3Asr17BInt8.asr_base(), ModelId::Qwen3Asr17B);

        assert_eq!(
            ModelId::Qwen3Asr17B.with_quant(true),
            ModelId::Qwen3Asr17BInt8
        );
        assert_eq!(
            ModelId::Qwen3Asr17BInt8.with_quant(false),
            ModelId::Qwen3Asr17B
        );
        assert_eq!(
            ModelId::Qwen3Asr06B.with_quant(true),
            ModelId::Qwen3Asr06BInt8
        );

        assert_eq!(
            ModelId::QwenAlignUltra.with_quant(true),
            ModelId::QwenAlignUltra
        );
        assert_eq!(ModelId::QwenAlignUltra.asr_base(), ModelId::QwenAlignUltra);

        assert_eq!(ModelId::Qwen3Asr17BInt8.short_label(), "1.7B int8");
    }

    #[test]
    fn registry_has_one_row_per_model() {
        let mut seen = std::collections::HashSet::new();
        for row in MODELS {
            assert!(
                seen.insert(row.id.as_str()),
                "{} 在 MODELS 里登记了两次",
                row.id.as_str()
            );
            assert_eq!(
                row.id.as_str(),
                row.canonical,
                "as_str 与 canonical 必须一致"
            );
            assert_eq!(spec(row.id).id, row.id, "{} 的行指错了模型", row.canonical);
            assert!(
                !row.legacy_names
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case(row.canonical)),
                "{} 的旧名与规范名重复",
                row.canonical
            );
        }
        // as_str 的穷尽 match 保证每个变体都有人认领；这里保证数量对得上。
        assert_eq!(MODELS.len(), 7);
    }

    #[test]
    fn registry_rows_are_internally_consistent() {
        for row in MODELS {
            assert!(
                !row.label.zh.is_empty() && !row.label.en.is_empty(),
                "{}",
                row.canonical
            );
            assert!(!row.short_label.is_empty(), "{}", row.canonical);
            assert!(
                !row.owner.is_empty() && !row.repo.is_empty(),
                "{}",
                row.canonical
            );
            match row.kind {
                ModelKind::Asr => assert_eq!(row.adapter, AdapterKind::QwenAsr),
                ModelKind::Hotword => assert_eq!(row.adapter, AdapterKind::SenseVoiceRough),
                ModelKind::Align => assert!(matches!(
                    row.adapter,
                    AdapterKind::QwenAligner | AdapterKind::CtcAligner
                )),
            }
            // 剥标点是 Qwen 强制对齐的专属行为，别的模型一律不剥。
            assert_eq!(
                row.strips_punctuation,
                row.adapter == AdapterKind::QwenAligner,
                "{}",
                row.canonical
            );
            if let Some(base) = row.base {
                assert_eq!(row.kind, ModelKind::Asr, "只允许 ASR 有量化版");
                assert_eq!(base.kind(), row.kind, "{}", row.canonical);
                assert!(spec(base).base.is_none(), "量化只有一层");
            }
        }
    }

    #[test]
    fn names_round_trip_through_parse_and_dir() {
        for id in ModelId::all() {
            assert_eq!(
                ModelId::try_parse_of_kind(id.as_str(), id.kind()),
                Some(id),
                "{} 解析不回自己",
                id.as_str()
            );
            for legacy in spec(id).legacy_names {
                assert_eq!(
                    ModelId::try_parse_of_kind(legacy, id.kind()),
                    Some(id),
                    "旧名 {legacy} 没归一到 {}",
                    id.as_str()
                );
            }
            let dir = std::path::Path::new("m").join(id.as_str());
            // 热词模型没有反推函数：只有一个条目，按 id 直接寻址就够了。
            let parsed = match id.kind() {
                ModelKind::Asr => ModelId::try_from_asr_dir(&dir),
                ModelKind::Align => ModelId::try_from_aligner_dir(&dir),
                ModelKind::Hotword => continue,
            };
            assert_eq!(parsed, Some(id), "{} 的目录名反推不回自己", id.as_str());
        }
    }

    #[test]
    fn quant_toggle_round_trips() {
        for id in ModelId::all() {
            let base = id.asr_base();
            assert_eq!(base.with_quant(false), base, "{}", id.as_str());
            if id.kind() != ModelKind::Asr {
                assert_eq!(base, id, "非 ASR 模型没有量化版");
                continue;
            }
            if id.is_quantized() {
                assert_eq!(id.with_quant(true), id);
            }
            assert_eq!(base.with_quant(true).asr_base(), base);
        }
    }

    #[test]
    fn list_constants_stay_in_sync_with_the_registry() {
        let asr: std::collections::HashSet<_> = ModelId::of_kind(ModelKind::Asr).collect();
        let base_only: std::collections::HashSet<_> = asr
            .iter()
            .copied()
            .filter(|id| !id.is_quantized())
            .collect();
        assert_eq!(
            ModelId::ASR_CHOICES
                .into_iter()
                .collect::<std::collections::HashSet<_>>(),
            base_only,
            "ASR_CHOICES 必须与注册表同集合：加尺寸后忘记更新它，设置屏就选不到"
        );
        assert_eq!(
            ModelId::ALIGNER_CHOICES
                .into_iter()
                .collect::<std::collections::HashSet<_>>(),
            ModelId::of_kind(ModelKind::Align).collect::<std::collections::HashSet<_>>(),
            "ALIGNER_CHOICES 必须与注册表同集合"
        );
        assert_eq!(
            ModelId::of_kind(ModelKind::Hotword).collect::<Vec<_>>(),
            vec![ModelId::SenseVoiceSmall]
        );
        assert_eq!(ModelId::all().count(), MODELS.len());
    }
}

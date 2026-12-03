use crate::lang::{
    ALL_LANGUAGES, FLUID_LANGUAGE_IDS, LANG_AUTO, QWEN_ALIGN_LANGUAGE_IDS, QWEN_ASR_LANGUAGE_IDS,
    SENSEVOICE_LANGUAGE_IDS, is_auto_language, to_lang_key,
};

pub const QWEN3_ASR_06B: &str = "Qwen3-ASR-0.6B-hf";
pub const QWEN3_ASR_17B: &str = "Qwen3-ASR-1.7B-hf";

pub const QWEN3_ASR_06B_INT8: &str = "Qwen3-ASR-0.6B-int8";
pub const QWEN3_ASR_17B_INT8: &str = "Qwen3-ASR-1.7B-int8";

pub const QWEN_ALIGN_ULTRA: &str = "Qwen3-ForcedAligner-Ultra";

pub const QWEN_ALIGN_LEGACY: &str = "Qwen3-ForcedAligner-0.6B-hf";

pub const OMNI_ASR_CTC_300M: &str = "omniASR-CTC-300M-v2-hf";

pub const SENSEVOICE_SMALL: &str = "SenseVoiceSmall";

/// Fluid Speech Pro：ModelScope 上的单文件 `.nemo` 权重（24 层 Conformer + TDT）。
pub const FLUID_SPEECH_PRO: &str = "fluid-speech-pro";

/// 一个模型认识的语种集合：要么逐条列（也拦住表外语言），要么追随注册表全表。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LanguageSet {
    Listed(&'static [&'static str]),
    AllKnown,
}

impl LanguageSet {
    /// 单看语种集合（不含 auto）。`auto` 由 `LanguageCapability::auto_detect` 决定。
    pub fn contains(&self, lang_id: &str) -> bool {
        let key = to_lang_key(lang_id);
        match self {
            Self::Listed(ids) => ids.contains(&key.as_str()),
            Self::AllKnown => ALL_LANGUAGES.iter().any(|l| l.id == key),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LanguageCapability {
    pub supported: LanguageSet,

    pub auto_detect: bool,

    /// 这个模型会不会在每段结果里自报检测到的语种。下游对齐模型要一个语种提示
    /// 才能把中日文切对（`Qwen3-ForcedAligner-Ultra`），只有自报的模型才能替它补上。
    /// 与 `auto_detect` 是两件事：Fluid 能自动识别但不回报语言名。
    pub reports_language: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotwordCapability {
    None,
    /// 热词靠 SenseVoice 粗转写召回，只覆盖列出的这些语言。
    SenseVoicePrompt(&'static [&'static str]),
}

impl HotwordCapability {
    /// 这个模型在这种语言下能接热词吗。
    pub fn supports(&self, raw: &str) -> bool {
        match self {
            Self::None => false,
            Self::SenseVoicePrompt(langs) => langs.contains(&to_lang_key(raw).as_str()),
        }
    }

    /// 要跑热词，得先有 SenseVoice 权重吗（原生支持热词的模型不需要）。
    pub fn needs_sensevoice(&self, raw: &str) -> bool {
        matches!(self, Self::SenseVoicePrompt(_)) && self.supports(raw)
    }
}

/// 模型的能力声明。判断「能不能出时间轴 / 能不能接热词 / 要哪种语种」只读这里。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelCapabilities {
    pub languages: LanguageCapability,
    pub native_timestamps: bool,
    pub hotwords: HotwordCapability,
    pub clean_mode: bool,
    pub batch_decode: bool,
    pub strips_punctuation: bool,
}

/// 某对模型（或单个模型）实际可用的语种。顺序永远是 `ALL_LANGUAGES` 的顺序。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvailableLanguages {
    pub ids: Vec<&'static str>,
    pub supports_auto: bool,
}

impl LanguageCapability {
    pub fn available(&self) -> AvailableLanguages {
        AvailableLanguages {
            ids: ALL_LANGUAGES
                .iter()
                .map(|l| l.id)
                .filter(|id| self.supported.contains(id))
                .collect(),
            supports_auto: self.auto_detect,
        }
    }

    /// 严格交集：两边都认的语种才算数。
    ///
    /// `auto` 不是「两边都声明」那么一刀切：ASR 自己会检测、并且能把检到的语种
    /// 交给下游（`reports_language`）时，对齐模型不认 auto 也不影响。
    /// 所以这个函数**不对称**：`asr.intersect(&aligner)` 才是调用方式。
    pub fn intersect(&self, other: &LanguageCapability) -> AvailableLanguages {
        AvailableLanguages {
            ids: ALL_LANGUAGES
                .iter()
                .map(|l| l.id)
                .filter(|id| self.supported.contains(id) && other.supported.contains(id))
                .collect(),
            supports_auto: self.auto_detect && (other.auto_detect || self.reports_language),
        }
    }
}

impl AvailableLanguages {
    pub fn contains(&self, raw: &str) -> bool {
        if is_auto_language(raw) {
            return self.supports_auto;
        }
        let key = to_lang_key(raw);
        self.ids.contains(&key.as_str())
    }

    /// 该落到哪个语种：支持 auto 就先 auto，否则第一个语种，再不行按中文。
    pub fn default_language(&self) -> &'static str {
        if self.supports_auto {
            return LANG_AUTO;
        }
        self.ids.first().copied().unwrap_or("zh")
    }
}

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
    FluidSpeech,
    QwenAligner,
    CtcAligner,

    /// SenseVoiceSmall 当正式 ASR 用（逐段整段转写，替代 `SenseVoiceRough`）。
    SenseVoiceAsr,

    /// 热词粗转：同一个 SenseVoice 权重，只当热词召回的第一遍用。
    SenseVoiceRough,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModelId {
    Qwen3Asr06B,
    Qwen3Asr17B,
    Qwen3Asr06BInt8,
    Qwen3Asr17BInt8,
    FluidSpeechPro,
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
            Self::FluidSpeechPro => FLUID_SPEECH_PRO,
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
        self.capabilities().strips_punctuation
    }

    /// 能力声明：所有能力判断的唯一出处。
    pub fn capabilities(self) -> &'static ModelCapabilities {
        &spec(self).capabilities
    }

    /// 这个尺寸有量化版可切（量化版自身也算：它指回同一个尺寸）。
    pub fn has_quantized(self) -> bool {
        let base = self.asr_base();
        MODELS.iter().any(|spec| spec.base == Some(base))
    }

    /// 模型自带时间轴（不再需要外挂对齐模型）。
    pub fn has_native_timestamps(self) -> bool {
        self.capabilities().native_timestamps
    }

    pub fn supports_hotwords(self, lang: &str) -> bool {
        self.capabilities().hotwords.supports(lang)
    }

    /// 跑热词是否得先有 SenseVoice 权重。
    pub fn needs_sensevoice(self, lang: &str) -> bool {
        self.capabilities().hotwords.needs_sensevoice(lang)
    }

    pub fn supports_clean_mode(self) -> bool {
        self.capabilities().clean_mode
    }

    pub fn supports_batch_decode(self) -> bool {
        self.capabilities().batch_decode
    }

    /// 认这种语言吗：`auto` 看 `auto_detect`，其它看语种集合。
    pub fn supports_language(self, lang: &str) -> bool {
        let cap = self.capabilities().languages;
        if is_auto_language(lang) {
            cap.auto_detect
        } else {
            cap.supported.contains(lang)
        }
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
    pub const ASR_CHOICES: [ModelId; 4] = [
        ModelId::Qwen3Asr06B,
        ModelId::Qwen3Asr17B,
        ModelId::FluidSpeechPro,
        ModelId::SenseVoiceSmall,
    ];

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
    /// 能力声明：语种 / 时间轴 / 热词 / 清洗 / 批解码 / 剥标点。
    pub capabilities: ModelCapabilities,
    files: fn() -> Vec<CatalogFile>,
}

const fn label(zh: &'static str, en: &'static str) -> crate::i18n::Str {
    crate::i18n::Str::new(zh, en)
}

// Qwen3-ASR 的四个尺寸（两个规模 × 原版/量化）能力完全相同，只是权重不同。
// 30 种语种，开着原生自动识别：不给 `language` 时它自己检测，并把检到的语种
// 写进 `TranscribeResult::language`——下游对齐模型靠这一点拿到逐段语种提示。
const QWEN_ASR_CAPS: ModelCapabilities = ModelCapabilities {
    languages: LanguageCapability {
        supported: LanguageSet::Listed(QWEN_ASR_LANGUAGE_IDS),
        auto_detect: true,
        reports_language: true,
    },
    native_timestamps: false,
    hotwords: HotwordCapability::SenseVoicePrompt(&["zh"]),
    clean_mode: false,
    batch_decode: true,
    strips_punctuation: false,
};

const QWEN_ALIGN_CAPS: ModelCapabilities = ModelCapabilities {
    languages: LanguageCapability {
        supported: LanguageSet::Listed(QWEN_ALIGN_LANGUAGE_IDS),
        auto_detect: false,
        reports_language: false,
    },
    native_timestamps: false,
    hotwords: HotwordCapability::None,
    clean_mode: false,
    batch_decode: false,
    strips_punctuation: true,
};

const CTC_CAPS: ModelCapabilities = ModelCapabilities {
    languages: LanguageCapability {
        supported: LanguageSet::AllKnown,
        auto_detect: true,
        reports_language: false,
    },
    native_timestamps: false,
    hotwords: HotwordCapability::None,
    clean_mode: false,
    batch_decode: false,
    strips_punctuation: false,
};

const SENSEVOICE_CAPS: ModelCapabilities = ModelCapabilities {
    languages: LanguageCapability {
        supported: LanguageSet::Listed(SENSEVOICE_LANGUAGE_IDS),
        auto_detect: false,
        reports_language: false,
    },
    native_timestamps: false,
    hotwords: HotwordCapability::None,
    clean_mode: false,
    batch_decode: false,
    strips_punctuation: false,
};

/// Fluid Speech Pro 认识 25 种欧洲语言并能自报时间轴；它没有量化版、
/// 不能批解码，也没有热词召回（热词只服务 Qwen 的中文提示）。
/// 它自己会检测语种，但**不回报**语言名，所以搭 ForcedAligner Ultra 时
/// 只能退到那 11 种里的欧洲部分，也拿不到 auto。
const FLUID_SPEECH_CAPS: ModelCapabilities = ModelCapabilities {
    languages: LanguageCapability {
        supported: LanguageSet::Listed(FLUID_LANGUAGE_IDS),
        auto_detect: true,
        reports_language: false,
    },
    native_timestamps: true,
    hotwords: HotwordCapability::None,
    clean_mode: true,
    batch_decode: false,
    strips_punctuation: false,
};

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
        capabilities: QWEN_ASR_CAPS,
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
        capabilities: QWEN_ASR_CAPS,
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
        capabilities: QWEN_ASR_CAPS,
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
        capabilities: QWEN_ASR_CAPS,
        files: qwen3_asr_17b_int8_files,
    },
    ModelSpec {
        id: ModelId::FluidSpeechPro,
        canonical: FLUID_SPEECH_PRO,
        legacy_names: &[],
        kind: ModelKind::Asr,
        adapter: AdapterKind::FluidSpeech,
        base: None,
        owner: "FluidVoice-Labs",
        repo: "fluid-speech-pro",
        label: label("Fluid Speech Pro", "Fluid Speech Pro"),
        short_label: "Fluid Pro",
        capabilities: FLUID_SPEECH_CAPS,
        files: fluid_speech_pro_files,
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
        capabilities: QWEN_ALIGN_CAPS,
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
        capabilities: CTC_CAPS,
        files: omni_asr_ctc_300m_files,
    },
    ModelSpec {
        id: ModelId::SenseVoiceSmall,
        canonical: SENSEVOICE_SMALL,
        legacy_names: &[],
        // 同一个权重两用：既能当正式 ASR 逐段转写，也是 Qwen 中文热词的粗转模型
        // （粗转走 `AdapterKind::SenseVoiceRough`，按 id 直接引用，不看这里的 kind）。
        kind: ModelKind::Asr,
        adapter: AdapterKind::SenseVoiceAsr,
        base: None,
        owner: "iic",
        repo: SENSEVOICE_SMALL,
        label: label("SenseVoice", "SenseVoice"),
        short_label: "SenseVoice",
        capabilities: SENSEVOICE_CAPS,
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

/// 一次任务实际可选的语种：ASR 与（需要时）外挂对齐模型的交集。
pub fn available_languages_for(
    asr: ModelId,
    aligner: ModelId,
    needs_external_aligner: bool,
) -> AvailableLanguages {
    let asr_langs = asr.capabilities().languages;
    if needs_external_aligner {
        asr_langs.intersect(&aligner.capabilities().languages)
    } else {
        asr_langs.available()
    }
}

/// 文稿匹配只经过对齐模型，语种边界也跟着它。
pub fn available_languages_for_transcript(aligner: ModelId) -> AvailableLanguages {
    aligner.capabilities().languages.available()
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

fn fluid_speech_pro_files() -> Vec<CatalogFile> {
    // 单文件权重：NeMo 把模型、tokenizer、词表、流体清洗适配器都装在这一个 zip 里。
    const REV: &str = "9d3932d2d6c980c9fc915eea5659910d74950b82";
    vec![CatalogFile {
        file_name: "fluid-speech-pro.nemo",
        size: 2_628_075_520,
        sha256: "f3e377b792ae5a52a3c071adb7eba5504306f2f4bdcf933ae9da2cbcab6f0449",
        revision: REV,
    }]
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
    fn sensevoice_small_is_a_selectable_asr() {
        let id = ModelId::SenseVoiceSmall;
        assert_eq!(id.kind(), ModelKind::Asr);
        assert_eq!(id.adapter(), AdapterKind::SenseVoiceAsr);
        assert_eq!(ModelId::try_parse_asr(SENSEVOICE_SMALL), Some(id));
        assert!(
            ModelId::ASR_CHOICES.contains(&id),
            "转正后必须能在设置屏选中"
        );
        assert_eq!(
            ModelId::try_from_asr_dir(&std::path::Path::new("m").join(SENSEVOICE_SMALL)),
            Some(id),
            "安装目录名（models/SenseVoiceSmall）要能反推回自己"
        );
        // 两用同一份权重：目录清单就是热词粗转用到的那四件件，不另存一份。
        assert_eq!(
            model_definition(id).required_files,
            [
                "model.pt",
                "chn_jpn_yue_eng_ko_spectok.bpe.model",
                "am.mvn",
                "tokens.json"
            ]
        );
        assert!(id.supports_language("zh") && id.supports_language("yue"));
        assert!(
            !id.supports_language("auto"),
            "SenseVoice 不做语种自动检测，语种由设置里选"
        );
        assert!(!id.has_native_timestamps(), "时间轴仍由外挂对齐模型出");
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
        assert_eq!(MODELS.len(), 8);
        let kinds: Vec<ModelKind> = MODELS.iter().map(|row| row.kind).collect();
        assert_eq!(
            kinds.iter().filter(|k| **k == ModelKind::Asr).count(),
            6,
            "四个 Qwen 尺寸 + Fluid Speech Pro + SenseVoiceSmall"
        );
        assert_eq!(kinds.iter().filter(|k| **k == ModelKind::Align).count(), 2);
        assert_eq!(
            kinds.iter().filter(|k| **k == ModelKind::Hotword).count(),
            0,
            "SenseVoiceSmall 转做 ASR 后，没有模型再挂在 Hotword 这个 kind 下"
        );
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
                ModelKind::Asr => assert!(matches!(
                    row.adapter,
                    AdapterKind::QwenAsr | AdapterKind::FluidSpeech | AdapterKind::SenseVoiceAsr
                )),
                // 没有模型再挂 Hotword：SenseVoice 的粗转是同一个权重的第二种用法，
                // 按 `ModelId::SenseVoiceSmall` 直接引用（见注册表那一行的注释）。
                ModelKind::Hotword => {}
                ModelKind::Align => assert!(matches!(
                    row.adapter,
                    AdapterKind::QwenAligner | AdapterKind::CtcAligner
                )),
            }
            // 剥标点是 Qwen 强制对齐的专属行为，别的模型一律不剥。
            assert_eq!(
                row.capabilities.strips_punctuation,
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
            // 每个 kind 都有自己的反推函数；Hotword 不再挂模型，分支留着只为穷尽。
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
            ModelId::of_kind(ModelKind::Hotword).count(),
            0,
            "SenseVoiceSmall 当 ASR 之后，Hotword 不再挂任何模型"
        );
        assert!(
            ModelId::ASR_CHOICES.contains(&ModelId::SenseVoiceSmall),
            "SenseVoiceSmall 必须在设置屏可选，否则它只存在在注册表里"
        );
        assert_eq!(ModelId::all().count(), MODELS.len());
    }

    fn qwen_asr() -> LanguageCapability {
        ModelId::Qwen3Asr06B.capabilities().languages
    }

    fn sensevoice() -> LanguageCapability {
        ModelId::SenseVoiceSmall.capabilities().languages
    }

    fn ctc() -> LanguageCapability {
        ModelId::OmniAsrCtc300M.capabilities().languages
    }

    #[test]
    fn listed_intersect_listed_keeps_only_the_shared_ids_in_registry_order() {
        let shared = qwen_asr().intersect(&sensevoice());
        // QWEN 里 zh/en/yue/ja/ko 都在 SenseVoice 名单里，顺序跟 ALL_LANGUAGES 走。
        assert_eq!(shared.ids, ["zh", "en", "yue", "ja", "ko"]);
        assert!(
            shared.supports_auto,
            "Qwen ASR 自报检测语种，下游认不认 auto 都不影响"
        );

        let none = LanguageCapability {
            supported: LanguageSet::Listed(&["zh"]),
            auto_detect: false,
            reports_language: false,
        }
        .intersect(&LanguageCapability {
            supported: LanguageSet::Listed(&["ja"]),
            auto_detect: false,
            reports_language: false,
        });
        assert!(none.ids.is_empty(), "没有交集就是空的，不得退回全集");
        assert_eq!(none.default_language(), "zh", "空集的兵底语种仍是中文");
        assert!(!none.contains("zh"));
    }

    #[test]
    fn listed_intersect_all_known_is_the_listed_set() {
        let listed = LanguageCapability {
            supported: LanguageSet::Listed(&["nl", "ja"]),
            auto_detect: false,
            reports_language: false,
        };
        let all = LanguageCapability {
            supported: LanguageSet::AllKnown,
            auto_detect: true,
            reports_language: false,
        };

        let both = listed.intersect(&all);
        assert_eq!(both.ids, ["ja", "nl"], "结果按注册表顺序（ja 在 nl 前）");
        assert_eq!(both, all.intersect(&listed), "两边都不自报时，交集对称");
        assert!(
            !both.supports_auto,
            "auto 要 ASR 自己声明（这里 ASR 没声明）"
        );

        // AllKnown 必须真的追随注册表：表外语言不算数。
        assert!(all.supported.contains("ja"));
        assert!(all.supported.contains("sl"));
        assert!(!all.supported.contains("xx"));
        assert!(!all.supported.contains(crate::lang::LANG_AUTO));
    }

    #[test]
    fn intersect_derives_auto_from_the_asr_side() {
        let reports = LanguageCapability {
            supported: LanguageSet::Listed(&["en"]),
            auto_detect: true,
            reports_language: true,
        };
        let silent = LanguageCapability {
            supported: LanguageSet::AllKnown,
            auto_detect: true,
            reports_language: false,
        };
        let deaf = LanguageCapability {
            supported: LanguageSet::Listed(&["en"]),
            auto_detect: false,
            reports_language: false,
        };

        // 下游自己认 auto，留着。
        assert!(silent.intersect(&silent).supports_auto);
        // 下游不认 auto，但 ASR 自报语种，仍然留着。
        assert!(reports.intersect(&deaf).supports_auto);
        // ASR 自己不认 auto：一律没有。
        assert!(!deaf.intersect(&silent).supports_auto);
        assert!(!deaf.intersect(&reports).supports_auto);

        let qwen = qwen_asr().available();
        assert_eq!(qwen.ids, crate::lang::QWEN_ASR_LANGUAGE_IDS);
        assert!(qwen.contains("auto"), "Qwen3-ASR 自己会检测语种");
        assert_eq!(qwen.default_language(), crate::lang::LANG_AUTO);

        let everything = ctc().available();
        assert_eq!(everything.ids.len(), crate::lang::ALL_LANGUAGES.len());
        assert!(everything.contains("auto"));
        assert_eq!(everything.default_language(), crate::lang::LANG_AUTO);
    }

    #[test]
    fn available_languages_accepts_names_codes_and_auto() {
        let qwen = qwen_asr().available();
        assert!(qwen.contains("zh"));
        assert!(qwen.contains("Chinese"));
        assert!(qwen.contains("ja-JP"));

        let ctc = ctc().available();
        assert!(ctc.contains("nl"));
        assert!(ctc.contains("Dutch"));
        assert!(ctc.contains("auto"));
        assert!(ctc.contains("arabic"), "ar 现在在注册表里");
    }

    #[test]
    fn hotword_capability_says_who_pays_for_the_rough_model() {
        let qwen = ModelId::Qwen3Asr06B.capabilities().hotwords;
        assert!(qwen.supports("zh"));
        assert!(qwen.supports("Chinese"));
        assert!(qwen.supports("zh-CN"));
        assert!(qwen.needs_sensevoice("zh"), "中文热词靠 SenseVoice 粗转写");
        for lang in ["en", "ja", "nl", "auto"] {
            assert!(!qwen.supports(lang), "{lang}");
            assert!(!qwen.needs_sensevoice(lang), "{lang}");
        }

        for id in [
            ModelId::QwenAlignUltra,
            ModelId::OmniAsrCtc300M,
            ModelId::SenseVoiceSmall,
            ModelId::FluidSpeechPro,
        ] {
            let caps = id.capabilities().hotwords;
            assert_eq!(caps, HotwordCapability::None);
            assert!(!caps.supports("zh"), "{id:?}");
            assert!(!caps.needs_sensevoice("zh"), "{id:?}");
        }
    }

    #[test]
    fn has_quantized_points_at_the_sizes_with_an_int8_variant() {
        assert!(ModelId::Qwen3Asr06B.has_quantized());
        assert!(ModelId::Qwen3Asr17B.has_quantized());
        assert!(
            ModelId::Qwen3Asr06BInt8.has_quantized(),
            "量化版跟随同一尺寸"
        );
        assert!(!ModelId::QwenAlignUltra.has_quantized());
        assert!(!ModelId::OmniAsrCtc300M.has_quantized());
        assert!(!ModelId::SenseVoiceSmall.has_quantized());

        // 与 `with_quant` 的落地一致：声明有量化版就必须真能切过去。
        for id in ModelId::of_kind(ModelKind::Asr) {
            let base = id.asr_base();
            assert_eq!(base.has_quantized(), base.with_quant(true) != base);
        }
    }

    #[test]
    fn available_languages_for_follows_whether_an_aligner_is_involved() {
        let pair = available_languages_for(ModelId::Qwen3Asr06B, ModelId::QwenAlignUltra, true);
        assert_eq!(pair.ids, crate::lang::QWEN_ALIGN_LANGUAGE_IDS);
        assert!(
            pair.supports_auto,
            "Qwen ASR 会自报检测到的语种，交给 ForcedAligner Ultra"
        );

        // 不需要外挂对齐时只剩 ASR 自己的边界。
        let alone = available_languages_for(ModelId::Qwen3Asr06B, ModelId::OmniAsrCtc300M, false);
        assert_eq!(alone.ids, crate::lang::QWEN_ASR_LANGUAGE_IDS);
        assert!(alone.supports_auto);

        // CTC 作 ASR（将来会用到）：AllKnown + auto。
        let ctc_asr =
            available_languages_for(ModelId::OmniAsrCtc300M, ModelId::QwenAlignUltra, true);
        assert_eq!(ctc_asr.ids, crate::lang::QWEN_ALIGN_LANGUAGE_IDS);
        assert!(
            !ctc_asr.supports_auto,
            "CTC 不回报检测语种，交给 Qwen 打轴就没有 auto 了"
        );

        let ctc_only =
            available_languages_for(ModelId::OmniAsrCtc300M, ModelId::OmniAsrCtc300M, false);
        assert_eq!(ctc_only.ids.len(), crate::lang::ALL_LANGUAGES.len());
        assert!(ctc_only.supports_auto);

        let transcript = available_languages_for_transcript(ModelId::OmniAsrCtc300M);
        assert!(transcript.supports_auto);
        assert_eq!(
            transcript.ids.len(),
            crate::lang::ALL_LANGUAGES.len(),
            "CTC 打轴时日文稿匹配可选的语种就是注册表全表"
        );
        assert_eq!(
            available_languages_for_transcript(ModelId::QwenAlignUltra).ids,
            crate::lang::QWEN_ALIGN_LANGUAGE_IDS
        );
        assert!(
            !available_languages_for_transcript(ModelId::QwenAlignUltra).supports_auto,
            "文稿匹配不跑 ASR，没人给它检测语种"
        );
    }

    /// 五种组合是用户能直接感到差异的那几条，全部从能力声明推出，没有一条
    /// `if model == …` 的特例。任何一条变了就说明能力表或交集规则被改坏了。
    #[test]
    fn every_asr_aligner_pair_derives_its_language_boundary() {
        // Qwen3-ASR + ForcedAligner Ultra：11 种，但 auto 在（逐段交接语种）。
        let qwen_align =
            available_languages_for(ModelId::Qwen3Asr06B, ModelId::QwenAlignUltra, true);
        assert_eq!(qwen_align.ids, crate::lang::QWEN_ALIGN_LANGUAGE_IDS);
        assert!(qwen_align.supports_auto);

        // Qwen3-ASR + omniASR-CTC：30 种 + auto。
        let qwen_ctc = available_languages_for(ModelId::Qwen3Asr06B, ModelId::OmniAsrCtc300M, true);
        assert_eq!(qwen_ctc.ids, crate::lang::QWEN_ASR_LANGUAGE_IDS);
        assert!(qwen_ctc.supports_auto);

        // Qwen3-ASR + 纯 TXT：同上，只是不经对齐模型。
        let qwen_txt =
            available_languages_for(ModelId::Qwen3Asr06B, ModelId::QwenAlignUltra, false);
        assert_eq!(qwen_txt.ids, crate::lang::QWEN_ASR_LANGUAGE_IDS);
        assert!(qwen_txt.supports_auto);

        // Fluid 自带时间轴：25 种 + auto。
        let fluid_native =
            available_languages_for(ModelId::FluidSpeechPro, ModelId::QwenAlignUltra, false);
        assert_eq!(fluid_native.ids, crate::lang::FLUID_LANGUAGE_IDS);
        assert!(fluid_native.supports_auto);

        // Fluid 关掉自带时间轴 + CTC：25 种 + auto（CTC 自己认 auto）。
        let fluid_ctc =
            available_languages_for(ModelId::FluidSpeechPro, ModelId::OmniAsrCtc300M, true);
        assert_eq!(fluid_ctc.ids, crate::lang::FLUID_LANGUAGE_IDS);
        assert!(fluid_ctc.supports_auto);

        // Fluid 关掉自带时间轴 + ForcedAligner Ultra：只剩 7 种欧语，**没有** auto。
        // Fluid 拿不出检测到的语言名，不能替对齐模型补语种提示。
        let fluid_align =
            available_languages_for(ModelId::FluidSpeechPro, ModelId::QwenAlignUltra, true);
        assert_eq!(fluid_align.ids, ["en", "fr", "de", "it", "es", "pt", "ru"]);
        assert!(!fluid_align.supports_auto);
    }

    #[test]
    fn fluid_speech_pro_row_pins_modelscope_facts() {
        let def = model_definition(ModelId::FluidSpeechPro);
        assert_eq!(def.required_files, ["fluid-speech-pro.nemo"]);
        assert_eq!(def.download_files.len(), 1, "单文件权重，不多不少");
        let file = &def.download_files[0];
        assert_eq!(
            file.url,
            concat!(
                "https://modelscope.cn/models/FluidVoice-Labs/fluid-speech-pro/resolve/",
                "9d3932d2d6c980c9fc915eea5659910d74950b82/fluid-speech-pro.nemo"
            )
        );
        assert_eq!(file.expected_size, 2_628_075_520);
        assert_eq!(
            file.sha256,
            "f3e377b792ae5a52a3c071adb7eba5504306f2f4bdcf933ae9da2cbcab6f0449"
        );
        assert_eq!(model_total_bytes(ModelId::FluidSpeechPro), 2_628_075_520);
    }

    #[test]
    fn fluid_speech_pro_declares_native_timestamps_and_clean_mode() {
        let id = ModelId::FluidSpeechPro;
        assert_eq!(id.kind(), ModelKind::Asr);
        assert_eq!(id.adapter(), AdapterKind::FluidSpeech);
        assert!(id.has_native_timestamps(), "自带词级时间轴");
        assert!(id.supports_clean_mode(), "带清洗适配器");
        assert!(!id.supports_batch_decode(), "一次只能解一段");
        assert!(!id.has_quantized(), "没有 int8 版");
        assert_eq!(id.with_quant(true), id);
        assert!(!id.strips_punctuation(), "ASR 交出的文本要保留标点");
        for lang in ["zh", "en", "nl", "auto"] {
            assert!(!id.supports_hotwords(lang), "{lang}");
            assert!(!id.needs_sensevoice(lang), "{lang}");
        }
        assert_eq!(id.short_label(), "Fluid Pro");
    }

    #[test]
    fn fluid_speech_pro_available_languages_follow_the_aligner_pairing() {
        // 用原生时间轴：只看 ASR 自己，25 种欧洲语言 + auto。
        let native =
            available_languages_for(ModelId::FluidSpeechPro, ModelId::QwenAlignUltra, false);
        assert_eq!(native.ids, crate::lang::FLUID_LANGUAGE_IDS);
        assert_eq!(native.ids.len(), 25);
        assert!(native.supports_auto, "Fluid 能自动识别语种");

        // 外挂 Qwen 对齐器：只剩双方都认的 7 种，auto 也不保。
        let paired =
            available_languages_for(ModelId::FluidSpeechPro, ModelId::QwenAlignUltra, true);
        assert_eq!(paired.ids, ["en", "fr", "de", "it", "es", "pt", "ru"]);
        assert!(!paired.supports_auto, "Qwen 对齐器不认 auto");

        // 生 CTC 对齐器：AllKnown，交集就是 Fluid 自己的 25 种，auto 保留。
        let ctc_paired =
            available_languages_for(ModelId::FluidSpeechPro, ModelId::OmniAsrCtc300M, true);
        assert_eq!(ctc_paired, native);
        assert!(ctc_paired.supports_auto);
    }

    #[test]
    fn every_registered_model_publishes_a_complete_capability_row() {
        for id in ModelId::all() {
            let caps = id.capabilities();
            assert!(!caps.languages.available().ids.is_empty(), "{id:?}");
            // 剥标点只应出现在对齐模型上；ASR 交出的文本要保留标点。
            assert_eq!(
                caps.strips_punctuation,
                id.kind() == ModelKind::Align && id.adapter() == AdapterKind::QwenAligner,
                "{id:?}"
            );
            assert_eq!(id.strips_punctuation(), caps.strips_punctuation);
            // 热词通道只挂在 Qwen ASR 上（它靠 SenseVoice 粗转写召回）；Fluid
            // Speech Pro 的 TDT 解码器不收提示，热词同样是 None。
            assert_eq!(
                caps.hotwords != HotwordCapability::None,
                id.adapter() == AdapterKind::QwenAsr,
                "{id:?} 的热词声明不对"
            );
            assert_eq!(id.has_native_timestamps(), caps.native_timestamps);
            assert_eq!(id.supports_batch_decode(), caps.batch_decode);
            assert_eq!(id.supports_clean_mode(), caps.clean_mode);
        }
    }
}

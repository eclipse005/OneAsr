use crate::lang::{
    ALL_LANGUAGES, COHERE_LANGUAGE_IDS, FLUID_LANGUAGE_IDS, LANG_AUTO, QWEN_ALIGN_LANGUAGE_IDS,
    QWEN_ASR_LANGUAGE_IDS, SENSEVOICE_LANGUAGE_IDS, is_auto_language, to_lang_key,
};

pub const QWEN3_ASR_06B: &str = "Qwen3-ASR-0.6B-hf";
pub const QWEN3_ASR_17B: &str = "Qwen3-ASR-1.7B-hf";

pub const QWEN3_ASR_06B_INT8: &str = "Qwen3-ASR-0.6B-int8";
pub const QWEN3_ASR_17B_INT8: &str = "Qwen3-ASR-1.7B-int8";

pub const QWEN_ALIGN_ULTRA: &str = "Qwen3-ForcedAligner-Ultra";

pub const QWEN_ALIGN_LEGACY: &str = "Qwen3-ForcedAligner-0.6B-hf";

pub const OMNI_ASR_CTC_300M: &str = "omniASR-CTC-300M-v2-hf";

pub const SENSEVOICE_SMALL: &str = "SenseVoiceSmall";

pub const FLUID_SPEECH_PRO: &str = "fluid-speech-pro";

pub const COHERE_TRANSCRIBE_NANO: &str = "cohere-transcribe-2.0-nano";
pub const COHERE_TRANSCRIBE_NANO_INT8: &str = "cohere-transcribe-2.0-nano-int8";

pub const COHERE_TRANSCRIBE_2B: &str = "cohere-transcribe-2.0";
pub const COHERE_TRANSCRIBE_2B_INT8: &str = "cohere-transcribe-2.0-int8";
const COHERE_TRANSCRIBE_QUANT_REPO: &str = "cohere-transcribe-2.0-quant";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LanguageSet {
    Listed(&'static [&'static str]),
    AllKnown,
}

impl LanguageSet {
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

    pub reports_language: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotwordCapability {
    None,
    SenseVoicePrompt(&'static [&'static str]),
}

impl HotwordCapability {
    pub fn supports(&self, raw: &str) -> bool {
        match self {
            Self::None => false,
            Self::SenseVoicePrompt(langs) => langs.contains(&to_lang_key(raw).as_str()),
        }
    }

    pub fn needs_sensevoice(&self, raw: &str) -> bool {
        matches!(self, Self::SenseVoicePrompt(_)) && self.supports(raw)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelCapabilities {
    pub languages: LanguageCapability,
    pub native_timestamps: bool,
    pub hotwords: HotwordCapability,
    pub clean_mode: bool,
    pub batch_decode: bool,
    pub strips_punctuation: bool,
}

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdapterKind {
    QwenAsr,
    FluidSpeech,
    CohereTranscribe,
    QwenAligner,
    CtcAligner,

    SenseVoiceAsr,

    SenseVoiceRough,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ModelId {
    Qwen3Asr06B,
    Qwen3Asr17B,
    Qwen3Asr06BInt8,
    Qwen3Asr17BInt8,
    FluidSpeechPro,
    CohereTranscribeNano,
    CohereTranscribeNanoInt8,
    CohereTranscribe2B,
    CohereTranscribe2BInt8,
    QwenAlignUltra,
    OmniAsrCtc300M,

    SenseVoiceSmall,
}

impl ModelId {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Qwen3Asr06B => QWEN3_ASR_06B,
            Self::Qwen3Asr17B => QWEN3_ASR_17B,
            Self::Qwen3Asr06BInt8 => QWEN3_ASR_06B_INT8,
            Self::Qwen3Asr17BInt8 => QWEN3_ASR_17B_INT8,
            Self::FluidSpeechPro => FLUID_SPEECH_PRO,
            Self::CohereTranscribeNano => COHERE_TRANSCRIBE_NANO,
            Self::CohereTranscribeNanoInt8 => COHERE_TRANSCRIBE_NANO_INT8,
            Self::CohereTranscribe2B => COHERE_TRANSCRIBE_2B,
            Self::CohereTranscribe2BInt8 => COHERE_TRANSCRIBE_2B_INT8,
            Self::QwenAlignUltra => QWEN_ALIGN_ULTRA,
            Self::OmniAsrCtc300M => OMNI_ASR_CTC_300M,
            Self::SenseVoiceSmall => SENSEVOICE_SMALL,
        }
    }

    pub fn adapter(self) -> AdapterKind {
        spec(self).adapter
    }

    pub fn strips_punctuation(self) -> bool {
        self.capabilities().strips_punctuation
    }

    pub fn capabilities(self) -> &'static ModelCapabilities {
        &spec(self).capabilities
    }

    /// 这张卡有没有另一个规格（同一张卡上的切换项，如 int8 / Nano）。
    pub fn has_variant(self) -> bool {
        let base = self.asr_base();
        MODELS.iter().any(|spec| spec.base == Some(base))
    }

    pub fn has_native_timestamps(self) -> bool {
        self.capabilities().native_timestamps
    }

    pub fn supports_hotwords(self, lang: &str) -> bool {
        self.capabilities().hotwords.supports(lang)
    }

    pub fn needs_sensevoice(self, lang: &str) -> bool {
        self.capabilities().hotwords.needs_sensevoice(lang)
    }

    pub fn supports_clean_mode(self) -> bool {
        self.capabilities().clean_mode
    }

    pub fn supports_batch_decode(self) -> bool {
        self.capabilities().batch_decode
    }

    pub fn supports_language(self, lang: &str) -> bool {
        let cap = self.capabilities().languages;
        if is_auto_language(lang) {
            cap.auto_detect
        } else {
            cap.supported.contains(lang)
        }
    }

    /// 这个模型自带的分段时长（秒）。`None` = 沿用用户设的全局分段时长。
    pub fn chunk_target_sec(self) -> Option<u32> {
        spec(self).chunk_target_sec
    }

    /// 这个模型登记的角色。一个模型可以同时是 ASR 和对齐器（两个位置都出现它）。
    pub fn roles(self) -> &'static [ModelKind] {
        spec(self).roles
    }

    pub fn has_role(self, kind: ModelKind) -> bool {
        self.roles().contains(&kind)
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

    /// 这个 id 是不是「同一张卡的另一个规格」（int8 / Nano）。
    pub fn is_variant(self) -> bool {
        spec(self).base.is_some()
    }

    /// 规格的标签（卡片上的切换项名，如 int8 / Nano）。基础规格没有。
    pub fn variant_tag(self) -> Option<&'static str> {
        spec(self).variant_tag
    }

    /// 这张卡的另一个规格。一张卡目前最多一个变体。
    pub fn variant(self) -> Option<ModelId> {
        let base = self.asr_base();
        MODELS
            .iter()
            .find(|spec| spec.base == Some(base))
            .map(|spec| spec.id)
    }

    /// 切到这张卡的另一个规格（`on = false` 回到基础规格）。
    pub fn with_variant(self, on: bool) -> ModelId {
        let base = self.asr_base();
        if !on {
            return base;
        }
        self.variant().unwrap_or(base)
    }

    pub fn all() -> impl Iterator<Item = ModelId> {
        MODELS.iter().map(|spec| spec.id)
    }

    pub fn of_kind(kind: ModelKind) -> impl Iterator<Item = ModelId> {
        ModelId::all().filter(move |id| id.has_role(kind))
    }

    /// 设置屏里的 ASR 卡：带 ASR 角色的基础模型（int8 / Nano 这类规格是同一张卡上的开关）。
    pub fn asr_choices() -> Vec<ModelId> {
        Self::of_kind(ModelKind::Asr)
            .filter(|id| !id.is_variant())
            .collect()
    }

    /// 时间轴模型的可选项：带 Align 角色的模型。
    pub fn aligner_choices() -> Vec<ModelId> {
        Self::of_kind(ModelKind::Align).collect()
    }

    /// 默认转写模型：没有配置（或配置里写了认不出的 id）时的落点。
    /// settings 的默认函数、parse_asr 兜底、默认模型目录都只认这一处。
    pub fn default_asr() -> Self {
        Self::CohereTranscribeNano
    }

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
        Self::try_parse_asr(raw).unwrap_or(Self::default_asr())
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

pub struct ModelSpec {
    pub id: ModelId,
    pub canonical: &'static str,
    pub legacy_names: &'static [&'static str],
    pub roles: &'static [ModelKind],
    pub adapter: AdapterKind,
    pub base: Option<ModelId>,
    /// 同一张卡上另一个规格的标签（如 int8 / Nano）。基础规格没有。
    pub variant_tag: Option<&'static str>,
    pub owner: &'static str,
    pub repo: &'static str,
    /// 远端仓库子目录（如量化仓库里的 `Nano`）；`None` 表示仓库根目录。
    pub remote_subdir: Option<&'static str>,
    pub label: crate::i18n::Str,
    pub short_label: &'static str,
    pub capabilities: ModelCapabilities,
    /// 这个模型自带的分段时长（秒）。`None` = 沿用用户设的全局分段时长。
    ///
    /// 有些模型自己就能吃下很长的音频（Cohere Transcribe 2.0 内部按能量自己再切），
    /// 分段长一点能少切几次、少几次解码开销；把它们记在注册表里，
    /// 「这个模型该用多长的段」就只有一个出处。
    pub chunk_target_sec: Option<u32>,
    files: fn() -> Vec<CatalogFile>,
}

const fn label(zh: &'static str, en: &'static str) -> crate::i18n::Str {
    crate::i18n::Str::new(zh, en)
}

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

/// Cohere Transcribe 2.0：自带 10ms 词级时间轴（时间轴可以走内置，不必外挂对齐器）。
/// 没有热词接口（引擎没有 context/biasing 这一说），模型也不回报语种标签。
const COHERE_CAPS: ModelCapabilities = ModelCapabilities {
    languages: LanguageCapability {
        supported: LanguageSet::Listed(COHERE_LANGUAGE_IDS),
        auto_detect: true,
        reports_language: false,
    },
    native_timestamps: true,
    hotwords: HotwordCapability::None,
    clean_mode: true,
    // 不做批量解码。引擎有批量接口，但适配器没接：一批就是好几段音频，
    // Cohere 的段长 180 秒，N 份一起进显存并不现实。能力表必须如实写
    // false——管线会照它把批宽压回 1（asr.rs 的 width），GUI 也不再露出
    // 「批量」这一项。
    batch_decode: false,
    strips_punctuation: false,
};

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

pub const MODELS: &[ModelSpec] = &[
    ModelSpec {
        id: ModelId::CohereTranscribeNano,
        canonical: COHERE_TRANSCRIBE_NANO,
        legacy_names: &[],
        roles: &[ModelKind::Asr],
        adapter: AdapterKind::CohereTranscribe,
        base: None,
        variant_tag: None,
        owner: "CohereLabs",
        repo: COHERE_TRANSCRIBE_NANO,
        remote_subdir: None,
        label: label("Cohere Transcribe 2.0 Nano", "Cohere Transcribe 2.0 Nano"),
        short_label: "Cohere Nano",
        capabilities: COHERE_CAPS,
        // 它内部按能量自己再切长音频，外层分段可以放长：少切几次、少几次解码开销。
        chunk_target_sec: Some(180),
        files: cohere_transcribe_nano_files,
    },
    ModelSpec {
        id: ModelId::CohereTranscribeNanoInt8,
        canonical: COHERE_TRANSCRIBE_NANO_INT8,
        legacy_names: &[],
        roles: &[ModelKind::Asr],
        adapter: AdapterKind::CohereTranscribe,
        base: Some(ModelId::CohereTranscribeNano),
        variant_tag: Some("int8"),
        owner: "eclipse005",
        repo: COHERE_TRANSCRIBE_QUANT_REPO,
        remote_subdir: Some("Nano"),
        label: label(
            "Cohere Transcribe 2.0 Nano 量化",
            "Cohere Transcribe 2.0 Nano Quantized",
        ),
        short_label: "Cohere Nano Quantized",
        capabilities: COHERE_CAPS,
        chunk_target_sec: Some(180),
        files: cohere_transcribe_nano_int8_files,
    },
    ModelSpec {
        id: ModelId::CohereTranscribe2B,
        canonical: COHERE_TRANSCRIBE_2B,
        legacy_names: &[],
        roles: &[ModelKind::Asr],
        adapter: AdapterKind::CohereTranscribe,
        base: None,
        variant_tag: None,
        owner: "CohereLabs",
        repo: COHERE_TRANSCRIBE_2B,
        remote_subdir: None,
        label: label("Cohere Transcribe 2.0", "Cohere Transcribe 2.0"),
        short_label: "Cohere 2B",
        capabilities: COHERE_CAPS,
        chunk_target_sec: Some(180),
        files: cohere_transcribe_2b_files,
    },
    ModelSpec {
        id: ModelId::CohereTranscribe2BInt8,
        canonical: COHERE_TRANSCRIBE_2B_INT8,
        legacy_names: &[],
        roles: &[ModelKind::Asr],
        adapter: AdapterKind::CohereTranscribe,
        base: Some(ModelId::CohereTranscribe2B),
        variant_tag: Some("int8"),
        owner: "eclipse005",
        repo: COHERE_TRANSCRIBE_QUANT_REPO,
        remote_subdir: None,
        label: label(
            "Cohere Transcribe 2.0 量化",
            "Cohere Transcribe 2.0 Quantized",
        ),
        short_label: "Cohere 2B Quantized",
        capabilities: COHERE_CAPS,
        chunk_target_sec: Some(180),
        files: cohere_transcribe_2b_int8_files,
    },
    ModelSpec {
        id: ModelId::FluidSpeechPro,
        canonical: FLUID_SPEECH_PRO,
        legacy_names: &[],
        roles: &[ModelKind::Asr],
        adapter: AdapterKind::FluidSpeech,
        base: None,
        variant_tag: None,
        owner: "FluidVoice-Labs",
        repo: "fluid-speech-pro",
        remote_subdir: None,
        label: label("Fluid Speech Pro", "Fluid Speech Pro"),
        short_label: "Fluid Pro",
        capabilities: FLUID_SPEECH_CAPS,
        chunk_target_sec: None,
        files: fluid_speech_pro_files,
    },
    ModelSpec {
        id: ModelId::Qwen3Asr06B,
        canonical: QWEN3_ASR_06B,
        legacy_names: &[],
        roles: &[ModelKind::Asr],
        adapter: AdapterKind::QwenAsr,
        base: None,
        variant_tag: None,
        owner: "Qwen",
        repo: QWEN3_ASR_06B,
        remote_subdir: None,
        label: label("Qwen3-ASR 0.6B", "Qwen3-ASR 0.6B"),
        short_label: "Qwen 0.6B",
        capabilities: QWEN_ASR_CAPS,
        chunk_target_sec: None,
        files: qwen3_asr_06b_files,
    },
    ModelSpec {
        id: ModelId::Qwen3Asr06BInt8,
        canonical: QWEN3_ASR_06B_INT8,
        legacy_names: &[],
        roles: &[ModelKind::Asr],
        adapter: AdapterKind::QwenAsr,
        base: Some(ModelId::Qwen3Asr06B),
        variant_tag: Some("int8"),
        owner: "eclipse005",
        repo: QWEN3_ASR_06B_INT8,
        remote_subdir: None,
        label: label("Qwen3-ASR 0.6B 量化", "Qwen3-ASR 0.6B Quantized"),
        short_label: "Qwen 0.6B Quantized",
        capabilities: QWEN_ASR_CAPS,
        chunk_target_sec: None,
        files: qwen3_asr_06b_int8_files,
    },
    ModelSpec {
        id: ModelId::Qwen3Asr17B,
        canonical: QWEN3_ASR_17B,
        legacy_names: &[],
        roles: &[ModelKind::Asr],
        adapter: AdapterKind::QwenAsr,
        base: None,
        variant_tag: None,
        owner: "Qwen",
        repo: QWEN3_ASR_17B,
        remote_subdir: None,
        label: label("Qwen3-ASR 1.7B", "Qwen3-ASR 1.7B"),
        short_label: "Qwen 1.7B",
        capabilities: QWEN_ASR_CAPS,
        chunk_target_sec: None,
        files: qwen3_asr_17b_files,
    },
    ModelSpec {
        id: ModelId::Qwen3Asr17BInt8,
        canonical: QWEN3_ASR_17B_INT8,
        legacy_names: &[],
        roles: &[ModelKind::Asr],
        adapter: AdapterKind::QwenAsr,
        base: Some(ModelId::Qwen3Asr17B),
        variant_tag: Some("int8"),
        owner: "eclipse005",
        repo: QWEN3_ASR_17B_INT8,
        remote_subdir: None,
        label: label("Qwen3-ASR 1.7B 量化", "Qwen3-ASR 1.7B Quantized"),
        short_label: "Qwen 1.7B Quantized",
        capabilities: QWEN_ASR_CAPS,
        chunk_target_sec: None,
        files: qwen3_asr_17b_int8_files,
    },
    ModelSpec {
        id: ModelId::QwenAlignUltra,
        canonical: QWEN_ALIGN_ULTRA,
        legacy_names: &[QWEN_ALIGN_LEGACY],
        roles: &[ModelKind::Align],
        adapter: AdapterKind::QwenAligner,
        base: None,
        variant_tag: None,
        owner: "eclipse005",
        repo: QWEN_ALIGN_ULTRA,
        remote_subdir: None,
        label: label("ForcedAligner Ultra", "ForcedAligner Ultra"),
        short_label: "Ultra",
        capabilities: QWEN_ALIGN_CAPS,
        chunk_target_sec: None,
        files: qwen_align_files,
    },
    ModelSpec {
        id: ModelId::OmniAsrCtc300M,
        canonical: OMNI_ASR_CTC_300M,
        legacy_names: &[],
        roles: &[ModelKind::Align],
        adapter: AdapterKind::CtcAligner,
        base: None,
        variant_tag: None,
        owner: "eclipse005",
        repo: "omniASR-CTC-300M-v2",
        remote_subdir: None,
        label: label("omniASR-CTC 300M", "omniASR-CTC 300M"),
        short_label: "CTC",
        capabilities: CTC_CAPS,
        chunk_target_sec: None,
        files: omni_asr_ctc_300m_files,
    },
    ModelSpec {
        id: ModelId::SenseVoiceSmall,
        canonical: SENSEVOICE_SMALL,
        legacy_names: &[],
        roles: &[ModelKind::Asr],
        adapter: AdapterKind::SenseVoiceAsr,
        base: None,
        variant_tag: None,
        owner: "iic",
        repo: SENSEVOICE_SMALL,
        remote_subdir: None,
        label: label("SenseVoice", "SenseVoice"),
        short_label: "SenseVoice",
        capabilities: SENSEVOICE_CAPS,
        chunk_target_sec: None,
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

pub fn available_languages_for_transcript(aligner: ModelId) -> AvailableLanguages {
    aligner.capabilities().languages.available()
}

pub fn model_total_bytes(id: ModelId) -> u64 {
    (spec(id).files)().iter().map(|file| file.size).sum()
}

pub fn model_required_files(id: ModelId) -> Vec<&'static str> {
    (spec(id).files)()
        .into_iter()
        .map(|f| f.file_name)
        .collect()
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
                    "https://modelscope.cn/models/{owner}/{repo}/resolve/{revision}/{prefix}{file}",
                    owner = spec.owner,
                    repo = spec.repo,
                    revision = f.revision,
                    prefix = spec
                        .remote_subdir
                        .map(|dir| format!("{dir}/"))
                        .unwrap_or_default(),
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
    const REV: &str = "9d3932d2d6c980c9fc915eea5659910d74950b82";
    vec![CatalogFile {
        file_name: "fluid-speech-pro.nemo",
        size: 2_628_075_520,
        sha256: "f3e377b792ae5a52a3c071adb7eba5504306f2f4bdcf933ae9da2cbcab6f0449",
        revision: REV,
    }]
}

fn cohere_transcribe_nano_files() -> Vec<CatalogFile> {
    const REV: &str = "9ebe6cad1fbfaebfd632dfa7f3b6757313b111b5";
    vec![
        CatalogFile {
            file_name: "config.json",
            size: 1_936,
            sha256: "257e3681520efc671c34dc065cb04efdb93cb0688ace7654ea2662e5ee506d95",
            revision: REV,
        },
        CatalogFile {
            file_name: "processor_config.json",
            size: 1_187,
            sha256: "c6b8badb39b4621af0348edf9c2fca088ff178d8b6e664933c5023ced493b773",
            revision: REV,
        },
        CatalogFile {
            file_name: "tokenizer.json",
            size: 1_816_684,
            sha256: "e1d0e811976d86979b8d4320d26b52c626b45588b1d9bb39846613bdb054fee5",
            revision: REV,
        },
        // 对齐专用的分词器：Tokenizers::load 无条件加载它，缺了引擎起不来。
        CatalogFile {
            file_name: "alignment_tokenizer/tokenizer.json",
            size: 1_639_617,
            sha256: "f8cc0473d6eddf38289a2084c3a12bbf211911ff95819fe5f3ee43c113bb1587",
            revision: REV,
        },
        CatalogFile {
            file_name: "model.safetensors",
            size: 912_147_414,
            sha256: "4b59b6cec716eb988ac7e2e519293d42c5ddd6c615f58914849508f6d2bedc14",
            revision: REV,
        },
    ]
}

fn cohere_transcribe_2b_files() -> Vec<CatalogFile> {
    const REV: &str = "dea88ef62d5035d8f82f068ac692d7e3e6b26470";
    vec![
        CatalogFile {
            file_name: "config.json",
            size: 1_938,
            sha256: "ef82fbeab78cb16d616784ca68a0b718c1fefde75bb22de1703fb7a9fa006a68",
            revision: REV,
        },
        CatalogFile {
            file_name: "processor_config.json",
            size: 1_187,
            sha256: "c6b8badb39b4621af0348edf9c2fca088ff178d8b6e664933c5023ced493b773",
            revision: REV,
        },
        CatalogFile {
            file_name: "tokenizer.json",
            size: 1_816_684,
            sha256: "e1d0e811976d86979b8d4320d26b52c626b45588b1d9bb39846613bdb054fee5",
            revision: REV,
        },
        CatalogFile {
            file_name: "alignment_tokenizer/tokenizer.json",
            size: 1_639_617,
            sha256: "f8cc0473d6eddf38289a2084c3a12bbf211911ff95819fe5f3ee43c113bb1587",
            revision: REV,
        },
        CatalogFile {
            file_name: "model.safetensors",
            size: 4_294_823_566,
            sha256: "fa297096a0ca09110b7d21c89a8987ed5e8bfbd377809221dd45f0da11319e30",
            revision: REV,
        },
    ]
}

fn cohere_transcribe_2b_int8_files() -> Vec<CatalogFile> {
    // eclipse005/cohere-transcribe-2.0-quant（ModelScope 根目录）：
    // cohere-transcribe-wgpu 53790d0 起的 CPU/GPU 共用 W8A8 打包格式（含 ct-cpu-packed.json），
    // 旧的 eclipse005/cohere-transcribe-2.0-int8 row-I8 权重已退役。
    const REV: &str = "b423dc996ff112106673f1a25a4ff1860e8079d4";
    vec![
        CatalogFile {
            file_name: "config.json",
            size: 1_938,
            sha256: "ef82fbeab78cb16d616784ca68a0b718c1fefde75bb22de1703fb7a9fa006a68",
            revision: REV,
        },
        CatalogFile {
            file_name: "processor_config.json",
            size: 1_187,
            sha256: "c6b8badb39b4621af0348edf9c2fca088ff178d8b6e664933c5023ced493b773",
            revision: REV,
        },
        CatalogFile {
            file_name: "tokenizer.json",
            size: 1_816_684,
            sha256: "e1d0e811976d86979b8d4320d26b52c626b45588b1d9bb39846613bdb054fee5",
            revision: REV,
        },
        // 对齐专用的分词器：Tokenizers::load 无条件加载它，缺了引擎起不来。
        CatalogFile {
            file_name: "alignment_tokenizer/tokenizer.json",
            size: 1_639_617,
            sha256: "f8cc0473d6eddf38289a2084c3a12bbf211911ff95819fe5f3ee43c113bb1587",
            revision: REV,
        },
        // W8A8 打包清单：区分新格式与已退役的旧 row-I8 目录，加载与完整度校验都靠它。
        CatalogFile {
            file_name: "ct-cpu-packed.json",
            size: 90_217,
            sha256: "141936a6d84910e84ac16ab6ccf42d671c00b5266cedd9d666baab603301f48d",
            revision: REV,
        },
        CatalogFile {
            file_name: "model.safetensors",
            size: 2_514_374_598,
            sha256: "033be446a44606a1ff5a88945d5e9d2117ec37b1f26eaf9efcd12b008ec6c05e",
            revision: REV,
        },
    ]
}

fn cohere_transcribe_nano_int8_files() -> Vec<CatalogFile> {
    // eclipse005/cohere-transcribe-2.0-quant（ModelScope 的 Nano/ 子目录，
    // 由 ModelSpec.remote_subdir 拼进下载 URL，本地仍落在模型根目录）。
    const REV: &str = "b423dc996ff112106673f1a25a4ff1860e8079d4";
    vec![
        CatalogFile {
            file_name: "config.json",
            size: 1_936,
            sha256: "257e3681520efc671c34dc065cb04efdb93cb0688ace7654ea2662e5ee506d95",
            revision: REV,
        },
        CatalogFile {
            file_name: "processor_config.json",
            size: 1_187,
            sha256: "c6b8badb39b4621af0348edf9c2fca088ff178d8b6e664933c5023ced493b773",
            revision: REV,
        },
        CatalogFile {
            file_name: "tokenizer.json",
            size: 1_816_684,
            sha256: "e1d0e811976d86979b8d4320d26b52c626b45588b1d9bb39846613bdb054fee5",
            revision: REV,
        },
        CatalogFile {
            file_name: "alignment_tokenizer/tokenizer.json",
            size: 1_639_617,
            sha256: "f8cc0473d6eddf38289a2084c3a12bbf211911ff95819fe5f3ee43c113bb1587",
            revision: REV,
        },
        CatalogFile {
            file_name: "ct-cpu-packed.json",
            size: 43_107,
            sha256: "a5047a06a66510146213744d13a27b6118247c25a4d47627312f5be05f6bee7d",
            revision: REV,
        },
        CatalogFile {
            file_name: "model.safetensors",
            size: 555_044_078,
            sha256: "8ea3663c81971a17653e13788c15e09c2195c600ecbb01441e363ed42ed8604e",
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
            ModelId::CohereTranscribeNano,
            "认不出的 id 落到默认 ASR"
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
        assert!(id.has_role(ModelKind::Asr));
        assert_eq!(id.adapter(), AdapterKind::SenseVoiceAsr);
        assert_eq!(ModelId::try_parse_asr(SENSEVOICE_SMALL), Some(id));
        assert!(
            ModelId::asr_choices().contains(&id),
            "转正后必须能在设置屏选中"
        );
        assert_eq!(
            ModelId::try_from_asr_dir(&std::path::Path::new("m").join(SENSEVOICE_SMALL)),
            Some(id),
            "安装目录名（models/SenseVoiceSmall）要能反推回自己"
        );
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
    fn variant_helpers_map_between_base_and_variant() {
        assert!(!ModelId::Qwen3Asr06B.is_variant());
        assert!(ModelId::Qwen3Asr06BInt8.is_variant());
        assert_eq!(ModelId::Qwen3Asr06BInt8.asr_base(), ModelId::Qwen3Asr06B);
        assert_eq!(ModelId::Qwen3Asr17BInt8.asr_base(), ModelId::Qwen3Asr17B);

        assert_eq!(
            ModelId::Qwen3Asr17B.with_variant(true),
            ModelId::Qwen3Asr17BInt8
        );
        assert_eq!(
            ModelId::Qwen3Asr17BInt8.with_variant(false),
            ModelId::Qwen3Asr17B
        );
        assert_eq!(
            ModelId::Qwen3Asr06B.with_variant(true),
            ModelId::Qwen3Asr06BInt8
        );

        assert_eq!(
            ModelId::QwenAlignUltra.with_variant(true),
            ModelId::QwenAlignUltra
        );
        assert_eq!(ModelId::QwenAlignUltra.asr_base(), ModelId::QwenAlignUltra);

        assert_eq!(
            ModelId::Qwen3Asr17BInt8.short_label(),
            "Qwen 1.7B Quantized"
        );
        assert_eq!(ModelId::Qwen3Asr17BInt8.variant_tag(), Some("int8"));
        // 界面正式名写作「量化」，不写 int8 字样（内部 id/tag 不变）。
        for (id, zh, en) in [
            (
                ModelId::Qwen3Asr06BInt8,
                "Qwen3-ASR 0.6B 量化",
                "Qwen3-ASR 0.6B Quantized",
            ),
            (
                ModelId::Qwen3Asr17BInt8,
                "Qwen3-ASR 1.7B 量化",
                "Qwen3-ASR 1.7B Quantized",
            ),
            (
                ModelId::CohereTranscribe2BInt8,
                "Cohere Transcribe 2.0 量化",
                "Cohere Transcribe 2.0 Quantized",
            ),
            (
                ModelId::CohereTranscribeNanoInt8,
                "Cohere Transcribe 2.0 Nano 量化",
                "Cohere Transcribe 2.0 Nano Quantized",
            ),
        ] {
            assert_eq!(id.label(crate::i18n::UiLang::Zh), zh, "{id:?}");
            assert_eq!(id.label(crate::i18n::UiLang::En), en, "{id:?}");
        }
        assert_eq!(ModelId::Qwen3Asr17B.variant_tag(), None);
    }

    #[test]
    fn cohere_transcribe_is_registered_with_its_own_chunk_target() {
        for id in [
            ModelId::CohereTranscribeNano,
            ModelId::CohereTranscribeNanoInt8,
            ModelId::CohereTranscribe2B,
            ModelId::CohereTranscribe2BInt8,
        ] {
            assert_eq!(id.chunk_target_sec(), Some(180));
            assert!(id.has_native_timestamps(), "自带 10ms 词级时间轴");
            assert!(id.supports_clean_mode());
            assert!(!id.supports_hotwords("zh"), "引擎没有热词接口");
            assert!(
                !id.supports_batch_decode(),
                "适配器没实现批量解码，能力表不能承诺"
            );
            assert!(id.supports_language("zh"));
            assert!(!id.supports_language("yue"), "Cohere 不支持粤语");
            let def = model_definition(id);
            let is_quant = id.is_variant();
            let want_files = if is_quant { 6 } else { 5 };
            assert_eq!(
                def.required_files.len(),
                want_files,
                "{id:?} 必需文件数不对：{:?}",
                def.required_files
            );
            assert_eq!(
                def.required_files
                    .contains(&"ct-cpu-packed.json".to_string()),
                is_quant,
                "{id:?} 量化版必须要求 ct-cpu-packed.json：{:?}",
                def.required_files
            );
            assert!(
                def.required_files
                    .contains(&"alignment_tokenizer/tokenizer.json".to_string()),
                "对齐专用的分词器是必需的：{:?}",
                def.required_files
            );
            for file in &def.download_files {
                assert!(
                    file.url.contains("/resolve/") && !file.url.contains("/resolve/master/"),
                    "{} 的 URL 没钉 revision：{}",
                    file.file_name,
                    file.url
                );
                if id == ModelId::CohereTranscribeNanoInt8 {
                    assert!(
                        file.url.contains("/cohere-transcribe-2.0-quant/resolve/")
                            && file.url.contains("/Nano/"),
                        "Nano 量化必须指向 quant 仓库的 Nano/ 子目录：{}",
                        file.url
                    );
                    assert!(
                        !file.file_name.starts_with("Nano/"),
                        "Nano 量化本地路径应落在根目录：{}",
                        file.file_name
                    );
                } else if id == ModelId::CohereTranscribe2BInt8 {
                    assert!(
                        file.url.contains("/cohere-transcribe-2.0-quant/resolve/")
                            && !file.url.contains("/Nano/"),
                        "2B 量化必须指向 quant 仓库根目录：{}",
                        file.url
                    );
                }
            }
        }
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
        assert_eq!(MODELS.len(), 12);
        let with_role = |role: ModelKind| {
            MODELS
                .iter()
                .filter(|row| row.roles.contains(&role))
                .count()
        };
        assert_eq!(
            with_role(ModelKind::Asr),
            10,
            "四个 Qwen 行 + Fluid Speech Pro + Cohere Transcribe 四行（Nano/Nano量化/2B/2B量化）+ SenseVoiceSmall"
        );
        assert_eq!(with_role(ModelKind::Align), 2);
        assert_eq!(
            with_role(ModelKind::Hotword),
            0,
            "SenseVoiceSmall 转做 ASR 后，没有模型再挂在 Hotword 这个角色下"
        );
        assert!(
            MODELS.iter().all(|row| !row.roles.is_empty()),
            "每个模型至少登记一个角色，否则它哪个位置都出现不了"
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
            if row.roles.contains(&ModelKind::Asr) {
                assert!(
                    matches!(
                        row.adapter,
                        AdapterKind::QwenAsr
                            | AdapterKind::FluidSpeech
                            | AdapterKind::CohereTranscribe
                            | AdapterKind::SenseVoiceAsr
                    ),
                    "{}",
                    row.canonical
                );
            }
            if row.roles.contains(&ModelKind::Align) {
                assert!(
                    matches!(
                        row.adapter,
                        AdapterKind::QwenAligner | AdapterKind::CtcAligner
                    ),
                    "{}",
                    row.canonical
                );
            }
            assert_eq!(
                row.capabilities.strips_punctuation,
                row.adapter == AdapterKind::QwenAligner,
                "{}",
                row.canonical
            );
            if let Some(base) = row.base {
                assert!(row.roles.contains(&ModelKind::Asr), "只允许 ASR 有量化版");
                assert_eq!(base.roles(), row.roles, "{}", row.canonical);
                assert!(spec(base).base.is_none(), "量化只有一层");
            }
        }
    }

    #[test]
    fn names_round_trip_through_parse_and_dir() {
        for id in ModelId::all() {
            for role in id.roles() {
                assert_eq!(
                    ModelId::try_parse_of_kind(id.as_str(), *role),
                    Some(id),
                    "{} 按 {:?} 解析不回自己",
                    id.as_str(),
                    role
                );
                for legacy in spec(id).legacy_names {
                    assert_eq!(
                        ModelId::try_parse_of_kind(legacy, *role),
                        Some(id),
                        "旧名 {legacy} 没归一到 {}",
                        id.as_str()
                    );
                }
            }
            let dir = std::path::Path::new("m").join(id.as_str());
            if id.has_role(ModelKind::Asr) {
                assert_eq!(
                    ModelId::try_from_asr_dir(&dir),
                    Some(id),
                    "{} 的目录名反推不回自己",
                    id.as_str()
                );
            }
            if id.has_role(ModelKind::Align) {
                assert_eq!(
                    ModelId::try_from_aligner_dir(&dir),
                    Some(id),
                    "{} 的目录名反推不回自己",
                    id.as_str()
                );
            }
        }
    }

    #[test]
    fn variant_toggle_round_trips() {
        for id in ModelId::all() {
            let base = id.asr_base();
            assert_eq!(base.with_variant(false), base, "{}", id.as_str());
            if !id.has_role(ModelKind::Asr) {
                assert_eq!(base, id, "非 ASR 模型没有另一个规格");
                continue;
            }
            if id.is_variant() {
                assert_eq!(id.with_variant(true), id);
            }
            assert_eq!(base.with_variant(true).asr_base(), base);
        }
    }

    #[test]
    fn choice_lists_are_derived_from_the_registered_roles() {
        // 登记了哪个角色，就出现在哪个列表里：一个模型可以同时在两张列表里。
        for id in ModelId::all() {
            for role in id.roles() {
                assert!(
                    ModelId::of_kind(*role).any(|other| other == id),
                    "{} 登记了 {:?} 却在列表里找不到",
                    id.as_str(),
                    role
                );
            }
        }
        // 设置屏的 ASR 卡只列基础规格：int8 / Nano 这类规格是同一张卡上的开关。
        assert!(
            ModelId::asr_choices()
                .iter()
                .all(|id| id.has_role(ModelKind::Asr) && !id.is_variant()),
            "{:?}",
            ModelId::asr_choices()
        );
        assert_eq!(
            ModelId::aligner_choices(),
            ModelId::of_kind(ModelKind::Align).collect::<Vec<_>>()
        );
        assert_eq!(
            ModelId::of_kind(ModelKind::Hotword).count(),
            0,
            "SenseVoiceSmall 当 ASR 之后，Hotword 不再挂任何模型"
        );
        assert!(
            ModelId::asr_choices().contains(&ModelId::SenseVoiceSmall),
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

        assert!(silent.intersect(&silent).supports_auto);
        assert!(reports.intersect(&deaf).supports_auto);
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
    fn has_variant_points_at_the_sizes_with_an_int8_variant() {
        assert!(ModelId::Qwen3Asr06B.has_variant());
        assert!(ModelId::Qwen3Asr17B.has_variant());
        assert!(ModelId::Qwen3Asr06BInt8.has_variant(), "量化版跟随同一尺寸");
        assert!(!ModelId::QwenAlignUltra.has_variant());
        assert!(!ModelId::OmniAsrCtc300M.has_variant());
        assert!(!ModelId::SenseVoiceSmall.has_variant());
        assert!(ModelId::CohereTranscribe2B.has_variant(), "2B 有量化版");
        assert!(
            ModelId::CohereTranscribe2BInt8.has_variant(),
            "量化版跟随同一尺寸"
        );
        assert!(ModelId::CohereTranscribeNano.has_variant(), "Nano 有量化版");
        assert!(
            ModelId::CohereTranscribeNanoInt8.has_variant(),
            "Nano 量化版跟随 Nano 卡"
        );

        for id in ModelId::of_kind(ModelKind::Asr) {
            let base = id.asr_base();
            assert_eq!(base.has_variant(), base.with_variant(true) != base);
        }
    }

    #[test]
    fn cohere_nano_is_its_own_card_and_each_has_its_own_int8_variant() {
        // Nano 与 2.0 像 0.6B 与 1.7B 一样各是一张卡；两张卡各自挂对应的 W8A8 量化规格。
        let standard = ModelId::CohereTranscribe2B;
        let nano = ModelId::CohereTranscribeNano;
        let quant = ModelId::CohereTranscribe2BInt8;
        let nano_quant = ModelId::CohereTranscribeNanoInt8;
        assert!(!standard.is_variant(), "2B 是基础规格");
        assert!(!nano.is_variant(), "Nano 自成一卡，不是谁的规格");
        assert_eq!(nano.asr_base(), nano);
        assert_eq!(nano.variant_tag(), None);
        assert_eq!(
            nano.variant(),
            Some(nano_quant),
            "Nano 的另一个规格是量化版"
        );
        assert!(nano_quant.is_variant());
        assert_eq!(nano_quant.asr_base(), nano);
        assert_eq!(nano.with_variant(true), nano_quant);
        assert_eq!(nano_quant.with_variant(false), nano);
        assert_eq!(nano_quant.variant_tag(), Some("int8"));
        assert!(quant.is_variant(), "量化版是 2.0 的另一个规格");
        assert_eq!(quant.asr_base(), standard);
        assert_eq!(standard.with_variant(true), quant);
        assert_eq!(quant.with_variant(false), standard);
        assert_eq!(quant.variant_tag(), Some("int8"));
        assert_eq!(standard.variant_tag(), None);
        assert!(
            ModelId::asr_choices().contains(&nano),
            "Nano 要单独成卡，进 asr_choices"
        );
        assert!(ModelId::asr_choices().contains(&standard));
        assert!(!ModelId::asr_choices().contains(&quant), "量化版不单独成卡");
        assert!(
            !ModelId::asr_choices().contains(&nano_quant),
            "Nano 量化版不单独成卡"
        );
        assert_eq!(
            standard.chunk_target_sec(),
            nano.chunk_target_sec(),
            "外层分段一样"
        );
        assert_eq!(standard.chunk_target_sec(), quant.chunk_target_sec());
        assert_eq!(nano.chunk_target_sec(), nano_quant.chunk_target_sec());
    }

    #[test]
    fn asr_choices_put_nano_and_cohere_first_fluid_next_qwen_last() {
        // 界面顺序即目录顺序（与说明书模型库同一来源）：Nano、2.0、Fluid 第一排，
        // Qwen 两档与 SenseVoice 第二排。
        assert_eq!(
            ModelId::asr_choices(),
            vec![
                ModelId::CohereTranscribeNano,
                ModelId::CohereTranscribe2B,
                ModelId::FluidSpeechPro,
                ModelId::Qwen3Asr06B,
                ModelId::Qwen3Asr17B,
                ModelId::SenseVoiceSmall,
            ]
        );
    }

    #[test]
    fn available_languages_for_follows_whether_an_aligner_is_involved() {
        let pair = available_languages_for(ModelId::Qwen3Asr06B, ModelId::QwenAlignUltra, true);
        assert_eq!(pair.ids, crate::lang::QWEN_ALIGN_LANGUAGE_IDS);
        assert!(
            pair.supports_auto,
            "Qwen ASR 会自报检测到的语种，交给 ForcedAligner Ultra"
        );

        let alone = available_languages_for(ModelId::Qwen3Asr06B, ModelId::OmniAsrCtc300M, false);
        assert_eq!(alone.ids, crate::lang::QWEN_ASR_LANGUAGE_IDS);
        assert!(alone.supports_auto);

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

    #[test]
    fn every_asr_aligner_pair_derives_its_language_boundary() {
        let qwen_align =
            available_languages_for(ModelId::Qwen3Asr06B, ModelId::QwenAlignUltra, true);
        assert_eq!(qwen_align.ids, crate::lang::QWEN_ALIGN_LANGUAGE_IDS);
        assert!(qwen_align.supports_auto);

        let qwen_ctc = available_languages_for(ModelId::Qwen3Asr06B, ModelId::OmniAsrCtc300M, true);
        assert_eq!(qwen_ctc.ids, crate::lang::QWEN_ASR_LANGUAGE_IDS);
        assert!(qwen_ctc.supports_auto);

        let qwen_txt =
            available_languages_for(ModelId::Qwen3Asr06B, ModelId::QwenAlignUltra, false);
        assert_eq!(qwen_txt.ids, crate::lang::QWEN_ASR_LANGUAGE_IDS);
        assert!(qwen_txt.supports_auto);

        let fluid_native =
            available_languages_for(ModelId::FluidSpeechPro, ModelId::QwenAlignUltra, false);
        assert_eq!(fluid_native.ids, crate::lang::FLUID_LANGUAGE_IDS);
        assert!(fluid_native.supports_auto);

        let fluid_ctc =
            available_languages_for(ModelId::FluidSpeechPro, ModelId::OmniAsrCtc300M, true);
        assert_eq!(fluid_ctc.ids, crate::lang::FLUID_LANGUAGE_IDS);
        assert!(fluid_ctc.supports_auto);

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
        assert!(id.has_role(ModelKind::Asr));
        assert_eq!(id.adapter(), AdapterKind::FluidSpeech);
        assert!(id.has_native_timestamps(), "自带词级时间轴");
        assert!(id.supports_clean_mode(), "带清洗适配器");
        assert!(!id.supports_batch_decode(), "一次只能解一段");
        assert!(!id.has_variant(), "没有 int8 版");
        assert_eq!(id.with_variant(true), id);
        assert!(!id.strips_punctuation(), "ASR 交出的文本要保留标点");
        for lang in ["zh", "en", "nl", "auto"] {
            assert!(!id.supports_hotwords(lang), "{lang}");
            assert!(!id.needs_sensevoice(lang), "{lang}");
        }
        assert_eq!(id.short_label(), "Fluid Pro");
        assert_eq!(ModelId::QwenAlignUltra.short_label(), "Ultra");
        assert_eq!(ModelId::OmniAsrCtc300M.short_label(), "CTC");
        assert_eq!(
            ModelId::QwenAlignUltra.label(crate::i18n::UiLang::Zh),
            "ForcedAligner Ultra"
        );
        assert_eq!(
            ModelId::OmniAsrCtc300M.label(crate::i18n::UiLang::En),
            "omniASR-CTC 300M"
        );
    }

    #[test]
    fn fluid_speech_pro_available_languages_follow_the_aligner_pairing() {
        let native =
            available_languages_for(ModelId::FluidSpeechPro, ModelId::QwenAlignUltra, false);
        assert_eq!(native.ids, crate::lang::FLUID_LANGUAGE_IDS);
        assert_eq!(native.ids.len(), 25);
        assert!(native.supports_auto, "Fluid 能自动识别语种");

        let paired =
            available_languages_for(ModelId::FluidSpeechPro, ModelId::QwenAlignUltra, true);
        assert_eq!(paired.ids, ["en", "fr", "de", "it", "es", "pt", "ru"]);
        assert!(!paired.supports_auto, "Qwen 对齐器不认 auto");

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
            assert_eq!(
                caps.strips_punctuation,
                id.has_role(ModelKind::Align) && id.adapter() == AdapterKind::QwenAligner,
                "{id:?}"
            );
            assert_eq!(id.strips_punctuation(), caps.strips_punctuation);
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

    #[test]
    fn model_required_files_match_model_definition_for_every_model() {
        for id in ModelId::all() {
            let def = model_definition(id);
            let expected: Vec<&str> = def
                .download_files
                .iter()
                .map(|f| f.file_name.as_str())
                .collect();
            assert_eq!(model_required_files(id), expected, "{id:?}");
        }
    }
}

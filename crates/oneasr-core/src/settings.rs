use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::i18n;
use crate::lang::{default_source_language, normalize_source_language};
use crate::model::{
    AvailableLanguages, ModelId, ModelKind, OMNI_ASR_CTC_300M, QWEN_ALIGN_LEGACY, QWEN_ALIGN_ULTRA,
    default_aligner_model_dir, default_asr_model_dir, resolve_model_dir,
};
use crate::paths;
use crate::text_script::{self, TextScript};

pub const CHUNK_TARGET_MIN_SEC: u32 = 30;

/// 全局分段时长的上限。卡在 180 秒：实测（docs/segment-length-accuracy.md）
/// 只覆盖到 180 秒，再长没有依据。模型自带值（Cohere 的 180 秒）不经过这个
/// 上限——它记在注册表里，由 `chunk_target_seconds_of` 直接取用。
pub const CHUNK_TARGET_MAX_SEC: u32 = 180;

pub const CHUNK_TARGET_DEFAULT_SEC: u32 = 60;

pub const ASR_BATCH_MIN: usize = 1;

pub const ASR_BATCH_MAX: usize = 32;

pub const ASR_BATCH_DEFAULT: usize = 1;

pub const DEFAULT_THEME_ID: &str = "celadon";

pub const CHUNK_TARGET_PRESETS: &[(u32, &str)] = &[
    (30, "30"),
    (60, "60"),
    (90, "90"),
    (120, "120"),
    (180, "180"),
];

#[inline]
pub fn clamp_chunk_target_seconds(value: u32) -> u32 {
    value.clamp(CHUNK_TARGET_MIN_SEC, CHUNK_TARGET_MAX_SEC)
}

#[inline]
pub fn clamp_asr_batch(value: usize) -> usize {
    value.clamp(ASR_BATCH_MIN, ASR_BATCH_MAX)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default = "default_asr_model")]
    pub asr_model: String,

    #[serde(skip)]
    pub asr_model_dir: PathBuf,

    #[serde(skip)]
    pub asr_dirs: BTreeMap<String, PathBuf>,

    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub model_dirs: BTreeMap<String, PathBuf>,

    /// 老配置缺字段时为空串哨兵：normalize 按本机实际装了哪个时间轴模型
    /// 再决定（只装了 CTC 就选 CTC，见 decide_default_aligner），不是
    /// 「没有时间轴模型」。全新 `Settings::default()` 则直接填默认对齐器。
    /// 这两个来源故意不同，与 welcome_done 同类，有单测钉住。
    #[serde(default)]
    pub aligner_model: String,

    #[serde(skip)]
    pub aligner_model_dir: PathBuf,

    #[serde(skip)]
    pub aligner_dirs: BTreeMap<String, PathBuf>,

    #[serde(default = "default_backend")]
    pub backend: String,
    #[serde(default = "default_max_new_tokens")]
    pub max_new_tokens: usize,

    #[serde(default = "default_source_language")]
    pub language: String,

    #[serde(default = "default_ui_language")]
    pub ui_language: String,

    #[serde(default = "default_theme_id")]
    pub selected_theme: String,

    #[serde(default = "default_subtitle_length_preset")]
    pub subtitle_length_preset: String,

    #[serde(default = "default_chunk_target_seconds")]
    pub chunk_target_seconds: u32,

    #[serde(default = "default_asr_batch")]
    pub asr_batch: usize,

    #[serde(default)]
    pub resident_models: bool,

    #[serde(default = "default_output_dir")]
    pub output_dir: PathBuf,

    #[serde(default = "default_save_next_to_source")]
    pub save_next_to_source: bool,

    #[serde(default = "default_output_srt")]
    pub output_srt: bool,

    #[serde(default)]
    pub output_txt: bool,

    #[serde(default)]
    pub output_vtt: bool,

    #[serde(default)]
    pub output_ass: bool,

    #[serde(default)]
    pub output_lrc: bool,

    #[serde(default)]
    pub output_json: bool,

    #[serde(default)]
    pub output_burn_mp4: bool,

    /// 字幕编辑器最近一次明确选中的样式预设引用（`builtin:<id>` 或 `user:<id>`）。
    #[serde(default = "default_style_preset")]
    pub default_style_preset: String,

    #[serde(default)]
    pub subtitle_beautify: bool,

    /// 旧配置里的全局「用自带时间轴」开关。
    ///
    /// 只在读进来时给 `asr_timing` 播种用，播种完就清空、不再写回——时间轴来源
    /// 的唯一真相是 `asr_timing`。留着它当真相就等于「切一张卡改写全局」。
    #[serde(
        default,
        rename = "fluid_native_timestamps",
        skip_serializing_if = "Option::is_none"
    )]
    pub legacy_native_timestamps: Option<bool>,

    /// 每张转写卡自己的时间轴：`builtin` 或某个时间轴模型 id。
    /// 这是时间轴来源的唯一真相；管线、预检、CLI、GUI 都只读它。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub asr_timing: BTreeMap<String, String>,

    /// 每张转写卡自己的口语净化开关（key 为基础卡 id）。某张卡拨过后只记它自己，
    /// 没记过的卡沿用下面旧全局开关的兜底值（见 `clean_mode_of`）。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub clean_modes: BTreeMap<String, bool>,

    /// 自定义快捷键的稀疏覆盖表（命令 id → 归一化键位串）。
    /// 只记改过的命令；空表不写回 JSON，旧配置缺字段时按默认键位运行。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub keybindings: BTreeMap<String, String>,

    /// 干净转录（去语气词）。只有当前 ASR 支持时才生效。这是老存档的全局开关，
    /// 现在只作每卡开关未记录时的兜底默认。
    #[serde(default, alias = "fluid_clean_mode")]
    pub clean_mode: bool,

    #[serde(default = "default_text_script")]
    pub text_script: String,

    #[serde(skip)]
    pub hotword_run: Option<crate::hotword::HotwordRun>,

    /// 任务启动时固化的压制样式快照，跨 GPU→CPU 重试保持一致，避免中途预设变动烧错样式。
    #[serde(skip)]
    pub burn_style_snapshot: Option<crate::subtitle::styled::AssStyle>,

    #[serde(skip)]
    pub sensevoice_model_dir: PathBuf,

    #[serde(default = "default_sound")]
    pub sound: bool,

    #[serde(default = "default_close_to_tray")]
    pub close_to_tray: bool,

    /// VAD 精修：按语音段收窗过滤/夹紧词时间戳（见 vad::refine_word_times）。
    /// 默认关 = 现状管线行为逐字不变。
    #[serde(default)]
    pub vad_refine: bool,

    /// 欢迎向导是否走过。两个来源故意不同：全新无文件走 `Default`
    /// （false，向导要出现），老配置文件缺字段走 serde 默认（true，
    /// 已经在用的人不该被拽回去看向导）。单测
    /// `welcome_card_shows_only_on_fresh_installs` 钉住两条路径。
    #[serde(default = "default_welcome_done")]
    pub welcome_done: bool,

    #[serde(default, rename = "ui_sound", skip_serializing_if = "Option::is_none")]
    pub legacy_ui_sound: Option<bool>,

    #[serde(
        default,
        rename = "task_notify",
        skip_serializing_if = "Option::is_none"
    )]
    pub legacy_task_notify: Option<bool>,
}

fn default_asr_model() -> String {
    // 新配置（以及老配置缺该字段）时的默认转写模型，与注册表同一出处。
    ModelId::default_asr().as_str().to_string()
}

fn default_aligner_model() -> String {
    ModelId::default_aligner().as_str().to_string()
}

fn default_backend() -> String {
    "auto".into()
}

fn default_max_new_tokens() -> usize {
    2048
}

fn default_ui_language() -> String {
    i18n::UI_LANGUAGE_SYSTEM.into()
}

fn default_theme_id() -> String {
    DEFAULT_THEME_ID.into()
}

fn default_subtitle_length_preset() -> String {
    "standard".into()
}

fn default_chunk_target_seconds() -> u32 {
    CHUNK_TARGET_DEFAULT_SEC
}

fn default_asr_batch() -> usize {
    ASR_BATCH_DEFAULT
}

fn default_output_dir() -> PathBuf {
    paths::default_output_dir()
}

fn default_save_next_to_source() -> bool {
    true
}

fn default_output_srt() -> bool {
    true
}

fn default_style_preset() -> String {
    crate::subtitle::presets::DEFAULT_STYLE_PRESET_ID.to_owned()
}

fn default_text_script() -> String {
    TextScript::ORIGINAL_ID.into()
}

fn default_sensevoice_model_dir() -> PathBuf {
    crate::model::default_sensevoice_model_dir()
}

fn default_sound() -> bool {
    true
}

fn default_close_to_tray() -> bool {
    false
}

fn default_welcome_done() -> bool {
    true
}

pub fn timed_output_selected(
    output_srt: bool,
    output_vtt: bool,
    output_ass: bool,
    output_lrc: bool,
) -> bool {
    output_srt || output_vtt || output_ass || output_lrc
}

/// 一张转写卡使用的时间轴来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AsrTiming {
    Builtin,
    Aligner(ModelId),
}

impl AsrTiming {
    pub fn parse(raw: &str, base: ModelId) -> Self {
        if raw == "builtin" && base.has_native_timestamps() {
            return Self::Builtin;
        }
        if let Some(id) = ModelId::try_parse_aligner(raw) {
            return Self::Aligner(id);
        }
        if base.has_native_timestamps() {
            Self::Builtin
        } else {
            Self::Aligner(ModelId::default_aligner())
        }
    }

    pub fn token(self) -> String {
        match self {
            Self::Builtin => "builtin".to_string(),
            Self::Aligner(id) => id.as_str().to_string(),
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            asr_model: default_asr_model(),
            asr_model_dir: default_asr_model_dir(),
            asr_dirs: BTreeMap::new(),
            model_dirs: BTreeMap::new(),

            aligner_model: default_aligner_model(),
            aligner_model_dir: default_aligner_model_dir(),
            aligner_dirs: BTreeMap::new(),
            backend: default_backend(),
            resident_models: false,
            max_new_tokens: default_max_new_tokens(),
            language: default_source_language(),
            ui_language: default_ui_language(),
            selected_theme: default_theme_id(),
            subtitle_length_preset: default_subtitle_length_preset(),
            chunk_target_seconds: default_chunk_target_seconds(),
            asr_batch: default_asr_batch(),
            output_dir: default_output_dir(),
            save_next_to_source: default_save_next_to_source(),
            output_srt: default_output_srt(),
            output_txt: false,
            output_vtt: false,
            output_ass: false,
            output_lrc: false,
            output_json: false,
            output_burn_mp4: false,
            default_style_preset: default_style_preset(),
            subtitle_beautify: false,
            legacy_native_timestamps: None,
            asr_timing: BTreeMap::new(),
            clean_modes: BTreeMap::new(),
            keybindings: BTreeMap::new(),
            clean_mode: false,
            text_script: default_text_script(),
            sensevoice_model_dir: default_sensevoice_model_dir(),

            hotword_run: None,
            burn_style_snapshot: None,
            sound: default_sound(),
            close_to_tray: default_close_to_tray(),
            vad_refine: false,

            welcome_done: false,
            legacy_ui_sound: None,
            legacy_task_notify: None,
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct SettingsLoadReport {
    pub config_path: Option<PathBuf>,

    pub found: bool,

    pub read_error: Option<String>,

    pub parse_error: Option<String>,

    pub repairs: Vec<String>,
}

impl SettingsLoadReport {
    pub fn is_notable(&self) -> bool {
        self.read_error.is_some() || self.parse_error.is_some() || !self.repairs.is_empty()
    }
}

impl Settings {
    pub fn config_path() -> Option<PathBuf> {
        crate::paths::settings_file()
    }

    pub fn load() -> Self {
        Self::load_with_report().0
    }

    pub fn load_with_report() -> (Self, SettingsLoadReport) {
        let mut report = SettingsLoadReport {
            config_path: Self::config_path(),
            ..SettingsLoadReport::default()
        };
        let candidates =
            Self::read_candidates(&report.config_path, &paths::install_settings_path());
        match Self::load_first_of(&candidates, &mut report) {
            Some(settings) => (settings, report),

            None => (Self::default_normalized(&mut report), report),
        }
    }

    fn default_normalized(report: &mut SettingsLoadReport) -> Self {
        let mut s = Self::default();
        s.normalize_with_notes(&mut report.repairs);
        s
    }

    fn load_first_of(candidates: &[PathBuf], report: &mut SettingsLoadReport) -> Option<Self> {
        for path in candidates {
            match std::fs::read_to_string(path) {
                Ok(text) => {
                    report.config_path = Some(path.clone());
                    report.found = true;
                    return Some(match Self::parse(&text) {
                        Ok(mut s) => {
                            s.normalize_with_notes(&mut report.repairs);
                            s
                        }
                        Err(e) => {
                            report.parse_error = Some(e.to_string());
                            // 回退默认设置之前先留样本：下一次 save 会覆盖原档。
                            crate::media::quarantine_corrupt(path, text.as_bytes());
                            Self::default_normalized(report)
                        }
                    });
                }

                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => {
                    report.read_error = Some(e.to_string());
                    report.config_path = Some(path.clone());
                    return Some(Self::default_normalized(report));
                }
            }
        }
        None
    }

    fn read_candidates(primary: &Option<PathBuf>, legacy: &Path) -> Vec<PathBuf> {
        match primary {
            Some(primary) if primary != legacy => vec![primary.clone(), legacy.to_path_buf()],
            Some(primary) => vec![primary.clone()],
            None => vec![legacy.to_path_buf()],
        }
    }

    fn parse(text: &str) -> Result<Self, serde_json::Error> {
        let mut value: serde_json::Value = serde_json::from_str(text)?;
        let mut s: Self = serde_json::from_value(value.clone())?;
        s.fold_legacy_dirs(&mut value);
        Ok(s)
    }

    fn fold_legacy_dirs(&mut self, value: &mut serde_json::Value) {
        let Some(obj) = value.as_object_mut() else {
            return;
        };
        let mut notes = Vec::new();
        let asr_dir = take_legacy_path(obj, "asr_model_dir");
        let asr_dirs = take_legacy_dirs(obj, "asr_dirs");
        let aligner_dir = take_legacy_path(obj, "aligner_model_dir");
        let aligner_dirs = take_legacy_dirs(obj, "aligner_dirs");
        let sv_dir = take_legacy_path(obj, "sensevoice_model_dir");

        if let Some(dir) = asr_dir {
            let id = ModelId::parse_asr(&self.asr_model);
            self.merge_model_dir(id, dir, &mut notes);
        }
        for (key, dir) in asr_dirs {
            self.merge_legacy_dir(&key, dir, &mut notes);
        }
        if let Some(dir) = aligner_dir {
            let id = ModelId::parse_aligner(&self.aligner_model);
            self.merge_model_dir(id, dir, &mut notes);
        }
        for (key, dir) in aligner_dirs {
            self.merge_legacy_dir(&key, dir, &mut notes);
        }
        if let Some(dir) = sv_dir {
            self.merge_model_dir(ModelId::SenseVoiceSmall, dir, &mut notes);
        }
    }

    pub fn normalize(&mut self) {
        let mut notes = Vec::new();
        self.normalize_with_notes(&mut notes);
    }

    pub fn normalize_with_notes(&mut self, notes: &mut Vec<String>) {
        self.language = normalize_source_language(&self.language);
        let ui_lang = i18n::normalize_ui_language(&self.ui_language);
        if ui_lang != self.ui_language {
            self.ui_language = ui_lang;
            notes.push(format!("invalid ui_language -> {}", self.ui_language));
        }
        self.chunk_target_seconds = clamp_chunk_target_seconds(self.chunk_target_seconds);
        self.asr_batch = clamp_asr_batch(self.asr_batch);
        // backend 只许三值：无法识别的字符串在引擎里解析成 Auto（见
        // resolve_compute_backend），但留在档里会让回退资格判断读不懂。
        // 钳回 auto 并记一笔，与其他修复项同一惯例。
        let backend = self.backend.trim().to_ascii_lowercase();
        if matches!(backend.as_str(), "cpu" | "gpu" | "auto") {
            self.backend = backend;
        } else {
            notes.push(format!("invalid backend {:?} -> auto", self.backend));
            self.backend = "auto".into();
        }
        self.normalize_output_dir();

        if self.sound
            && (self.legacy_ui_sound == Some(false) || self.legacy_task_notify == Some(false))
        {
            self.sound = false;
            notes.push("legacy ui_sound / task_notify was off -> sound stays off".into());
        }
        if self.legacy_ui_sound.is_some() || self.legacy_task_notify.is_some() {
            self.legacy_ui_sound = None;
            self.legacy_task_notify = None;
        }

        if !self.output_srt
            && !self.output_txt
            && !self.output_vtt
            && !self.output_ass
            && !self.output_lrc
        {
            self.output_srt = true;
            notes.push("all output formats were off -> SRT restored".into());
        }
        if crate::subtitle::presets::parse_preset_ref(&self.default_style_preset).is_none() {
            self.default_style_preset = default_style_preset();
            notes.push("default style preset invalid -> builtin:classic".into());
        }
        let script = TextScript::from_id(&self.text_script).id();
        if script != self.text_script {
            self.text_script = script.into();
        }

        let mut asr_id = ModelId::parse_asr(&self.asr_model);
        if self.model_dirs.is_empty()
            && self.asr_dirs.is_empty()
            && let Some(named) = ModelId::try_from_asr_dir(&self.asr_model_dir)
            && self.asr_model_dir != resolve_model_dir(named.as_str())
        {
            asr_id = named;
        }
        self.asr_model = asr_id.as_str().into();

        let parsed_aligner = ModelId::try_parse_aligner(&self.aligner_model);
        let align_id = match parsed_aligner {
            Some(id) => id,
            None => {
                let ctc = resolve_model_dir(OMNI_ASR_CTC_300M).is_dir();
                let qwen = resolve_model_dir(QWEN_ALIGN_ULTRA).is_dir();
                let id = decide_default_aligner(ctc, qwen);
                notes.push(format!("aligner model unset -> {}", id.as_str()));
                id
            }
        };
        self.aligner_model = align_id.as_str().into();

        self.normalize_model_dirs(notes);
        self.seed_asr_timing();
        self.sync_effective_aligner();

        if let Some(lang) = self.reconcile_language_for_models() {
            notes.push(format!(
                "language unsupported by the selected models -> {lang}"
            ));
        }
    }

    fn normalize_model_dirs(&mut self, notes: &mut Vec<String>) {
        let asr_id = ModelId::parse_asr(&self.asr_model);
        let asr_dir = std::mem::take(&mut self.asr_model_dir);
        self.merge_model_dir(asr_id, asr_dir, notes);
        for (key, dir) in std::mem::take(&mut self.asr_dirs) {
            self.merge_legacy_dir(&key, dir, notes);
        }
        let align_id = ModelId::parse_aligner(&self.aligner_model);
        let aligner_dir = std::mem::take(&mut self.aligner_model_dir);
        self.merge_model_dir(align_id, aligner_dir, notes);
        for (key, dir) in std::mem::take(&mut self.aligner_dirs) {
            self.merge_legacy_dir(&key, dir, notes);
        }
        let sv_dir = std::mem::take(&mut self.sensevoice_model_dir);
        self.merge_model_dir(ModelId::SenseVoiceSmall, sv_dir, notes);

        self.asr_dirs = self.dirs_of_kind(ModelKind::Asr);
        self.aligner_dirs = self.dirs_of_kind(ModelKind::Align);
        self.asr_model_dir = self.dir_for(asr_id);
        self.aligner_model_dir = self.dir_for(align_id);
        self.sensevoice_model_dir = self
            .model_dirs
            .get(ModelId::SenseVoiceSmall.as_str())
            .cloned()
            .unwrap_or_else(default_sensevoice_model_dir);
    }

    fn dirs_of_kind(&self, kind: ModelKind) -> BTreeMap<String, PathBuf> {
        self.model_dirs
            .iter()
            .filter(|(key, _)| {
                ModelId::try_parse_of_kind(key, kind).is_some()
                    || (kind == ModelKind::Hotword
                        && key.as_str() == ModelId::SenseVoiceSmall.as_str())
            })
            .map(|(key, dir)| (key.clone(), dir.clone()))
            .collect()
    }

    fn merge_legacy_dir(&mut self, key: &str, dir: PathBuf, notes: &mut Vec<String>) {
        match ModelId::try_parse_of_kind(key, ModelKind::Asr)
            .or_else(|| ModelId::try_parse_of_kind(key, ModelKind::Align))
            .or_else(|| {
                (key == ModelId::SenseVoiceSmall.as_str()).then_some(ModelId::SenseVoiceSmall)
            }) {
            Some(id) => self.merge_model_dir(id, dir, notes),
            None => {
                self.model_dirs.insert(key.to_string(), dir);
                let _ = notes;
            }
        }
    }

    fn merge_model_dir(&mut self, id: ModelId, dir: PathBuf, _notes: &mut Vec<String>) {
        if dir.as_os_str().is_empty() {
            return;
        }
        if is_layout_default_model_dir(&dir) {
            self.model_dirs.remove(id.as_str());
            return;
        }
        self.remember_model_dir(id, &dir);
    }

    fn normalize_output_dir(&mut self) {
        if self.output_dir.as_os_str().is_empty() {
            self.output_dir = default_output_dir();
            return;
        }
        if self.output_dir.is_relative() {
            self.output_dir = paths::data_dir().join(&self.output_dir);
        }
    }

    pub fn resolved_output_dir(&self) -> PathBuf {
        if self.output_dir.as_os_str().is_empty() {
            return default_output_dir();
        }
        if self.output_dir.is_relative() {
            return paths::data_dir().join(&self.output_dir);
        }
        self.output_dir.clone()
    }

    pub fn srt_target_dir(&self, media: &Path) -> PathBuf {
        if self.save_next_to_source
            && let Some(parent) = media.parent()
            && !parent.as_os_str().is_empty()
        {
            return parent.to_path_buf();
        }
        self.resolved_output_dir()
    }

    pub fn resolved_ui_language(&self) -> i18n::UiLang {
        match self.ui_language.as_str() {
            i18n::UI_LANGUAGE_ZH => i18n::UiLang::Zh,
            i18n::UI_LANGUAGE_EN => i18n::UiLang::En,
            _ => i18n::detect_system_lang(),
        }
    }

    #[inline]
    pub fn chunk_target_seconds_clamped(&self) -> u32 {
        clamp_chunk_target_seconds(self.chunk_target_seconds)
    }

    /// 某个 ASR 卡实际用的分段时长（秒）。
    ///
    /// 模型自带值优先：有些模型自己就能吃下很长的音频（Cohere Transcribe 2.0
    /// 内部按能量自己再切，外层分段可以放长到 180 秒），把它记在注册表里，
    /// 「这个模型该用多长的段」就只有一个出处。没有自带值的模型沿用用户
    /// 设的全局分段时长。
    pub fn chunk_target_seconds_of(&self, id: ModelId) -> u32 {
        id.chunk_target_sec()
            .unwrap_or_else(|| self.chunk_target_seconds_clamped())
    }

    pub fn asr_batch_clamped(&self) -> usize {
        clamp_asr_batch(self.asr_batch)
    }

    #[inline]
    pub fn text_script_choice(&self) -> TextScript {
        TextScript::from_id(&self.text_script)
    }

    pub fn text_script_for(&self, lang_key: &str) -> Option<TextScript> {
        text_script::applies_to_language(lang_key).then(|| self.text_script_choice())
    }

    pub fn resolved_sensevoice_model_dir(&self) -> PathBuf {
        if let Some(dir) = self.model_dirs.get(ModelId::SenseVoiceSmall.as_str()) {
            return dir.clone();
        }
        if self.sensevoice_model_dir.as_os_str().is_empty() {
            return crate::model::default_sensevoice_model_dir();
        }
        self.sensevoice_model_dir.clone()
    }

    pub fn selected_asr_id(&self) -> ModelId {
        ModelId::parse_asr(&self.asr_model)
    }

    /// 当前选中的 ASR 用的是不是同一张卡的另一个规格（int8 / Nano）。
    pub fn asr_variant(&self) -> bool {
        self.selected_asr_id().is_variant()
    }

    pub fn set_asr_variant(&mut self, variant: bool) {
        let id = self.selected_asr_id().with_variant(variant);
        if id != self.selected_asr_id() {
            self.select_asr_model(id);
        }
    }

    /// 某个模型的目录：用户记过就用记的，否则用安装目录的默认布局。
    ///
    /// 目录只有一份，与模型扮演什么角色无关——同一个模型既当 ASR 又当对齐器时，
    /// 两边读到的是同一个目录。
    pub fn dir_for(&self, id: ModelId) -> PathBuf {
        self.model_dirs
            .get(id.as_str())
            .cloned()
            .unwrap_or_else(|| resolve_model_dir(id.as_str()))
    }

    pub fn set_asr_dir(&mut self, dir: PathBuf) -> ModelId {
        let id = self.selected_asr_id();
        self.remember_model_dir(id, &dir);
        self.asr_model_dir = dir;
        id
    }

    fn remember_model_dir(&mut self, id: ModelId, dir: &Path) {
        if dir == resolve_model_dir(id.as_str()).as_path() {
            self.model_dirs.remove(id.as_str());
        } else {
            self.model_dirs
                .insert(id.as_str().to_string(), dir.to_path_buf());
        }
        let stored = self.model_dirs.get(id.as_str()).cloned();
        // 一个模型可以同时是 ASR 和对齐器：每张视图各记一份，指向同一个目录。
        for role in id.roles() {
            let view = match role {
                ModelKind::Asr => &mut self.asr_dirs,
                ModelKind::Align => &mut self.aligner_dirs,
                ModelKind::Hotword => continue,
            };
            match stored.as_ref() {
                Some(dir) => {
                    view.insert(id.as_str().to_string(), dir.clone());
                }
                None => {
                    view.remove(id.as_str());
                }
            }
        }
    }

    pub fn select_asr_model(&mut self, id: ModelId) {
        if !id.has_role(ModelKind::Asr) {
            return;
        }
        self.asr_model = id.as_str().into();

        self.asr_model_dir = self.dir_for(id);
        self.sync_effective_aligner();
    }

    /// 这张 ASR 卡记的时间轴来源。表里没有这张卡时按模型能力回退：
    /// 自带时间戳的走内置，其余的走当前记着的对齐器。
    pub fn asr_timing_of(&self, id: ModelId) -> AsrTiming {
        let base = id.asr_base();
        if let Some(raw) = self.asr_timing.get(base.as_str()) {
            return AsrTiming::parse(raw, base);
        }
        if base.has_native_timestamps() {
            return AsrTiming::Builtin;
        }
        AsrTiming::Aligner(
            ModelId::try_parse_aligner(&self.aligner_model)
                .unwrap_or_else(ModelId::default_aligner),
        )
    }

    pub fn set_asr_timing(&mut self, id: ModelId, timing: AsrTiming) {
        let base = id.asr_base();
        if !base.has_role(ModelKind::Asr) {
            return;
        }
        let timing = match timing {
            AsrTiming::Builtin if !base.has_native_timestamps() => {
                AsrTiming::Aligner(ModelId::default_aligner())
            }
            other => other,
        };
        self.asr_timing
            .insert(base.as_str().to_string(), timing.token());
        if self.selected_asr_id().asr_base() == base {
            self.sync_effective_aligner();
        }
    }

    /// 这张转写卡的口语净化开关。表里没有这张卡时沿用旧全局值：
    /// 老存档只有全局开关，升级后没碰过的卡保持原来的开/关，不逐卡猜。
    pub fn clean_mode_of(&self, id: ModelId) -> bool {
        self.clean_modes
            .get(id.asr_base().as_str())
            .copied()
            .unwrap_or(self.clean_mode)
    }

    /// 只改这一张卡的口语净化（量化版与原版共用基础卡条目）。
    pub fn set_clean_mode_for(&mut self, id: ModelId, on: bool) {
        let base = id.asr_base();
        if !base.has_role(ModelKind::Asr) {
            return;
        }
        self.clean_modes.insert(base.as_str().to_string(), on);
    }

    /// 当前选中的 ASR 卡实际用的对齐器；`None` 表示它自带时间戳、不需要对齐器。
    ///
    /// 这是管线、预检、语言集合、任务指纹唯一读的地方。
    pub fn effective_aligner(&self) -> Option<ModelId> {
        match self.asr_timing_of(self.selected_asr_id()) {
            AsrTiming::Builtin => None,
            AsrTiming::Aligner(id) => Some(id),
        }
    }

    /// 界面上「时间轴模型」那一栏该显示哪个对齐器。
    ///
    /// 只用于展示、下载、反馈这类「需要一个具体 id」的地方；ASR 自带时间轴时
    /// 没有生效的对齐器，就回退到默认那个。**管线不读它**——管线读
    /// `effective_aligner()`。
    pub fn timeline_aligner(&self) -> ModelId {
        self.effective_aligner()
            .unwrap_or_else(ModelId::default_aligner)
    }

    /// 把 `aligner_model` / `aligner_model_dir` 重新对齐到当前生效的对齐器。
    ///
    /// 这两个字段是派生缓存，不是真相：真相是 `asr_timing`。以前这里是「把卡上的
    /// 选择写回全局」，于是切一张卡会顺手改掉全局对齐器——文稿对齐用的对齐器
    /// 也会跟着变。现在只做单向同步，不再有反向写入。
    pub fn sync_effective_aligner(&mut self) {
        match self.effective_aligner() {
            Some(id) => {
                self.aligner_model = id.as_str().into();
                self.aligner_model_dir = self.dir_for(id);
            }
            None => {
                self.aligner_model = ModelId::default_aligner().as_str().into();
                self.aligner_model_dir = self.dir_for(ModelId::default_aligner());
            }
        }
    }

    /// 旧配置只有全局开关时，给每张卡播种一次；播种完就清掉旧字段。
    fn seed_asr_timing(&mut self) {
        let builtin = self.legacy_native_timestamps.unwrap_or(true);
        if self.asr_timing.is_empty() {
            let aligner = self.aligner_model.clone();
            for base in ModelId::asr_choices() {
                let value = if base.has_native_timestamps() && builtin {
                    "builtin".to_string()
                } else {
                    aligner.clone()
                };
                self.asr_timing.insert(base.as_str().to_string(), value);
            }
        }
        self.legacy_native_timestamps = None;
    }

    /// 把当前选中的 ASR 卡的时间轴来源改成这个对齐器。
    ///
    /// 以前这里是「改全局对齐器」，于是切一张卡会连带改掉文稿对齐用的对齐器。
    /// 现在时间轴来源只有 `asr_timing` 一个真相，这里只是它的一个写法。
    pub fn select_aligner_model(&mut self, id: ModelId) {
        if !id.has_role(ModelKind::Align) {
            return;
        }
        let base = self.selected_asr_id().asr_base();
        self.set_asr_timing(base, AsrTiming::Aligner(id));
    }

    pub fn set_aligner_dir(&mut self, dir: PathBuf) -> ModelId {
        let id = self
            .effective_aligner()
            .unwrap_or_else(ModelId::default_aligner);
        self.remember_model_dir(id, &dir);
        self.sync_effective_aligner();
        id
    }

    pub fn model_dir(&self, id: ModelId) -> PathBuf {
        if id.has_role(ModelKind::Hotword) {
            return self.resolved_sensevoice_model_dir();
        }
        self.dir_for(id)
    }

    pub fn model_dir_is_custom(&self, id: ModelId) -> bool {
        id.roles().iter().any(|role| match role {
            ModelKind::Asr | ModelKind::Align => self.model_dirs.contains_key(id.as_str()),
            ModelKind::Hotword => {
                let dir = &self.sensevoice_model_dir;
                !dir.as_os_str().is_empty() && dir != &crate::model::default_sensevoice_model_dir()
            }
        })
    }

    pub fn set_model_dir(&mut self, id: ModelId, dir: PathBuf) {
        if id == ModelId::SenseVoiceSmall {
            self.remember_model_dir(id, &dir);
            self.sensevoice_model_dir = dir;
            if self.selected_asr_id() == id {
                self.asr_model_dir = self.sensevoice_model_dir.clone();
            }
            return;
        }
        // 一个模型可以同时是 ASR 和对齐器：每个角色各走一遍自己的后果。
        for role in id.roles() {
            match role {
                ModelKind::Asr => {
                    self.remember_model_dir(id, &dir);
                    if self.selected_asr_id() == id {
                        self.asr_model_dir = dir.clone();
                    }
                }
                ModelKind::Align => {
                    self.remember_model_dir(id, &dir);
                    self.sync_effective_aligner();
                }
                ModelKind::Hotword => self.sensevoice_model_dir = dir.clone(),
            }
        }
    }

    pub fn reset_model_dir(&mut self, id: ModelId) {
        if id == ModelId::SenseVoiceSmall {
            let default = crate::model::default_sensevoice_model_dir();
            self.model_dirs.remove(id.as_str());
            self.asr_dirs.remove(id.as_str());
            self.sensevoice_model_dir = default.clone();
            if self.selected_asr_id() == id {
                self.asr_model_dir = default;
            }
            return;
        }
        let default = resolve_model_dir(id.as_str());
        for role in id.roles() {
            match role {
                ModelKind::Asr => {
                    self.remember_model_dir(id, &default);
                    if self.selected_asr_id() == id {
                        self.asr_model_dir = default.clone();
                    }
                }
                ModelKind::Align => {
                    self.remember_model_dir(id, &default);
                    self.sync_effective_aligner();
                }
                ModelKind::Hotword => {
                    self.sensevoice_model_dir = crate::model::default_sensevoice_model_dir();
                }
            }
        }
    }

    pub fn aligner_strips_punctuation(&self) -> bool {
        self.effective_aligner()
            .is_some_and(|id| id.strips_punctuation())
    }

    /// 当前选中的 ASR 卡是不是自带词级时间戳。
    pub fn uses_native_timestamps(&self) -> bool {
        matches!(
            self.asr_timing_of(self.selected_asr_id()),
            AsrTiming::Builtin
        )
    }

    /// 这次任务要不要加载外挂对齐模型。
    ///
    /// 与管线跑的是同一个计划——以前这里是另一套判断（漏了 JSON 输出），
    /// 于是「只开 JSON」时预检放行、跑到一半才因为缺对齐模型失败。
    pub fn needs_external_aligner(
        &self,
        export: Option<&crate::asr::ProcessExportOptions>,
    ) -> bool {
        let export = export.cloned().unwrap_or_default();
        crate::plan::PipelinePlan::for_transcribe(self, &export).needs_aligner()
    }

    pub fn available_languages(&self) -> AvailableLanguages {
        crate::model::available_languages_for(
            self.selected_asr_id(),
            self.effective_aligner()
                .unwrap_or_else(ModelId::default_aligner),
            self.needs_external_aligner(None),
        )
    }

    /// 文稿对齐固定用 CTC，语言集合也跟着它走。
    pub fn available_languages_for_transcript(&self) -> AvailableLanguages {
        crate::model::available_languages_for_transcript(crate::plan::TRANSCRIPT_ALIGNER)
    }

    pub fn supports_hotwords_for(&self, lang: &str) -> bool {
        self.selected_asr_id().supports_hotwords(lang)
    }

    pub fn needs_sensevoice_for(&self, lang: &str) -> bool {
        self.selected_asr_id().needs_sensevoice(lang)
    }

    pub fn asr_supports_batch(&self) -> bool {
        self.selected_asr_id().supports_batch_decode()
    }

    pub fn asr_supports_clean_mode(&self) -> bool {
        self.selected_asr_id().supports_clean_mode()
    }

    pub fn reconcile_language_for_models(&mut self) -> Option<String> {
        let available = self.available_languages();
        if available.contains(&self.language) {
            return None;
        }
        let next = available.default_language().to_string();
        self.language = next.clone();
        Some(next)
    }

    pub fn save(&mut self) -> Result<PathBuf, String> {
        self.normalize();
        let path = match Self::config_path() {
            Some(path) => path,
            None => {
                let reason = crate::paths::data_root()
                    .as_ref()
                    .err()
                    .map(|e| e.message())
                    .unwrap_or("data directory unavailable");
                return Err(crate::i18n::settings_no_writable_dir(reason));
            }
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        crate::media::write_atomic(&path, text).map_err(|e| e.to_string())?;
        Ok(path)
    }

    pub fn can_start(&self) -> Result<(), String> {
        self.can_start_for(&self.language)
    }

    pub fn can_start_for(&self, task_language: &str) -> Result<(), String> {
        crate::asr::check_model_dir(self.selected_asr_id(), &self.asr_model_dir)
            .map_err(|e| e.to_string())?;
        if let Some(id) = self.effective_aligner()
            && self.needs_external_aligner(None)
        {
            crate::asr::check_model_dir(id, &self.aligner_model_dir).map_err(|e| e.to_string())?;
        }
        if !self.available_languages().contains(task_language) {
            let id = if self.selected_asr_id().supports_language(task_language) {
                self.effective_aligner()
                    .unwrap_or_else(ModelId::default_aligner)
            } else {
                self.selected_asr_id()
            };
            return Err(crate::i18n::language_not_supported_by_model(
                task_language,
                id.label(i18n::ui_lang()),
            ));
        }
        self.check_hotword_ready_for(task_language)
    }

    pub fn can_start_transcript(&self) -> Result<(), String> {
        if !timed_output_selected(
            self.output_srt,
            self.output_vtt,
            self.output_ass,
            self.output_lrc,
        ) {
            return Err(
                crate::i18n::t(crate::i18n::ERR_TRANSCRIPT_REQUIRES_TIMED_OUTPUT).to_string(),
            );
        }
        crate::asr::check_model_dir(
            crate::plan::TRANSCRIPT_ALIGNER,
            &self.transcript_aligner_dir(),
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// 文稿对齐固定用 CTC，它的目录跟「打轴用哪个对齐器」无关。
    pub fn transcript_aligner_dir(&self) -> PathBuf {
        self.dir_for(crate::plan::TRANSCRIPT_ALIGNER)
    }

    fn check_hotword_ready_for(&self, lang: &str) -> Result<(), String> {
        if !self.supports_hotwords_for(lang) {
            return Ok(());
        }
        let Some(run) = &self.hotword_run else {
            return Ok(());
        };
        if !run.is_usable() {
            return Err(crate::i18n::hotword_group_empty(&run.group_name));
        }
        if !self.needs_sensevoice_for(lang) {
            return Ok(());
        }
        crate::asr::check_hotword_model_dir(&self.resolved_sensevoice_model_dir())
            .map_err(|e| e.to_string())
    }

    fn check_hotword_ready(&self) -> Result<(), String> {
        self.check_hotword_ready_for(&self.language)
    }

    pub fn hotword_blocks_start(&self) -> bool {
        self.hotword_run.is_some() && self.check_hotword_ready().is_err()
    }

    pub fn bind_download_if_active(&mut self, id: ModelId, model_dir: PathBuf) -> bool {
        let mut bound = false;
        // 一个模型可以同时是 ASR 和对齐器：ASR 那边没选中也不妨碍它把对齐器的目录记下。
        for role in id.roles() {
            match role {
                ModelKind::Asr => {
                    if self.selected_asr_id() != id {
                        continue;
                    }
                    self.asr_model = id.as_str().into();
                    self.remember_model_dir(id, &model_dir);
                    self.asr_model_dir = model_dir.clone();
                    bound = true;
                }
                ModelKind::Align => {
                    self.remember_model_dir(id, &model_dir);
                    self.sync_effective_aligner();
                    bound = true;
                }
                ModelKind::Hotword => {}
            }
        }
        bound
    }
}

fn decide_default_aligner(ctc_present: bool, qwen_present: bool) -> ModelId {
    if !qwen_present && ctc_present {
        ModelId::OmniAsrCtc300M
    } else {
        ModelId::default_aligner()
    }
}

fn take_legacy_path(
    obj: &mut serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Option<PathBuf> {
    obj.remove(key)
        .and_then(|value| serde_json::from_value(value).ok())
}

fn take_legacy_dirs(
    obj: &mut serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> BTreeMap<String, PathBuf> {
    obj.remove(key)
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default()
}

fn is_layout_default_model_dir(dir: &Path) -> bool {
    dir == resolve_model_dir(QWEN_ALIGN_LEGACY)
        || ModelId::all().any(|id| dir == resolve_model_dir(id.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{QWEN_ALIGN_LEGACY, QWEN3_ASR_06B, QWEN3_ASR_17B, SENSEVOICE_SMALL};

    #[test]
    fn model_dir_is_recorded_per_model_not_per_role() {
        let mut s = Settings::default();
        let other = ModelId::Qwen3Asr17B;
        let custom = std::path::Path::new("x").join("custom-17b");

        s.set_model_dir(other, custom.clone());
        assert_eq!(s.model_dir(other), custom);
        assert!(s.model_dir_is_custom(other));
        assert_ne!(s.asr_model_dir, custom);
        assert_eq!(s.model_dir(s.selected_asr_id()), s.asr_model_dir);

        s.reset_model_dir(other);
        assert!(!s.model_dir_is_custom(other));
        assert_eq!(s.model_dir(other), resolve_model_dir(other.as_str()));
    }

    #[test]
    fn sensevoice_selection_reads_the_same_model_dirs_entry_as_the_hotword_pass() {
        let mut s = Settings::default();
        let custom = std::path::Path::new("x").join("custom-sensevoice");
        s.set_model_dir(ModelId::SenseVoiceSmall, custom.clone());

        s.select_asr_model(ModelId::SenseVoiceSmall);
        assert_eq!(s.selected_asr_id(), ModelId::SenseVoiceSmall);
        assert_eq!(
            s.asr_model_dir, custom,
            "选中后 ASR 目录必须指向那一个 model_dirs 键"
        );
        assert_eq!(s.model_dirs.get(SENSEVOICE_SMALL), Some(&custom));
        assert_eq!(
            s.resolved_sensevoice_model_dir(),
            custom,
            "同一个键：热词粗转与正式转写用同一份权重，不能各记一个目录"
        );
        assert_eq!(s.model_dir(ModelId::SenseVoiceSmall), custom);
        assert!(s.model_dir_is_custom(ModelId::SenseVoiceSmall));

        s.reset_model_dir(ModelId::SenseVoiceSmall);
        assert!(!s.model_dirs.contains_key(SENSEVOICE_SMALL));
        assert_eq!(
            s.model_dir(ModelId::SenseVoiceSmall),
            resolve_model_dir(SENSEVOICE_SMALL)
        );
    }

    #[test]
    fn sensevoice_asr_passes_the_start_gate_with_its_own_file_layout() {
        let root =
            std::env::temp_dir().join(format!("oneasr_sensevoice_gate_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let sv = crate::model::testing::install_catalog_dir(ModelId::SenseVoiceSmall, &root);

        let mut s = Settings {
            output_srt: false,
            output_ass: false,
            output_txt: true,
            ..Settings::default()
        };
        s.select_asr_model(ModelId::SenseVoiceSmall);
        s.set_asr_dir(sv);
        assert!(
            s.can_start().is_ok(),
            "SenseVoice 当 ASR 时该按它自己的四件套查目录：{:?}",
            s.can_start()
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn legacy_dir_fields_fold_into_one_model_dirs_table() {
        let asr_dir = std::path::Path::new("legacy-root").join("asr");
        let small_dir = std::path::Path::new("legacy-root").join("small");
        let text = serde_json::json!({
            "asr_model": QWEN3_ASR_17B,
            "asr_model_dir": asr_dir.display().to_string(),
            "asr_dirs": { QWEN3_ASR_06B: small_dir.display().to_string() },
        })
        .to_string();

        let mut s = Settings::parse(&text).expect("旧配置必须还能读");
        s.normalize();
        assert_eq!(s.model_dir(ModelId::Qwen3Asr17B), asr_dir);
        assert_eq!(s.model_dir(ModelId::Qwen3Asr06B), small_dir);

        let out = serde_json::to_string(&s).expect("serialize");
        assert!(out.contains("model_dirs"), "{out}");
        assert!(
            !out.contains("asr_model_dir") && !out.contains("asr_dirs"),
            "旧键不该再写回磁盘：{out}"
        );
    }

    #[test]
    fn missing_custom_dir_is_not_silently_rewritten() {
        let mut s = Settings::default();
        let missing = std::path::Path::new("no-such-drive")
            .join("models")
            .join(QWEN3_ASR_17B);
        s.select_asr_model(ModelId::Qwen3Asr17B);
        s.set_model_dir(ModelId::Qwen3Asr17B, missing.clone());

        let mut notes = Vec::new();
        s.normalize_with_notes(&mut notes);
        assert_eq!(
            s.asr_model_dir, missing,
            "目录失联要原样保留（状态里报不可用），不能悄悄换回默认目录"
        );
        assert_eq!(s.model_dirs.get(QWEN3_ASR_17B), Some(&missing));
    }

    #[test]
    fn default_dir_is_not_persisted() {
        let mut s = Settings::default();
        s.set_model_dir(ModelId::default_asr(), default_asr_model_dir());
        assert!(
            s.model_dirs.is_empty(),
            "等于默认路径就不该写进 model_dirs: {:?}",
            s.model_dirs
        );
    }

    #[test]
    fn ui_language_defaults_to_system() {
        let mut s = Settings::default();
        assert_eq!(s.ui_language, i18n::UI_LANGUAGE_SYSTEM);
        s.ui_language = "zh".into();
        assert_eq!(s.resolved_ui_language(), i18n::UiLang::Zh);
        s.ui_language = "en".into();
        assert_eq!(s.resolved_ui_language(), i18n::UiLang::En);
        s.ui_language = "system".into();
        assert!(matches!(
            s.resolved_ui_language(),
            i18n::UiLang::Zh | i18n::UiLang::En
        ));
    }

    #[test]
    fn output_lrc_missing_key_defaults_off_and_counts_as_timed() {
        let s: Settings = serde_json::from_str("{}").expect("empty settings object");
        assert!(!s.output_lrc, "LRC 必须显式勾选才导出");
        assert!(timed_output_selected(false, false, false, true));
    }

    #[test]
    fn selected_theme_missing_key_defaults_to_celadon() {
        let s: Settings = serde_json::from_str("{}").expect("empty settings object");
        assert_eq!(s.selected_theme, DEFAULT_THEME_ID);
    }

    #[test]
    fn selected_theme_round_trips_through_json() {
        let s: Settings = serde_json::from_str(r#"{"selected_theme":"pine-soot"}"#)
            .expect("settings with selected_theme");
        let text = serde_json::to_string(&s).expect("serialize settings");
        let back: Settings = serde_json::from_str(&text).expect("deserialize settings");
        assert_eq!(back.selected_theme, "pine-soot");
    }

    #[test]
    fn output_vtt_missing_key_defaults_off() {
        let s: Settings = serde_json::from_str("{}").expect("empty settings object");
        assert!(!s.output_vtt, "VTT 必须显式勾选才导出");
    }

    #[test]
    fn output_json_missing_key_defaults_off() {
        let s: Settings = serde_json::from_str("{}").expect("empty settings object");
        assert!(!s.output_json, "JSON 时间轴必须显式勾选才导出");
    }

    #[test]
    fn subtitle_beautify_missing_key_defaults_off() {
        let s: Settings = serde_json::from_str("{}").expect("empty settings object");
        assert!(!s.subtitle_beautify);
    }

    #[test]
    fn ui_language_missing_key_defaults_to_system() {
        let s: Settings = serde_json::from_str("{}").expect("empty settings object");
        assert_eq!(s.ui_language, i18n::UI_LANGUAGE_SYSTEM);
    }

    #[test]
    fn normalize_repairs_bad_ui_language() {
        let mut s = Settings {
            ui_language: "klingon".into(),
            ..Settings::default()
        };
        let mut notes = Vec::new();
        s.normalize_with_notes(&mut notes);
        assert_eq!(s.ui_language, i18n::UI_LANGUAGE_SYSTEM);
        assert!(notes.iter().any(|n| n.contains("ui_language")));
    }

    #[test]
    fn normalize_keeps_valid_ui_language() {
        let mut s = Settings {
            ui_language: "en".into(),
            ..Settings::default()
        };
        let mut notes = Vec::new();
        s.normalize_with_notes(&mut notes);
        assert_eq!(s.ui_language, "en");
        assert!(!notes.iter().any(|n| n.contains("ui_language")));
    }

    #[test]
    fn close_to_tray_defaults_off() {
        let s: Settings = serde_json::from_str("{}").expect("empty settings object");
        assert!(!s.close_to_tray);
        assert!(!Settings::default().close_to_tray);
    }

    #[test]
    fn vad_refine_defaults_off_and_round_trips() {
        let s: Settings = serde_json::from_str("{}").expect("empty settings object");
        assert!(!s.vad_refine, "精修默认关");
        assert!(!Settings::default().vad_refine);
        let s: Settings =
            serde_json::from_str(r#"{"vad_refine":true}"#).expect("settings with vad_refine");
        assert!(s.vad_refine);
    }

    #[test]
    fn legacy_motion_key_in_settings_json_is_ignored() {
        // 旧存档带 motion 字段时应照常读入并忽略（设置项已删除，一律跟随系统），
        // 且再写出时不把废字段带回来。
        let s: Settings =
            serde_json::from_str(r#"{"motion":"off"}"#).expect("settings with legacy motion key");
        let text = serde_json::to_string(&s).expect("serialize settings");
        assert!(!text.contains("\"motion\""), "废字段不应再写回：{text}");
    }

    #[test]
    fn default_language_and_asr_id() {
        assert_eq!(Settings::default().language, "zh");
        assert_eq!(
            Settings::default().selected_asr_id(),
            ModelId::CohereTranscribeNano
        );
    }

    #[test]
    fn the_default_profile_is_cohere_nano_with_builtin_timing() {
        let fresh = Settings::default();
        let parsed: Settings = serde_json::from_str("{}").expect("empty config parses");
        // ASR 两头同源（缺字段也落默认模型）；aligner_model 的空串是哨兵，
        // 由 normalize 按在盘模型决定，不在此断言相等（见字段注释）。
        assert_eq!(parsed.asr_model, fresh.asr_model);
        assert_eq!(parsed.selected_asr_id(), ModelId::default_asr());
        // 默认配置就是 Cohere Nano 那一套：自带时间轴（默认不加载外挂时间轴
        // 模型）、分段走注册表自带的 180 秒而非全局 60 秒。
        assert_eq!(
            fresh.asr_timing_of(ModelId::default_asr()),
            AsrTiming::Builtin
        );
        assert!(fresh.uses_native_timestamps());
        assert_eq!(fresh.chunk_target_seconds_of(ModelId::default_asr()), 180);
    }

    #[test]
    fn can_start_rejects_missing_model_dirs() {
        let s = Settings {
            asr_model_dir: PathBuf::from(r"D:\__oneasr_no_such_asr__"),
            aligner_model_dir: PathBuf::from(r"D:\__oneasr_no_such_align__"),
            ..Settings::default()
        };
        assert!(s.can_start().is_err());
    }

    #[test]
    fn transcript_start_ignores_missing_asr_but_needs_a_timed_output() {
        let root =
            std::env::temp_dir().join(format!("oneasr_transcript_gate_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let align = crate::model::testing::install_catalog_dir(ModelId::OmniAsrCtc300M, &root);

        let mut s = Settings {
            asr_model_dir: root.join("missing-asr"),
            output_srt: true,
            output_ass: false,
            ..Settings::default()
        };
        // 文稿路径固定用 CTC，所以要给它一个能通过校验的目录。
        s.set_model_dir(ModelId::OmniAsrCtc300M, align);
        assert!(s.can_start().is_err(), "普通路径仍然要求 ASR");
        assert!(
            s.can_start_transcript().is_ok(),
            "文稿路径不加载 ASR: {:?}",
            s.can_start_transcript()
        );

        let mut txt_only = s.clone();
        txt_only.output_srt = false;
        txt_only.output_ass = false;
        txt_only.output_txt = true;
        let err = crate::i18n::with_ui_lang(crate::i18n::UiLang::Zh, || {
            txt_only.can_start_transcript().unwrap_err()
        });
        assert!(err.contains("SRT") && err.contains("ASS"), "{err}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_timed_output_rule_has_one_home() {
        assert!(
            timed_output_selected(true, false, false, false),
            "SRT 是带时间轴的"
        );
        assert!(
            timed_output_selected(false, false, true, false),
            "ASS 也是带时间轴的"
        );
        assert!(
            timed_output_selected(true, false, true, false),
            "两个都要时当然算"
        );
        assert!(
            !timed_output_selected(false, false, false, false),
            "纯 TXT 没有时间轴"
        );
        assert!(
            timed_output_selected(false, true, false, false),
            "VTT 也是带时间轴的"
        );
        assert!(
            timed_output_selected(false, false, false, true),
            "LRC 也是带时间轴的"
        );

        let mut s = Settings {
            output_srt: false,
            output_ass: false,
            output_txt: true,
            ..Settings::default()
        };
        s.normalize();
        assert!(
            !timed_output_selected(s.output_srt, s.output_vtt, s.output_ass, s.output_lrc),
            "normalize 不得把 TXT-only 变成有时间轴"
        );
        assert!(
            s.can_start_transcript().is_err(),
            "纯 TXT 的文稿匹配必须拒：{:?}",
            s.can_start_transcript()
        );
    }

    #[test]
    fn hotword_blocker_is_reported_as_such() {
        fn run_of(words: &str) -> crate::hotword::HotwordRun {
            crate::hotword::HotwordRun {
                group_id: "default".into(),
                group_name: "默认".into(),
                text: words.into(),
                top_k: 20,
                threshold: 0.85,
            }
        }

        let root = std::env::temp_dir().join(format!("oneasr_hotword_gate_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let asr = crate::model::testing::install_catalog_dir(ModelId::Qwen3Asr06B, &root);
        let align = crate::model::testing::install_catalog_dir(ModelId::QwenAlignUltra, &root);
        // SenseVoice 先缺席：热词要它就位才会放行。
        let sense = root.join("sensevoice-absent");

        let mut s = Settings {
            asr_model: QWEN3_ASR_06B.into(),
            asr_model_dir: asr,
            aligner_model_dir: align,
            sensevoice_model_dir: sense.clone(),
            ..Settings::default()
        };

        s.hotword_run = None;
        assert!(s.can_start().is_ok(), "{:?}", s.can_start());
        assert!(!s.hotword_blocks_start());

        s.hotword_run = Some(run_of("   "));
        assert!(s.hotword_blocks_start());
        let err = crate::i18n::with_ui_lang(crate::i18n::UiLang::Zh, || s.can_start().unwrap_err());
        assert!(err.contains("默认"), "报错要说是哪个组：{err}");

        s.hotword_run = Some(run_of("甲词"));
        assert!(s.hotword_blocks_start());
        assert!(s.can_start().is_err());

        s.language = "ja".into();
        assert!(s.can_start().is_ok(), "{:?}", s.can_start());
        assert!(!s.hotword_blocks_start());
        s.hotword_run = Some(run_of("   "));
        assert!(
            s.can_start().is_ok(),
            "非中英语言连空组都不该拦：{:?}",
            s.can_start()
        );
        assert!(!s.hotword_blocks_start());
        s.language = "zh".into();
        s.hotword_run = Some(run_of("甲词"));

        // SenseVoice 就位之后就不再拦。
        let installed = crate::model::testing::install_catalog_dir(ModelId::SenseVoiceSmall, &root);
        s.set_model_dir(ModelId::SenseVoiceSmall, installed);
        assert!(s.can_start().is_ok(), "{:?}", s.can_start());
        assert!(!s.hotword_blocks_start());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn normalize_syncs_asr_model_from_catalog_path() {
        let mut s = Settings {
            asr_model: QWEN3_ASR_06B.into(),

            asr_model_dir: Path::new("App").join("models").join("Qwen3-ASR-1.7B-hf"),
            ..Settings::default()
        };
        s.normalize();
        assert_eq!(s.asr_model, QWEN3_ASR_17B);
        assert_eq!(s.selected_asr_id(), ModelId::Qwen3Asr17B);
    }

    #[test]
    fn bind_download_only_when_selected() {
        let mut s = Settings::default();
        s.select_asr_model(ModelId::Qwen3Asr17B);
        let dir_06 = PathBuf::from(r"C:\App\models\Qwen3-ASR-0.6B-hf");
        assert!(!s.bind_download_if_active(ModelId::Qwen3Asr06B, dir_06));
        assert_eq!(s.selected_asr_id(), ModelId::Qwen3Asr17B);
        assert!(
            s.asr_model_dir
                .to_string_lossy()
                .contains("Qwen3-ASR-1.7B-hf")
        );

        let dir_17 = PathBuf::from(r"C:\App\models\Qwen3-ASR-1.7B-hf");
        assert!(s.bind_download_if_active(ModelId::Qwen3Asr17B, dir_17.clone()));
        assert_eq!(s.asr_model_dir, dir_17);
    }

    #[test]
    fn bind_aligner_download_always_records_the_dir() {
        let mut s = Settings::default();
        let ctc = ModelId::OmniAsrCtc300M;

        s.select_aligner_model(ctc);
        assert_eq!(s.effective_aligner(), Some(ctc));
        let ctc_pick = std::env::temp_dir().join("oneasr_bind_ctc");
        s.set_aligner_dir(ctc_pick.clone());

        // 下载一个当前没用上的对齐器也要把目录记下来：以后切到它就直接用这个目录，
        // 而不是又去找默认安装位置。
        let qwen_dir = std::env::temp_dir().join("oneasr_bind_qwen");
        assert!(s.bind_download_if_active(ModelId::QwenAlignUltra, qwen_dir.clone()));
        assert_eq!(s.aligner_model_dir, ctc_pick, "生效的对齐器目录不能被顶掉");
        assert_eq!(
            s.aligner_dirs.get(ModelId::QwenAlignUltra.as_str()),
            Some(&qwen_dir)
        );

        assert!(s.bind_download_if_active(ctc, ctc_pick.clone()));
        assert_eq!(s.aligner_model_dir, ctc_pick);
        assert_eq!(s.aligner_dirs.get(ctc.as_str()), Some(&ctc_pick));
    }

    #[test]
    fn select_17b_updates_path() {
        let mut s = Settings::default();
        s.select_asr_model(ModelId::Qwen3Asr17B);
        assert_eq!(s.selected_asr_id(), ModelId::Qwen3Asr17B);
        assert!(
            s.asr_model_dir
                .to_string_lossy()
                .contains("Qwen3-ASR-1.7B-hf")
        );
    }

    #[test]
    fn variant_selection_switches_spec_and_keeps_per_variant_dirs() {
        let mut s = Settings::default();
        assert!(!s.asr_variant());
        // 本例走 Qwen 0.6B 的规格切换，显式选卡，不押默认模型。
        s.select_asr_model(ModelId::Qwen3Asr06B);

        s.set_asr_variant(true);
        assert_eq!(s.selected_asr_id(), ModelId::Qwen3Asr06BInt8);
        assert!(
            s.asr_model_dir
                .to_string_lossy()
                .contains("Qwen3-ASR-0.6B-int8"),
            "{}",
            s.asr_model_dir.display()
        );

        let custom_int8 = std::env::temp_dir()
            .join("custom")
            .join("models")
            .join("Qwen3-ASR-0.6B-int8");
        s.set_asr_dir(custom_int8.clone());
        s.set_asr_variant(false);
        assert_eq!(s.selected_asr_id(), ModelId::Qwen3Asr06B);
        assert!(
            s.asr_model_dir
                .to_string_lossy()
                .contains("Qwen3-ASR-0.6B-hf"),
            "{}",
            s.asr_model_dir.display()
        );
        s.set_asr_variant(true);
        assert_eq!(s.asr_model_dir, custom_int8);

        s.select_asr_model(ModelId::Qwen3Asr17B);
        assert_eq!(s.selected_asr_id(), ModelId::Qwen3Asr17B);
        s.set_asr_variant(true);
        assert_eq!(s.selected_asr_id(), ModelId::Qwen3Asr17BInt8);
        assert!(
            s.asr_model_dir
                .to_string_lossy()
                .contains("Qwen3-ASR-1.7B-int8"),
            "{}",
            s.asr_model_dir.display()
        );

        let before = s.asr_model_dir.clone();
        s.set_asr_variant(true);
        assert_eq!(s.asr_model_dir, before);
    }

    #[test]
    fn parse_round_trips_an_int8_active_model() {
        let mut s: Settings =
            serde_json::from_str(r#"{"asr_model":"Qwen3-ASR-0.6B-int8"}"#).unwrap();
        s.normalize();
        assert_eq!(s.selected_asr_id(), ModelId::Qwen3Asr06BInt8);
        assert!(s.asr_variant());
    }

    #[test]
    fn each_asr_size_keeps_its_own_dir() {
        let mut s = Settings::default();
        s.select_asr_model(ModelId::Qwen3Asr06B);

        let custom = std::env::temp_dir()
            .join("custom-models")
            .join("Qwen3-ASR-0.6B-hf");
        s.set_asr_dir(custom.clone());
        assert_eq!(s.asr_model_dir, custom);

        s.select_asr_model(ModelId::Qwen3Asr17B);

        assert!(s.asr_model_dir.to_string_lossy().contains(QWEN3_ASR_17B));

        s.select_asr_model(ModelId::Qwen3Asr06B);
        assert_eq!(s.asr_model_dir, custom);
    }

    #[test]
    fn no_sibling_lookup_the_install_layout_is_the_only_default() {
        let root = std::env::temp_dir().join(format!("oneasr_no_sibling_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(QWEN3_ASR_06B)).unwrap();
        std::fs::create_dir_all(root.join(QWEN3_ASR_17B)).unwrap();

        let mut s = Settings::default();
        s.set_asr_dir(root.join(QWEN3_ASR_06B));
        s.select_asr_model(ModelId::Qwen3Asr17B);
        assert!(
            s.asr_model_dir.to_string_lossy().contains(QWEN3_ASR_17B),
            "{}",
            s.asr_model_dir.display()
        );
        assert!(
            !s.asr_model_dir.starts_with(&root),
            "must not reach into the 0.6B root: {}",
            s.asr_model_dir.display()
        );

        assert!(!s.asr_dirs.contains_key(QWEN3_ASR_17B), "{:?}", s.asr_dirs);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn set_asr_dir_is_verbatim_and_keeps_the_active_size() {
        let mut s = Settings::default();
        s.select_asr_model(ModelId::Qwen3Asr06B);
        assert_eq!(s.selected_asr_id(), ModelId::Qwen3Asr06B);
        let picked = PathBuf::from(r"D:\my-models\Qwen3-ASR-1.7B-hf");
        let id = s.set_asr_dir(picked.clone());
        assert_eq!(id, ModelId::Qwen3Asr06B);
        assert_eq!(s.selected_asr_id(), ModelId::Qwen3Asr06B);
        assert_eq!(s.asr_model_dir, picked);
        assert_eq!(s.asr_dirs.get(QWEN3_ASR_06B), Some(&picked));
    }

    #[test]
    fn picking_the_install_layout_dir_clears_the_pick() {
        let mut s = Settings::default();
        s.select_asr_model(ModelId::Qwen3Asr06B);
        let custom = PathBuf::from(r"D:\my-models\Qwen3-ASR-0.6B-hf");
        s.set_asr_dir(custom);
        assert!(s.asr_dirs.contains_key(QWEN3_ASR_06B));

        // 选回该模型自己的安装布局目录才算「清除自定义」，不是默认模型的目录。
        s.set_asr_dir(resolve_model_dir(QWEN3_ASR_06B));
        assert!(!s.asr_dirs.contains_key(QWEN3_ASR_06B), "{:?}", s.asr_dirs);
        assert_eq!(s.asr_model_dir, resolve_model_dir(QWEN3_ASR_06B));
    }

    #[test]
    fn normalize_migrates_the_old_root_pick_to_the_resolved_folder() {
        let root = std::env::temp_dir().join(format!("oneasr_migrate_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let folder = root.join(QWEN3_ASR_06B);
        std::fs::create_dir_all(&folder).unwrap();

        let mut s = Settings {
            asr_model: QWEN3_ASR_06B.into(),
            ..Settings::default()
        };
        s.asr_dirs.insert(QWEN3_ASR_06B.to_string(), root.clone());
        s.asr_model_dir = folder.clone();
        s.normalize();
        assert_eq!(s.asr_dirs.get(QWEN3_ASR_06B), Some(&folder));
        assert_eq!(s.asr_model_dir, folder);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn normalize_seeds_a_legacy_custom_dir_instead_of_clobbering_it() {
        let custom = std::env::temp_dir().join(format!("oneasr_legacy_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&custom);
        std::fs::create_dir_all(&custom).unwrap();

        let mut s = Settings {
            asr_model: QWEN3_ASR_06B.into(),
            ..Settings::default()
        };
        s.asr_dirs.clear();
        s.asr_model_dir = custom.clone();
        s.normalize();
        assert_eq!(s.asr_dirs.get(QWEN3_ASR_06B), Some(&custom));
        assert_eq!(s.asr_model_dir, custom);

        let _ = std::fs::remove_dir_all(&custom);
    }

    #[test]
    fn install_layout_defaults_stay_out_of_the_config() {
        let mut s = Settings::default();
        s.normalize();
        assert!(s.asr_dirs.is_empty(), "{:?}", s.asr_dirs);

        s.set_asr_dir(default_asr_model_dir());
        assert!(s.asr_dirs.is_empty(), "{:?}", s.asr_dirs);
    }

    #[test]
    fn default_chunk_target_is_product_default() {
        assert_eq!(
            Settings::default().chunk_target_seconds,
            CHUNK_TARGET_DEFAULT_SEC
        );
        assert_eq!(CHUNK_TARGET_DEFAULT_SEC, 60);
    }

    #[test]
    fn normalize_clamps_chunk_target_seconds() {
        let mut s = Settings {
            chunk_target_seconds: 10,
            ..Settings::default()
        };
        s.normalize();
        assert_eq!(s.chunk_target_seconds, CHUNK_TARGET_MIN_SEC);
        s.chunk_target_seconds = CHUNK_TARGET_MAX_SEC + 20;
        s.normalize();
        assert_eq!(s.chunk_target_seconds, CHUNK_TARGET_MAX_SEC);
        s.chunk_target_seconds = 90;
        s.normalize();
        assert_eq!(s.chunk_target_seconds, 90);
    }

    #[test]
    fn a_model_with_its_own_chunk_target_uses_it_and_the_rest_use_the_global() {
        let mut s = Settings {
            chunk_target_seconds: 60,
            ..Settings::default()
        };
        // Cohere Transcribe 2.0 自带 180 秒：它内部按能量自己再切长音频。
        assert_eq!(
            s.chunk_target_seconds_of(ModelId::CohereTranscribeNano),
            180
        );
        assert_eq!(s.chunk_target_seconds_of(ModelId::CohereTranscribe2B), 180);
        // 别的模型沿用全局值。
        assert_eq!(s.chunk_target_seconds_of(ModelId::Qwen3Asr06B), 60);
        s.chunk_target_seconds = 90;
        assert_eq!(s.chunk_target_seconds_of(ModelId::Qwen3Asr06B), 90);
        assert_eq!(
            s.chunk_target_seconds_of(ModelId::CohereTranscribeNano),
            180,
            "模型自带的分段时长不被全局值盖掉"
        );
    }

    #[test]
    fn default_asr_batch_is_one_and_normalize_clamps_it() {
        assert_eq!(Settings::default().asr_batch, ASR_BATCH_DEFAULT);
        assert_eq!(ASR_BATCH_DEFAULT, 1);

        let bare: Settings = serde_json::from_str("{}").expect("empty object uses field defaults");
        assert_eq!(bare.asr_batch, 1, "旧配置没有 asr_batch 时必须是 1");

        let mut s = Settings {
            asr_batch: 0,
            ..Settings::default()
        };
        s.normalize();
        assert_eq!(s.asr_batch, ASR_BATCH_MIN);
        s.asr_batch = 100;
        s.normalize();
        assert_eq!(s.asr_batch, ASR_BATCH_MAX);
        s.asr_batch = 4;
        s.normalize();
        assert_eq!(s.asr_batch, 4);
    }

    #[test]
    fn presets_are_within_legal_range() {
        for &(sec, label) in CHUNK_TARGET_PRESETS {
            assert_eq!(label, sec.to_string());
            assert_eq!(clamp_chunk_target_seconds(sec), sec);
        }
    }

    #[test]
    fn default_output_dir_ends_with_output() {
        let s = Settings::default();
        assert!(
            s.output_dir.file_name().is_some_and(|n| n == "output"),
            "default output_dir should be …/output, got {}",
            s.output_dir.display()
        );
    }

    #[test]
    fn normalize_fills_empty_output_dir() {
        let mut s = Settings {
            output_dir: PathBuf::new(),
            ..Settings::default()
        };
        s.normalize();
        assert!(!s.output_dir.as_os_str().is_empty());
        assert_eq!(s.resolved_output_dir(), s.output_dir);
    }

    #[test]
    fn default_saves_next_to_source() {
        assert!(Settings::default().save_next_to_source);
    }

    #[test]
    fn srt_target_dir_uses_media_parent() {
        let movies = std::env::temp_dir().join("Movies");
        let s = Settings {
            output_dir: std::env::temp_dir().join("App").join("output"),
            ..Settings::default()
        };
        assert_eq!(s.srt_target_dir(&movies.join("lecture.mp4")), movies);
    }

    #[test]
    fn srt_target_dir_falls_back_without_parent() {
        let out = std::env::temp_dir().join("App").join("output");
        let s = Settings {
            output_dir: out.clone(),
            ..Settings::default()
        };

        assert_eq!(s.srt_target_dir(Path::new("lecture.mp4")), out);
    }

    #[test]
    fn srt_target_dir_respects_output_dir_mode() {
        let out = std::env::temp_dir().join("App").join("output");
        let s = Settings {
            save_next_to_source: false,
            output_dir: out.clone(),
            ..Settings::default()
        };
        let media = std::env::temp_dir().join("Movies").join("lecture.mp4");
        assert_eq!(s.srt_target_dir(&media), out);
    }

    #[test]
    fn normalize_absolutizes_relative_output_dir() {
        let mut s = Settings {
            output_dir: PathBuf::from("output"),
            ..Settings::default()
        };
        s.normalize();
        assert!(
            s.output_dir.is_absolute(),
            "expected absolute, got {}",
            s.output_dir.display()
        );
        assert!(
            s.output_dir.file_name().is_some_and(|n| n == "output"),
            "expected …/output, got {}",
            s.output_dir.display()
        );
        assert_eq!(s.resolved_output_dir(), s.output_dir);
    }

    #[test]
    fn default_aligner_decision_prefers_qwen_unless_only_ctc_exists() {
        use ModelId::OmniAsrCtc300M as Ctc;
        use ModelId::QwenAlignUltra as Qwen;
        assert_eq!(decide_default_aligner(false, false), Qwen);

        assert_eq!(decide_default_aligner(true, false), Ctc);
        assert_eq!(decide_default_aligner(true, true), Qwen);
        assert_eq!(decide_default_aligner(false, true), Qwen);
    }

    #[test]
    fn aligner_selection_keeps_per_model_dirs() {
        // 选一张没有自带时间轴的 ASR：对齐器才有「当前生效」一说。
        let mut s = Settings {
            asr_model: QWEN3_ASR_06B.into(),
            aligner_model: ModelId::OmniAsrCtc300M.as_str().into(),
            ..Settings::default()
        };
        assert!(!s.aligner_strips_punctuation());

        let ctc_custom =
            std::env::temp_dir().join(format!("oneasr_ctc_dir_{}", std::process::id()));
        let qwen_custom =
            std::env::temp_dir().join(format!("oneasr_qwen_dir_{}", std::process::id()));
        s.set_aligner_dir(ctc_custom.clone());
        assert_eq!(s.effective_aligner(), Some(ModelId::OmniAsrCtc300M));
        s.select_aligner_model(ModelId::QwenAlignUltra);
        assert!(s.aligner_strips_punctuation());
        s.set_aligner_dir(qwen_custom.clone());
        assert_eq!(s.effective_aligner(), Some(ModelId::QwenAlignUltra));

        s.select_aligner_model(ModelId::OmniAsrCtc300M);
        assert_eq!(s.aligner_model_dir, ctc_custom);
        s.select_aligner_model(ModelId::QwenAlignUltra);
        assert_eq!(s.aligner_model_dir, qwen_custom);
        assert_eq!(s.aligner_dirs.len(), 2);

        let _ = std::fs::remove_dir_all(ctc_custom);
        let _ = std::fs::remove_dir_all(qwen_custom);
    }

    #[test]
    fn default_settings_pair_the_aligner_id_with_its_dir() {
        // 默认 ASR（Cohere Nano）自带时间戳，不需要外挂对齐器；
        // aligner_model 字段仍应与默认对齐器的目录配对着放。
        let s = Settings::default();
        assert!(s.uses_native_timestamps(), "默认模型自带时间轴");
        assert_eq!(s.effective_aligner(), None);
        assert_eq!(s.aligner_model, ModelId::default_aligner().as_str());
        assert_eq!(
            s.aligner_model_dir,
            resolve_model_dir(ModelId::default_aligner().as_str())
        );
        assert!(!s.aligner_strips_punctuation());
    }

    #[test]
    fn legacy_aligner_dir_survives_normalize_under_any_folder_name() {
        let root =
            std::env::temp_dir().join(format!("oneasr_aligner_legacy_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for name in [QWEN_ALIGN_ULTRA, QWEN_ALIGN_LEGACY, "my-own-aligner"] {
            let dir = root.join(name);
            std::fs::create_dir_all(&dir).unwrap();

            let mut s: Settings =
                serde_json::from_str(r#"{"language":"zh"}"#).expect("legacy config parses");
            // 先把对齐器钉死再 normalize：不钉的话 normalize 会去问「本机装了哪些
            // 对齐器」（只装了 CTC 时默认就变成 CTC），期望值会随机器变——那是断
            // 环境，不是断规则。默认该怎么选归 decide_default_aligner 那条纯函数
            // 用例管，它不吃环境。
            s.aligner_model = ModelId::QwenAlignUltra.as_str().into();
            s.aligner_model_dir = dir.clone();
            s.normalize();

            let owner = ModelId::try_from_aligner_dir(&dir).unwrap_or_else(|| {
                s.effective_aligner()
                    .unwrap_or_else(ModelId::default_aligner)
            });
            assert_eq!(
                s.aligner_dirs.get(owner.as_str()),
                Some(&dir),
                "{name} 的目录没被记进 aligner_dirs：{:?}",
                s.aligner_dirs
            );

            if Some(owner) == s.effective_aligner() {
                assert_eq!(s.aligner_model_dir, dir);
            }
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn legacy_qwen_aligner_name_migrates_to_ultra() {
        let root =
            std::env::temp_dir().join(format!("oneasr_aligner_rename_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let custom = root.join("my-ultra");
        std::fs::create_dir_all(&custom).unwrap();

        let mut s = Settings {
            aligner_model: QWEN_ALIGN_LEGACY.into(),
            aligner_model_dir: custom.clone(),
            ..Settings::default()
        };
        s.normalize();
        assert_eq!(s.aligner_model, ModelId::QwenAlignUltra.as_str());
        assert_eq!(s.aligner_model_dir, custom);
        assert_eq!(
            s.aligner_dirs.get(ModelId::QwenAlignUltra.as_str()),
            Some(&custom)
        );
        assert!(!s.aligner_dirs.contains_key(QWEN_ALIGN_LEGACY));

        let mut s = Settings {
            aligner_model: QWEN_ALIGN_LEGACY.into(),
            aligner_model_dir: resolve_model_dir(QWEN_ALIGN_LEGACY),
            ..Settings::default()
        };
        s.normalize();
        assert_eq!(s.aligner_model, ModelId::QwenAlignUltra.as_str());
        assert_eq!(s.aligner_model_dir, resolve_model_dir(QWEN_ALIGN_ULTRA));
        assert!(s.aligner_dirs.is_empty(), "{:?}", s.aligner_dirs);

        let mut s = Settings {
            aligner_model: ModelId::OmniAsrCtc300M.as_str().into(),
            aligner_dirs: BTreeMap::from([(QWEN_ALIGN_LEGACY.to_string(), custom.clone())]),
            ..Settings::default()
        };
        s.normalize();
        assert_eq!(
            s.aligner_dirs.get(ModelId::QwenAlignUltra.as_str()),
            Some(&custom)
        );
        assert!(!s.aligner_dirs.contains_key(QWEN_ALIGN_LEGACY));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn legacy_settings_without_aligner_fields_parse_and_decide() {
        let json = r#"{"language": "zh"}"#;
        let mut s: Settings = serde_json::from_str(json).unwrap();
        assert_eq!(s.aligner_model, "");
        s.normalize();

        let id = ModelId::try_parse_aligner(&s.aligner_model).expect("decision persisted");
        assert!(id.has_role(ModelKind::Align));

        assert!(s.aligner_dirs.is_empty(), "{:?}", s.aligner_dirs);
    }

    #[test]
    fn a_stored_pick_is_returned_verbatim() {
        let mine = std::env::temp_dir().join("oneasr-my-weights");
        let s = Settings {
            model_dirs: BTreeMap::from([
                (QWEN_ALIGN_ULTRA.to_string(), mine.clone()),
                (QWEN3_ASR_06B.to_string(), mine.clone()),
            ]),
            ..Settings::default()
        };
        assert_eq!(s.dir_for(ModelId::QwenAlignUltra), mine);
        assert_eq!(s.dir_for(ModelId::Qwen3Asr06B), mine);
    }

    #[test]
    fn a_dir_lands_in_the_view_of_every_role_the_model_registers() {
        let mut s = Settings::default();
        let dir = std::env::temp_dir().join("oneasr-role-views");

        s.set_model_dir(ModelId::QwenAlignUltra, dir.clone());
        assert_eq!(
            s.aligner_dirs.get(ModelId::QwenAlignUltra.as_str()),
            Some(&dir)
        );
        assert!(
            !s.asr_dirs.contains_key(ModelId::QwenAlignUltra.as_str()),
            "只登记了对齐器角色的模型不该出现在 ASR 视图里"
        );

        s.set_model_dir(ModelId::Qwen3Asr06B, dir.clone());
        assert_eq!(s.asr_dirs.get(ModelId::Qwen3Asr06B.as_str()), Some(&dir));
        assert!(
            !s.aligner_dirs.contains_key(ModelId::Qwen3Asr06B.as_str()),
            "只登记了 ASR 角色的模型不该出现在对齐器视图里"
        );
    }

    #[test]
    fn load_report_is_notable_reflects_errors() {
        let report = SettingsLoadReport {
            config_path: Some(PathBuf::from("unused.json")),
            parse_error: Some("test".into()),
            ..SettingsLoadReport::default()
        };
        assert!(report.is_notable());
        let clean = SettingsLoadReport::default();
        assert!(!clean.is_notable());
    }

    #[test]
    fn read_candidates_prefers_data_dir_then_legacy() {
        let data = PathBuf::from(r"D:\data\settings.json");
        let legacy = PathBuf::from(r"D:\app\settings.json");
        assert_eq!(
            Settings::read_candidates(&Some(data.clone()), &legacy),
            vec![data.clone(), legacy.clone()]
        );

        assert_eq!(
            Settings::read_candidates(&Some(data.clone()), &data),
            vec![data.clone()]
        );

        assert_eq!(Settings::read_candidates(&None, &legacy), vec![legacy]);
    }

    fn scratch_settings_pair(label: &str) -> (PathBuf, PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("oneasr_{label}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let data = root.join("data").join(paths::SETTINGS_FILE);
        let legacy = root.join("install").join(paths::SETTINGS_FILE);
        (root, data, legacy)
    }

    fn write_settings(path: &Path, secs: u32) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let s = Settings {
            chunk_target_seconds: secs,
            ..Settings::default()
        };
        std::fs::write(path, serde_json::to_string(&s).unwrap()).unwrap();
    }

    #[test]
    fn load_falls_back_to_install_settings() {
        let (root, data, legacy) = scratch_settings_pair("settings_legacy");
        write_settings(&legacy, 90);

        let mut report = SettingsLoadReport::default();
        let candidates = Settings::read_candidates(&Some(data), &legacy);
        let loaded = Settings::load_first_of(&candidates, &mut report).expect("legacy settings");
        assert_eq!(loaded.chunk_target_seconds, 90);
        assert_eq!(report.config_path.as_deref(), Some(legacy.as_path()));
        assert!(report.found, "读到安装目录那份也算 found");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn load_prefers_data_dir_settings_over_install_copy() {
        let (root, data, legacy) = scratch_settings_pair("settings_both");
        write_settings(&legacy, 30);
        write_settings(&data, 120);

        let mut report = SettingsLoadReport::default();
        let candidates = Settings::read_candidates(&Some(data.clone()), &legacy);
        let loaded = Settings::load_first_of(&candidates, &mut report).expect("data settings");
        assert_eq!(loaded.chunk_target_seconds, 120);
        assert_eq!(report.config_path.as_deref(), Some(data.as_path()));
        assert!(report.found);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn corrupt_settings_bytes_are_quarantined() {
        let (root, data, legacy) = scratch_settings_pair("settings_corrupt");
        std::fs::create_dir_all(data.parent().unwrap()).unwrap();
        std::fs::write(&data, b"{broken").unwrap();

        let mut report = SettingsLoadReport::default();
        let candidates = Settings::read_candidates(&Some(data.clone()), &legacy);
        let _loaded = Settings::load_first_of(&candidates, &mut report).expect("回退默认值");
        assert!(report.parse_error.is_some(), "解析失败必须记进报告");
        let backup = data.with_file_name("settings.json.corrupt");
        assert_eq!(
            std::fs::read(&backup).unwrap(),
            b"{broken",
            "损坏的 settings 原字节必须留样本"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn unknown_backend_normalizes_to_auto() {
        let mut s = Settings {
            backend: "gou".into(),
            ..Settings::default()
        };
        let mut notes = Vec::new();
        s.normalize_with_notes(&mut notes);
        assert_eq!(s.backend, "auto", "无法识别的 backend 必须钳回 auto");
        assert!(
            notes.iter().any(|n| n.contains("backend")),
            "钳制必须记进修复报告: {notes:?}"
        );

        let mut upper = Settings {
            backend: " GPU ".into(),
            ..Settings::default()
        };
        upper.normalize();
        assert_eq!(upper.backend, "gpu", "合法值只做规范化不许改义");
    }

    #[test]
    fn output_formats_never_end_up_all_off() {
        let mut s = Settings {
            output_srt: false,
            output_txt: false,
            ..Settings::default()
        };
        let mut notes = Vec::new();
        s.normalize_with_notes(&mut notes);
        assert!(s.output_srt, "SRT must come back when everything is off");
        assert!(!s.output_txt);
        assert!(
            notes.iter().any(|n| n.contains("output format")),
            "repair should be reported: {notes:?}"
        );

        let mut txt_only = Settings {
            output_srt: false,
            output_txt: true,
            ..Settings::default()
        };
        txt_only.normalize();
        assert!(!txt_only.output_srt);
        assert!(txt_only.output_txt);

        let mut ass_only = Settings {
            output_srt: false,
            output_txt: false,
            output_ass: true,
            ..Settings::default()
        };
        ass_only.normalize();
        assert!(ass_only.output_ass, "ASS-only must survive normalization");
        assert!(!ass_only.output_srt);
    }

    #[test]
    fn text_script_defaults_to_original_and_repairs_unknown() {
        assert_eq!(
            Settings::default().text_script_choice(),
            TextScript::Original,
            "fresh installs must not re-write the model's script"
        );

        let mut s = Settings {
            text_script: "zh-Hant".into(),
            ..Settings::default()
        };
        s.normalize();
        assert_eq!(s.text_script, TextScript::TRADITIONAL_ID);
        assert_eq!(s.text_script_choice(), TextScript::Traditional);

        s.text_script = "wat".into();
        s.normalize();
        assert_eq!(s.text_script, TextScript::ORIGINAL_ID);
    }

    #[test]
    fn script_scope_is_chinese_only() {
        let s = Settings {
            text_script: TextScript::TRADITIONAL_ID.into(),
            ..Settings::default()
        };
        assert_eq!(s.text_script_for("zh"), Some(TextScript::Traditional));
        assert_eq!(s.text_script_for("yue"), Some(TextScript::Traditional));
        assert_eq!(s.text_script_for("ja"), None);
        assert_eq!(s.text_script_for("en"), None);
    }

    #[test]
    fn sound_switch_defaults_on_and_normalize_keeps_it() {
        let s = Settings::default();
        assert!(s.sound, "sounds ship on");

        let mut off = Settings {
            sound: false,
            ..Settings::default()
        };
        off.normalize();
        assert!(!off.sound, "normalize must not re-enable sounds");
    }

    #[test]
    fn legacy_settings_without_sound_field_stay_audible() {
        let parsed: Settings =
            serde_json::from_str(r#"{"language":"en"}"#).expect("legacy config parses");
        assert!(parsed.sound, "missing sound must default to on");
    }

    #[test]
    fn a_muted_install_is_not_unmuted_by_the_merged_switch() {
        let mut muted: Settings =
            serde_json::from_str(r#"{"language":"zh","ui_sound":false,"task_notify":true}"#)
                .expect("0.1.9 config parses");
        muted.normalize();
        assert!(!muted.sound, "关过的音效不能被合并开关重新打开");
        assert!(
            muted.legacy_ui_sound.is_none() && muted.legacy_task_notify.is_none(),
            "legacy keys stop round-tripping after the first load"
        );

        let mut loud: Settings =
            serde_json::from_str(r#"{"language":"zh","ui_sound":true,"task_notify":true}"#)
                .expect("0.1.9 config parses");
        loud.normalize();
        assert!(loud.sound);

        let mut off: Settings = serde_json::from_str(r#"{"language":"zh","sound":false}"#)
            .expect("0.2.0 config parses");
        off.normalize();
        assert!(!off.sound);
    }

    #[test]
    fn welcome_card_shows_only_on_fresh_installs() {
        assert!(!Settings::default().welcome_done);

        let legacy: Settings =
            serde_json::from_str(r#"{"language":"zh"}"#).expect("legacy config parses");
        assert!(legacy.welcome_done);

        let seen = Settings {
            welcome_done: true,
            ..Settings::default()
        };
        let text = serde_json::to_string(&seen).unwrap();
        let back: Settings = serde_json::from_str(&text).unwrap();
        assert!(back.welcome_done);

        let mut kept = back;
        kept.normalize();
        assert!(kept.welcome_done);
    }

    #[test]
    fn the_legacy_native_timestamps_flag_seeds_the_table_once_and_then_disappears() {
        let s = Settings::default();
        assert!(s.legacy_native_timestamps.is_none());
        assert!(!s.clean_mode, "清洗默认关着");

        let text = serde_json::to_string(&Settings::default()).unwrap();
        assert!(
            !text.contains("fluid_native_timestamps"),
            "旧开关不该再写回去：{text}"
        );
        assert!(text.contains("clean_mode"), "{text}");

        // 旧配置把全局开关关掉了：读进来要给自带时间轴的卡播种成「外挂对齐器」。
        let mut parsed: Settings =
            serde_json::from_str(r#"{"language":"zh","fluid_native_timestamps":false}"#)
                .expect("legacy config parses");
        assert_eq!(parsed.legacy_native_timestamps, Some(false));
        // 同上：钉死对齐器，别让「本机装了哪些模型」进到断言里。
        parsed.aligner_model = ModelId::QwenAlignUltra.as_str().into();
        parsed.normalize();
        assert!(parsed.legacy_native_timestamps.is_none(), "播种完就清掉");
        assert_eq!(
            parsed.asr_timing_of(ModelId::FluidSpeechPro),
            AsrTiming::Aligner(ModelId::default_aligner()),
            "旧开关关着时，自带时间轴的卡也得走外挂对齐器"
        );

        // 旧配置没有这个字段时按「开」处理。
        let mut plain: Settings =
            serde_json::from_str(r#"{"language":"zh"}"#).expect("legacy config parses");
        plain.aligner_model = ModelId::QwenAlignUltra.as_str().into();
        plain.normalize();
        assert_eq!(
            plain.asr_timing_of(ModelId::FluidSpeechPro),
            AsrTiming::Builtin
        );
    }

    #[test]
    fn clean_mode_is_remembered_per_card() {
        // 每张转写卡各自记口语净化：拨一卡不连累其他卡。
        let mut s = Settings::default();
        assert!(!s.clean_mode_of(ModelId::FluidSpeechPro), "默认关");
        s.set_clean_mode_for(ModelId::FluidSpeechPro, true);
        assert!(s.clean_mode_of(ModelId::FluidSpeechPro));
        assert!(
            !s.clean_mode_of(ModelId::CohereTranscribe2B),
            "拨 Fluid 不该连累 Cohere"
        );
        assert!(!s.clean_mode_of(ModelId::CohereTranscribeNano));

        // 量化版与原版同一张卡：用量化版 id 写、按原版 id 读到同一个值。
        s.set_clean_mode_for(ModelId::CohereTranscribe2BInt8, true);
        assert!(s.clean_mode_of(ModelId::CohereTranscribe2B));
        assert!(!s.clean_mode_of(ModelId::CohereTranscribeNano));

        // 没记过的卡沿用旧全局开关（老存档只有全局值，不逐卡猜）。
        let mut legacy = Settings {
            clean_mode: true,
            ..Settings::default()
        };
        assert!(legacy.clean_mode_of(ModelId::FluidSpeechPro));
        legacy.set_clean_mode_for(ModelId::FluidSpeechPro, false);
        assert!(
            !legacy.clean_mode_of(ModelId::FluidSpeechPro),
            "显式记过之后以单卡为准"
        );
        assert!(
            legacy.clean_mode_of(ModelId::CohereTranscribe2B),
            "其他卡还吃全局兜底"
        );
    }

    #[test]
    fn native_timestamps_decide_whether_an_aligner_is_needed() {
        // 以没有原生时间轴的 Qwen 0.6B 为样本：判据本身与默认模型无关。
        let s = Settings {
            asr_model: QWEN3_ASR_06B.into(),
            ..Settings::default()
        };
        assert!(!s.uses_native_timestamps(), "Qwen3-ASR 没有原生时间轴");
        assert!(s.needs_external_aligner(None), "默认要 SRT，就要打轴");

        let txt_only = Settings {
            asr_model: QWEN3_ASR_06B.into(),
            output_srt: false,
            output_ass: false,
            output_txt: true,
            ..Settings::default()
        };
        assert!(!txt_only.needs_external_aligner(None));

        let export_words = crate::asr::ProcessExportOptions {
            words_json: Some(PathBuf::from("aligned.json")),
            timeline_json: false,
            timeline_cache: None,
        };
        let export_timeline = crate::asr::ProcessExportOptions {
            words_json: None,
            timeline_json: true,
            timeline_cache: None,
        };
        let plain = crate::asr::ProcessExportOptions {
            words_json: None,
            timeline_json: false,
            timeline_cache: None,
        };
        assert!(txt_only.needs_external_aligner(Some(&export_words)));
        assert!(txt_only.needs_external_aligner(Some(&export_timeline)));
        assert!(!txt_only.needs_external_aligner(Some(&plain)));

        let json_only = Settings {
            asr_model: QWEN3_ASR_06B.into(),
            output_srt: false,
            output_txt: true,
            output_json: true,
            ..Settings::default()
        };
        assert!(
            json_only.needs_external_aligner(None),
            "只开 JSON 也是带时间轴的产物，同样要打轴——预检不能比管线宽松"
        );
    }

    #[test]
    fn each_transcription_model_keeps_its_own_timing() {
        let mut s = Settings::default();
        s.normalize();
        s.set_asr_timing(
            ModelId::Qwen3Asr06B,
            AsrTiming::Aligner(ModelId::OmniAsrCtc300M),
        );
        s.set_asr_timing(ModelId::FluidSpeechPro, AsrTiming::Builtin);
        s.select_asr_model(ModelId::FluidSpeechPro);
        assert!(s.uses_native_timestamps(), "Fluid 记的是内置时间轴");
        assert_eq!(
            s.asr_timing_of(ModelId::Qwen3Asr06B),
            AsrTiming::Aligner(ModelId::OmniAsrCtc300M),
            "切到 Fluid 不能改掉 Qwen 记下的时间轴"
        );

        s.select_asr_model(ModelId::Qwen3Asr06B);
        assert!(!s.uses_native_timestamps());
        assert_eq!(s.effective_aligner(), Some(ModelId::OmniAsrCtc300M));

        s.select_asr_model(ModelId::FluidSpeechPro);
        assert!(s.uses_native_timestamps(), "再回到 Fluid 仍是内置");
    }

    #[test]
    fn available_languages_follow_the_selected_models() {
        let mut s = Settings::default();
        s.select_asr_model(ModelId::Qwen3Asr06B);
        let langs = s.available_languages();
        assert_eq!(langs.ids, crate::lang::QWEN_ALIGN_LANGUAGE_IDS);
        assert!(
            langs.supports_auto,
            "Qwen3-ASR 自己会检测，并把语种交给 ForcedAligner Ultra"
        );
        assert!(langs.contains("zh"));
        assert!(!langs.contains("nl"), "Qwen 对齐模型不认识荷兰语");

        s.select_aligner_model(ModelId::OmniAsrCtc300M);
        let transcript = s.available_languages_for_transcript();
        assert_eq!(transcript.ids.len(), crate::lang::ALL_LANGUAGES.len());
        assert!(transcript.supports_auto);
        assert_eq!(transcript.default_language(), crate::lang::LANG_AUTO);

        assert!(s.asr_supports_batch());
        assert!(!s.asr_supports_clean_mode());
        assert!(s.supports_hotwords_for("zh"));
        assert!(!s.supports_hotwords_for("ja"));
        assert!(s.needs_sensevoice_for("zh"));
        assert!(!s.needs_sensevoice_for("ja"));
    }

    #[test]
    fn fluid_pairing_bounds_the_language_set_by_the_timestamps_switch() {
        let mut s = Settings {
            asr_model: crate::model::FLUID_SPEECH_PRO.into(),
            language: "en".into(),
            ..Settings::default()
        };
        assert!(s.uses_native_timestamps(), "Fluid 默认开着自带时间轴");
        assert_eq!(s.available_languages().ids, crate::lang::FLUID_LANGUAGE_IDS);
        assert!(s.available_languages().supports_auto);

        s.select_aligner_model(ModelId::QwenAlignUltra);
        let paired = s.available_languages();
        assert_eq!(
            paired.ids,
            ["en", "fr", "de", "it", "es", "pt", "ru"],
            "Fluid 搭 ForcedAligner Ultra 只剩 7 种"
        );
        assert!(
            !paired.supports_auto,
            "Fluid 交不出检测到的语种，auto 必须收回"
        );

        s.select_aligner_model(ModelId::OmniAsrCtc300M);
        let ctc = s.available_languages();
        assert_eq!(ctc.ids, crate::lang::FLUID_LANGUAGE_IDS);
        assert!(ctc.supports_auto);
        assert!(
            s.needs_external_aligner(None),
            "关掉自带时间轴就得外挂对齐模型"
        );
    }

    #[test]
    fn reconcile_language_falls_back_when_the_models_cannot_take_it() {
        let mut s = Settings {
            language: "uk".into(),
            ..Settings::default()
        };
        s.select_asr_model(ModelId::Qwen3Asr06B);
        assert_eq!(
            s.reconcile_language_for_models(),
            Some("auto".to_string()),
            "乌克兰语不在 Qwen 的 30 种里，就落到可用集合的默认语种（Qwen 能自动识别）"
        );
        assert_eq!(s.language, "auto");
        assert_eq!(
            s.reconcile_language_for_models(),
            None,
            "已经合法了，第二次不该再改"
        );

        let mut ok = Settings {
            language: "ja".into(),
            ..Settings::default()
        };
        assert_eq!(ok.reconcile_language_for_models(), None);
        assert_eq!(ok.language, "ja", "合法的语种不得被动");

        let mut nl = Settings {
            language: "nl".into(),
            ..Settings::default()
        };
        nl.select_asr_model(ModelId::Qwen3Asr06B);
        assert_eq!(nl.reconcile_language_for_models(), Some("auto".to_string()));

        let mut nl_ctc = Settings {
            language: "nl".into(),
            ..Settings::default()
        };
        nl_ctc.select_asr_model(ModelId::Qwen3Asr06B);
        nl_ctc.select_aligner_model(ModelId::OmniAsrCtc300M);
        assert_eq!(nl_ctc.reconcile_language_for_models(), None);
        assert_eq!(nl_ctc.language, "nl");

        let mut noisy = Settings {
            language: "uk".into(),
            ..Settings::default()
        };
        let mut notes = Vec::new();
        noisy.normalize_with_notes(&mut notes);
        assert_eq!(noisy.language, "auto");
        assert!(
            notes.iter().any(|n| n.contains("language unsupported")),
            "{notes:?}"
        );

        let mut zh = Settings::default();
        let mut notes = Vec::new();
        zh.normalize_with_notes(&mut notes);
        assert_eq!(zh.language, "zh");
        assert!(!notes.iter().any(|n| n.contains("language unsupported")));
    }

    #[test]
    fn can_start_for_refuses_a_language_the_models_do_not_take() {
        let root =
            std::env::temp_dir().join(format!("oneasr_lang_gate_{}_{}", std::process::id(), "nl"));
        let _ = std::fs::remove_dir_all(&root);
        let asr = crate::model::testing::install_catalog_dir(ModelId::Qwen3Asr06B, &root);
        let align = crate::model::testing::install_catalog_dir(ModelId::QwenAlignUltra, &root);

        let s = Settings {
            asr_model: QWEN3_ASR_06B.into(),
            asr_model_dir: asr,
            aligner_model_dir: align,
            output_srt: true,
            ..Settings::default()
        };

        assert!(s.can_start_for("zh").is_ok(), "{:?}", s.can_start_for("zh"));
        assert!(s.can_start_for("ja").is_ok(), "Qwen 认日语");

        let err = crate::i18n::with_ui_lang(crate::i18n::UiLang::Zh, || {
            s.can_start_for("uk").unwrap_err()
        });
        assert!(err.contains("uk"), "报错要点名是哪个语种：{err}");
        assert!(
            err.contains("Qwen3-ASR 0.6B"),
            "报错要点名是哪个模型：{err}"
        );

        let err_en = crate::i18n::with_ui_lang(crate::i18n::UiLang::En, || {
            s.can_start_for("uk").unwrap_err()
        });
        assert!(
            err_en.contains("not supported") && err_en.contains("Qwen3-ASR 0.6B"),
            "{err_en}"
        );

        let err_aligner = crate::i18n::with_ui_lang(crate::i18n::UiLang::Zh, || {
            s.can_start_for("nl").unwrap_err()
        });
        assert!(
            err_aligner.contains("ForcedAligner Ultra"),
            "锅要算到只会 11 种的对齐模型头上：{err_aligner}"
        );

        let mut s = s.clone();
        s.language = "uk".into();
        assert!(s.can_start().is_err());
        s.language = "zh".into();
        assert!(s.can_start().is_ok(), "{:?}", s.can_start());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn can_start_for_blames_the_aligner_when_only_the_aligner_rejects() {
        struct Guard(PathBuf);
        impl Drop for Guard {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let guard = Guard(std::env::temp_dir().join(format!(
            "oneasr_lang_gate_fluid_{}_{}",
            std::process::id(),
            "nl"
        )));
        let asr = crate::model::testing::install_catalog_dir(
            crate::model::ModelId::FluidSpeechPro,
            &guard.0,
        );
        let align = crate::model::testing::install_catalog_dir(
            crate::model::ModelId::QwenAlignUltra,
            &guard.0,
        );

        let mut s = Settings {
            asr_model: crate::model::FLUID_SPEECH_PRO.into(),
            asr_model_dir: asr,
            output_srt: true,
            ..Settings::default()
        };
        s.set_model_dir(crate::model::ModelId::QwenAlignUltra, align);
        s.select_aligner_model(crate::model::ModelId::QwenAlignUltra);

        assert!(s.can_start_for("en").is_ok(), "7 种共用语种都该能跑");
        let err = crate::i18n::with_ui_lang(crate::i18n::UiLang::Zh, || {
            s.can_start_for("nl").unwrap_err()
        });
        assert!(err.contains("nl"), "报错要点名是哪个语种：{err}");
        assert!(
            err.contains("ForcedAligner Ultra"),
            "拒绝的是对齐模型，报错就该写它：{err}"
        );
        assert!(
            !err.contains("Fluid Speech Pro"),
            "不要拿已经支持荷兰语的 ASR 顶罪：{err}"
        );

        s.set_asr_timing(crate::model::ModelId::FluidSpeechPro, AsrTiming::Builtin);
        assert!(s.can_start_for("nl").is_ok(), "{:?}", s.can_start_for("nl"));
    }

    #[test]
    fn sensevoice_custom_dir_and_reset_survive_normalize() {
        let custom = std::env::temp_dir().join("oneasr-custom-sensevoice-dir");
        let mut s = Settings::default();
        s.set_model_dir(ModelId::SenseVoiceSmall, custom.clone());
        s.normalize();
        assert_eq!(
            s.model_dir(ModelId::SenseVoiceSmall),
            custom,
            "设置自定义 SenseVoice 目录后 normalize 不能把它清回默认"
        );
        assert_eq!(s.resolved_sensevoice_model_dir(), custom);

        s.reset_model_dir(ModelId::SenseVoiceSmall);
        s.normalize();
        assert_ne!(
            s.model_dir(ModelId::SenseVoiceSmall),
            custom,
            "重置 SenseVoice 目录后 normalize 不能把旧自定义路径复活"
        );
        assert!(!s.model_dir_is_custom(ModelId::SenseVoiceSmall));
    }

    #[test]
    fn keybindings_default_empty_and_omitted_from_json() {
        let s = Settings::default();
        assert!(s.keybindings.is_empty());
        let text = serde_json::to_string(&s).expect("serialize default settings");
        assert!(
            !text.contains("keybindings"),
            "空覆盖表不该写回 JSON：{text}"
        );
    }

    #[test]
    fn keybindings_round_trip_sparsely() {
        let mut s = Settings::default();
        s.keybindings
            .insert("play-toggle".to_owned(), "shift-p".to_owned());
        s.keybindings
            .insert("cue-merge".to_owned(), "cmd-alt-m".to_owned());
        let text = serde_json::to_string(&s).expect("serialize settings");
        assert!(text.contains("keybindings"), "有覆盖时必须写出：{text}");
        let parsed = Settings::parse(&text).expect("parse settings");
        assert_eq!(parsed.keybindings, s.keybindings);

        // 清空后再次写出，字段必须重新消失。
        let mut cleared = parsed;
        cleared.keybindings.clear();
        let text = serde_json::to_string(&cleared).expect("serialize cleared settings");
        assert!(
            !text.contains("keybindings"),
            "清空覆盖后字段不该残留：{text}"
        );
    }

    #[test]
    fn legacy_settings_without_keybindings_loads_empty_overrides() {
        let parsed: Settings = serde_json::from_str("{}").expect("empty settings object");
        assert!(parsed.keybindings.is_empty());
        let parsed = Settings::parse(r#"{"sound":false}"#).expect("legacy settings");
        assert!(!parsed.sound);
        assert!(parsed.keybindings.is_empty());
    }
}

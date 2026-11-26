use crate::i18n::Str;

/// 「自动识别语种」的规范 id。它不是一种语言，所以不在 `ALL_LANGUAGES` 里：
/// 只有声明了 `auto_detect` 的模型才接受它（见 `model::LanguageCapability`）。
pub const LANG_AUTO: &str = "auto";

pub fn is_auto_language(raw: &str) -> bool {
    raw.trim().eq_ignore_ascii_case(LANG_AUTO)
}

#[derive(Debug, Clone, Copy)]
pub struct SourceLanguage {
    pub id: &'static str,

    pub short: &'static str,

    pub label: &'static str,

    /// 双语显示名。`label` 是母语写法（统计图例用），这里按界面语言取称呼。
    pub display: Str,
}

const fn lang(
    id: &'static str,
    short: &'static str,
    label: &'static str,
    display_zh: &'static str,
    display_en: &'static str,
) -> SourceLanguage {
    SourceLanguage {
        id,
        short,
        label,
        display: Str::new(display_zh, display_en),
    }
}

/// Qwen3-ASR 的 11 种语言（`SOURCE_LANGUAGES` 的同一批）。
pub const QWEN_LANGUAGE_IDS: &[&str] = &[
    "zh", "en", "yue", "ja", "ko", "fr", "de", "it", "es", "pt", "ru",
];

/// 即将接入的 Fluid Speech Pro 的 25 种欧洲语言：`en/fr/de/it/es/pt/ru` 再加 18 种。
pub const FLUID_LANGUAGE_IDS: &[&str] = &[
    "en", "fr", "de", "it", "es", "pt", "ru", "nl", "pl", "uk", "cs", "sv", "da", "fi", "el", "hu",
    "ro", "bg", "hr", "et", "lv", "lt", "mt", "sk", "sl",
];

/// SenseVoice 粗转写（热词召回）认识的语言。
pub const SENSEVOICE_LANGUAGE_IDS: &[&str] = &["zh", "yue", "en", "ja", "ko"];

const ALL_LANGUAGES_TABLE: [SourceLanguage; 29] = [
    lang(
        "zh",
        "中文",
        "中文普通话",
        "中文普通话",
        "Chinese (Mandarin)",
    ),
    lang("en", "EN", "English", "English", "English"),
    lang("yue", "粤", "粤语", "粤语", "Cantonese"),
    lang("ja", "JA", "日本語", "日本語", "Japanese"),
    lang("ko", "KO", "한국어", "한국어", "Korean"),
    lang("fr", "FR", "Français", "Français", "French"),
    lang("de", "DE", "Deutsch", "Deutsch", "German"),
    lang("it", "IT", "Italiano", "Italiano", "Italian"),
    lang("es", "ES", "Español", "Español", "Spanish"),
    lang("pt", "PT", "Português", "Português", "Portuguese"),
    lang("ru", "RU", "Русский", "Русский", "Russian"),
    lang("nl", "NL", "Nederlands", "荷兰语", "Dutch"),
    lang("pl", "PL", "Polski", "波兰语", "Polish"),
    lang("uk", "UK", "Українська", "乌克兰语", "Ukrainian"),
    lang("cs", "CS", "Čeština", "捷克语", "Czech"),
    lang("sv", "SV", "Svenska", "瑞典语", "Swedish"),
    lang("da", "DA", "Dansk", "丹麦语", "Danish"),
    lang("fi", "FI", "Suomi", "芬兰语", "Finnish"),
    lang("el", "EL", "Ελληνικά", "希腊语", "Greek"),
    lang("hu", "HU", "Magyar", "匈牙利语", "Hungarian"),
    lang("ro", "RO", "Română", "罗马尼亚语", "Romanian"),
    lang("bg", "BG", "Български", "保加利亚语", "Bulgarian"),
    lang("hr", "HR", "Hrvatski", "克罗地亚语", "Croatian"),
    lang("et", "ET", "Eesti", "爱沙尼亚语", "Estonian"),
    lang("lv", "LV", "Latviešu", "拉脱维亚语", "Latvian"),
    lang("lt", "LT", "Lietuvių", "立陶宛语", "Lithuanian"),
    lang("mt", "MT", "Malti", "马耳他语", "Maltese"),
    lang("sk", "SK", "Slovenčina", "斯洛伐克语", "Slovak"),
    lang("sl", "SL", "Slovenščina", "斯洛文尼亚语", "Slovenian"),
];

/// 语言注册表全表（29 种），顺序就是界面上的展示顺序。
pub const ALL_LANGUAGES: &[SourceLanguage] = &ALL_LANGUAGES_TABLE;

/// 常量的切片下标还不是 const 操作，用一个 const fn 取前 N 条。
const fn head_languages<const N: usize>(
    all: &'static [SourceLanguage],
) -> &'static [SourceLanguage] {
    let (head, _) = all.split_at(N);
    head
}

/// 设置页与任务行下拉框当前的 11 种语言（Qwen3-ASR 的语种集）。
/// 保留它只为兼容现有界面；改成按模型动态取用 `available_languages()`。
pub const SOURCE_LANGUAGES: &[SourceLanguage] = head_languages::<11>(ALL_LANGUAGES);

pub fn default_source_language() -> String {
    "zh".into()
}

pub fn source_language_by_id(id: &str) -> Option<&'static SourceLanguage> {
    let key = to_lang_key(id);
    ALL_LANGUAGES.iter().find(|l| l.id == key)
}

pub fn normalize_source_language(raw: &str) -> String {
    if is_auto_language(raw) {
        return LANG_AUTO.into();
    }
    source_language_by_id(raw)
        .map(|l| l.id.to_string())
        .unwrap_or_else(default_source_language)
}

pub fn to_lang_key(raw: &str) -> String {
    let s = raw.trim().to_ascii_lowercase();
    if s.is_empty() || s == "unknown" || s == "forced" {
        return default_source_language();
    }
    let head = s.split(['-', '_']).next().unwrap_or(&s);
    match head {
        LANG_AUTO => LANG_AUTO.into(),
        "en" | "english" => "en".into(),
        "zh" | "chinese" | "cmn" | "mandarin" => "zh".into(),
        "yue" | "cantonese" => "yue".into(),
        "ja" | "japanese" => "ja".into(),
        "ko" | "korean" => "ko".into(),
        "fr" | "french" => "fr".into(),
        "de" | "german" => "de".into(),
        "es" | "spanish" => "es".into(),
        "pt" | "portuguese" => "pt".into(),
        "it" | "italian" => "it".into(),
        "ru" | "russian" => "ru".into(),
        "nl" | "dutch" => "nl".into(),
        "pl" | "polish" => "pl".into(),
        "uk" | "ukrainian" => "uk".into(),
        "cs" | "czech" => "cs".into(),
        "sv" | "swedish" => "sv".into(),
        "da" | "danish" => "da".into(),
        "fi" | "finnish" => "fi".into(),
        "el" | "greek" => "el".into(),
        "hu" | "hungarian" => "hu".into(),
        "ro" | "romanian" => "ro".into(),
        "bg" | "bulgarian" => "bg".into(),
        "hr" | "croatian" => "hr".into(),
        "et" | "estonian" => "et".into(),
        "lv" | "latvian" => "lv".into(),
        "lt" | "lithuanian" => "lt".into(),
        "mt" | "maltese" => "mt".into(),
        "sk" | "slovak" => "sk".into(),
        "sl" | "slovenian" => "sl".into(),
        "ar" | "arabic" => "ar".into(),
        "th" | "thai" => "th".into(),
        other => other.to_string(),
    }
}

/// Qwen3-ASR 的 prompt 只认这几个英文名。它和 `display.en` 不是一回事
/// （中文是 `Chinese` 而不是 `Chinese (Mandarin)`），所以单独成表。
fn qwen_prompt_label(key: &str) -> Option<&'static str> {
    Some(match key {
        "zh" => "Chinese",
        "en" => "English",
        "yue" => "Cantonese",
        "ja" => "Japanese",
        "ko" => "Korean",
        "fr" => "French",
        "de" => "German",
        "it" => "Italian",
        "es" => "Spanish",
        "pt" => "Portuguese",
        "ru" => "Russian",
        _ => return None,
    })
}

pub fn to_qwen_language_label(raw: &str) -> String {
    let key = to_lang_key(raw);
    if let Some(label) = qwen_prompt_label(&key) {
        return label.to_string();
    }

    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "Chinese".into();
    }
    let mut c = key.chars();
    match c.next() {
        None => "Chinese".into(),
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_list_matches_aligner_eleven() {
        assert_eq!(SOURCE_LANGUAGES.len(), 11);
        assert_eq!(SOURCE_LANGUAGES[0].id, "zh");
        let head: Vec<&str> = SOURCE_LANGUAGES.iter().map(|l| l.id).collect();
        let all: Vec<&str> = ALL_LANGUAGES[..11].iter().map(|l| l.id).collect();
        assert_eq!(
            head, all,
            "SOURCE_LANGUAGES 必须是全表的前 11 条（不另抄一份）"
        );
    }

    #[test]
    fn registry_has_every_language_once_and_in_order() {
        assert_eq!(ALL_LANGUAGES.len(), 29);

        let mut seen = std::collections::HashSet::new();
        for row in ALL_LANGUAGES {
            assert!(seen.insert(row.id), "{} 重复登记", row.id);
            assert!(!row.short.is_empty(), "{} 缺短名", row.id);
            assert!(!row.label.is_empty(), "{} 缺母语名", row.id);
            assert!(!row.display.zh.is_empty(), "{} 缺中文显示名", row.id);
            assert!(!row.display.en.is_empty(), "{} 缺英文显示名", row.id);
            assert!(!is_auto_language(row.id), "auto 不是一种语言，不该进注册表");
        }

        let ids: Vec<&str> = ALL_LANGUAGES.iter().map(|l| l.id).collect();
        assert_eq!(
            &ids[..11],
            QWEN_LANGUAGE_IDS,
            "前 11 条必须与 QWEN_LANGUAGE_IDS 同序（界面上的既有顺序）"
        );
        assert_eq!(
            ids[11..],
            [
                "nl", "pl", "uk", "cs", "sv", "da", "fi", "el", "hu", "ro", "bg", "hr", "et", "lv",
                "lt", "mt", "sk", "sl"
            ],
            "后 18 条是欧洲语言，顺序跟着产品清单"
        );
    }

    #[test]
    fn language_sets_are_subsets_of_the_registry() {
        assert_eq!(QWEN_LANGUAGE_IDS.len(), 11);
        assert_eq!(SENSEVOICE_LANGUAGE_IDS.len(), 5);
        assert_eq!(FLUID_LANGUAGE_IDS.len(), 25);

        for id in [
            QWEN_LANGUAGE_IDS,
            SENSEVOICE_LANGUAGE_IDS,
            FLUID_LANGUAGE_IDS,
        ]
        .into_iter()
        .flatten()
        {
            assert!(
                ALL_LANGUAGES.iter().any(|l| l.id == *id),
                "{id} 不在 ALL_LANGUAGES 里"
            );
        }
    }

    #[test]
    fn fluid_set_is_the_seven_wide_languages_plus_the_new_eighteen() {
        for id in ["en", "fr", "de", "it", "es", "pt", "ru"] {
            assert!(FLUID_LANGUAGE_IDS.contains(&id), "{id} 该在 Fluid 名单里");
        }
        assert!(
            !FLUID_LANGUAGE_IDS.contains(&"zh"),
            "Fluid Speech Pro 不支持中文，别把它塞进名单"
        );
        assert!(
            !FLUID_LANGUAGE_IDS.contains(&"yue"),
            "粤语同样不在 Fluid 名单里"
        );

        let mut seen = std::collections::HashSet::new();
        for id in FLUID_LANGUAGE_IDS {
            assert!(seen.insert(*id), "{id} 在 Fluid 名单里重复");
        }
    }

    #[test]
    fn fluid_set_carries_no_cjk_language() {
        // 中文 / 粤语 / 日文 / 韩文都不在 25 种里：名单写错最容易多塞一个东亚语种。
        for id in FLUID_LANGUAGE_IDS {
            let row = ALL_LANGUAGES
                .iter()
                .find(|l| l.id == *id)
                .unwrap_or_else(|| panic!("{id} 不在注册表里"));
            let cjk = row
                .label
                .chars()
                .any(|c| matches!(c as u32, 0x4E00..=0x9FFF | 0x3040..=0x30FF | 0xAC00..=0xD7AF));
            assert!(!cjk, "{}（{}）不该出现在 Fluid 名单里", id, row.label);
        }
    }

    #[test]
    fn auto_is_its_own_key_and_never_a_language() {
        assert!(is_auto_language("auto"));
        assert!(is_auto_language(" AUTO "));
        assert!(!is_auto_language("automatic"));
        assert_eq!(to_lang_key("auto"), LANG_AUTO);
        assert_eq!(to_lang_key("Auto"), LANG_AUTO);
        assert_eq!(normalize_source_language("auto"), LANG_AUTO);
        assert_eq!(normalize_source_language("AUTO"), LANG_AUTO);
        assert!(
            source_language_by_id(LANG_AUTO).is_none(),
            "auto 不是注册表里的语言"
        );
        // Qwen 没有 auto 模式：这里只是把未知键首字母大写（管线不会把 auto 喂给它，
        // `Settings::reconcile_language_for_models` 会先把它换回一个具体语种）。
        assert_eq!(to_qwen_language_label("auto"), "Auto");
        for row in ALL_LANGUAGES {
            assert_ne!(row.id, LANG_AUTO);
        }
    }

    #[test]
    fn maps_qwen_labels() {
        assert_eq!(to_lang_key("Japanese"), "ja");
        assert_eq!(to_lang_key("English"), "en");
        assert_eq!(to_lang_key("zh-CN"), "zh");
        assert_eq!(to_qwen_language_label("ja"), "Japanese");
        assert_eq!(to_qwen_language_label("zh"), "Chinese");
        assert_eq!(to_qwen_language_label(""), "Chinese");
        assert_eq!(normalize_source_language("JA"), "ja");
        assert_eq!(normalize_source_language("nope"), "zh");
        assert_eq!(normalize_source_language(""), "zh");
    }

    #[test]
    fn maps_the_european_names_and_codes() {
        let pairs = [
            ("nl", "dutch", "Dutch"),
            ("pl", "polish", "Polish"),
            ("uk", "ukrainian", "Ukrainian"),
            ("cs", "czech", "Czech"),
            ("sv", "swedish", "Swedish"),
            ("da", "danish", "Danish"),
            ("fi", "finnish", "Finnish"),
            ("el", "greek", "Greek"),
            ("hu", "hungarian", "Hungarian"),
            ("ro", "romanian", "Romanian"),
            ("bg", "bulgarian", "Bulgarian"),
            ("hr", "croatian", "Croatian"),
            ("et", "estonian", "Estonian"),
            ("lv", "latvian", "Latvian"),
            ("lt", "lithuanian", "Lithuanian"),
            ("mt", "maltese", "Maltese"),
            ("sk", "slovak", "Slovak"),
            ("sl", "slovenian", "Slovenian"),
        ];
        for (id, english, display_en) in pairs {
            assert_eq!(to_lang_key(id), id);
            assert_eq!(to_lang_key(english), id, "{english} 没归到 {id}");
            assert_eq!(
                to_lang_key(&format!("{id}-XX")),
                id,
                "带地区后缀要按主语言归"
            );
            assert_eq!(normalize_source_language(english), id);
            let row = source_language_by_id(id).unwrap_or_else(|| panic!("{id} 不在注册表里"));
            assert_eq!(row.display.en, display_en);
        }
    }

    #[test]
    fn source_language_by_id_searches_the_whole_registry() {
        // 第 12 条之后是新加的欧洲语言：只查前 11 条的旧实现会在这里返回 None。
        assert_eq!(
            source_language_by_id("nl").map(|l| l.label),
            Some("Nederlands")
        );
        assert_eq!(source_language_by_id("SL").map(|l| l.id), Some("sl"));
        assert!(source_language_by_id("nope").is_none());
    }
}

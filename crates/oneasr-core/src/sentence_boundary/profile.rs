use std::collections::HashSet;
use std::sync::OnceLock;

use jieba_rs::{Jieba, TokenizeMode};

use super::preset::SubtitleLengthPreset;

pub(super) struct DefaultAdvisor;

impl DefaultAdvisor {
    #[inline]
    fn is_word_boundary(&self, _: usize) -> Option<bool> {
        None
    }
}

pub(super) struct JiebaAdvisor {
    boundaries: HashSet<usize>,
}

impl JiebaAdvisor {
    fn new(span_text: &str) -> Self {
        static JIEBA: OnceLock<Jieba> = OnceLock::new();
        let jieba = JIEBA.get_or_init(Jieba::new);
        let tokens = jieba.tokenize(span_text, TokenizeMode::Default, true);

        let boundaries: HashSet<usize> = tokens.iter().map(|t| t.byte_end).collect();
        Self { boundaries }
    }

    fn is_word_boundary(&self, byte_offset: usize) -> Option<bool> {
        if self.boundaries.contains(&byte_offset) {
            Some(true)
        } else {
            Some(false)
        }
    }
}

pub(super) enum Advisor {
    Default(DefaultAdvisor),
    Jieba(JiebaAdvisor),
}

impl Advisor {
    #[inline]
    pub(super) fn is_word_boundary(&self, byte_offset: usize) -> Option<bool> {
        match self {
            Advisor::Default(a) => a.is_word_boundary(byte_offset),
            Advisor::Jieba(a) => a.is_word_boundary(byte_offset),
        }
    }
}

pub(super) trait LanguageProfile {
    fn key(&self) -> &'static str;

    fn abbreviations(&self) -> &'static [&'static str];

    fn connectors(&self) -> &'static [&'static str];

    fn word_boundary_advisor(&self, span_text: &str) -> Advisor;

    fn token_units(&self, token: &str) -> f64;

    fn source_limit(&self, preset: SubtitleLengthPreset) -> u32;

    fn source_char_limit(&self, preset: SubtitleLengthPreset) -> f64;

    fn function_words_left(&self) -> &'static [&'static str] {
        &[]
    }

    fn uses_punkt_sentence_boundary(&self) -> bool {
        false
    }

    fn is_char_based(&self) -> bool;

    fn length_grace_units(&self) -> f64 {
        super::boundary_rules::LENGTH_GRACE_UNITS
    }

    fn force_unit_ceiling(&self, limit: f64) -> f64 {
        limit
    }
}

pub(super) fn profile_for_lang(lang: &str) -> Box<dyn LanguageProfile> {
    match language_key(lang).as_str() {
        "zh" | "yue" => Box::new(ChineseProfile),
        "ja" => Box::new(JapaneseProfile),
        "ko" => Box::new(KoreanProfile),
        "en" => Box::new(EnglishProfile),
        "fr" => Box::new(FrenchProfile),
        "de" => Box::new(GermanProfile),
        "es" => Box::new(SpanishProfile),
        "pt" => Box::new(PortugueseProfile),
        "it" => Box::new(ItalianProfile),
        "ar" => Box::new(ArabicProfile),
        "th" => Box::new(ThaiProfile),
        _ => Box::new(DefaultProfile),
    }
}

fn language_key(lang: &str) -> String {
    let trimmed = lang.trim();
    let end = trimmed.find(['-', '_']).unwrap_or(trimmed.len());
    trimmed[..end].to_ascii_lowercase()
}

/// 整份文稿定一次的计量方式：主导文字系统决定，任务语言只兜底。
/// `language` 是喂给 profile / 预算 / 断句的语言键（`zh`/`ja`/`ko`/`th`/`en`/`fr`…/`default`），
/// `char_based` 与对应 profile 的 `is_char_based` 一致。显示、预算、智能断句、语速共用这一份。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextMeasure {
    pub language: String,
    pub char_based: bool,
}

impl TextMeasure {
    pub fn new(language: impl Into<String>, char_based: bool) -> Self {
        Self {
            language: language.into(),
            char_based,
        }
    }

    pub fn spaced(&self) -> bool {
        !self.char_based
    }
}

fn is_han_char(cp: u32) -> bool {
    matches!(cp, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x2FA1F)
}

fn is_kana_char(cp: u32) -> bool {
    matches!(cp, 0x3040..=0x30FF | 0xFF66..=0xFF9D)
}

fn is_hangul_char(cp: u32) -> bool {
    matches!(cp, 0xAC00..=0xD7AF | 0x1100..=0x11FF | 0x3130..=0x318F)
}

fn is_thai_char(cp: u32) -> bool {
    matches!(cp, 0x0E00..=0x0E7F) && !matches!(cp, 0x0E50..=0x0E59)
}

fn is_arabic_char(cp: u32) -> bool {
    matches!(cp, 0x0600..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF)
}

fn is_latin_char(cp: u32) -> bool {
    matches!(
        cp,
        0x0041..=0x005A
            | 0x0061..=0x007A
            | 0x00AA
            | 0x00BA
            | 0x00C0..=0x00FF
            | 0x0100..=0x024F
            | 0x1E00..=0x1EFF
            | 0x2C60..=0x2C7F
            | 0xA720..=0xA7FF
            | 0xAB30..=0xAB6F
            | 0xFF21..=0xFF3A
            | 0xFF41..=0xFF5A
    )
}

/// 按整份文稿的主导文字系统定计量，任务语言只在没有字母信号（纯数字/标点/空白）
/// 或拉丁语种本身无法靠脚本区分时兜底。正文与任务语言相反时以正文为准。
///
/// 计数只数字母（数字不参与主导判断，免得 `2025年…` 被数字带偏）；「主导」沿用
/// 旧 `text_stats` 的四倍门槛：某脚本的字母数 ≥ 空格分词语言字母数的四分之一
/// 且不被汉字压过。俄/阿/希伯来等非拉丁空格语言一律按词，不再因 ASCII 字母少
/// 被误判成中文按字。仅汉字的日文（无假名）靠任务语言 `ja` 兜底区分，自动模式
/// 下按中文处理（两者预算上限相同，只差断句连接词）。
pub fn measure_text(text: &str, task_language: &str) -> TextMeasure {
    let (mut han, mut kana, mut hangul, mut thai, mut latin, mut arabic, mut other_letters) =
        (0usize, 0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
    for ch in text.chars() {
        let cp = ch as u32;
        if is_kana_char(cp) {
            kana += 1;
        } else if is_hangul_char(cp) {
            hangul += 1;
        } else if is_thai_char(cp) {
            thai += 1;
        } else if is_han_char(cp) {
            han += 1;
        } else if ch.is_alphabetic() {
            if is_latin_char(cp) {
                latin += 1;
            } else if is_arabic_char(cp) {
                arabic += 1;
            } else {
                other_letters += 1;
            }
        }
    }
    let spaced_letters = latin + arabic + other_letters;
    let task_key = language_key(task_language);
    let task_profile = profile_for_lang(task_language);

    if kana > 0 && kana * 4 >= han && kana * 4 >= spaced_letters && kana >= hangul && kana >= thai {
        return TextMeasure::new("ja", true);
    }
    if hangul > 0
        && hangul * 4 >= han
        && hangul * 4 >= spaced_letters
        && hangul > kana
        && hangul >= thai
    {
        return TextMeasure::new("ko", true);
    }
    if thai > 0 && thai * 4 >= han && thai * 4 >= spaced_letters {
        return TextMeasure::new("th", true);
    }
    if han > 0 && han * 4 >= spaced_letters {
        // 纯汉字分不出中/日：任务语言是日语才按日文走，其余（中文/粤语/自动）按中文。
        return TextMeasure::new(if task_key == "ja" { "ja" } else { "zh" }, true);
    }
    if spaced_letters > 0 {
        // 空格分词语言按词，但计量语言键必须由正文脚本决定、任务语言只在
        // 拉丁语种内部区分：拉丁正文 + 专用拉丁 profile 用任务语言，拉丁正文
        // + 拉丁脚本的 DefaultProfile 语言保持 default（其连接词/功能词表
        // 是为这些语言准备的，不能改写成 en），其余一律 en；阿拉伯脚本正文
        // 用 ar（波斯语 fa 用 default），西里尔/希伯来等其余脚本用 default。
        // 反过来也一样：拉丁正文不能因任务语言是 ar/ru 就套用其 profile。
        if latin >= arabic && latin >= other_letters {
            let language = match task_key.as_str() {
                "en" | "fr" | "de" | "es" | "pt" | "it" => task_key.as_str(),
                "nl" | "pl" | "cs" | "sv" | "da" | "fi" | "hu" | "ro" | "hr" | "et" | "lv"
                | "lt" | "mt" | "sk" | "sl" | "id" | "vi" | "tr" | "ms" | "fil" => "default",
                _ => "en",
            };
            return TextMeasure::new(language, false);
        }
        if arabic >= other_letters {
            return TextMeasure::new(if task_key == "fa" { "default" } else { "ar" }, false);
        }
        return TextMeasure::new("default", false);
    }
    // 没有任何字母信号（空、纯数字、纯标点）：整份没有主导文字系统，用任务语言兜底。
    let language = if task_key.is_empty() || task_key == "auto" {
        "en".to_owned()
    } else {
        task_key
    };
    TextMeasure::new(language, task_profile.is_char_based())
}

const U35_SPACED_CONNECTORS: &[&str] = &[
    "y",
    "o",
    "pero",
    "porque",
    "cuando",
    "mientras",
    "entonces",
    "aunque",
    "donde",
    "sino",
    "et",
    "ou",
    "mais",
    "parce",
    "quand",
    "pendant",
    "donc",
    "alors",
    "und",
    "oder",
    "aber",
    "weil",
    "wenn",
    "während",
    "dass",
    "obwohl",
    "deshalb",
    "e",
    "mas",
    "quando",
    "enquanto",
    "então",
    "embora",
    "ma",
    "perché",
    "mentre",
    "allora",
    "però",
    "en",
    "maar",
    "omdat",
    "wanneer",
    "terwijl",
    "als",
    "och",
    "eller",
    "men",
    "för",
    "när",
    "om",
    "og",
    "fordi",
    "hvis",
    "ja",
    "tai",
    "mutta",
    "koska",
    "kun",
    "jos",
    "i",
    "lub",
    "ale",
    "ponieważ",
    "kiedy",
    "jeśli",
    "ve",
    "veya",
    "ama",
    "çünkü",
    "eğer",
    "sonra",
    "và",
    "hoặc",
    "nhưng",
    "vì",
    "khi",
    "nếu",
    "thì",
    "nên",
    "और",
    "या",
    "लेकिन",
    "क्योंकि",
    "जब",
    "यदि",
    "तो",
    "و",
    "أو",
    "لكن",
    "لأن",
    "عندما",
    "إذا",
    "ثم",
    "או",
    "אבל",
    "כי",
    "אם",
    "אז",
    "и",
    "или",
    "но",
    "потому",
    "когда",
    "если",
];

const U35_SPACED_FUNCTION_WORDS: &[&str] = &[
    "und",
    "oder",
    "aber",
    "et",
    "ou",
    "mais",
    "y",
    "o",
    "pero",
    "e",
    "mas",
    "ma",
    "però",
    "en",
    "maar",
    "och",
    "eller",
    "men",
    "og",
    "ja",
    "tai",
    "mutta",
    "i",
    "lub",
    "ale",
    "ve",
    "veya",
    "ama",
    "và",
    "hoặc",
    "nhưng",
    "и",
    "или",
    "но",
    "el",
    "la",
    "los",
    "las",
    "un",
    "una",
    "unos",
    "unas",
    "de",
    "del",
    "al",
    "por",
    "para",
    "con",
    "sin",
    "su",
    "sus",
    "mi",
    "mis",
    "tu",
    "tus",
    "es",
    "son",
    "está",
    "están",
    "se",
    "lo",
    "le",
    "les",
    "une",
    "du",
    "des",
    "au",
    "aux",
    "à",
    "par",
    "pour",
    "avec",
    "sans",
    "sur",
    "son",
    "sa",
    "ses",
    "mon",
    "ma",
    "mes",
    "ton",
    "ta",
    "tes",
    "est",
    "sont",
    "ce",
    "cet",
    "cette",
    "ces",
    "je",
    "il",
    "elle",
    "nous",
    "vous",
    "der",
    "die",
    "das",
    "den",
    "dem",
    "des",
    "ein",
    "eine",
    "einen",
    "einem",
    "einer",
    "eines",
    "von",
    "zu",
    "mit",
    "für",
    "auf",
    "aus",
    "bei",
    "nach",
    "über",
    "unter",
    "ist",
    "sind",
    "im",
    "am",
    "vom",
    "zum",
    "zur",
    "sich",
    "o",
    "os",
    "as",
    "um",
    "uma",
    "do",
    "da",
    "dos",
    "das",
    "em",
    "no",
    "na",
    "nos",
    "nas",
    "é",
    "são",
    "seu",
    "sua",
    "seus",
    "suas",
    "il",
    "gli",
    "uno",
    "della",
    "dello",
    "dei",
    "delle",
    "nel",
    "nella",
    "è",
    "sono",
    "si",
    "suo",
    "sua",
    "suoi",
    "sue",
    "het",
    "een",
    "van",
    "te",
    "voor",
    "op",
    "aan",
    "zijn",
    "của",
    "là",
    "các",
    "những",
    "một",
    "trong",
    "với",
    "để",
    "không",
    "được",
    "đã",
    "sẽ",
    "này",
    "đó",
    "का",
    "के",
    "की",
    "में",
    "से",
    "को",
    "है",
    "हैं",
    "था",
    "थे",
    "एक",
    "यह",
    "वह",
    "तो",
    "ही",
    "भी",
    "في",
    "من",
    "إلى",
    "على",
    "أن",
    "إن",
    "هذا",
    "هذه",
    "التي",
    "الذي",
    "هو",
    "هي",
    "של",
    "את",
    "על",
    "אל",
    "עם",
    "זה",
    "זו",
    "היא",
    "הוא",
    "bir",
    "bu",
    "şu",
    "ile",
    "için",
];

fn latin_char_limit_for(word_limit: u32) -> f64 {
    (f64::from(word_limit) * 5.5).round()
}

fn count_char_units(text: &str) -> usize {
    let mut total = 0usize;
    let mut in_ascii_group = false;
    for ch in text.chars() {
        if ch.is_whitespace() {
            if in_ascii_group {
                total += 1;
                in_ascii_group = false;
            }
            continue;
        }
        if ch.is_ascii_alphanumeric() {
            in_ascii_group = true;
            continue;
        }
        if in_ascii_group {
            total += 1;
            in_ascii_group = false;
        }
        if is_cjk_char(ch) || ch.is_alphanumeric() {
            total += 1;
        }
    }
    if in_ascii_group {
        total += 1;
    }
    total
}

pub(super) fn is_cjk_char(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0xAC00..=0xD7AF
    )
}

struct EnglishProfile;

const ENGLISH_ABBREVIATIONS: &[&str] = &[];

const ENGLISH_CONNECTORS: &[&str] = &[
    "and",
    "but",
    "or",
    "so",
    "because",
    "when",
    "while",
    "which",
    "that",
    "if",
    "then",
    "though",
    "although",
    "however",
    "therefore",
    "before",
    "where",
    "who",
    "what",
    "whom",
    "whose",
    "as",
    "until",
    "once",
    "since",
    "unless",
    "whereas",
];

impl LanguageProfile for EnglishProfile {
    fn key(&self) -> &'static str {
        "en"
    }
    fn abbreviations(&self) -> &'static [&'static str] {
        ENGLISH_ABBREVIATIONS
    }
    fn connectors(&self) -> &'static [&'static str] {
        ENGLISH_CONNECTORS
    }
    fn word_boundary_advisor(&self, _: &str) -> Advisor {
        Advisor::Default(DefaultAdvisor)
    }
    fn token_units(&self, token: &str) -> f64 {
        latin_token_units(token)
    }
    fn source_limit(&self, preset: SubtitleLengthPreset) -> u32 {
        match preset {
            SubtitleLengthPreset::Short => 12,
            SubtitleLengthPreset::Standard => 16,
            SubtitleLengthPreset::Loose => 20,
        }
    }
    fn source_char_limit(&self, preset: SubtitleLengthPreset) -> f64 {
        latin_char_limit_for(self.source_limit(preset))
    }
    fn uses_punkt_sentence_boundary(&self) -> bool {
        true
    }
    fn is_char_based(&self) -> bool {
        false
    }
}

struct ChineseProfile;

const CHINESE_CONNECTORS: &[&str] = &[
    "但是", "因为", "所以", "而且", "或者", "如果", "虽然", "因此", "不过", "然后", "可是", "然而",
    "另外", "并且", "所以", "为了", "以及", "还有", "及其",
];

impl LanguageProfile for ChineseProfile {
    fn key(&self) -> &'static str {
        "zh"
    }
    fn abbreviations(&self) -> &'static [&'static str] {
        &[]
    }
    fn connectors(&self) -> &'static [&'static str] {
        CHINESE_CONNECTORS
    }
    fn word_boundary_advisor(&self, span_text: &str) -> Advisor {
        Advisor::Jieba(JiebaAdvisor::new(span_text))
    }
    fn token_units(&self, token: &str) -> f64 {
        cjk_token_units(token)
    }
    fn source_limit(&self, preset: SubtitleLengthPreset) -> u32 {
        match preset {
            SubtitleLengthPreset::Short => 16,
            SubtitleLengthPreset::Standard => 22,
            SubtitleLengthPreset::Loose => 28,
        }
    }
    fn source_char_limit(&self, _preset: SubtitleLengthPreset) -> f64 {
        f64::INFINITY
    }
    fn is_char_based(&self) -> bool {
        true
    }

    fn length_grace_units(&self) -> f64 {
        6.0
    }
}

struct JapaneseProfile;

const JAPANESE_CONNECTORS: &[&str] = &[
    "しかし",
    "だから",
    "そして",
    "でも",
    "また",
    "または",
    "ゆえに",
    "そのため",
    "さらに",
    "それで",
    "それから",
    "はい",
    "じゃあ",
    "それでは",
    "なるほど",
    "えっと",
    "ええ",
    "まずは",
    "まず",
    "次に",
    "ところで",
    "ちなみに",
    "実は",
    "もっと",
    "皆さん",
    "みなさん",
    "みんな",
    "こんにちは",
    "こんばんは",
];

impl LanguageProfile for JapaneseProfile {
    fn key(&self) -> &'static str {
        "ja"
    }
    fn abbreviations(&self) -> &'static [&'static str] {
        &[]
    }
    fn connectors(&self) -> &'static [&'static str] {
        JAPANESE_CONNECTORS
    }
    fn word_boundary_advisor(&self, _: &str) -> Advisor {
        Advisor::Default(DefaultAdvisor)
    }
    fn token_units(&self, token: &str) -> f64 {
        cjk_token_units(token)
    }
    fn source_limit(&self, preset: SubtitleLengthPreset) -> u32 {
        match preset {
            SubtitleLengthPreset::Short => 16,
            SubtitleLengthPreset::Standard => 22,
            SubtitleLengthPreset::Loose => 28,
        }
    }
    fn source_char_limit(&self, _preset: SubtitleLengthPreset) -> f64 {
        f64::INFINITY
    }
    fn is_char_based(&self) -> bool {
        true
    }
    fn length_grace_units(&self) -> f64 {
        6.0
    }
}

struct KoreanProfile;

const KOREAN_CONNECTORS: &[&str] = &[
    "하지만",
    "그래서",
    "왜냐하면",
    "그리고",
    "또는",
    "만약",
    "비록",
    "따라서",
    "그러나",
    "그러므로",
    "그런데",
    "및",
    "왜냐면",
];

impl LanguageProfile for KoreanProfile {
    fn key(&self) -> &'static str {
        "ko"
    }
    fn abbreviations(&self) -> &'static [&'static str] {
        &[]
    }
    fn connectors(&self) -> &'static [&'static str] {
        KOREAN_CONNECTORS
    }
    fn word_boundary_advisor(&self, _: &str) -> Advisor {
        Advisor::Default(DefaultAdvisor)
    }
    fn token_units(&self, token: &str) -> f64 {
        cjk_token_units(token)
    }
    fn source_limit(&self, preset: SubtitleLengthPreset) -> u32 {
        match preset {
            SubtitleLengthPreset::Short => 15,
            SubtitleLengthPreset::Standard => 20,
            SubtitleLengthPreset::Loose => 26,
        }
    }
    fn source_char_limit(&self, _preset: SubtitleLengthPreset) -> f64 {
        f64::INFINITY
    }
    fn is_char_based(&self) -> bool {
        true
    }
    fn length_grace_units(&self) -> f64 {
        6.0
    }
}

struct ThaiProfile;

impl LanguageProfile for ThaiProfile {
    fn key(&self) -> &'static str {
        "th"
    }
    fn abbreviations(&self) -> &'static [&'static str] {
        &[]
    }
    fn connectors(&self) -> &'static [&'static str] {
        &[]
    }
    fn word_boundary_advisor(&self, _: &str) -> Advisor {
        Advisor::Default(DefaultAdvisor)
    }
    fn token_units(&self, token: &str) -> f64 {
        cjk_token_units(token)
    }
    fn source_limit(&self, preset: SubtitleLengthPreset) -> u32 {
        match preset {
            SubtitleLengthPreset::Short => 24,
            SubtitleLengthPreset::Standard => 32,
            SubtitleLengthPreset::Loose => 42,
        }
    }
    fn source_char_limit(&self, _preset: SubtitleLengthPreset) -> f64 {
        f64::INFINITY
    }
    fn is_char_based(&self) -> bool {
        true
    }
}

struct FrenchProfile;
const FRENCH_CONNECTORS: &[&str] = &[
    "donc",
    "mais",
    "et",
    "ou",
    "parce",
    "quand",
    "bien",
    "cependant",
    "néanmoins",
];
impl LanguageProfile for FrenchProfile {
    fn key(&self) -> &'static str {
        "fr"
    }
    fn abbreviations(&self) -> &'static [&'static str] {
        &[
            "m.", "mme.", "mlle.", "dr.", "prof.", "etc.", "p.m.", "a.m.",
        ]
    }
    fn connectors(&self) -> &'static [&'static str] {
        FRENCH_CONNECTORS
    }
    fn word_boundary_advisor(&self, _: &str) -> Advisor {
        Advisor::Default(DefaultAdvisor)
    }
    fn token_units(&self, token: &str) -> f64 {
        latin_token_units(token)
    }

    fn source_limit(&self, preset: SubtitleLengthPreset) -> u32 {
        match preset {
            SubtitleLengthPreset::Short => 11,
            SubtitleLengthPreset::Standard => 14,
            SubtitleLengthPreset::Loose => 18,
        }
    }
    fn source_char_limit(&self, preset: SubtitleLengthPreset) -> f64 {
        latin_char_limit_for(self.source_limit(preset))
    }
    fn function_words_left(&self) -> &'static [&'static str] {
        U35_SPACED_FUNCTION_WORDS
    }
    fn is_char_based(&self) -> bool {
        false
    }
}

struct GermanProfile;
const GERMAN_CONNECTORS: &[&str] = &[
    "und", "oder", "aber", "weil", "wenn", "daher", "doch", "jedoch",
];
impl LanguageProfile for GermanProfile {
    fn key(&self) -> &'static str {
        "de"
    }
    fn abbreviations(&self) -> &'static [&'static str] {
        &["usw.", "bzw.", "etc.", "ca.", "u.a.", "z.b."]
    }
    fn connectors(&self) -> &'static [&'static str] {
        GERMAN_CONNECTORS
    }
    fn word_boundary_advisor(&self, _: &str) -> Advisor {
        Advisor::Default(DefaultAdvisor)
    }
    fn token_units(&self, token: &str) -> f64 {
        latin_token_units(token)
    }
    fn source_limit(&self, preset: SubtitleLengthPreset) -> u32 {
        match preset {
            SubtitleLengthPreset::Short => 11,
            SubtitleLengthPreset::Standard => 14,
            SubtitleLengthPreset::Loose => 18,
        }
    }
    fn source_char_limit(&self, preset: SubtitleLengthPreset) -> f64 {
        latin_char_limit_for(self.source_limit(preset))
    }
    fn function_words_left(&self) -> &'static [&'static str] {
        U35_SPACED_FUNCTION_WORDS
    }
    fn is_char_based(&self) -> bool {
        false
    }
}

struct SpanishProfile;
const SPANISH_CONNECTORS: &[&str] = &[
    "pero", "porque", "y", "o", "cuando", "aunque", "sin", "por", "además", "entonces",
];
impl LanguageProfile for SpanishProfile {
    fn key(&self) -> &'static str {
        "es"
    }
    fn abbreviations(&self) -> &'static [&'static str] {
        &["sr.", "sra.", "srta.", "dr.", "prof.", "etc."]
    }
    fn connectors(&self) -> &'static [&'static str] {
        SPANISH_CONNECTORS
    }
    fn word_boundary_advisor(&self, _: &str) -> Advisor {
        Advisor::Default(DefaultAdvisor)
    }
    fn token_units(&self, token: &str) -> f64 {
        latin_token_units(token)
    }
    fn source_limit(&self, preset: SubtitleLengthPreset) -> u32 {
        match preset {
            SubtitleLengthPreset::Short => 12,
            SubtitleLengthPreset::Standard => 16,
            SubtitleLengthPreset::Loose => 20,
        }
    }
    fn source_char_limit(&self, preset: SubtitleLengthPreset) -> f64 {
        latin_char_limit_for(self.source_limit(preset))
    }
    fn function_words_left(&self) -> &'static [&'static str] {
        U35_SPACED_FUNCTION_WORDS
    }
    fn is_char_based(&self) -> bool {
        false
    }
}

struct PortugueseProfile;
const PORTUGUESE_CONNECTORS: &[&str] = &[
    "mas", "porque", "e", "ou", "quando", "embora", "portanto", "então", "além",
];
impl LanguageProfile for PortugueseProfile {
    fn key(&self) -> &'static str {
        "pt"
    }
    fn abbreviations(&self) -> &'static [&'static str] {
        &["sr.", "sra.", "dr.", "prof.", "etc."]
    }
    fn connectors(&self) -> &'static [&'static str] {
        PORTUGUESE_CONNECTORS
    }
    fn word_boundary_advisor(&self, _: &str) -> Advisor {
        Advisor::Default(DefaultAdvisor)
    }
    fn token_units(&self, token: &str) -> f64 {
        latin_token_units(token)
    }
    fn source_limit(&self, preset: SubtitleLengthPreset) -> u32 {
        match preset {
            SubtitleLengthPreset::Short => 12,
            SubtitleLengthPreset::Standard => 16,
            SubtitleLengthPreset::Loose => 20,
        }
    }
    fn source_char_limit(&self, preset: SubtitleLengthPreset) -> f64 {
        latin_char_limit_for(self.source_limit(preset))
    }
    fn function_words_left(&self) -> &'static [&'static str] {
        U35_SPACED_FUNCTION_WORDS
    }
    fn is_char_based(&self) -> bool {
        false
    }
}

struct ItalianProfile;
const ITALIAN_CONNECTORS: &[&str] = &[
    "quindi", "però", "ma", "perché", "e", "o", "quando", "anche", "dunque", "inoltre",
];
impl LanguageProfile for ItalianProfile {
    fn key(&self) -> &'static str {
        "it"
    }
    fn abbreviations(&self) -> &'static [&'static str] {
        &["sig.", "sig.ra", "dr.", "prof.", "etc."]
    }
    fn connectors(&self) -> &'static [&'static str] {
        ITALIAN_CONNECTORS
    }
    fn word_boundary_advisor(&self, _: &str) -> Advisor {
        Advisor::Default(DefaultAdvisor)
    }
    fn token_units(&self, token: &str) -> f64 {
        latin_token_units(token)
    }
    fn source_limit(&self, preset: SubtitleLengthPreset) -> u32 {
        match preset {
            SubtitleLengthPreset::Short => 12,
            SubtitleLengthPreset::Standard => 16,
            SubtitleLengthPreset::Loose => 20,
        }
    }
    fn source_char_limit(&self, preset: SubtitleLengthPreset) -> f64 {
        latin_char_limit_for(self.source_limit(preset))
    }
    fn function_words_left(&self) -> &'static [&'static str] {
        U35_SPACED_FUNCTION_WORDS
    }
    fn is_char_based(&self) -> bool {
        false
    }
}

struct ArabicProfile;
impl LanguageProfile for ArabicProfile {
    fn key(&self) -> &'static str {
        "ar"
    }
    fn abbreviations(&self) -> &'static [&'static str] {
        &[]
    }
    fn connectors(&self) -> &'static [&'static str] {
        &[
            "ولكن",
            "لأن",
            "لذلك",
            "ثم",
            "أو",
            "عندما",
            "حيث",
            "لكن",
            "بسبب",
            "إضافة",
        ]
    }
    fn word_boundary_advisor(&self, _: &str) -> Advisor {
        Advisor::Default(DefaultAdvisor)
    }
    fn token_units(&self, token: &str) -> f64 {
        latin_token_units(token)
    }
    fn source_limit(&self, preset: SubtitleLengthPreset) -> u32 {
        match preset {
            SubtitleLengthPreset::Short => 12,
            SubtitleLengthPreset::Standard => 16,
            SubtitleLengthPreset::Loose => 20,
        }
    }
    fn source_char_limit(&self, preset: SubtitleLengthPreset) -> f64 {
        latin_char_limit_for(self.source_limit(preset))
    }
    fn function_words_left(&self) -> &'static [&'static str] {
        U35_SPACED_FUNCTION_WORDS
    }
    fn is_char_based(&self) -> bool {
        false
    }
}

struct DefaultProfile;
impl LanguageProfile for DefaultProfile {
    fn key(&self) -> &'static str {
        "default"
    }
    fn abbreviations(&self) -> &'static [&'static str] {
        &[]
    }
    fn connectors(&self) -> &'static [&'static str] {
        U35_SPACED_CONNECTORS
    }
    fn word_boundary_advisor(&self, _: &str) -> Advisor {
        Advisor::Default(DefaultAdvisor)
    }
    fn token_units(&self, token: &str) -> f64 {
        latin_token_units(token)
    }
    fn source_limit(&self, preset: SubtitleLengthPreset) -> u32 {
        match preset {
            SubtitleLengthPreset::Short => 12,
            SubtitleLengthPreset::Standard => 16,
            SubtitleLengthPreset::Loose => 20,
        }
    }
    fn source_char_limit(&self, preset: SubtitleLengthPreset) -> f64 {
        latin_char_limit_for(self.source_limit(preset))
    }
    fn function_words_left(&self) -> &'static [&'static str] {
        U35_SPACED_FUNCTION_WORDS
    }
    fn is_char_based(&self) -> bool {
        false
    }
}

fn latin_token_units(token: &str) -> f64 {
    if token.chars().any(is_cjk_char) {
        let units = count_char_units(token);
        return if units == 0 { 0.0 } else { units as f64 };
    }
    if token.chars().any(|ch| ch.is_alphanumeric()) {
        1.0
    } else {
        0.0
    }
}

fn cjk_token_units(token: &str) -> f64 {
    let units = count_char_units(token);
    if units == 0 { 0.0 } else { units as f64 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_profile_has_abbreviations_and_connectors() {
        let p = EnglishProfile;
        assert_eq!(p.key(), "en");

        assert!(p.abbreviations().is_empty());
        assert!(p.uses_punkt_sentence_boundary());
        assert!(p.connectors().contains(&"and"));
        assert!(p.connectors().contains(&"where"));
        assert!(!p.is_char_based());
    }

    #[test]
    fn chinese_profile_uses_jieba_and_char_units() {
        let p = ChineseProfile;
        assert_eq!(p.key(), "zh");
        assert!(matches!(
            p.word_boundary_advisor("电影制片厂"),
            Advisor::Jieba(_)
        ));
        assert!(p.connectors().contains(&"但是"));
        assert!(p.is_char_based());

        assert_eq!(p.token_units("你"), 1.0);
        assert_eq!(p.token_units("你好"), 2.0);
    }

    #[test]
    fn japanese_korean_are_char_based() {
        assert!(JapaneseProfile.is_char_based());
        assert!(KoreanProfile.is_char_based());
        assert!(!JapaneseProfile.connectors().is_empty());
        assert!(!KoreanProfile.connectors().is_empty());
    }

    #[test]
    fn european_profiles_are_word_based() {
        for key in ["fr", "de", "es", "pt", "it"] {
            let p = profile_for_lang(key);
            assert!(!p.is_char_based(), "{key} should be word-based");
            assert!(!p.connectors().is_empty(), "{key} should have connectors");
        }
    }

    #[test]
    fn unknown_language_falls_back_to_default() {
        let p = profile_for_lang("klingon");
        assert_eq!(p.key(), "default");
        assert!(p.abbreviations().is_empty());
        assert!(p.connectors().contains(&"и"));
        assert!(p.connectors().contains(&"và"));
        assert!(!p.is_char_based());
    }

    #[test]
    fn language_key_handles_variants() {
        assert_eq!(language_key("zh-CN"), "zh");
        assert_eq!(language_key("en_US"), "en");
        assert_eq!(language_key("yue-HK"), "yue");
        assert_eq!(language_key("  FR  "), "fr");
    }

    #[test]
    fn char_units_handle_mixed_scripts() {
        let en = EnglishProfile;
        assert_eq!(en.token_units("GDP"), 1.0);

        assert_eq!(en.token_units("GDP增长率"), 4.0);

        let zh = ChineseProfile;
        assert_eq!(zh.token_units("你"), 1.0);
        assert_eq!(zh.token_units("你好"), 2.0);

        assert_eq!(count_char_units("GDP"), 1);
        assert_eq!(count_char_units("你好"), 2);
        assert_eq!(count_char_units("GDP增长率"), 4);
    }

    #[test]
    fn spaced_measure_follows_script_not_task_language() {
        let latin = "hello world this is english text";
        // 拉丁正文 + 专用拉丁任务语言：保留任务语言（同脚本分不出语种）。
        for lang in ["en", "fr", "de", "es", "pt", "it"] {
            assert_eq!(measure_text(latin, lang).language, lang, "{lang}");
        }
        // 拉丁正文 + 非拉丁/自动任务语言：回落 en，不套 ar/ru 等的预算与连接词。
        for lang in ["auto", "zh", "ja", "ko", "th", "ar", "ru", "", "fa"] {
            let m = measure_text(latin, lang);
            assert_eq!(m.language, "en", "{lang:?} + 拉丁正文");
            assert!(!m.char_based);
        }
        // 拉丁正文 + 拉丁脚本 DefaultProfile 语言：保持 default，不改写成 en。
        for lang in [
            "nl", "pl", "cs", "sv", "da", "fi", "hu", "ro", "hr", "et", "lv", "lt", "mt", "sk",
            "sl", "id", "vi", "tr", "ms", "fil",
        ] {
            assert_eq!(measure_text(latin, lang).language, "default", "{lang}");
        }
        assert_eq!(measure_text(latin, "vi-VN").language, "default");
        assert_eq!(measure_text(latin, "nl_NL").language, "default");

        // 西里尔/希腊/希伯来正文：与任务语言无关，一律 default（不套 fr/de 的 14 词上限）。
        for text in [
            "Привет мир это русский текст",
            "Γεια σου κόσμε αυτό είναι ελληνικό κείμενο",
            "שלום עולם זה טקסט בעברית",
        ] {
            for lang in ["fr", "de", "en", "ru", "auto", "zh"] {
                let m = measure_text(text, lang);
                assert_eq!(m.language, "default", "{lang} + {text:?}");
                assert!(!m.char_based);
            }
        }
    }

    #[test]
    fn arabic_measure_uses_arabic_profile_except_persian() {
        let arabic = "مرحبا بالعالم هذا نص عربي اليوم";
        for lang in ["ar", "auto", "zh", "fr", "de", "en", ""] {
            let m = measure_text(arabic, lang);
            assert_eq!(m.language, "ar", "{lang:?} + 阿拉伯文正文");
            assert!(!m.char_based);
        }
        // 波斯语同为阿拉伯脚本但走 default profile（连接词/功能词不同）。
        assert_eq!(measure_text(arabic, "fa").language, "default");
        assert_eq!(measure_text(arabic, "fa-IR").language, "default");
    }

    #[test]
    fn measure_language_profile_agrees_on_char_based() {
        let texts = [
            "hello world this is english",
            "bonjour tout le monde amis",
            "مرحبا بالعالم هذا نص عربي",
            "Привет мир это русский текст",
            "Γεια σου κόσμε αυτό είναι ελληνικό",
            "שלום עולם זה טקסט בעברית",
            "我们聊聊字幕这件事",
            "日本語の字幕を分割します",
            "이것은 한국어 자막 텍스트입니다",
            "นี่คือข้อความภาษาไทย",
            "2025 1500",
            "",
            "纯汉字文本",
        ];
        let langs = [
            "en", "fr", "de", "es", "pt", "it", "ar", "fa", "ru", "zh", "ja", "ko", "th", "vi",
            "nl", "auto", "", "yue",
        ];
        for text in texts {
            for lang in langs {
                let m = measure_text(text, lang);
                assert_eq!(
                    profile_for_lang(&m.language).is_char_based(),
                    m.char_based,
                    "text={text:?} lang={lang:?} -> {:?}",
                    m.language
                );
                if m.char_based {
                    assert!(!m.spaced(), "{text:?} {lang:?}");
                }
            }
        }
    }

    #[test]
    fn profile_source_limits_match_existing_presets() {
        assert_eq!(
            profile_for_lang("en").source_limit(SubtitleLengthPreset::Standard),
            16
        );

        assert_eq!(
            profile_for_lang("zh").source_limit(SubtitleLengthPreset::Standard),
            22
        );

        assert_eq!(
            profile_for_lang("ko").source_limit(SubtitleLengthPreset::Standard),
            20
        );
    }
}

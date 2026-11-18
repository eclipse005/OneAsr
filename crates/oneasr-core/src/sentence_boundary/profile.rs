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
    #[allow(dead_code)]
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

#[allow(dead_code)]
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

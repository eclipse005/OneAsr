use std::fmt;
use std::path::{Path, PathBuf};

use crate::i18n::{self, t};
use crate::sentence_boundary::join_words;
pub use crate::text_decode::TextEncoding;
use crate::text_decode::{self, DecodeError};

pub const TRANSCRIPT_EXTS: &[&str] = &["txt", "srt", "vtt", "ass"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TranscriptKind {
    Plain,
    SubRip,
    WebVtt,
    Ass,
}

impl TranscriptKind {
    pub fn from_path(path: &Path) -> Option<Self> {
        match path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("txt") => Some(Self::Plain),
            Some("srt") => Some(Self::SubRip),
            Some("vtt") => Some(Self::WebVtt),
            Some("ass") => Some(Self::Ass),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Transcript {
    pub text: String,
    pub kind: TranscriptKind,

    pub original: String,

    pub encoding: Option<TextEncoding>,
}

impl Transcript {
    pub fn stats(&self) -> TextStats {
        text_stats(&self.text)
    }

    pub fn stats_with_language(&self, task_language: &str) -> TextStats {
        text_stats_with_language(&self.text, task_language)
    }

    pub fn char_count(&self) -> usize {
        self.stats().chars
    }

    pub fn line_count(&self) -> usize {
        self.stats().lines
    }

    pub fn dropped_timecodes(&self) -> bool {
        !matches!(self.kind, TranscriptKind::Plain)
    }

    pub fn speech_rate(&self, audio_seconds: f64) -> Option<SpeechRate> {
        self.stats().rate(audio_seconds)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextStats {
    pub lines: usize,

    pub chars: usize,

    pub spaced: bool,

    pub units: usize,
}

impl TextStats {
    pub fn rate(&self, audio_seconds: f64) -> Option<SpeechRate> {
        if audio_seconds <= 0.0 {
            return None;
        }

        (self.units > 0).then_some(SpeechRate {
            per_second: self.units as f64 / audio_seconds,
            spaced: self.spaced,
        })
    }
}

pub fn text_stats(text: &str) -> TextStats {
    text_stats_with_language(text, "")
}

/// 带任务语言兜底的计量：整份文稿先由 `measure_text` 按主导文字系统定一次
/// 字/词口径（正文与任务语言相反时以正文为准），再逐行用断句同一套
/// `layout_units` + `token_units` 数单位。`chars` 仍是非空白原始字符数
/// （视觉宽度与 CLI 字段口径不变），`units` 才是与显示/预算/断句同源的计量。
pub fn text_stats_with_language(text: &str, task_language: &str) -> TextStats {
    let measure = crate::sentence_boundary::measure_text(text, task_language);
    TextStats {
        lines: text.lines().filter(|l| !l.trim().is_empty()).count(),
        chars: text.chars().filter(|c| !c.is_whitespace()).count(),
        spaced: measure.spaced(),
        units: crate::sentence_boundary::count_text_units(text, &measure.language),
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpeechRate {
    pub per_second: f64,

    pub spaced: bool,
}

impl SpeechRate {
    pub fn plausible(&self) -> bool {
        if self.spaced {
            (0.8..=5.0).contains(&self.per_second)
        } else {
            (1.5..=9.0).contains(&self.per_second)
        }
    }
}

pub fn speech_rate(text: &str, audio_seconds: f64) -> Option<SpeechRate> {
    text_stats(text).rate(audio_seconds)
}

pub fn read_transcript(path: &Path) -> Result<Transcript, TranscriptError> {
    let kind = TranscriptKind::from_path(path)
        .ok_or_else(|| TranscriptError::UnsupportedExtension(path.to_path_buf()))?;
    let bytes = std::fs::read(path).map_err(|e| TranscriptError::Io {
        path: path.to_path_buf(),
        source: e,
    })?;
    let decoded = text_decode::decode(&bytes).map_err(|kind| TranscriptError::Decode {
        path: path.to_path_buf(),
        kind,
    })?;
    build(kind, &decoded.text, Some(decoded.encoding))
}

pub fn parse_transcript(kind: TranscriptKind, raw: &str) -> Result<Transcript, TranscriptError> {
    build(kind, raw, None)
}

fn build(
    kind: TranscriptKind,
    raw: &str,
    encoding: Option<TextEncoding>,
) -> Result<Transcript, TranscriptError> {
    let text = match kind {
        TranscriptKind::Plain => normalize_lines(raw),
        TranscriptKind::SubRip => normalize_lines(&srt_to_lines(raw)?),
        TranscriptKind::WebVtt => {
            normalize_lines(&cue_lines(crate::subtitle::finished::parse_vtt(raw))?)
        }
        TranscriptKind::Ass => {
            normalize_lines(&cue_lines(crate::subtitle::finished::parse_ass(raw))?)
        }
    };
    if text.trim().is_empty() {
        return Err(TranscriptError::Empty);
    }
    Ok(Transcript {
        text,
        kind,
        original: raw.to_string(),
        encoding,
    })
}

#[derive(Debug)]
pub enum TranscriptError {
    UnsupportedExtension(PathBuf),

    Io {
        path: PathBuf,
        source: std::io::Error,
    },

    Decode {
        path: PathBuf,
        kind: DecodeError,
    },

    Empty,

    NoCues,
}

impl fmt::Display for TranscriptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedExtension(path) => {
                write!(f, "{}", i18n::transcript_extension_unsupported(path))
            }
            Self::Io { path, source } => {
                write!(
                    f,
                    "{}",
                    i18n::transcript_read_failed(path, &source.to_string())
                )
            }
            Self::Decode { path, kind } => match kind {
                DecodeError::Utf32 => write!(f, "{}", i18n::transcript_utf32_unsupported(path)),
                DecodeError::NotText => write!(f, "{}", i18n::transcript_not_text(path)),
                DecodeError::Unknown => write!(f, "{}", i18n::transcript_encoding_unknown(path)),
            },
            Self::Empty => write!(f, "{}", t(i18n::ERR_EMPTY_TRANSCRIPT)),
            Self::NoCues => write!(f, "{}", t(i18n::ERR_TRANSCRIPT_NO_CUES)),
        }
    }
}

impl std::error::Error for TranscriptError {}

fn normalize_lines(raw: &str) -> String {
    let body = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let body = body.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<&str> = body.split('\n').map(str::trim_end).collect();
    while lines.first().is_some_and(|l| l.is_empty()) {
        lines.remove(0);
    }
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    lines.join("\n")
}

fn cue_lines(cues: Vec<crate::timeline::Cue>) -> Result<String, TranscriptError> {
    let lines: Vec<_> = cues
        .iter()
        .map(|cue| join_words(cue.text.lines().map(str::trim).filter(|l| !l.is_empty())))
        .filter(|line| !line.is_empty())
        .collect();
    if lines.is_empty() {
        return Err(TranscriptError::NoCues);
    }
    Ok(lines.join("\n"))
}

fn srt_to_lines(raw: &str) -> Result<String, TranscriptError> {
    let body = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let body = body.replace("\r\n", "\n").replace('\r', "\n");
    let mut out: Vec<String> = Vec::new();
    for block in body.split("\n\n") {
        let lines: Vec<&str> = block
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        if lines.is_empty() {
            continue;
        }
        let text_lines: &[&str] = if lines.iter().any(|l| l.contains("-->")) {
            let at = lines.iter().position(|l| l.contains("-->")).unwrap_or(0);
            &lines[at + 1..]
        } else if lines.len() > 1 && lines[0].chars().all(|c| c.is_ascii_digit()) {
            &lines[1..]
        } else {
            &lines[..]
        };
        let text = join_words(text_lines.iter().copied());
        if !text.trim().is_empty() {
            out.push(text);
        }
    }
    if out.is_empty() {
        return Err(TranscriptError::NoCues);
    }
    Ok(out.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_english_transcript_is_counted_in_words() {
        let text = "the quick brown fox jumps over the lazy dog again and again";
        let r = speech_rate(text, 10.0).expect("a countable transcript");
        assert!(r.spaced, "latin text must be counted per word");
        assert_eq!(r.per_second, 1.2, "12 words over 10 s");
        assert!(r.plausible(), "{r:?} should read as normal speech");
    }

    #[test]
    fn a_chinese_transcript_is_counted_in_characters() {
        let text = "今天我们聊一聊字幕这件事，以及它为什么重要。";
        let r = speech_rate(text, 5.0).expect("a countable transcript");
        assert!(!r.spaced, "cjk text must be counted per character");
        assert!((r.per_second - 4.0).abs() < 1e-9, "{r:?}");
        assert!(r.plausible(), "4.0 字/秒 is a normal speaking rate");
    }

    #[test]
    fn a_mismatch_shows_up_as_an_impossible_rate() {
        let text = "今天我们聊一聊字幕这件事，以及它为什么重要。";
        assert!(!speech_rate(text, 2.0).unwrap().plausible(), "10 字/秒");
        assert!(!speech_rate(text, 30.0).unwrap().plausible(), "0.67 字/秒");
    }

    #[test]
    fn a_chinese_transcript_with_english_terms_still_counts_characters() {
        let text = "我们来聊聊 Whisper 这个模型，还有 OneAsr 这个软件。";
        let r = speech_rate(text, 5.0).expect("a countable transcript");
        assert!(!r.spaced, "still cjk-dominant: {r:?}");
    }

    #[test]
    fn english_acceptance_sample_counts_words_even_when_task_language_is_chinese() {
        use crate::sentence_boundary::{count_line_units, measure_text};

        let text = "Everybody has problems, even you.\n\
            But you have nice ocean and don't feel now.\n\
            But you will feel it in the future. God bless.";
        let s = text_stats_with_language(text, "zh");
        assert!(
            s.spaced,
            "英文文稿必须按词计，任务语言是中文也不例外: {s:?}"
        );
        assert_eq!(s.units, 24, "共 24 词");
        assert_eq!(s.lines, 3);
        let m = measure_text(text, "zh");
        assert_eq!(m.language, "en");
        assert!(!m.char_based);
        let per_line: Vec<usize> = text
            .lines()
            .map(|l| count_line_units(l, &m.language))
            .collect();
        assert_eq!(per_line, [5, 9, 10], "逐行词数必须与智能断句预算同口径");
    }

    #[test]
    fn non_latin_spaced_scripts_count_words_not_characters() {
        let ru = text_stats("Привет мир это русский текст.");
        assert!(ru.spaced, "俄文不许因 ascii 少而误判中文按字数: {ru:?}");
        assert_eq!(ru.units, 5);

        let ar = text_stats("مرحبا بالعالم هذا نص عربي.");
        assert!(ar.spaced, "阿拉伯文是空格分词语言，按词计: {ar:?}");
        assert_eq!(ar.units, 5);
    }

    #[test]
    fn chinese_with_english_terms_uses_profile_char_units() {
        let s = text_stats_with_language("我们聊聊 Whisper 模型", "en");
        assert!(!s.spaced, "主体是中文就按字计，任务语言英文也不例外: {s:?}");
        // 6 个汉字 + Whisper 一串拉丁字符计 1（沿用 count_char_units 的字预算语义）
        assert_eq!(s.units, 7);
    }

    #[test]
    fn digits_and_lone_punctuation_do_not_swing_the_unit_or_count() {
        let s = text_stats("今年是2025年我们聊聊");
        assert!(!s.spaced, "数字不带偏中文计量: {s:?}");
        assert_eq!(s.units, 9, "今年是(3) + 2025 计 1 + 年我们聊聊(5)");

        let en = text_stats("Hello , world . don't stop!");
        assert!(en.spaced);
        assert_eq!(en.units, 4, "标点不单独计词，don't 是 1 词");

        assert_eq!(text_stats("don't").units, 1);
        assert_eq!(text_stats("...").units, 0);
    }

    #[test]
    fn letterless_text_falls_back_to_the_task_language() {
        let zh = text_stats_with_language("2025 1500", "zh");
        assert!(
            !zh.spaced,
            "纯数字无信号时用任务语言兜底（中文按字）: {zh:?}"
        );
        assert_eq!(zh.units, 2);
        let en = text_stats_with_language("2025 1500", "en");
        assert!(
            en.spaced,
            "纯数字无信号时用任务语言兜底（英文按词）: {en:?}"
        );
        assert_eq!(en.units, 2);

        assert_eq!(text_stats_with_language("", "zh").units, 0);
        assert_eq!(text_stats_with_language("。。。？！", "zh").units, 0);
        assert_eq!(speech_rate("。。。？！", 10.0), None);
    }

    #[test]
    fn measure_picks_the_dominant_script_and_keeps_ja_ko_th_profiles() {
        use crate::sentence_boundary::{measure_text, subtitle_line_budget};

        let ja = "日本語の字幕を分割します";
        let m = measure_text(ja, "auto");
        assert_eq!(m.language, "ja", "假名主导必须是日文 profile，不能套中文");
        assert!(m.char_based);
        assert_eq!(subtitle_line_budget("standard", &m.language).limit, 22);

        let ko = "이것은 한국어 자막 텍스트입니다";
        let m = measure_text(ko, "auto");
        assert_eq!(m.language, "ko", "谚文主导必须是韩文 profile");
        assert_eq!(
            subtitle_line_budget("standard", &m.language).limit,
            20,
            "韩文标准档是 20，不是中文的 22"
        );

        let th = "นี่คือข้อความภาษาไทย";
        let m = measure_text(th, "auto");
        assert_eq!(m.language, "th", "泰语沿用自己的 profile");
        assert!(m.char_based);
        assert_eq!(subtitle_line_budget("standard", &m.language).limit, 32);

        assert_eq!(
            measure_text("hello world this is english", "zh").language,
            "en"
        );
        assert_eq!(measure_text("我们聊聊字幕这件事", "en").language, "zh");
        assert_eq!(
            measure_text("bonjour tout le monde amis", "fr").language,
            "fr"
        );
    }

    #[test]
    fn nothing_countable_means_no_rate_at_all() {
        assert_eq!(speech_rate("", 10.0), None);
        assert_eq!(speech_rate("   \n  \n", 10.0), None);
        assert_eq!(speech_rate("。。。？！", 10.0), None);

        assert_eq!(speech_rate("hello world", 0.0), None);
    }

    #[test]
    fn the_two_scripts_get_their_own_bands() {
        let rate = |per_second, spaced| SpeechRate { per_second, spaced };

        assert!(rate(2.9, true).plausible() && rate(2.9, false).plausible());

        assert!(!rate(14.2, true).plausible());
        assert!(!rate(14.2, false).plausible());
    }

    #[test]
    fn webvtt_extracts_only_cue_text() {
        let raw = "WEBVTT\n\nNOTE ignore\nnotes\n\n00:00:01.000 --> 00:00:02.000\nHello\nworld\n\n00:00:03.000 --> 00:00:04.000\n你\n好\n";
        let t = parse_transcript(TranscriptKind::WebVtt, raw).unwrap();
        assert_eq!(t.text, "Hello world\n你好");
        assert!(t.dropped_timecodes());
        assert!(matches!(
            parse_transcript(TranscriptKind::WebVtt, "WEBVTT\n\nNOTE ignore\n"),
            Err(TranscriptError::NoCues)
        ));
    }

    #[test]
    fn ass_extracts_only_dialogue_text() {
        let raw = r"[Script Info]
Title: demo
[V4+ Styles]
[Events]
Dialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,{\k10}你\N好
Dialogue: 0,0:00:02.00,0:00:03.00,Default,,0,0,0,,{\an8}Hello\Nworld
Dialogue: 0,0:00:03.00,0:00:04.00,Default,,0,0,0,,{\p1}m 0 0 l 1 1{\p0}";
        let t = parse_transcript(TranscriptKind::Ass, raw).unwrap();
        assert_eq!(t.text, "你好\nHello world");
        assert!(t.dropped_timecodes());
        assert!(matches!(
            parse_transcript(TranscriptKind::Ass, "[Events]\n"),
            Err(TranscriptError::NoCues)
        ));
    }

    const SRT: &str = "1\r\n00:00:04,240 --> 00:00:07,440\r\n原版 Whisper，\r\n表现并不像可靠。\r\n\r\n2\r\n00:00:07,440 --> 00:00:09,680\r\n接下来是第二句。\r\n";

    #[test]
    fn bom_and_crlf_are_cleaned_but_inner_spacing_is_kept() {
        let t = parse_transcript(TranscriptKind::Plain, "\u{feff}你  好\r\n第二行\r\n").unwrap();
        assert_eq!(t.text, "你  好\n第二行");
    }

    #[test]
    fn a_plain_file_keeps_its_line_breaks() {
        let t = parse_transcript(TranscriptKind::Plain, "第一行。\n第二行。\n\n第四行。").unwrap();
        assert_eq!(t.text, "第一行。\n第二行。\n\n第四行。");
        assert_eq!(t.line_count(), 3);
        assert!(!t.dropped_timecodes());
    }

    #[test]
    fn an_srt_cue_becomes_one_line() {
        let t = parse_transcript(TranscriptKind::SubRip, SRT).unwrap();

        assert_eq!(t.text, "原版 Whisper，表现并不像可靠。\n接下来是第二句。");
        assert!(t.dropped_timecodes());
    }

    #[test]
    fn a_numeric_cue_survives() {
        let srt =
            "1\n00:00:01,000 --> 00:00:03,000\n2025\n\n2\n00:00:03,000 --> 00:00:05,000\n1500人\n";
        let t = parse_transcript(TranscriptKind::SubRip, srt).unwrap();
        assert_eq!(t.text, "2025\n1500人");
    }

    #[test]
    fn latin_cue_lines_join_with_the_shared_rule() {
        let srt = "1\n00:00:01,000 --> 00:00:03,000\nHello\nworld\n";
        let t = parse_transcript(TranscriptKind::SubRip, srt).unwrap();
        assert_eq!(t.text, "Hello world");
    }

    #[test]
    fn counts_and_rate_are_reported_for_the_guard() {
        let t = parse_transcript(TranscriptKind::Plain, "这是第一句。\n这是第二句。").unwrap();
        assert_eq!(t.char_count(), 12);
        assert_eq!(t.line_count(), 2);
        let r = t.speech_rate(6.0).expect("10 chars over 6 s");
        assert!(!r.spaced, "中文按字算");
        assert!((r.per_second - 10.0 / 6.0).abs() < 1e-9, "{r:?}");
        assert!(r.plausible(), "1.67 字/秒 is a slow but real speaking rate");
        assert_eq!(t.speech_rate(0.0), None, "音频时长未知时不编造语速");
    }

    fn old_char_count(text: &str) -> usize {
        text.chars().filter(|c| !c.is_whitespace()).count()
    }

    fn old_line_count(text: &str) -> usize {
        text.lines().filter(|l| !l.trim().is_empty()).count()
    }

    /// 显式期望表（旧实现口径已变）：`chars`/`lines` 定义不变；`units`/`spaced`
    /// 按整份主导文字系统定一次，逐行与断句的 `layout_units`+`token_units` 同口径。
    /// 混排条目 "中英 mixed 混排 Whisper OneAsr" 英文字母占多按词数：中/英/混/排
    /// 在按词口径下逐字各计 1，共 7（旧扫描数空格分段得 5，与断句预算对不上）。
    #[test]
    fn stats_match_the_measured_unit_table() {
        let corpus: &[(&str, bool, usize)] = &[
            ("这是第一句。\n这是第二句。", false, 10),
            ("hello there my friend how are you doing tonight", true, 9),
            ("中英 mixed 混排 Whisper OneAsr", true, 7),
            ("第一行。\r\n\r\n   \r\n第三行。", false, 6),
            ("尾行没有换行", false, 6),
            ("尾行有换行\n", false, 5),
            ("\n只有一个换行", false, 6),
            ("。。。？！", true, 0),
            ("全角空格\u{a0}夹着\u{a0}文字\u{a0}", false, 8),
            ("日文とカタカナと漢字", false, 10),
            ("한국어 한 줄", false, 5),
            ("a  b\tc\u{b}\u{c}d", true, 4),
            ("   leading spaces", true, 2),
            ("trailing spaces   ", true, 2),
        ];
        for &(text, spaced, units) in corpus {
            let s = text_stats(text);
            assert_eq!(s.chars, old_char_count(text), "字数: {text:?}");
            assert_eq!(s.lines, old_line_count(text), "行数: {text:?}");
            assert_eq!((s.spaced, s.units), (spaced, units), "计量口径: {text:?}");
            for audio in [0.0, 0.5, 2.0, 6.0, 120.0] {
                let expected = (audio > 0.0 && units > 0).then_some(SpeechRate {
                    per_second: units as f64 / audio,
                    spaced,
                });
                assert_eq!(s.rate(audio), expected, "语速 {audio}s: {text:?}");
                assert_eq!(
                    speech_rate(text, audio),
                    expected,
                    "speech_rate {audio}s: {text:?}"
                );
            }
        }
    }

    #[test]
    fn a_nan_duration_behaves_identically_on_both_paths() {
        let text = "hello world";
        let from_stats = text_stats(text).rate(f64::NAN);
        let from_fn = speech_rate(text, f64::NAN);
        assert_eq!(
            from_stats.map(|r| r.spaced),
            from_fn.map(|r| r.spaced),
            "按字还是按词，两条路要一样"
        );
        assert!(
            from_stats.expect("NaN 时长不返回 None").per_second.is_nan(),
            "{from_stats:?}"
        );

        assert_eq!(text_stats(text).rate(-1.0), None);
        assert_eq!(text_stats(text).rate(0.0), None);
    }

    #[test]
    fn a_transcript_reports_the_same_stats_as_the_free_function() {
        let t = parse_transcript(TranscriptKind::Plain, "第一行。\n\n第二行 hello。").unwrap();
        let s = t.stats();
        assert_eq!(s.chars, old_char_count(&t.text));
        assert_eq!(s.lines, old_line_count(&t.text));
        assert_eq!(t.char_count(), s.chars);
        assert_eq!(t.line_count(), s.lines);
        assert_eq!(t.speech_rate(4.0), s.rate(4.0));
    }

    #[test]
    fn an_empty_transcript_is_refused_rather_than_made_into_a_blank_cue() {
        assert!(parse_transcript(TranscriptKind::Plain, "  \n\n ").is_err());
        assert!(parse_transcript(TranscriptKind::SubRip, "1\n00:00 --> 00:01\n\n").is_err());
    }

    #[test]
    fn the_original_is_kept_byte_for_byte() {
        let t = parse_transcript(TranscriptKind::SubRip, SRT).unwrap();
        assert_eq!(t.original, SRT, "「恢复原始内容」要能回到一个字不差");
    }

    #[test]
    fn only_supported_extensions_are_transcripts() {
        assert_eq!(
            TranscriptKind::from_path(Path::new("a.TxT")),
            Some(TranscriptKind::Plain)
        );
        assert_eq!(
            TranscriptKind::from_path(Path::new("a.SRT")),
            Some(TranscriptKind::SubRip)
        );
        assert_eq!(
            TranscriptKind::from_path(Path::new("a.VtT")),
            Some(TranscriptKind::WebVtt)
        );
        assert_eq!(
            TranscriptKind::from_path(Path::new("a.AsS")),
            Some(TranscriptKind::Ass)
        );
        assert_eq!(TranscriptKind::from_path(Path::new("a.mp4")), None);

        assert_eq!(TranscriptKind::from_path(Path::new("a.md")), None);
        assert_eq!(TranscriptKind::from_path(Path::new("a.markdown")), None);
    }

    #[test]
    fn the_extension_table_is_the_parser_table() {
        for ext in TRANSCRIPT_EXTS {
            let path = std::path::PathBuf::from(format!("x.{ext}"));
            assert!(
                TranscriptKind::from_path(&path).is_some(),
                "{ext} 必须在解析器里"
            );
        }
        assert!(TranscriptKind::from_path(Path::new("x.mp4")).is_none());
    }

    const GBK_LINE: &[u8] = &[
        0xbd, 0xf1, 0xcc, 0xec, 0xce, 0xd2, 0xc3, 0xc7, 0xc1, 0xc4, 0xd2, 0xbb, 0xc1, 0xc4, 0xd7,
        0xd6, 0xc4, 0xbb, 0xa1, 0xa3,
    ];
    const CHINESE_LINE: &str = "今天我们聊一聊字幕。";

    fn temp_file(name: &str, bytes: &[u8]) -> PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "oneasr_transcript_{}_{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn a_gbk_file_reads_back_as_the_chinese_it_holds() {
        let path = temp_file("gbk.txt", GBK_LINE);
        let t = read_transcript(&path).expect("GBK 文稿要能读");
        assert_eq!(t.text, CHINESE_LINE);
        assert_eq!(
            t.encoding,
            Some(TextEncoding::Gb18030),
            "按哪种编码读的必须记下来，界面才能说出来"
        );
    }

    #[test]
    fn a_gbk_srt_is_decoded_before_its_timecodes_are_stripped() {
        let mut srt = b"1\n00:00:01,000 --> 00:00:02,000\n".to_vec();
        srt.extend_from_slice(GBK_LINE);
        srt.extend_from_slice(b"\n\n");
        let path = temp_file("gbk.srt", &srt);
        let t = read_transcript(&path).expect("GBK 的 SRT 要能读");
        assert_eq!(t.text, CHINESE_LINE);
        assert!(t.dropped_timecodes());
    }

    #[test]
    fn a_utf16_bom_file_is_decoded_instead_of_mangled_into_nuls() {
        let mut bytes = b"\xff\xfe".to_vec();
        bytes.extend(CHINESE_LINE.encode_utf16().flat_map(u16::to_le_bytes));
        let path = temp_file("unicode.txt", &bytes);
        let t = read_transcript(&path).expect("UTF-16LE 文稿要能读");
        assert_eq!(t.text, CHINESE_LINE);
        assert_eq!(t.encoding, Some(TextEncoding::Utf16Le));
    }

    #[test]
    fn a_utf8_file_is_read_as_utf8_with_no_conversion() {
        let path = temp_file("plain.txt", "第一行。\n第二行。".as_bytes());
        let t = read_transcript(&path).unwrap();
        assert_eq!(t.text, "第一行。\n第二行。");
        assert_eq!(t.encoding, Some(TextEncoding::Utf8));
    }

    #[test]
    fn undecodable_bytes_are_an_error_not_mojibake() {
        let path = temp_file("broken.txt", &[0xff, 0xff, 0xff]);
        match read_transcript(&path) {
            Err(TranscriptError::Decode {
                kind: DecodeError::Unknown,
                ..
            }) => {}
            other => panic!("应当是编码错误，实际: {other:?}"),
        }
    }

    #[test]
    fn a_binary_file_renamed_to_txt_is_refused() {
        let path = temp_file("fake.txt", b"PK\x03\x04\x00\x00rest");
        match read_transcript(&path) {
            Err(TranscriptError::Decode {
                kind: DecodeError::NotText,
                ..
            }) => {}
            other => panic!("应当是「不像文本文件」，实际: {other:?}"),
        }
    }

    #[test]
    fn text_that_never_went_through_bytes_has_no_encoding() {
        let t = parse_transcript(TranscriptKind::Plain, "粘贴进来的一行。").unwrap();
        assert_eq!(t.encoding, None);
    }
}

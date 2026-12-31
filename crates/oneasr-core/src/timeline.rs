use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::sentence_boundary::{
    SentenceBoundaryRequest, SourceSentences, WordTokenDto, build_sentences_from_transcript,
    build_source_sentences_from_words, source_sentences_to_srt,
};
use crate::subtitle::ass::KaraokeStyle;
use crate::subtitle::segmenter::WordToken;
use crate::text_script::{self, TextScript};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cue {
    pub index: usize,
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

pub fn enforce_monotonic(cues: &mut [Cue]) {
    for i in 0..cues.len() {
        if let Some(next_start) = cues.get(i + 1).map(|c| c.start_ms)
            && cues[i].end_ms > next_start
        {
            cues[i].end_ms = next_start.max(cues[i].start_ms);
        }
    }
}

/// 导出与渲染的默认最小字幕停留时长（毫秒）：仅在后方存在空白时向后延展，
/// 不改切点、不侵占下一句起点，用于消除对齐器把拖音/感叹压成 0.08–0.45s 造成的闪屏。
/// 不含单条字幕、尾条（无媒体总长上限）与零时长塌缩条目。
pub const DEFAULT_MIN_CUE_DURATION_MS: u64 = 600;

/// F2（全整数毫秒）：计算单条字幕在“仅向后借空白、不侵占下一条起点”规则下的可见结束时间。
/// `raw == 0`、`next_start_ms == None` 或 `min_ms == 0` 时返回 `end_ms`；
/// 若 `next_start_ms < end_ms`（时间重叠），`blank = 0`，绝不回缩 `end_ms`。
pub(crate) fn visible_cue_end_ms(
    start_ms: u64,
    end_ms: u64,
    next_start_ms: Option<u64>,
    min_ms: u64,
) -> u64 {
    let raw = end_ms.saturating_sub(start_ms);
    if raw == 0 || min_ms == 0 {
        return end_ms;
    }
    let Some(next_start) = next_start_ms else {
        return end_ms;
    };
    let blank = next_start.saturating_sub(end_ms);
    let extend = min_ms.saturating_sub(raw).min(blank);
    end_ms.saturating_add(extend)
}

pub(crate) fn apply_min_cue_duration(sentences: &mut SourceSentences, min_ms: u64) {
    if min_ms == 0 || sentences.translation_sentences.len() < 2 {
        return;
    }
    let cues = &mut sentences.translation_sentences;
    for i in 0..cues.len() - 1 {
        let next_start = cues[i + 1].start_ms;
        cues[i].end_ms =
            visible_cue_end_ms(cues[i].start_ms, cues[i].end_ms, Some(next_start), min_ms);
    }
}

pub fn round_millis(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

pub fn place_aligned(
    text: &str,
    chunk_start_sec: f64,
    rel_start_sec: f64,
    rel_end_sec: f64,
) -> WordToken {
    let start = rel_start_sec.max(0.0);
    place(
        text,
        chunk_start_sec + start,
        chunk_start_sec + rel_end_sec.max(start),
    )
}

pub fn place_whole(text: &str, abs_start_sec: f64, abs_end_sec: f64) -> WordToken {
    place(text, abs_start_sec, abs_end_sec.max(abs_start_sec))
}

fn place(text: &str, abs_start_sec: f64, abs_end_sec: f64) -> WordToken {
    WordToken {
        start: round_millis(abs_start_sec),
        end: round_millis(abs_end_sec),
        word: text.to_string(),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Timeline {
    pub version: u32,

    pub media: String,

    pub lang: String,

    pub preset: String,

    #[serde(default)]
    pub vad_speech_segments: Vec<(f64, f64)>,

    /// 这张时间线是用 VAD 精修跑出来的。断句层靠它在大停顿处硬切，所以它必须
    /// 跟词一起落盘：重渲染（历史 / CLI render）没有别的渠道知道这件事，靠调用
    /// 方传参就会静默退回「大停顿并成一条」。
    #[serde(default)]
    pub vad_refine: bool,
    pub words: Vec<TimelineWord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimelineWord {
    pub text: String,

    pub start: f64,
    pub end: f64,
}

fn round_ms(sec: f64) -> f64 {
    (sec * 1000.0).round() / 1000.0
}

impl Timeline {
    pub const VERSION: u32 = 1;

    pub fn from_words(
        media: impl Into<String>,
        lang: impl Into<String>,
        preset: impl Into<String>,
        vad_speech_segments: Vec<(f64, f64)>,
        vad_refine: bool,
        words: Vec<WordToken>,
    ) -> Self {
        Self {
            version: Self::VERSION,
            media: media.into(),
            lang: lang.into(),
            preset: preset.into(),

            vad_speech_segments: vad_speech_segments
                .into_iter()
                .map(|(start, end)| (round_ms(start), round_ms(end)))
                .collect(),
            vad_refine,
            words: words
                .into_iter()
                .map(|w| TimelineWord {
                    text: w.word,
                    start: round_ms(w.start),
                    end: round_ms(w.end),
                })
                .collect(),
        }
    }

    pub fn to_words(&self) -> Vec<WordToken> {
        self.words
            .iter()
            .map(|w| WordToken {
                start: w.start,
                end: w.end,
                word: w.text.clone(),
            })
            .collect()
    }

    pub fn ensure_supported(&self) -> Result<(), String> {
        if self.version != Self::VERSION {
            return Err(format!(
                "timeline version {} is not this build's ({})",
                self.version,
                Self::VERSION
            ));
        }
        if self.words.is_empty() {
            return Err("timeline has no words".to_string());
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct RenderOptions {
    pub preset: Option<String>,

    pub script: TextScript,

    pub transcript: Option<String>,

    pub srt: bool,

    pub vtt: bool,

    pub ass: bool,

    pub lrc: bool,

    /// 可选的音频总时长（毫秒），用于一次成型输出 LRC 的 `[length:mm:ss]` 标签。
    pub lrc_length_ms: Option<u64>,

    pub json: bool,

    pub min_cue_duration_ms: Option<u64>,

    pub beautify: bool,
}

pub struct Rendered {
    pub sentences: SourceSentences,
    pub srt: Option<String>,
    pub vtt: Option<String>,
    pub ass: Option<String>,
    pub lrc: Option<String>,
    pub json: Option<String>,
}

pub fn render(timeline: &Timeline, opts: &RenderOptions) -> Result<Rendered, String> {
    timeline.ensure_supported()?;
    let stem = crate::paths::media_stem(std::path::Path::new(&timeline.media));
    let request = SentenceBoundaryRequest {
        task_id: stem,
        media_path: timeline.media.clone(),
        source_lang: timeline.lang.clone(),
        subtitle_length_preset: opts
            .preset
            .clone()
            .unwrap_or_else(|| timeline.preset.clone()),
        words: timeline
            .to_words()
            .into_iter()
            .map(|w| WordTokenDto {
                start: w.start,
                end: w.end,
                word: w.word,
            })
            .collect(),
        vad_speech_segments: timeline.vad_speech_segments.clone(),
        vad_refine: timeline.vad_refine,
    };
    let sentences = match opts.transcript.as_deref() {
        Some(text) => build_sentences_from_transcript(request, text)?,
        None => {
            let mut s = build_source_sentences_from_words(request)?;

            text_script::convert_sentences(&mut s, opts.script);
            s
        }
    };
    let mut sentences = sentences;

    let beautify = opts.beautify && opts.transcript.is_none();
    if beautify {
        for sentence in &mut sentences.translation_sentences {
            sentence.text = crate::subtitle::polish::polish_cue_text(&sentence.text);
        }
        sentences
            .translation_sentences
            .retain(|sentence| !sentence.text.trim().is_empty());
        sentences.sentence_total = sentences.translation_sentences.len();
    }
    if let Some(min_ms) = opts.min_cue_duration_ms {
        apply_min_cue_duration(&mut sentences, min_ms);
    }

    let json = if opts.json {
        Some(
            serde_json::to_string_pretty(&SubtitleJson::new(timeline, &sentences))
                .map_err(|e| e.to_string())?,
        )
    } else {
        None
    };

    Ok(Rendered {
        json,
        srt: opts.srt.then(|| source_sentences_to_srt(&sentences)),
        vtt: opts
            .vtt
            .then(|| crate::sentence_boundary::source_sentences_to_vtt(&sentences)),
        ass: opts.ass.then(|| {
            crate::subtitle::ass::to_ass_with(
                &sentences,
                &KaraokeStyle::default(),
                beautify,
                opts.transcript.is_some(),
            )
        }),
        lrc: opts.lrc.then(|| {
            crate::sentence_boundary::source_sentences_to_lrc_with_length(
                &sentences,
                opts.lrc_length_ms,
            )
        }),
        sentences,
    })
}

#[derive(Serialize)]
struct SubtitleJson<'a> {
    version: u32,
    media: &'a str,
    language: &'a str,
    text: String,
    duration: f64,
    segments: Vec<SubtitleJsonSegment<'a>>,
}

#[derive(Serialize)]
struct SubtitleJsonSegment<'a> {
    id: usize,
    start: f64,
    end: f64,
    text: &'a str,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    words: Vec<SubtitleJsonWord<'a>>,
}

#[derive(Serialize)]
struct SubtitleJsonWord<'a> {
    text: &'a str,
    start: f64,
    end: f64,
}

impl<'a> SubtitleJson<'a> {
    fn new(timeline: &'a Timeline, sentences: &'a SourceSentences) -> Self {
        let text = sentences
            .translation_sentences
            .iter()
            .map(|sentence| sentence.text.as_str())
            .collect::<Vec<_>>()
            .join(
                "
",
            );
        let duration = sentences
            .translation_sentences
            .last()
            .map(|sentence| round_ms(sentence.end_ms as f64 / 1000.0))
            .unwrap_or(0.0);
        Self {
            version: Timeline::VERSION,
            media: &timeline.media,
            language: &timeline.lang,
            text,
            duration,
            segments: sentences
                .translation_sentences
                .iter()
                .map(|sentence| {
                    let words = sentences
                        .words
                        .get(sentence.word_start..=sentence.word_end)
                        .map(|slice| {
                            slice
                                .iter()
                                .map(|word| SubtitleJsonWord {
                                    text: word.word.as_str(),
                                    start: round_ms(word.start),
                                    end: round_ms(word.end),
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    SubtitleJsonSegment {
                        id: sentence.sentence_id,
                        start: round_ms(sentence.start_ms as f64 / 1000.0),
                        end: round_ms(sentence.end_ms as f64 / 1000.0),
                        text: sentence.text.as_str(),
                        words,
                    }
                })
                .collect(),
        }
    }
}

pub fn read_timeline(path: &Path) -> Result<Timeline, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let timeline: Timeline =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    timeline.ensure_supported()?;
    Ok(timeline)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeline_rounds_f32_noise_to_milliseconds() {
        let noisy = f64::from(0.07_f32);
        assert!((noisy - 0.07).abs() > 1e-11, "前提：f32 展开确实有尾巴");

        let timeline = Timeline::from_words(
            "a.wav",
            "zh",
            "standard",
            vec![(noisy, f64::from(4.06_f32))],
            true,
            vec![word("你好", noisy, f64::from(0.39_f32))],
        );
        assert_eq!(timeline.vad_speech_segments[0], (0.07, 4.06));
        assert!(timeline.vad_refine);
        assert_eq!(timeline.words[0].start, 0.07);

        let json = serde_json::to_string(&timeline).unwrap();
        assert!(!json.contains("0.07000000029802322"), "{json}");
    }

    fn word(text: &str, start: f64, end: f64) -> WordToken {
        WordToken {
            start,
            end,
            word: text.to_string(),
        }
    }

    fn timeline_of(words: Vec<WordToken>) -> Timeline {
        Timeline::from_words(
            "clip.mp4",
            "zh",
            "standard",
            vec![(0.0, 60.0)],
            false,
            words,
        )
    }

    fn all_options() -> RenderOptions {
        RenderOptions {
            preset: None,
            transcript: None,
            script: TextScript::Original,
            srt: true,
            vtt: false,
            ass: false,
            lrc: false,
            lrc_length_ms: None,
            json: false,
            beautify: false,
            min_cue_duration_ms: None,
        }
    }

    #[test]
    fn rerender_splits_long_pause_regardless_of_refine_and_keeps_flag() {
        // 真实长节奏停顿无论精修开关如何都会断句；精修开关负责把 >2s 停顿标为硬边界
        // 并随时间线序列化保留，保证重渲染可复现。
        let words = vec![
            word("I", 0.0, 0.3),
            word("don't", 0.3, 0.6),
            word("know", 27.0, 27.3),
            word("this", 27.3, 27.9),
        ];
        let refined = Timeline::from_words(
            "clip.mp4",
            "en",
            "standard",
            vec![(0.0, 0.6), (27.0, 27.9)],
            true,
            words.clone(),
        );
        let plain = Timeline::from_words(
            "clip.mp4",
            "en",
            "standard",
            vec![(0.0, 0.6), (27.0, 27.9)],
            false,
            words,
        );
        let count = |tl: &Timeline| {
            render(tl, &all_options())
                .expect("render")
                .sentences
                .translation_sentences
                .len()
        };
        assert_eq!(count(&refined), 2, "大停顿处必须断句");
        assert_eq!(count(&plain), 2, "节奏停顿不依赖 ASR 精修开关");
        // 开关跟着时间线走：序列化再读回仍能复现同样的切句。
        let back: Timeline =
            serde_json::from_str(&serde_json::to_string(&refined).unwrap()).unwrap();
        assert!(back.vad_refine);
        assert_eq!(count(&back), 2);
        // 旧时间线没有该字段时读成 false，不报错（长节奏停顿仍按停顿本身断句）。
        let legacy: Timeline = serde_json::from_str(
            r#"{"version":1,"media":"m.mp4","lang":"en","preset":"standard",
               "vad_speech_segments":[],"words":[{"text":"hi","start":0.0,"end":1.0}]}"#,
        )
        .expect("legacy timeline");
        assert!(!legacy.vad_refine);
    }

    #[test]
    fn json_export_contains_rendered_segments_not_raw_words_only() {
        let timeline = timeline_of(vec![word("你好", 0.0, 0.4), word("世界", 0.5, 0.9)]);
        let rendered = render(
            &timeline,
            &RenderOptions {
                json: true,
                ..all_options()
            },
        )
        .expect("render json");
        let body = rendered.json.expect("json requested");
        let parsed: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert!(
            parsed["segments"]
                .as_array()
                .is_some_and(|rows| !rows.is_empty()),
            "导出 JSON 要有 segments: {body}"
        );
        assert_eq!(parsed["segments"][0]["text"], "你好世界");
        assert_eq!(parsed["text"], "你好世界");
        assert!(
            parsed["segments"][0]["words"]
                .as_array()
                .is_some_and(|rows| rows.len() == 2),
            "词级时间应挂在对应句子下面: {body}"
        );
        assert!(
            parsed.get("vad_speech_segments").is_none(),
            "内部字段不该出现在导出 JSON 里"
        );
    }

    #[test]
    fn place_aligned_offsets_clamps_and_rounds_once() {
        let w = place_aligned("好", 7.44, 0.0, 0.1234);
        assert_eq!((w.start, w.end), (7.44, 7.563));

        let w = place_aligned("好", 10.0, -0.5, -0.9);
        assert_eq!((w.start, w.end), (10.0, 10.0));

        let w = place_aligned("好", 1.0, 0.5, 0.2);
        assert_eq!((w.start, w.end), (1.5, 1.5));
    }

    #[test]
    fn place_whole_applies_the_same_rounding() {
        let whole = place_whole("短句", 0.1234, 0.2);
        let aligned = place_aligned("短句", 0.1234, 0.0, 0.0766);
        assert_eq!(
            (whole.start, whole.end, whole.word.as_str()),
            (aligned.start, aligned.end, aligned.word.as_str())
        );
        assert_eq!(place_whole("短句", 1.0, 0.5).end, 1.0);
    }

    #[test]
    fn monotonic_clamps_overlaps_and_leaves_the_rest_alone() {
        let mut cues = vec![
            Cue {
                index: 1,
                start_ms: 1000,
                end_ms: 2000,
                text: "a".into(),
            },
            Cue {
                index: 2,
                start_ms: 1500,
                end_ms: 3000,
                text: "b".into(),
            },
        ];
        enforce_monotonic(&mut cues);
        assert_eq!((cues[0].start_ms, cues[0].end_ms), (1000, 1500));
        assert_eq!((cues[1].start_ms, cues[1].end_ms), (1500, 3000));

        let mut flat = vec![
            Cue {
                index: 1,
                start_ms: 2000,
                end_ms: 2000,
                text: "a".into(),
            },
            Cue {
                index: 2,
                start_ms: 3000,
                end_ms: 4000,
                text: "b".into(),
            },
        ];
        enforce_monotonic(&mut flat);
        assert_eq!((flat[0].start_ms, flat[0].end_ms), (2000, 2000));
        assert_eq!((flat[1].start_ms, flat[1].end_ms), (3000, 4000));
    }

    #[test]
    fn timeline_round_trips_without_drift() {
        let tl = timeline_of(vec![word("好", 0.123456, 1.987654)]);
        let json = serde_json::to_string(&tl).unwrap();
        let back: Timeline = serde_json::from_str(&json).unwrap();
        assert_eq!(back.words[0].start, tl.words[0].start);
        assert_eq!(back.words[0].end, tl.words[0].end);
        assert_eq!(back.words[0].text, "好");
    }

    #[test]
    fn a_foreign_version_is_refused_rather_than_guessed() {
        let mut tl = timeline_of(vec![word("好", 0.0, 1.0)]);
        tl.version = Timeline::VERSION + 1;
        assert!(tl.ensure_supported().is_err());
        assert!(render(&tl, &all_options()).is_err());
    }

    #[test]
    fn rendering_never_invents_a_character() {
        let words: Vec<WordToken> = "最近看到一些关于AI与语音识别，表现并不像可靠。Whisper 表现"
            .split_inclusive(|c: char| c.is_whitespace())
            .enumerate()
            .map(|(i, t)| {
                let start = i as f64 * 0.3;
                word(t.trim(), start, start + 0.25)
            })
            .collect();
        let tl = timeline_of(words.clone());
        let rendered = render(&tl, &all_options()).unwrap();
        let spoken: String = words.iter().flat_map(|w| w.word.chars()).collect();
        let shown: String = rendered
            .sentences
            .translation_sentences
            .iter()
            .flat_map(|s| s.text.chars())
            .filter(|c| !c.is_whitespace())
            .collect();
        assert_eq!(
            shown,
            spoken
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect::<String>(),
            "字幕里的每个字都必须来自对齐结果"
        );
        assert!(rendered.srt.as_deref().is_some_and(|s| !s.is_empty()));
    }

    #[test]
    fn rendering_is_deterministic_and_option_only() {
        let tl = timeline_of(
            "这是第一句，测试确定性。这是第二句，也一样。"
                .split_inclusive(|c: char| c.is_whitespace())
                .enumerate()
                .map(|(i, t)| {
                    let start = i as f64 * 0.4;
                    word(t.trim(), start, start + 0.35)
                })
                .collect(),
        );
        let a = render(&tl, &all_options()).unwrap();
        let b = render(&tl, &all_options()).unwrap();
        assert_eq!(a.srt, b.srt);
        assert_eq!(a.ass, b.ass);

        let none = RenderOptions {
            srt: false,
            ..all_options()
        };
        let empty = render(&tl, &none).unwrap();
        assert!(empty.srt.is_none() && empty.ass.is_none());
    }

    #[test]
    fn transcript_cues_are_the_authors_lines_and_beautify_never_runs() {
        let words: Vec<WordToken> = "月亮 代表 我的心，你 用 AI 吗"
            .split_whitespace()
            .flat_map(|raw| {
                let is_cjk = raw.chars().all(|c| !c.is_ascii());
                if is_cjk && raw.chars().count() > 1 {
                    raw.chars().map(|c| c.to_string()).collect::<Vec<_>>()
                } else {
                    vec![raw.to_string()]
                }
            })
            .enumerate()
            .map(|(i, t)| word(&t, i as f64 * 0.3, i as f64 * 0.3 + 0.25))
            .collect();
        let tl = timeline_of(words);
        let text = "月亮 代表 我的心，你用 AI 吗";
        for beautify in [false, true] {
            let rendered = render(
                &tl,
                &RenderOptions {
                    transcript: Some(text.into()),
                    beautify,
                    ..all_options()
                },
            )
            .unwrap();
            let srt = rendered.srt.unwrap();
            let blocks: Vec<&str> = srt.split("\n\n").filter(|b| !b.trim().is_empty()).collect();
            assert_eq!(blocks.len(), 1, "{srt}");
            let shown = blocks[0].lines().nth(2).unwrap_or_default();
            assert_eq!(
                shown, text,
                "beautify={beautify}：字幕文字必须就是文稿那一行"
            );
        }

        let ass = render(
            &tl,
            &RenderOptions {
                transcript: Some(text.into()),
                srt: false,
                ass: true,
                lrc: false,
                lrc_length_ms: None,
                ..all_options()
            },
        )
        .unwrap()
        .ass
        .expect("ass");
        let dialogue = ass
            .lines()
            .find(|l| l.starts_with("Dialogue:"))
            .expect("dialogue");
        let payload = dialogue.splitn(10, ',').nth(9).unwrap_or("");
        assert_eq!(
            payload.matches(' ').count(),
            4,
            "文稿里的每个空格都该原样保留（词间空格是可折行的普通空格）：{dialogue}"
        );
        assert!(
            !payload.contains("\\h"),
            "词间不该用硬空格：硬空格会锁死自动换行：{dialogue}"
        );
    }

    #[test]
    fn a_different_preset_reshapes_the_cues_without_touching_the_text() {
        let long: Vec<WordToken> = (0..24)
            .map(|i| {
                let start = i as f64 * 1.0;
                word(if i == 23 { "了" } else { "字" }, start, start + 0.9)
            })
            .collect();
        let tl = timeline_of(long);
        let loose = render(
            &tl,
            &RenderOptions {
                preset: Some("loose".into()),
                ..all_options()
            },
        )
        .unwrap();
        let tight = render(
            &tl,
            &RenderOptions {
                preset: Some("short".into()),
                ..all_options()
            },
        )
        .unwrap();
        assert!(
            tight.sentences.translation_sentences.len()
                > loose.sentences.translation_sentences.len(),
            "更短的预设应该切出更多条"
        );
        let letters = |r: &Rendered| -> usize {
            r.sentences
                .translation_sentences
                .iter()
                .map(|s| s.text.chars().filter(|c| !c.is_whitespace()).count())
                .sum()
        };
        assert_eq!(letters(&loose), letters(&tight), "切分不增删任何字");
    }

    #[test]
    fn beautify_rewrites_cue_text_without_moving_times_or_adding_breaks() {
        let tl = timeline_of(vec![
            word("你", 0.0, 0.2),
            word("好", 0.2, 0.4),
            word("，", 0.4, 0.4),
            word("世", 0.4, 0.6),
            word("界", 0.6, 0.8),
            word("。", 0.8, 0.8),
        ]);
        let off = render(&tl, &all_options()).unwrap();
        let on = render(
            &tl,
            &RenderOptions {
                beautify: true,
                ..all_options()
            },
        )
        .unwrap();
        let times = |r: &Rendered| -> Vec<(u64, u64)> {
            r.sentences
                .translation_sentences
                .iter()
                .map(|s| (s.start_ms, s.end_ms))
                .collect()
        };
        assert_eq!(times(&off), times(&on));
        let shown = on
            .sentences
            .translation_sentences
            .iter()
            .map(|s| s.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(!shown.contains('，') && !shown.contains('。'), "{shown}");
        assert!(!shown.contains("\n\n"));
        assert_eq!(on.sentences.translation_sentences.len(), 1);
        assert_eq!(on.sentences.translation_sentences[0].text, "你好 世界");
    }

    #[test]
    fn beautify_leaves_an_english_cue_unchanged() {
        let tl = Timeline::from_words(
            "clip.mp4",
            "en",
            "standard",
            vec![(0.0, 60.0)],
            false,
            vec![word("Hello,", 0.0, 0.4), word("world.", 0.5, 1.0)],
        );
        let on = render(
            &tl,
            &RenderOptions {
                beautify: true,
                ..all_options()
            },
        )
        .unwrap();
        let text = on
            .sentences
            .translation_sentences
            .iter()
            .map(|s| s.text.clone())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(text.contains("Hello,"), "{text}");
        assert!(text.contains("world."), "{text}");
    }

    #[test]
    fn min_cue_duration_extends_into_the_following_gap() {
        let tl = timeline_of(vec![word("对。", 0.0, 0.2), word("下一句", 1.0, 1.6)]);
        let on = render(
            &tl,
            &RenderOptions {
                srt: true,
                ass: true,
                lrc: false,
                lrc_length_ms: None,
                min_cue_duration_ms: Some(500),
                ..all_options()
            },
        )
        .unwrap();
        assert_eq!(on.sentences.translation_sentences[0].start_ms, 0);
        assert_eq!(on.sentences.translation_sentences[0].end_ms, 500);
        assert_eq!(on.sentences.translation_sentences[1].start_ms, 1000);
        assert_eq!(on.sentences.translation_sentences[1].end_ms, 1600);
        let srt = on.srt.expect("srt");
        assert!(
            srt.contains("00:00:00,000 --> 00:00:00,500"),
            "SRT 时间码应使用补长后的 end: {srt}"
        );
        let ass = on.ass.expect("ass");
        assert!(
            ass.lines()
                .any(|l| l.starts_with("Dialogue:") && l.contains("0:00:00.00,0:00:00.50")),
            "ASS Dialogue 时间应同步延长: {ass}"
        );
    }

    #[test]
    fn min_cue_duration_is_capped_by_the_next_cue_start() {
        let tl = timeline_of(vec![word("对。", 0.0, 0.2), word("下一句", 0.3, 0.8)]);
        let on = render(
            &tl,
            &RenderOptions {
                srt: true,
                min_cue_duration_ms: Some(500),
                ..all_options()
            },
        )
        .unwrap();
        assert_eq!(on.sentences.translation_sentences[0].end_ms, 300);
        assert_eq!(on.sentences.translation_sentences[1].start_ms, 300);
        let srt = on.srt.expect("srt");
        assert!(
            srt.contains("00:00:00,000 --> 00:00:00,300"),
            "空隙不足时封顶到下一句开头: {srt}"
        );
    }

    #[test]
    fn min_cue_duration_skips_zero_length_and_last_cue() {
        let tl = timeline_of(vec![
            word("对。", 0.0, 0.2),
            word("中", 1.0, 1.2),
            word("间。", 1.2, 1.4),
            word("最后。", 2.0, 2.1),
        ]);
        let on = render(
            &tl,
            &RenderOptions {
                min_cue_duration_ms: Some(500),
                ..all_options()
            },
        )
        .unwrap();
        let cues = &on.sentences.translation_sentences;
        assert_eq!(cues.last().unwrap().end_ms, 2100);
        assert!(cues[..cues.len() - 1].iter().any(|c| c.end_ms == 1500));
        let mut sentences = on.sentences.clone();
        sentences.translation_sentences[0].end_ms = sentences.translation_sentences[0].start_ms;
        let zero_start = sentences.translation_sentences[0].start_ms;
        apply_min_cue_duration(&mut sentences, 500);
        assert_eq!(sentences.translation_sentences[0].end_ms, zero_start);
    }

    #[test]
    fn min_cue_duration_does_not_resurrect_a_zero_length_cue() {
        let tl = timeline_of(vec![word("对。", 0.0, 0.0), word("下一句", 1.0, 1.6)]);
        let on = render(
            &tl,
            &RenderOptions {
                srt: true,
                min_cue_duration_ms: Some(500),
                ..all_options()
            },
        )
        .unwrap();
        let cues = &on.sentences.translation_sentences;
        assert!(
            cues.iter().any(|c| c.start_ms == 0 && c.end_ms == 0),
            "零时长 cue 应保持 collapsed: {cues:?}"
        );
        let srt = on.srt.expect("srt");
        assert!(
            srt.contains("00:00:00,000 --> 00:00:00,000"),
            "SRT 不应把零时长 cue 补长: {srt}"
        );
    }

    #[test]
    fn min_cue_duration_none_is_a_noop_and_is_independent_of_beautify() {
        let tl = timeline_of(vec![word("对。", 0.0, 0.2), word("下一句", 1.0, 1.6)]);
        let with_outputs = RenderOptions {
            srt: true,
            ass: true,
            lrc: false,
            lrc_length_ms: None,
            ..all_options()
        };
        let base = render(&tl, &with_outputs).unwrap();
        assert!(
            base.srt.is_some() && base.ass.is_some(),
            "假绿防护：两条输出都必须真实生成"
        );
        let off = render(
            &tl,
            &RenderOptions {
                min_cue_duration_ms: Some(0),
                ..with_outputs
            },
        )
        .unwrap();
        assert_eq!(base.srt, off.srt);
        assert_eq!(base.ass, off.ass);

        let both = render(
            &tl,
            &RenderOptions {
                beautify: true,
                min_cue_duration_ms: Some(500),
                ..all_options()
            },
        )
        .unwrap();
        assert_eq!(both.sentences.translation_sentences[0].text, "对");
        assert_eq!(both.sentences.translation_sentences[0].end_ms, 500);
    }

    #[test]
    fn min_cue_duration_applies_in_transcript_mode_without_touching_text() {
        let tl = timeline_of(vec![
            word("甲", 0.0, 0.2),
            word("。", 0.2, 0.2),
            word("乙", 1.0, 1.6),
            word("。", 1.6, 1.6),
        ]);
        let on = render(
            &tl,
            &RenderOptions {
                transcript: Some(
                    "甲。
乙。"
                        .into(),
                ),
                min_cue_duration_ms: Some(500),
                ..all_options()
            },
        )
        .unwrap();
        let cues = &on.sentences.translation_sentences;
        assert_eq!(cues.len(), 2, "文稿两行 = 两条字幕");
        assert_eq!(cues[0].text, "甲。");
        assert_eq!(cues[1].text, "乙。");
        assert_eq!(cues[0].end_ms, 500);
    }
}

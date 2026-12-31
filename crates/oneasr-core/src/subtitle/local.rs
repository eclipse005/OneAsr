//! 局部重新处理：只在选定时间段/条目上复用真实核心管线（断句、时间轴、
//! 本地转写），不碰选区外的条目。转写/重打轴只解码选区音频，临时目录用完即删。

use std::path::{Path, PathBuf};

use crate::asr::{ProcessExportOptions, TranscriptInput};
use crate::i18n::t as ti;
use crate::settings::Settings;
use crate::subtitle::finished::{KaraokeSegment, cues_and_karaoke_from_timeline};
use crate::text_script::TextScript;
use crate::timeline::{Cue, RenderOptions, Timeline, TimelineWord};

fn clamp_pairs_to_range(
    pairs: Vec<(Cue, Vec<KaraokeSegment>)>,
    from_ms: u64,
    to_ms: u64,
) -> Vec<(Cue, Vec<KaraokeSegment>)> {
    pairs
        .into_iter()
        .filter_map(|(mut cue, segments)| {
            if cue.text.trim().is_empty() {
                return None;
            }
            cue.start_ms = cue.start_ms.clamp(from_ms, to_ms);
            cue.end_ms = cue.end_ms.clamp(cue.start_ms, to_ms);
            (cue.end_ms > cue.start_ms).then_some((cue, segments))
        })
        .collect()
}

/// 局部智能断句：把选中条目拼成合成词流（保留原时间区间），走核心
/// `timeline::render` 的断句规则重新切句；不引入新字、不改选区外时间。
pub fn resegment_cues_smart(
    cues: &[Cue],
    language: &str,
    preset: Option<&str>,
) -> Result<Vec<Cue>, String> {
    if cues.is_empty() {
        return Err(ti(crate::i18n::LOCAL_NO_SELECTION).to_string());
    }
    let min_start = cues.iter().map(|c| c.start_ms).min().unwrap_or(0);
    let max_end = cues.iter().map(|c| c.end_ms).max().unwrap_or(0);
    let mut words = Vec::new();
    for cue in cues {
        let tokens = synthetic_tokens(&cue.text);
        if tokens.is_empty() {
            continue;
        }
        let total: f64 = tokens.iter().map(|t| t.1).sum();
        let token_count = tokens.len() as f64;
        let dur = cue.end_ms.saturating_sub(cue.start_ms) as f64 / 1000.0;
        let mut at = cue.start_ms as f64 / 1000.0;
        for (text, weight) in tokens {
            let span = if total > 0.0 {
                dur * weight / total
            } else {
                dur / token_count
            };
            let start = at;
            let end = (at + span).min(cue.end_ms as f64 / 1000.0);
            words.push(TimelineWord {
                text,
                start: crate::timeline::round_millis(start),
                end: crate::timeline::round_millis(end.max(start)),
            });
            at = end;
        }
    }
    if words.is_empty() {
        return Err(ti(crate::i18n::LOCAL_NO_TEXT).to_string());
    }
    let timeline = Timeline::from_words(
        "",
        language,
        preset.unwrap_or("standard"),
        Vec::new(),
        false,
        words
            .iter()
            .map(|w| crate::subtitle::segmenter::WordToken {
                start: w.start,
                end: w.end,
                word: w.text.clone(),
            })
            .collect(),
    );
    let rendered = crate::timeline::render(
        &timeline,
        &RenderOptions {
            preset: preset.map(str::to_owned),
            script: TextScript::Original,
            transcript: None,
            srt: false,
            vtt: false,
            ass: false,
            lrc: false,
            lrc_length_ms: None,
            json: false,
            min_cue_duration_ms: Some(crate::timeline::DEFAULT_MIN_CUE_DURATION_MS),
            beautify: false,
        },
    )?;
    let out: Vec<Cue> = rendered
        .sentences
        .translation_sentences
        .into_iter()
        .filter(|s| !s.text.trim().is_empty())
        .map(|s| Cue {
            index: s.sentence_id,
            start_ms: s.start_ms.clamp(min_start, max_end),
            end_ms: s.end_ms.clamp(s.start_ms, max_end),
            text: s.text,
        })
        .filter(|c| c.end_ms > c.start_ms)
        .collect();
    if out.is_empty() {
        return Err(ti(crate::i18n::LOCAL_NO_CUES).to_string());
    }
    Ok(out)
}

/// 合成词流：ASCII 连续词为一个 token（带尾随标点），其余字符逐字一个 token。
fn synthetic_tokens(text: &str) -> Vec<(String, f64)> {
    let mut out: Vec<(String, f64)> = Vec::new();
    let mut ascii = String::new();
    let flush = |ascii: &mut String, out: &mut Vec<(String, f64)>| {
        if !ascii.is_empty() {
            let weight = ascii.chars().filter(|c| !c.is_whitespace()).count().max(1) as f64;
            out.push((std::mem::take(ascii), weight));
        }
    };
    for ch in text.chars() {
        if ch.is_whitespace() {
            flush(&mut ascii, &mut out);
        } else if ch.is_ascii_alphanumeric() || (ch.is_ascii() && !ch.is_ascii_punctuation()) {
            ascii.push(ch);
        } else if ch.is_ascii() {
            if !ascii.is_empty() {
                ascii.push(ch);
            } else {
                out.push((ch.to_string(), 1.0));
            }
        } else {
            flush(&mut ascii, &mut out);
            out.push((ch.to_string(), 1.0));
        }
    }
    flush(&mut ascii, &mut out);
    out
}

/// 选中条目的正文 → 对齐器输入：每条一行，条内换行压成空格，保证行↔条对应。
pub fn alignment_text_from_cues(cues: &[Cue]) -> String {
    cues.iter()
        .map(|cue| cue.text.replace(['\r', '\n'], " "))
        .collect::<Vec<_>>()
        .join("\n")
}

/// 把对齐结果合并回原条目：只取对齐后的起止时间，正文与分条严格保留原样。
/// 任何分条数变化、正文变化、无效时间都整批拒绝，绝不悄悄丢字/改字。
pub fn merge_realigned_cues(
    original: &[Cue],
    aligned: Vec<(Cue, Vec<KaraokeSegment>)>,
    from_ms: u64,
    to_ms: u64,
) -> Result<Vec<(Cue, Vec<KaraokeSegment>)>, String> {
    if original.is_empty() {
        return Err(ti(crate::i18n::LOCAL_NO_SELECTION).to_string());
    }
    if aligned.len() != original.len() {
        return Err(ti(crate::i18n::LOCAL_REALIGN_MISMATCH).to_string());
    }
    let mut out = Vec::with_capacity(original.len());
    for ((aligned_cue, segments), orig) in aligned.into_iter().zip(original) {
        let expected = orig.text.replace(['\r', '\n'], " ");
        if aligned_cue.text != expected {
            return Err(ti(crate::i18n::LOCAL_REALIGN_TEXT_CHANGED).to_string());
        }
        let start = aligned_cue.start_ms.clamp(from_ms, to_ms);
        let end = aligned_cue.end_ms.clamp(start, to_ms);
        if end <= start {
            return Err(ti(crate::i18n::LOCAL_REALIGN_BAD_TIME).to_string());
        }
        let mut cue = orig.clone();
        cue.start_ms = start;
        cue.end_ms = end;
        let segments = if segments.is_empty()
            || segments.iter().map(|s| s.text.as_str()).collect::<String>() == cue.text
        {
            segments
        } else {
            Vec::new()
        };
        out.push((cue, segments));
    }
    Ok(out)
}

/// 把选区切成 16k 单声道 WAV（只解码选区；目标 WAV 直接按采样切片）。
fn range_wav(
    media: &Path,
    start_ms: u64,
    end_ms: u64,
    scratch: &RetranscribeScratch,
) -> Result<PathBuf, String> {
    let from_sec = start_ms as f64 / 1000.0;
    let dur_sec = (end_ms.saturating_sub(start_ms)) as f64 / 1000.0;
    let slice_wav = scratch.dir.join("slice.wav");
    crate::media::convert_range_to_16k_mono_wav(media, from_sec, dur_sec, &slice_wav)
        .map_err(|e| format!("{}: {e}", ti(crate::i18n::LOCAL_CONVERT_FAILED)))?;
    let slice_duration = crate::media::wav_duration_sec(&slice_wav).unwrap_or(0.0);
    if slice_duration <= 0.0 {
        return Err(ti(crate::i18n::LOCAL_NO_AUDIO).to_string());
    }
    Ok(slice_wav)
}

/// 局部重新生成时间轴：把选区正文当作文稿，对只切出来的选区音频跑真实本地
/// 文稿对齐管线（`process_media_file_with_transcript_export`），保留用户校对
/// 的正文与原分条，只取对齐后的时间；分条/正文校验不过整批丢弃。
pub fn realign_range(
    media: &Path,
    start_ms: u64,
    end_ms: u64,
    cues: &[Cue],
    settings: &Settings,
    data_root: &Path,
) -> Result<Vec<(Cue, Vec<KaraokeSegment>)>, String> {
    if end_ms <= start_ms {
        return Err(ti(crate::i18n::LOCAL_EMPTY_RANGE).to_string());
    }
    if cues.is_empty() {
        return Err(ti(crate::i18n::LOCAL_NO_SELECTION).to_string());
    }
    let lines = alignment_text_from_cues(cues);
    if lines.trim().is_empty() {
        return Err(ti(crate::i18n::LOCAL_NO_TEXT).to_string());
    }
    if !media.is_file() {
        return Err(format!(
            "{}: {}",
            ti(crate::i18n::LOCAL_NO_MEDIA),
            media.display()
        ));
    }
    let scratch = RetranscribeScratch::new(data_root, start_ms)?;
    let slice_wav = range_wav(media, start_ms, end_ms, &scratch)?;
    let mut row = settings.clone();
    row.output_dir = scratch.dir.join("out");
    row.save_next_to_source = false;
    row.output_srt = true;
    row.output_txt = false;
    row.output_vtt = false;
    row.output_ass = false;
    row.output_lrc = false;
    row.output_json = false;
    let transcript = TranscriptInput {
        text: lines.clone(),
        path: None,
    };
    let timeline_path = scratch.dir.join("timeline.json");
    crate::asr::process_media_file_with_transcript_export(
        &slice_wav,
        "local-slice.wav",
        &transcript,
        &row,
        &scratch.dir,
        |_| {},
        ProcessExportOptions {
            words_json: None,
            timeline_json: false,
            timeline_cache: Some(timeline_path.clone()),
        },
    )
    .map_err(|e| e.to_string())?;
    if !timeline_path.is_file() {
        return Err(ti(crate::i18n::LOCAL_TIMELINE_MISSING).to_string());
    }
    let mut timeline = crate::timeline::read_timeline(&timeline_path)?;
    let offset = start_ms as f64 / 1000.0;
    for word in &mut timeline.words {
        word.start += offset;
        word.end += offset;
    }
    for (start, end) in &mut timeline.vad_speech_segments {
        *start += offset;
        *end += offset;
    }
    timeline.media = media.to_string_lossy().into_owned();
    timeline.preset = row.subtitle_length_preset.clone();
    let aligned = cues_and_karaoke_from_timeline(
        &timeline,
        None,
        row.text_script_choice(),
        Some(&lines),
        row.subtitle_beautify,
    )?;
    merge_realigned_cues(cues, aligned, start_ms, end_ms)
}

/// 局部重新转写：把媒体对应时间段切出来，用当前设置和真实本地管线转写，
/// 再把词时间偏移回原媒体时间并断句。无音频/空区间/模型失败都如实报错。
pub fn retranscribe_range(
    media: &Path,
    start_ms: u64,
    end_ms: u64,
    settings: &Settings,
    data_root: &Path,
) -> Result<Vec<(Cue, Vec<KaraokeSegment>)>, String> {
    if end_ms <= start_ms {
        return Err(ti(crate::i18n::LOCAL_EMPTY_RANGE).to_string());
    }
    if !media.is_file() {
        return Err(format!(
            "{}: {}",
            ti(crate::i18n::LOCAL_NO_MEDIA),
            media.display()
        ));
    }
    let scratch = RetranscribeScratch::new(data_root, start_ms)?;
    let slice_wav = range_wav(media, start_ms, end_ms, &scratch)?;
    let mut row = settings.clone();
    row.output_dir = scratch.dir.join("out");
    row.save_next_to_source = false;
    row.output_srt = true;
    row.output_txt = false;
    row.output_vtt = false;
    row.output_ass = false;
    row.output_lrc = false;
    row.output_json = false;
    let timeline_path = scratch.dir.join("timeline.json");
    crate::asr::process_media_file_with_export(
        &slice_wav,
        "local-slice.wav",
        &row,
        &scratch.dir,
        |_| {},
        ProcessExportOptions {
            words_json: None,
            timeline_json: false,
            timeline_cache: Some(timeline_path.clone()),
        },
    )
    .map_err(|e| e.to_string())?;
    if !timeline_path.is_file() {
        return Err(ti(crate::i18n::LOCAL_TIMELINE_MISSING).to_string());
    }
    let mut timeline = crate::timeline::read_timeline(&timeline_path)?;
    let offset = start_ms as f64 / 1000.0;
    for word in &mut timeline.words {
        word.start += offset;
        word.end += offset;
    }
    for (start, end) in &mut timeline.vad_speech_segments {
        *start += offset;
        *end += offset;
    }
    timeline.media = media.to_string_lossy().into_owned();
    timeline.preset = row.subtitle_length_preset.clone();
    let pairs = cues_and_karaoke_from_timeline(
        &timeline,
        None,
        row.text_script_choice(),
        None,
        row.subtitle_beautify,
    )?;
    let pairs = clamp_pairs_to_range(pairs, start_ms, end_ms);
    if pairs.is_empty() {
        return Err(ti(crate::i18n::LOCAL_NO_CUES).to_string());
    }
    Ok(pairs)
}

/// 转写临时目录的 Drop 守卫：成功、失败、panic 都清理（含 work/out/timeline cache）。
struct RetranscribeScratch {
    dir: PathBuf,
}

impl RetranscribeScratch {
    fn new(data_root: &Path, start_ms: u64) -> Result<Self, String> {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = data_root.join("subtitle-local").join(format!(
            "{}-{}-{}",
            std::process::id(),
            start_ms,
            stamp
        ));
        std::fs::create_dir_all(&dir).map_err(|e| format!("create scratch failed: {e}"))?;
        Ok(Self { dir })
    }
}

impl Drop for RetranscribeScratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cue(start: u64, end: u64, text: &str) -> Cue {
        Cue {
            index: 1,
            start_ms: start,
            end_ms: end,
            text: text.to_string(),
        }
    }

    struct TempDir(PathBuf);

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn smart_resegment_keeps_text_and_span() {
        let cues = vec![
            cue(0, 1500, "今天天气很好我们出去玩吧"),
            cue(1500, 3000, "明天可能下雨。"),
        ];
        let out = resegment_cues_smart(&cues, "zh", Some("standard")).expect("smart");
        assert!(!out.is_empty());
        let joined: String = out.iter().map(|c| c.text.as_str()).collect();
        assert!(joined.contains("今天天气很好"));
        assert!(joined.contains("明天可能下雨"));
        for c in &out {
            assert!(c.end_ms <= 3000);
            assert!(c.end_ms >= c.start_ms);
        }
        let normalize =
            |text: &str| -> String { text.chars().filter(|ch| !ch.is_whitespace()).collect() };
        let source: String = cues.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(
            normalize(&joined),
            normalize(&source),
            "智能断句只能重排断句，不能悄悄丢字/改字"
        );
        assert!(resegment_cues_smart(&[], "zh", None).is_err());
    }

    #[test]
    fn scratch_drop_removes_temp_tree() {
        let dir =
            TempDir(std::env::temp_dir().join(format!("oneasr_scratch_{}", std::process::id())));
        let scratch = RetranscribeScratch::new(&dir.0, 123).expect("scratch");
        let path = scratch.dir.clone();
        std::fs::write(path.join("slice.wav"), b"x").unwrap();
        assert!(path.is_dir());
        drop(scratch);
        assert!(!path.exists(), "成功/失败/panic 都必须清掉临时目录");
    }

    #[test]
    fn merge_realigned_keeps_user_text_and_rejects_changes() {
        let original = vec![
            cue(100, 1000, "第一行\n换行保留"),
            cue(1000, 2000, "第二句，用户改过。"),
        ];
        let aligned = vec![
            (
                Cue {
                    index: 1,
                    start_ms: 150,
                    end_ms: 1200,
                    text: "第一行 换行保留".into(),
                },
                vec![KaraokeSegment {
                    duration_ms: 100,
                    text: "第一行 换行保留".into(),
                }],
            ),
            (
                Cue {
                    index: 2,
                    start_ms: 1300,
                    end_ms: 2500,
                    text: "第二句，用户改过。".into(),
                },
                Vec::new(),
            ),
        ];
        let merged = merge_realigned_cues(&original, aligned.clone(), 100, 2000).unwrap();
        assert_eq!(
            merged[0].0.text, "第一行\n换行保留",
            "原正文含换行必须原样保留"
        );
        assert_eq!(merged[0].0.start_ms, 150);
        assert_eq!(merged[0].0.end_ms, 1200);
        assert!(
            merged[0].1.is_empty(),
            "分段文本与原正文不一致时丢弃逐字计时"
        );
        assert_eq!(merged[1].0.text, "第二句，用户改过。");
        assert_eq!(merged[1].0.end_ms, 2000, "时间钳进选区");
        // 分条数变化拒绝。
        let mut fewer = aligned.clone();
        fewer.pop();
        assert!(merge_realigned_cues(&original, fewer, 100, 2000).is_err());
        // 正文被对齐器改动/丢字拒绝。
        let mut changed = aligned.clone();
        changed[1].0.text = "第二句，用户改过".into();
        assert!(merge_realigned_cues(&original, changed, 100, 2000).is_err());
        // 无效时间拒绝。
        let mut bad_time = aligned;
        bad_time[0].0.start_ms = 1200;
        bad_time[0].0.end_ms = 1200;
        assert!(merge_realigned_cues(&original, bad_time, 100, 2000).is_err());
    }

    #[test]
    fn alignment_text_flattens_lines_and_realign_validates_before_models() {
        let cues = vec![cue(0, 1000, "第一行\n第二行"), cue(1000, 2000, "第三行")];
        assert_eq!(alignment_text_from_cues(&cues), "第一行 第二行\n第三行");
        let dir =
            TempDir(std::env::temp_dir().join(format!("oneasr_realign_{}", std::process::id())));
        let settings = Settings::default();
        let missing = dir.0.join("no-such-media.wav");
        assert!(realign_range(&missing, 0, 1000, &cues, &settings, &dir.0).is_err());
        assert!(realign_range(&missing, 1000, 1000, &cues, &settings, &dir.0).is_err());
        let blank = vec![cue(0, 1000, "   ")];
        assert!(realign_range(&missing, 0, 1000, &blank, &settings, &dir.0).is_err());
        assert!(realign_range(&missing, 0, 1000, &[], &settings, &dir.0).is_err());
    }

    #[test]
    fn retranscribe_rejects_missing_media_and_empty_range_before_touching_models() {
        let dir =
            TempDir(std::env::temp_dir().join(format!("oneasr_local_{}", std::process::id())));
        let settings = Settings::default();
        let missing = dir.0.join("no-such-media.wav");
        assert!(retranscribe_range(&missing, 0, 1000, &settings, &dir.0).is_err());
        let media = dir.0.join("dummy.wav");
        std::fs::create_dir_all(&dir.0).ok();
        std::fs::write(&media, b"stub").ok();
        assert!(retranscribe_range(&media, 1000, 1000, &settings, &dir.0).is_err());
    }
}

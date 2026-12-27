use crate::subtitle::beautify::beautify_words_for_subtitle;
use serde::{Deserialize, Serialize};

mod assembly;
mod boundary_rules;
mod digit_glue;
mod line_break;
mod preset;
mod profile;
mod punkt_map;
mod semantic;
mod subtitle_layout;
#[cfg(test)]
mod tests;
mod types;
mod util;
mod vad_align;
mod watchability_merge;

use assembly::{
    LineSpan, build_boundaries_from_split_points, build_micro_chunks, build_sentences_from_lines,
    build_sentences_from_word_spans,
};
use preset::subtitle_length_preset_from_id;
use semantic::{build_split_points_from_hard_boundaries, split_points_to_spans};
use subtitle_layout::build_subtitle_layout_split_points;
use types::{SourceSentenceStep2, SplitReason};
use util::{from_core_words, to_core_words};
use watchability_merge::merge_watchability_spans;

pub use assembly::{source_sentences_to_srt, source_sentences_to_vtt};
pub use preset::{
    SubtitleLengthPreset, SubtitleLineBudget, subtitle_line_budget, subtitle_line_budget_for_limit,
};
pub use types::{
    BoundaryDecisionKind, SentenceBoundaryRequest, SourceSentence,
    SourceSentenceStep2 as SourceSentences,
};

pub(crate) use util::{join_words, spacing_pieces};

pub use line_break::{
    break_long_lines, break_long_lines_with_limit, count_line_units, count_text_units,
};
pub use profile::{TextMeasure, measure_text};
pub(crate) use util::is_no_space_script;

/// VAD 精修的词间大停顿阈值（秒）：超过它就必须断句、不许合并回去。
const VAD_REFINE_GAP_SPLIT_SEC: f64 = 2.0;

/// 精修开时在词间大停顿处产生硬切点（切在左词之后）。
fn vad_gap_split_points(words: &[WordTokenDto]) -> Vec<(usize, SplitReason)> {
    words
        .windows(2)
        .enumerate()
        .filter_map(|(i, pair)| {
            (pair[1].start - pair[0].end > VAD_REFINE_GAP_SPLIT_SEC)
                .then_some((i, SplitReason::VadGap))
        })
        .collect()
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct WordTokenDto {
    pub start: f64,
    pub end: f64,
    pub word: String,
}

impl WordTokenDto {
    pub(crate) fn untimed(word: impl Into<String>) -> Self {
        Self {
            start: f64::NAN,
            end: f64::NAN,
            word: word.into(),
        }
    }
}

fn normalize_for_grouping(request: &SentenceBoundaryRequest) -> Vec<WordTokenDto> {
    let mut words = from_core_words(beautify_words_for_subtitle(to_core_words(
        request.words.clone(),
    )));
    shift_trailing_opening_punctuation(&mut words);
    digit_glue::unglue_fused_ja_copula(digit_glue::glue_asr_split_digits(words))
}

/// 对齐器常把开引号/开括号粘在前一个词尾（`作“`）；粘着会让“开标点后不可切”
/// 把真正的节奏停顿锁死。把它挪到下一个词头，文本不变、时间不变。
fn shift_trailing_opening_punctuation(words: &mut [WordTokenDto]) {
    if words.len() < 2 {
        return;
    }
    for i in 0..words.len() - 1 {
        let mut chars: Vec<char> = words[i].word.chars().collect();
        let mut moved = String::new();
        while let Some(&last) = chars.last() {
            if boundary_rules::is_opening_punctuation(last) {
                moved.insert(0, last);
                chars.pop();
            } else {
                break;
            }
        }
        if !moved.is_empty() && !chars.is_empty() {
            words[i].word = chars.into_iter().collect();
            words[i + 1].word = format!("{moved}{}", words[i + 1].word);
        }
    }
}

pub fn build_source_sentences_from_words(
    request: SentenceBoundaryRequest,
) -> Result<SourceSentenceStep2, String> {
    if request.words.is_empty() {
        return Err("words is empty".to_string());
    }

    let normalized_words = normalize_for_grouping(&request);
    if normalized_words.is_empty() {
        return Err("words is empty".to_string());
    }

    let vad_index = vad_align::SpeechSegmentIndex::new(request.vad_speech_segments.clone());
    let rhythm =
        vad_align::RhythmConfig::from_gaps(&request.vad_speech_segments, &normalized_words);
    let profile = profile::profile_for_lang(&request.source_lang);
    let preset = subtitle_length_preset_from_id(&request.subtitle_length_preset);

    let micro_chunks = build_micro_chunks(&normalized_words, &vad_index);
    if micro_chunks.is_empty() {
        return Err("failed to build micro chunks".to_string());
    }

    let mut hard_split_points =
        build_split_points_from_hard_boundaries(&normalized_words[..], &*profile);
    if request.vad_refine {
        hard_split_points.extend(vad_gap_split_points(&normalized_words));
        hard_split_points.sort_by_key(|(index, _)| *index);
        hard_split_points.dedup_by_key(|(index, _)| *index);
    }
    let hard_indices: std::collections::HashSet<usize> =
        hard_split_points.iter().map(|(index, _)| *index).collect();
    let semantic_spans = split_points_to_spans(normalized_words.len(), &hard_split_points);
    let split_points = merge_split_points(
        hard_split_points.clone(),
        build_subtitle_layout_split_points(
            &normalized_words,
            &semantic_spans,
            &*profile,
            preset,
            &vad_index,
            rhythm,
        ),
    );
    let spans = split_points_to_spans(normalized_words.len(), &split_points);
    if spans.is_empty() {
        return Err("failed to build sentence spans".to_string());
    }
    let spans =
        merge_watchability_spans(&normalized_words, &spans, &*profile, preset, &hard_indices);
    debug_assert!(
        protected_cuts_preserved(&hard_indices, &spans, normalized_words.len()),
        "protected hard boundary missing from final spans"
    );
    let split_points = split_points_from_spans(&spans, &split_points, &hard_indices);

    let translation_sentences = build_sentences_from_word_spans(&normalized_words, &spans);
    let boundaries = build_boundaries_from_split_points(&micro_chunks, &split_points);

    Ok(SourceSentenceStep2 {
        task_id: request.task_id,
        media_path: request.media_path,
        source_lang: request.source_lang,
        micro_chunk_total: micro_chunks.len(),
        boundary_total: boundaries.len(),
        sentence_total: translation_sentences.len(),
        micro_chunks,
        boundaries,
        translation_sentences,
        words: normalized_words,
    })
}

pub fn build_sentences_from_transcript(
    request: SentenceBoundaryRequest,
    transcript_text: &str,
) -> Result<SourceSentenceStep2, String> {
    if request.words.is_empty() {
        return Err("words is empty".to_string());
    }
    let normalized_words = normalize_for_grouping(&request);
    if normalized_words.is_empty() {
        return Err("words is empty".to_string());
    }
    let vad_index = vad_align::SpeechSegmentIndex::new(request.vad_speech_segments.clone());
    let micro_chunks = build_micro_chunks(&normalized_words, &vad_index);
    if micro_chunks.is_empty() {
        return Err("failed to build micro chunks".to_string());
    }

    let spans = transcript_line_spans(&normalized_words, transcript_text);
    if spans.is_empty() {
        return Err("文稿的行和词对不上".to_string());
    }
    let translation_sentences = build_sentences_from_lines(&normalized_words, &spans);
    if translation_sentences.is_empty() {
        return Err("文稿的行和词对不上".to_string());
    }

    Ok(SourceSentenceStep2 {
        task_id: request.task_id,
        media_path: request.media_path,
        source_lang: request.source_lang,
        micro_chunk_total: micro_chunks.len(),

        boundary_total: 0,
        sentence_total: translation_sentences.len(),
        micro_chunks,
        boundaries: Vec::new(),
        translation_sentences,
        words: normalized_words,
    })
}

fn transcript_line_spans<'a>(words: &[WordTokenDto], text: &'a str) -> Vec<LineSpan<'a>> {
    let weight = |w: &str| w.chars().filter(|c| !c.is_whitespace()).count();
    let total: usize = words.iter().map(|word| weight(&word.word)).sum();
    let mut out: Vec<LineSpan<'a>> = Vec::new();
    let mut cursor = 0usize;
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let want = weight(line);
        if want == 0 {
            continue;
        }
        let first = cursor;
        cursor = (cursor + want).min(total);
        if cursor > first {
            out.push(LineSpan {
                first,
                last: cursor - 1,
                text: line,
            });
        }
    }
    if let Some(last) = out.last_mut()
        && cursor < total
    {
        last.last = total - 1;
    }
    out
}

fn merge_split_points(
    mut base: Vec<(usize, types::SplitReason)>,
    extra: Vec<(usize, types::SplitReason)>,
) -> Vec<(usize, types::SplitReason)> {
    base.extend(extra);
    base.sort_by_key(|(index, reason)| (*index, split_reason_priority(*reason)));
    base.dedup_by_key(|(index, _)| *index);
    base
}

fn split_reason_priority(reason: types::SplitReason) -> u8 {
    match reason {
        types::SplitReason::TerminalPunctuation => 1,
        types::SplitReason::VadGap => 1,
        types::SplitReason::SubtitleLayout => 2,
    }
}

fn protected_cuts_preserved(
    hard_indices: &std::collections::HashSet<usize>,
    spans: &[(usize, usize)],
    word_count: usize,
) -> bool {
    let final_ends: std::collections::HashSet<usize> = spans.iter().map(|(_, end)| *end).collect();
    hard_indices
        .iter()
        .filter(|&&idx| idx + 1 < word_count)
        .all(|idx| final_ends.contains(idx))
}

fn split_points_from_spans(
    spans: &[(usize, usize)],
    original: &[(usize, types::SplitReason)],
    hard_indices: &std::collections::HashSet<usize>,
) -> Vec<(usize, types::SplitReason)> {
    if spans.len() < 2 {
        return Vec::new();
    }
    let mut original_by_end = std::collections::HashMap::<usize, types::SplitReason>::new();
    for (end, reason) in original.iter().copied() {
        original_by_end.entry(end).or_insert(reason);
    }
    spans
        .iter()
        .take(spans.len() - 1)
        .map(|(_, end)| {
            let reason = if hard_indices.contains(end) {
                types::SplitReason::TerminalPunctuation
            } else {
                original_by_end
                    .get(end)
                    .copied()
                    .unwrap_or(types::SplitReason::SubtitleLayout)
            };
            (*end, reason)
        })
        .collect()
}

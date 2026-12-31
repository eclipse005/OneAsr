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
use subtitle_layout::{
    build_subtitle_layout_split_points, build_subtitle_layout_split_points_with_options,
};
use types::{BoundaryDiagRow, LayoutOptions, SourceSentenceStep2, SplitReason};
use util::{from_core_words, to_core_words};
use watchability_merge::merge_watchability_spans;

pub use assembly::{
    source_sentences_to_lrc, source_sentences_to_lrc_with_length, source_sentences_to_srt,
    source_sentences_to_vtt,
};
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
const VAD_REFINE_GAP_SPLIT_US: i128 = 2_000_000;
/// 唯一归属连续交叠静音硬保护阈值（毫秒）：即使关闭 `vad_refine` 也不跨此静音合并。
const LONG_OWNED_SILENCE_HARD_SPLIT_MS: i64 = 1500;

/// 精修开时在词间大停顿处产生硬切点（切在左词之后，冻结 P0 浮点比较口径）。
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

/// 比较 `[left_end_sec, right_start_sec]` 是否严格大于 `threshold_us` 微秒。
/// 两端先独立取整到微秒再相减，避免 `4.001 - 2.001 = 2.0000000000000004` 类浮点误差。
fn is_gap_gt_us(left_end_sec: f64, right_start_sec: f64, threshold_us: i128) -> bool {
    if !left_end_sec.is_finite() || !right_start_sec.is_finite() {
        return false;
    }
    let left_us = (left_end_sec * 1_000_000.0).round() as i128;
    let right_us = (right_start_sec * 1_000_000.0).round() as i128;
    right_us - left_us > threshold_us
}

/// 精修开时的微秒精确版本（严格大于 2000 ms），仅在 `LayoutOptions::exact_vad_refine` 启用。
fn vad_gap_split_points_exact(words: &[WordTokenDto]) -> Vec<(usize, SplitReason)> {
    words
        .windows(2)
        .enumerate()
        .filter_map(|(i, pair)| {
            is_gap_gt_us(pair[0].end, pair[1].start, VAD_REFINE_GAP_SPLIT_US)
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
    build_source_sentences_with_options(request, LayoutOptions::default_product(), None, None)
}

fn build_source_sentences_with_options(
    request: SentenceBoundaryRequest,
    options: LayoutOptions,
    soft_may_cuts: Option<&std::collections::HashMap<usize, f64>>,
    mut diag_out: Option<&mut Vec<BoundaryDiagRow>>,
) -> Result<SourceSentenceStep2, String> {
    if request.words.is_empty() {
        return Err("words is empty".to_string());
    }

    let normalized_words = normalize_for_grouping(&request);
    if normalized_words.is_empty() {
        return Err("words is empty".to_string());
    }

    // R20 #2: P1 下 F1、实际交集索引和节奏统计共用 R3 清洗后的语音并集；P0 保留原输入。
    let cleaned_vad = options
        .use_f1_ownership
        .then(|| vad_align::speech_segments_union_sec(&request.vad_speech_segments));
    let vad_for_index = cleaned_vad
        .as_deref()
        .unwrap_or(&request.vad_speech_segments);
    let vad_index = vad_align::SpeechSegmentIndex::new(vad_for_index.to_vec());
    let ownership = (options.use_f1_ownership
        || options.use_local_log_gap_rhythm
        || options.protect_long_owned_silence
        || diag_out.is_some())
    .then(|| vad_align::SilenceOwnership::compute(&normalized_words, &request.vad_speech_segments));
    let ownership_for_layout = options
        .use_f1_ownership
        .then_some(ownership.as_ref())
        .flatten();
    let local_rhythm = options
        .use_local_log_gap_rhythm
        .then(|| {
            ownership
                .as_ref()
                .map(vad_align::LocalRhythmField::from_ownership)
        })
        .flatten();
    let rhythm = vad_align::RhythmConfig::from_gaps(vad_for_index, &normalized_words);
    let profile = profile::profile_for_lang(&request.source_lang);
    let preset = subtitle_length_preset_from_id(&request.subtitle_length_preset);

    let micro_chunks = build_micro_chunks(&normalized_words, &vad_index);
    if micro_chunks.is_empty() {
        return Err("failed to build micro chunks".to_string());
    }

    let mut hard_split_points =
        build_split_points_from_hard_boundaries(&normalized_words[..], &*profile);
    if request.vad_refine {
        let refine_points = if options.exact_vad_refine {
            vad_gap_split_points_exact(&normalized_words)
        } else {
            vad_gap_split_points(&normalized_words)
        };
        hard_split_points.extend(refine_points);
        hard_split_points.sort_by_key(|(index, reason)| (*index, split_reason_priority(*reason)));
        hard_split_points.dedup_by_key(|(index, _)| *index);
    }
    if options.protect_long_owned_silence
        && let Some(own) = ownership.as_ref()
    {
        let silence_hard: Vec<(usize, SplitReason)> = own
            .by_boundary
            .iter()
            .enumerate()
            .filter_map(|(i, b)| {
                (b.valid && b.peak_ms >= LONG_OWNED_SILENCE_HARD_SPLIT_MS)
                    .then_some((i, SplitReason::VadGap))
            })
            .collect();
        if !silence_hard.is_empty() {
            hard_split_points = merge_split_points(hard_split_points, silence_hard);
        }
    }
    let hard_indices: std::collections::HashSet<usize> =
        hard_split_points.iter().map(|(index, _)| *index).collect();
    if let (Some(rows), Some(own)) = (diag_out.as_deref_mut(), ownership.as_ref()) {
        rows.clear();
        let mut hard_reason_by_idx = std::collections::HashMap::<usize, SplitReason>::new();
        for &(idx, reason) in &hard_split_points {
            hard_reason_by_idx.entry(idx).or_insert(reason);
        }
        for i in 0..normalized_words.len().saturating_sub(1) {
            let b = own.by_boundary[i];
            let lw = &normalized_words[i].word;
            let rw = &normalized_words[i + 1].word;
            let orig_hard_reason = hard_reason_by_idx.get(&i).copied();
            let r_ev = local_rhythm.as_ref().and_then(|f| f.by_boundary.get(i));
            rows.push(BoundaryDiagRow {
                boundary_idx: i,
                left_end_ms: b.left_end_ms,
                right_start_ms: b.right_start_ms,
                left_word: lw.clone(),
                right_word: rw.clone(),
                gap_ms: b.gap_ms,
                full_ms: b.full_ms,
                peak_ms: b.peak_ms,
                sum_ms: b.sum_ms,
                owned_silence_count: b.owned_count,
                orig_hard_reason,
                numeric_legacy: boundary_rules::is_numeric_continuation(lw, rw),
                numeric_narrow: boundary_rules::is_numeric_continuation_narrow(lw, rw),
                base_cost: None,
                local_candidate_ok: orig_hard_reason.is_some(),
                dp_path_reachable: orig_hard_reason.is_some(),
                whole_span_reachable: orig_hard_reason.is_none(),
                pause_reward: r_ev.map(|e| e.pause_reward),
                z_word: r_ev.and_then(|e| e.z_word),
                z_vad: r_ev.and_then(|e| e.z_vad),
                best_cost_with_cut: None,
                best_cost_without_cut: None,
                dp_selected: orig_hard_reason.is_some(),
                reverted_by_postprocess: false,
                unreach_reason: None,
                final_cut: false,
            });
        }
    }
    let semantic_spans = split_points_to_spans(normalized_words.len(), &hard_split_points);
    let layout_points = if !options.use_f1_ownership
        && !options.exact_vad_refine
        && !options.narrow_numeric
        && !options.two_way_may_cut
        && !options.use_visible_duration
        && !options.disable_quality_forbid_whole
        && !options.use_local_log_gap_rhythm
        && soft_may_cuts.is_none()
        && diag_out.is_none()
    {
        build_subtitle_layout_split_points(
            &normalized_words,
            &semantic_spans,
            &*profile,
            preset,
            &vad_index,
            rhythm,
        )
    } else {
        build_subtitle_layout_split_points_with_options(
            &normalized_words,
            &semantic_spans,
            &*profile,
            preset,
            &vad_index,
            rhythm,
            options,
            ownership_for_layout,
            local_rhythm.as_ref(),
            soft_may_cuts,
            diag_out.as_deref_mut(),
        )
    };
    let split_points = merge_split_points(hard_split_points.clone(), layout_points);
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
    if let Some(rows) = diag_out {
        let final_ends: std::collections::HashSet<usize> = spans
            .iter()
            .take(spans.len().saturating_sub(1))
            .map(|(_, end)| *end)
            .collect();
        for row in rows.iter_mut() {
            row.final_cut = final_ends.contains(&row.boundary_idx);
            row.reverted_by_postprocess = row.dp_selected && !row.final_cut;
        }
    }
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

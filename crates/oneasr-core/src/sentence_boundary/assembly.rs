use crate::sentence_boundary::WordTokenDto;
use crate::subtitle::srt::to_srt_from_cues;
use crate::timeline::Cue;

use super::types::{
    BoundaryDecision, BoundaryDecisionKind, MicroChunk, SourceSentence, SourceSentenceStep2,
    SplitReason,
};
use super::util::join_words;
use super::util::{gap_ms, seconds_to_ms};
use super::vad_align::SpeechSegmentIndex;

pub fn source_sentences_to_srt(step2: &SourceSentenceStep2) -> String {
    let cues = step2
        .translation_sentences
        .iter()
        .map(|sentence| Cue {
            index: sentence.sentence_id,
            start_ms: sentence.start_ms,
            end_ms: sentence.end_ms,
            text: sentence.text.clone(),
        })
        .collect::<Vec<_>>();
    to_srt_from_cues(&cues)
}

pub fn source_sentences_to_vtt(step2: &SourceSentenceStep2) -> String {
    let cues = step2
        .translation_sentences
        .iter()
        .map(|sentence| Cue {
            index: sentence.sentence_id,
            start_ms: sentence.start_ms,
            end_ms: sentence.end_ms,
            text: sentence.text.clone(),
        })
        .collect::<Vec<_>>();
    crate::subtitle::vtt::to_vtt_from_cues(&cues)
}

pub fn source_sentences_to_lrc(step2: &SourceSentenceStep2) -> String {
    source_sentences_to_lrc_with_length(step2, None)
}

pub fn source_sentences_to_lrc_with_length(
    step2: &SourceSentenceStep2,
    length_ms: Option<u64>,
) -> String {
    let cues = step2
        .translation_sentences
        .iter()
        .map(|sentence| Cue {
            index: sentence.sentence_id,
            start_ms: sentence.start_ms,
            end_ms: sentence.end_ms,
            text: sentence.text.clone(),
        })
        .collect::<Vec<_>>();
    crate::subtitle::lrc::to_lrc_from_cues_with_length(&cues, length_ms)
}

pub(super) fn build_micro_chunks(
    words: &[WordTokenDto],
    vad_index: &SpeechSegmentIndex,
) -> Vec<MicroChunk> {
    words
        .iter()
        .enumerate()
        .map(|(index, word)| {
            let gap_before_ms = index
                .checked_sub(1)
                .and_then(|prev| words.get(prev))
                .map(|prev| gap_ms(prev.end, word.start))
                .unwrap_or(0);
            let gap_after_ms = words
                .get(index + 1)
                .map(|next| gap_ms(word.end, next.start))
                .unwrap_or(0);
            let hard_split_before = index
                .checked_sub(1)
                .and_then(|prev| words.get(prev))
                .map(|prev| vad_index.crosses_silence(prev.end, word.start))
                .unwrap_or(false);
            let hard_split_after = words
                .get(index + 1)
                .map(|next| vad_index.crosses_silence(word.end, next.start))
                .unwrap_or(false);
            MicroChunk {
                chunk_id: index + 1,
                start_ms: seconds_to_ms(word.start),
                end_ms: seconds_to_ms(word.end.max(word.start)),
                text: word.word.clone(),
                word_start: index,
                word_end: index,
                gap_before_ms,
                gap_after_ms,
                hard_split_before,
                hard_split_after,
            }
        })
        .collect()
}

pub(super) fn build_sentences_from_word_spans(
    words: &[WordTokenDto],
    spans: &[(usize, usize)],
) -> Vec<SourceSentence> {
    let mut out: Vec<SourceSentence> = Vec::with_capacity(spans.len());
    for (start, end) in spans.iter().copied() {
        if let Some((start_ms, end_ms)) = word_span_time(words, start, end) {
            out.push(SourceSentence {
                sentence_id: out.len() + 1,
                start_ms,
                end_ms,
                text: join_words(words[start..=end].iter().map(|word| word.word.as_str())),
                word_start: start,
                word_end: end,
                chunk_start: start + 1,
                chunk_end: end + 1,
            });
        }
    }
    out
}

pub(super) struct LineSpan<'a> {
    pub first: usize,
    pub last: usize,
    pub text: &'a str,
}

pub(super) fn build_sentences_from_lines(
    words: &[WordTokenDto],
    lines: &[LineSpan<'_>],
) -> Vec<SourceSentence> {
    let stream = CharStream::new(words);
    let mut out: Vec<SourceSentence> = Vec::with_capacity(lines.len());
    for line in lines {
        let (first, last) = (line.first, line.last);
        let Some((start_ms, end_ms)) = stream.span_time(first, last) else {
            continue;
        };
        out.push(SourceSentence {
            sentence_id: out.len() + 1,
            start_ms,
            end_ms,
            text: line.text.to_string(),

            word_start: stream.token_of(first),
            word_end: stream.token_of(last),
            chunk_start: stream.token_of(first) + 1,
            chunk_end: stream.token_of(last) + 1,
        });
    }
    out
}

struct CharStream {
    cells: Vec<Cell>,

    token_times: Vec<(f64, f64)>,
}

#[derive(Clone, Copy)]
struct Cell {
    token: usize,
    index: usize,
    count: usize,
    is_mark: bool,
}

impl CharStream {
    fn new(words: &[WordTokenDto]) -> Self {
        let mut cells = Vec::new();
        let mut token_times = Vec::with_capacity(words.len());
        for (token, word) in words.iter().enumerate() {
            token_times.push((word.start, word.end));
            let chars: Vec<char> = word.word.chars().filter(|c| !c.is_whitespace()).collect();
            let count = chars.iter().filter(|c| c.is_alphanumeric()).count();
            let mut index = 0usize;
            for ch in chars {
                let is_mark = !ch.is_alphanumeric();
                cells.push(Cell {
                    token,
                    index,
                    count,
                    is_mark,
                });
                if !is_mark {
                    index += 1;
                }
            }
        }
        Self { cells, token_times }
    }

    fn token_of(&self, char_index: usize) -> usize {
        self.cells
            .get(char_index)
            .map(|cell| cell.token)
            .unwrap_or_else(|| self.token_times.len().saturating_sub(1))
    }

    fn start_of(&self, char_index: usize) -> Option<f64> {
        let cell = *self.cells.get(char_index)?;
        let (start, end) = self.token_times[cell.token];
        if cell.is_mark || cell.count == 0 {
            return Some(start);
        }
        Some(start + (end - start) * cell.index as f64 / cell.count as f64)
    }

    fn end_of(&self, char_index: usize) -> Option<f64> {
        let cell = *self.cells.get(char_index)?;
        let (start, end) = self.token_times[cell.token];
        if cell.is_mark || cell.count == 0 {
            return Some(end);
        }
        Some(start + (end - start) * (cell.index + 1) as f64 / cell.count as f64)
    }

    fn first_spoken_start(&self, char_index: usize) -> Option<f64> {
        self.cells
            .iter()
            .enumerate()
            .skip(char_index)
            .find(|(_, cell)| !cell.is_mark && cell.count > 0)
            .and_then(|(index, _)| self.start_of(index))
            .or_else(|| self.start_of(char_index))
    }

    fn span_time(&self, first: usize, last: usize) -> Option<(u64, u64)> {
        let start = self.first_spoken_start(first)?;
        let end = self.end_of(last)?.max(start);
        Some((seconds_to_ms(start), seconds_to_ms(end)))
    }
}

fn word_span_time(words: &[WordTokenDto], start: usize, end: usize) -> Option<(u64, u64)> {
    if start >= words.len() || end >= words.len() || start > end {
        return None;
    }
    Some((
        seconds_to_ms(words[start].start),
        seconds_to_ms(words[end].end.max(words[start].start)),
    ))
}

pub(super) fn build_boundaries_from_split_points(
    micro_chunks: &[MicroChunk],
    split_points: &[(usize, SplitReason)],
) -> Vec<BoundaryDecision> {
    if micro_chunks.len() < 2 {
        return Vec::new();
    }

    let mut split_by_end = std::collections::HashMap::<usize, SplitReason>::new();
    for (end, reason) in split_points.iter().copied() {
        split_by_end.insert(end, reason);
    }

    (0..micro_chunks.len() - 1)
        .map(|index| {
            let left = &micro_chunks[index];
            let right = &micro_chunks[index + 1];
            let split_reason = split_by_end.get(&index).copied();
            let (rule_decision, llm_decision, final_decision, confidence, reason_tag) =
                match split_reason {
                    Some(SplitReason::TerminalPunctuation) => (
                        BoundaryDecisionKind::HardSplit,
                        BoundaryDecisionKind::Unknown,
                        BoundaryDecisionKind::HardSplit,
                        1.0,
                        "terminal_punctuation",
                    ),
                    Some(SplitReason::VadGap) => (
                        BoundaryDecisionKind::HardSplit,
                        BoundaryDecisionKind::Unknown,
                        BoundaryDecisionKind::HardSplit,
                        1.0,
                        "vad_gap",
                    ),
                    Some(SplitReason::SubtitleLayout) => (
                        BoundaryDecisionKind::Split,
                        BoundaryDecisionKind::Unknown,
                        BoundaryDecisionKind::Split,
                        0.9,
                        "subtitle_layout",
                    ),
                    None => (
                        BoundaryDecisionKind::Merge,
                        BoundaryDecisionKind::Unknown,
                        BoundaryDecisionKind::Merge,
                        0.95,
                        "merge",
                    ),
                };
            BoundaryDecision {
                left_chunk_id: left.chunk_id,
                right_chunk_id: right.chunk_id,
                gap_ms: gap_ms(
                    (left.end_ms as f64) / 1000.0,
                    (right.start_ms as f64) / 1000.0,
                ),
                rule_decision,
                llm_decision,
                final_decision,
                confidence,
                reason_tag: reason_tag.to_string(),
            }
        })
        .collect()
}

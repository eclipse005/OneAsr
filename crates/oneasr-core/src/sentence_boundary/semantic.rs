use crate::sentence_boundary::WordTokenDto;
use crate::subtitle::text_rules::{ends_with_terminal_punctuation, strip_trailing_closers};

use super::boundary_rules::{
    is_ja_turn_start_after, is_japanese_spoken_end, is_opening_punctuation,
};
use super::profile::LanguageProfile;
use super::punkt_map::map_sentence_boundaries_to_word_indices;
use super::types::SplitReason;
use super::util::join_words;

pub(super) trait UnitText {
    fn unit(&self, i: usize) -> Option<&str>;

    fn unit_count(&self) -> usize;
}

impl UnitText for [WordTokenDto] {
    fn unit(&self, i: usize) -> Option<&str> {
        self.get(i).map(|w| w.word.as_str())
    }
    fn unit_count(&self) -> usize {
        self.len()
    }
}

impl UnitText for [&str] {
    fn unit(&self, i: usize) -> Option<&str> {
        self.get(i).copied()
    }
    fn unit_count(&self) -> usize {
        self.len()
    }
}

pub(super) fn build_split_points_from_hard_boundaries<U: UnitText + ?Sized>(
    units: &U,
    profile: &dyn LanguageProfile,
) -> Vec<(usize, SplitReason)> {
    if profile.uses_punkt_sentence_boundary() {
        build_split_points_with_punkt(units, profile)
    } else {
        build_split_points_with_rules(units, profile)
    }
}

fn build_split_points_with_punkt<U: UnitText + ?Sized>(
    units: &U,
    _profile: &dyn LanguageProfile,
) -> Vec<(usize, SplitReason)> {
    use punkt::params::Standard;
    use punkt::{SentenceTokenizer, TrainingData};
    use std::collections::HashSet;
    use std::sync::OnceLock;

    let n = units.unit_count();
    if n == 0 {
        return Vec::new();
    }

    let text = join_words((0..n).filter_map(|i| units.unit(i)));
    if text.trim().is_empty() {
        return Vec::new();
    }

    static DATA: OnceLock<TrainingData> = OnceLock::new();
    let data = DATA.get_or_init(TrainingData::english);

    let tokenizer = SentenceTokenizer::<Standard>::new(&text, data);
    let sentences: Vec<&str> = tokenizer.collect();

    let punkt_splits: HashSet<usize> =
        map_sentence_boundaries_to_word_indices(&text, &sentences, units)
            .into_iter()
            .collect();

    let mut out = Vec::new();
    for index in 0..n {
        if punkt_splits.contains(&index) {
            if is_single_letter_dotted(units.unit(index).unwrap_or_default()) {
                let continues = units.unit(index + 1).is_some_and(is_single_letter_dotted);
                if continues {
                    continue;
                }
            }

            if should_suppress_question_bang_split(units, index) {
                continue;
            }
            push_split_point(&mut out, index, SplitReason::TerminalPunctuation);
            continue;
        }

        if index == n - 1 {
            continue;
        }
        if is_terminal_end_rule_fallback(units.unit(index).unwrap_or_default()) {
            if is_single_letter_dotted(units.unit(index).unwrap_or_default()) {
                let continues = units.unit(index + 1).is_some_and(is_single_letter_dotted);
                if continues {
                    continue;
                }
            }
            if should_suppress_question_bang_split(units, index) {
                continue;
            }
            push_split_point(&mut out, index, SplitReason::TerminalPunctuation);
        }
    }
    out
}

pub(super) fn should_suppress_question_bang_split<U: UnitText + ?Sized>(
    units: &U,
    index: usize,
) -> bool {
    let Some(token) = units.unit(index) else {
        return false;
    };
    if !is_question_bang_terminal(token) {
        return false;
    }
    let Some(next) = next_content_word(units, index) else {
        return false;
    };
    !looks_like_english_sentence_start(next)
}

fn is_question_bang_terminal(token: &str) -> bool {
    matches!(
        strip_trailing_closers(token.trim()).chars().last(),
        Some('!' | '?' | '！' | '？' | '‼' | '⁇' | '⁈' | '⁉')
    )
}

fn is_closer_only_token(token: &str) -> bool {
    let trimmed = token.trim();
    !trimmed.is_empty() && strip_trailing_closers(trimmed).is_empty()
}

fn next_content_word<U: UnitText + ?Sized>(units: &U, index: usize) -> Option<&str> {
    ((index + 1)..units.unit_count())
        .find_map(|i| units.unit(i).filter(|token| !is_closer_only_token(token)))
}

fn looks_like_english_sentence_start(token: &str) -> bool {
    let trimmed = token.trim().trim_start_matches(|c: char| {
        is_opening_punctuation(c) || matches!(c, '"' | '\'' | '«' | '‹')
    });
    let alpha: Vec<char> = trimmed.chars().filter(|c| c.is_alphabetic()).collect();
    match alpha.first() {
        Some(c) => c.is_uppercase(),
        None => false,
    }
}

fn is_terminal_end_rule_fallback(token: &str) -> bool {
    let normalized = strip_trailing_closers(token.trim());
    if normalized.is_empty() || !ends_with_terminal_punctuation(normalized) {
        return false;
    }
    let lower = normalized.to_ascii_lowercase();

    if is_common_abbreviation(&lower) {
        return false;
    }

    if is_dotted_abbreviation(&lower) {
        return false;
    }
    true
}

const COMMON_ABBREVIATIONS: &[&str] = &[
    "mr.", "mrs.", "ms.", "dr.", "prof.", "rev.", "hon.", "sr.", "jr.", "st.", "mt.", "no.", "vs.",
    "etc.", "al.", "cf.", "fig.", "ed.", "vol.", "pp.", "dept.", "inc.", "ltd.", "co.", "corp.",
    "bros.", "llc.", "jan.", "feb.", "mar.", "apr.", "jun.", "jul.", "aug.", "sep.", "sept.",
    "oct.", "nov.", "dec.", "ave.", "blvd.", "rd.", "ln.", "ct.", "pl.", "pres.", "gov.", "sen.",
    "rep.", "capt.", "cmdr.", "col.", "gen.", "lt.", "maj.", "sgt.", "adm.", "univ.", "assn.",
    "assoc.", "esq.", "mx.", "fr.", "amb.",
];

fn is_common_abbreviation(lower: &str) -> bool {
    COMMON_ABBREVIATIONS.contains(&lower)
}

fn is_dotted_abbreviation(lower: &str) -> bool {
    let s = lower.trim_end_matches('.').trim();
    if s.is_empty() {
        return false;
    }
    let parts: Vec<&str> = s.split('.').collect();
    if parts.len() < 2 {
        return false;
    }
    parts
        .iter()
        .all(|p| !p.is_empty() && p.len() <= 3 && p.chars().all(|c| c.is_ascii_alphabetic()))
}

fn build_split_points_with_rules<U: UnitText + ?Sized>(
    units: &U,
    profile: &dyn LanguageProfile,
) -> Vec<(usize, SplitReason)> {
    let mut out = Vec::<(usize, SplitReason)>::new();
    let abbrs = profile.abbreviations();
    for index in 0..units.unit_count() {
        let here = units.unit(index).unwrap_or_default();
        let punct_end = is_terminal_end(here, abbrs);
        let spoken_end = units.unit(index + 1).is_some_and(|next| {
            let next2 = units.unit(index + 2).unwrap_or_default();
            let prev = if index == 0 {
                ""
            } else {
                units.unit(index - 1).unwrap_or_default()
            };
            is_japanese_spoken_end(prev, here, next, next2)
        });

        let turn_before = units.unit(index + 1).is_some_and(|next| {
            let next2 = units.unit(index + 2).unwrap_or_default();
            is_ja_turn_start_after(here, next, next2)
        });
        if !punct_end && !spoken_end && !turn_before {
            continue;
        }

        if punct_end && is_single_letter_dotted(here) {
            let continues = units.unit(index + 1).is_some_and(is_single_letter_dotted);
            if continues {
                continue;
            }
        }
        push_split_point(&mut out, index, SplitReason::TerminalPunctuation);
    }
    out
}

fn is_terminal_end(token: &str, abbrs: &[&str]) -> bool {
    let normalized = strip_trailing_closers(token.trim());
    if normalized.is_empty() || !ends_with_terminal_punctuation(normalized) {
        return false;
    }
    let lower = normalized.to_ascii_lowercase();
    !abbrs.contains(&lower.as_str())
}

fn is_single_letter_dotted(token: &str) -> bool {
    let chars: Vec<char> = strip_trailing_closers(token.trim()).chars().collect();
    chars.len() == 2 && chars[0].is_ascii_alphabetic() && chars[1] == '.'
}

#[cfg(test)]
pub(super) fn build_deterministic_split_points(
    words: &[WordTokenDto],
) -> Vec<(usize, SplitReason)> {
    use super::profile::profile_for_lang;
    let units: Vec<&str> = words.iter().map(|w| w.word.as_str()).collect();
    build_split_points_from_hard_boundaries(&units[..], &*profile_for_lang("en"))
}

fn push_split_point(
    split_points: &mut Vec<(usize, SplitReason)>,
    index: usize,
    reason: SplitReason,
) {
    if split_points.last().map(|(end, _)| *end) == Some(index) {
        return;
    }
    split_points.push((index, reason));
}

pub(super) fn split_points_to_spans(
    word_total: usize,
    split_points: &[(usize, SplitReason)],
) -> Vec<(usize, usize)> {
    if word_total == 0 {
        return Vec::new();
    }

    let mut out = Vec::<(usize, usize)>::new();
    let mut cursor = 0usize;
    for (end, _) in split_points.iter().copied() {
        if end < cursor || end + 1 >= word_total {
            continue;
        }
        out.push((cursor, end));
        cursor = end + 1;
    }
    out.push((cursor, word_total - 1));
    out
}

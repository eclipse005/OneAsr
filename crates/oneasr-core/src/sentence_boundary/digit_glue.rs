use super::WordTokenDto;
use crate::subtitle::text_rules::{ends_with_terminal_punctuation, strip_trailing_closers};

/// 跨 token 拆散数字拼接允许的最大间隔（毫秒，含边界）。
const DIGIT_GLUE_MAX_GAP_MS: i64 = 80;

pub(super) fn glue_asr_split_digits(words: Vec<WordTokenDto>) -> Vec<WordTokenDto> {
    if words.is_empty() {
        return words;
    }
    let words: Vec<WordTokenDto> = words
        .into_iter()
        .map(|mut word| {
            word.word = glue_internal_digit_spaces(&word.word);
            word
        })
        .collect();

    let mut out = Vec::with_capacity(words.len());
    let mut i = 0usize;
    while i < words.len() {
        if i + 1 < words.len()
            && trailing_singleton_digit(&words[i].word)
            && leading_singleton_digit(&words[i + 1].word)
            && can_glue_pair(&words[i], &words[i + 1])
        {
            let start = i;
            i += 1;
            while i < words.len()
                && leading_singleton_digit(&words[i].word)
                && can_glue_pair(&words[i - 1], &words[i])
            {
                let ends_number = !trailing_singleton_digit(&words[i].word);
                i += 1;
                if ends_number {
                    break;
                }
            }
            out.push(merge_run(&words[start..i]));
            continue;
        }
        out.push(words[i].clone());
        i += 1;
    }
    out
}

fn can_glue_pair(left: &WordTokenDto, right: &WordTokenDto) -> bool {
    if ends_with_glue_blocking_punct(&left.word) {
        return false;
    }
    if !left.end.is_finite() || !right.start.is_finite() {
        return false;
    }
    let gap_sec = right.start - left.end;
    if !gap_sec.is_finite() {
        return false;
    }
    let gap_ms = (gap_sec * 1000.0).round();
    gap_ms <= DIGIT_GLUE_MAX_GAP_MS as f64
}

fn ends_with_glue_blocking_punct(token: &str) -> bool {
    let normalized = strip_trailing_closers(token.trim());
    if normalized.is_empty() {
        return false;
    }
    ends_with_terminal_punctuation(normalized)
        || matches!(
            normalized.chars().last(),
            Some('、' | ',' | ';' | '；' | ':' | '：')
        )
}

fn has_internal_decimal(token: &str) -> bool {
    let chars: Vec<char> = token.chars().collect();
    chars.windows(3).any(|w| {
        is_decimal_digit(w[0]) && matches!(w[1], '.' | ',' | '。') && is_decimal_digit(w[2])
    })
}

fn trailing_singleton_digit(token: &str) -> bool {
    if has_internal_decimal(token) {
        return false;
    }
    let trimmed = token.trim();
    if trimmed.ends_with('.') || trimmed.ends_with(',') {
        return false;
    }
    digit_run_len(trimmed.chars().rev()) == 1
}

fn leading_singleton_digit(token: &str) -> bool {
    if has_internal_decimal(token) {
        return false;
    }
    let trimmed = token.trim();
    if trimmed.starts_with('.') || trimmed.starts_with(',') {
        return false;
    }
    digit_run_len(trimmed.chars()) == 1
}

fn digit_run_len(chars: impl Iterator<Item = char>) -> usize {
    chars.take_while(|ch| is_decimal_digit(*ch)).count()
}

fn merge_run(words: &[WordTokenDto]) -> WordTokenDto {
    let mut text = String::new();
    for word in words {
        text.push_str(&word.word);
    }
    WordTokenDto {
        start: words[0].start,
        end: words[words.len() - 1].end,
        word: glue_internal_digit_spaces(&text),
    }
}

fn glue_internal_digit_spaces(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0usize;
    while i < chars.len() {
        if is_decimal_digit(chars[i]) {
            let prev_digit = out.chars().last().is_some_and(is_decimal_digit);
            out.push(chars[i]);
            i += 1;
            if prev_digit {
                continue;
            }
            loop {
                let mut j = i;
                while j < chars.len() && chars[j].is_whitespace() {
                    j += 1;
                }
                if j < chars.len() && is_decimal_digit(chars[j]) {
                    let isolated = j + 1 >= chars.len() || !is_decimal_digit(chars[j + 1]);
                    if isolated && j > i {
                        out.push(chars[j]);
                        i = j + 1;
                        continue;
                    }
                }
                break;
            }
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn is_decimal_digit(ch: char) -> bool {
    ch.is_ascii_digit() || ('０'..='９').contains(&ch)
}

pub(super) fn unglue_fused_ja_copula(words: Vec<WordTokenDto>) -> Vec<WordTokenDto> {
    const COPULA: &[&str] = &["ました", "でした", "ません", "です", "ます"];
    const REST: &[&str] = &[
        "まず",
        "まずは",
        "はい",
        "じゃあ",
        "だから",
        "でも",
        "それから",
        "そして",
    ];
    let mut out = Vec::with_capacity(words.len());
    for word in words {
        let text = word.word.as_str();
        let split = COPULA.iter().find_map(|cop| {
            let idx = text.rfind(cop)?;
            let rest = &text[idx + cop.len()..];
            if rest.is_empty() {
                return None;
            }
            if REST.iter().any(|r| rest == *r || rest.starts_with(r)) {
                Some((text[..idx + cop.len()].to_string(), rest.to_string()))
            } else {
                None
            }
        });
        let Some((left, rest)) = split else {
            out.push(word);
            continue;
        };
        let left_chars = left.chars().count() as f64;
        let total = left_chars + rest.chars().count() as f64;
        let span = (word.end - word.start).max(0.0);
        let mid = if total <= 0.0 {
            word.start
        } else {
            word.start + span * (left_chars / total)
        };
        out.push(WordTokenDto {
            start: word.start,
            end: mid,
            word: left,
        });
        out.push(WordTokenDto {
            start: mid,
            end: word.end,
            word: rest,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(word: &str) -> WordTokenDto {
        WordTokenDto {
            start: 0.0,
            end: 0.1,
            word: word.to_string(),
        }
    }

    fn glued(words: &[&str]) -> Vec<String> {
        glue_asr_split_digits(words.iter().map(|s| w(s)).collect())
            .into_iter()
            .map(|x| x.word)
            .collect()
    }

    #[test]
    fn unglues_masu_mazu_fusion() {
        let out = unglue_fused_ja_copula(vec![
            w("お願いし"),
            WordTokenDto {
                start: 0.0,
                end: 1.0,
                word: "ますまず".into(),
            },
        ]);
        let texts: Vec<&str> = out.iter().map(|w| w.word.as_str()).collect();
        assert_eq!(texts, ["お願いし", "ます", "まず"]);
        let out = unglue_fused_ja_copula(vec![w("ございますはい")]);
        assert_eq!(
            out.iter().map(|w| w.word.as_str()).collect::<Vec<_>>(),
            ["ございます", "はい"]
        );
    }

    #[test]
    fn glues_single_digit_plus_counter() {
        assert_eq!(
            glued(&["自称", "1", "4歳", "です"]),
            ["自称", "14歳", "です"]
        );
    }

    #[test]
    fn glues_four_split_digits_into_one_number() {
        assert_eq!(glued(&["1", "5", "0", "0人"]), ["1500人"]);
    }

    #[test]
    fn glues_internal_spaces_in_one_token() {
        assert_eq!(glued(&["1 4歳"]), ["14歳"]);
        assert_eq!(glued(&["1 5 0 0人"]), ["1500人"]);
    }

    #[test]
    fn glues_date_split_across_tokens() {
        assert_eq!(glued(&["8月2", "9日"]), ["8月29日"]);
    }

    #[test]
    fn leaves_decimals_and_thousands_alone() {
        assert_eq!(glued(&["1.", "4"]), ["1.", "4"]);
        assert_eq!(glued(&["1,", "000"]), ["1,", "000"]);
        assert_eq!(glued(&["12", "3"]), ["12", "3"]);
        assert_eq!(glued(&["5.1", "0"]), ["5.1", "0"]);
    }

    #[test]
    fn glues_digit_with_trailing_sentence_punct() {
        assert_eq!(glued(&["1", "9。"]), ["19。"]);
        assert_eq!(glued(&["1", "5."]), ["15."]);
    }

    #[test]
    fn leaves_non_digit_neighbors_alone() {
        assert_eq!(
            glued(&["episode", "1", "season"]),
            ["episode", "1", "season"]
        );
    }

    fn t(start: f64, end: f64, word: &str) -> WordTokenDto {
        WordTokenDto {
            start,
            end,
            word: word.to_string(),
        }
    }

    #[test]
    fn glues_fullwidth_digits() {
        assert_eq!(glued(&["１", "４歳"]), ["１４歳"]);
    }

    #[test]
    fn glue_respects_80ms_gap_boundary_and_untimed() {
        // 80ms（含）允许拼接，81ms / 200ms / 非有限时间禁止拼接。
        let ok = glue_asr_split_digits(vec![t(0.0, 0.2, "1"), t(0.28, 0.5, "9。")]);
        assert_eq!(
            ok.iter().map(|w| w.word.as_str()).collect::<Vec<_>>(),
            ["19。"]
        );
        for (gap, label) in [(0.081, "81ms"), (0.200, "200ms")] {
            let out = glue_asr_split_digits(vec![t(0.0, 0.2, "1"), t(0.2 + gap, 0.5 + gap, "9。")]);
            assert_eq!(
                out.iter().map(|w| w.word.as_str()).collect::<Vec<_>>(),
                ["1", "9。"],
                "{label} must not glue"
            );
        }
        let untimed = glue_asr_split_digits(vec![
            WordTokenDto::untimed("1"),
            WordTokenDto::untimed("4歳"),
        ]);
        assert_eq!(
            untimed.iter().map(|w| w.word.as_str()).collect::<Vec<_>>(),
            ["1", "4歳"]
        );
    }

    #[test]
    fn glue_blocks_terminal_and_enumeration_punct_and_keeps_internal_gap() {
        // 左侧终止标点与顿号禁止跨边界拼接。
        for left in ["1。", "1！", "1？", "1!", "1?", "1、"] {
            let out = glue_asr_split_digits(vec![t(0.0, 0.2, left), t(0.22, 0.4, "2")]);
            assert_eq!(
                out.iter().map(|w| w.word.as_str()).collect::<Vec<_>>(),
                [left, "2"],
                "must not glue across {left}"
            );
        }
        // 间隔 20 / 900 / 20 ms：分别拼成 ["15", "00人"] 且保留 900 ms 间隙。
        let split = glue_asr_split_digits(vec![
            t(0.0, 0.1, "1"),
            t(0.12, 0.22, "5"),
            t(1.12, 1.22, "0"),
            t(1.24, 1.34, "0人"),
        ]);
        assert_eq!(
            split.iter().map(|w| w.word.as_str()).collect::<Vec<_>>(),
            ["15", "00人"]
        );
        let gap_ms = ((split[1].start - split[0].end) * 1000.0).round() as i64;
        assert_eq!(gap_ms, 900);
    }
}

use crate::subtitle::segmenter::WordToken;

use super::WordTokenDto;

pub(super) fn gap_ms(left_end_sec: f64, right_start_sec: f64) -> u64 {
    let gap = right_start_sec - left_end_sec;
    if !gap.is_finite() || gap <= 0.0 {
        return 0;
    }
    (gap * 1000.0).round() as u64
}

pub(super) fn seconds_to_ms(seconds: f64) -> u64 {
    if !seconds.is_finite() || seconds <= 0.0 {
        return 0;
    }
    (seconds * 1000.0).round() as u64
}

pub(super) fn to_core_words(words: Vec<WordTokenDto>) -> Vec<WordToken> {
    words
        .into_iter()
        .map(|word| WordToken {
            start: word.start,
            end: word.end,
            word: word.word,
        })
        .collect()
}

pub(super) fn from_core_words(words: Vec<WordToken>) -> Vec<WordTokenDto> {
    words
        .into_iter()
        .map(|word| WordTokenDto {
            start: word.start,
            end: word.end,
            word: word.word,
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SpacingPiece {
    pub space_before: bool,
    pub text: String,
}

pub(crate) fn spacing_pieces<'a>(parts: impl Iterator<Item = &'a str>) -> Vec<SpacingPiece> {
    let mut out: Vec<SpacingPiece> = Vec::new();
    let mut prev_has_spacing_word = false;
    let mut prev_allows_space_after = false;

    for raw in parts {
        let token = raw.trim();
        if token.is_empty() {
            continue;
        }
        let next_has_spacing_word = token_has_spacing_word(token);

        let opens_with_tight_mark = matches!(
            token.chars().next(),
            Some(',' | '.' | '!' | '?' | ':' | ';')
        );
        out.push(SpacingPiece {
            space_before: !out.is_empty()
                && next_has_spacing_word
                && (prev_has_spacing_word || prev_allows_space_after)
                && !opens_with_tight_mark,

            text: tighten_marks(token),
        });
        prev_has_spacing_word = next_has_spacing_word;
        prev_allows_space_after = token_allows_space_after(token);
    }

    out
}

fn tighten_marks(token: &str) -> String {
    if !token.contains(' ') {
        return token.to_owned();
    }
    token
        .replace(" ,", ",")
        .replace(" .", ".")
        .replace(" !", "!")
        .replace(" ?", "?")
        .replace(" :", ":")
        .replace(" ;", ";")
}

/// 返回非空 trim 后 token 的 `(紧缩后字符数, has_spacing_word, allows_space_after, opens_with_tight_mark)`，
/// 供 `subtitle_layout` 的 O(1) 前缀和复用，与 `spacing_pieces` 语义严格一致。
pub(crate) fn tightened_char_metrics(raw: &str) -> Option<(usize, bool, bool, bool)> {
    let token = raw.trim();
    if token.is_empty() {
        return None;
    }
    let char_len = if token.contains(' ') {
        tighten_marks(token).chars().count()
    } else {
        token.chars().count()
    };
    let opens_with_tight_mark = matches!(
        token.chars().next(),
        Some(',' | '.' | '!' | '?' | ':' | ';')
    );
    Some((
        char_len,
        token_has_spacing_word(token),
        token_allows_space_after(token),
        opens_with_tight_mark,
    ))
}

pub(crate) fn join_words<'a>(parts: impl Iterator<Item = &'a str>) -> String {
    let mut out = String::new();
    for piece in spacing_pieces(parts) {
        if piece.space_before {
            out.push(' ');
        }
        out.push_str(&piece.text);
    }
    out
}

fn token_allows_space_after(token: &str) -> bool {
    token
        .chars()
        .last()
        .map(|ch| {
            matches!(
                ch,
                ',' | ';' | ':' | '?' | '!' | '.' | '，' | '；' | '：' | '？' | '！' | '。'
            )
        })
        .unwrap_or(false)
}

fn token_has_spacing_word(token: &str) -> bool {
    token
        .chars()
        .any(|ch| ch.is_alphanumeric() && !is_no_space_script(ch))
}

pub(crate) fn is_no_space_script(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3040..=0x30FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xF900..=0xFAFF
            | 0xFF66..=0xFF9D
            | 0x20000..=0x2FA1F
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn join(parts: &[&str]) -> String {
        join_words(parts.iter().copied())
    }

    #[test]
    fn latin_uses_spaces() {
        assert_eq!(join(&["Hello", "world"]), "Hello world");
    }

    #[test]
    fn cyrillic_uses_spaces() {
        assert_eq!(join(&["Привет", "мир"]), "Привет мир");
        assert_eq!(join(&["Привет,", "мир!"]), "Привет, мир!");
    }

    #[test]
    fn accented_latin_words_use_spaces() {
        assert_eq!(join(&["il", "va", "à", "Paris"]), "il va à Paris");
        assert_eq!(join(&["lui", "è", "andato"]), "lui è andato");
        assert_eq!(join(&["été", "là"]), "été là");
    }

    #[test]
    fn cjk_has_no_spaces() {
        assert_eq!(join(&["你好", "世界"]), "你好世界");
        assert_eq!(join(&["こんにちは", "世界"]), "こんにちは世界");
        assert_eq!(join(&["カタカナ", "テスト"]), "カタカナテスト");
    }

    #[test]
    fn korean_uses_spaces() {
        assert_eq!(join(&["안녕", "하세요"]), "안녕 하세요");
    }

    #[test]
    fn punctuation_glues_to_previous_word() {
        assert_eq!(join(&["Hello", ",", "world", "!"]), "Hello, world!");
        assert_eq!(join(&["你好", "，", "世界", "。"]), "你好，世界。");
    }

    #[test]
    fn join_words_still_says_what_it_said_before_the_pieces_refactor() {
        for parts in [
            &["Hello", "world"][..],
            &["你好", "世界"][..],
            &["Hello", ",", "world", "!"][..],
            &["你好", "，", "世界", "。"][..],
            &["原版", "Whisper", "，", "剪映"][..],
            &["AI", "语音识别", "工具"][..],
            &["N", "四六", "Whisper", "和", "Cap", "V"][..],
            &["안녕", "하세요"][..],
            &["Hello", "N", ".", "world"][..],
            &["il", "va", "à", "Paris"][..],
        ] {
            assert_eq!(join(parts), joiner_before_the_refactor(parts), "{parts:?}");
        }
    }

    #[test]
    fn join_words_agrees_with_the_old_joiner_over_every_short_combination() {
        const ALPHABET: &[&str] = &[
            "a", "N", ".", ",", "!", "?", ":", ";", "，", "。", "你", "好", " ", "il", "à", ".5",
            "N .",
        ];
        for a in ALPHABET {
            assert_eq!(join(&[a]), joiner_before_the_refactor(&[a]), "{a:?}");
            for b in ALPHABET {
                assert_eq!(
                    join(&[a, b]),
                    joiner_before_the_refactor(&[a, b]),
                    "{a:?} {b:?}"
                );
                for c in ALPHABET {
                    assert_eq!(
                        join(&[a, b, c]),
                        joiner_before_the_refactor(&[a, b, c]),
                        "{a:?} {b:?} {c:?}"
                    );
                }
            }
        }
    }

    fn joiner_before_the_refactor(parts: &[&str]) -> String {
        let mut out = String::new();
        let mut prev_has_spacing_word = false;
        let mut prev_allows_space_after = false;
        for raw in parts {
            let token = raw.trim();
            if token.is_empty() {
                continue;
            }
            let next = token_has_spacing_word(token);
            if !out.is_empty() && next && (prev_has_spacing_word || prev_allows_space_after) {
                out.push(' ');
            }
            out.push_str(token);
            prev_has_spacing_word = next;
            prev_allows_space_after = token_allows_space_after(token);
        }
        out.replace(" ,", ",")
            .replace(" .", ".")
            .replace(" !", "!")
            .replace(" ?", "?")
            .replace(" :", ":")
            .replace(" ;", ";")
    }
}

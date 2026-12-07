use super::segmenter::WordToken;

pub fn beautify_words_for_subtitle(words: Vec<WordToken>) -> Vec<WordToken> {
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tok(text: &str, start: f64, end: f64) -> WordToken {
        WordToken {
            start,
            end,
            word: text.to_string(),
        }
    }

    #[test]
    fn long_pause_does_not_fabricate_punctuation_or_casing() {
        let words = vec![
            tok("it", 0.0, 0.2),
            tok("was", 0.2, 0.4),
            tok("a", 0.4, 0.5),
            tok("mistake", 0.5, 0.9),
            tok("and", 3.9, 4.1),
            tok("then", 4.1, 4.3),
            tok("we", 4.3, 4.5),
            tok("left", 4.5, 4.8),
        ];
        let before: Vec<String> = words.iter().map(|w| w.word.clone()).collect();

        let out = beautify_words_for_subtitle(words);

        let after: Vec<String> = out.iter().map(|w| w.word.clone()).collect();
        assert_eq!(after, before, "beautify must not change ASR text");
        assert!(
            !after.iter().any(|w| w.ends_with('.')),
            "no invented period"
        );
    }

    #[test]
    fn long_pause_does_not_fabricate_a_cjk_period() {
        let words = vec![
            tok("それ", 0.0, 0.4),
            tok("は", 0.4, 0.6),
            tok("とても", 0.6, 1.0),
            tok("大変", 1.0, 1.4),
            tok("だった", 4.4, 4.9),
        ];
        let out = beautify_words_for_subtitle(words);
        let texts: Vec<&str> = out.iter().map(|w| w.word.as_str()).collect();
        assert_eq!(texts, ["それ", "は", "とても", "大変", "だった"]);
    }

    #[test]
    fn timestamps_are_untouched() {
        let words = vec![
            tok("one", 0.0, 0.3),
            tok("two", 0.3, 0.6),
            tok("three", 0.6, 0.9),
            tok("four", 0.9, 1.2),
            tok("five", 5.2, 5.5),
        ];
        let out = beautify_words_for_subtitle(words.clone());
        for (a, b) in words.iter().zip(out.iter()) {
            assert_eq!(a.start, b.start);
            assert_eq!(a.end, b.end);
        }
    }
}

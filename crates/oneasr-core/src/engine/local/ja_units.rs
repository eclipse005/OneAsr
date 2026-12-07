use qwen3_aligner_wgpu::split_words;
use qwen3_aligner_wgpu::words::is_kept_char;

use crate::engine::AlignedToken;

pub(super) fn apply(language: &str, text: &str, units: Vec<AlignedToken>) -> Vec<AlignedToken> {
    if crate::lang::to_lang_key(language) != "ja" {
        return units;
    }
    group_japanese(text, &units).unwrap_or(units)
}

fn group_japanese(text: &str, units: &[AlignedToken]) -> Option<Vec<AlignedToken>> {
    if units.is_empty() {
        return None;
    }

    let words = split_words(text, Some("ja")).ok()?;
    group_with_words(&words, units)
}

fn group_with_words(words: &[String], units: &[AlignedToken]) -> Option<Vec<AlignedToken>> {
    if words.is_empty() {
        return None;
    }

    let chars: Vec<(char, usize)> = units
        .iter()
        .enumerate()
        .flat_map(|(i, u)| u.text.chars().map(move |c| (c, i)))
        .collect();
    let mut cursor = 0usize;
    let mut spans: Vec<(usize, usize)> = Vec::with_capacity(words.len());
    for w in words {
        let mut first: Option<usize> = None;
        let mut last = 0usize;
        for wc in w.chars() {
            while cursor < chars.len() && !is_kept_char(chars[cursor].0) {
                cursor += 1;
            }
            let (c, unit) = *chars.get(cursor)?;
            if c != wc {
                return None;
            }
            first.get_or_insert(unit);
            last = unit;
            cursor += 1;
        }
        spans.push((first?, last));
    }

    if chars[cursor..].iter().any(|(c, _)| is_kept_char(*c)) {
        return None;
    }

    if spans.windows(2).any(|w| w[1].0 <= w[0].1) {
        return None;
    }
    Some(assemble(units, &spans))
}

fn assemble(units: &[AlignedToken], spans: &[(usize, usize)]) -> Vec<AlignedToken> {
    let mut out: Vec<AlignedToken> = Vec::with_capacity(spans.len());
    for (idx, _) in spans.iter().enumerate() {
        let start = if idx == 0 { 0 } else { spans[idx - 1].1 + 1 };
        let end = if idx + 1 < spans.len() {
            spans[idx + 1].0 - 1
        } else {
            units.len() - 1
        };
        let text: String = units[start..=end].iter().map(|u| u.text.as_str()).collect();
        out.push(AlignedToken {
            text,
            start_sec: units[start].start_sec,
            end_sec: units[end].end_sec,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(text: &str, start: f64, end: f64) -> AlignedToken {
        AlignedToken {
            text: text.to_string(),
            start_sec: start,
            end_sec: end,
        }
    }

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn groups_character_units_into_qwen_words() {
        let units = vec![
            unit("私", 0.0, 0.4),
            unit("は", 0.4, 0.6),
            unit("学", 0.6, 0.9),
            unit("校", 0.9, 1.3),
            unit("に", 1.3, 1.5),
            unit("行", 1.5, 1.7),
            unit("き", 1.7, 1.9),
            unit("ま", 1.9, 2.1),
            unit("す。", 2.1, 2.3),
        ];
        let out = group_with_words(&words(&["私", "は", "学校", "に", "行き", "ます"]), &units)
            .expect("must group");
        let texts: Vec<&str> = out.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(texts, ["私", "は", "学校", "に", "行き", "ます。"]);
        assert_eq!((out[0].start_sec, out[0].end_sec), (0.0, 0.4));
        assert_eq!((out[2].start_sec, out[2].end_sec), (0.6, 1.3));
        assert_eq!((out[5].start_sec, out[5].end_sec), (1.9, 2.3));
        assert_eq!(
            out.iter().map(|t| t.text.as_str()).collect::<String>(),
            "私は学校に行きます。"
        );
    }

    #[test]
    fn orphan_punctuation_attaches_and_keeps_full_coverage() {
        let units = vec![
            unit("「", 0.0, 0.1),
            unit("は", 0.1, 0.3),
            unit("い", 0.3, 0.5),
            unit("」", 0.5, 0.6),
        ];
        let out = group_with_words(&words(&["はい"]), &units).expect("must group");
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].text, "「はい」");
        assert_eq!((out[0].start_sec, out[0].end_sec), (0.0, 0.6));
    }

    #[test]
    fn latin_run_stays_one_unit_and_text_is_lossless() {
        let units = vec![
            unit("こ", 0.0, 0.2),
            unit("れ", 0.2, 0.4),
            unit("は", 0.4, 0.6),
            unit("OK", 0.6, 1.0),
            unit("で", 1.0, 1.2),
            unit("す", 1.2, 1.4),
        ];
        let out = group_with_words(&words(&["これ", "は", "OK", "です"]), &units).expect("group");
        let texts: Vec<&str> = out.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(texts, ["これ", "は", "OK", "です"]);
        assert_eq!(
            out.iter().map(|t| t.text.as_str()).collect::<String>(),
            "これはOKです"
        );
    }

    #[test]
    fn rejects_mismatched_words() {
        let units = vec![unit("私", 0.0, 0.4), unit("は", 0.4, 0.6)];

        assert!(group_with_words(&words(&["私", "は", "学校"]), &units).is_none());

        assert!(group_with_words(&words(&["私", "よ"]), &units).is_none());

        assert!(group_with_words(&words(&["私"]), &units).is_none());

        assert!(group_with_words(&[], &units).is_none());
    }

    #[test]
    fn apply_is_passthrough_for_other_languages() {
        let units = vec![unit("你", 0.0, 0.5), unit("好", 0.5, 1.0)];
        let out = apply("zh", "你好", units.clone());
        assert_eq!(out, units);
        let out = apply("English", "hello world", vec![unit("hello", 0.0, 1.0)]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].text, "hello");
    }

    #[test]
    fn apply_groups_japanese_with_qwen_word_list() {
        let source = "私は学校に行きます。";
        let mut units: Vec<AlignedToken> = Vec::new();
        let mut t = 0.0;
        for c in source.chars() {
            if c == '。' {
                units
                    .last_mut()
                    .expect("transcript starts with a letter")
                    .text
                    .push(c);
            } else {
                units.push(unit(&c.to_string(), t, t + 0.2));
                t += 0.2;
            }
        }
        let out = apply("ja", source, units.clone());

        assert!(out.len() < units.len());

        assert_eq!(
            out.iter().map(|t| t.text.as_str()).collect::<String>(),
            source
        );

        let expected = split_words(source, Some("ja")).expect("embedded ja model");
        let cleaned: Vec<String> = out
            .iter()
            .map(|t| t.text.chars().filter(|c| is_kept_char(*c)).collect())
            .collect();
        assert_eq!(cleaned, expected);
    }

    #[test]
    fn apply_falls_back_to_units_when_mapping_fails() {
        let units = vec![unit("私", 0.0, 0.4), unit("は", 0.4, 0.6)];
        let out = apply("ja", "東京", units.clone());
        assert_eq!(out, units);
    }
}

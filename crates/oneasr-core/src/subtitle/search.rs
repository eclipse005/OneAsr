//! 成品字幕的查找 / 替换纯函数：按条目正文匹配，返回字节区间与替换编辑。
//! 不读全局状态、不碰 IO，GUI 与测试共用同一套口径。

use crate::timeline::Cue;
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FindOptions {
    pub case_sensitive: bool,
    pub selection_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FindMatch {
    pub cue_ix: usize,
    pub start: usize,
    pub end: usize,
}

/// 在当前条目表里找全部不重叠匹配；`selection_only` 时只查 `selected` 内的条目。
pub fn find_matches(
    cues: &[Cue],
    query: &str,
    options: FindOptions,
    selected: Option<&[usize]>,
) -> Vec<FindMatch> {
    if query.is_empty() {
        return Vec::new();
    }
    // 选区一次性建成集合，避免逐条对切片线性扫描导致 O(n²)。
    let selected_set: Option<HashSet<usize>> = if options.selection_only {
        selected.map(|set| set.iter().copied().collect())
    } else {
        None
    };
    let mut out = Vec::new();
    for (ix, cue) in cues.iter().enumerate() {
        if options.selection_only && !selected_set.as_ref().is_some_and(|set| set.contains(&ix)) {
            continue;
        }
        for (start, end) in find_in_text(&cue.text, query, options.case_sensitive) {
            out.push(FindMatch {
                cue_ix: ix,
                start,
                end,
            });
        }
    }
    out
}

/// 单段正文内查找：区分大小写直接匹配，不区分时用小写映射回原文字节区间。
pub fn find_in_text(haystack: &str, needle: &str, case_sensitive: bool) -> Vec<(usize, usize)> {
    if needle.is_empty() || haystack.is_empty() {
        return Vec::new();
    }
    if case_sensitive {
        return non_overlapping(haystack, needle);
    }
    let (lowered, map) = lowercase_with_map(haystack);
    let needle_lower: String = needle.chars().flat_map(char::to_lowercase).collect();
    non_overlapping(&lowered, &needle_lower)
        .into_iter()
        .filter_map(|(start, end)| {
            let orig_start = *map.get(start)?;
            let orig_end = *map.get(end).unwrap_or(&haystack.len());
            (orig_start < orig_end).then_some((orig_start, orig_end))
        })
        .collect()
}

fn non_overlapping(haystack: &str, needle: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut from = 0usize;
    while from <= haystack.len() {
        let Some(found) = haystack[from..].find(needle) else {
            break;
        };
        let start = from + found;
        let end = start + needle.len();
        out.push((start, end));
        from = end.max(start + 1);
    }
    out
}

/// 小写串与原文的字节映射：`map[i]` 是小写串第 i 字节对应的原文字节起点，
/// 末尾追加原文长度供匹配终点换算。
fn lowercase_with_map(text: &str) -> (String, Vec<usize>) {
    let mut lowered = String::with_capacity(text.len());
    let mut map = Vec::with_capacity(text.len() + 1);
    for (byte_ix, ch) in text.char_indices() {
        let before = lowered.len();
        lowered.extend(ch.to_lowercase());
        for _ in before..lowered.len() {
            map.push(byte_ix);
        }
    }
    map.push(text.len());
    (lowered, map)
}

/// 全部替换：返回需要写回的 `(条目下标, 新正文)` 与实际替换次数。
pub fn replace_all_text(
    cues: &[Cue],
    query: &str,
    replacement: &str,
    options: FindOptions,
    selected: Option<&[usize]>,
) -> (Vec<(usize, String)>, usize) {
    let matches = find_matches(cues, query, options, selected);
    if matches.is_empty() {
        return (Vec::new(), 0);
    }
    let mut edits: Vec<(usize, String)> = Vec::new();
    let mut count = 0usize;
    let mut by_cue: std::collections::BTreeMap<usize, Vec<(usize, usize)>> = Default::default();
    for m in matches {
        by_cue.entry(m.cue_ix).or_default().push((m.start, m.end));
    }
    for (ix, ranges) in by_cue {
        let Some(cue) = cues.get(ix) else {
            continue;
        };
        let mut text = cue.text.clone();
        for (start, end) in ranges.into_iter().rev() {
            if start <= end
                && end <= text.len()
                && text.is_char_boundary(start)
                && text.is_char_boundary(end)
            {
                text.replace_range(start..end, replacement);
                count += 1;
            }
        }
        if text != cue.text {
            edits.push((ix, text));
        }
    }
    (edits, count)
}

/// 单个匹配替换后的新正文。
pub fn replace_one(cue: &Cue, m: &FindMatch, replacement: &str) -> Option<String> {
    if m.cue_ix == usize::MAX
        || m.start > m.end
        || m.end > cue.text.len()
        || !cue.text.is_char_boundary(m.start)
        || !cue.text.is_char_boundary(m.end)
    {
        return None;
    }
    let mut text = cue.text.clone();
    text.replace_range(m.start..m.end, replacement);
    Some(text)
}

/// 匹配游标的下一处（首尾回绕）：无匹配返回 None。
pub fn step_match(current: Option<usize>, total: usize, forward: bool) -> Option<usize> {
    if total == 0 {
        return None;
    }
    Some(match (current, forward) {
        (None, true) | (Some(_), true) => match current {
            Some(ix) => (ix + 1) % total,
            None => 0,
        },
        (None, false) => total - 1,
        (Some(ix), false) => (ix + total - 1) % total,
    })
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

    #[test]
    fn case_insensitive_matches_keep_original_byte_ranges() {
        let cues = vec![
            cue(0, 1000, "Hello hello HELLO"),
            cue(1000, 2000, "你好世界你好"),
        ];
        let ms = find_matches(&cues, "hello", FindOptions::default(), None);
        assert_eq!(ms.len(), 3);
        assert_eq!(&cues[0].text[ms[0].start..ms[0].end], "Hello");
        assert_eq!(&cues[0].text[ms[2].start..ms[2].end], "HELLO");
        let zh = find_matches(&cues, "你好", FindOptions::default(), None);
        assert_eq!(zh.len(), 2);
        assert!(zh.iter().all(|m| m.cue_ix == 1));
        assert_eq!(&cues[1].text[zh[1].start..zh[1].end], "你好");
    }

    #[test]
    fn selection_only_handles_unsorted_duplicate_and_out_of_range_indices() {
        let cues = vec![
            cue(0, 1000, "foo"),
            cue(1000, 2000, "foo"),
            cue(2000, 3000, "foo"),
        ];
        let options = FindOptions {
            case_sensitive: true,
            selection_only: true,
        };
        let selected = [2usize, 2, 99, 0];
        let ms = find_matches(&cues, "foo", options, Some(&selected));
        let indices: Vec<usize> = ms.iter().map(|m| m.cue_ix).collect();
        assert_eq!(
            indices,
            vec![0, 2],
            "只命中选区内有效条目，重复/越界下标不影响"
        );
    }

    #[test]
    fn selection_only_restricts_matches_and_replace_all_count() {
        let cues = vec![cue(0, 1000, "foo bar foo"), cue(1000, 2000, "foo baz")];
        let options = FindOptions {
            case_sensitive: true,
            selection_only: true,
        };
        let selected = [1usize];
        let ms = find_matches(&cues, "foo", options, Some(&selected));
        assert_eq!(ms.len(), 1);
        assert_eq!(ms[0].cue_ix, 1);
        let (edits, count) = replace_all_text(&cues, "foo", "qux", options, Some(&selected));
        assert_eq!(count, 1);
        assert_eq!(edits, vec![(1, "qux baz".to_string())]);
        // 不限制选区时两条都改，且一条只产出一个新正文。
        let (all, total) = replace_all_text(
            &cues,
            "foo",
            "x",
            FindOptions {
                case_sensitive: true,
                selection_only: false,
            },
            None,
        );
        assert_eq!(total, 3);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].1, "x bar x");
    }

    #[test]
    fn step_match_wraps_both_ways_and_handles_empty() {
        assert_eq!(step_match(None, 0, true), None);
        assert_eq!(step_match(None, 3, true), Some(0));
        assert_eq!(step_match(Some(2), 3, true), Some(0));
        assert_eq!(step_match(Some(0), 3, false), Some(2));
        assert_eq!(step_match(None, 3, false), Some(2));
    }

    #[test]
    fn replace_one_respects_utf8_boundaries() {
        let c = cue(0, 1000, "你好世界");
        let m = FindMatch {
            cue_ix: 0,
            start: 3,
            end: 6,
        };
        assert_eq!(replace_one(&c, &m, "X").as_deref(), Some("你X世界"));
        let bad = FindMatch {
            cue_ix: 0,
            start: 1,
            end: 2,
        };
        assert_eq!(replace_one(&c, &bad, "X"), None);
    }
}

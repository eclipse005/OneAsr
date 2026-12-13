use super::profile::{LanguageProfile, profile_for_lang};
use super::semantic::{build_split_points_from_hard_boundaries, split_points_to_spans};
use super::subtitle_layout::build_subtitle_layout_split_points_text_only_with_limit;
use super::util::{is_no_space_script, join_words};

const MAX_STABILIZE_PASSES: usize = 3;

pub fn break_long_lines(text: &str, lang: &str, preset_id: &str) -> String {
    break_long_lines_with_limit(
        text,
        lang,
        super::subtitle_line_budget(preset_id, lang).limit,
    )
}

pub fn break_long_lines_with_limit(text: &str, lang: &str, limit: u32) -> String {
    let limit = limit.max(1);
    let mut current = one_pass(text, lang, limit);
    for _ in 1..MAX_STABILIZE_PASSES {
        let next = one_pass(&current, lang, limit);
        if next == current {
            break;
        }
        current = next;
    }
    current
}

fn one_pass(text: &str, lang: &str, limit: u32) -> String {
    let profile = profile_for_lang(lang);

    let mut out: Vec<String> = Vec::new();
    for line in text.split('\n') {
        let units = layout_units(line);
        if units.is_empty() {
            out.push(String::new());
            continue;
        }
        out.extend(split_line(line, &units, limit, profile.as_ref()));
    }
    out.join("\n")
}

/// 一行的计量单位数，与智能断句 `split_line` 的预算计数完全同口径：
/// 先切 `layout_units`（空格分词、无空格脚本逐字），再逐个 `token_units` 相加。
/// 标点独立成段时计 0，`don't` 计 1；按字语言下空白不计、拉丁/数字串沿用
/// `count_char_units` 的字预算语义（一串 ASCII 计 1）。
pub fn count_line_units(line: &str, lang: &str) -> usize {
    let profile = profile_for_lang(lang);
    count_line_units_with(line, profile.as_ref())
}

/// 整份文本的计量单位总数（逐行之和），与 `count_line_units` 同口径。
pub fn count_text_units(text: &str, lang: &str) -> usize {
    let profile = profile_for_lang(lang);
    text.lines()
        .map(|l| count_line_units_with(l, profile.as_ref()))
        .sum()
}

fn count_line_units_with(line: &str, profile: &dyn LanguageProfile) -> usize {
    layout_units(line)
        .iter()
        .map(|u| profile.token_units(u) as usize)
        .sum()
}

fn layout_units(line: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut latin = String::new();
    for ch in line.chars() {
        if ch.is_whitespace() {
            push_word(&mut latin, &mut out);
        } else if is_no_space_script(ch) {
            push_word(&mut latin, &mut out);
            out.push(ch.to_string());
        } else {
            latin.push(ch);
        }
    }
    push_word(&mut latin, &mut out);
    out
}

fn push_word(word: &mut String, out: &mut Vec<String>) {
    if !word.is_empty() {
        out.push(std::mem::take(word));
    }
}

fn split_line(
    line: &str,
    units: &[String],
    limit: u32,
    profile: &dyn LanguageProfile,
) -> Vec<String> {
    let total: f64 = units.iter().map(|u| profile.token_units(u)).sum();
    if total <= f64::from(limit) {
        return vec![line.to_string()];
    }
    let views: Vec<&str> = units.iter().map(String::as_str).collect();

    let semantic = build_split_points_from_hard_boundaries(&views[..], profile);
    let semantic_spans = split_points_to_spans(units.len(), &semantic);
    let layout = build_subtitle_layout_split_points_text_only_with_limit(
        &views[..],
        &semantic_spans,
        profile,
        limit,
    );
    let cuts = super::merge_split_points(semantic, layout);

    let ranges = unit_ranges(line, units);
    let piece = |start: usize, end: usize| -> Option<String> {
        match (ranges.get(start), ranges.get(end - 1)) {
            (Some(first), Some(last)) => {
                let text = line[first.0..last.1].trim();
                (!text.is_empty()).then(|| text.to_string())
            }
            _ => {
                let text = join_words(units[start..end].iter().map(String::as_str));
                (!text.trim().is_empty()).then_some(text)
            }
        }
    };

    // 语义切点可能避开受保护的短语。对剩余超长片段按完整计量单元兜底。
    let mut out: Vec<String> = Vec::new();
    let mut emit = |mut start: usize, end: usize| {
        let mut used = 0.;
        for (i, unit) in units.iter().enumerate().take(end).skip(start) {
            let cost = profile.token_units(unit);
            if i > start && used + cost > f64::from(limit) {
                out.extend(piece(start, i));
                start = i;
                used = 0.;
            }
            used += cost;
        }
        out.extend(piece(start, end));
    };
    let mut start = 0usize;
    for (last_of_left, _) in cuts {
        let end = last_of_left + 1;
        if end > start && end <= units.len() {
            emit(start, end);
            start = end;
        }
    }
    if start < units.len() {
        emit(start, units.len());
    }

    out.retain(|piece| !piece.trim().is_empty());
    if out.is_empty() {
        vec![line.to_string()]
    } else {
        out
    }
}

fn unit_ranges(line: &str, units: &[String]) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::with_capacity(units.len());
    let mut cursor = 0usize;
    for unit in units {
        let Some(found) = line.get(cursor..).and_then(|rest| rest.find(unit.as_str())) else {
            return Vec::new();
        };
        let start = cursor + found;
        out.push((start, start + unit.len()));
        cursor = start + unit.len();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sentence_boundary::preset::SubtitleLengthPreset;
    use crate::sentence_boundary::profile::profile_for_lang;
    use crate::sentence_boundary::subtitle_layout::build_subtitle_layout_split_points_text_only;

    fn letters(s: &str) -> String {
        s.chars().filter(|c| !c.is_whitespace()).collect()
    }

    fn assert_only_newlines_changed(before: &str, after: &str) {
        assert_eq!(letters(before), letters(after), "一个字都不许变");
    }

    #[test]
    fn a_short_line_is_returned_untouched() {
        let line = "你  好";
        assert_eq!(break_long_lines(line, "zh", "standard"), line);
    }

    #[test]
    fn splitting_moves_line_breaks_and_nothing_else() {
        let zh = "最近看到一些关于人工智能与语音识别 的 负面评价尤其是应用最为广泛的原版Whisper。";
        let out = break_long_lines(zh, "zh", "standard");
        assert_only_newlines_changed(zh, &out);
        assert!(out.lines().count() > 1, "这么长的一行必须被切开：{out:?}");
        assert!(
            out.lines().any(|l| l.contains("与语音识别 的 负面")),
            "行内空格必须留在原处（切片而不是重拼）：{out:?}"
        );

        let en =
            "Hello  world. This  is a test of the emergency broadcast system that keeps going.";
        let out = break_long_lines(en, "en", "short");
        assert!(out.lines().count() > 1, "该切：{out:?}");
        assert_eq!(out.lines().next(), Some("Hello  world."), "{out:?}");
    }

    #[test]
    fn a_long_cjk_line_is_cut_at_the_budget() {
        let text =
            "最近看到一些关于人工智能与语音识别在时间轴准确性上的负面评价尤其是应用最为广泛的原版";
        let out = break_long_lines(text, "zh", "standard");
        assert_only_newlines_changed(text, &out);
        let lines: Vec<&str> = out.split('\n').collect();
        assert!(lines.len() > 1, "这么长的一行必须被切开");

        for l in &lines {
            assert!(l.chars().count() <= 22, "强制档不该留下超硬上限的行：{l:?}");
        }
    }

    #[test]
    fn a_long_cjk_line_prefers_sentence_boundaries_over_the_budget() {
        let text = "第一句话在这里说完了。第二句话也不长。第三句话同样不长但是凑够字数了。";
        let out = break_long_lines(text, "zh", "standard");
        assert_only_newlines_changed(text, &out);
        let lines: Vec<&str> = out.split('\n').collect();
        assert_eq!(lines.len(), 3, "一句一行，不该被预算劈开：{lines:?}");
        for l in &lines {
            assert!(l.trim_end().ends_with('。'), "断点必须落在句末标点：{l:?}");
        }
        assert_eq!(lines[0], "第一句话在这里说完了。");
        assert_eq!(lines[1], "第二句话也不长。");
    }

    #[test]
    fn a_far_overlong_run_with_no_boundary_still_gets_cut() {
        let text: String = "文".repeat(120);
        let out = break_long_lines(&text, "zh", "standard");
        assert_only_newlines_changed(&text, &out);
        for l in out.split('\n') {
            assert!(l.chars().count() <= 22, "无好切点时必须强制切：{l:?}");
        }
    }

    #[test]
    fn an_untimed_unit_is_never_treated_as_glued() {
        let text =
            "这是一段没有任何时间戳但是必须被切开的中文长句用来验证未计时单元不会被误判为粘连";
        let units = layout_units(text);
        let views: Vec<&str> = units.iter().map(String::as_str).collect();
        let profile = profile_for_lang("zh");
        let cuts = build_subtitle_layout_split_points_text_only(
            &views[..],
            &[(0, views.len() - 1)],
            profile.as_ref(),
            SubtitleLengthPreset::Standard,
        );
        assert!(
            !cuts.is_empty(),
            "未计时输入也必须能切：若全被判成粘连，这里会是空的"
        );
    }

    #[test]
    fn a_long_latin_line_is_cut_at_word_boundaries() {
        let text = "this is a fairly long english sentence that has to be split somewhere sensible for subtitles";
        let out = break_long_lines(text, "en", "standard");
        assert_only_newlines_changed(text, &out);
        for l in out.split('\n') {
            assert!(
                l.split_whitespace().count() <= 16,
                "英文按词切，每行不超过 16 词：{l:?}"
            );
            assert!(!l.starts_with(' '), "切口不能留下行首空格：{l:?}");
        }
    }

    #[test]
    fn running_it_twice_changes_nothing() {
        for (lang, text) in [
            (
                "zh",
                "最近看到一些关于人工智能与语音识别在时间轴准确性上的负面评价尤其是应用最为广泛的原版",
            ),
            (
                "en",
                "this is a fairly long english sentence that has to be split somewhere sensible",
            ),
            (
                "ja",
                "最近 Challenger 府的.Print  película について 語ります 日本語 テキスト 字幕 の 分割 について",
            ),
        ] {
            let once = break_long_lines(text, lang, "short");
            let twice = break_long_lines(&once, lang, "short");
            assert_eq!(once, twice, "{lang} 断行不幂等");
        }
    }

    #[test]
    fn paragraph_structure_survives() {
        let text = "第一段。\n\n第二段。";
        assert_eq!(break_long_lines(text, "zh", "short"), text);
    }

    #[test]
    fn breaking_with_the_measured_language_respects_the_word_budget() {
        use crate::sentence_boundary::measure_text;

        // 任务语言标的是中文、正文却是英文：断句必须用正文定出的英文计量（16 词上限）。
        let text = "this is a fairly long english sentence that has to be split somewhere sensible for subtitles today";
        let m = measure_text(text, "zh");
        assert_eq!(m.language, "en");
        let out = break_long_lines(text, &m.language, "standard");
        assert!(out.lines().count() > 1, "必须被切开：{out:?}");
        for l in out.lines() {
            assert!(
                super::count_line_units(l, &m.language) <= 16,
                "每行不超过 16 词（与预算/列头同口径）：{l:?}"
            );
        }
        assert_eq!(
            super::count_text_units(&out, &m.language),
            super::count_text_units(text, &m.language),
            "断句只挪换行，计量总数不变"
        );
    }

    #[test]
    fn an_unbreakable_run_is_left_whole() {
        let long_word = "a".repeat(40);
        let out = break_long_lines(&long_word, "en", "short");
        assert_eq!(out, long_word, "一个词不拆");
    }
}

#[cfg(test)]
mod custom_tests {
    use super::*;
    #[test]
    fn custom_limits_preserve_content() {
        for (lang, line, limits) in [
            ("zh", "春夏秋冬".repeat(8), &[10, 18, 30][..]),
            ("en", "one two three four ".repeat(5), &[8, 14][..]),
        ] {
            for &limit in limits {
                let result = break_long_lines_with_limit(&line, lang, limit);
                let compact = |s: &str| s.split_whitespace().collect::<String>();
                assert_eq!(compact(&line), compact(&result));
                assert!(result.lines().count() > 1);
                for part in result.lines() {
                    assert!(
                        count_line_units(part, lang) <= limit as usize,
                        "{limit}: {part}"
                    );
                    assert_eq!(break_long_lines_with_limit(part, lang, limit), part);
                }
                assert_eq!(break_long_lines_with_limit(&result, lang, limit), result);
            }
        }
    }
    #[test]
    fn custom_budget_axes() {
        for (lang, n, chars, display) in [
            ("zh", 0, true, 1.),
            ("ja", 18, true, 18.),
            ("en", 9, false, 49.5),
        ] {
            let b = crate::sentence_boundary::subtitle_line_budget_for_limit(n, lang);
            assert_eq!(
                (b.limit, b.char_based, b.display_chars),
                (n.max(1), chars, display)
            );
        }
    }
}

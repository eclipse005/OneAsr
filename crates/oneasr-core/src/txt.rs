use crate::sentence_boundary::join_words;
use crate::text_script::{TextScript, convert};

pub fn split_lines(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        i += 1;
        if c == '\n' || c == '\r' {
            push_line(&mut lines, &mut current);
            continue;
        }
        current.push(c);
        if is_terminator(c, &chars, i) {
            while i < chars.len()
                && !matches!(chars[i], '\n' | '\r')
                && (is_terminator_char(chars[i]) || is_trailing_mark(chars[i]))
            {
                current.push(chars[i]);
                i += 1;
            }
            push_line(&mut lines, &mut current);
        }
    }
    push_line(&mut lines, &mut current);
    lines
}

fn is_terminator_char(c: char) -> bool {
    matches!(c, '。' | '！' | '？' | '．' | '!' | '?')
}

fn is_terminator(c: char, chars: &[char], i: usize) -> bool {
    if is_terminator_char(c) {
        return true;
    }
    if c != '.' {
        return false;
    }
    let mut j = i;
    while j < chars.len() && is_trailing_mark(chars[j]) {
        j += 1;
    }
    chars.get(j).is_none_or(|next| next.is_whitespace())
}

fn is_trailing_mark(c: char) -> bool {
    matches!(
        c,
        '"' | '\''
            | '”'
            | '’'
            | '）'
            | ')'
            | '］'
            | ']'
            | '｝'
            | '}'
            | '》'
            | '〉'
            | '』'
            | '」'
            | '】'
            | '〕'
    )
}

fn push_line(lines: &mut Vec<String>, current: &mut String) {
    let line = current.trim();
    if !line.is_empty() {
        lines.push(line.to_string());
    }
    current.clear();
}

pub fn body(text: &str) -> String {
    let mut out = String::new();
    for line in split_lines(text) {
        out.push_str(&line);
        out.push('\n');
    }
    out
}

/// 原稿正文原样保留：只统一行尾并补结尾换行，不重排、不按句末标点重新切句。
/// 文稿匹配路径用它——那里我们只给文本加时间轴，不改文本。
pub fn verbatim(text: &str) -> String {
    let mut out = text.replace("\r\n", "\n").replace('\r', "\n");
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

pub fn body_from_parts<'a>(parts: impl Iterator<Item = &'a str>) -> String {
    body(&join_words(parts))
}

pub fn body_from_chunks<'a>(chunks: impl Iterator<Item = &'a str>, script: TextScript) -> String {
    let converted: Vec<String> = chunks.map(|chunk| convert(chunk, script)).collect();
    body_from_parts(converted.iter().map(String::as_str))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verbatim_keeps_the_authors_lines_and_never_resplits() {
        // 一行里有两句、带空行、CRLF：原稿怎么排就怎么写，只统一行尾并补结尾换行。
        let manuscript = "第一句。第二句。\r\n\r\n第三段没有结尾标点";
        assert_eq!(
            verbatim(manuscript),
            "第一句。第二句。\n\n第三段没有结尾标点\n"
        );
        assert_eq!(verbatim("已经换行\n"), "已经换行\n");
        assert_eq!(verbatim(""), "");
    }

    #[test]
    fn splits_on_cjk_terminators() {
        assert_eq!(
            split_lines("今天讨论预算。下周发布！可以吗？好。"),
            ["今天讨论预算。", "下周发布！", "可以吗？", "好。"]
        );
    }

    #[test]
    fn splits_mixed_scripts() {
        assert_eq!(
            split_lines("这是 first point。Then this one! 还有吗？"),
            ["这是 first point。", "Then this one!", "还有吗？"]
        );
    }

    #[test]
    fn keeps_decimals_intact() {
        assert_eq!(split_lines("增长了3.5个百分点。"), ["增长了3.5个百分点。"]);
    }

    #[test]
    fn splits_latin_on_spaced_period() {
        assert_eq!(
            split_lines("We shipped it. Then we stopped. Done"),
            ["We shipped it.", "Then we stopped.", "Done"]
        );
    }

    #[test]
    fn keeps_trailing_fragment() {
        assert_eq!(split_lines("没有句号的一段"), ["没有句号的一段"]);
    }

    #[test]
    fn keeps_model_newlines_as_boundaries() {
        assert_eq!(split_lines("第一行\n第二行"), ["第一行", "第二行"]);
    }

    #[test]
    fn drops_blank_lines() {
        assert_eq!(
            split_lines("有内容。\n\n   \n还有。"),
            ["有内容。", "还有。"]
        );
    }

    #[test]
    fn empty_input_yields_no_lines() {
        assert!(split_lines("").is_empty());
        assert!(split_lines("  \n \r\n ").is_empty());
    }

    #[test]
    fn keeps_closing_marks_with_the_terminator() {
        assert_eq!(
            split_lines("他说：“走。”然后离开。"),
            ["他说：“走。”", "然后离开。"]
        );
    }

    #[test]
    fn closing_mark_does_not_start_an_orphan_line() {
        assert_eq!(split_lines("“你好。”"), ["“你好。”"]);
        assert_eq!(split_lines("（就到这里。）"), ["（就到这里。）"]);
        assert_eq!(split_lines("《书名》之后。"), ["《书名》之后。"]);
    }

    #[test]
    fn absorbs_consecutive_terminators() {
        assert_eq!(split_lines("什么？！"), ["什么？！"]);
        assert_eq!(split_lines("Really?!"), ["Really?!"]);
        assert_eq!(split_lines("Wow!!!"), ["Wow!!!"]);
    }

    #[test]
    fn ascii_period_looks_past_the_closing_mark() {
        assert_eq!(
            split_lines("He said \"stop.\" Then we left."),
            ["He said \"stop.\"", "Then we left."]
        );
        assert_eq!(split_lines("He said \"stop.\""), ["He said \"stop.\""]);
    }

    #[test]
    fn trailing_marks_cover_cjk_and_ascii_closers() {
        assert_eq!(
            split_lines("“（真的？）”然后走了。"),
            ["“（真的？）”", "然后走了。"]
        );
        assert_eq!(
            split_lines("他喊「停！」然后跑了。"),
            ["他喊「停！」", "然后跑了。"]
        );
        assert_eq!(
            split_lines("She left (for good.) We stayed."),
            ["She left (for good.)", "We stayed."]
        );
        assert_eq!(
            split_lines("这个【很重要！】记住。"),
            ["这个【很重要！】", "记住。"]
        );
    }

    #[test]
    fn known_boundary_abbreviations_split() {
        assert_eq!(split_lines("Mr. Smith arrived."), ["Mr.", "Smith arrived."]);
        assert_eq!(
            split_lines("买了苹果 etc. 就走了。"),
            ["买了苹果 etc.", "就走了。"]
        );
    }

    #[test]
    fn body_terminates_every_line() {
        assert_eq!(body("一句。二句。"), "一句。\n二句。\n");
    }

    #[test]
    fn body_from_chunks_concatenates_without_blank_lines() {
        assert_eq!(
            body_from_chunks(["甲。", "乙。"].into_iter(), TextScript::Original),
            "甲。\n乙。\n"
        );
    }

    #[test]
    fn body_from_chunks_splits_after_joining_across_chunks() {
        assert_eq!(
            body_from_chunks(["你好", "世界。"].into_iter(), TextScript::Original),
            "你好世界。\n"
        );
    }

    #[test]
    fn body_from_parts_keeps_latin_spacing_at_chunk_boundaries() {
        assert_eq!(
            body_from_parts(["Hello", "world."].into_iter()),
            "Hello world.\n"
        );
    }

    #[test]
    fn body_from_parts_keeps_english_sentences_separate() {
        assert_eq!(
            body_from_parts(["Hello world.", "Second sentence.", "Third one."].into_iter()),
            "Hello world.\nSecond sentence.\nThird one.\n"
        );
    }

    #[test]
    fn body_from_chunks_applies_script_conversion() {
        let got = body_from_chunks(["学习。"].into_iter(), TextScript::Traditional);
        assert_eq!(got.lines().count(), 1, "转换不应增加行数：{got}");
        assert!(got.contains('學'), "应转成繁体：{got}");
    }
}

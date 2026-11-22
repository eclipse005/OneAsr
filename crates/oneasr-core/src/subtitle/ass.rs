use crate::sentence_boundary::{SourceSentences, WordTokenDto, spacing_pieces};
use crate::timeline::{Cue, enforce_monotonic};

#[derive(Debug, Clone)]
pub struct KaraokeStyle {
    pub title: String,

    pub font: String,
    pub font_size: f64,

    pub primary: u32,

    pub secondary: u32,
    pub outline: u32,
    pub back: u32,
    pub outline_width: f64,
    pub shadow: f64,
    pub margin_l: i64,
    pub margin_r: i64,
    pub margin_v: i64,

    pub play_res_x: i64,
    pub play_res_y: i64,
}

impl Default for KaraokeStyle {
    fn default() -> Self {
        Self {
            title: "OneAsr".to_string(),
            font: "Microsoft YaHei".to_string(),
            font_size: 64.0,
            primary: 0x0000E5FF,
            secondary: 0x00FFFFFF,
            outline: 0x00202020,
            back: 0x80000000,
            outline_width: 3.2,
            shadow: 1.0,
            margin_l: 80,
            margin_r: 80,
            margin_v: 90,
            play_res_x: 1920,
            play_res_y: 1080,
        }
    }
}

pub fn to_ass(sentences: &SourceSentences, style: &KaraokeStyle) -> String {
    to_ass_with(sentences, style, false, false)
}

pub(crate) fn to_ass_with(
    sentences: &SourceSentences,
    style: &KaraokeStyle,
    polish: bool,
    verbatim: bool,
) -> String {
    let mut cues: Vec<Cue> = sentences
        .translation_sentences
        .iter()
        .map(|s| Cue {
            index: s.sentence_id,
            start_ms: s.start_ms,
            end_ms: s.end_ms,
            text: s.text.clone(),
        })
        .collect();
    enforce_monotonic(&mut cues);

    let mut out = String::new();
    header(&mut out, style);
    for cue in &cues {
        let Some(sentence) = sentences
            .translation_sentences
            .iter()
            .find(|s| s.sentence_id == cue.index)
        else {
            continue;
        };
        let tokens = &sentences.words[sentence.word_start..=sentence.word_end];
        let body = if verbatim {
            cue_body_from_text(cue, tokens)
        } else if polish {
            cue_body_polished(cue, tokens)
        } else {
            cue_body(cue, tokens)
        };
        if body.is_empty() {
            continue;
        }
        out.push_str(&format!(
            "Dialogue: 0,{},{},Karaoke,,0,0,0,,{}\n",
            fmt_ass_time(cue.start_ms),
            fmt_ass_time(cue.end_ms),
            body
        ));
    }
    out
}

fn cue_body(cue: &Cue, tokens: &[WordTokenDto]) -> String {
    let units: Vec<&WordTokenDto> = tokens
        .iter()
        .filter(|t| !t.word.trim().is_empty())
        .collect();
    let pieces = spacing_pieces(units.iter().map(|t| t.word.as_str()));
    debug_assert_eq!(pieces.len(), units.len());

    let mut body = String::new();

    let mut at = cue.start_ms as i64;
    let line_end_ms = cue.end_ms as i64;
    for (i, piece) in pieces.iter().enumerate() {
        let next_ms = units
            .get(i + 1)
            .map(|u| (u.start * 1000.0).round() as i64)
            .unwrap_or(line_end_ms)
            .max(at);
        if piece.space_before {
            // 词与词之间用普通空格：`\h` 是硬空格，会锁死自动换行，长句只能冲出画面被裁掉
            body.push(' ');
        }

        let cs = (next_ms - at) / 10;
        if cs > 0 {
            body.push_str(&format!("{{\\k{cs}}}"));
        }
        at = at.max(next_ms);
        body.push_str(&piece.text);
    }

    let tail = (line_end_ms - at) / 10;
    if tail > 0 {
        body.push_str(&format!("{{\\k{tail}}}"));
    }
    body
}

fn cue_body_from_text(cue: &Cue, tokens: &[WordTokenDto]) -> String {
    let mut stream: Vec<(char, usize)> = Vec::new();
    for (unit, token) in tokens.iter().enumerate() {
        for ch in token.word.chars() {
            if !ch.is_whitespace() {
                stream.push((ch, unit));
            }
        }
    }

    let line_end_ms = cue.end_ms as i64;
    let mut body = String::new();

    let mut at = cue.start_ms as i64;
    let mut cursor = 0usize;
    let mut shown: Option<usize> = None;
    let text: Vec<char> = cue.text.trim().chars().collect();
    let mut index = 0;
    while index < text.len() {
        let ch = text[index];
        index += 1;
        if ch.is_whitespace() {
            // 同一个扫光单元内部的空格仍用 `\h`：断行会把一次扫光拆成两段；
            // 两个词之间的空格交给渲染器折行
            let next_unit = text[index..]
                .iter()
                .find(|c| !c.is_whitespace())
                .and_then(|next| {
                    stream[cursor..]
                        .iter()
                        .position(|(c, _)| c == next)
                        .map(|offset| stream[cursor + offset].1)
                });
            if shown.is_some() && next_unit == shown {
                body.push_str("\\h");
            } else {
                body.push(' ');
            }
            continue;
        }

        let Some(found) = stream[cursor..]
            .iter()
            .position(|(c, _)| *c == ch)
            .map(|offset| cursor + offset)
            .filter(|i| *i < stream.len())
        else {
            body.push(ch);
            continue;
        };
        let unit = stream[found].1;
        cursor = found + 1;
        if shown != Some(unit) {
            let next_ms = tokens
                .get(unit + 1)
                .map(|t| (t.start * 1000.0).round() as i64)
                .unwrap_or(line_end_ms)
                .max(at);
            let cs = (next_ms - at) / 10;
            if cs > 0 {
                body.push_str(&format!("{{\\k{cs}}}"));
            }
            at = at.max(next_ms);
            shown = Some(unit);
        }
        body.push(ch);
    }
    let tail = (line_end_ms - at) / 10;
    if tail > 0 {
        body.push_str(&format!("{{\\k{tail}}}"));
    }
    body
}

fn cue_body_polished(cue: &Cue, tokens: &[WordTokenDto]) -> String {
    let units: Vec<&WordTokenDto> = tokens
        .iter()
        .filter(|t| !t.word.trim().is_empty())
        .collect();
    let pieces = spacing_pieces(units.iter().map(|t| t.word.as_str()));
    let mut original = String::new();
    let mut owners: Vec<Option<usize>> = Vec::new();
    for (pi, piece) in pieces.iter().enumerate() {
        if piece.space_before {
            original.push(' ');
            owners.push(None);
        }
        for _ in piece.text.chars() {
            owners.push(Some(pi));
        }
        original.push_str(&piece.text);
    }

    let mapped = crate::subtitle::polish::polish_mapped(&original);
    let mut body = String::new();
    let mut at = cue.start_ms as i64;
    let line_end = cue.end_ms as i64;
    let line_start = at;
    let onset = |pi: usize| -> i64 {
        units
            .get(pi)
            .map(|u| (u.start * 1000.0).round() as i64)
            .unwrap_or(line_start)
    };

    let owner = |src: usize| owners.get(src).copied().flatten();

    let mut i = 0;
    while i < mapped.len() {
        let piece = owner(mapped[i].src);
        if piece.is_none() {
            push_separator_char(&mut body, mapped[i].ch);
            i += 1;
            continue;
        }
        let start = i;
        i += 1;
        while i < mapped.len() && owner(mapped[i].src) == piece {
            i += 1;
        }
        let mut j = i;
        while j < mapped.len() && owner(mapped[j].src).is_none() {
            j += 1;
        }
        let next_at = if j < mapped.len() {
            owner(mapped[j].src).map(onset).unwrap_or(line_end)
        } else {
            line_end
        }
        .max(at);
        let cs = (next_at - at) / 10;
        if cs > 0 {
            body.push_str(&format!("{{\\k{cs}}}"));
        }
        at = at.max(next_at);
        for m in &mapped[start..i] {
            push_ass_char(&mut body, m.ch);
        }
    }
    let tail = (line_end - at) / 10;
    if tail > 0 {
        body.push_str(&format!("{{\\k{tail}}}"));
    }
    body
}

fn push_ass_char(body: &mut String, ch: char) {
    match ch {
        // 只有扫光单元内部的空格才锁死换行（见 cue_body_from_text）
        ' ' => body.push_str("\\h"),
        '\n' => body.push_str("\\N"),
        _ => body.push(ch),
    }
}

/// 扫光单元之间的分隔位：空格必须是可折行的普通空格，否则长句整行无法换行
fn push_separator_char(body: &mut String, ch: char) {
    match ch {
        ' ' => body.push(' '),
        _ => push_ass_char(body, ch),
    }
}

fn header(out: &mut String, st: &KaraokeStyle) {
    out.push_str("[Script Info]\n");
    out.push_str(&format!("Title: {}\n", st.title));
    out.push_str("ScriptType: v4.00+\n");
    out.push_str(&format!("PlayResX: {}\n", st.play_res_x));
    out.push_str(&format!("PlayResY: {}\n", st.play_res_y));

    out.push_str("WrapStyle: 0\n");
    out.push_str("ScaledBorderAndShadow: yes\n");
    out.push_str("YCbCr Matrix: TV.709\n\n");
    out.push_str("[V4+ Styles]\n");
    out.push_str(
        "Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, \
         OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, \
         ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, \
         Alignment, MarginL, MarginR, MarginV, Encoding\n",
    );
    out.push_str(&format!(
        "Style: Karaoke,{},{},{},{},{},{},0,0,0,0,100,100,1,0,1,{},{},2,{},{},{},1\n",
        st.font,
        st.font_size as i64,
        ass_colour(st.primary),
        ass_colour(st.secondary),
        ass_colour(st.outline),
        ass_colour(st.back),
        st.outline_width,
        st.shadow,
        st.margin_l,
        st.margin_r,
        st.margin_v,
    ));
    out.push_str("\n[Events]\n");
    out.push_str(
        "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
    );
}

fn ass_colour(v: u32) -> String {
    format!("&H{v:08X}")
}

fn fmt_ass_time(total_ms: u64) -> String {
    let cs = (total_ms / 10) as i64;
    let (cs, s) = (cs % 100, cs / 100);
    let (s, m) = (s % 60, s / 60);
    format!("{}:{:02}:{:02}.{:02}", s / 3600, m, s, cs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sentence_boundary::{
        SentenceBoundaryRequest, build_sentences_from_transcript,
        build_source_sentences_from_words, is_no_space_script,
    };

    fn aligner_tokens(text: &str) -> Vec<String> {
        let mut out = Vec::new();
        for raw in text.split_whitespace() {
            let spaced = raw
                .chars()
                .any(|c| c.is_alphanumeric() && !is_no_space_script(c));
            if spaced {
                out.push(raw.to_string());
            } else {
                out.extend(raw.chars().map(|c| c.to_string()));
            }
        }
        out
    }

    fn sentences_of(text: &str) -> SourceSentences {
        let words: Vec<WordTokenDto> = aligner_tokens(text)
            .into_iter()
            .enumerate()
            .map(|(i, t)| {
                let start = i as f64 * 0.4;
                WordTokenDto {
                    start,
                    end: start + 0.35,
                    word: t,
                }
            })
            .collect();
        build_source_sentences_from_words(SentenceBoundaryRequest {
            task_id: "t".into(),
            media_path: "clip.mp4".into(),
            source_lang: "zh".into(),
            subtitle_length_preset: "standard".into(),
            words,
            vad_speech_segments: vec![(0.0, 60.0)],
        })
        .expect("sentences")
    }

    fn plain_lines(ass: &str) -> Vec<String> {
        ass.lines()
            .filter(|l| l.starts_with("Dialogue:"))
            .map(|l| {
                let body = l.splitn(10, ',').nth(9).unwrap_or("");
                let mut text = String::new();
                let mut chars = body.chars().peekable();
                let mut in_tag = false;
                while let Some(ch) = chars.next() {
                    match ch {
                        '{' => in_tag = true,
                        '}' => in_tag = false,
                        '\\' if !in_tag => {
                            if chars.peek() == Some(&'h') {
                                chars.next();
                                text.push(' ');
                            } else if chars.peek() == Some(&'N') {
                                chars.next();
                                text.push('\n');
                            }
                        }
                        _ if !in_tag => text.push(ch),
                        _ => {}
                    }
                }
                text
            })
            .collect()
    }

    fn srt_texts(srt: &str) -> Vec<String> {
        srt.split("\n\n")
            .filter_map(|block| {
                let lines: Vec<&str> = block.lines().collect();
                (lines.len() > 2 && lines[1].contains(" --> ")).then(|| lines[2..].join("\n"))
            })
            .collect()
    }

    fn sweeps(ass: &str) -> Vec<i64> {
        let mut out = Vec::new();
        for l in ass.lines().filter(|l| l.starts_with("Dialogue:")) {
            for tag in l.split('{').skip(1) {
                if let Some(cs) = tag
                    .split_once('}')
                    .map(|(t, _)| t.trim_start_matches('\\'))
                    .and_then(|t| t.strip_prefix('k'))
                    .and_then(|n| n.parse::<i64>().ok())
                {
                    out.push(cs);
                }
            }
        }
        out
    }

    #[test]
    fn verbatim_karaoke_text_is_the_transcript_line() {
        for line in [
            "月亮 代表 我的 心",
            "我用 AI 做 字幕，真的",
            "Hello world, 这是 karaoke",
        ] {
            let words: Vec<WordTokenDto> = aligner_tokens(line)
                .into_iter()
                .enumerate()
                .map(|(i, t)| {
                    let start = i as f64 * 0.4;
                    WordTokenDto {
                        start,
                        end: start + 0.35,
                        word: t,
                    }
                })
                .collect();
            let sentences = build_sentences_from_transcript(
                SentenceBoundaryRequest {
                    task_id: "t".into(),
                    media_path: "clip.mp4".into(),
                    source_lang: "zh".into(),
                    subtitle_length_preset: "standard".into(),
                    words,
                    vad_speech_segments: vec![(0.0, 60.0)],
                },
                line,
            )
            .expect("sentences");
            assert_eq!(sentences.translation_sentences.len(), 1, "{line:?}");
            let ass = to_ass_with(&sentences, &KaraokeStyle::default(), false, true);
            let srt = crate::sentence_boundary::source_sentences_to_srt(&sentences);
            assert_eq!(
                plain_lines(&ass),
                srt_texts(&srt),
                "ASS 去掉标记后必须与 SRT 逐字相同：{line:?}"
            );
            assert_eq!(plain_lines(&ass), vec![line.to_string()], "{line:?}");
        }
    }

    #[test]
    fn the_karaoke_text_is_the_srt_text() {
        for text in [
            "这是第一句，测试确定性。这是第二句，也一样。",
            "原版Whisper，表现并不像可靠。",
            "AI语音识别工具，包括部署在N四六Whisper和Cap V二上的",
            "Hello world, this is karaoke. 说到English也要对得上。",
        ] {
            let sentences = sentences_of(text);
            let ass = to_ass(&sentences, &KaraokeStyle::default());
            let srt = crate::sentence_boundary::source_sentences_to_srt(&sentences);
            let srt_lines = srt_texts(&srt);
            assert!(!srt_lines.is_empty(), "fixture produced no cues: {text}");
            assert_eq!(
                plain_lines(&ass),
                srt_lines,
                "ASS 与 SRT 的文字不一致：{text}"
            );
        }
    }

    #[test]
    fn polished_karaoke_text_matches_polished_srt() {
        let mut sentences = sentences_of("使用Whisper模型，共123人。");
        let ass = to_ass_with(&sentences, &KaraokeStyle::default(), true, false);
        for sentence in &mut sentences.translation_sentences {
            sentence.text = crate::subtitle::polish::polish_cue_text(&sentence.text);
        }
        sentences
            .translation_sentences
            .retain(|sentence| !sentence.text.trim().is_empty());
        let srt = crate::sentence_boundary::source_sentences_to_srt(&sentences);
        assert_eq!(plain_lines(&ass), srt_texts(&srt));
    }

    #[test]
    fn polished_space_inside_a_glued_token_stays_one_sweep() {
        for text in ["1500人", "8月29日"] {
            let sentences = sentences_of(text);
            let ass = to_ass_with(&sentences, &KaraokeStyle::default(), true, false);
            let body = ass
                .lines()
                .find(|l| l.starts_with("Dialogue:"))
                .unwrap_or_else(|| panic!("no dialogue for {text}"));
            let payload = body.splitn(10, ',').nth(9).unwrap_or("");
            assert_eq!(sweeps(&ass).len(), 1, "{text} 应只有一次扫光：{body}");
            assert!(
                payload.contains("\\h"),
                "{text} 的空格应是硬空格：{payload}"
            );
            assert!(
                !ass_body_has_breakable_space(payload),
                "{text} 不能有普通空格：{payload}"
            );
            let sum: i64 = sweeps(&ass).into_iter().sum();
            let sentence = &sentences.translation_sentences[0];
            let span_cs = (sentence.end_ms as i64 - sentence.start_ms as i64).div_euclid(10);
            assert!(
                (sum - span_cs).abs() <= 1,
                "{text}: 扫光合计 {sum}cs 与行时长 {span_cs}cs 对不上"
            );
        }
    }

    fn ass_body_has_breakable_space(body: &str) -> bool {
        let mut chars = body.chars().peekable();
        let mut in_tag = false;
        while let Some(ch) = chars.next() {
            match ch {
                '{' => in_tag = true,
                '}' => in_tag = false,
                '\\' if !in_tag => {
                    chars.next();
                }
                ' ' if !in_tag => return true,
                _ => {}
            }
        }
        false
    }

    #[test]
    fn cjk_sweeps_per_character_and_latin_per_word() {
        let cjk = to_ass(&sentences_of("你好世界"), &KaraokeStyle::default());
        assert_eq!(sweeps(&cjk).len(), 4, "四个汉字四次扫光");
        let latin = to_ass(&sentences_of("Hello world"), &KaraokeStyle::default());
        assert_eq!(sweeps(&latin).len(), 2, "两个单词两次扫光");
    }

    #[test]
    fn the_sweeps_add_up_to_the_line() {
        let sentences = sentences_of("这是第一句，测试扫光是否闭合。这是第二句。");
        let ass = to_ass(&sentences, &KaraokeStyle::default());
        for (i, s) in sentences.translation_sentences.iter().enumerate() {
            let line = ass
                .lines()
                .filter(|l| l.starts_with("Dialogue:"))
                .nth(i)
                .unwrap_or_else(|| panic!("cue {i} missing"));
            let sum: i64 = sweeps(line).into_iter().sum();
            let span_cs = (s.end_ms as i64 - s.start_ms as i64).div_euclid(10);
            assert!(
                (sum - span_cs).abs() <= 1,
                "cue {i}: 扫光合计 {sum}cs 与行时长 {span_cs}cs 对不上"
            );
        }
    }

    #[test]
    fn word_gaps_stay_breakable_in_every_body_builder() {
        let sentences = sentences_of("Hello world");
        let style = KaraokeStyle::default();
        let cases = [
            ("逐词", to_ass(&sentences, &style)),
            ("美化", to_ass_with(&sentences, &style, true, false)),
            ("文稿", to_ass_with(&sentences, &style, false, true)),
        ];
        for (name, ass) in cases {
            let body = ass
                .lines()
                .find(|l| l.starts_with("Dialogue:"))
                .unwrap_or_else(|| panic!("{name}：no dialogue"));
            let payload = body.splitn(10, ',').nth(9).unwrap_or("");
            assert_eq!(
                payload.matches(' ').count(),
                1,
                "{name}：恰好一个词间空格：{payload}"
            );
            assert!(
                !payload.contains("\\h"),
                "{name}：词间要用可折行的普通空格，硬空格会锁死自动换行：{payload}"
            );
        }
    }

    #[test]
    fn the_header_is_a_complete_ass_document() {
        let ass = to_ass(&sentences_of("测试"), &KaraokeStyle::default());
        for section in [
            "[Script Info]",
            "[V4+ Styles]",
            "[Events]",
            "PlayResX: 1920",
        ] {
            assert!(ass.contains(section), "缺少 {section}");
        }
        assert_eq!(ass.matches("Dialogue:").count(), 1);
    }

    #[test]
    fn a_unit_with_no_room_of_its_own_carries_no_sweep() {
        let cue = Cue {
            index: 1,
            start_ms: 0,
            end_ms: 1000,
            text: "A好B".into(),
        };
        let tokens = vec![
            WordTokenDto {
                start: 0.0,
                end: 0.5,
                word: "A".into(),
            },
            WordTokenDto {
                start: 0.5,
                end: 0.5,
                word: "好".into(),
            },
            WordTokenDto {
                start: 0.5,
                end: 1.0,
                word: "B".into(),
            },
        ];
        let body = cue_body(&cue, &tokens);
        assert_eq!(body, "{\\k50}A好{\\k50}B", "零时长字搭在前一段扫光里");
        assert!(!body.contains("\\k0"), "绝不能出现零扫光 tag");
        let line = format!("Dialogue: 0,0:00:00.00,0:00:10.00,Karaoke,,0,0,0,,{body}");
        assert_eq!(
            sweeps(&line).into_iter().sum::<i64>(),
            100,
            "扫光合计仍等于整行"
        );
    }

    #[test]
    fn a_cue_with_no_duration_stays_collapsed() {
        let sentences = sentences_of("测试");
        let mut cues: Vec<Cue> = sentences
            .translation_sentences
            .iter()
            .map(|s| Cue {
                index: s.sentence_id,
                start_ms: s.start_ms,
                end_ms: s.start_ms,
                text: s.text.clone(),
            })
            .collect();
        crate::timeline::enforce_monotonic(&mut cues);
        for c in &cues {
            assert_eq!(c.end_ms, c.start_ms, "零时长 cue 保持零时长");
        }
        let ass = to_ass(&sentences, &KaraokeStyle::default());
        assert!(!ass.contains("\\k0"), "没有任何单元拿到零扫光");
    }
}

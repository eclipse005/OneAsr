use crate::sentence_boundary::is_no_space_script;
use crate::subtitle::polish::is_cjk_punct;
use crate::subtitle::srt::normalize_cues;
use crate::timeline::Cue;

/// 写入标准 LRC 头部的生成者标识。
const LRC_BY_TAG: &str = "[by:OneAsr]";

/// 解析外部 LRC 时，最后一句若没有尾随空时间戳清屏行，给一个保守默认显示时长（毫秒）。
const DEFAULT_LAST_CUE_MS: u64 = 3_000;

/// 导出标准 LRC（`[mm:ss.xx]歌词行`），无可靠元数据来源的标签省略。
pub fn to_lrc_from_cues(cues: &[Cue]) -> String {
    to_lrc_from_cues_with_length(cues, None)
}

/// 导出标准 LRC，可选携带已知音频时长（`[length:mm:ss]`）。
///
/// 无有效字幕条目时返回空串，避免写出只有 `[by:OneAsr]` 头部的空文件。
pub fn to_lrc_from_cues_with_length(cues: &[Cue], length_ms: Option<u64>) -> String {
    let normalized = normalize_cues(cues);
    let mut lines: Vec<String> = Vec::with_capacity(normalized.len());
    for cue in normalized {
        let text = collapse_lrc_text(&cue.text);
        if text.is_empty() {
            continue;
        }
        lines.push(format!("[{}]{}", format_ms_to_lrc_time(cue.start_ms), text));
    }
    if lines.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    out.push_str(LRC_BY_TAG);
    out.push('\n');
    if let Some(tag) = length_ms.and_then(format_length_tag_ms) {
        out.push_str(&tag);
        out.push('\n');
    }
    for line in lines {
        out.push_str(&line);
        out.push('\n');
    }
    out
}

/// 毫秒 → 标准 LRC 百分秒时间戳 `[mm:ss.xx]`（无方括号）。
///
/// 先四舍五入到最近百分秒再拆秒与分，确保 `59_995ms` 正确进位为 `01:00.00`
/// 而不是 `00:59.100`；长音频超过 99 分钟时不截断分钟数（如 `105:12.34`）。
pub(crate) fn format_ms_to_lrc_time(total_ms: u64) -> String {
    let total_cs = total_ms.saturating_add(5) / 10;
    let cs = total_cs % 100;
    let total_sec = total_cs / 100;
    let sec = total_sec % 60;
    let min = total_sec / 60;
    format!("{min:02}:{sec:02}.{cs:02}")
}

/// 毫秒 → `[length:mm:ss]` 标签；0 时长不输出。
pub(crate) fn format_length_tag_ms(length_ms: u64) -> Option<String> {
    let total_sec = length_ms.saturating_add(500) / 1000;
    if total_sec == 0 {
        return None;
    }
    let sec = total_sec % 60;
    let min = total_sec / 60;
    Some(format!("[length:{min:02}:{sec:02}]"))
}

/// 把可能多行的字幕文本折叠为单行 LRC 正文：
/// 连续两行端点同为无需空格脚本（中日韩等）或任一端为全角标点时直接拼接，否则补一个半角空格。
pub(crate) fn collapse_lrc_text(text: &str) -> String {
    let mut out = String::new();
    for raw_line in text.replace("\r\n", "\n").replace('\r', "\n").split('\n') {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let (Some(prev), Some(next)) = (out.chars().next_back(), line.chars().next())
            && !prev.is_whitespace()
            && !is_cjk_punct(prev)
            && !is_cjk_punct(next)
            && !(is_no_space_script(prev) && is_no_space_script(next))
        {
            out.push(' ');
        }
        out.push_str(line);
    }
    out
}

/// 解析标准 LRC 文本为字幕条目：
/// - 支持单行多时间戳（如副歌 `[00:12.00][01:20.50]歌词`）；
/// - 跳过元数据标签（`[ti:]`、`[ar:]`、`[by:]`、`[length:]` 等）；
/// - 空时间戳行只用来截断上一句 `end_ms`，不生成空白条目。
pub fn parse_lrc(raw: &str) -> Vec<Cue> {
    let normalized = raw
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");

    let mut events: Vec<(u64, Option<String>)> = Vec::new();
    for line in normalized.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let (stamps, rest) = split_leading_timestamps(trimmed);
        if stamps.is_empty() {
            continue;
        }
        let text = rest.trim();
        let payload = if text.is_empty() {
            None
        } else {
            Some(text.to_owned())
        };
        for start_ms in stamps {
            events.push((start_ms, payload.clone()));
        }
    }
    // 同一时间点的多条记录保持原有顺序。
    events.sort_by_key(|(start_ms, _)| *start_ms);

    let mut cues: Vec<Cue> = Vec::new();
    for (idx, (start_ms, payload)) in events.iter().enumerate() {
        let Some(text) = payload else {
            continue;
        };
        let next_ms = events.get(idx + 1).map(|(ms, _)| *ms);
        let end_ms = match next_ms {
            Some(next) if next > *start_ms => next,
            _ => start_ms.saturating_add(DEFAULT_LAST_CUE_MS),
        };
        cues.push(Cue {
            index: cues.len() + 1,
            start_ms: *start_ms,
            end_ms,
            text: text.clone(),
        });
    }
    cues
}

/// 提取 LRC 中的纯歌词文本（每句一行，去掉头部标签与空清屏行）。
pub fn text_from_lrc(raw: &str) -> String {
    parse_lrc(raw)
        .into_iter()
        .map(|cue| cue.text)
        .collect::<Vec<_>>()
        .join("\n")
}

fn split_leading_timestamps(mut line: &str) -> (Vec<u64>, &str) {
    let mut stamps = Vec::new();
    while let Some(after_open) = line.strip_prefix('[') {
        let Some(close) = after_open.find(']') else {
            break;
        };
        let token = &after_open[..close];
        let Some(ms) = parse_lrc_timestamp(token) else {
            break;
        };
        stamps.push(ms);
        line = &after_open[close + 1..];
    }
    (stamps, line)
}

fn parse_lrc_timestamp(token: &str) -> Option<u64> {
    let (min_str, rest) = token.split_once(':')?;
    if min_str.is_empty() || !min_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let min: u64 = min_str.parse().ok()?;
    let (sec_str, frac_opt) = if let Some((s, f)) = rest.split_once('.') {
        (s, Some(f))
    } else if let Some((s, f)) = rest.split_once(':') {
        (s, Some(f))
    } else {
        (rest, None)
    };
    if sec_str.is_empty() || !sec_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let sec: u64 = sec_str.parse().ok()?;
    let frac_ms: u64 = match frac_opt {
        None => 0,
        Some(frac) => {
            if frac.is_empty() || !frac.bytes().all(|b| b.is_ascii_digit()) || frac.len() > 3 {
                return None;
            }
            let val: u64 = frac.parse().ok()?;
            match frac.len() {
                1 => val * 100,
                2 => val * 10,
                _ => val,
            }
        }
    };
    min.checked_mul(60)
        .and_then(|s| s.checked_add(sec))
        .and_then(|s| s.checked_mul(1_000))
        .and_then(|ms| ms.checked_add(frac_ms))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cue(start_ms: u64, end_ms: u64, text: &str) -> Cue {
        Cue {
            index: 1,
            start_ms,
            end_ms,
            text: text.to_string(),
        }
    }

    #[test]
    fn rounds_centiseconds_with_carry_and_allows_long_minutes() {
        assert_eq!(format_ms_to_lrc_time(0), "00:00.00");
        assert_eq!(format_ms_to_lrc_time(12_344), "00:12.34");
        assert_eq!(format_ms_to_lrc_time(12_345), "00:12.35");
        assert_eq!(format_ms_to_lrc_time(59_994), "00:59.99");
        assert_eq!(format_ms_to_lrc_time(59_995), "01:00.00");
        assert_eq!(format_ms_to_lrc_time(3_599_996), "60:00.00");
        assert_eq!(format_ms_to_lrc_time(6_312_340), "105:12.34");
    }

    #[test]
    fn collapses_multiline_text_according_to_script() {
        assert_eq!(collapse_lrc_text("Hello\r\nWorld"), "Hello World");
        assert_eq!(collapse_lrc_text("你好\n世界"), "你好世界");
        assert_eq!(collapse_lrc_text("你好，\n世界"), "你好，世界");
        assert_eq!(collapse_lrc_text("你好\n，世界"), "你好，世界");
        assert_eq!(collapse_lrc_text("你好\nworld"), "你好 world");
        assert_eq!(collapse_lrc_text("  first \n\n  second  "), "first second");
    }

    #[test]
    fn emits_standard_lrc_and_skips_empty_output() {
        assert_eq!(to_lrc_from_cues(&[]), "");
        assert_eq!(to_lrc_from_cues(&[cue(1_000, 2_000, " \r\n ")]), "");
        assert_eq!(
            to_lrc_from_cues_with_length(&[cue(1_000, 2_000, "Hi")], Some(0)),
            "[by:OneAsr]\n[00:01.00]Hi\n"
        );

        let lrc = to_lrc_from_cues_with_length(
            &[
                cue(12_345, 16_800, "First line\nof lyrics"),
                cue(16_800, 21_450, "你好\n世界"),
            ],
            Some(95_600),
        );
        assert_eq!(
            lrc,
            "[by:OneAsr]\n[length:01:36]\n[00:12.35]First line of lyrics\n[00:16.80]你好世界\n"
        );
    }

    #[test]
    fn parses_metadata_multi_stamps_and_clear_lines() {
        let raw = "\u{feff}[ti:Example]\r\n[by:OneAsr]\r\n[length:02:00]\r\n\
                   [00:05.00][00:25.50]Chorus\r\n[00:10.00]Verse\r\n[00:15.250]\r\n";
        let cues = parse_lrc(raw);
        assert_eq!(cues.len(), 3);
        assert_eq!(cues[0].start_ms, 5_000);
        assert_eq!(cues[0].end_ms, 10_000);
        assert_eq!(cues[0].text, "Chorus");
        assert_eq!(cues[1].start_ms, 10_000);
        assert_eq!(cues[1].end_ms, 15_250);
        assert_eq!(cues[1].text, "Verse");
        assert_eq!(cues[2].start_ms, 25_500);
        assert_eq!(cues[2].end_ms, 28_500);
        assert_eq!(cues[2].text, "Chorus");
        assert_eq!(text_from_lrc(raw), "Chorus\nVerse\nChorus");
    }
}

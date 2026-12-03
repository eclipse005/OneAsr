//! WebVTT 导出。
//!
//! 和 SRT 共用同一份句子切分：`WEBVTT` 头 + 点号毫秒时间戳，序号省略。
//! WebVTT 被浏览器 `<track>`、HLS 字幕与多数网页播放器直接消费。

use crate::subtitle::srt::normalize_cues;
use crate::timeline::Cue;

pub fn to_vtt_from_cues(cues: &[Cue]) -> String {
    let normalized = normalize_cues(cues);
    let mut out = String::from("WEBVTT\n\n");
    for cue in normalized {
        out.push_str(&format!(
            "{} --> {}\n",
            format_ms_to_vtt_time(cue.start_ms),
            format_ms_to_vtt_time(cue.end_ms)
        ));
        out.push_str(cue.text.trim());
        out.push_str("\n\n");
    }
    out
}

fn format_ms_to_vtt_time(total_ms: u64) -> String {
    let hours = total_ms / 3_600_000;
    let minutes = (total_ms % 3_600_000) / 60_000;
    let seconds = (total_ms % 60_000) / 1_000;
    let millis = total_ms % 1_000;
    format!("{hours:02}:{minutes:02}:{seconds:02}.{millis:03}")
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
    fn emits_a_webvtt_header_and_dot_timestamps() {
        let vtt = to_vtt_from_cues(&[cue(1_000, 2_500, "Hello\nWorld")]);
        assert!(vtt.starts_with("WEBVTT\n\n"), "{vtt}");
        assert!(vtt.contains("00:00:01.000 --> 00:00:02.500"), "{vtt}");
        assert!(vtt.contains("Hello\nWorld"), "{vtt}");
        assert!(!vtt.contains("1\n00:00:01"), "VTT 不写序号: {vtt}");
    }

    #[test]
    fn an_empty_list_still_yields_the_header() {
        assert_eq!(to_vtt_from_cues(&[]), "WEBVTT\n\n");
    }

    #[test]
    fn a_cue_without_text_is_not_emitted() {
        // WebVTT 规范要求每条 cue 至少一行正文；空 cue 是解析错误，浏览器会整条丢掉。
        let vtt = to_vtt_from_cues(&[cue(1_000, 2_500, " \r\n ")]);
        assert_eq!(vtt, "WEBVTT\n\n", "空 cue 不该落盘：{vtt:?}");
    }
}

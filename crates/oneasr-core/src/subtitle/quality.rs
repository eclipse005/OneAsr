//! 成品字幕质量检查：纯函数，按条目标出空正文、时间倒序/过短/重叠、
//! 单行超预算、阅读速度过快等问题，供编辑器列表跳转定位。

use crate::sentence_boundary::{count_text_units, measure_text, subtitle_line_budget};
use crate::timeline::Cue;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QualityIssueKind {
    EmptyText,
    TimeOrder,
    TooShort,
    Overlap,
    TooLong,
    FastReading,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QualityIssue {
    pub cue_ix: usize,
    pub kind: QualityIssueKind,
}

const MIN_DURATION_MS: u64 = 500;
const MAX_LINES: usize = 2;

/// 按标准行长预算与常见阅读速度检查全表；结果按条目顺序稳定排列。
pub fn check_cues(cues: &[Cue], language: &str) -> Vec<QualityIssue> {
    let measure = measure_text("", language);
    let lang = if measure.language.is_empty() {
        language.to_string()
    } else {
        measure.language.clone()
    };
    let budget = subtitle_line_budget("standard", &lang);
    let mut out = Vec::new();
    for (ix, cue) in cues.iter().enumerate() {
        let text = cue.text.trim();
        if text.is_empty() {
            out.push(QualityIssue {
                cue_ix: ix,
                kind: QualityIssueKind::EmptyText,
            });
            continue;
        }
        if cue.end_ms < cue.start_ms {
            out.push(QualityIssue {
                cue_ix: ix,
                kind: QualityIssueKind::TimeOrder,
            });
        }
        if ix > 0 && cue.start_ms < cues[ix - 1].end_ms {
            out.push(QualityIssue {
                cue_ix: ix,
                kind: QualityIssueKind::Overlap,
            });
        }
        let duration = cue.end_ms.saturating_sub(cue.start_ms);
        if cue.end_ms >= cue.start_ms && duration < MIN_DURATION_MS {
            out.push(QualityIssue {
                cue_ix: ix,
                kind: QualityIssueKind::TooShort,
            });
        }
        let lines: Vec<&str> = cue.text.lines().collect();
        let over_budget = lines.len() > MAX_LINES
            || lines
                .iter()
                .any(|line| count_text_units(line, &lang) > budget.limit as usize);
        if over_budget {
            out.push(QualityIssue {
                cue_ix: ix,
                kind: QualityIssueKind::TooLong,
            });
        }
        if duration > 0 {
            let units = count_text_units(&cue.text, &lang) as f64;
            let secs = duration as f64 / 1000.0;
            let max_rate = if budget.char_based { 8.0 } else { 4.0 };
            if units / secs > max_rate {
                out.push(QualityIssue {
                    cue_ix: ix,
                    kind: QualityIssueKind::FastReading,
                });
            }
        }
    }
    out
}

/// 每个问题类型对应的条目集合（界面过滤/计数用）。
pub fn issue_count(issues: &[QualityIssue]) -> usize {
    issues.len()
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
    fn flags_empty_reversed_short_overlap_long_and_fast_cues() {
        let cues = vec![
            cue(0, 0, ""),
            cue(1000, 400, "倒序"),
            cue(300, 600, "与上一条重叠"),
            cue(1200, 1400, "短"),
            cue(
                2000,
                3000,
                "这是一句非常非常非常非常非常非常长的字幕正文内容",
            ),
            cue(4000, 4300, "超快语速的一句话"),
        ];
        let issues = check_cues(&cues, "zh");
        let kinds = |ix: usize| -> Vec<QualityIssueKind> {
            issues
                .iter()
                .filter(|i| i.cue_ix == ix)
                .map(|i| i.kind)
                .collect()
        };
        assert!(kinds(0).contains(&QualityIssueKind::EmptyText));
        assert!(kinds(1).contains(&QualityIssueKind::TimeOrder));
        assert!(kinds(2).contains(&QualityIssueKind::Overlap));
        assert!(kinds(2).contains(&QualityIssueKind::TooShort));
        assert!(kinds(4).contains(&QualityIssueKind::TooLong));
        assert!(kinds(5).contains(&QualityIssueKind::FastReading));
        assert_eq!(issue_count(&issues), issues.len());
    }

    #[test]
    fn clean_cues_have_no_issues() {
        let cues = vec![
            cue(0, 1500, "正常的一句。"),
            cue(1600, 3200, "第二句也正常。"),
        ];
        assert!(check_cues(&cues, "zh").is_empty());
    }
}

//! 条目拆分。自动操作只在自然边界切字，显式指定的播放头或文字光标优先。
use super::{Cue, FinishedDoc, KaraokeSegment, normalize_karaoke_segments};
use crate::sentence_boundary::is_no_space_script;

#[derive(Clone, Copy, Debug)]
pub enum SplitTarget {
    Smart,
    Playhead(u64),
    Cursor(usize),
}

pub struct SplitResult {
    pub next: usize,
    pub timing: Option<[Vec<KaraokeSegment>; 2]>,
}

// 空白归到切点右边。无空格书写系统允许字间断开，西文不拆缩写、连字符词或小数。
fn boundaries(text: &str) -> impl Iterator<Item = (usize, usize, u8)> + '_ {
    let mut prev = None;
    let mut content = false;
    let mut gap = false;
    let mut newline = false;
    let last = text.rfind(char::is_alphanumeric);
    text.char_indices()
        .enumerate()
        .filter_map(move |(n, (i, c))| {
            if c.is_whitespace() {
                gap = true;
                newline |= c == '\n';
                return None;
            }
            let left = prev.replace(c);
            let space = std::mem::take(&mut gap);
            let line = std::mem::take(&mut newline);
            let before = content;
            content |= c.is_alphanumeric();
            let a = left?;
            if !before
                || last.is_none_or(|end| i > end)
                || "，。！？、：；,.!?:;…）】》」』)]}”’".contains(c)
                || "（【《「『([{“‘".contains(a)
            {
                return None;
            }
            let punct = "，。！？、：；…".contains(a) || (space && ",.!?:;".contains(a));
            if !space
                && !punct
                && !(is_no_space_script(a) && c.is_alphanumeric()
                    || is_no_space_script(c) && a.is_alphanumeric())
            {
                return None;
            }
            Some((
                i,
                n,
                if line {
                    3
                } else if punct {
                    2
                } else if space {
                    1
                } else {
                    0
                },
            ))
        })
}

// 一段的空格可能属于前词或后词。用下一段正文的字节起点匹配，跳过失效或越界计时。
fn timed_edges(cue: &Cue, segments: &[KaraokeSegment]) -> Vec<(usize, u64, usize)> {
    let mut edges = Vec::new();
    let mut ms = cue.start_ms;
    let mut offset = 0;
    for (i, seg) in segments.iter().enumerate() {
        if !cue.text[offset..].starts_with(&seg.text) {
            return vec![];
        }
        if ms > cue.start_ms && ms < cue.end_ms && !seg.text.trim().is_empty() {
            edges.push((offset + seg.text.len() - seg.text.trim_start().len(), ms, i));
        }
        offset += seg.text.len();
        ms = ms.saturating_add(seg.duration_ms);
    }
    if offset == cue.text.len() {
        edges
    } else {
        vec![]
    }
}

impl FinishedDoc {
    pub fn can_split(&self, ix: usize) -> bool {
        self.get(ix).is_some_and(|cue| {
            cue.end_ms.saturating_sub(cue.start_ms) >= 2 && boundaries(&cue.text).next().is_some()
        })
    }

    pub fn split(&mut self, ix: usize) -> Option<usize> {
        self.split_with_timing(ix, self.get(ix)?.clone(), SplitTarget::Smart, &[])
            .map(|r| r.next)
    }

    pub fn split_at(&mut self, ix: usize, at_ms: u64) -> Option<usize> {
        self.split_with_timing(ix, self.get(ix)?.clone(), SplitTarget::Playhead(at_ms), &[])
            .map(|r| r.next)
    }

    pub fn split_at_text(&mut self, ix: usize, byte_offset: usize) -> Option<usize> {
        self.split_with_timing(
            ix,
            self.get(ix)?.clone(),
            SplitTarget::Cursor(byte_offset),
            &[],
        )
        .map(|r| r.next)
    }

    pub fn split_at_text_with(
        &mut self,
        ix: usize,
        text: &str,
        byte_offset: usize,
        start_ms: u64,
        end_ms: u64,
    ) -> Option<usize> {
        let cue = Cue {
            index: ix + 1,
            text: text.to_owned(),
            start_ms,
            end_ms,
        };
        self.split_with_timing(ix, cue, SplitTarget::Cursor(byte_offset), &[])
            .map(|r| r.next)
    }

    /// 用编辑中的正文、时间生成两条，一次补丁同时保留样式和撤销前的原文。
    pub fn split_with_timing(
        &mut self,
        ix: usize,
        cue: Cue,
        target: SplitTarget,
        segments: &[KaraokeSegment],
    ) -> Option<SplitResult> {
        let original = self.get(ix)?.clone();
        let dur = cue.end_ms.checked_sub(cue.start_ms)?;
        if dur < 2 {
            return None;
        }
        let text = &cue.text;
        let edges = timed_edges(&cue, segments);
        let edge = |i| {
            edges
                .binary_search_by_key(&i, |e| e.0)
                .ok()
                .map(|k| edges[k])
        };
        let count = text.chars().count().max(1);
        let estimated = |n: usize| {
            cue.start_ms + ((dur as u128 * n as u128 / count as u128) as u64).clamp(1, dur - 1)
        };
        let (offset, at) = match target {
            SplitTarget::Cursor(i) => {
                let i = text.floor_char_boundary(i.min(text.len()));
                let key = text.len() - text[i..].trim_start().len();
                (
                    i,
                    edge(key).map_or_else(|| estimated(text[..i].chars().count()), |e| e.1),
                )
            }
            SplitTarget::Playhead(at) => {
                if at <= cue.start_ms || at >= cue.end_ms {
                    return None;
                }
                let target =
                    ((at - cue.start_ms) as f64 / dur as f64 * count as f64).round() as usize;
                let (i, _, _) = boundaries(text).min_by_key(|&(i, n, _)| match edge(i) {
                    Some((_, ms, _)) => (false, ms.abs_diff(at)),
                    None => (true, n.abs_diff(target) as u64),
                })?;
                (i, at)
            }
            SplitTarget::Smart => {
                // 在接近中点的候选中优先已有换行、标点，再选普通词界。
                let (i, _, _) = boundaries(text).min_by_key(|&(i, n, rank)| {
                    let distance = (2 * n).abs_diff(count);
                    (
                        edge(i).is_none(),
                        distance * 5 + (3 - rank as usize) * count,
                        distance,
                    )
                })?;
                let left = text[..i].trim().chars().count();
                let right = text[i..].trim().chars().count();
                let at = edge(i).map_or_else(
                    || {
                        cue.start_ms
                            + ((dur as u128 * left as u128 / (left + right) as u128) as u64)
                                .clamp(1, dur - 1)
                    },
                    |e| e.1,
                );
                (i, at)
            }
        };
        let (a, b) = text.split_at(offset);
        let (a, b) = (a.trim(), b.trim());
        if a.is_empty() || b.is_empty() {
            return None;
        }
        let key = text.len() - text[offset..].trim_start().len();
        let timing = edge(key).and_then(|(_, ms, k)| {
            let mut left = normalize_karaoke_segments(segments[..k].to_vec(), a);
            let mut right = normalize_karaoke_segments(segments[k..].to_vec(), b);
            // 精确播放头切分时仅调整相邻两段，保留其余词的绝对时间。
            let delta = at as i128 - ms as i128;
            let last = left.last_mut()?;
            let first = right.first_mut()?;
            last.duration_ms = u64::try_from(last.duration_ms as i128 + delta).ok()?;
            first.duration_ms = u64::try_from(first.duration_ms as i128 - delta).ok()?;
            Some([left, right])
        });
        let after = vec![
            Cue {
                index: ix + 1,
                start_ms: cue.start_ms,
                end_ms: at,
                text: a.into(),
            },
            Cue {
                index: ix + 2,
                start_ms: at,
                end_ms: cue.end_ms,
                text: b.into(),
            },
        ];
        self.edit_cues(
            ix,
            vec![original],
            after,
            vec![self.cue_styles[ix].clone(); 2],
        );
        Some(SplitResult {
            next: ix + 1,
            timing,
        })
    }
}

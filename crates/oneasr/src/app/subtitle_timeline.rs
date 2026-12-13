//! 字幕页时间轴的可见时间窗：与播放头解耦的平移/缩放，以及可见条目裁剪。
//!
//! 视口只保存 `view_start_ms` 与 `view_len_ms`，不跟着播放头自动跑：播放、
//! 定位与滚轮操作各走自己的入口，手动平移后播放不会再抢回镜头。默认视口
//! 长度取 `min(总时长, 30s)`；短片与 3ms 级极小片段各有自己的缩放下限。

use std::ops::Range;

/// 一段左闭右闭的可见时间范围（毫秒）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TimelineSpan {
    pub from: u64,
    pub len: u64,
}

impl TimelineSpan {
    pub(crate) fn end(self) -> u64 {
        self.from.saturating_add(self.len)
    }

    pub(crate) fn contains(self, ms: u64) -> bool {
        ms >= self.from && ms <= self.end()
    }

    /// 时间 → 视口内比例，夹在 `[0, 1]`（零长度视口也安全）。
    pub(crate) fn fraction(self, ms: u64) -> f32 {
        if self.len == 0 {
            return 0.0;
        }
        (ms.saturating_sub(self.from) as f32 / self.len as f32).clamp(0.0, 1.0)
    }

    /// 视口比例 → 时间。
    pub(crate) fn time(self, x: f32) -> u64 {
        self.from + (x.clamp(0.0, 1.0) * self.len as f32).round() as u64
    }
}

/// 时间轴视口：起点、长度、跟随开关与平移条的拖拽状态。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TimelineViewport {
    pub(crate) view_start_ms: u64,
    pub(crate) view_len_ms: Option<u64>,
    pub(crate) follow_playhead: bool,
    pub(crate) pan_drag: Option<(f32, u64)>,
}

impl Default for TimelineViewport {
    fn default() -> Self {
        Self {
            view_start_ms: 0,
            view_len_ms: None,
            follow_playhead: true,
            pan_drag: None,
        }
    }
}

impl TimelineViewport {
    /// 最小可见时长：正常/长片至少 500ms，3ms / 800ms 级片段按 `total/16`
    /// 同比缩小，最短 1ms（保证每次缩放步长都真的改变可见范围）。
    pub fn min_len_ms(total_ms: u64) -> u64 {
        500.min((total_ms / 16).max(1)).max(1)
    }

    /// 解析出实际可见窗口；`view_len_ms == None` 时用默认长度（随片长走）。
    pub fn resolved_span(&self, duration_ms: u64) -> TimelineSpan {
        if duration_ms == 0 {
            return TimelineSpan {
                from: 0,
                len: 30_000,
            };
        }
        let len = self
            .view_len_ms
            .unwrap_or_else(|| duration_ms.min(30_000))
            .clamp(Self::min_len_ms(duration_ms), duration_ms);
        let from = self.view_start_ms.min(duration_ms.saturating_sub(len));
        TimelineSpan { from, len }
    }

    pub fn reset(&mut self) {
        self.view_start_ms = 0;
        self.view_len_ms = None;
        self.follow_playhead = true;
        self.pan_drag = None;
    }

    pub fn can_zoom_in(&self, duration_ms: u64) -> bool {
        duration_ms > 0 && self.resolved_span(duration_ms).len > Self::min_len_ms(duration_ms)
    }

    pub fn can_zoom_out(&self, duration_ms: u64) -> bool {
        duration_ms > 0 && self.resolved_span(duration_ms).len < duration_ms
    }

    /// 以视口内的 `anchor_fraction` 处为锚点缩放：锚点对应的时刻在缩放前后
    /// 保持同一屏幕位置（光标/播放头不跳）。
    pub fn zoom_around(&mut self, anchor_fraction: f32, factor: f64, duration_ms: u64) -> bool {
        if duration_ms == 0 || !factor.is_finite() || factor <= 0.0 {
            return false;
        }
        let span = self.resolved_span(duration_ms);
        let anchor_f = anchor_fraction.clamp(0.0, 1.0);
        let anchor_ms = span.time(anchor_f);
        let min_len = Self::min_len_ms(duration_ms);
        let mut new_len = ((span.len as f64) * factor).round() as u64;
        // 极小片段的 0.5×/2× 可能因取整原地不动，强制走一格。
        if factor < 1.0 && new_len >= span.len {
            new_len = span.len.saturating_sub(1);
        } else if factor > 1.0 && new_len <= span.len {
            new_len = span.len.saturating_add(1);
        }
        new_len = new_len.clamp(min_len, duration_ms);
        if new_len == span.len {
            return false;
        }
        let new_start = anchor_ms
            .saturating_sub((anchor_f * new_len as f32).round() as u64)
            .min(duration_ms.saturating_sub(new_len));
        self.view_len_ms = Some(new_len);
        self.view_start_ms = new_start;
        true
    }

    /// 工具栏的 ± 一档缩放：播放头可见时钉住它在屏幕上的位置，不可见时以
    /// 视口中心为锚点。
    pub fn zoom_step(&mut self, zoom_in: bool, playhead_ms: u64, duration_ms: u64) -> bool {
        let span = self.resolved_span(duration_ms);
        let anchor = if span.contains(playhead_ms) {
            span.fraction(playhead_ms)
        } else {
            0.5
        };
        self.zoom_around(anchor, if zoom_in { 0.5 } else { 2.0 }, duration_ms)
    }

    /// 按毫秒平移视口；正数向时间后方，负数向时间前方。
    pub fn pan_by_ms(&mut self, delta_ms: i64, duration_ms: u64) -> bool {
        if duration_ms == 0 {
            return false;
        }
        let span = self.resolved_span(duration_ms);
        let max_start = duration_ms.saturating_sub(span.len);
        let new_start = if delta_ms >= 0 {
            span.from.saturating_add(delta_ms as u64).min(max_start)
        } else {
            span.from.saturating_sub(delta_ms.unsigned_abs())
        };
        if new_start == span.from {
            return false;
        }
        self.view_start_ms = new_start;
        true
    }

    /// 平移条拖到绝对起点。
    pub fn pan_to_start_ms(&mut self, start_ms: u64, duration_ms: u64) -> bool {
        if duration_ms == 0 {
            return false;
        }
        let span = self.resolved_span(duration_ms);
        let new_start = start_ms.min(duration_ms.saturating_sub(span.len));
        if new_start == span.from {
            return false;
        }
        self.view_start_ms = new_start;
        true
    }

    /// 跟随播放头：翻页式播放推进到视口 90% 处才翻页，把播放头摆回左侧 15% 处；
    /// 离散定位或重新打开跟随时，把播放头直接摆到视口中央。
    pub fn ensure_playhead_visible(
        &mut self,
        playhead_ms: u64,
        duration_ms: u64,
        page_turn: bool,
    ) -> bool {
        if !self.follow_playhead || duration_ms == 0 {
            return false;
        }
        let span = self.resolved_span(duration_ms);
        if span.len >= duration_ms {
            return false;
        }
        let max_start = duration_ms.saturating_sub(span.len);
        let new_start = if page_turn {
            let threshold = span
                .from
                .saturating_add((span.len * 9) / 10)
                .max(span.from.saturating_add(1));
            if playhead_ms < span.from
                || (playhead_ms >= threshold
                    && playhead_ms < duration_ms
                    && span.end() < duration_ms)
            {
                playhead_ms
                    .saturating_sub((span.len * 15) / 100)
                    .min(max_start)
            } else {
                return false;
            }
        } else if span.contains(playhead_ms) {
            return false;
        } else {
            playhead_ms.saturating_sub(span.len / 2).min(max_start)
        };
        if new_start == span.from {
            return false;
        }
        self.view_start_ms = new_start;
        true
    }
}

/// 可见条目集合：起止时间均非递减的字幕用 `Range` 二分定位，零分配；
/// 外来源乱序或嵌套（后条结束早于前条）时退化成线性筛选，结果一条不漏。
pub(crate) enum VisibleCues {
    Range(Range<usize>),
    Indices(Vec<usize>),
}

impl IntoIterator for VisibleCues {
    type Item = usize;
    type IntoIter = std::iter::Chain<std::ops::Range<usize>, std::vec::IntoIter<usize>>;

    fn into_iter(self) -> Self::IntoIter {
        match self {
            Self::Range(range) => range.chain(Vec::new()),
            Self::Indices(indices) => (0..0).chain(indices),
        }
    }
}

/// 求与 `[span.from, span.end()]` 相交的条目下标。
pub(crate) fn visible_cue_indices(
    cues: &[oneasr_core::Cue],
    span: TimelineSpan,
    monotonic_non_overlapping: bool,
) -> VisibleCues {
    if monotonic_non_overlapping {
        let end = cues.partition_point(|cue| cue.start_ms < span.end());
        let start = cues[..end].partition_point(|cue| cue.end_ms <= span.from);
        VisibleCues::Range(start..end)
    } else {
        VisibleCues::Indices(
            cues.iter()
                .enumerate()
                .filter_map(|(ix, cue)| {
                    (cue.end_ms > span.from && cue.start_ms < span.end()).then_some(ix)
                })
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cue(start_ms: u64, end_ms: u64) -> oneasr_core::Cue {
        oneasr_core::Cue {
            index: 0,
            start_ms,
            end_ms,
            text: String::new(),
        }
    }

    fn monotonic(cues: &[oneasr_core::Cue]) -> bool {
        cues.windows(2)
            .all(|w| w[0].start_ms <= w[1].start_ms && w[0].end_ms <= w[1].end_ms)
    }

    #[test]
    fn cursor_anchored_zoom_pins_the_anchor_time_at_every_fraction() {
        for duration in [8_000_u64, 100_000] {
            for anchor in [0.0_f32, 0.25, 0.5, 0.8, 1.0] {
                for (factor, label) in [(0.8_f64, "in"), (1.25, "out")] {
                    let mut viewport = TimelineViewport::default();
                    // 先放大一档，保证缩小时还有余量；否则 8s 片段的 1.25×
                    // 会被全长上限夹回原值，属于边界的合法 no-op。
                    assert!(viewport.zoom_around(0.5, 0.5, duration));
                    let anchor_ms = viewport.resolved_span(duration).time(anchor);
                    assert!(
                        viewport.zoom_around(anchor, factor, duration),
                        "{duration}ms {label}@{anchor} 应真的缩放"
                    );
                    let zoomed = viewport.resolved_span(duration);
                    let drift = zoomed.fraction(anchor_ms) - anchor;
                    let tolerance = 1.0 / zoomed.len.max(1) as f32 + f32::EPSILON;
                    assert!(
                        drift.abs() <= tolerance,
                        "{duration}ms {label}@{anchor}: 锚点漂移 {drift:.6}"
                    );
                }
            }
        }
    }

    #[test]
    fn zoom_bounds_cover_empty_tiny_short_and_long_media() {
        assert_eq!(TimelineViewport::min_len_ms(3), 1);
        assert_eq!(TimelineViewport::min_len_ms(800), 50);
        assert_eq!(TimelineViewport::min_len_ms(8_000), 500);
        assert_eq!(TimelineViewport::min_len_ms(100_000), 500);

        let mut empty = TimelineViewport::default();
        assert_eq!(empty.resolved_span(0).len, 30_000);
        assert!(!empty.can_zoom_in(0));
        assert!(!empty.can_zoom_out(0));
        assert!(!empty.zoom_around(0.5, 0.5, 0));

        let mut tiny = TimelineViewport::default();
        let mut steps = 0;
        while tiny.can_zoom_in(3) {
            assert!(tiny.zoom_step(true, 2, 3));
            steps += 1;
            assert!(steps < 10, "3ms 片段应能收敛到 1ms");
        }
        assert_eq!(tiny.resolved_span(3).len, 1);
        assert!(!tiny.can_zoom_in(3));
        assert!(tiny.can_zoom_out(3));
        while tiny.can_zoom_out(3) {
            assert!(tiny.zoom_step(false, 2, 3));
        }
        assert_eq!(tiny.resolved_span(3).len, 3);
        assert!(!tiny.can_zoom_out(3));

        let mut short = TimelineViewport::default();
        assert_eq!(short.resolved_span(8_000).len, 8_000);
        assert!(!short.can_zoom_out(8_000));
        assert!(short.zoom_step(true, 5_000, 8_000));
        // 播放头在右端 1.0 处（5000ms）：缩短视口时锚点仍钉在右端，
        // 即新视口 [2500, 6500]，不是把右端贴到媒体末尾。
        assert_eq!(
            short.resolved_span(8_000),
            TimelineSpan {
                from: 2_500,
                len: 4_000
            }
        );

        let mut long = TimelineViewport::default();
        assert_eq!(long.resolved_span(100_000).len, 30_000);
        assert!(long.can_zoom_in(100_000) && long.can_zoom_out(100_000));
        assert!(!long.zoom_around(0.5, f64::NAN, 100_000));
        assert!(!long.zoom_around(0.5, 0.0, 100_000));
        assert!(long.zoom_around(0.5, 4.0, 100_000));
        assert_eq!(long.resolved_span(100_000).len, 100_000);
        assert!(!long.can_zoom_out(100_000));
    }

    #[test]
    fn pan_is_clamped_and_independent_of_the_playhead() {
        let mut viewport = TimelineViewport::default();
        let duration = 100_000;
        let playhead = 50_000;
        assert!(viewport.zoom_step(true, playhead, duration));
        let before = viewport.resolved_span(duration);
        assert_eq!(before.fraction(playhead), 1.);
        assert!(viewport.pan_by_ms(-5_000, duration));
        let after = viewport.resolved_span(duration);
        assert_eq!(after.from, before.from.saturating_sub(5_000));
        assert_eq!(after.len, before.len);
        assert!(after.fraction(playhead) > 0.5, "向左平移后播放头应偏右");

        assert!(viewport.pan_by_ms(i64::MAX, duration));
        let span = viewport.resolved_span(duration);
        assert_eq!(span.from, duration - span.len, "右移应夹到末尾");
        assert!(!viewport.pan_by_ms(1, duration), "已到边界应无变化");

        assert!(viewport.pan_to_start_ms(1_000, duration));
        assert_eq!(viewport.resolved_span(duration).from, 1_000);
        assert!(!viewport.pan_to_start_ms(1_000, duration));
        assert!(!viewport.pan_by_ms(1, 0));
    }

    #[test]
    fn follow_playhead_page_turn_centers_on_discrete_seek_and_respects_toggle() {
        let mut viewport = TimelineViewport::default();
        let duration = 100_000;
        assert!(viewport.zoom_step(true, 10_000, duration));
        assert_eq!(viewport.resolved_span(duration).len, 15_000);

        assert!(!viewport.ensure_playhead_visible(10_000, duration, false));
        assert_eq!(viewport.resolved_span(duration).from, 5_000);

        assert!(!viewport.ensure_playhead_visible(10_000, duration, false));
        assert!(viewport.ensure_playhead_visible(40_000, duration, false));
        let span = viewport.resolved_span(duration);
        assert!(span.contains(40_000));
        assert!((span.fraction(40_000) - 0.5).abs() <= 1.0 / span.len as f32);

        let before_page = viewport.resolved_span(duration);
        assert!(!viewport.ensure_playhead_visible(41_000, duration, true));
        assert_eq!(viewport.resolved_span(duration), before_page);
        assert!(viewport.ensure_playhead_visible(50_000, duration, true));
        let after_page = viewport.resolved_span(duration);
        assert!(after_page.from > before_page.from && after_page.contains(50_000));

        viewport.follow_playhead = false;
        assert!(!viewport.ensure_playhead_visible(95_000, duration, false));
        assert!(!viewport.ensure_playhead_visible(95_000, duration, true));
        assert_eq!(viewport.resolved_span(duration), after_page);
    }

    #[test]
    fn visible_cue_fast_path_matches_bruteforce_over_two_thousand_cues() {
        let cues: Vec<_> = (0..2_000).map(|i| cue(i * 50, i * 50 + 40)).collect();
        assert!(monotonic(&cues));
        for (from, len) in [
            (0, 1),
            (0, 30_000),
            (99_950, 30_000),
            (1_000, 500),
            (100_000, 10_000),
            (19_999, 1),
        ] {
            let span = TimelineSpan { from, len };
            let expected: Vec<usize> = cues
                .iter()
                .enumerate()
                .filter_map(|(ix, c)| {
                    (c.end_ms > span.from && c.start_ms < span.end()).then_some(ix)
                })
                .collect();
            let actual: Vec<usize> = visible_cue_indices(&cues, span, true).into_iter().collect();
            assert_eq!(actual, expected, "span={from}+{len}");
        }
    }

    #[test]
    fn visible_cue_fallback_is_lossless_for_straddling_and_unsorted_cues() {
        let cues = vec![
            cue(950, 1_050),
            cue(0, 100),
            cue(2_000, 2_100),
            cue(0, 0),
            cue(1_010, 1_020),
        ];
        assert!(!monotonic(&cues));
        let span = TimelineSpan {
            from: 1_000,
            len: 100,
        };
        let expected: Vec<usize> = cues
            .iter()
            .enumerate()
            .filter_map(|(ix, c)| (c.end_ms > span.from && c.start_ms < span.end()).then_some(ix))
            .collect();
        assert_eq!(expected, vec![0, 4]);
        let actual: Vec<usize> = visible_cue_indices(&cues, span, false)
            .into_iter()
            .collect();
        assert_eq!(actual, expected, "乱序交叠条目走线性路径也不漏");
    }
}

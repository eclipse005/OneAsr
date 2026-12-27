pub(super) const CUT_POINT_TOLERANCE_SEC: f64 = 0.100;

/// 每个文件自己的停顿节奏：从 VAD 间隙（不足 8 个时回退到词间 gap）的 p90 推出来。
/// `pause_break` 是一口气的边界，`pause_strong` 是强停顿——即使一侧很短也要切。
#[derive(Debug, Clone, Copy)]
pub(super) struct RhythmConfig {
    pub pause_break: f64,
    pub pause_strong: f64,
}

impl Default for RhythmConfig {
    fn default() -> Self {
        Self {
            pause_break: 0.65,
            pause_strong: 1.15,
        }
    }
}

impl RhythmConfig {
    pub(super) fn from_gaps(vad: &[(f64, f64)], words: &[super::WordTokenDto]) -> Self {
        let mut sorted = vad.to_vec();
        sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut gaps: Vec<f64> = sorted
            .windows(2)
            .map(|pair| pair[1].0 - pair[0].1)
            .filter(|gap| *gap > 0.05)
            .collect();
        if gaps.len() < 8 {
            gaps = words
                .windows(2)
                .map(|pair| pair[1].start - pair[0].end)
                .filter(|gap| gap.is_finite() && *gap > 0.05)
                .collect();
        }
        if gaps.len() < 8 {
            return Self::default();
        }
        gaps.sort_by(|a, b| a.total_cmp(b));
        let p90 = gaps[(gaps.len() * 9 / 10).min(gaps.len() - 1)];
        Self {
            pause_break: (p90 * 1.15).clamp(0.58, 0.85),
            pause_strong: (p90 * 1.6).clamp(1.15, 1.35),
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct SpeechSegmentIndex {
    segments: Vec<(f64, f64)>,
}

impl SpeechSegmentIndex {
    pub(super) fn new(mut segments: Vec<(f64, f64)>) -> Self {
        segments.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        Self { segments }
    }

    pub(super) fn crosses_silence(&self, left_end_sec: f64, right_start_sec: f64) -> bool {
        if self.segments.len() < 2 {
            return false;
        }
        self.gap_index_at((left_end_sec + right_start_sec) / 2.0)
            .is_some()
    }

    pub(super) fn has_multi_segments(&self) -> bool {
        self.segments.len() >= 2
    }

    pub(super) fn silence_duration_sec(&self, left_end_sec: f64, right_start_sec: f64) -> f64 {
        let Some(i) = self.gap_index_at((left_end_sec + right_start_sec) / 2.0) else {
            return 0.0;
        };
        (self.segments[i + 1].0 - self.segments[i].1).max(0.0)
    }

    /// 累加 `[left_end_sec, right_start_sec]` 区间内实际落入 VAD 静音空隙的时长。
    /// 相比仅看单中点的 `crosses_silence`，能准确量出偏心/多段空隙的真实静音。
    pub(super) fn silence_overlap_sec(&self, left_end_sec: f64, right_start_sec: f64) -> f64 {
        if self.segments.len() < 2 || right_start_sec <= left_end_sec {
            return 0.0;
        }
        let gap_count = self.segments.len() - 1;
        let first = self
            .segments
            .partition_point(|seg| seg.0 <= left_end_sec)
            .saturating_sub(1)
            .min(gap_count);
        let mut total = 0.0;
        for i in first..gap_count {
            let gap_start = self.segments[i].1;
            let gap_end = self.segments[i + 1].0;
            if gap_start >= right_start_sec {
                break;
            }
            let lo = gap_start.max(left_end_sec);
            let hi = gap_end.min(right_start_sec);
            if hi > lo {
                total += hi - lo;
            }
        }
        total
    }

    fn gap_index_at(&self, cut: f64) -> Option<usize> {
        let gap_count = self.segments.len() - 1;
        let mut lo = 0usize;
        let mut hi = gap_count;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;

            if self.segments[mid + 1].0 + CUT_POINT_TOLERANCE_SEC < cut {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }

        (lo < gap_count && self.segments[lo].1 - CUT_POINT_TOLERANCE_SEC <= cut).then_some(lo)
    }
}

pub(super) fn vad_strength(silence_sec: f64) -> f64 {
    const ANCHORS: [(f64, f64); 6] = [
        (0.0, 0.0),
        (0.3, 0.0),
        (0.5, 0.25),
        (0.8, 0.55),
        (1.2, 0.85),
        (2.0, 1.0),
    ];
    if silence_sec <= 0.3 {
        return 0.0;
    }
    if silence_sec >= 2.0 {
        return 1.0;
    }

    for window in ANCHORS.windows(2) {
        let (lo_s, lo_v) = window[0];
        let (hi_s, hi_v) = window[1];
        if silence_sec >= lo_s && silence_sec <= hi_s {
            if (hi_s - lo_s).abs() < f64::EPSILON {
                return hi_v;
            }
            let t = (silence_sec - lo_s) / (hi_s - lo_s);
            return lo_v + t * (hi_v - lo_v);
        }
    }
    1.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn idx() -> SpeechSegmentIndex {
        SpeechSegmentIndex::new(vec![(0.0, 2.0), (3.0, 5.0), (6.0, 8.0)])
    }

    #[test]
    fn cut_at_silence_midpoint_crosses() {
        let i = idx();

        assert!(i.crosses_silence(2.2, 2.8));
    }

    #[test]
    fn cut_inside_a_speech_segment_does_not_cross() {
        let i = idx();

        assert!(!i.crosses_silence(3.5, 4.0));
    }

    #[test]
    fn cut_within_tolerance_of_silence_edge_crosses() {
        let i = idx();

        assert!(i.crosses_silence(2.18, 1.92));
    }

    #[test]
    fn cut_beyond_tolerance_does_not_cross() {
        let i = idx();

        assert!(!i.crosses_silence(1.9, 1.8));
    }

    #[test]
    fn empty_segments_never_cross() {
        let i = SpeechSegmentIndex::new(vec![]);
        assert!(!i.crosses_silence(1.0, 5.0));
    }

    #[test]
    fn single_segment_never_cross() {
        let i = SpeechSegmentIndex::new(vec![(0.0, 10.0)]);
        assert!(!i.crosses_silence(3.0, 4.0));
    }

    #[test]
    fn second_gap_also_detected() {
        let i = idx();

        assert!(i.crosses_silence(5.1, 5.9));
    }

    #[test]
    fn silence_duration_returns_gap_width() {
        let i = SpeechSegmentIndex::new(vec![(0.0, 1.0), (2.5, 4.0)]);

        assert_eq!(i.silence_duration_sec(1.2, 2.3), 1.5);
    }

    #[test]
    fn silence_duration_zero_when_not_crossing() {
        let i = idx();

        assert_eq!(i.silence_duration_sec(3.5, 4.0), 0.0);
    }

    #[test]
    fn vad_strength_curve_anchors() {
        assert_eq!(vad_strength(0.0), 0.0);
        assert_eq!(vad_strength(0.2), 0.0);
        assert_eq!(vad_strength(0.3), 0.0);

        assert!((vad_strength(0.5) - 0.25).abs() < 1e-9);
        assert!((vad_strength(0.8) - 0.55).abs() < 1e-9);
        assert!((vad_strength(1.2) - 0.85).abs() < 1e-9);

        assert_eq!(vad_strength(2.0), 1.0);
        assert_eq!(vad_strength(5.0), 1.0);
    }

    #[test]
    fn vad_strength_monotonic_non_decreasing() {
        let mut prev = 0.0;
        let mut t = 0.0;
        while t <= 3.0 {
            let s = vad_strength(t);
            assert!(
                s >= prev - 1e-9,
                "strength decreased at t={t}: {s} < {prev}"
            );
            prev = s;
            t += 0.05;
        }
    }
}

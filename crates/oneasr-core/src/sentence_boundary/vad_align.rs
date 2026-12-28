pub(super) const CUT_POINT_TOLERANCE_SEC: f64 = 0.100;
const CUT_POINT_TOLERANCE_MS: i128 = 100;

/// R3 语音区间并集预处理（全整数毫秒）：
/// 排除非有限端点 -> 就近取整到整数毫秒 -> 丢弃空段和反向段 -> 按起点排序并求并集
/// （仅合并重叠或首尾接触，绝不以 100 ms 容差填平真实短静音）。
pub(super) fn preprocess_vad_speech_ms(raw_segments: &[(f64, f64)]) -> Vec<(i64, i64)> {
    let mut valid: Vec<(i64, i64)> = raw_segments
        .iter()
        .filter_map(|&(s, e)| {
            if !s.is_finite() || !e.is_finite() {
                return None;
            }
            let s_ms = (s * 1000.0).round() as i64;
            let e_ms = (e * 1000.0).round() as i64;
            (e_ms > s_ms).then_some((s_ms, e_ms))
        })
        .collect();
    if valid.is_empty() {
        return Vec::new();
    }
    valid.sort_unstable();
    let mut merged: Vec<(i64, i64)> = Vec::with_capacity(valid.len());
    merged.push(valid[0]);
    for (s, e) in valid.into_iter().skip(1) {
        let last = merged.last_mut().expect("non-empty merged");
        if s <= last.1 {
            if e > last.1 {
                last.1 = e;
            }
        } else {
            merged.push((s, e));
        }
    }
    merged
}

/// 将 R3 并集后的整数毫秒语音段转换为秒，供 P1 下 `SpeechSegmentIndex` 与节奏统计共用。
pub(super) fn speech_segments_union_sec(raw_segments: &[(f64, f64)]) -> Vec<(f64, f64)> {
    preprocess_vad_speech_ms(raw_segments)
        .into_iter()
        .map(|(s, e)| ((s as f64) / 1000.0, (e as f64) / 1000.0))
        .collect()
}

/// 从 R3 并集后的语音段提取正时长静音空隙（全整数毫秒）。
#[cfg(test)]
pub(super) fn preprocess_vad_silences_ms(raw_segments: &[(f64, f64)]) -> Vec<(i64, i64)> {
    preprocess_vad_speech_ms(raw_segments)
        .windows(2)
        .filter_map(|w| (w[0].1 < w[1].0).then_some((w[0].1, w[1].0)))
        .collect()
}

/// F1 归属后的单个词间边界证据（全整数毫秒）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct OwnedBoundarySilence {
    pub valid: bool,
    pub left_end_ms: i64,
    pub right_start_ms: i64,
    pub gap_ms: i64,
    pub full_ms: i64,
    pub peak_ms: i64,
    pub sum_ms: i64,
    pub owned_count: usize,
}

impl OwnedBoundarySilence {
    #[inline]
    pub(super) fn pause_ms(self) -> i64 {
        self.gap_ms.max(self.full_ms)
    }

    #[inline]
    pub(super) fn pause_sec(self) -> f64 {
        if !self.valid {
            return 0.0;
        }
        (self.pause_ms() as f64) / 1000.0
    }
}

/// F1 唯一归属结果：每段正时长静音最多归属一个边界，允许无归属，同一边界可获得多段。
#[derive(Debug, Clone, Default)]
pub(super) struct SilenceOwnership {
    #[cfg_attr(not(test), allow(dead_code))]
    pub silences_ms: Vec<(i64, i64)>,
    #[cfg_attr(not(test), allow(dead_code))]
    pub owners: Vec<Option<usize>>,
    pub by_boundary: Vec<OwnedBoundarySilence>,
    #[cfg_attr(not(test), allow(dead_code))]
    pub overlap_owned_count: usize,
    #[cfg_attr(not(test), allow(dead_code))]
    pub tol_only_count: usize,
    #[cfg_attr(not(test), allow(dead_code))]
    pub orphan_count: usize,
}

impl SilenceOwnership {
    pub(super) fn compute(words: &[super::WordTokenDto], raw_segments: &[(f64, f64)]) -> Self {
        let silences_ms: Vec<(i64, i64)> = preprocess_vad_speech_ms(raw_segments)
            .windows(2)
            .filter_map(|w| (w[0].1 < w[1].0).then_some((w[0].1, w[1].0)))
            .collect();
        let boundary_count = words.len().saturating_sub(1);
        let mut by_boundary: Vec<OwnedBoundarySilence> = Vec::with_capacity(boundary_count);
        for i in 0..boundary_count {
            let le_f = words[i].end;
            let rs_f = words[i + 1].start;
            if le_f.is_finite() && rs_f.is_finite() {
                let le = (le_f * 1000.0).round() as i64;
                let rs = (rs_f * 1000.0).round() as i64;
                by_boundary.push(OwnedBoundarySilence {
                    valid: true,
                    left_end_ms: le,
                    right_start_ms: rs,
                    gap_ms: (rs - le).max(0),
                    ..OwnedBoundarySilence::default()
                });
            } else {
                by_boundary.push(OwnedBoundarySilence::default());
            }
        }

        let mut owners = vec![None; silences_ms.len()];
        let mut overlap_owned_count = 0usize;
        let mut tol_only_count = 0usize;
        let mut orphan_count = 0usize;

        let valid_boundaries: Vec<usize> = (0..boundary_count)
            .filter(|&i| by_boundary[i].valid)
            .collect();
        // R20 #1: 二分剪枝要求同时满足 (1) 不存在反向/重叠词界 (le <= rs) 且 (2) le 单调不减；
        // 否则直接回退全扫，避免重叠词导致选错、漏选或 lo > hi 切片越界崩溃。
        let can_prune = valid_boundaries
            .iter()
            .all(|&bi| by_boundary[bi].left_end_ms <= by_boundary[bi].right_start_ms)
            && valid_boundaries
                .windows(2)
                .all(|w| by_boundary[w[0]].left_end_ms <= by_boundary[w[1]].left_end_ms);
        let mut max_rs_prefix: Vec<i64> = Vec::new();
        if can_prune {
            max_rs_prefix.reserve(valid_boundaries.len());
            let mut cur_max = i64::MIN;
            for &bi in &valid_boundaries {
                cur_max = cur_max.max(by_boundary[bi].right_start_ms);
                max_rs_prefix.push(cur_max);
            }
        }

        for (k, &(sk, ek)) in silences_ms.iter().enumerate() {
            let sk128 = i128::from(sk);
            let ek128 = i128::from(ek);
            let mid2_lo = 2 * sk128 - 2 * CUT_POINT_TOLERANCE_MS;
            let mid2_hi = 2 * ek128 + 2 * CUT_POINT_TOLERANCE_MS;
            let sil_mid2 = sk128 + ek128;

            let slice: &[usize] = if can_prune && !valid_boundaries.is_empty() {
                let hi = valid_boundaries
                    .partition_point(|&bi| i128::from(by_boundary[bi].left_end_ms) <= ek128 + 200)
                    .saturating_add(2)
                    .min(valid_boundaries.len());
                let lo = max_rs_prefix
                    .partition_point(|&mrs| i128::from(mrs) < sk128 - 200)
                    .saturating_sub(2);
                if lo >= hi {
                    &[]
                } else {
                    &valid_boundaries[lo..hi]
                }
            } else {
                &valid_boundaries
            };

            #[derive(Clone, Copy)]
            struct BestOwner {
                key: (i128, i128, i128, i128),
                boundary_idx: usize,
                ov_ms: i64,
            }
            let mut best: Option<BestOwner> = None;
            for &bi in slice {
                let b = by_boundary[bi];
                let le128 = i128::from(b.left_end_ms);
                let rs128 = i128::from(b.right_start_ms);
                let ov = (rs128.min(ek128) - le128.max(sk128)).max(0);
                let b_mid2 = le128 + rs128;
                if ov > 0 || (mid2_lo <= b_mid2 && b_mid2 <= mid2_hi) {
                    let dist2 = (b_mid2 - sil_mid2).abs();
                    let key = (ov, i128::from(b.gap_ms), -dist2, -(bi as i128));
                    if best.is_none_or(|cur| key > cur.key) {
                        best = Some(BestOwner {
                            key,
                            boundary_idx: bi,
                            ov_ms: ov as i64,
                        });
                    }
                }
            }

            match best {
                None => orphan_count += 1,
                Some(winner) => {
                    let bi = winner.boundary_idx;
                    let ov_ms = winner.ov_ms;
                    owners[k] = Some(bi);
                    if ov_ms > 0 {
                        overlap_owned_count += 1;
                    } else {
                        tol_only_count += 1;
                    }
                    let slot = &mut by_boundary[bi];
                    let dur_ms = ek - sk;
                    if dur_ms > slot.full_ms {
                        slot.full_ms = dur_ms;
                    }
                    if ov_ms > slot.peak_ms {
                        slot.peak_ms = ov_ms;
                    }
                    slot.sum_ms += ov_ms;
                    slot.owned_count += 1;
                }
            }
        }

        Self {
            silences_ms,
            owners,
            by_boundary,
            overlap_owned_count,
            tol_only_count,
            orphan_count,
        }
    }

    #[inline]
    pub(super) fn pause_sec(&self, boundary_idx: usize) -> f64 {
        self.by_boundary
            .get(boundary_idx)
            .copied()
            .map(OwnedBoundarySilence::pause_sec)
            .unwrap_or(0.0)
    }
}

/// P3 局部对数停顿节奏场参数（F3，`beta = 0`；F4-v2 平滑门控 `softplus`）。
/// 数值为脱离素材的通用初值：`T_floor/T_ramp` 取 R2/R3 候选区间中值，`alpha` 沿用既有 `PAUSE_INSIDE_WEIGHT = 3.0`。
pub(super) const P3_LOCAL_POS_WINDOW: usize = 24;
pub(super) const P3_SHRINK_KAPPA: f64 = 8.0;
pub(super) const P3_MIN_GLOBAL_POS: usize = 8;
pub(super) const P3_SCALE_FLOOR: f64 = 0.35;
pub(super) const P3_WORD_FALLBACK_MEDIAN_SEC: f64 = 0.25;
pub(super) const P3_VAD_FALLBACK_MEDIAN_SEC: f64 = 0.35;
pub(super) const P3_FALLBACK_SCALE: f64 = 0.65;
pub(super) const P3_T_FLOOR_SEC: f64 = 0.250;
pub(super) const P3_T_RAMP_SEC: f64 = 0.100;
pub(super) const P3_Z0: f64 = 0.0;
pub(super) const P3_ALPHA: f64 = 3.0;
const MAD_NORMAL_SCALE: f64 = 1.4826;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct BoundaryRhythmEvidence {
    pub z_word: Option<f64>,
    pub z_vad: Option<f64>,
    pub reward_word: f64,
    pub reward_vad: f64,
    pub pause_reward: f64,
}

#[derive(Debug, Clone, Default)]
pub(super) struct LocalRhythmField {
    pub by_boundary: Vec<BoundaryRhythmEvidence>,
}

#[inline]
pub(super) fn smoothstep_gate(pause_sec: f64, t_floor: f64, t_ramp: f64) -> f64 {
    if !pause_sec.is_finite() || pause_sec <= t_floor {
        return 0.0;
    }
    if t_ramp <= 0.0 || pause_sec >= t_floor + t_ramp {
        return 1.0;
    }
    let u = ((pause_sec - t_floor) / t_ramp).clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

#[inline]
pub(super) fn softplus(x: f64) -> f64 {
    x.max(0.0) + (-x.abs()).exp().ln_1p()
}

#[inline]
pub(super) fn f4_v2_pause_reward(
    pause_sec: f64,
    z: f64,
    confidence: f64,
    t_floor: f64,
    t_ramp: f64,
    z0: f64,
    alpha: f64,
) -> f64 {
    if !pause_sec.is_finite() || !z.is_finite() || !confidence.is_finite() || confidence <= 0.0 {
        return 0.0;
    }
    let g = smoothstep_gate(pause_sec, t_floor, t_ramp);
    if g <= 0.0 {
        return 0.0;
    }
    alpha * confidence * g * softplus(z - z0)
}

fn median_in_place(buf: &mut [f64]) -> f64 {
    let n = buf.len();
    debug_assert!(n > 0);
    let mid = n / 2;
    let (_, mid_val, _) = buf.select_nth_unstable_by(mid, |a, b| a.total_cmp(b));
    let hi = *mid_val;
    if n % 2 == 1 {
        hi
    } else {
        let lo = buf[..mid].iter().copied().fold(f64::NEG_INFINITY, f64::max);
        0.5 * (lo + hi)
    }
}

fn median_and_mad(values: &[f64]) -> Option<(f64, f64)> {
    if values.is_empty() {
        return None;
    }
    let mut tmp: Vec<f64> = values.to_vec();
    let m = median_in_place(&mut tmp);
    for v in &mut tmp {
        *v = (*v - m).abs();
    }
    let mad = median_in_place(&mut tmp);
    Some((m, MAD_NORMAL_SCALE * mad))
}

fn shrink_side_z(x: f64, local_vals: &[f64], global_m: f64, global_s: f64) -> Option<f64> {
    let n_eff = local_vals.len();
    if n_eff == 0 {
        return None;
    }
    let (m_l, s_l) = median_and_mad(local_vals)?;
    let w = (n_eff as f64) / ((n_eff as f64) + P3_SHRINK_KAPPA);
    let m_hat = w * m_l + (1.0 - w) * global_m;
    let s_hat = (w * s_l + (1.0 - w) * global_s).max(P3_SCALE_FLOOR);
    Some((x - m_hat) / s_hat)
}

/// 每个位置返回去掉该项后的中位数。只需找出原序列中央的两到三个值，
/// 删除一项最多让中位数的秩移动一位。输入为有限的对数或绝对偏差。
fn medians_excluding_each(values: &[f64]) -> Vec<f64> {
    let n = values.len();
    debug_assert!(n >= 2);
    let mut tmp = values.to_vec();
    let (left, middle, right) = tmp.select_nth_unstable_by(n / 2, f64::total_cmp);
    let mid = *middle;
    let lo = left.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if n.is_multiple_of(2) {
        return values
            .iter()
            .map(|&x| if x <= lo { mid } else { lo })
            .collect();
    }
    let hi = right.iter().copied().fold(f64::INFINITY, f64::min);
    values
        .iter()
        .map(|&x| {
            if x < mid {
                0.5 * (mid + hi)
            } else if x > mid {
                0.5 * (lo + mid)
            } else {
                0.5 * (lo + hi)
            }
        })
        .collect()
}

/// 按来源计算排除当前正样本的全局位置与尺度。去掉一项后至多有三种中心，
/// 同一中心的各位置共享一轮绝对偏差选择，避免按边界反复扫描全文件。
fn global_priors_excluding_each(logs: &[f64], fallback_median_sec: f64) -> Vec<(f64, f64)> {
    if logs.len() <= P3_MIN_GLOBAL_POS {
        return vec![(fallback_median_sec.ln(), P3_FALLBACK_SCALE); logs.len()];
    }
    let centers = medians_excluding_each(logs);
    let mut distinct = Vec::with_capacity(3);
    for &center in &centers {
        if !distinct.contains(&center) {
            distinct.push(center);
        }
    }
    debug_assert!(distinct.len() <= 3);
    let mut priors = vec![(0.0, 0.0); logs.len()];
    for center in distinct {
        let deviations: Vec<_> = logs.iter().map(|&x| (x - center).abs()).collect();
        let mads = medians_excluding_each(&deviations);
        for (i, &m) in centers.iter().enumerate() {
            if m == center {
                priors[i] = (m, (MAD_NORMAL_SCALE * mads[i]).max(P3_SCALE_FLOOR));
            }
        }
    }
    priors
}

/// F3：为单一正停顿来源（词间 gap 或 F1 归属 VAD 静音）计算每个边界的局部 z 分数。
/// 左右窗口分别取最近 `<= P3_LOCAL_POS_WINDOW` 个严格正样本，绝不包含待判断边界自身。
fn compute_source_z_scores(
    samples_ms: &[i64],
    valid: &[bool],
    fallback_median_sec: f64,
) -> Vec<Option<f64>> {
    let n = samples_ms.len();
    let mut out = vec![None; n];
    let pos_indices: Vec<usize> = (0..n).filter(|&i| valid[i] && samples_ms[i] > 0).collect();
    if pos_indices.is_empty() {
        return out;
    }
    let pos_logs: Vec<f64> = pos_indices
        .iter()
        .map(|&i| ((samples_ms[i] as f64) / 1000.0).ln())
        .collect();
    let priors = global_priors_excluding_each(&pos_logs, fallback_median_sec);

    for (pos_idx, (&bi, &x_i)) in pos_indices.iter().zip(&pos_logs).enumerate() {
        let (global_m, global_s) = priors[pos_idx];
        let left_lo = pos_idx.saturating_sub(P3_LOCAL_POS_WINDOW);
        let left_vals = &pos_logs[left_lo..pos_idx];
        let right_lo = pos_idx + 1;
        let right_hi = (right_lo + P3_LOCAL_POS_WINDOW).min(pos_logs.len());
        let right_vals = &pos_logs[right_lo..right_hi];

        let z_l = shrink_side_z(x_i, left_vals, global_m, global_s);
        let z_r = shrink_side_z(x_i, right_vals, global_m, global_s);
        let z = match (z_l, z_r) {
            (Some(l), Some(r)) => 0.5 * (l + r),
            (Some(l), None) => l,
            (None, Some(r)) => r,
            (None, None) => (x_i - global_m) / global_s,
        };
        out[bi] = Some(z);
    }
    out
}

impl LocalRhythmField {
    /// 从输入的 `SilenceOwnership` 一次性构建节奏场（不读取或依赖任何切点结果）。
    pub(super) fn from_ownership(ownership: &SilenceOwnership) -> Self {
        let n = ownership.by_boundary.len();
        let valid: Vec<bool> = ownership.by_boundary.iter().map(|b| b.valid).collect();
        let word_gaps_ms: Vec<i64> = ownership.by_boundary.iter().map(|b| b.gap_ms).collect();
        let vad_full_ms: Vec<i64> = ownership.by_boundary.iter().map(|b| b.full_ms).collect();

        let z_words = compute_source_z_scores(&word_gaps_ms, &valid, P3_WORD_FALLBACK_MEDIAN_SEC);
        let z_vads = compute_source_z_scores(&vad_full_ms, &valid, P3_VAD_FALLBACK_MEDIAN_SEC);

        let mut by_boundary = Vec::with_capacity(n);
        for i in 0..n {
            if !valid[i] {
                by_boundary.push(BoundaryRhythmEvidence::default());
                continue;
            }
            let reward_word = z_words[i]
                .map(|z| {
                    f4_v2_pause_reward(
                        (word_gaps_ms[i] as f64) / 1000.0,
                        z,
                        1.0,
                        P3_T_FLOOR_SEC,
                        P3_T_RAMP_SEC,
                        P3_Z0,
                        P3_ALPHA,
                    )
                })
                .unwrap_or(0.0);
            let reward_vad = z_vads[i]
                .map(|z| {
                    f4_v2_pause_reward(
                        (vad_full_ms[i] as f64) / 1000.0,
                        z,
                        1.0,
                        P3_T_FLOOR_SEC,
                        P3_T_RAMP_SEC,
                        P3_Z0,
                        P3_ALPHA,
                    )
                })
                .unwrap_or(0.0);
            // 同一边界仅取单一最强来源奖励，避免词间 gap 与 VAD 静音双重计分。
            by_boundary.push(BoundaryRhythmEvidence {
                z_word: z_words[i],
                z_vad: z_vads[i],
                reward_word,
                reward_vad,
                pause_reward: reward_word.max(reward_vad),
            });
        }
        Self { by_boundary }
    }

    #[inline]
    pub(super) fn pause_reward(&self, boundary_idx: usize) -> f64 {
        self.by_boundary
            .get(boundary_idx)
            .map(|e| e.pause_reward)
            .unwrap_or(0.0)
    }
}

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

    #[test]
    fn r3_preprocess_unions_overlapping_touching_and_drops_invalid() {
        let raw = vec![
            (f64::NAN, 1.0),
            (2.0, f64::INFINITY),
            (4.0, 3.0),  // 反向段
            (5.0, 5.0),  // 空段
            (0.0, 2.0),  // 含嵌套短段，若不做并集则会误造 [1800, 2050] 假静音
            (1.2, 1.8),  // 嵌套（位于并集终点前）
            (2.05, 3.0), // 50 ms 真实短静音，绝不能被 100 ms 容差填平
            (3.0, 4.0),  // 首尾接触
        ];
        assert_eq!(preprocess_vad_silences_ms(&raw), vec![(2000, 2050)]);
    }

    #[test]
    fn f1_ownership_assigns_silence_once_allows_orphan_and_multi_silence() {
        use super::super::WordTokenDto;
        let words = vec![
            WordTokenDto {
                start: 0.0,
                end: 1.0,
                word: "a".into(),
            },
            WordTokenDto {
                start: 1.01,
                end: 1.5,
                word: "b".into(),
            },
            WordTokenDto {
                start: 4.0,
                end: 4.5,
                word: "c".into(),
            },
            WordTokenDto {
                start: 4.5,
                end: 5.0,
                word: "d".into(),
            },
        ];
        let vad = vec![
            (0.0, 1.005),
            (1.008, 1.2),
            (2.2, 2.5),
            (3.4, 6.0),
            (7.0, 8.0),
        ];
        let own = SilenceOwnership::compute(&words, &vad);
        assert_eq!(own.silences_ms.len(), 4);
        assert_eq!(own.owners, vec![Some(0), Some(1), Some(1), None]);
        assert_eq!(own.overlap_owned_count, 3);
        assert_eq!(own.tol_only_count, 0);
        assert_eq!(own.orphan_count, 1);

        let b1 = own.by_boundary[1];
        assert_eq!(b1.owned_count, 2);
        assert_eq!(b1.full_ms, 1000);
        assert_eq!(b1.peak_ms, 900);
        assert_eq!(b1.sum_ms, 1600);
        assert_eq!(b1.gap_ms, 2500);
    }

    #[test]
    fn f1_ownership_breaks_single_silence_ties_deterministically_by_ov_gap_dist_index() {
        use super::super::WordTokenDto;
        let words = vec![
            WordTokenDto {
                start: 0.0,
                end: 1.0,
                word: "a".into(),
            },
            WordTokenDto {
                start: 1.5,
                end: 1.5,
                word: "b".into(),
            },
            WordTokenDto {
                start: 2.0,
                end: 3.0,
                word: "c".into(),
            },
        ];
        let vad = vec![(0.0, 1.0), (2.0, 3.0)];
        let own = SilenceOwnership::compute(&words, &vad);
        assert_eq!(own.owners, vec![Some(0)]);
        assert_eq!(own.by_boundary[0].peak_ms, 500);
        assert_eq!(own.by_boundary[1].peak_ms, 0);
        assert_eq!(own.by_boundary[1].full_ms, 0);
    }

    #[test]
    fn f1_non_finite_boundaries_are_never_candidates_or_pause_evidence() {
        use super::super::WordTokenDto;
        let words = vec![
            WordTokenDto {
                start: 0.0,
                end: f64::NAN,
                word: "a".into(),
            },
            WordTokenDto {
                start: 3.0,
                end: 4.0,
                word: "b".into(),
            },
        ];
        let vad = vec![(0.0, 1.0), (2.5, 4.0)];
        let own = SilenceOwnership::compute(&words, &vad);
        assert_eq!(own.owners, vec![None]);
        assert_eq!(own.orphan_count, 1);
        assert!(!own.by_boundary[0].valid);
        assert_eq!(own.pause_sec(0), 0.0);
    }

    #[test]
    fn f1_overlapping_words_4_5_6_always_assign_to_index_0() {
        use super::super::WordTokenDto;
        // R20 #1 最小复现：所有词起点、终点均严格递增，但相邻词重叠（le > rs）。
        let vad = vec![(0.0, 1.350), (1.450, 3.000)];
        for n in [4usize, 5, 6] {
            let words: Vec<WordTokenDto> = (0..n)
                .map(|t| WordTokenDto {
                    start: (1000 + 10 * t) as f64 / 1000.0,
                    end: (1800 + 10 * t) as f64 / 1000.0,
                    word: format!("w{t}"),
                })
                .collect();
            let own = SilenceOwnership::compute(&words, &vad);
            assert_eq!(own.owners, vec![Some(0)], "n={n}");
            assert_eq!(own.tol_only_count, 1, "n={n}");
            assert_eq!(own.by_boundary[0].full_ms, 100, "n={n}");
            assert_eq!(own.by_boundary[0].peak_ms, 0, "n={n}");
        }
    }

    #[test]
    fn f1_fast_path_matches_naive_scan_across_edge_cases() {
        use super::super::WordTokenDto;

        fn naive_ownership(
            words: &[WordTokenDto],
            raw_segments: &[(f64, f64)],
        ) -> SilenceOwnership {
            let silences_ms = preprocess_vad_silences_ms(raw_segments);
            let mut by_boundary: Vec<OwnedBoundarySilence> = words
                .windows(2)
                .map(|p| {
                    if p[0].end.is_finite() && p[1].start.is_finite() {
                        let le = (p[0].end * 1000.0).round() as i64;
                        let rs = (p[1].start * 1000.0).round() as i64;
                        OwnedBoundarySilence {
                            valid: true,
                            left_end_ms: le,
                            right_start_ms: rs,
                            gap_ms: (rs - le).max(0),
                            ..OwnedBoundarySilence::default()
                        }
                    } else {
                        OwnedBoundarySilence::default()
                    }
                })
                .collect();
            let mut owners = vec![None; silences_ms.len()];
            let (mut overlap_owned_count, mut tol_only_count, mut orphan_count) = (0, 0, 0);
            type NaiveBest = ((i128, i128, i128, i128), usize, i64);
            for (k, &(sk, ek)) in silences_ms.iter().enumerate() {
                let (sk128, ek128) = (i128::from(sk), i128::from(ek));
                let mut best: Option<NaiveBest> = None;
                for (bi, b) in by_boundary.iter().enumerate() {
                    if !b.valid {
                        continue;
                    }
                    let (le128, rs128) = (i128::from(b.left_end_ms), i128::from(b.right_start_ms));
                    let ov = (rs128.min(ek128) - le128.max(sk128)).max(0);
                    let mid2 = le128 + rs128;
                    if ov > 0 || (2 * sk128 - 200 <= mid2 && mid2 <= 2 * ek128 + 200) {
                        let key = (
                            ov,
                            i128::from(b.gap_ms),
                            -(mid2 - (sk128 + ek128)).abs(),
                            -(bi as i128),
                        );
                        if best.is_none_or(|(bk, _, _)| key > bk) {
                            best = Some((key, bi, ov as i64));
                        }
                    }
                }
                match best {
                    None => orphan_count += 1,
                    Some((_, bi, ov_ms)) => {
                        owners[k] = Some(bi);
                        if ov_ms > 0 {
                            overlap_owned_count += 1;
                        } else {
                            tol_only_count += 1;
                        }
                        let slot = &mut by_boundary[bi];
                        slot.full_ms = slot.full_ms.max(ek - sk);
                        slot.peak_ms = slot.peak_ms.max(ov_ms);
                        slot.sum_ms += ov_ms;
                        slot.owned_count += 1;
                    }
                }
            }
            SilenceOwnership {
                silences_ms,
                owners,
                by_boundary,
                overlap_owned_count,
                tol_only_count,
                orphan_count,
            }
        }

        type F1Case = (Vec<WordTokenDto>, Vec<(f64, f64)>);
        let cases: Vec<F1Case> = vec![
            // 非重叠单调 + 并列 + 孤儿
            (
                vec![
                    WordTokenDto {
                        start: 0.0,
                        end: 1.0,
                        word: "a".into(),
                    },
                    WordTokenDto {
                        start: 1.5,
                        end: 1.5,
                        word: "b".into(),
                    },
                    WordTokenDto {
                        start: 2.0,
                        end: 3.0,
                        word: "c".into(),
                    },
                    WordTokenDto {
                        start: 3.05,
                        end: 3.5,
                        word: "d".into(),
                    },
                ],
                vec![(0.0, 1.0), (2.0, 3.0), (5.0, 6.0)],
            ),
            // 重叠词界
            (
                (0..7)
                    .map(|t| WordTokenDto {
                        start: (1000 + 10 * t) as f64 / 1000.0,
                        end: (1800 + 10 * t) as f64 / 1000.0,
                        word: format!("w{t}"),
                    })
                    .collect(),
                vec![(0.0, 1.35), (1.45, 3.0)],
            ),
            // 乱序 + 非有限端点 + 嵌套 VAD
            (
                vec![
                    WordTokenDto {
                        start: 2.0,
                        end: 2.5,
                        word: "a".into(),
                    },
                    WordTokenDto {
                        start: 1.0,
                        end: 1.2,
                        word: "b".into(),
                    },
                    WordTokenDto {
                        start: f64::NAN,
                        end: 1.8,
                        word: "c".into(),
                    },
                    WordTokenDto {
                        start: 3.0,
                        end: 3.2,
                        word: "d".into(),
                    },
                ],
                vec![(0.0, 4.0), (1.5, 2.0), (4.5, 5.0), (5.0, 4.0)],
            ),
        ];

        for (ci, (words, vad)) in cases.iter().enumerate() {
            let fast = SilenceOwnership::compute(words, vad);
            let slow = naive_ownership(words, vad);
            assert_eq!(fast.owners, slow.owners, "case {ci} owners");
            assert_eq!(fast.by_boundary, slow.by_boundary, "case {ci} by_boundary");
            assert_eq!(
                fast.overlap_owned_count, slow.overlap_owned_count,
                "case {ci}"
            );
            assert_eq!(fast.tol_only_count, slow.tol_only_count, "case {ci}");
            assert_eq!(fast.orphan_count, slow.orphan_count, "case {ci}");
        }
    }

    #[test]
    fn p3_f4_v2_gate_and_reward_properties() {
        assert_eq!(smoothstep_gate(0.0, 0.25, 0.10), 0.0);
        assert_eq!(smoothstep_gate(0.25, 0.25, 0.10), 0.0);
        assert!((smoothstep_gate(0.30, 0.25, 0.10) - 0.5).abs() < 1e-12);
        assert_eq!(smoothstep_gate(0.35, 0.25, 0.10), 1.0);
        assert_eq!(smoothstep_gate(2.0, 0.25, 0.10), 1.0);
        let mut prev = -1.0;
        for ms in 0..=1000 {
            let g = smoothstep_gate((ms as f64) / 1000.0, 0.25, 0.10);
            assert!((0.0..=1.0).contains(&g), "ms={ms} g={g}");
            assert!(g + 1e-12 >= prev, "non-monotonic at ms={ms}: {g} < {prev}");
            prev = g;
        }
        assert_eq!(f4_v2_pause_reward(2.0, 3.0, 0.0, 0.25, 0.10, 0.0, 3.0), 0.0);
        assert_eq!(
            f4_v2_pause_reward(f64::NAN, 3.0, 1.0, 0.25, 0.10, 0.0, 3.0),
            0.0
        );
        let r_lo = f4_v2_pause_reward(1.0, 0.5, 1.0, 0.25, 0.10, 0.0, 3.0);
        let r_hi = f4_v2_pause_reward(1.0, 2.5, 1.0, 0.25, 0.10, 0.0, 3.0);
        assert!(r_hi > r_lo && r_lo > 0.0);
    }

    #[test]
    fn p3_f3_separates_sources_excludes_self_and_never_takes_log_zero() {
        use super::super::WordTokenDto;
        let mut words = Vec::new();
        let mut vad = Vec::new();
        let mut t = 0.0;
        for k in 0..12 {
            let dur = if k == 7 { 0.8 } else { 0.2 };
            words.push(WordTokenDto {
                start: t,
                end: t + dur,
                word: format!("w{k}"),
            });
            vad.push((t, t + dur));
            let gap = if k == 5 {
                5.0
            } else if k == 6 {
                0.0
            } else {
                0.2
            };
            t += dur + gap;
        }
        // 在第 6 个边界放一段仅归属 b6 的独立 VAD 静音（词间 gap = 0，不应进入 word_gap 分布；
        // 静音两端留出距 b5/b7 足够距离，确保 F1 归属 b6）。
        let b6_t = words[6].end;
        vad.retain(|seg| !(seg.0 <= b6_t && seg.1 >= b6_t));
        vad.push((b6_t - 0.55, b6_t - 0.45));
        vad.push((b6_t + 0.45, b6_t + 0.55));
        words[6].start = b6_t - 0.55;
        words.push(WordTokenDto {
            start: f64::NAN,
            end: t + 0.2,
            word: "bad".into(),
        });

        let own = SilenceOwnership::compute(&words, &vad);
        let field = LocalRhythmField::from_ownership(&own);

        let e5 = field.by_boundary[5];
        let e4 = field.by_boundary[4];
        assert!(e5.z_word.is_some_and(|z| z.is_finite() && z > 3.0));
        assert!(e4.z_word.is_some_and(|z| z.is_finite() && z.abs() < 1.0));
        let e6 = field.by_boundary[6];
        assert_eq!(e6.z_word, None);
        assert_eq!(e6.reward_word, 0.0);
        assert!(e6.z_vad.is_some() && e6.reward_vad > 0.0);
        assert_eq!(e6.pause_reward, e6.reward_vad);
        let elast = *field.by_boundary.last().unwrap();
        assert_eq!(elast.z_word, None);
        assert_eq!(elast.z_vad, None);
        assert_eq!(elast.pause_reward, 0.0);

        // 显式检验排除自身（3 个正样本：[200, 5000, 200] ms；全局不足 8 走固定回退）。
        let tiny_words = vec![
            WordTokenDto {
                start: 0.0,
                end: 0.2,
                word: "a".into(),
            },
            WordTokenDto {
                start: 0.4,
                end: 0.6,
                word: "b".into(),
            },
            WordTokenDto {
                start: 5.6,
                end: 5.8,
                word: "c".into(),
            },
            WordTokenDto {
                start: 6.0,
                end: 6.2,
                word: "d".into(),
            },
        ];
        let tiny_own = SilenceOwnership::compute(&tiny_words, &[]);
        let tiny_field = LocalRhythmField::from_ownership(&tiny_own);
        let w = 1.0 / (1.0 + P3_SHRINK_KAPPA);
        let m_hat = w * 0.2_f64.ln() + (1.0 - w) * P3_WORD_FALLBACK_MEDIAN_SEC.ln();
        let s_hat = ((1.0 - w) * P3_FALLBACK_SCALE).max(P3_SCALE_FLOOR);
        let expected_z = (5.0_f64.ln() - m_hat) / s_hat;
        let got_z = tiny_field.by_boundary[1].z_word.expect("z_word present");
        assert!(
            (got_z - expected_z).abs() < 1e-9,
            "self must be excluded from local window: got={got_z} expected={expected_z}"
        );
    }

    #[test]
    fn p3_global_prior_matches_explicit_exclusion() {
        // 对照逐项移除后重新计算的定义，覆盖回退门槛、奇偶、重复值和左右窗口截断。
        let mut seed = 17_u32;
        for n in 1..=79 {
            let gaps: Vec<i64> = (0..n)
                .map(|_| {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    100 * (1 + i64::from((seed >> 16) % 23))
                })
                .collect();
            let xs: Vec<_> = gaps.iter().map(|&g| (g as f64 / 1000.0).ln()).collect();
            for fallback in [P3_WORD_FALLBACK_MEDIAN_SEC, P3_VAD_FALLBACK_MEDIAN_SEC] {
                let got = compute_source_z_scores(&gaps, &vec![true; n], fallback);
                for (i, &x) in xs.iter().enumerate() {
                    let mut other = xs.clone();
                    other.remove(i);
                    let (m, s) = if other.len() < P3_MIN_GLOBAL_POS {
                        (fallback.ln(), P3_FALLBACK_SCALE)
                    } else {
                        let (m, s) = median_and_mad(&other).unwrap();
                        (m, s.max(P3_SCALE_FLOOR))
                    };
                    let l = shrink_side_z(x, &xs[i.saturating_sub(P3_LOCAL_POS_WINDOW)..i], m, s);
                    let r =
                        shrink_side_z(x, &xs[i + 1..(i + 1 + P3_LOCAL_POS_WINDOW).min(n)], m, s);
                    let expected = match (l, r) {
                        (Some(a), Some(b)) => 0.5 * (a + b),
                        (Some(z), None) | (None, Some(z)) => z,
                        (None, None) => (x - m) / s,
                    };
                    assert!(
                        (got[i].unwrap() - expected).abs() < 1e-10,
                        "n={n} i={i} got={:?} expected={expected}",
                        got[i]
                    );
                }
            }
        }
    }

    #[test]
    fn p3_reward_is_monotone_in_one_gap_with_fixed_context() {
        // 只改变待判断项，背景分布、来源与归属均不变。
        for fallback in [P3_WORD_FALLBACK_MEDIAN_SEC, P3_VAD_FALLBACK_MEDIAN_SEC] {
            let mut prev = 0.0;
            for x in (100..=3000).step_by(10) {
                let gaps = [100, 100, 100, 100, 1000, x, 1500, 1500, 1500];
                let z = compute_source_z_scores(&gaps, &[true; 9], fallback)[5].unwrap();
                let reward = f4_v2_pause_reward(
                    x as f64 / 1000.0,
                    z,
                    1.0,
                    P3_T_FLOOR_SEC,
                    P3_T_RAMP_SEC,
                    P3_Z0,
                    P3_ALPHA,
                );
                assert!(reward + 1e-10 >= prev, "x={x} reward={reward} prev={prev}");
                prev = reward;
            }
        }
    }
}

pub type Code = u32;

pub const MASKED: Code = u32::MAX;

const UNSET: u64 = u64::MAX;

#[inline]
fn norm_sim_to_norm_dist(score_cutoff: f64) -> f64 {
    (1.0 - score_cutoff + 0.00001).min(1.0)
}

#[inline]
fn carrying_add(lhs: u64, rhs: u64, carry: bool) -> (u64, bool) {
    let (partial, o1) = lhs.overflowing_add(rhs);
    let (result, o2) = partial.overflowing_add(carry as u64);
    (result, o1 || o2)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScoreAlignment {
    pub score: f64,
    pub src_start: usize,
    pub src_end: usize,
    pub dest_start: usize,
    pub dest_end: usize,
}

impl ScoreAlignment {
    fn zero(len: usize) -> Self {
        Self {
            score: 0.0,
            src_start: 0,
            src_end: len,
            dest_start: 0,
            dest_end: len,
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct PartialRatioScratch {
    scores: Vec<u64>,
    windows: Vec<(usize, usize)>,
    new_windows: Vec<(usize, usize)>,
}

#[derive(Debug, Clone)]
pub struct BlockPattern {
    len: usize,
    num_symbols: usize,

    words: usize,

    masks: Vec<u64>,

    present: Vec<bool>,

    distinct: Vec<(u32, u32)>,
}

impl BlockPattern {
    pub fn new(pattern: &[Code], num_symbols: usize) -> Self {
        let mut sorted: Vec<Code> = pattern
            .iter()
            .copied()
            .filter(|&c| (c as usize) < num_symbols)
            .collect();
        sorted.sort_unstable();
        let mut distinct: Vec<(u32, u32)> = Vec::new();
        for c in sorted {
            match distinct.last_mut() {
                Some(last) if last.0 == c => last.1 += 1,
                _ => distinct.push((c, 1)),
            }
        }
        Self::build(pattern, num_symbols, distinct)
    }

    pub fn masks_only(pattern: &[Code], num_symbols: usize) -> Self {
        Self::build(pattern, num_symbols, Vec::new())
    }

    pub fn empty() -> Self {
        Self {
            len: 0,
            num_symbols: 0,
            words: 0,
            masks: Vec::new(),
            present: Vec::new(),
            distinct: Vec::new(),
        }
    }

    fn build(pattern: &[Code], num_symbols: usize, distinct: Vec<(u32, u32)>) -> Self {
        let len = pattern.len();
        let words = len.div_ceil(64).max(1);
        let mut masks = vec![0u64; num_symbols * words];
        let mut present = vec![false; num_symbols];

        for (i, &c) in pattern.iter().enumerate() {
            let s = c as usize;
            if s >= num_symbols {
                continue;
            }
            masks[s * words + i / 64] |= 1u64 << (i % 64);
            present[s] = true;
        }

        Self {
            len,
            num_symbols,
            words,
            masks,
            present,
            distinct,
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    pub fn contains(&self, ch: Code) -> bool {
        let s = ch as usize;
        s < self.num_symbols && self.present[s]
    }

    pub fn lcs_similarity(&self, text: &[Code]) -> u32 {
        if self.len == 0 || text.is_empty() {
            return 0;
        }
        let ns = self.num_symbols;

        if self.words == 1 {
            let m = &self.masks;
            let mut s = u64::MAX;
            for &ch in text {
                let matches = if (ch as usize) < ns {
                    m[ch as usize]
                } else {
                    0
                };
                let u = s & matches;

                s = s.wrapping_add(u) | s.wrapping_sub(u);
            }
            return (!s).count_ones();
        }

        let mut s = vec![u64::MAX; self.words];
        for &ch in text {
            let mut carry = false;
            let base = if (ch as usize) < ns {
                ch as usize * self.words
            } else {
                usize::MAX
            };
            for (word, sw) in s.iter_mut().enumerate() {
                let matches = if base == usize::MAX {
                    0
                } else {
                    self.masks[base + word]
                };
                let u = *sw & matches;
                let (x, c) = carrying_add(*sw, u, carry);
                carry = c;
                *sw = x | sw.wrapping_sub(u);
            }
        }
        s.iter().map(|x| (!x).count_ones()).sum()
    }

    #[inline]
    pub fn indel_distance(&self, text: &[Code]) -> u64 {
        (self.len + text.len()) as u64 - 2 * self.lcs_similarity(text) as u64
    }

    #[inline]
    pub fn ratio(&self, text: &[Code]) -> f64 {
        let maximum = (self.len + text.len()) as f64;
        if maximum == 0.0 {
            return 100.0;
        }
        (1.0 - (self.indel_distance(text) as f64 / maximum)) * 100.0
    }

    pub fn multiset_overlap(&self, text_counts: &[u32]) -> usize {
        let mut overlap = 0usize;
        for &(sym, cnt) in &self.distinct {
            overlap += text_counts.get(sym as usize).copied().unwrap_or(0).min(cnt) as usize;
        }
        overlap
    }

    #[inline]
    pub fn can_reach_cutoff(
        &self,
        text_len: usize,
        text_counts: &[u32],
        score_cutoff: f64,
    ) -> bool {
        let len1 = self.len.min(text_len) as f64;
        if len1 == 0.0 {
            return true;
        }
        let overlap = self.multiset_overlap(text_counts) as f64;
        let limit = 2.0 * len1 * norm_sim_to_norm_dist(score_cutoff / 100.0);
        len1 - overlap < limit
    }
}

pub fn partial_ratio(s1: &[Code], s2: &[Code], score_cutoff: f64, num_symbols: usize) -> f64 {
    partial_ratio_alignment(s1, s2, score_cutoff, num_symbols).score
}

pub fn partial_ratio_alignment(
    s1: &[Code],
    s2: &[Code],
    score_cutoff: f64,
    num_symbols: usize,
) -> ScoreAlignment {
    let b1 = BlockPattern::new(s1, num_symbols);
    let b2 = BlockPattern::new(s2, num_symbols);
    let mut scratch = PartialRatioScratch::default();
    alignment_text_pattern(s1, &b1, s2, &b2, score_cutoff, &mut scratch)
}

pub fn alignment_text_pattern(
    text: &[Code],
    text_block: &BlockPattern,
    pattern: &[Code],
    pattern_block: &BlockPattern,
    score_cutoff: f64,
    scratch: &mut PartialRatioScratch,
) -> ScoreAlignment {
    if score_cutoff > 100.0 {
        return ScoreAlignment::zero(text.len());
    }
    if text.is_empty() || pattern.is_empty() {
        return ScoreAlignment {
            score: if text.len() == pattern.len() {
                100.0
            } else {
                0.0
            },
            ..ScoreAlignment::zero(text.len())
        };
    }

    let swapped = text.len() > pattern.len();
    let (s1, b1, s2, b2) = if swapped {
        (pattern, pattern_block, text, text_block)
    } else {
        (text, text_block, pattern, pattern_block)
    };

    let mut al = align_oriented(s1, b1, s2, b2, score_cutoff, scratch);
    if swapped {
        std::mem::swap(&mut al.src_start, &mut al.dest_start);
        std::mem::swap(&mut al.src_end, &mut al.dest_end);
    }
    al
}

fn align_oriented(
    s1: &[Code],
    b1: &BlockPattern,
    s2: &[Code],
    b2: &BlockPattern,
    score_cutoff: f64,
    scratch: &mut PartialRatioScratch,
) -> ScoreAlignment {
    let al = partial_ratio_impl(s1, b1, s2, score_cutoff, scratch);

    if al.score != 100.0 && s1.len() == s2.len() {
        let cutoff2 = score_cutoff.max(al.score);
        let mut other = partial_ratio_impl(s2, b2, s1, cutoff2, scratch);
        if other.score > al.score {
            std::mem::swap(&mut other.src_start, &mut other.dest_start);
            std::mem::swap(&mut other.src_end, &mut other.dest_end);
            return other;
        }
    }
    al
}

fn partial_ratio_impl(
    s1: &[Code],
    block: &BlockPattern,
    s2: &[Code],
    score_cutoff: f64,
    scratch: &mut PartialRatioScratch,
) -> ScoreAlignment {
    let len1 = s1.len();
    let len2 = s2.len();
    let mut res = ScoreAlignment::zero(len1);

    let mut cutoff = score_cutoff;

    if len2 > len1 {
        let maximum = len1 * 2;
        let mut cutoff_dist =
            (maximum as f64 * norm_sim_to_norm_dist(score_cutoff / 100.0)).ceil() as u64;
        let mut best_dist = UNSET;

        let n_slots = len2 - len1;
        scratch.scores.clear();
        scratch.scores.resize(n_slots, UNSET);
        scratch.windows.clear();
        scratch.new_windows.clear();
        scratch.windows.push((0, n_slots - 1));

        while !scratch.windows.is_empty() {
            let pending = scratch.windows.len();
            for idx in 0..pending {
                let (first, second) = scratch.windows[idx];

                if scratch.scores[first] == UNSET {
                    let d = block.indel_distance(&s2[first..first + len1]);
                    scratch.scores[first] = d;
                    if d < cutoff_dist {
                        cutoff_dist = d;
                        best_dist = d;
                        res.dest_start = first;
                        res.dest_end = first + len1;
                        if best_dist == 0 {
                            res.score = 100.0;
                            return res;
                        }
                    }
                }

                if scratch.scores[second] == UNSET {
                    let d = block.indel_distance(&s2[second..second + len1]);
                    scratch.scores[second] = d;
                    if d < cutoff_dist {
                        cutoff_dist = d;
                        best_dist = d;
                        res.dest_start = second;
                        res.dest_end = second + len1;
                        if best_dist == 0 {
                            res.score = 100.0;
                            return res;
                        }
                    }
                }

                let cell_diff = second - first;
                if cell_diff == 1 {
                    continue;
                }

                let known_edits = scratch.scores[first].abs_diff(scratch.scores[second]);
                let max_score_improvement = cell_diff
                    .wrapping_sub((known_edits / 2) as usize)
                    .wrapping_div(2)
                    .wrapping_mul(2);
                let min_score = scratch.scores[first]
                    .min(scratch.scores[second])
                    .wrapping_sub(max_score_improvement as u64)
                    as i64;

                if min_score < cutoff_dist as i64 {
                    let center = cell_diff / 2;
                    scratch.new_windows.push((first, first + center));
                    scratch.new_windows.push((first + center, second));
                }
            }
            std::mem::swap(&mut scratch.windows, &mut scratch.new_windows);
            scratch.new_windows.clear();
        }

        let score = (1.0 - (best_dist as f64 / maximum as f64)) * 100.0;
        if score >= cutoff {
            cutoff = score;
            res.score = score;
        }
    }

    for i in 1..len1 {
        let last = s2[i - 1];
        if !block.contains(last) {
            continue;
        }

        let raw = block.ratio(&s2[0..i]);
        let ls = if raw >= cutoff { raw } else { 0.0 };
        if ls > res.score {
            cutoff = ls;
            res.score = ls;
            res.dest_start = 0;
            res.dest_end = i;
            if res.score == 100.0 {
                return res;
            }
        }
    }

    for i in (len2 - len1)..len2 {
        let first = s2[i];
        if !block.contains(first) {
            continue;
        }
        let raw = block.ratio(&s2[i..len2]);
        let ls = if raw >= cutoff { raw } else { 0.0 };
        if ls > res.score {
            cutoff = ls;
            res.score = ls;
            res.dest_start = i;
            res.dest_end = len2;
            if res.score == 100.0 {
                return res;
            }
        }
    }

    res
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hotword::encoder::PhonemeEncoder;

    const NS: usize = 8;

    fn v(xs: &[u32]) -> Vec<Code> {
        xs.to_vec()
    }

    #[test]
    fn bitparallel_lcs_matches_dp() {
        fn dp(a: &[Code], b: &[Code]) -> u32 {
            let mut prev = vec![0u32; b.len() + 1];
            let mut cur = vec![0u32; b.len() + 1];
            for i in 1..=a.len() {
                for j in 1..=b.len() {
                    cur[j] = if a[i - 1] == b[j - 1] {
                        prev[j - 1] + 1
                    } else {
                        prev[j].max(cur[j - 1])
                    };
                }
                std::mem::swap(&mut prev, &mut cur);
                cur.iter_mut().for_each(|x| *x = 0);
            }
            prev[b.len()]
        }

        let mut seed: u64 = 0x2545F491_4F6CDD1D;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..3000 {
            let m = (next() % 40) as usize + 1;
            let n = (next() % 40) as usize + 1;
            let alpha = (next() % 5) as u32 + 1;
            let a: Vec<Code> = (0..m).map(|_| (next() % alpha as u64) as Code).collect();
            let b: Vec<Code> = (0..n).map(|_| (next() % alpha as u64) as Code).collect();
            let bp = BlockPattern::new(&a, alpha as usize);
            assert_eq!(
                bp.lcs_similarity(&b),
                dp(&a, &b),
                "LCS 不一致: a={a:?} b={b:?}"
            );
        }
    }

    #[test]
    fn bitparallel_lcs_multiblock() {
        fn dp(a: &[Code], b: &[Code]) -> u32 {
            let mut prev = vec![0u32; b.len() + 1];
            let mut cur = vec![0u32; b.len() + 1];
            for i in 1..=a.len() {
                for j in 1..=b.len() {
                    cur[j] = if a[i - 1] == b[j - 1] {
                        prev[j - 1] + 1
                    } else {
                        prev[j].max(cur[j - 1])
                    };
                }
                std::mem::swap(&mut prev, &mut cur);
                cur.iter_mut().for_each(|x| *x = 0);
            }
            prev[b.len()]
        }
        let mut seed: u64 = 0x9E3779B97F4A7C15;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..300 {
            let m = (next() % 200) as usize + 60;
            let n = (next() % 150) as usize + 60;
            let alpha = (next() % 6) as u32 + 1;
            let a: Vec<Code> = (0..m).map(|_| (next() % alpha as u64) as Code).collect();
            let b: Vec<Code> = (0..n).map(|_| (next() % alpha as u64) as Code).collect();
            let bp = BlockPattern::new(&a, alpha as usize);
            assert_eq!(bp.lcs_similarity(&b), dp(&a, &b), "多块 LCS 不一致");
        }
    }

    #[test]
    fn contains_covers_all_mask_blocks() {
        const NSY: usize = 4;

        let mut pattern: Vec<Code> = vec![0; 64];
        pattern.push(1);
        pattern.push(2);
        let bp = BlockPattern::new(&pattern, NSY);

        assert!(bp.contains(0), "第 0 块的符号");

        assert!(
            bp.contains(1),
            "只出现在第 1 块（下标 ≥ 64）的符号必须判为出现过"
        );
        assert!(bp.contains(2), "越界编码以外的普通符号");

        assert!(!bp.contains(3), "pattern 里根本没有的符号必须判为没出现");
        assert!(!bp.contains(NSY as Code), "越界编码一律判为没出现");

        let mo = BlockPattern::masks_only(&pattern, NSY);
        assert!(
            mo.contains(1),
            "masks_only 构造的预筛位图同样必须覆盖全部块"
        );
    }

    #[test]
    fn contains_matches_reference_on_multiblock_patterns() {
        let mut seed: u64 = 0x2545_F491_4F6C_DD1E;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let ns = 6usize;
        let mut late_only = 0usize;
        for _ in 0..500 {
            let m = (next() % 136) as usize + 65;
            let alpha = (next() % (ns as u64 - 1)) as u32 + 2;
            let mut a: Vec<Code> = vec![0; 64];
            a.extend((64..m).map(|_| (next() % alpha as u64) as Code));
            let bp = BlockPattern::new(&a, ns);
            let mut reference = vec![false; ns];
            for &c in &a {
                reference[c as usize] = true;
            }
            for (s, &expected) in reference.iter().enumerate() {
                assert_eq!(
                    bp.contains(s as Code),
                    expected,
                    "contains 与参照不一致: 符号 {s}，m={m}，alpha={alpha}"
                );
            }
            late_only += 1;
        }
        assert!(late_only > 0, "样本应全部为跨块 pattern");
    }

    #[test]
    fn semantics_match_rapidfuzz_observed() {
        let al = partial_ratio_alignment(&v(&[0]), &v(&[1, 0, 0, 0]), 0.0, NS);
        assert_eq!(al.score, 100.0);
        assert_eq!((al.dest_start, al.dest_end), (2, 3));

        let al = partial_ratio_alignment(&v(&[0, 0]), &v(&[0, 1, 0]), 0.0, NS);
        assert_eq!(al.score, 200.0 / 3.0);
        assert_eq!((al.dest_start, al.dest_end), (0, 1));

        let al = partial_ratio_alignment(&v(&[1, 1]), &v(&[0, 1, 0]), 0.0, NS);
        assert_eq!(al.score, 50.0);
        assert_eq!((al.dest_start, al.dest_end), (0, 2));

        let a = v(&[1, 2, 3, 4, 5]);
        let b = v(&[5, 1, 2, 0, 9, 3]);
        assert_eq!(
            partial_ratio(&a, &b, 0.0, NS),
            partial_ratio(&b, &a, 0.0, NS)
        );
    }

    #[test]
    fn empty_inputs_follow_cpp() {
        assert_eq!(partial_ratio_alignment(&[], &[], 0.0, NS).score, 100.0);
        assert_eq!(partial_ratio_alignment(&[], &[1], 0.0, NS).score, 0.0);
        assert_eq!(partial_ratio_alignment(&[1], &[], 0.0, NS).score, 0.0);

        assert_eq!(partial_ratio_alignment(&[1], &[1], 101.0, NS).score, 0.0);
    }

    #[test]
    fn below_cutoff_score_is_zero() {
        let hay = v(&[9, 9, 9, 9, 9, 9, 9, 9]);
        let pat = v(&[1, 2, 3, 4]);
        let loose = partial_ratio(&pat, &hay, 0.0, NS);
        let strict = partial_ratio(&pat, &hay, 99.0, NS);
        assert!(loose < 99.0);
        assert_eq!(strict, 0.0, "低于 cutoff 必须归零");
    }

    #[test]
    fn masked_sentinel_never_matches() {
        let hay = v(&[1, 2, MASKED, 3]);
        let al = partial_ratio_alignment(&v(&[1, 3]), &hay, 0.0, NS);
        assert!(al.score < 100.0, "掩码位不应被当作可匹配元素");
    }

    #[test]
    fn precompiled_entry_matches_convenience() {
        let mut enc = PhonemeEncoder::new();
        let codes: Vec<Code> = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l"]
            .iter()
            .map(|s| enc.encode(s))
            .collect();
        let ns = enc.len();
        let mut seed: u64 = 0xDEADBEEF_CAFEF00D;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let mut scratch = PartialRatioScratch::default();
        for _ in 0..500 {
            let pl = (next() % 14) as usize + 1;
            let tl = (next() % 40) as usize + 1;
            let cutoff = [0.0, 40.0, 55.0, 80.0][(next() % 4) as usize];
            let pat: Vec<Code> = (0..pl).map(|_| codes[(next() % 12) as usize]).collect();
            let txt: Vec<Code> = (0..tl).map(|_| codes[(next() % 12) as usize]).collect();

            let expect = partial_ratio_alignment(&txt, &pat, cutoff, ns);
            let tb = BlockPattern::new(&txt, ns);
            let pb = BlockPattern::new(&pat, ns);
            let got = alignment_text_pattern(&txt, &tb, &pat, &pb, cutoff, &mut scratch);
            assert_eq!(
                got, expect,
                "预编译入口与便捷入口不一致 pat={pat:?} txt={txt:?}"
            );
        }
    }

    #[test]
    fn prefilter_never_rejects_a_true_positive() {
        let mut seed: u64 = 0x5DEE_CE66_D000_0001;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let ns = 12usize;
        let mut scratch = PartialRatioScratch::default();
        let mut checked = 0usize;
        for _ in 0..4000 {
            let pl = (next() % 16) as usize + 1;
            let tl = (next() % 50) as usize + 1;
            let cutoff = [30.0, 55.0, 70.0, 85.0][(next() % 4) as usize];
            let pat: Vec<Code> = (0..pl).map(|_| (next() % ns as u64) as Code).collect();
            let txt: Vec<Code> = (0..tl).map(|_| (next() % ns as u64) as Code).collect();

            let pb = BlockPattern::new(&pat, ns);
            let mut counts = vec![0u32; ns];
            for &c in &txt {
                counts[c as usize] += 1;
            }
            let prefilter_says_yes = pb.can_reach_cutoff(txt.len(), &counts, cutoff);

            let tb = BlockPattern::new(&txt, ns);
            let real =
                alignment_text_pattern(&txt, &tb, &pat, &pb, cutoff, &mut scratch).score >= cutoff;

            assert!(
                !real || prefilter_says_yes,
                "预筛误杀：pat={pat:?} txt={txt:?} cutoff={cutoff}"
            );
            if real {
                checked += 1;
            }
        }
        assert!(checked > 50, "样本里应有一定比例的真阳性，实际 {checked}");
    }
}

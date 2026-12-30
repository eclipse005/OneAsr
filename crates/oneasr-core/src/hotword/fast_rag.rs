use std::collections::HashMap;

use rayon::prelude::*;

use crate::hotword::encoder::{Code, EncoderView, PhonemeEncoder};
use crate::hotword::partial_ratio::{
    BlockPattern, MASKED, PartialRatioScratch, ScoreAlignment, alignment_text_pattern,
};
use crate::hotword::phoneme::{Lang, Phoneme};

pub type FastHit = (String, f64, usize);

#[derive(Default)]
struct MatchScratch {
    pr: PartialRatioScratch,

    remaining: Vec<Code>,
}

struct Entry {
    name_idx: usize,
    hw: String,

    start: usize,
    len: usize,

    osa_cutoff: usize,

    pr_cutoff: f64,

    block: BlockPattern,
}

pub struct FastRag {
    threshold: f64,
    en_threshold: f64,
    encoder: EncoderView,

    arena: Vec<Code>,
    entries: Vec<Entry>,

    by_key: HashMap<(usize, Vec<Code>), usize>,

    by_name: HashMap<String, Vec<usize>>,

    non_en_entries: Vec<usize>,

    en_entries: Vec<usize>,
    hotword_count: usize,
}

impl FastRag {
    pub fn new(threshold: f64) -> Self {
        Self::with_en_threshold(threshold, threshold.max(0.70))
    }

    pub fn with_en_threshold(threshold: f64, en_threshold: f64) -> Self {
        Self {
            threshold,
            en_threshold,
            encoder: PhonemeEncoder::new().freeze(),
            arena: Vec::new(),
            entries: Vec::new(),
            by_key: HashMap::new(),
            by_name: HashMap::new(),
            non_en_entries: Vec::new(),
            en_entries: Vec::new(),
            hotword_count: 0,
        }
    }

    pub fn threshold(&self) -> f64 {
        self.threshold
    }

    pub fn en_threshold(&self) -> f64 {
        self.en_threshold
    }

    pub fn hotword_count(&self) -> usize {
        self.hotword_count
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn add_hotwords<'a, I>(&mut self, hotwords: I)
    where
        I: IntoIterator<Item = (&'a str, &'a [Vec<Phoneme>])>,
    {
        let mut encoder = PhonemeEncoder::new();

        let mut name_idx: HashMap<&str, usize> = HashMap::new();
        let mut staged: Vec<(String, Vec<Code>, bool)> = Vec::new();

        for (hw, phoneme_lists) in hotwords {
            if !name_idx.contains_key(hw) {
                let next = name_idx.len();
                name_idx.insert(hw, next);
            }
            for phonemes in phoneme_lists {
                if phonemes.is_empty() {
                    continue;
                }
                let codes: Vec<Code> = phonemes.iter().map(|p| encoder.encode(&p.value)).collect();

                let is_en = phonemes[0].lang == Lang::En;
                staged.push((hw.to_string(), codes, is_en));
                self.hotword_count += 1;
            }
        }

        self.encoder = encoder.freeze();
        let num_symbols = self.encoder.num_symbols();

        for (hw, codes, is_en) in staged {
            let key = (
                *name_idx.get(hw.as_str()).expect("名称已登记"),
                codes.clone(),
            );
            if self.by_key.contains_key(&key) {
                continue;
            }
            let idx = self.entries.len();
            let start = self.arena.len();
            let len = codes.len();
            let name_idx = key.0;
            let block = BlockPattern::new(&codes, num_symbols);

            let pr_cutoff = if is_en {
                self.threshold.max(self.en_threshold) * 100.0
            } else {
                self.threshold * 100.0
            };
            self.arena.extend_from_slice(&codes);
            self.entries.push(Entry {
                name_idx,
                hw: hw.clone(),
                start,
                len,
                osa_cutoff: (len as f64 * (1.0 - self.threshold)) as usize,
                pr_cutoff,
                block,
            });
            if is_en {
                self.en_entries.push(idx);
            } else {
                self.non_en_entries.push(idx);
            }
            self.by_key.insert(key, idx);
            if let Some(v) = self.by_name.get_mut(&hw) {
                v.push(idx);
            } else {
                self.by_name.insert(hw, vec![idx]);
            }
        }
    }

    fn scan_group(
        &self,
        group: &[usize],
        input: &[Code],
        text_block: &BlockPattern,
        input_counts: &[u32],
    ) -> Vec<(usize, f64)> {
        let mut matches: Vec<(usize, f64)> = group
            .par_iter()
            .map_init(PartialRatioScratch::default, |scratch, &idx| {
                let e = &self.entries[idx];
                let pr_cutoff = e.pr_cutoff;

                if !e
                    .block
                    .can_reach_cutoff(input.len(), input_counts, pr_cutoff)
                {
                    return None;
                }
                let al = alignment_text_pattern(
                    input,
                    text_block,
                    &self.arena[e.start..e.start + e.len],
                    &e.block,
                    pr_cutoff,
                    scratch,
                );
                (al.score >= pr_cutoff).then_some((idx, al.score))
            })
            .flatten()
            .collect();

        matches.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        matches
    }

    pub fn search(&self, input_phonemes: &[Phoneme], top_k: usize) -> Vec<FastHit> {
        if input_phonemes.is_empty() || self.entries.is_empty() {
            return Vec::new();
        }

        let num_symbols = self.encoder.num_symbols();

        let mut extras: HashMap<Box<str>, Code> = HashMap::new();
        let input: Vec<Code> = self.encoder.encode_phonemes(input_phonemes, &mut extras);
        if input.is_empty() {
            return Vec::new();
        }

        let text_block = BlockPattern::new(&input, num_symbols);

        let mut input_counts = vec![0u32; num_symbols];
        for &c in &input {
            if let Some(slot) = input_counts.get_mut(c as usize) {
                *slot += 1;
            }
        }

        let mut matches = self.scan_group(&self.non_en_entries, &input, &text_block, &input_counts);
        matches.extend(self.scan_group(&self.en_entries, &input, &text_block, &input_counts));

        let empty_block = BlockPattern::empty();
        let per_match: Vec<Vec<(usize, f64, usize)>> = matches
            .par_iter()
            .map_init(MatchScratch::default, |ms, (idx, _score)| {
                let e = &self.entries[*idx];
                let pattern = &self.arena[e.start..e.start + e.len];
                let hw_len = e.len;
                let osa_cutoff = e.osa_cutoff;
                let mut out: Vec<(usize, f64, usize)> = Vec::new();

                if ms.remaining.len() != input.len() {
                    ms.remaining.resize(input.len(), 0);
                }
                ms.remaining.copy_from_slice(&input);

                let mut iter = 0usize;
                loop {
                    // 当 input.len() > hw_len 时，alignment_text_pattern 内部会交换方向且永不读取
                    // 较长序列的 BlockPattern（见 partial_ratio.rs:align_oriented），直接传空表免重建。
                    let rebuilt;
                    let rem_block = if input.len() > hw_len {
                        &empty_block
                    } else if iter == 0 {
                        &text_block
                    } else {
                        rebuilt = BlockPattern::masks_only(&ms.remaining, num_symbols);
                        &rebuilt
                    };
                    iter += 1;
                    let al: ScoreAlignment = alignment_text_pattern(
                        &ms.remaining,
                        rem_block,
                        pattern,
                        &e.block,
                        e.pr_cutoff,
                        &mut ms.pr,
                    );

                    if al.score == 0.0 {
                        break;
                    }

                    let (ds, de) = (al.src_start, al.src_end);
                    if ds >= de || de > input.len() {
                        break;
                    }

                    if ms.remaining[ds..de].contains(&MASKED) {
                        break;
                    }

                    let aligned = &input[ds..de];
                    let dist = osa_distance(aligned, pattern);
                    if dist <= osa_cutoff {
                        let score = 1.0 - (dist as f64 / hw_len as f64);
                        let end_pos = ds + hw_len;
                        out.push((*idx, round3(score), end_pos));
                    }

                    for slot in ms.remaining[ds..de].iter_mut() {
                        *slot = MASKED;
                    }
                }
                out
            })
            .collect();
        let results: Vec<(usize, f64, usize)> = per_match.into_iter().flatten().collect();

        let mut order: Vec<usize> = Vec::new();
        let mut best: HashMap<(usize, usize), (usize, f64)> = HashMap::new();
        for (i, r) in results.iter().enumerate() {
            let key = (self.entries[r.0].name_idx, r.2);
            match best.get(&key) {
                Some(&(slot, prev_score)) => {
                    if r.1 > prev_score {
                        order[slot] = i;
                        best.insert(key, (slot, r.1));
                    }
                }
                None => {
                    best.insert(key, (order.len(), r.1));
                    order.push(i);
                }
            }
        }

        let mut out: Vec<FastHit> = order
            .iter()
            .map(|&i| {
                let r = results[i];
                (self.entries[r.0].hw.clone(), r.1, r.2)
            })
            .collect();
        out.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

        if top_k > 0 && out.len() > top_k {
            out.truncate(top_k);
        }
        out
    }
}

pub fn round3(x: f64) -> f64 {
    let scaled = x * 1000.0;
    let floor = scaled.floor();
    let frac = scaled - floor;
    let rounded = if frac > 0.5 {
        floor + 1.0
    } else if frac < 0.5 {
        floor
    } else {
        if (floor as i64) % 2 == 0 {
            floor
        } else {
            floor + 1.0
        }
    };
    rounded / 1000.0
}

pub fn osa_distance(a: &[Code], b: &[Code]) -> usize {
    let (m, n) = (a.len(), b.len());
    if m == 0 {
        return n;
    }
    if n == 0 {
        return m;
    }
    let mut prev2: Vec<usize> = vec![0; n + 1];
    let mut prev: Vec<usize> = (0..=n).collect();
    let mut curr: Vec<usize> = vec![0; n + 1];

    for i in 1..=m {
        curr[0] = i;
        for j in 1..=n {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (prev[j] + 1).min(curr[j - 1] + 1).min(prev[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(prev2[j - 2] + 1);
            }
            curr[j] = best;
        }
        std::mem::swap(&mut prev2, &mut prev);
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[n]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hotword::phoneme::get_phoneme_info;

    fn seq(s: &str) -> Vec<Phoneme> {
        get_phoneme_info(s, true)
    }

    #[test]
    fn osa_basic() {
        assert_eq!(osa_distance(&[1, 2, 3], &[1, 2, 3]), 0);
        assert_eq!(osa_distance(&[1, 2, 3], &[1, 4, 3]), 1);
        assert_eq!(osa_distance(&[1, 2], &[2, 1]), 1, "相邻换位只算一次");
        assert_eq!(osa_distance(&[], &[1, 2]), 2);
        assert_eq!(osa_distance(&[1, 2], &[]), 2);
    }

    #[test]
    fn round3_is_bankers_rounding() {
        assert_eq!(round3(0.8125), 0.812, "Python round(0.8125, 3) == 0.812");
        assert_eq!(round3(1.0), 1.0);
        assert_eq!(round3(0.5), 0.5);
        assert_eq!(round3(0.3335), 0.334);
    }

    #[test]
    fn finds_hotword_in_input() {
        let mut rag = FastRag::new(0.55);
        let hw = seq("撒贝宁");
        let aliased: Vec<Vec<Phoneme>> = vec![hw.clone()];
        let pairs: Vec<(&str, &[Vec<Phoneme>])> = vec![("撒贝宁", aliased.as_slice())];
        rag.add_hotwords(pairs.iter().map(|(a, b)| (*a, *b)));
        rag.search(&seq("我非常喜欢撒贝你说的新闻"), 0);
        let hits = rag.search(&seq("我非常喜欢撒贝你说的新闻"), 0);
        assert!(!hits.is_empty(), "应能召回 撒贝宁");
        assert_eq!(hits[0].0, "撒贝宁");
    }

    #[test]
    fn empty_index_returns_nothing() {
        let rag = FastRag::new(0.55);
        assert!(rag.search(&seq("随便什么"), 0).is_empty());
    }
}

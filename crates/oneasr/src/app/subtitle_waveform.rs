//! 字幕编辑器波形的多分辨率金字塔：单遍流式构建四级桶，绘制时按每列
//! 时间跨度选层，避免长音频放大/缩小时反复遍历最细层的海量桶。
//!
//! 层级固定为 1 / 10 / 100 / 1000 ms；解码规格为 16 kHz 单声道，所以 1 ms
//! 恰好 16 个采样。每桶只存 peak 与 rms 两个 `u16`（值域 `[0, 1]`），
//! 不保留原始 PCM；`sqrt()` 只发生在绘制/聚合的读取端。

/// 四级桶宽（毫秒）；下标越小越细。
pub(crate) const LEVEL_BUCKET_MS: [u64; 4] = [1, 10, 100, 1_000];
/// 16 kHz 下每毫秒采样数，仅供本模块按桶宽换算。
const SAMPLES_PER_MS: usize = 16;

/// 一个桶的包络峰值与均方根响度，均为 `[0, 1]` 的定点数。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct WaveBucket {
    pub peak: u16,
    pub rms: u16,
}

impl WaveBucket {
    pub(crate) fn peak_f32(self) -> f32 {
        decode_unit(self.peak)
    }

    pub(crate) fn rms_f32(self) -> f32 {
        decode_unit(self.rms)
    }

    /// 把浮点幅度编码成 `u16`：NaN 归零、越界夹到 1、四舍五入。
    fn encode(value: f32) -> u16 {
        if value.is_nan() {
            return 0;
        }
        (value.clamp(0.0, 1.0) * u16::MAX as f32).round() as u16
    }
}

fn decode_unit(value: u16) -> f32 {
    value as f32 / u16::MAX as f32
}

/// 单列波形的聚合结果；`peak` 是瞬态尖峰，`rms` 是主体能量。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct WaveSample {
    pub peak: f32,
    pub rms: f32,
}

/// 四级共用的单桶累加器。
#[derive(Debug, Default, Clone, Copy)]
struct WaveAccumulator {
    peak: f32,
    sum_sq: f64,
    in_bucket: usize,
}

impl WaveAccumulator {
    fn push(&mut self, magnitude: f32, count: usize) -> Option<WaveBucket> {
        self.peak = self.peak.max(magnitude);
        let sq = magnitude as f64 * magnitude as f64;
        self.sum_sq += sq;
        self.in_bucket += 1;
        if self.in_bucket == count {
            let bucket = self.seal();
            *self = Self::default();
            Some(bucket)
        } else {
            None
        }
    }

    /// 满桶与尾桶共用：RMS 按实际入桶采样数求均方根，残缺尾桶不会被满桶分母稀释。
    fn seal(&self) -> WaveBucket {
        if self.in_bucket == 0 {
            return WaveBucket::default();
        }
        let rms = (self.sum_sq / self.in_bucket as f64).sqrt() as f32;
        // 数学上 rms <= peak；编码舍入可能翻转相邻整数，显式钳制以守住不变量。
        WaveBucket {
            peak: WaveBucket::encode(self.peak),
            rms: WaveBucket::encode(rms.min(self.peak)),
        }
    }
}

/// 单遍流式构建器：每个归一化采样只走过四级各一次累加，满桶即封桶。
#[derive(Debug, Default)]
pub(crate) struct WaveformBuilder {
    buckets: [Vec<WaveBucket>; 4],
    accumulators: [WaveAccumulator; 4],
    samples: u64,
}

impl WaveformBuilder {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn push(&mut self, sample: f32) {
        let magnitude = if sample.is_nan() {
            0.0
        } else {
            sample.abs().min(1.0)
        };
        for level in 0..LEVEL_BUCKET_MS.len() {
            let count = LEVEL_BUCKET_MS[level] as usize * SAMPLES_PER_MS;
            if let Some(bucket) = self.accumulators[level].push(magnitude, count) {
                self.buckets[level].push(bucket);
            }
        }
        self.samples += 1;
    }

    pub(crate) fn samples(&self) -> u64 {
        self.samples
    }

    pub(crate) fn finish(self) -> WaveformPyramid {
        let Self {
            buckets,
            accumulators,
            samples,
        } = self;
        let [acc0, acc1, acc2, acc3] = accumulators;
        let [mut b0, mut b1, mut b2, mut b3] = buckets;
        for (acc, bucket) in [
            (acc0, &mut b0),
            (acc1, &mut b1),
            (acc2, &mut b2),
            (acc3, &mut b3),
        ] {
            if acc.in_bucket > 0 {
                bucket.push(acc.seal());
            }
        }
        // 顺手记下 10ms 层的最大 RMS，拖拽磁吸可零解码开销地找语音边界。
        let max_rms_10ms = b1.iter().map(|b| b.rms).max().unwrap_or(0);
        WaveformPyramid {
            levels: [
                b0.into_boxed_slice(),
                b1.into_boxed_slice(),
                b2.into_boxed_slice(),
                b3.into_boxed_slice(),
            ],
            samples,
            max_rms_10ms,
        }
    }
}

/// 四级波形桶与总采样数；`Arc` 之后只读，供多列绘制共享。
#[derive(Debug, Default)]
pub(crate) struct WaveformPyramid {
    levels: [Box<[WaveBucket]>; 4],
    samples: u64,
    /// 10ms 层的最大 RMS（定点数），语音边界检测用的全局响度基准。
    max_rms_10ms: u16,
}

impl WaveformPyramid {
    pub(crate) fn is_empty(&self) -> bool {
        self.levels[0].is_empty()
    }

    #[cfg(test)]
    pub(crate) fn samples(&self) -> u64 {
        self.samples
    }

    /// 供单测使用：返回该层桶切片与桶宽（毫秒）。
    #[cfg(test)]
    pub(crate) fn level(&self, index: usize) -> (&[WaveBucket], u64) {
        assert!(index < LEVEL_BUCKET_MS.len(), "波形层级越界");
        (&self.levels[index], LEVEL_BUCKET_MS[index])
    }

    /// 从 10ms RMS 层提取 `[start_ms, end_ms]` 窗口内的语音起止/静音边界。
    /// 向前多看 200ms 建立稳定初始态，用双阈值滞回消抖：连续 20ms 超进入阈值
    /// 才算起音，连续 30ms 低于退出阈值才算收音。只吐落在窗口内的边界。
    pub(crate) fn speech_boundaries_in(&self, start_ms: u64, end_ms: u64) -> Vec<u64> {
        const BUCKET_MS: u64 = 10;
        if self.max_rms_10ms == 0 || self.levels[1].is_empty() || end_ms < start_ms {
            return Vec::new();
        }
        let max_rms = decode_unit(self.max_rms_10ms);
        let enter_speech = (max_rms * 0.12).clamp(0.02, 0.08);
        let leave_speech = enter_speech * 0.5;
        let scan_from = (start_ms.saturating_sub(200) / BUCKET_MS) as usize;
        let scan_to = ((end_ms / BUCKET_MS) as usize + 4).min(self.levels[1].len());
        if scan_from >= scan_to {
            return Vec::new();
        }

        let mut out = Vec::new();
        let mut in_speech = false;
        let mut run_start = scan_from;
        let mut run = 0usize;
        for i in scan_from..scan_to {
            let rms = self.levels[1][i].rms_f32();
            // 静音态找连续 2 桶超进入阈值，语音态找连续 3 桶低于退出阈值。
            // 中间滞回带不算任何一边，连跑被打断就从头计时。
            let crossing = if in_speech {
                rms <= leave_speech
            } else {
                rms >= enter_speech
            };
            if !crossing {
                run = 0;
                continue;
            }
            if run == 0 {
                run_start = i;
            }
            run += 1;
            let needed = if in_speech { 3 } else { 2 };
            if run >= needed {
                let boundary = (run_start as u64) * BUCKET_MS;
                if (start_ms..=end_ms).contains(&boundary) {
                    out.push(boundary);
                }
                in_speech = !in_speech;
                run = 0;
            }
        }
        out.dedup();
        out
    }

    /// 选出满足 `bucket_ms <= ms_per_column` 的最粗层；不足 1ms/非有限值用最细层。
    pub(crate) fn select_level(&self, ms_per_column: f64) -> WaveformLevel<'_> {
        let index = if !ms_per_column.is_finite() || ms_per_column < 1.0 {
            0
        } else {
            (0..LEVEL_BUCKET_MS.len())
                .rev()
                .find(|&i| LEVEL_BUCKET_MS[i] as f64 <= ms_per_column)
                .unwrap_or(0)
        };
        WaveformLevel {
            buckets: &self.levels[index],
            bucket_ms: LEVEL_BUCKET_MS[index],
            samples: self.samples,
        }
    }
}

/// 已选定层级的只读视图：每列只扫该层覆盖区间内的少数桶。
#[derive(Debug, Clone, Copy)]
pub(crate) struct WaveformLevel<'a> {
    buckets: &'a [WaveBucket],
    bucket_ms: u64,
    samples: u64,
}

impl WaveformLevel<'_> {
    #[cfg(test)]
    pub(crate) fn bucket_ms(&self) -> u64 {
        self.bucket_ms
    }

    /// 聚合 `[start_ms, end_ms]` 覆盖的桶；全在音频之后时返回 `None`。
    pub(crate) fn sample(&self, start_ms: u64, end_ms: u64) -> Option<WaveSample> {
        let a = (start_ms / self.bucket_ms) as usize;
        if a >= self.buckets.len() {
            return None;
        }
        let b = (end_ms.div_ceil(self.bucket_ms) as usize)
            .max(a + 1)
            .min(self.buckets.len());
        let buckets = &self.buckets[a..b];
        // 尾桶可能残缺：按满桶采样数上限近似加权，仍守住 rms <= peak。
        let last_samples = self
            .samples
            .saturating_sub((b - 1) as u64 * self.bucket_ms * SAMPLES_PER_MS as u64);
        let buckets_len = (b - a - 1) as u64 * self.bucket_ms * SAMPLES_PER_MS as u64
            + last_samples.min(self.bucket_ms * SAMPLES_PER_MS as u64);
        let mut peak = 0f32;
        let mut sum_sq = 0f64;
        let mut count = 0u64;
        for bucket in buckets {
            let rms = bucket.rms_f32();
            peak = peak.max(bucket.peak_f32());
            let samples = (self.bucket_ms * SAMPLES_PER_MS as u64).min(buckets_len - count);
            sum_sq += rms as f64 * rms as f64 * samples as f64;
            count += samples;
        }
        let rms = if count == 0 {
            0.0
        } else {
            (sum_sq / count as f64).sqrt() as f32
        };
        Some(WaveSample {
            peak,
            rms: rms.min(peak),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 每毫秒采样数固定为 16，便于用采样下标直接写时间断言。
    const SAMPLES_PER_MS: usize = super::SAMPLES_PER_MS;

    fn fill(builder: &mut WaveformBuilder, samples: usize, value: f32) {
        for _ in 0..samples {
            builder.push(value);
        }
    }

    /// 浮点编码精度：u16 一步约 1.53e-5，2e-5 足以区分正确的均方根。
    const EPS: f32 = 2e-5;

    #[test]
    fn four_levels_keep_full_buckets_and_partial_tail_without_dilution() {
        let mut builder = WaveformBuilder::new();
        // 1ms 方波 + 10ms 脉冲 + 100ms 正弦 + 400ms 恒定 + 600ms 静音 + 尾桶脉冲。
        fill(&mut builder, SAMPLES_PER_MS, 0.5);
        fill(&mut builder, 159, 0.0);
        builder.push(0.25);
        for i in 0..100 * SAMPLES_PER_MS {
            builder.push(0.9 * (2.0 * std::f64::consts::PI * (i % 32) as f64 / 32.0).sin() as f32);
        }
        fill(&mut builder, 400 * SAMPLES_PER_MS, 0.15);
        fill(&mut builder, 40 * SAMPLES_PER_MS, 0.0);
        builder.push(-1.2);
        fill(&mut builder, 60 * SAMPLES_PER_MS - 1, 0.0);
        builder.push(-1.0);
        builder.push(f32::NAN);
        builder.push(0.25);

        let pyramid = builder.finish();
        assert_eq!(pyramid.samples(), 9_779);
        assert_eq!(pyramid.level(0).0.len(), 612);
        assert_eq!(pyramid.level(1).0.len(), 62);
        assert_eq!(pyramid.level(2).0.len(), 7);
        assert_eq!(pyramid.level(3).0.len(), 1);
        for (level, expected) in [(0, 1), (1, 10), (2, 100), (3, 1_000)] {
            assert_eq!(pyramid.level(level).1, expected);
        }

        let (fine, _) = pyramid.level(0);
        assert!((fine[0].peak_f32() - 0.5).abs() < EPS);
        assert!((fine[0].rms_f32() - 0.5).abs() < EPS, "方波 RMS 应等于幅值");
        for bucket in fine.iter() {
            assert!(bucket.rms <= bucket.peak, "每桶必须满足 rms <= peak");
        }
        // 单采样尖峰在 1ms 层精确出现；粗层仍保留 Peak，RMS 按桶内采样数衰减。
        let pulse_1ms = fine
            .iter()
            .position(|b| b.peak_f32() > 0.249 && b.peak_f32() < 0.251)
            .expect("1ms 层应看到单采样尖峰");
        let (ten_ms_buckets, _) = pyramid.level(1);
        let peak_bucket = ten_ms_buckets
            .iter()
            .find(|b| b.peak_f32() > 0.999)
            .expect("10ms 层应保留尖峰 Peak 且 RMS 被稀释");
        let expected = (1.0_f64 / 160.0).sqrt() as f32;
        assert!(
            (peak_bucket.rms_f32() - expected).abs() < 0.01,
            "10ms 层尖峰 RMS {:?} 应约 {expected}",
            peak_bucket.rms_f32()
        );
        assert!(pulse_1ms < fine.len());

        // 1ms 残缺尾桶：sqrt((1^2 + 0^2 + 0.25^2) / 3)。
        let tail_rms = ((1.0_f64 + 0.0625) / 3.0).sqrt() as f32;
        let tail = fine.last().copied().expect("尾桶");
        assert_eq!(tail.peak_f32(), 1.0);
        assert!(
            (tail.rms_f32() - tail_rms).abs() < EPS,
            "1ms 残缺尾桶 RMS {:?} 应为 {tail_rms}，不能被满桶分母稀释",
            tail.rms_f32()
        );
        // 粗层残缺尾桶同样按实际入桶采样数求均方根（9779 % 160 = 19，9779 % 1600 = 179），
        // 尾桶内有效平方和为 (-1.0)^2 + 0^2 + 0.25^2 = 1.0625，不能被满桶分母稀释。
        for (level, tail_samples) in [(1, 19_usize), (2, 179)] {
            let (buckets, _) = pyramid.level(level);
            let tail = buckets.last().copied().expect("尾桶");
            let expected = (1.0625_f64 / tail_samples as f64).sqrt() as f32;
            assert_eq!(tail.peak_f32(), 1.0);
            assert!(
                (tail.rms_f32() - expected).abs() < EPS,
                "第 {level} 层残缺尾桶 RMS {:?} 应为 {expected}，不能被满桶分母稀释",
                tail.rms_f32()
            );
        }

        // 单独构造对齐的正弦：100ms 满桶 RMS 应接近 0.9/sqrt(2)。
        let mut sine = WaveformBuilder::new();
        for i in 0..100 * SAMPLES_PER_MS {
            sine.push(0.9 * (2.0 * std::f64::consts::PI * (i % 32) as f64 / 32.0).sin() as f32);
        }
        let sine = sine.finish();
        let (hundred_ms, _) = sine.level(2);
        assert!((hundred_ms[0].peak_f32() - 0.9).abs() < EPS);
        assert!(
            (hundred_ms[0].rms_f32() - 0.9 / 2.0_f32.sqrt()).abs() < 0.01,
            "正弦 100ms 桶 RMS {:?} 应接近 0.9/sqrt(2)",
            hundred_ms[0].rms_f32()
        );
    }

    #[test]
    fn empty_and_silent_audio_are_zero_at_every_level() {
        let empty = WaveformBuilder::new().finish();
        assert!(empty.is_empty());
        assert_eq!(empty.samples(), 0);
        let level = empty.select_level(1.0);
        assert_eq!(level.sample(0, 16), None);

        let mut builder = WaveformBuilder::new();
        fill(&mut builder, 16_000, 0.0);
        let silent = builder.finish();
        assert!(!silent.is_empty());
        for index in 0..LEVEL_BUCKET_MS.len() {
            let (buckets, _) = silent.level(index);
            assert!(buckets.iter().all(|b| *b == WaveBucket::default()));
        }
        assert_eq!(
            silent.select_level(1.0).sample(0, 1_000),
            Some(WaveSample {
                peak: 0.0,
                rms: 0.0
            })
        );
    }

    #[test]
    fn select_level_picks_coarsest_bucket_that_fits() {
        let pyramid = WaveformBuilder::new().finish();
        let cases: [(f64, u64); 11] = [
            (0.0, 1),
            (0.5, 1),
            (1.0, 1),
            (9.9, 1),
            (10.0, 10),
            (99.9, 10),
            (100.0, 100),
            (999.9, 100),
            (1_000.0, 1_000),
            (12_000.0, 1_000),
            (f64::NAN, 1),
        ];
        for (ms_per_column, expected) in cases {
            assert_eq!(
                pyramid.select_level(ms_per_column).bucket_ms(),
                expected,
                "ms_per_column={ms_per_column}"
            );
        }
        assert_eq!(pyramid.select_level(f64::INFINITY).bucket_ms(), 1);
        assert_eq!(pyramid.select_level(f64::NEG_INFINITY).bucket_ms(), 1);
    }

    #[test]
    fn range_aggregation_keeps_rms_below_peak_and_handles_bounds() {
        let mut builder = WaveformBuilder::new();
        // 前 50ms 恒定为 0.5（50 个满 1ms 桶），随后一个单采样脉冲。
        fill(&mut builder, 50 * SAMPLES_PER_MS, 0.5);
        builder.push(1.0);
        fill(&mut builder, 50 * SAMPLES_PER_MS - 1, 0.0);
        // 全恒定信号单独构建：所有桶均为 0.5，聚合后 RMS 仍应为 0.5。
        let mut constant = WaveformBuilder::new();
        fill(&mut constant, 50 * SAMPLES_PER_MS, 0.5);
        let constant = constant.finish();
        let pyramid = builder.finish();

        let const_sample = constant
            .select_level(1000.0)
            .sample(0, 50)
            .expect("恒定信号区间非空");
        assert!(
            (const_sample.peak - 0.5).abs() < EPS && (const_sample.rms - 0.5).abs() < EPS,
            "全恒定信号 Peak/RMS 均应逼近 0.5，实际 {const_sample:?}"
        );

        // 跨 10 个 10ms 桶聚合（5 桶 0.5 + 1 桶单采样尖峰 + 4 桶静音）：
        // 真实均方根为 sqrt((800*0.25 + 1.0)/1600) ≈ 0.3544，而算术均值仅 ~0.2579。
        let expected_rms = ((800.0_f64 * 0.25 + 1.0) / 1_600.0).sqrt() as f32;
        let multi = pyramid
            .select_level(10.0)
            .sample(0, 100)
            .expect("跨 10 桶区间非空");
        assert_eq!(multi.peak, 1.0);
        assert!(
            (multi.rms - expected_rms).abs() < 1e-4,
            "跨桶聚合应按平方加权求均方根（期望 {expected_rms}，实际 {}）",
            multi.rms
        );

        // 跨满桶 + 残缺尾桶（1 个 10ms 满静音桶 + 4 采样满幅尾桶）：
        // 按实际采样数加权 RMS = sqrt(4 / 164) ≈ 0.1562，若错按等权两桶平均会飙到 ~0.7071。
        let mut tail_builder = WaveformBuilder::new();
        fill(&mut tail_builder, 10 * SAMPLES_PER_MS, 0.0);
        fill(&mut tail_builder, 4, 1.0);
        let tail_pyramid = tail_builder.finish();
        let tail_agg = tail_pyramid
            .select_level(10.0)
            .sample(0, 20)
            .expect("满桶+残缺尾桶区间非空");
        let expected_tail_rms = (4.0_f64 / 164.0).sqrt() as f32;
        assert_eq!(tail_agg.peak, 1.0);
        assert!(
            (tail_agg.rms - expected_tail_rms).abs() < 1e-4,
            "跨残缺尾桶聚合应按实际采样数加权（期望 {expected_tail_rms}，实际 {}）",
            tail_agg.rms
        );
        // 跨多桶、跨层聚合都要守住 rms <= peak。
        for ms_per_column in [1.0, 10.0, 100.0, 1_000.0] {
            let level = pyramid.select_level(ms_per_column);
            for (start, end) in [(0, 1), (0, 250), (0, 600), (499, 520), (1, 1)] {
                let Some(sample) = level.sample(start, end) else {
                    continue;
                };
                assert!(
                    sample.rms <= sample.peak,
                    "ms_per_column={ms_per_column} [{start},{end}] 破坏 rms<=peak"
                );
            }
            assert_eq!(level.sample(100_000, 100_001), None);
        }
        assert_eq!(pyramid.select_level(1.0).sample(100, 101), None);
    }

    #[test]
    fn level_selection_uses_coarsest_bucket_not_exceeding_column_time() {
        let pyramid = WaveformBuilder::new().finish();
        for (ms, expected) in [
            (0.8, 1),
            (5.0, 1),
            (50.0, 10),
            (500.0, 100),
            (12_000.0, 1_000),
        ] {
            assert_eq!(pyramid.select_level(ms).bucket_ms(), expected, "ms={ms}");
        }
        let (buckets, _) = pyramid.level(0);
        assert!(buckets.is_empty(), "空金字塔只有最细层为空是合法空态");
    }

    /// 100ms 静音 → 200ms 语音 → 200ms 静音：起音/收音都落在 10ms 桶上。
    fn silence_speech_silence() -> WaveformPyramid {
        let mut builder = WaveformBuilder::new();
        fill(&mut builder, 100 * SAMPLES_PER_MS, 0.0);
        fill(&mut builder, 200 * SAMPLES_PER_MS, 0.8);
        fill(&mut builder, 200 * SAMPLES_PER_MS, 0.0);
        builder.finish()
    }

    #[test]
    fn speech_boundaries_find_onset_and_offset_within_20ms() {
        let pyramid = silence_speech_silence();
        let found = pyramid.speech_boundaries_in(0, 500);
        assert_eq!(found.len(), 2, "静音→语音→静音应吐出两条边界：{found:?}");
        assert!(found[0].abs_diff(100) <= 20, "起音应约 100ms：{found:?}");
        assert!(found[1].abs_diff(300) <= 20, "收音应约 300ms：{found:?}");

        // 向前多看 200ms 建立初始态：从语音中段开始查，收音边界仍要吐出。
        let inside = pyramid.speech_boundaries_in(200, 400);
        assert_eq!(inside.len(), 1, "窗口从语音中段开始时只剩收音：{inside:?}");
        assert!(inside[0].abs_diff(300) <= 20);
    }

    #[test]
    fn speech_boundaries_filter_outside_windows_and_silence() {
        let pyramid = silence_speech_silence();
        assert!(
            pyramid.speech_boundaries_in(150, 250).is_empty(),
            "纯语音窗口内无边界，不该泄漏窗口外的起音/收音"
        );
        assert_eq!(pyramid.speech_boundaries_in(280, 320), vec![300]);
        assert!(pyramid.speech_boundaries_in(500, 100).is_empty());
        assert!(pyramid.speech_boundaries_in(10_000, 20_000).is_empty());

        let mut silent = WaveformBuilder::new();
        fill(&mut silent, 500 * SAMPLES_PER_MS, 0.0);
        let silent = silent.finish();
        assert!(
            silent.speech_boundaries_in(0, 500).is_empty(),
            "全静音（max_rms=0）不该有语音边界"
        );
        assert!(
            WaveformBuilder::new()
                .finish()
                .speech_boundaries_in(0, 500)
                .is_empty()
        );
    }
}

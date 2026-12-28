use serde::{Deserialize, Serialize};

use super::WordTokenDto;

#[derive(Debug, Clone)]
pub struct SentenceBoundaryRequest {
    pub task_id: String,
    pub media_path: String,
    pub source_lang: String,
    pub subtitle_length_preset: String,
    pub words: Vec<WordTokenDto>,
    pub vad_speech_segments: Vec<(f64, f64)>,
    /// VAD 精修开时，词间大停顿（>2s）强制断句且不许合并回去。
    pub vad_refine: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceSentenceStep2 {
    pub task_id: String,
    pub media_path: String,
    pub source_lang: String,
    pub micro_chunk_total: usize,
    pub boundary_total: usize,
    pub sentence_total: usize,
    pub micro_chunks: Vec<MicroChunk>,
    pub boundaries: Vec<BoundaryDecision>,
    pub translation_sentences: Vec<SourceSentence>,

    #[serde(default)]
    pub words: Vec<WordTokenDto>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MicroChunk {
    pub chunk_id: usize,
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
    pub word_start: usize,
    pub word_end: usize,
    pub gap_before_ms: u64,
    pub gap_after_ms: u64,
    pub hard_split_before: bool,
    pub hard_split_after: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoundaryDecision {
    pub left_chunk_id: usize,
    pub right_chunk_id: usize,
    pub gap_ms: u64,
    pub rule_decision: BoundaryDecisionKind,
    pub llm_decision: BoundaryDecisionKind,
    pub final_decision: BoundaryDecisionKind,
    pub confidence: f64,
    pub reason_tag: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceSentence {
    pub sentence_id: usize,
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
    pub word_start: usize,
    pub word_end: usize,
    pub chunk_start: usize,
    pub chunk_end: usize,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BoundaryDecisionKind {
    HardSplit,
    Split,
    Merge,
    Unsure,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SplitReason {
    TerminalPunctuation,
    SubtitleLayout,
    VadGap,
}

/// P1 通用源头开关（默认全关以保持冻结 P0 `aa9798f` 行为）。
/// 不包含任何用户设置或针对特定素材的启发式分支。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct LayoutOptions {
    /// 使用 R3 语音并集预处理 + F1 静音唯一归属计算停顿证据（数字粘着仍保留实际交集查询）。
    pub use_f1_ownership: bool,
    /// `vad_refine` 大停顿比较改用两端独立微秒取整后相减，保持严格大于 2000 ms。
    pub exact_vad_refine: bool,
    /// 使用 R4/R5 窄化的数字延续判据（并保证句末终止标点优先）。
    pub narrow_numeric: bool,
    /// 拆分“可参与 DP 比较”与“触发删除整段保留方案”，保证新增软候选双向可达。
    pub two_way_may_cut: bool,
    /// P2 (Q4=A)：DP 评价阅读速度与过短时长时，固定按 `DEFAULT_MIN_CUE_DURATION_MS` (600 ms)
    /// 预估 F2 可见时长（不随渲染选项变化，不改变原始跨度与硬边界）。
    pub use_visible_duration: bool,
    /// P2：取消 `quality_ok.any()` 删除整段保留方案，使预算内质量候选与整段保留统一按代价竞争。
    pub disable_quality_forbid_whole: bool,
    /// P3：使用 F3 局部对数停顿分布（`beta = 0`，词间 gap 与 VAD 静音分开建模、向全局收缩）
    /// 与 F4-v2 平滑门控 `softplus` 停顿奖励；按 F5 等价改写替代旧停顿计费且不重复计分。
    pub use_local_log_gap_rhythm: bool,
    /// 生产默认：F1 唯一归属连续交叠静音 >= 1500 ms 时作为前置硬边界（不依赖 `vad_refine`），
    /// 避免短词/应答词跨超长静音把两个说话人合进同一条字幕。
    pub protect_long_owned_silence: bool,
}

impl LayoutOptions {
    /// 默认产品配置：`P0` 断句引擎 + `1500 ms` 唯一归属连续静音硬保护（20 段新视频盲审胜出配置 `B`）。
    pub(super) const fn default_product() -> Self {
        Self {
            protect_long_owned_silence: true,
            ..Self::legacy_p0()
        }
    }

    pub(super) const fn legacy_p0() -> Self {
        Self {
            use_f1_ownership: false,
            exact_vad_refine: false,
            narrow_numeric: false,
            two_way_may_cut: false,
            use_visible_duration: false,
            disable_quality_forbid_whole: false,
            use_local_log_gap_rhythm: false,
            protect_long_owned_silence: false,
        }
    }

    #[cfg(test)]
    pub(super) const fn p1() -> Self {
        Self {
            use_f1_ownership: true,
            exact_vad_refine: true,
            narrow_numeric: true,
            two_way_may_cut: true,
            use_visible_duration: false,
            disable_quality_forbid_whole: false,
            use_local_log_gap_rhythm: false,
            protect_long_owned_silence: false,
        }
    }

    #[cfg(test)]
    pub(super) const fn p2() -> Self {
        Self {
            use_f1_ownership: true,
            exact_vad_refine: true,
            narrow_numeric: true,
            two_way_may_cut: true,
            use_visible_duration: true,
            disable_quality_forbid_whole: true,
            use_local_log_gap_rhythm: false,
            protect_long_owned_silence: false,
        }
    }

    #[cfg(test)]
    pub(super) const fn p3() -> Self {
        Self {
            use_f1_ownership: true,
            exact_vad_refine: true,
            narrow_numeric: true,
            two_way_may_cut: true,
            use_visible_duration: true,
            disable_quality_forbid_whole: true,
            use_local_log_gap_rhythm: true,
            protect_long_owned_silence: false,
        }
    }
}

/// 仅供评测与单测使用的只读判定记录（开关不影响输出、不改 `timeline.json`）。
#[derive(Debug, Clone)]
#[cfg_attr(not(test), allow(dead_code))]
pub(super) struct BoundaryDiagRow {
    pub boundary_idx: usize,
    pub left_end_ms: i64,
    pub right_start_ms: i64,
    pub left_word: String,
    pub right_word: String,
    pub gap_ms: i64,
    pub full_ms: i64,
    pub peak_ms: i64,
    pub sum_ms: i64,
    pub owned_silence_count: usize,
    pub orig_hard_reason: Option<SplitReason>,
    pub numeric_legacy: bool,
    pub numeric_narrow: bool,
    pub base_cost: Option<f64>,
    pub local_candidate_ok: bool,
    pub dp_path_reachable: bool,
    pub whole_span_reachable: bool,
    pub pause_reward: Option<f64>,
    pub z_word: Option<f64>,
    pub z_vad: Option<f64>,
    pub best_cost_with_cut: Option<f64>,
    pub best_cost_without_cut: Option<f64>,
    pub dp_selected: bool,
    pub reverted_by_postprocess: bool,
    pub unreach_reason: Option<&'static str>,
    pub final_cut: bool,
}

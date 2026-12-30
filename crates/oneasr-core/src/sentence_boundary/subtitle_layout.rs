use super::preset::SubtitleLengthPreset;
use crate::sentence_boundary::WordTokenDto;
use crate::subtitle::text_rules::has_break_terminal_punctuation;

use super::boundary_rules::{
    COMMA_COST, CONNECTOR_COST, FORBIDDEN_COST, GLUE_GAP_SEC, GLUED_WORD_COST, GOOD_SILENCE_SEC,
    LENGTH_GRACE_CHARS, MIN_FRAGMENT_UNITS, SHORT_SEGMENT_PENALTY, SOFT_COST, TERMINAL_COST,
    WEAK_ENDING_COST, WORD_COST, is_bound_connector, is_case_particle_before_predicate,
    is_closing_punctuation, is_connector_like, is_discourse_marker_comma, is_function_word_left,
    is_glued_cjk_bind, is_glued_cjk_core, is_glued_cjk_to_digit_bind, is_glued_digit_to_cjk_bind,
    is_japanese_lexical_bind, is_japanese_orthographic_bind, is_japanese_spoken_end,
    is_line_start_bound_particle, is_numeric_continuation, is_numeric_continuation_narrow,
    is_open_genitive_link, is_opening_punctuation, is_phrase_close_particle, is_soft_punctuation,
    is_split_connector_pair, is_split_hai, is_time_glued_content, is_to_binding_left,
    is_weak_cue_ending, lexical_cut_cost, strip_token,
};
use super::profile::{Advisor, LanguageProfile};
use super::types::{BoundaryDiagRow, LayoutOptions, SplitReason};
use super::vad_align::{LocalRhythmField, RhythmConfig, SilenceOwnership, SpeechSegmentIndex};

const LENGTH_PENALTY_WEIGHT: f64 = 0.3;
const MIN_CUE_DURATION_SEC: f64 = 0.7;
const DURATION_OVER_WEIGHT: f64 = 6.0;
const DURATION_UNDER_WEIGHT: f64 = 2.0;
const CPS_WEIGHT: f64 = 2.0;
const PAUSE_INSIDE_WEIGHT: f64 = 3.0;
const GLUED_CJK_COST: f64 = 15.0;
const DISCOURSE_MARKER_BREAK_SEC: f64 = 1.5;
const ELONGATED_MICRO_TAIL_SEC: f64 = 0.15;
const VAD_CONFIRM_SILENCE_SEC: f64 = 0.30;

const VAD_QUALITY_SILENCE_SEC: f64 = 0.5;

#[inline]
fn timing(w: &WordTokenDto) -> Option<(f64, f64)> {
    (w.start.is_finite() && w.end.is_finite()).then_some((w.start, w.end))
}

#[inline]
fn boundary_at(words: &[WordTokenDto], i: usize) -> Option<(f64, f64)> {
    let (_, left_end) = timing(words.get(i)?)?;
    let (right_start, _) = timing(words.get(i + 1)?)?;
    Some((left_end, right_start))
}

#[inline]
fn gap_at(words: &[WordTokenDto], i: usize) -> Option<f64> {
    boundary_at(words, i).map(|(l_end, r_start)| (r_start - l_end).max(0.0))
}

fn pause_inside_weight(pause: f64, rhythm: RhythmConfig) -> f64 {
    if pause < rhythm.pause_break {
        return 0.0;
    }
    let base = 1.0
        + ((pause - rhythm.pause_break) / (rhythm.pause_strong - rhythm.pause_break).max(0.05))
            .clamp(0.0, 1.0);
    // 超过强停顿的真实长静音不再封顶在 2.0，避免单字/单词 cue 在两侧长停顿时被
    // SHORT_SEGMENT_PENALTY + DURATION_UNDER 反压进相邻字幕（如 "C38 a.m. Now,"）。
    let extra = (pause - rhythm.pause_strong).clamp(0.0, 2.0) * 3.0;
    base + extra
}

#[inline]
fn is_strong_pause(pause_sec: f64, rhythm: RhythmConfig) -> bool {
    if !pause_sec.is_finite() || !rhythm.pause_strong.is_finite() {
        return false;
    }
    // 比较时统一就近取整到微秒，避免 33.15 - 32.00 = 1.1499999999999986 的浮点抖动，
    // 同时保留小数毫秒阈值（如 1155.2 ms 不会把 1155 ms 误判为强停顿）。
    (pause_sec * 1_000_000.0).round() >= (rhythm.pause_strong * 1_000_000.0).round()
}

#[inline]
fn numeric_continuation(left: &str, right: &str, narrow: bool) -> bool {
    if narrow {
        is_numeric_continuation_narrow(left, right)
    } else {
        is_numeric_continuation(left, right)
    }
}

fn pause_at(words: &[WordTokenDto], i: usize, vad_index: &SpeechSegmentIndex) -> f64 {
    let gap = gap_at(words, i).unwrap_or(0.0);
    let sil = boundary_at(words, i)
        .map(|(l_end, r_start)| {
            if vad_index.crosses_silence(l_end, r_start) {
                vad_index.silence_duration_sec(l_end, r_start)
            } else {
                0.0
            }
        })
        .unwrap_or(0.0);
    gap.max(sil)
}

#[inline]
fn pause_at_with_ownership(
    words: &[WordTokenDto],
    i: usize,
    vad_index: &SpeechSegmentIndex,
    ownership: Option<&SilenceOwnership>,
) -> f64 {
    if let Some(own) = ownership {
        own.pause_sec(i)
    } else {
        pause_at(words, i, vad_index)
    }
}

fn acoustic_gap_at(
    words: &[WordTokenDto],
    i: usize,
    vad_index: &SpeechSegmentIndex,
) -> Option<f64> {
    if vad_index.has_multi_segments()
        && let Some((l_end, r_start)) = boundary_at(words, i)
    {
        return Some(vad_index.silence_overlap_sec(l_end, r_start));
    }
    gap_at(words, i)
}

fn is_cjk_micro_split_without_vad_silence(
    left: &WordTokenDto,
    right: &WordTokenDto,
    vad_index: &SpeechSegmentIndex,
) -> bool {
    let Some(r_dur) = timing(right).map(|(s, e)| (e - s).max(0.0)) else {
        return false;
    };
    if r_dur >= ELONGATED_MICRO_TAIL_SEC {
        return false;
    }
    let l_cjk = strip_token(&left.word)
        .chars()
        .last()
        .is_some_and(is_glued_cjk_core);
    let r_cjk = strip_token(&right.word)
        .chars()
        .next()
        .is_some_and(is_glued_cjk_core);
    let r_single = strip_token(&right.word).chars().count() == 1;
    if !(l_cjk && r_cjk && r_single) {
        return false;
    }
    if vad_index.has_multi_segments()
        && let (Some((_, l_end)), Some((r_start, _))) = (timing(left), timing(right))
    {
        return vad_index.silence_overlap_sec(l_end, r_start) < VAD_CONFIRM_SILENCE_SEC;
    }
    true
}

fn words_duration(words: &[WordTokenDto], first: usize, last: usize) -> Option<f64> {
    let a = words.get(first)?;
    let b = words.get(last)?;
    (a.start.is_finite() && b.end.is_finite()).then(|| (b.end - a.start).max(0.0))
}

fn segment_visible_duration_sec(
    words: &[WordTokenDto],
    first: usize,
    last: usize,
    min_cue_ms: u64,
) -> Option<f64> {
    let a = words.get(first)?;
    let b = words.get(last)?;
    if !a.start.is_finite() || !b.end.is_finite() {
        return None;
    }
    let start_ms = (a.start * 1000.0).round() as i64;
    let end_ms = (b.end * 1000.0).round() as i64;
    if start_ms < 0 || end_ms < 0 {
        return Some((b.end - a.start).max(0.0));
    }
    let next_start_ms = words.get(last + 1).and_then(|next| {
        next.start
            .is_finite()
            .then(|| (next.start * 1000.0).round() as i64)
            .filter(|&v| v >= 0)
            .map(|v| v as u64)
    });
    let vis_end_ms = crate::timeline::visible_cue_end_ms(
        start_ms as u64,
        end_ms as u64,
        next_start_ms,
        min_cue_ms,
    );
    Some((vis_end_ms.saturating_sub(start_ms as u64) as f64) / 1000.0)
}

#[allow(clippy::too_many_arguments)]
fn segment_rhythm_cost(
    words: &[WordTokenDto],
    first: usize,
    last: usize,
    seg_units: f64,
    char_based: bool,
    internal_pause: f64,
    max_duration: f64,
    use_visible_duration: bool,
) -> f64 {
    if last < first {
        return 0.0;
    }
    let mut cost = PAUSE_INSIDE_WEIGHT * internal_pause;
    if let Some(raw_dur) = words_duration(words, first, last) {
        if raw_dur > max_duration {
            cost += DURATION_OVER_WEIGHT * (raw_dur - max_duration);
        }
        // P2 (Q4=A): 仅用固定 DEFAULT_MIN_CUE_DURATION_MS 预估阅读时长与 CPS，
        // 原始跨度上限与停顿仍使用 raw_dur，切换渲染延展选项不改变切点。
        let read_dur = if use_visible_duration {
            segment_visible_duration_sec(
                words,
                first,
                last,
                crate::timeline::DEFAULT_MIN_CUE_DURATION_MS,
            )
            .unwrap_or(raw_dur)
        } else {
            raw_dur
        };
        if use_visible_duration {
            // R26 §5: 统一无量纲阅读时间缺口模型（无 50 ms 除零补丁，不重复计费，有效零时长不免费）。
            // 最短辨认时间 T 与阅读量时间 U/r 共享同一段可见展示时间 d，取 max(T, U/r) 衡量单一缺口。
            // 缺失/非有限时间由 words_duration 返回 None 而跳过，与有效 d == 0 分开处理。
            if seg_units > 0.0 {
                let r = if char_based { 8.0 } else { 4.0 };
                let required = MIN_CUE_DURATION_SEC.max(seg_units / r);
                let shortfall = (required - read_dur).max(0.0) / MIN_CUE_DURATION_SEC;
                cost += DURATION_UNDER_WEIGHT * shortfall;
            }
        } else {
            if read_dur > 0.0 && read_dur < MIN_CUE_DURATION_SEC {
                cost += DURATION_UNDER_WEIGHT * (MIN_CUE_DURATION_SEC - read_dur)
                    / MIN_CUE_DURATION_SEC;
            }
            if read_dur > 0.05 && seg_units > 0.0 {
                let cps = seg_units / read_dur;
                let cps_bad = if char_based { 8.0 } else { 4.0 };
                if cps > cps_bad {
                    cost += CPS_WEIGHT * (cps - cps_bad);
                }
            }
        }
    }
    cost
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(super) fn segment_rhythm_cost_for_test(
    words: &[WordTokenDto],
    first: usize,
    last: usize,
    seg_units: f64,
    char_based: bool,
    internal_pause: f64,
    max_duration: f64,
    use_visible_duration: bool,
) -> f64 {
    segment_rhythm_cost(
        words,
        first,
        last,
        seg_units,
        char_based,
        internal_pause,
        max_duration,
        use_visible_duration,
    )
}

#[allow(clippy::too_many_arguments)]
fn candidate_transition_cost(
    words: &[WordTokenDto],
    start: usize,
    j: usize,
    i: usize,
    seg_units: f64,
    seg_chars: f64,
    dp_j: f64,
    base_cost_j: f64,
    budget: &SpanBudget,
    hard: &HardLimits,
    char_based: bool,
    pause_prefix: &[f64],
    local_rhythm: Option<&LocalRhythmField>,
    options: LayoutOptions,
) -> f64 {
    let length_penalty = LENGTH_PENALTY_WEIGHT * (seg_units - budget.limit).abs() / budget.limit;
    let mut cost = dp_j + base_cost_j + length_penalty;
    if hard.char_limited() && hard.char > 0.0 {
        cost += LENGTH_PENALTY_WEIGHT * 0.5 * (seg_chars - hard.char).abs() / hard.char;
    }
    if seg_units > 0.0 && seg_units <= 2.0 {
        cost += SHORT_SEGMENT_PENALTY;
    }
    // F5 等价改写：P3 开启时不在内部惩罚项累加停顿，而是在实际切点 j > 0 扣除一次 F4-v2 奖励，
    // 消除同一停顿证据在内部惩罚与切点奖励间的重复计分。
    let internal_pause = if options.use_local_log_gap_rhythm {
        if j > 0
            && let Some(field) = local_rhythm
        {
            cost -= field.pause_reward(start + j - 1);
        }
        0.0
    } else if i > j {
        (pause_prefix[i - 1] - pause_prefix[j]).max(0.0)
    } else {
        0.0
    };
    cost + segment_rhythm_cost(
        words,
        start + j,
        start + i - 1,
        seg_units,
        char_based,
        internal_pause,
        budget.max_duration,
        options.use_visible_duration,
    )
}

#[allow(clippy::too_many_arguments)]
fn boundary_base_cost(
    words: &[WordTokenDto],
    i: usize,
    vad_index: &SpeechSegmentIndex,
    profile: &dyn LanguageProfile,
    advisor: &Advisor,
    byte_offset: usize,
    options: LayoutOptions,
    ownership: Option<&SilenceOwnership>,
) -> f64 {
    let Some(left) = words.get(i) else {
        return FORBIDDEN_COST;
    };
    let Some(right) = words.get(i + 1) else {
        return 0.0;
    };

    if ends_with_opening_punctuation(&left.word) || starts_with_closing_punctuation(&right.word) {
        return FORBIDDEN_COST;
    }
    if !options.narrow_numeric && numeric_continuation(&left.word, &right.word, false) {
        return FORBIDDEN_COST;
    }
    let terminal_hit = has_break_terminal_punctuation(&left.word)
        && !(profile.uses_punkt_sentence_boundary()
            && super::semantic::should_suppress_question_bang_split(words, i));
    if options.narrow_numeric && terminal_hit {
        return TERMINAL_COST;
    }
    if options.narrow_numeric && numeric_continuation(&left.word, &right.word, true) {
        return FORBIDDEN_COST;
    }
    if is_japanese_lexical_bind(&left.word, &right.word) {
        return FORBIDDEN_COST;
    }
    let next2 = peek_word(words, i + 2);

    if is_line_start_bound_particle(&right.word) && !is_split_hai(&right.word, next2) {
        return FORBIDDEN_COST;
    }

    if terminal_hit {
        return TERMINAL_COST;
    }

    if spoken_end_at(words, i) {
        return TERMINAL_COST;
    }

    if ends_with_soft_punctuation(&left.word) {
        return SOFT_COST;
    }

    if is_comma(&left.word) {
        if is_discourse_marker_comma(&left.word) {
            if pause_at_with_ownership(words, i, vad_index, ownership) < DISCOURSE_MARKER_BREAK_SEC
            {
                return WEAK_ENDING_COST;
            }
        } else {
            return COMMA_COST;
        }
    }

    if is_open_genitive_link(&left.word, &right.word) {
        return 15.0;
    }

    if is_case_particle_before_predicate(&left.word, &right.word) {
        return WORD_COST;
    }

    if is_weak_cue_ending(&left.word, profile.connectors()) {
        return WEAK_ENDING_COST;
    }

    if is_phrase_close_particle(&left.word) {
        return COMMA_COST;
    }

    if is_function_word_left(&left.word, profile.function_words_left()) {
        return FORBIDDEN_COST;
    }

    let right_stripped = strip_token(&right.word).to_lowercase();
    if right_stripped == "to" && !is_to_binding_left(&left.word) {
        return CONNECTOR_COST;
    }

    if is_connector_like(&right.word, profile.connectors())
        && !is_connector_like(&left.word, profile.connectors())
        && !is_bound_connector(&left.word, &right.word, profile.connectors())
    {
        return CONNECTOR_COST;
    }
    if is_split_connector_pair(&right.word, next2, profile.connectors())
        && !is_connector_like(&left.word, profile.connectors())
    {
        return CONNECTOR_COST;
    }

    let glue_gap = acoustic_gap_at(words, i, vad_index);
    if matches!(advisor, Advisor::Default(_))
        && is_glued_cjk_bind(&left.word, &right.word, gap_at(words, i))
    {
        return GLUED_CJK_COST;
    }

    if is_glued_digit_to_cjk_bind(&left.word, &right.word, glue_gap) {
        return FORBIDDEN_COST;
    }

    let core_end = super::boundary_rules::token_core_end_byte(&left.word);
    let boundary_ok = match advisor.is_word_boundary(byte_offset) {
        Some(true) => true,
        Some(false) => {
            if core_end > 0 {
                let core_offset =
                    byte_offset.saturating_sub(left.word.len().saturating_sub(core_end));
                core_offset != byte_offset
                    && matches!(advisor.is_word_boundary(core_offset), Some(true))
            } else {
                false
            }
        }
        None => true,
    };
    if !boundary_ok {
        return FORBIDDEN_COST;
    }

    if is_glued_cjk_to_digit_bind(&left.word, &right.word, glue_gap) {
        return GLUED_WORD_COST;
    }

    let has_vad_silence = options.use_local_log_gap_rhythm
        && ownership
            .and_then(|o| o.by_boundary.get(i))
            .is_some_and(|b| b.full_ms > 0);
    if !has_vad_silence && is_time_glued_content(&left.word, &right.word, gap_at(words, i)) {
        return GLUED_WORD_COST;
    }
    if options.use_local_log_gap_rhythm {
        // P3 / R28 §3：基础代价只承载词法与粘着约束，剥离 vad_strength、GOOD_SILENCE_SEC
        // 以及 > GLUE_GAP_SEC 的停顿折减，避免与 F4-v2 奖励重复计分。
        // 若 VAD 已确认存在正静音，则不再按零间隙词间粘着加罚。
        if !has_vad_silence
            && let Some(gap) = gap_at(words, i)
            && gap <= GLUE_GAP_SEC
        {
            let g = gap.max(0.0);
            return GLUED_WORD_COST - ((GLUED_WORD_COST - WORD_COST) * g) / GLUE_GAP_SEC;
        }
        return WORD_COST;
    }
    if let Some(own) = ownership {
        let sil_sec = (own.by_boundary[i].full_ms as f64) / 1000.0;
        if sil_sec > 0.0 {
            return 2.0 - super::vad_align::vad_strength(sil_sec);
        }
    } else if let Some((l_end, r_start)) = boundary_at(words, i)
        && vad_index.crosses_silence(l_end, r_start)
    {
        let sil = vad_index.silence_duration_sec(l_end, r_start);
        return 2.0 - super::vad_align::vad_strength(sil);
    }

    if let Some(gap) = gap_at(words, i)
        && gap >= GOOD_SILENCE_SEC
    {
        return 2.0 - 0.5 * (gap - GOOD_SILENCE_SEC).min(0.9) / 0.9;
    }

    lexical_cut_cost(gap_at(words, i))
}

fn is_quality_cut_boundary(
    words: &[WordTokenDto],
    i: usize,
    profile: &dyn LanguageProfile,
    vad_index: &SpeechSegmentIndex,
    options: LayoutOptions,
    ownership: Option<&SilenceOwnership>,
) -> bool {
    let Some(left) = words.get(i) else {
        return false;
    };
    let Some(right) = words.get(i + 1) else {
        return false;
    };

    if ends_with_opening_punctuation(&left.word) || starts_with_closing_punctuation(&right.word) {
        return false;
    }
    if !options.narrow_numeric && numeric_continuation(&left.word, &right.word, false) {
        return false;
    }
    let terminal_hit = has_break_terminal_punctuation(&left.word)
        && !(profile.uses_punkt_sentence_boundary()
            && super::semantic::should_suppress_question_bang_split(words, i));
    if options.narrow_numeric && terminal_hit {
        return true;
    }
    if options.narrow_numeric && numeric_continuation(&left.word, &right.word, true) {
        return false;
    }
    if is_japanese_lexical_bind(&left.word, &right.word) {
        return false;
    }
    let next2 = peek_word(words, i + 2);
    if terminal_hit {
        return true;
    }
    if spoken_end_at(words, i) {
        return true;
    }
    if ends_with_soft_punctuation(&left.word) {
        return true;
    }
    if is_discourse_marker_comma(&left.word) {
        return false;
    }
    if is_comma(&left.word) {
        return true;
    }
    if is_line_start_bound_particle(&right.word) && !is_split_hai(&right.word, next2) {
        return false;
    }
    if is_open_genitive_link(&left.word, &right.word)
        || is_case_particle_before_predicate(&left.word, &right.word)
    {
        return false;
    }

    if is_weak_cue_ending(&left.word, profile.connectors()) {
        return false;
    }
    if is_phrase_close_particle(&left.word) {
        return true;
    }
    if is_function_word_left(&left.word, profile.function_words_left()) {
        return false;
    }
    if is_connector_like(&right.word, profile.connectors())
        && !is_connector_like(&left.word, profile.connectors())
        && !is_bound_connector(&left.word, &right.word, profile.connectors())
    {
        return true;
    }
    if is_split_connector_pair(&right.word, next2, profile.connectors())
        && !is_connector_like(&left.word, profile.connectors())
    {
        return true;
    }
    if is_time_glued_content(&left.word, &right.word, gap_at(words, i)) {
        return false;
    }

    if let Some(own) = ownership {
        if (own.by_boundary[i].full_ms as f64) / 1000.0 >= VAD_QUALITY_SILENCE_SEC {
            return true;
        }
    } else if let Some((l_end, r_start)) = boundary_at(words, i)
        && vad_index.crosses_silence(l_end, r_start)
        && vad_index.silence_duration_sec(l_end, r_start) >= VAD_QUALITY_SILENCE_SEC
    {
        return true;
    }
    if let Some(gap) = gap_at(words, i)
        && gap >= GOOD_SILENCE_SEC
    {
        return true;
    }
    false
}

#[allow(clippy::too_many_arguments)]
fn is_strong_silence_cut_boundary(
    words: &[WordTokenDto],
    i: usize,
    profile: &dyn LanguageProfile,
    vad_index: &SpeechSegmentIndex,
    left_units: f64,
    right_units: f64,
    rhythm: RhythmConfig,
    options: LayoutOptions,
    ownership: Option<&SilenceOwnership>,
) -> bool {
    let Some(left) = words.get(i) else {
        return false;
    };
    let Some(right) = words.get(i + 1) else {
        return false;
    };

    let pause = pause_at_with_ownership(words, i, vad_index, ownership);
    let strong_pause = is_strong_pause(pause, rhythm);
    let min_side = if profile.is_char_based() { 6.0 } else { 4.0 };
    if !strong_pause && (left_units < min_side || right_units < min_side) {
        return false;
    }

    if ends_with_opening_punctuation(&left.word) || starts_with_closing_punctuation(&right.word) {
        return false;
    }
    if numeric_continuation(&left.word, &right.word, options.narrow_numeric) {
        return false;
    }
    if is_japanese_lexical_bind(&left.word, &right.word) {
        return false;
    }
    let next2 = peek_word(words, i + 2);
    if is_line_start_bound_particle(&right.word) && !is_split_hai(&right.word, next2) {
        return false;
    }
    if is_open_genitive_link(&left.word, &right.word)
        || is_case_particle_before_predicate(&left.word, &right.word)
    {
        return false;
    }
    if is_function_word_left(&left.word, profile.function_words_left()) {
        return false;
    }

    if is_function_word_left(&right.word, profile.function_words_left())
        && !left.word.chars().any(|c| {
            matches!(
                c,
                ',' | '，'
                    | '、'
                    | ';'
                    | '；'
                    | ':'
                    | '：'
                    | '.'
                    | '。'
                    | '!'
                    | '！'
                    | '?'
                    | '？'
                    | '…'
            )
        })
    {
        return false;
    }
    if is_time_glued_content(&left.word, &right.word, gap_at(words, i)) {
        return false;
    }

    if is_discourse_marker_comma(&left.word) {
        return pause >= DISCOURSE_MARKER_BREAK_SEC;
    }
    if ends_with_soft_punctuation(&left.word) {
        return true;
    }
    if is_comma(&left.word) {
        return true;
    }
    if is_cjk_micro_split_without_vad_silence(left, right, vad_index) {
        return false;
    }
    pause >= rhythm.pause_break
}

fn is_force_preferred_cut(
    words: &[WordTokenDto],
    i: usize,
    profile: &dyn LanguageProfile,
    _vad_index: &SpeechSegmentIndex,
    options: LayoutOptions,
) -> bool {
    let Some(left) = words.get(i) else {
        return false;
    };
    let Some(right) = words.get(i + 1) else {
        return false;
    };

    if ends_with_opening_punctuation(&left.word) || starts_with_closing_punctuation(&right.word) {
        return false;
    }
    if !options.narrow_numeric && numeric_continuation(&left.word, &right.word, false) {
        return false;
    }
    let terminal_hit = has_break_terminal_punctuation(&left.word)
        && !(profile.uses_punkt_sentence_boundary()
            && super::semantic::should_suppress_question_bang_split(words, i));
    if options.narrow_numeric && terminal_hit {
        return true;
    }
    if options.narrow_numeric && numeric_continuation(&left.word, &right.word, true) {
        return false;
    }
    if is_japanese_lexical_bind(&left.word, &right.word) {
        return false;
    }
    let next2 = peek_word(words, i + 2);
    if is_line_start_bound_particle(&right.word) && !is_split_hai(&right.word, next2) {
        return false;
    }
    if is_open_genitive_link(&left.word, &right.word)
        || is_case_particle_before_predicate(&left.word, &right.word)
    {
        return false;
    }
    if is_weak_cue_ending(&left.word, profile.connectors()) {
        return false;
    }
    if is_function_word_left(&left.word, profile.function_words_left()) {
        return false;
    }
    if is_time_glued_content(&left.word, &right.word, gap_at(words, i)) {
        return false;
    }

    if terminal_hit {
        return true;
    }
    if spoken_end_at(words, i) {
        return true;
    }

    if ends_with_soft_punctuation(&left.word) {
        return true;
    }
    if is_comma(&left.word) && !is_discourse_marker_comma(&left.word) {
        return true;
    }
    false
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_subtitle_layout_split_points(
    words: &[WordTokenDto],
    semantic_spans: &[(usize, usize)],
    profile: &dyn LanguageProfile,
    preset: SubtitleLengthPreset,
    vad_index: &SpeechSegmentIndex,
    rhythm: RhythmConfig,
) -> Vec<(usize, SplitReason)> {
    build_subtitle_layout_split_points_with_options(
        words,
        semantic_spans,
        profile,
        preset,
        vad_index,
        rhythm,
        LayoutOptions::legacy_p0(),
        None,
        None,
        None,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_subtitle_layout_split_points_with_options(
    words: &[WordTokenDto],
    semantic_spans: &[(usize, usize)],
    profile: &dyn LanguageProfile,
    preset: SubtitleLengthPreset,
    vad_index: &SpeechSegmentIndex,
    rhythm: RhythmConfig,
    options: LayoutOptions,
    ownership: Option<&SilenceOwnership>,
    local_rhythm: Option<&LocalRhythmField>,
    soft_may_cuts: Option<&std::collections::HashMap<usize, f64>>,
    diag: Option<&mut Vec<BoundaryDiagRow>>,
) -> Vec<(usize, SplitReason)> {
    if words.len() < 2 {
        return Vec::new();
    }
    let Some(budget) = SpanBudget::for_profile(profile, preset) else {
        return Vec::new();
    };

    split_with_budget(
        words,
        semantic_spans,
        profile,
        budget,
        vad_index,
        rhythm,
        options,
        ownership,
        local_rhythm,
        soft_may_cuts,
        diag,
    )
}

#[allow(clippy::too_many_arguments)]
fn split_with_budget(
    words: &[WordTokenDto],
    semantic_spans: &[(usize, usize)],
    profile: &dyn LanguageProfile,
    budget: SpanBudget,
    vad_index: &SpeechSegmentIndex,
    rhythm: RhythmConfig,
    options: LayoutOptions,
    ownership: Option<&SilenceOwnership>,
    local_rhythm: Option<&LocalRhythmField>,
    soft_may_cuts: Option<&std::collections::HashMap<usize, f64>>,
    mut diag: Option<&mut Vec<BoundaryDiagRow>>,
) -> Vec<(usize, SplitReason)> {
    let mut out = Vec::<(usize, SplitReason)>::new();
    for &(span_start, span_end) in semantic_spans {
        if span_start >= words.len() || span_end >= words.len() || span_start >= span_end {
            continue;
        }
        if let Some(cuts) = dp_split_span(
            words,
            span_start,
            span_end,
            profile,
            &budget,
            vad_index,
            rhythm,
            options,
            ownership,
            local_rhythm,
            soft_may_cuts,
            diag.as_deref_mut(),
        ) {
            for cut in cuts {
                out.push((cut.index, cut.reason));
            }
        }
    }
    out
}

#[cfg(test)]
pub(super) fn build_subtitle_layout_split_points_text_only(
    units: &[&str],
    semantic_spans: &[(usize, usize)],
    profile: &dyn LanguageProfile,
    preset: SubtitleLengthPreset,
) -> Vec<(usize, SplitReason)> {
    build_subtitle_layout_split_points_text_only_with_limit(
        units,
        semantic_spans,
        profile,
        profile.source_limit(preset),
    )
}

pub(super) fn build_subtitle_layout_split_points_text_only_with_limit(
    units: &[&str],
    semantic_spans: &[(usize, usize)],
    profile: &dyn LanguageProfile,
    limit: u32,
) -> Vec<(usize, SplitReason)> {
    let Some(budget) = SpanBudget::for_custom_limit(profile, limit) else {
        return vec![];
    };
    if units.len() < 2 {
        return Vec::new();
    }
    let words: Vec<WordTokenDto> = units.iter().map(|u| WordTokenDto::untimed(*u)).collect();

    let no_vad = SpeechSegmentIndex::new(Vec::new());

    split_with_budget(
        &words,
        semantic_spans,
        profile,
        budget,
        &no_vad,
        RhythmConfig::default(),
        LayoutOptions::legacy_p0(),
        None,
        None,
        None,
        None,
    )
}

struct DpCut {
    index: usize,
    reason: SplitReason,
}

#[derive(Debug, Clone, Copy)]
struct HardLimits {
    target: f64,

    max_unit: f64,
    char: f64,
}

impl HardLimits {
    fn valid(&self, token_count: usize, units: f64, chars: f64) -> bool {
        if token_count <= 1 {
            return true;
        }
        if units > self.max_unit {
            return false;
        }
        if self.char.is_finite() && chars > self.char {
            return false;
        }
        true
    }
    fn char_limited(&self) -> bool {
        self.char.is_finite()
    }
}

struct SpanBudget {
    limit: f64,

    char_limit: f64,

    grace: f64,

    force_ceiling: f64,

    max_duration: f64,
}

fn max_cue_duration_for_preset(preset: SubtitleLengthPreset) -> f64 {
    match preset {
        SubtitleLengthPreset::Short => 6.5,
        SubtitleLengthPreset::Standard => 6.5,
        SubtitleLengthPreset::Loose => 8.0,
    }
}

impl SpanBudget {
    fn for_custom_limit(profile: &dyn LanguageProfile, limit: u32) -> Option<Self> {
        let limit = f64::from(limit);
        (limit > 0.).then(|| Self {
            limit,
            char_limit: if profile.is_char_based() {
                f64::INFINITY
            } else {
                limit * 5.5
            },
            grace: 0.,
            force_ceiling: limit,
            max_duration: max_cue_duration_for_preset(SubtitleLengthPreset::Standard),
        })
    }

    fn for_profile(profile: &dyn LanguageProfile, preset: SubtitleLengthPreset) -> Option<Self> {
        let limit = f64::from(profile.source_limit(preset));
        if limit <= 0.0 {
            return None;
        }
        Some(Self {
            limit,
            char_limit: profile.source_char_limit(preset),
            grace: profile.length_grace_units(),
            force_ceiling: profile.force_unit_ceiling(limit),
            max_duration: max_cue_duration_for_preset(preset),
        })
    }
}

#[allow(clippy::too_many_arguments)]
fn subspan_has_strong_candidate(
    words: &[WordTokenDto],
    sub_start: usize,
    sub_end: usize,
    profile: &dyn LanguageProfile,
    vad_index: &SpeechSegmentIndex,
    sub_prefix: &[f64],
    rhythm: RhythmConfig,
    options: LayoutOptions,
    ownership: Option<&SilenceOwnership>,
) -> bool {
    let sub_n = sub_end.saturating_sub(sub_start) + 1;
    if sub_n < 2 {
        return false;
    }
    let total = sub_prefix[sub_n];
    (1..sub_n).any(|k| {
        let boundary_idx = sub_start + k - 1;
        // 要求同一边界同时达到强停顿且通过资格检查，避免普通停顿或逗号子段误进 Force DP。
        is_strong_pause(
            pause_at_with_ownership(words, boundary_idx, vad_index, ownership),
            rhythm,
        ) && is_strong_silence_cut_boundary(
            words,
            boundary_idx,
            profile,
            vad_index,
            sub_prefix[k],
            total - sub_prefix[k],
            rhythm,
            options,
            ownership,
        )
    })
}

fn filter_legal_soft_may_cuts(
    words: &[WordTokenDto],
    profile: &dyn LanguageProfile,
    options: LayoutOptions,
    soft_may_cuts: Option<&std::collections::HashMap<usize, f64>>,
) -> std::collections::HashMap<usize, f64> {
    if !options.two_way_may_cut {
        return std::collections::HashMap::new();
    }
    let Some(raw) = soft_may_cuts else {
        return std::collections::HashMap::new();
    };
    raw.iter()
        .filter(|&(&idx, &cost)| {
            if !cost.is_finite() {
                return false;
            }
            let (Some(left), Some(right)) = (words.get(idx), words.get(idx + 1)) else {
                return false;
            };
            // R20 #3: 拒绝覆盖 Row 1 句末硬切或 Row 3 确定不可拆书写结构（开标点/闭标点/数字延续）。
            let terminal_hit = has_break_terminal_punctuation(&left.word)
                && !(profile.uses_punkt_sentence_boundary()
                    && super::semantic::should_suppress_question_bang_split(words, idx));
            if terminal_hit {
                return false;
            }
            !(ends_with_opening_punctuation(&left.word)
                || starts_with_closing_punctuation(&right.word)
                || numeric_continuation(&left.word, &right.word, options.narrow_numeric))
        })
        .map(|(&idx, &cost)| (idx, cost))
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn compute_backward_costs(
    words: &[WordTokenDto],
    start: usize,
    n: usize,
    prefix: &[f64],
    char_of: &dyn Fn(usize, usize) -> f64,
    budget: &SpanBudget,
    hard: &HardLimits,
    base_cost: &[f64],
    quality_ok: Option<&[bool]>,
    forbid_whole: bool,
    char_based: bool,
    pause_prefix: &[f64],
    local_rhythm: Option<&LocalRhythmField>,
    options: LayoutOptions,
) -> Vec<f64> {
    let mut bwd = vec![f64::INFINITY; n + 1];
    bwd[n] = 0.0;
    for j in (0..n).rev() {
        if base_cost[j].is_infinite() {
            continue;
        }
        if let Some(q) = quality_ok
            && j > 0
            && !q[j - 1]
        {
            continue;
        }
        for i in (j + 1)..=n {
            let token_count = i - j;
            let seg_units = prefix[i] - prefix[j];
            if token_count > 1 && seg_units > hard.max_unit {
                break;
            }
            if forbid_whole && j == 0 && i == n {
                continue;
            }
            let seg_chars = char_of(j, i - 1);
            if !hard.valid(token_count, seg_units, seg_chars) || bwd[i].is_infinite() {
                continue;
            }
            let seg_cost = candidate_transition_cost(
                words,
                start,
                j,
                i,
                seg_units,
                seg_chars,
                0.0,
                base_cost[j],
                budget,
                hard,
                char_based,
                pause_prefix,
                local_rhythm,
                options,
            );
            let total = seg_cost + bwd[i];
            if total < bwd[j] {
                bwd[j] = total;
            }
        }
    }
    bwd
}

#[allow(clippy::too_many_arguments)]
fn best_bypass_cost(
    words: &[WordTokenDto],
    start: usize,
    n: usize,
    k: usize,
    prefix: &[f64],
    char_of: &dyn Fn(usize, usize) -> f64,
    budget: &SpanBudget,
    hard: &HardLimits,
    base_cost: &[f64],
    quality_ok: Option<&[bool]>,
    forbid_whole: bool,
    char_based: bool,
    pause_prefix: &[f64],
    local_rhythm: Option<&LocalRhythmField>,
    options: LayoutOptions,
    dp: &[f64],
    bwd: &[f64],
) -> Option<f64> {
    let mut best = f64::INFINITY;
    for j in (0..k).rev() {
        if dp[j].is_infinite() || base_cost[j].is_infinite() {
            continue;
        }
        if let Some(q) = quality_ok
            && j > 0
            && !q[j - 1]
        {
            continue;
        }
        if prefix[k + 1] - prefix[j] > hard.max_unit {
            break;
        }
        for i in (k + 1)..=n {
            let token_count = i - j;
            let seg_units = prefix[i] - prefix[j];
            if token_count > 1 && seg_units > hard.max_unit {
                break;
            }
            if forbid_whole && j == 0 && i == n {
                continue;
            }
            let seg_chars = char_of(j, i - 1);
            if !hard.valid(token_count, seg_units, seg_chars) || bwd[i].is_infinite() {
                continue;
            }
            let total = candidate_transition_cost(
                words,
                start,
                j,
                i,
                seg_units,
                seg_chars,
                dp[j],
                base_cost[j],
                budget,
                hard,
                char_based,
                pause_prefix,
                local_rhythm,
                options,
            ) + bwd[i];
            if total < best {
                best = total;
            }
        }
    }
    best.is_finite().then_some(best)
}

#[allow(clippy::too_many_arguments)]
fn record_dp_diag(
    rows: &mut [BoundaryDiagRow],
    words: &[WordTokenDto],
    start: usize,
    n: usize,
    prefix: &[f64],
    char_of: &dyn Fn(usize, usize) -> f64,
    budget: &SpanBudget,
    hard: &HardLimits,
    base_cost: &[f64],
    quality_ok: Option<&[bool]>,
    forbid_whole: bool,
    whole_span_reachable: bool,
    char_based: bool,
    pause_prefix: &[f64],
    local_rhythm: Option<&LocalRhythmField>,
    options: LayoutOptions,
    dp: &[f64],
    cuts_rel: &[usize],
) {
    let bwd = compute_backward_costs(
        words,
        start,
        n,
        prefix,
        char_of,
        budget,
        hard,
        base_cost,
        quality_ok,
        forbid_whole,
        char_based,
        pause_prefix,
        local_rhythm,
        options,
    );
    let selected: std::collections::HashSet<usize> = cuts_rel.iter().copied().collect();
    for (k, &cost) in base_cost.iter().enumerate().take(n).skip(1) {
        let Some(row) = rows.get_mut(start + k - 1) else {
            continue;
        };
        let q_ok = quality_ok.is_none_or(|q| q[k - 1]);
        let local_ok = cost.is_finite() && q_ok;
        let with_cut =
            (local_ok && dp[k].is_finite() && bwd[k].is_finite()).then_some(dp[k] + bwd[k]);
        let without_cut = best_bypass_cost(
            words,
            start,
            n,
            k,
            prefix,
            char_of,
            budget,
            hard,
            base_cost,
            quality_ok,
            forbid_whole,
            char_based,
            pause_prefix,
            local_rhythm,
            options,
            dp,
            &bwd,
        );
        let reason = if with_cut.is_none() {
            if !cost.is_finite() || !q_ok {
                Some("not_candidate")
            } else if !dp[k].is_finite() {
                Some("no_fwd_path")
            } else {
                Some("no_bwd_path")
            }
        } else if without_cut.is_none() {
            if forbid_whole {
                Some("forbid_whole")
            } else {
                Some("no_bypass_segment")
            }
        } else {
            None
        };
        row.base_cost = Some(cost);
        row.local_candidate_ok = local_ok;
        row.dp_path_reachable = with_cut.is_some();
        row.whole_span_reachable = whole_span_reachable;
        row.best_cost_with_cut = with_cut;
        row.best_cost_without_cut = without_cut;
        row.dp_selected = selected.contains(&k);
        row.unreach_reason = reason;
    }
}

#[allow(clippy::too_many_arguments)]
fn dp_split_span(
    words: &[WordTokenDto],
    start: usize,
    end: usize,
    profile: &dyn LanguageProfile,
    budget: &SpanBudget,
    vad_index: &SpeechSegmentIndex,
    rhythm: RhythmConfig,
    options: LayoutOptions,
    ownership: Option<&SilenceOwnership>,
    local_rhythm: Option<&LocalRhythmField>,
    soft_may_cuts: Option<&std::collections::HashMap<usize, f64>>,
    mut diag: Option<&mut Vec<BoundaryDiagRow>>,
) -> Option<Vec<DpCut>> {
    let n = end - start + 1;
    if n < 2 {
        return Some(Vec::new());
    }
    let legal_soft = filter_legal_soft_may_cuts(words, profile, options, soft_may_cuts);
    let legal_soft_ref = (!legal_soft.is_empty()).then_some(&legal_soft);

    let span_text: String = words[start..=end].iter().map(|w| w.word.as_str()).collect();
    let advisor = profile.word_boundary_advisor(&span_text);
    let mut byte_offset = vec![0usize; n + 1];
    let mut acc = 0usize;
    for k in 0..n {
        acc += words[start + k].word.len();
        byte_offset[k + 1] = acc;
    }

    let mut prefix = vec![0.0_f64; n + 1];
    for k in 0..n {
        prefix[k + 1] = prefix[k] + profile.token_units(&words[start + k].word);
    }

    let hard = HardLimits {
        target: budget.limit,
        max_unit: budget.force_ceiling.max(budget.limit),
        char: budget.char_limit,
    };
    let prefix_chars = hard
        .char_limited()
        .then(|| PrefixDisplayChars::new(&words[start..=end]));
    let char_of = |a: usize, b: usize| -> f64 {
        match &prefix_chars {
            Some(pc) => pc.len(a, b),
            None => 0.0,
        }
    };

    let total_units = prefix[n];
    let total_chars = char_of(0, n - 1);

    let within_target =
        total_units <= hard.target && (!hard.char_limited() || total_chars <= hard.char);

    let in_grace = total_units <= hard.target + budget.grace
        && (!hard.char_limited() || total_chars <= hard.char + LENGTH_GRACE_CHARS);
    let span_duration = words_duration(words, start, end).unwrap_or(0.0);
    let mode = if span_duration > budget.max_duration {
        DpMode::Force
    } else if within_target {
        DpMode::VadInsideBudget
    } else if in_grace {
        DpMode::Quality
    } else {
        DpMode::Force
    };

    let char_based = profile.is_char_based();

    if mode == DpMode::Force {
        let min_side = if profile.is_char_based() { 6.0 } else { 4.0 };
        let preferred_rel: Vec<usize> = (1..n)
            .filter(|&k| {
                let left_u = prefix[k];
                let right_u = prefix[n] - prefix[k];
                left_u >= min_side
                    && right_u >= min_side
                    && is_force_preferred_cut(words, start + k - 1, profile, vad_index, options)
            })
            .collect();
        if !preferred_rel.is_empty() {
            let mut bounds = vec![0usize];
            bounds.extend(preferred_rel.iter().copied());
            bounds.push(n);
            if let Some(rows) = diag.as_deref_mut() {
                for &k in &preferred_rel {
                    if let Some(row) = rows.get_mut(start + k - 1) {
                        row.base_cost = Some(0.0);
                        row.local_candidate_ok = true;
                        row.dp_path_reachable = true;
                        row.whole_span_reachable = false;
                        row.dp_selected = true;
                        row.unreach_reason = Some("force_preferred");
                    }
                }
            }
            let mut out: Vec<DpCut> = preferred_rel
                .iter()
                .map(|&k| DpCut {
                    index: start + k - 1,
                    reason: SplitReason::SubtitleLayout,
                })
                .collect();
            for w in bounds.windows(2) {
                let a = w[0];
                let b = w[1];
                if b <= a + 1 {
                    continue;
                }
                let sub_n = b - a;
                let sub_units = prefix[b] - prefix[a];
                let sub_chars = char_of(a, b - 1);
                let sub_duration = words_duration(words, start + a, start + b - 1).unwrap_or(0.0);
                let mut sub_prefix = vec![0.0_f64; sub_n + 1];
                for k in 0..sub_n {
                    sub_prefix[k + 1] = prefix[a + k + 1] - prefix[a];
                }
                let exceeds_budget = sub_units > hard.max_unit
                    || (hard.char_limited() && sub_chars > hard.char)
                    || sub_duration > budget.max_duration;
                let contains_strong_candidate = subspan_has_strong_candidate(
                    words,
                    start + a,
                    start + b - 1,
                    profile,
                    vad_index,
                    &sub_prefix,
                    rhythm,
                    options,
                    ownership,
                );
                // R20 #3: Force 子段若含合法软候选，也必须进入 DP 比较而不是提前返回。
                let contains_soft_candidate = legal_soft_ref
                    .is_some_and(|m| (1..sub_n).any(|k| m.contains_key(&(start + a + k - 1))));
                if !(exceeds_budget || contains_strong_candidate || contains_soft_candidate) {
                    if let Some(rows) = diag.as_deref_mut() {
                        for k in 1..sub_n {
                            if let Some(row) = rows.get_mut(start + a + k - 1) {
                                row.local_candidate_ok = false;
                                row.dp_path_reachable = false;
                                row.whole_span_reachable = true;
                                row.unreach_reason = Some("force_subspan_skipped");
                            }
                        }
                    }
                    continue;
                }
                let mut sub_byte = vec![0usize; sub_n + 1];
                let mut acc = 0usize;
                for k in 0..sub_n {
                    acc += words[start + a + k].word.len();
                    sub_byte[k + 1] = acc;
                }
                let sub_text: String = words[start + a..start + b]
                    .iter()
                    .map(|w| w.word.as_str())
                    .collect();
                let sub_advisor = profile.word_boundary_advisor(&sub_text);
                let sub_base = compute_base_costs(
                    words,
                    start + a,
                    start + b - 1,
                    vad_index,
                    profile,
                    &sub_advisor,
                    &sub_byte,
                    options,
                    ownership,
                    legal_soft_ref,
                );
                if let Some(extra) = dp_split_span_ungated_force(
                    words,
                    start + a,
                    start + b - 1,
                    profile,
                    budget,
                    vad_index,
                    &sub_prefix,
                    &|i, j| char_of(a + i, a + j),
                    &hard,
                    &sub_base,
                    &sub_advisor,
                    &sub_byte,
                    sub_n,
                    char_based,
                    rhythm,
                    options,
                    ownership,
                    local_rhythm,
                    diag.as_deref_mut(),
                ) {
                    out.extend(extra);
                }
            }
            out.sort_by_key(|c| c.index);
            out.dedup_by_key(|c| c.index);
            return Some(out);
        }

        let force_base = compute_base_costs(
            words,
            start,
            end,
            vad_index,
            profile,
            &advisor,
            &byte_offset,
            options,
            ownership,
            legal_soft_ref,
        );
        return dp_split_span_ungated_force(
            words,
            start,
            end,
            profile,
            budget,
            vad_index,
            &prefix,
            &char_of,
            &hard,
            &force_base,
            &advisor,
            &byte_offset,
            n,
            char_based,
            rhythm,
            options,
            ownership,
            local_rhythm,
            diag,
        );
    }

    let base_cost = compute_base_costs(
        words,
        start,
        end,
        vad_index,
        profile,
        &advisor,
        &byte_offset,
        options,
        ownership,
        legal_soft_ref,
    );

    let mut quality_ok: Vec<bool> = (1..n)
        .map(|k| {
            let i = start + k - 1;
            match mode {
                DpMode::VadInsideBudget => is_strong_silence_cut_boundary(
                    words,
                    i,
                    profile,
                    vad_index,
                    prefix[k],
                    prefix[n] - prefix[k],
                    rhythm,
                    options,
                    ownership,
                ),
                DpMode::Quality | DpMode::Force => {
                    is_quality_cut_boundary(words, i, profile, vad_index, options, ownership)
                }
            }
        })
        .collect();
    // P1: 拆分“可参与 DP 比较”（quality_ok）与“删除整段保留方案”（quality_forbid_whole）。
    // R22: 仅当当前受质量门约束的分段内部含合法软候选时，其余词界必须同时通过原质量门且
    // 基础代价有限才允许否决整段；无合法软候选的分段与 P0 行为保持完全一致。
    let span_has_legal_soft =
        legal_soft_ref.is_some_and(|m| (1..n).any(|k| m.contains_key(&(start + k - 1))));
    let mut quality_forbid_whole = quality_ok.clone();
    if span_has_legal_soft && let Some(overrides) = legal_soft_ref {
        for k in 1..n {
            if overrides.contains_key(&(start + k - 1)) {
                quality_ok[k - 1] = true;
                quality_forbid_whole[k - 1] = false;
            } else if !base_cost[k].is_finite() {
                quality_forbid_whole[k - 1] = false;
            }
        }
    }

    let forbid_whole = !options.disable_quality_forbid_whole
        && mode.quality_gated()
        && quality_forbid_whole.iter().any(|ok| *ok);
    let whole_span_reachable = !forbid_whole && hard.valid(n, total_units, total_chars);

    let mut pause_prefix = vec![0.0_f64; n + 1];
    for k in 1..n {
        let pause = pause_at_with_ownership(words, start + k - 1, vad_index, ownership);
        pause_prefix[k] = pause_prefix[k - 1] + pause_inside_weight(pause, rhythm);
    }
    if n > 0 {
        pause_prefix[n] = pause_prefix[n.saturating_sub(1)];
    }

    let mut dp = vec![f64::INFINITY; n + 1];
    let mut prev = vec![0usize; n + 1];
    dp[0] = 0.0;

    for i in 1..=n {
        for j in (0..i).rev() {
            let token_count = i - j;
            let seg_units = prefix[i] - prefix[j];
            if token_count > 1 && seg_units > hard.max_unit {
                break;
            }
            let seg_chars = char_of(j, i - 1);
            if !hard.valid(token_count, seg_units, seg_chars) {
                continue;
            }
            if base_cost[j].is_infinite() || dp[j].is_infinite() {
                continue;
            }
            if mode.quality_gated() && j > 0 && j < n && !quality_ok[j - 1] {
                continue;
            }

            if forbid_whole && j == 0 && i == n {
                continue;
            }
            let cost = candidate_transition_cost(
                words,
                start,
                j,
                i,
                seg_units,
                seg_chars,
                dp[j],
                base_cost[j],
                budget,
                &hard,
                char_based,
                &pause_prefix,
                local_rhythm,
                options,
            );

            let better = if char_based {
                cost < dp[i]
            } else {
                cost <= dp[i]
            };
            if better {
                dp[i] = cost;
                prev[i] = j;
            }
        }
    }

    let mut cuts_rel: Vec<usize> = Vec::new();
    if dp[n].is_finite() {
        let mut cur = n;
        while cur > 0 {
            let p = prev[cur];
            if p > 0 {
                cuts_rel.push(p);
            }
            cur = p;
        }
        cuts_rel.reverse();
    }

    if let Some(rows) = diag {
        record_dp_diag(
            rows,
            words,
            start,
            n,
            &prefix,
            &char_of,
            budget,
            &hard,
            &base_cost,
            mode.quality_gated().then_some(quality_ok.as_slice()),
            forbid_whole,
            whole_span_reachable,
            char_based,
            &pause_prefix,
            local_rhythm,
            options,
            &dp,
            &cuts_rel,
        );
    }

    if dp[n].is_infinite() {
        return Some(Vec::new());
    }

    let merge_ok = |a: usize, b: usize| -> bool {
        hard.valid(b - a, prefix[b] - prefix[a], char_of(a, b - 1))
            && words_duration(words, start + a, start + b - 1)
                .is_none_or(|d| d <= budget.max_duration)
            && (pause_prefix[b - 1] - pause_prefix[a]) <= 0.0
    };
    absorb_short_fragments(
        &mut cuts_rel,
        &prefix,
        &char_of,
        n,
        &hard,
        &|cut_k| {
            should_keep_short_cut(words, start, cut_k, profile)
                || is_strong_silence_cut_boundary(
                    words,
                    start + cut_k - 1,
                    profile,
                    vad_index,
                    prefix[cut_k],
                    prefix[n] - prefix[cut_k],
                    rhythm,
                    options,
                    ownership,
                )
        },
        &merge_ok,
    );

    if mode.quality_gated() && !all_cuts_quality(&cuts_rel, &quality_ok) {
        return Some(Vec::new());
    }

    Some(
        cuts_rel
            .into_iter()
            .map(|k| DpCut {
                index: start + k - 1,
                reason: SplitReason::SubtitleLayout,
            })
            .collect(),
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DpMode {
    VadInsideBudget,

    Quality,

    Force,
}

impl DpMode {
    fn quality_gated(self) -> bool {
        matches!(self, Self::Quality | Self::VadInsideBudget)
    }
}

#[allow(clippy::too_many_arguments)]
fn dp_split_span_ungated_force(
    words: &[WordTokenDto],
    start: usize,
    end: usize,
    profile: &dyn LanguageProfile,
    budget: &SpanBudget,
    vad_index: &SpeechSegmentIndex,
    prefix: &[f64],
    char_of: &dyn Fn(usize, usize) -> f64,
    hard: &HardLimits,
    base_cost: &[f64],
    _advisor: &Advisor,
    _byte_offset: &[usize],
    n: usize,
    char_based: bool,
    rhythm: RhythmConfig,
    options: LayoutOptions,
    ownership: Option<&SilenceOwnership>,
    local_rhythm: Option<&LocalRhythmField>,
    diag: Option<&mut Vec<BoundaryDiagRow>>,
) -> Option<Vec<DpCut>> {
    let mut pause_prefix = vec![0.0_f64; n + 1];
    for k in 1..n {
        let pause = pause_at_with_ownership(words, start + k - 1, vad_index, ownership);
        pause_prefix[k] = pause_prefix[k - 1] + pause_inside_weight(pause, rhythm);
    }
    if n > 0 {
        pause_prefix[n] = pause_prefix[n.saturating_sub(1)];
    }
    let mut dp = vec![f64::INFINITY; n + 1];
    let mut prev = vec![0usize; n + 1];
    dp[0] = 0.0;

    for i in 1..=n {
        for j in (0..i).rev() {
            let token_count = i - j;
            let seg_units = prefix[i] - prefix[j];
            if token_count > 1 && seg_units > hard.max_unit {
                break;
            }
            let seg_chars = char_of(j, i - 1);
            if !hard.valid(token_count, seg_units, seg_chars) {
                continue;
            }
            if base_cost[j].is_infinite() || dp[j].is_infinite() {
                continue;
            }
            let cost = candidate_transition_cost(
                words,
                start,
                j,
                i,
                seg_units,
                seg_chars,
                dp[j],
                base_cost[j],
                budget,
                hard,
                char_based,
                &pause_prefix,
                local_rhythm,
                options,
            );
            let better = if char_based {
                cost < dp[i]
            } else {
                cost <= dp[i]
            };
            if better {
                dp[i] = cost;
                prev[i] = j;
            }
        }
    }

    let mut cuts_rel: Vec<usize> = Vec::new();
    if dp[n].is_finite() {
        let mut cur = n;
        while cur > 0 {
            let p = prev[cur];
            if p > 0 {
                cuts_rel.push(p);
            }
            cur = p;
        }
        cuts_rel.reverse();
    }

    if let Some(rows) = diag {
        let whole_ok = hard.valid(n, prefix[n], char_of(0, n - 1));
        record_dp_diag(
            rows,
            words,
            start,
            n,
            prefix,
            char_of,
            budget,
            hard,
            base_cost,
            None,
            false,
            whole_ok,
            char_based,
            &pause_prefix,
            local_rhythm,
            options,
            &dp,
            &cuts_rel,
        );
    }

    if dp[n].is_infinite() {
        return Some(greedy_cuts_by_hard_limit(
            words, start, end, prefix, char_of, hard, profile,
        ));
    }

    let merge_ok = |a: usize, b: usize| -> bool {
        hard.valid(b - a, prefix[b] - prefix[a], char_of(a, b - 1))
            && words_duration(words, start + a, start + b - 1)
                .is_none_or(|d| d <= budget.max_duration)
            && (pause_prefix[b - 1] - pause_prefix[a]) <= 0.0
    };
    absorb_short_fragments(
        &mut cuts_rel,
        prefix,
        char_of,
        n,
        hard,
        &|cut_k| {
            should_keep_short_cut(words, start, cut_k, profile)
                || is_strong_silence_cut_boundary(
                    words,
                    start + cut_k - 1,
                    profile,
                    vad_index,
                    prefix[cut_k],
                    prefix[n] - prefix[cut_k],
                    rhythm,
                    options,
                    ownership,
                )
        },
        &merge_ok,
    );

    Some(
        cuts_rel
            .into_iter()
            .map(|k| DpCut {
                index: start + k - 1,
                reason: SplitReason::SubtitleLayout,
            })
            .collect(),
    )
}

#[allow(clippy::too_many_arguments)]
fn compute_base_costs(
    words: &[WordTokenDto],
    start: usize,
    end: usize,
    vad_index: &SpeechSegmentIndex,
    profile: &dyn LanguageProfile,
    advisor: &Advisor,
    byte_offset: &[usize],
    options: LayoutOptions,
    ownership: Option<&SilenceOwnership>,
    soft_may_cuts: Option<&std::collections::HashMap<usize, f64>>,
) -> Vec<f64> {
    let n = end - start + 1;
    let mut base_cost = vec![FORBIDDEN_COST; n + 1];
    base_cost[0] = 0.0;
    for k in 1..n {
        let global_idx = start + k - 1;
        base_cost[k] = if options.two_way_may_cut
            && let Some(cost) = soft_may_cuts.and_then(|m| m.get(&global_idx)).copied()
        {
            cost
        } else {
            boundary_base_cost(
                words,
                global_idx,
                vad_index,
                profile,
                advisor,
                byte_offset[k],
                options,
                ownership,
            )
        };
    }
    base_cost[n] = 0.0;
    base_cost
}

fn all_cuts_quality(cuts_rel: &[usize], quality_ok: &[bool]) -> bool {
    cuts_rel
        .iter()
        .all(|&k| k > 0 && k - 1 < quality_ok.len() && quality_ok[k - 1])
}

fn peek_word(words: &[WordTokenDto], index: usize) -> &str {
    words.get(index).map(|w| w.word.as_str()).unwrap_or("")
}

fn spoken_end_at(words: &[WordTokenDto], i: usize) -> bool {
    let Some(left) = words.get(i) else {
        return false;
    };
    let prev = if i == 0 { "" } else { peek_word(words, i - 1) };
    is_japanese_spoken_end(
        prev,
        &left.word,
        peek_word(words, i + 1),
        peek_word(words, i + 2),
    )
}

fn should_keep_short_cut(
    words: &[WordTokenDto],
    start: usize,
    cut_k: usize,
    profile: &dyn LanguageProfile,
) -> bool {
    let left_idx = start + cut_k - 1;
    let right_idx = start + cut_k;
    let Some(left) = words.get(left_idx) else {
        return false;
    };
    let Some(right) = words.get(right_idx) else {
        return false;
    };
    let next2 = peek_word(words, right_idx + 1);
    if spoken_end_at(words, left_idx) {
        return true;
    }
    if is_split_connector_pair(&right.word, next2, profile.connectors()) {
        return true;
    }
    is_connector_like(&right.word, profile.connectors())
        && !is_connector_like(&left.word, profile.connectors())
        && !is_bound_connector(&left.word, &right.word, profile.connectors())
}

fn absorb_short_fragments(
    cuts_rel: &mut Vec<usize>,
    prefix: &[f64],
    _char_of: &dyn Fn(usize, usize) -> f64,
    n: usize,
    _hard: &HardLimits,
    keep_cut: &dyn Fn(usize) -> bool,
    merge_ok: &dyn Fn(usize, usize) -> bool,
) {
    loop {
        if cuts_rel.is_empty() {
            return;
        }
        let mut bounds: Vec<usize> = vec![0];
        bounds.extend(cuts_rel.iter().copied());
        bounds.push(n);
        let mut absorbed = false;
        for seg_idx in 0..bounds.len() - 1 {
            let a = bounds[seg_idx];
            let b = bounds[seg_idx + 1];
            let units = prefix[b] - prefix[a];
            if units <= 0.0 || units > MIN_FRAGMENT_UNITS {
                continue;
            }

            if seg_idx + 2 < bounds.len() && !keep_cut(b) {
                let c = bounds[seg_idx + 2];
                if merge_ok(a, c)
                    && let Some(ix) = cuts_rel.iter().position(|&k| k == b)
                {
                    cuts_rel.remove(ix);
                    absorbed = true;
                    break;
                }
            }

            if seg_idx > 0 && !keep_cut(a) {
                let z = bounds[seg_idx - 1];
                if merge_ok(z, b)
                    && let Some(ix) = cuts_rel.iter().position(|&k| k == a)
                {
                    cuts_rel.remove(ix);
                    absorbed = true;
                    break;
                }
            }
        }
        if !absorbed {
            return;
        }
    }
}

fn greedy_cuts_by_hard_limit(
    words: &[WordTokenDto],
    start: usize,
    end: usize,
    prefix: &[f64],
    char_of: &dyn Fn(usize, usize) -> f64,
    hard: &HardLimits,
    profile: &dyn LanguageProfile,
) -> Vec<DpCut> {
    let n = end - start + 1;
    let mut cuts: Vec<usize> = Vec::new();
    let mut seg_start = 0usize;
    let mut i = 1usize;
    while i < n {
        let units = prefix[i + 1] - prefix[seg_start];
        let tokens = i + 1 - seg_start;
        let chars = char_of(seg_start, i);

        if tokens <= 1 || hard.valid(tokens, units, chars) {
            i += 1;
            continue;
        }

        let overflow_left = words[start + i - 1].word.as_str();
        let overflow_right = words[start + i].word.as_str();
        let overflow_gap = gap_at(words, start + i - 1);
        let overflow_next2 = peek_word(words, start + i + 1);
        let emergency = units > hard.max_unit + 8.0;
        let structural_hold = (is_line_start_bound_particle(overflow_right)
            && !is_split_hai(overflow_right, overflow_next2))
            || is_open_genitive_link(overflow_left, overflow_right)
            || is_case_particle_before_predicate(overflow_left, overflow_right)
            || is_japanese_lexical_bind(overflow_left, overflow_right)
            || is_time_glued_content(overflow_left, overflow_right, overflow_gap);
        if structural_hold && !emergency {
            i += 1;
            continue;
        }
        if emergency && is_japanese_orthographic_bind(overflow_left, overflow_right) {
            i += 1;
            continue;
        }

        let mut punct_cut: Option<usize> = None;
        for k in (seg_start + 1..=i).rev() {
            let left = words[start + k - 1].word.as_str();
            if (ends_with_soft_punctuation(left) || is_comma(left))
                && !is_discourse_marker_comma(left)
                && !is_weak_cue_ending(left, profile.connectors())
            {
                punct_cut = Some(k);
                break;
            }
        }

        let mut cut = punct_cut.unwrap_or(i);
        let mut glue_steps = 0;
        while cut > seg_start + 1 {
            let left = words[start + cut - 1].word.as_str();
            let right = words[start + cut].word.as_str();
            if is_function_word_left(left, profile.function_words_left())
                || is_japanese_orthographic_bind(left, right)
                || (punct_cut.is_none() && is_weak_cue_ending(left, profile.connectors()))
            {
                cut -= 1;
                continue;
            }
            let glued = is_single_cjk_char_token(left)
                && is_single_cjk_char_token(right)
                && gap_at(words, start + cut - 1)
                    .map(|g| g <= GLUE_GAP_SEC)
                    .unwrap_or(false);
            if glued && glue_steps < 2 {
                cut -= 1;
                glue_steps += 1;
                continue;
            }
            break;
        }
        cuts.push(cut);
        seg_start = cut;
        i = cut;
    }
    cuts.into_iter()
        .map(|k| DpCut {
            index: start + k - 1,
            reason: SplitReason::SubtitleLayout,
        })
        .collect()
}

fn is_single_cjk_char_token(token: &str) -> bool {
    let t = strip_token(token);
    let mut chars = t.chars();
    let Some(c) = chars.next() else { return false };
    if chars.next().is_some() {
        return false;
    }
    let v = c as u32;
    (0x3040..=0x30ff).contains(&v)
        || (0x3400..=0x4dbf).contains(&v)
        || (0x4e00..=0x9fff).contains(&v)
        || (0xf900..=0xfaff).contains(&v)
        || (0xac00..=0xd7af).contains(&v)
}

fn ends_with_opening_punctuation(token: &str) -> bool {
    token
        .trim_end()
        .chars()
        .last()
        .map(is_opening_punctuation)
        .unwrap_or(false)
}

fn starts_with_closing_punctuation(token: &str) -> bool {
    token
        .trim_start()
        .chars()
        .next()
        .map(is_closing_punctuation)
        .unwrap_or(false)
}

fn ends_with_soft_punctuation(token: &str) -> bool {
    token
        .trim_end()
        .chars()
        .last()
        .map(is_soft_punctuation)
        .unwrap_or(false)
}

fn is_comma(token: &str) -> bool {
    let ch = token.trim_end().chars().last();
    matches!(ch, Some(',') | Some('，') | Some('、'))
}

struct PrefixDisplayChars {
    prefix: Vec<usize>,
    space_before: Vec<u8>,
    next_non_empty: Vec<usize>,
}

impl PrefixDisplayChars {
    fn new(words: &[WordTokenDto]) -> Self {
        let n = words.len();
        let mut prefix = vec![0usize; n + 1];
        let mut space_before = vec![0u8; n];
        let mut is_non_empty = vec![false; n];
        let mut any_seen = false;
        let mut prev_has_spacing_word = false;
        let mut prev_allows_space_after = false;
        for (k, word) in words.iter().enumerate() {
            if let Some((char_len, has_spacing, allows_after, opens_tight)) =
                super::util::tightened_char_metrics(&word.word)
            {
                let sb = usize::from(
                    any_seen
                        && has_spacing
                        && (prev_has_spacing_word || prev_allows_space_after)
                        && !opens_tight,
                );
                space_before[k] = sb as u8;
                prefix[k + 1] = prefix[k] + sb + char_len;
                is_non_empty[k] = true;
                any_seen = true;
                prev_has_spacing_word = has_spacing;
                prev_allows_space_after = allows_after;
            } else {
                prefix[k + 1] = prefix[k];
            }
        }
        let mut next_non_empty = vec![n; n];
        let mut next = n;
        for k in (0..n).rev() {
            if is_non_empty[k] {
                next = k;
            }
            next_non_empty[k] = next;
        }
        Self {
            prefix,
            space_before,
            next_non_empty,
        }
    }

    fn len(&self, a: usize, b: usize) -> f64 {
        if a > b || a >= self.next_non_empty.len() {
            return 0.0;
        }
        let b_clamped = b.min(self.next_non_empty.len() - 1);
        let first = self.next_non_empty[a];
        if first > b_clamped {
            return 0.0;
        }
        (self.prefix[b_clamped + 1] - self.prefix[a] - usize::from(self.space_before[first])) as f64
    }
}

#[cfg(test)]
fn display_chars(words: &[WordTokenDto]) -> f64 {
    super::util::join_words(words.iter().map(|w| w.word.as_str()))
        .chars()
        .count() as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hard_limits_validate_both_axes() {
        let hard = HardLimits {
            target: 2.0,
            max_unit: 2.0,
            char: 12.0,
        };

        assert!(hard.valid(1, 5.0, 60.0));

        assert!(!hard.valid(2, 5.0, 60.0));

        assert!(!hard.valid(2, 1.0, 13.0));

        assert!(hard.valid(2, 1.0, 10.0));

        let uncapped = HardLimits {
            target: 2.0,
            max_unit: 2.0,
            char: f64::INFINITY,
        };
        assert!(uncapped.valid(2, 1.0, 10_000.0));
        assert!(!uncapped.valid(2, 3.0, 0.0));
    }

    #[test]
    fn pause_at_uses_full_vad_silence_when_words_intrude_into_silence() {
        let vad = SpeechSegmentIndex::new(vec![(0.0, 1.0), (3.0, 5.0)]);
        let words = vec![
            WordTokenDto {
                start: 1.6,
                end: 1.8,
                word: "Now,".into(),
            },
            WordTokenDto {
                start: 2.2,
                end: 2.4,
                word: "what".into(),
            },
        ];
        // 词间 gap 仅 0.4s，但中点 2.0s 落在完整 VAD 静音 [1.0, 3.0]（2.0s）内。
        assert!((pause_at(&words, 0, &vad) - 2.0).abs() < 1e-9);
    }

    #[test]
    fn cjk_micro_tail_does_not_block_comma_or_soft_punct_boundary() {
        let profile = super::super::profile::profile_for_lang("zh");
        let single_vad = SpeechSegmentIndex::new(vec![(0.0, 10.0)]);
        let rhythm = RhythmConfig::default();

        for left_word in ["说，", "字；"] {
            let words = vec![
                WordTokenDto {
                    start: 0.0,
                    end: 0.5,
                    word: left_word.into(),
                },
                WordTokenDto {
                    start: 2.0,
                    end: 2.07,
                    word: "女。".into(),
                },
            ];
            assert!(
                is_strong_silence_cut_boundary(
                    &words,
                    0,
                    profile.as_ref(),
                    &single_vad,
                    2.0,
                    1.0,
                    rhythm,
                    LayoutOptions::legacy_p0(),
                    None,
                ),
                "punctuation boundary must stay eligible even before micro tail: {left_word}"
            );
        }

        // 无标点的微尾：单段退化 VAD 与多段 VAD 静音 <0.30s 拦截，>=0.30s 放行。
        let plain = vec![
            WordTokenDto {
                start: 0.0,
                end: 0.5,
                word: "乙".into(),
            },
            WordTokenDto {
                start: 2.0,
                end: 2.07,
                word: "女。".into(),
            },
        ];
        assert!(!is_strong_silence_cut_boundary(
            &plain,
            0,
            profile.as_ref(),
            &single_vad,
            1.0,
            1.0,
            rhythm,
            LayoutOptions::legacy_p0(),
            None,
        ));
        let narrow_vad = SpeechSegmentIndex::new(vec![(0.0, 1.0), (1.2, 5.0)]);
        assert!(!is_strong_silence_cut_boundary(
            &plain,
            0,
            profile.as_ref(),
            &narrow_vad,
            1.0,
            1.0,
            rhythm,
            LayoutOptions::legacy_p0(),
            None,
        ));
        let wide_vad = SpeechSegmentIndex::new(vec![(0.0, 0.6), (1.1, 5.0)]);
        assert!(is_strong_silence_cut_boundary(
            &plain,
            0,
            profile.as_ref(),
            &wide_vad,
            1.0,
            1.0,
            rhythm,
            LayoutOptions::legacy_p0(),
            None,
        ));
    }

    #[test]
    fn cjk_to_digit_bind_respects_default_cost_and_jieba_boundary() {
        let vad = SpeechSegmentIndex::new(vec![(0.0, 5.0)]);
        let words = vec![
            WordTokenDto {
                start: 0.0,
                end: 0.2,
                word: "第".into(),
            },
            WordTokenDto {
                start: 0.2,
                end: 0.4,
                word: "3".into(),
            },
        ];
        let ja_profile = super::super::profile::profile_for_lang("ja");
        let ja_advisor = ja_profile.word_boundary_advisor("第3");
        assert_eq!(
            boundary_base_cost(
                &words,
                0,
                &vad,
                ja_profile.as_ref(),
                &ja_advisor,
                "第".len(),
                LayoutOptions::legacy_p0(),
                None,
            ),
            GLUED_WORD_COST
        );

        let zh_profile = super::super::profile::profile_for_lang("zh");
        // 「第一」在 jieba 中是整词，偏移 3（"第" 之后）为 Some(false)，直接验证
        // cjk_to_digit 不会绕过词界检查提前返回 GLUED_WORD_COST。
        let zh_advisor = zh_profile.word_boundary_advisor("第一");
        assert_eq!(zh_advisor.is_word_boundary("第".len()), Some(false));
        let zh_cost = boundary_base_cost(
            &words,
            0,
            &vad,
            zh_profile.as_ref(),
            &zh_advisor,
            "第".len(),
            LayoutOptions::legacy_p0(),
            None,
        );
        assert_eq!(zh_cost, FORBIDDEN_COST);
    }

    #[test]
    fn long_silence_beats_double_short_segment_penalty() {
        let raw = [
            ("Alpha", 0.0, 0.4),
            ("beta", 0.4, 0.8),
            // 1.8s 真实停顿后接单个带逗号短词，再 1.8s 真实停顿接主句（总长 > 6.5s 触发 Force）。
            ("gamma,", 2.6, 2.95),
            ("delta", 4.75, 5.1),
            ("echo", 5.1, 5.5),
            ("foxtrot", 5.5, 5.9),
            ("golf", 5.9, 6.3),
            ("hotel", 6.3, 6.7),
            ("india.", 6.7, 7.1),
        ];
        let words: Vec<WordTokenDto> = raw
            .iter()
            .map(|(t, s, e)| WordTokenDto {
                start: *s,
                end: *e,
                word: (*t).to_string(),
            })
            .collect();
        let vad = SpeechSegmentIndex::new(vec![(0.0, 0.9), (2.5, 3.05), (4.65, 7.2)]);
        let rhythm = RhythmConfig {
            pause_break: 0.85,
            pause_strong: 1.35,
        };
        let profile = super::super::profile::profile_for_lang("en");
        let budget =
            SpanBudget::for_profile(profile.as_ref(), SubtitleLengthPreset::Standard).unwrap();
        let cuts = dp_split_span(
            &words,
            0,
            words.len() - 1,
            profile.as_ref(),
            &budget,
            &vad,
            rhythm,
            LayoutOptions::legacy_p0(),
            None,
            None,
            None,
            None,
        )
        .expect("should split");
        let cut_indices: Vec<usize> = cuts.iter().map(|c| c.index).collect();
        assert!(
            cut_indices.contains(&1) && cut_indices.contains(&2),
            "must not swallow 1.8s silence around short word: {cut_indices:?}"
        );
    }

    #[test]
    fn strong_pause_rounds_to_microseconds_for_short_sides_and_fractional_ms_thresholds() {
        let profile = super::super::profile::profile_for_lang("en");
        let vad = SpeechSegmentIndex::new(vec![(0.0, 40.0)]);
        // 左词结束于 32.00 s，33.15 - 32.00 在浮点下为 1.1499999999999986。
        let words = vec![
            WordTokenDto {
                start: 31.5,
                end: 32.0,
                word: "Alpha".into(),
            },
            WordTokenDto {
                start: 33.15,
                end: 33.65,
                word: "beta".into(),
            },
        ];
        let rhythm = RhythmConfig {
            pause_break: 0.65,
            pause_strong: 1.15,
        };
        assert!(is_strong_silence_cut_boundary(
            &words,
            0,
            profile.as_ref(),
            &vad,
            1.0,
            1.0,
            rhythm,
            LayoutOptions::legacy_p0(),
            None,
        ));
        // 阈值 1155.2 ms（722 ms * 1.6）必须拒绝 1155 ms、接受 1156 ms。
        let frac_rhythm = RhythmConfig {
            pause_break: 0.65,
            pause_strong: 1.1552,
        };
        assert!(!is_strong_pause(1.155, frac_rhythm));
        assert!(is_strong_pause(1.156, frac_rhythm));
    }

    #[test]
    fn prefix_display_chars_matches_join_words_across_all_subspans() {
        let tokens = [
            "Hello", " ", "", "world", " ,", "你好", "世界", "test", "!", " foo", "bar", ":", "a",
            " .", "。", "end",
        ];
        let words: Vec<WordTokenDto> = tokens
            .iter()
            .enumerate()
            .map(|(i, w)| WordTokenDto {
                word: (*w).to_owned(),
                start: i as f64,
                end: (i + 1) as f64,
            })
            .collect();
        let prefix = PrefixDisplayChars::new(&words);
        for a in 0..words.len() {
            for b in a..words.len() {
                assert_eq!(
                    prefix.len(a, b),
                    display_chars(&words[a..=b]),
                    "mismatch for [{a}..={b}]: {:?}",
                    &tokens[a..=b]
                );
            }
        }
    }
}

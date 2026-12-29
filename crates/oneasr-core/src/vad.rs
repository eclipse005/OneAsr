use std::path::Path;

use fireredvad::{Aed, Vad, VadConfig};

use crate::asr::AsrError;

const SILENCE_LOOKBACK: f32 = 30.0;
const MIN_SILENCE_PREFER: f32 = 0.5;
const MIN_SILENCE_FALLBACK: f32 = 0.3;

pub const MIN_SILENCE_MICRO: f32 = 0.12;

const MIN_TAIL_SEGMENT_SEC: f32 = 15.0;

const SILENCE_DURATION_TIE_SEC: f32 = 1e-3;

#[derive(Debug, Clone)]
pub struct Chunk {
    pub start: f32,
    pub end: f32,
}

const VAD_MIN_SILENCE_FRAME: usize = 10;

fn vad_config() -> VadConfig {
    VadConfig {
        min_silence_frame: VAD_MIN_SILENCE_FRAME,
        ..VadConfig::default()
    }
}

/// 精修叠加 AED 时的最小剔除时长（秒）：短口头禅（如 0.5–1.1s）即使 AED 未触发
/// speech 也必须保留；盲审与多语种素材实测 ≥2s 且无 speech 重叠时 0 误删。
pub const AED_MIN_DROP_SEC: f32 = 2.0;
/// 检查 AED speech 重叠时的边界容差（秒），防止切点边缘抖动误删。
pub const AED_SPEECH_PAD_SEC: f32 = 0.25;

pub fn run_vad(wav_path: &Path) -> Result<Vec<(f32, f32)>, AsrError> {
    let vad = Vad::new().map_err(|e| AsrError::Other(format!("VAD init failed: {e}")))?;
    let out = vad
        .detect_wav(wav_path, &vad_config())
        .map_err(|e| AsrError::Other(format!("VAD detect failed: {e}")))?;
    Ok(out.timestamps)
}

/// 以 VAD 候选为主、AED speech 为保守否决：
/// - 短于 `AED_MIN_DROP_SEC` 一律保留（保护短口头禅）；
/// - 与任意 AED speech 段（含边界容差）重叠则保留（保护带 BGM 说话）；
/// - 仅剔除时长达标且完全无 AED speech 重叠的段，且不反向纳入 VAD 未检出的段；
/// - 若整份候选都会被剔光，fail-open 返回原 VAD 列表。
pub fn filter_vad_with_aed(
    vad_segments: &[(f32, f32)],
    aed_speech: &[(f32, f32)],
) -> Vec<(f32, f32)> {
    if vad_segments.is_empty() {
        return Vec::new();
    }
    // AED 全程零检出或出现非有限/倒置区间时直接 fail-open，避免低声素材混有短段时
    // 把主体长段全数误删。
    if aed_speech.is_empty()
        || aed_speech
            .iter()
            .any(|&(as_, ae)| !as_.is_finite() || !ae.is_finite() || ae < as_)
    {
        return vad_segments.to_vec();
    }
    let kept: Vec<(f32, f32)> = vad_segments
        .iter()
        .copied()
        .filter(|&(s, e)| {
            if !s.is_finite() || !e.is_finite() || e - s < AED_MIN_DROP_SEC {
                return true;
            }
            let lo = s - AED_SPEECH_PAD_SEC;
            let hi = e + AED_SPEECH_PAD_SEC;
            aed_speech.iter().any(|&(as_, ae)| ae >= lo && as_ <= hi)
        })
        .collect();
    if kept.is_empty() {
        vad_segments.to_vec()
    } else {
        kept
    }
}

pub struct VadAedOutput {
    pub segments: Vec<(f32, f32)>,
    pub dropped: usize,
    pub dropped_sec: f32,
}

/// 精修路径的 VAD + AED：先跑 VAD 得候选，再跑 AED 剔除 ≥2s 且无 speech 重叠的段。
/// AED 初始化或检测失败时 fail-open 返回原 VAD 结果并记日志，不拖垮主任务。
pub fn run_vad_with_aed(wav_path: &Path) -> Result<VadAedOutput, AsrError> {
    let vad_segs = run_vad(wav_path)?;
    if vad_segs.is_empty() {
        return Ok(VadAedOutput {
            segments: vad_segs,
            dropped: 0,
            dropped_sec: 0.0,
        });
    }
    let aed = match Aed::new() {
        Ok(aed) => aed,
        Err(e) => {
            crate::diagnostics::trace_log(format!("AED init failed, keeping raw VAD: {e}"));
            return Ok(VadAedOutput {
                segments: vad_segs,
                dropped: 0,
                dropped_sec: 0.0,
            });
        }
    };
    let out = match aed.detect_wav(wav_path) {
        Ok(out) => out,
        Err(e) => {
            crate::diagnostics::trace_log(format!("AED detect failed, keeping raw VAD: {e}"));
            return Ok(VadAedOutput {
                segments: vad_segs,
                dropped: 0,
                dropped_sec: 0.0,
            });
        }
    };
    let aed_speech = out
        .event2timestamps
        .get("speech")
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let raw_count = vad_segs.len();
    let raw_dur: f32 = vad_segs.iter().map(|(s, e)| (e - s).max(0.0)).sum();
    let kept = filter_vad_with_aed(&vad_segs, aed_speech);
    let dropped = raw_count.saturating_sub(kept.len());
    let kept_dur: f32 = kept.iter().map(|(s, e)| (e - s).max(0.0)).sum();
    Ok(VadAedOutput {
        segments: kept,
        dropped,
        dropped_sec: (raw_dur - kept_dur).max(0.0),
    })
}

pub fn speech_to_silences(
    speech: &[(f32, f32)],
    duration: f32,
    min_silence: f32,
) -> Vec<(f32, f32)> {
    let mut silences = Vec::new();
    let mut t = 0.0_f32;
    for &(s, e) in speech {
        if s > t && (s - t) >= min_silence {
            silences.push((t, s));
        }
        t = t.max(e);
    }
    if duration > t && (duration - t) >= min_silence {
        silences.push((t, duration));
    }
    silences
}

fn pick_silence_cut(
    silences: &[(f32, f32)],
    prev: f32,
    target: f32,
    window_start: f32,
    min_silence: f32,
) -> Option<f32> {
    let mut best: Option<(f32, f32)> = None;
    for &(s, e) in silences {
        let sil_dur = e - s;
        if sil_dur < min_silence - 1e-6 {
            continue;
        }
        let full_mid = 0.5 * (s + e);
        let mid = if window_start < full_mid && full_mid <= target {
            full_mid
        } else {
            let left = s.max(window_start);
            let right = e.min(target);
            if right - left < min_silence - 1e-6 {
                continue;
            }
            0.5 * (left + right)
        };
        if mid <= prev || mid > target {
            continue;
        }
        if let Some((bd, best_mid)) = best {
            if sil_dur > bd + SILENCE_DURATION_TIE_SEC
                || (abs_diff(sil_dur, bd) <= SILENCE_DURATION_TIE_SEC && mid > best_mid)
            {
                best = Some((sil_dur, mid));
            }
        } else {
            best = Some((sil_dur, mid));
        }
    }
    best.map(|(_, mid)| mid)
}

#[inline]
fn abs_diff(a: f32, b: f32) -> f32 {
    (a - b).abs()
}

pub const QUIET_SEARCH_HALF_SEC: f32 = 5.0;

pub fn plan_chunks(duration: f32, silences: &[(f32, f32)], chunk_sec: f32) -> Vec<Chunk> {
    plan_chunks_with_quiet(duration, silences, chunk_sec, &mut |_| None)
}

pub fn plan_chunks_with_quiet(
    duration: f32,
    silences: &[(f32, f32)],
    chunk_sec: f32,
    quiet: &mut dyn FnMut(f32) -> Option<f32>,
) -> Vec<Chunk> {
    if duration <= chunk_sec + 1e-3 {
        return vec![Chunk {
            start: 0.0,
            end: duration,
        }];
    }

    let prefer = MIN_SILENCE_PREFER.max(MIN_SILENCE_FALLBACK);
    let fallback = MIN_SILENCE_PREFER.min(MIN_SILENCE_FALLBACK);
    let mut tiers = vec![prefer];
    if fallback < prefer - 1e-9 {
        tiers.push(fallback);
    }

    if MIN_SILENCE_MICRO < fallback - 1e-9 {
        tiers.push(MIN_SILENCE_MICRO);
    }

    let mut cuts: Vec<f32> = vec![0.0];
    let mut target = chunk_sec;

    while target < duration - 1e-3 {
        let prev = *cuts.last().unwrap();
        let window_start = (prev + 1e-4).max(target - SILENCE_LOOKBACK.max(prefer));

        let mut cut: Option<f32> = None;
        for &thr in &tiers {
            if let Some(mid) = pick_silence_cut(silences, prev, target, window_start, thr) {
                cut = Some(mid);
                break;
            }
        }

        let next = match cut {
            Some(mid) if mid > prev + 0.05 => {
                target = mid + chunk_sec;
                mid
            }
            _ => {
                let hard = target.min(duration);
                if hard - prev < 0.05 {
                    break;
                }

                let quiet_cut = quiet(hard).map(|c| c.clamp(prev + 0.05, duration));
                let next_cut = match quiet_cut {
                    Some(c) if c > prev + 0.05 => c,
                    _ => hard,
                };
                target = next_cut + chunk_sec;
                next_cut
            }
        };
        cuts.push(next);
    }

    if *cuts.last().unwrap() < duration - 1e-3 {
        cuts.push(duration);
    }

    let mut chunks: Vec<Chunk> = cuts
        .windows(2)
        .map(|w| Chunk {
            start: (w[0] * 1000.0).round() / 1000.0,
            end: (w[1] * 1000.0).round() / 1000.0,
        })
        .filter(|c| c.end - c.start > 0.05)
        .collect();
    merge_short_segments(&mut chunks);
    chunks
}

fn merge_short_segments(chunks: &mut Vec<Chunk>) {
    let mut i = 0;
    while i < chunks.len() && chunks.len() > 1 {
        if chunks[i].end - chunks[i].start >= MIN_TAIL_SEGMENT_SEC {
            i += 1;
            continue;
        }
        if i == 0 {
            chunks[1].start = chunks[0].start;
            chunks.remove(0);
        } else {
            chunks[i - 1].end = chunks[i].end;
            chunks.remove(i);
            i -= 1;
        }
    }
}

/// VAD 精修窗口：间隔小于该值的语音片合并（句内呼吸不拆）。
pub const REFINE_MERGE_GAP_SEC: f64 = 2.0;
/// 窗口垫边（秒）：保住字头字尾和 ASR 需要的上下文。
pub const REFINE_PAD_SEC: f64 = 0.4;
/// 词归属容差（秒）：中点离窗口边缘在此距离内仍算属于该窗口。
pub const REFINE_ATTACH_SEC: f64 = 1.0;
/// 精修规划的长停顿断块阈值（秒）：片段间隔超过它就在此处断块（哪怕远低于块目标）。
pub const REFINE_BREAK_GAP_SEC: f64 = 5.0;
/// 静音压缩时片段之间的接缝（秒）：留一点真静音让 ASR 不觉突兀。
pub const REFINE_SEAM_SEC: f64 = 0.3;
/// 文稿打轴的重对齐块上限（秒）：超长语音片段在内部停顿处再切。
pub const TRANSCRIPT_BLOCK_MAX_SEC: f64 = 180.0;

/// 把语音段按最大间隔合并成连续片段（已排序、去空段）。
pub fn merge_close_segments(segments: &[(f64, f64)], max_gap: f64) -> Vec<(f64, f64)> {
    let mut sorted: Vec<(f64, f64)> = segments.iter().copied().filter(|(s, e)| e > s).collect();
    sorted.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (s, e) in sorted {
        match out.last_mut() {
            Some(last) if s - last.1 < max_gap => {
                if e > last.1 {
                    last.1 = e;
                }
            }
            _ => out.push((s, e)),
        }
    }
    out
}

/// 把原始 VAD 语音段整理成精修窗口：排序、合并近邻、每段垫边。
/// 垫边后相邻窗口不会重叠（合并阈值 2.0 > 两侧垫边之和 0.8）。
pub fn refine_windows(segments: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let core = merge_close_segments(segments, REFINE_MERGE_GAP_SEC);
    core.iter()
        .map(|(s, e)| ((s - REFINE_PAD_SEC).max(0.0), e + REFINE_PAD_SEC))
        .collect()
}

/// 精修词时间：按中点把每个词归属到最近的精修窗口。
///
/// - 无 VAD 段时原样保留（保护「VAD 没跑」路径，和关闭精修行为一致）；
/// - 中点离最近窗口超过容差 → `None`（词在长静音区，多为幻觉，丢弃）；
/// - 保留的词夹进所属窗口，结尾再不超过下一个保留词的开头。
pub fn refine_word_times(times: &[(f64, f64)], segments: &[(f64, f64)]) -> Vec<Option<(f64, f64)>> {
    if segments.is_empty() {
        return times.iter().map(|t| Some(*t)).collect();
    }
    let windows = refine_windows(segments);
    if windows.is_empty() {
        return times.iter().map(|t| Some(*t)).collect();
    }
    let mut out: Vec<Option<(f64, f64)>> = Vec::with_capacity(times.len());
    for &(s, e) in times {
        let mid = (s + e) / 2.0;
        let mut best: Option<(usize, f64)> = None;
        for (i, (ws, we)) in windows.iter().enumerate() {
            let dist = if mid < *ws {
                ws - mid
            } else if mid > *we {
                mid - we
            } else {
                0.0
            };
            if dist <= REFINE_ATTACH_SEC && best.is_none_or(|(_, bd)| dist < bd) {
                best = Some((i, dist));
            }
        }
        match best {
            Some((i, _)) => {
                let (ws, we) = windows[i];
                // 两端都夹进窗口：只夹词尾时，整体落在窗口尾部之外的词会留下
                // 一个零长度、位置还在静音里的词（正是精修要消灭的那种）。
                let start = s.clamp(ws, we);
                let end = e.clamp(start, we);
                out.push(Some((start, end)));
            }
            None => out.push(None),
        }
    }
    let kept: Vec<usize> = out
        .iter()
        .enumerate()
        .filter_map(|(i, o)| o.map(|_| i))
        .collect();
    // 起点单调先抬平：对齐器偶尔给出乱序起点时，只压词尾会留下倒序对
    // （前词塌到自身起点后仍晚于后词开头）。
    let mut prev_start: Option<f64> = None;
    for &i in &kept {
        let (s, e) = out[i].expect("kept");
        let start = prev_start.map_or(s, |p| s.max(p));
        if start != s {
            out[i] = Some((start, e.max(start)));
        }
        prev_start = Some(start);
    }
    // 结尾再不超过下一个保留词的开头（夹紧后若倒置就塌到起点）。
    for pair in kept.windows(2) {
        let (i, j) = (pair[0], pair[1]);
        let next_start = out[j].expect("kept").0;
        let (s, e) = out[i].expect("kept");
        if e > next_start {
            out[i] = Some((s, next_start.max(s)));
        }
    }
    out
}

/// 静音压缩映射：把一块音频里的长静音整段拿掉（片段间留接缝）后，
/// 压缩时间 ↔ 原始时间 的分段线性对应。pieces 为 (原始起, 原始止, 压缩起)。
#[derive(Debug, Clone, PartialEq)]
pub struct CompressionMap {
    pieces: Vec<(f64, f64, f64)>,
}

/// 为一个块构建压缩映射。语音段先合并成片段并垫边，片段之外的长静音整段去掉。
/// 没有可压缩的内容（无语音段、或语音已覆盖整块）时返回 `None`（走原路）。
pub fn build_compression_map(
    chunk_start: f64,
    chunk_end: f64,
    segments: &[(f64, f64)],
) -> Option<CompressionMap> {
    let fragments = merge_close_segments(segments, REFINE_MERGE_GAP_SEC);
    let mut orig_pieces: Vec<(f64, f64)> = Vec::new();
    for (s, e) in fragments {
        let ps = (s - REFINE_PAD_SEC).max(chunk_start);
        let pe = (e + REFINE_PAD_SEC).min(chunk_end);
        if pe <= ps {
            continue;
        }
        match orig_pieces.last_mut() {
            Some(last) if ps <= last.1 => {
                if pe > last.1 {
                    last.1 = pe;
                }
            }
            _ => orig_pieces.push((ps, pe)),
        }
    }
    if orig_pieces.len() == 1 {
        let (s, e) = orig_pieces[0];
        if s <= chunk_start + 1e-9 && e >= chunk_end - 1e-9 {
            return None;
        }
    }
    if orig_pieces.is_empty() {
        return None;
    }
    let mut pieces: Vec<(f64, f64, f64)> = Vec::with_capacity(orig_pieces.len());
    let mut comp = 0.0;
    for (i, (s, e)) in orig_pieces.iter().enumerate() {
        if i > 0 {
            comp += REFINE_SEAM_SEC;
        }
        pieces.push((*s, *e, comp));
        comp += e - s;
    }
    Some(CompressionMap { pieces })
}

impl CompressionMap {
    /// 压缩后保留的原始片段：(原始起, 原始止, 压缩起)。
    pub fn pieces(&self) -> &[(f64, f64, f64)] {
        &self.pieces
    }

    /// 压缩后音频的总时长（秒）。
    pub fn compressed_duration(&self) -> f64 {
        self.pieces
            .last()
            .map(|(s, e, cs)| cs + (e - s))
            .unwrap_or(0.0)
    }

    /// 词开始时间（压缩域）→ 原始域。落在接缝里归下一片段起点。
    pub fn map_start(&self, t: f64) -> f64 {
        self.map_point(t, false)
    }

    /// 词结束时间（压缩域）→ 原始域。落在接缝里归上一片段尾。
    pub fn map_end(&self, t: f64) -> f64 {
        self.map_point(t, true)
    }

    fn map_point(&self, t: f64, is_end: bool) -> f64 {
        let mut prev_end: Option<f64> = None;
        for &(os, oe, cs) in &self.pieces {
            let ce = cs + (oe - os);
            if t < cs {
                return if is_end { prev_end.unwrap_or(os) } else { os };
            }
            if t <= ce {
                return os + (t - cs);
            }
            prev_end = Some(oe);
        }
        self.pieces.last().map(|p| p.1).unwrap_or(0.0)
    }
}

fn push_padded(chunks: &mut Vec<Chunk>, (s, e): (f64, f64)) {
    chunks.push(Chunk {
        start: (s - REFINE_PAD_SEC).max(0.0) as f32,
        end: (e + REFINE_PAD_SEC) as f32,
    });
}

/// 文稿打轴的重对齐块：语音段按 <2s 间隔合并成片段（与精修窗口同一套合并规则），
/// 超长片段在内部停顿处切成 ≤ `TRANSCRIPT_BLOCK_MAX_SEC` 的子块。块不开垫边——
/// 重对齐时切片会在两端另叠 `REFINE_PAD_SEC`。只有一个块时调用方直接用粗结果。
pub fn transcript_align_blocks(speech: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let fragments = merge_close_segments(speech, REFINE_MERGE_GAP_SEC);
    let mut sorted: Vec<(f64, f64)> = speech.iter().copied().filter(|(s, e)| e > s).collect();
    sorted.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let gaps: Vec<(f64, f64)> = sorted
        .windows(2)
        .filter_map(|w| {
            let (s, e) = (w[0].1, w[1].0);
            (e > s).then_some((s, e))
        })
        .collect();
    let mut blocks: Vec<(f64, f64)> = Vec::new();
    for (fs, fe) in fragments {
        if fe - fs <= TRANSCRIPT_BLOCK_MAX_SEC {
            blocks.push((fs, fe));
            continue;
        }
        let local: Vec<(f32, f32)> = gaps
            .iter()
            .filter(|(gs, ge)| *ge > fs && *gs < fe)
            .map(|(gs, ge)| {
                (
                    (gs - fs).max(0.0) as f32,
                    (ge - fs).min(fe - fs).max(0.0) as f32,
                )
            })
            .collect();
        let (fsf, fef) = (fs as f32, fe as f32);
        for sub in plan_chunks_with_quiet(
            fef - fsf,
            &local,
            TRANSCRIPT_BLOCK_MAX_SEC as f32,
            &mut |_| None,
        ) {
            blocks.push((f64::from(sub.start) + fs, f64::from(sub.end) + fs));
        }
    }
    blocks
}

/// 精修规划：VAD 语音段先合并成片段（间隔 <2s），片段累积成块。
///
/// - 片段间隔超过 `REFINE_BREAK_GAP_SEC`（长停顿）必断块，哪怕远低于目标；
/// - 累积跨度超过 `chunk_sec` 也断块（正常连续说话时块长接近目标、不切开语音）；
/// - 单片段本身超过目标时，在片段内部停顿处再切（沿用 `plan_chunks_with_quiet`）；
///   子块内部分界留在停顿中点且相邻块共享，只给整个片段的首尾垫边；
/// - 普通块边界落在片段垫边上，块首块尾的长静音不进 ASR/对齐窗口；
///   块界不越过 `duration`；
/// - 没有语音段时回落固定切块。
pub fn plan_chunks_refined(duration: f32, speech: &[(f32, f32)], chunk_sec: f32) -> Vec<Chunk> {
    let pairs64: Vec<(f64, f64)> = speech
        .iter()
        .map(|(s, e)| (f64::from(*s), f64::from(*e)))
        .collect();
    let fragments = merge_close_segments(&pairs64, REFINE_MERGE_GAP_SEC);
    if fragments.is_empty() {
        return plan_chunks(duration, &[], chunk_sec);
    }
    let silences = speech_to_silences(speech, duration, MIN_SILENCE_MICRO);
    let mut chunks: Vec<Chunk> = Vec::new();
    let mut cur: Option<(f64, f64)> = None;
    for frag in fragments {
        if frag.1 - frag.0 > f64::from(chunk_sec) {
            if let Some(c) = cur.take() {
                push_padded(&mut chunks, c);
            }
            let (fs, fe) = (frag.0 as f32, frag.1 as f32);
            let shifted: Vec<(f32, f32)> = silences
                .iter()
                .filter(|(s, e)| *e > fs && *s < fe)
                .map(|(s, e)| ((s - fs).max(0.0), (e - fs).min(fe - fs)))
                .collect();
            let mut subs: Vec<Chunk> =
                plan_chunks_with_quiet(fe - fs, &shifted, chunk_sec, &mut |_| None)
                    .into_iter()
                    .map(|sub| Chunk {
                        start: sub.start + fs,
                        end: sub.end + fs,
                    })
                    .collect();
            // 只给片段首尾垫边：内部分界落在停顿中点、相邻子块共享同一边界，
            // 再往里垫会让相邻子块重叠同一段音频。片段与相邻片段间隔 ≥2s
            // （合并阈值），外侧垫边也不会与前后的块重叠。
            if let Some(first) = subs.first_mut() {
                first.start = (first.start - REFINE_PAD_SEC as f32).max(0.0);
            }
            if let Some(last) = subs.last_mut() {
                last.end += REFINE_PAD_SEC as f32;
            }
            chunks.extend(subs);
            continue;
        }
        match cur {
            None => cur = Some(frag),
            Some(c) => {
                let gap = frag.0 - c.1;
                let span = frag.1 - c.0;
                if gap > REFINE_BREAK_GAP_SEC || span > f64::from(chunk_sec) {
                    push_padded(&mut chunks, c);
                    cur = Some(frag);
                } else {
                    cur = Some((c.0, frag.1));
                }
            }
        }
    }
    if let Some(c) = cur {
        push_padded(&mut chunks, c);
    }
    // 块不得越过媒体时长（末段的垫边会被截掉）：压缩映射与切音频都按块界走，
    // 块界越过文件尾会让映射表比实际音频长，词时间随之偏到媒体之外。
    for c in &mut chunks {
        c.end = c.end.min(duration);
    }
    chunks.retain(|c| c.end > c.start);
    chunks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_audio_single_chunk() {
        let chunks = plan_chunks(90.0, &[], 180.0);
        assert_eq!(chunks.len(), 1);
        assert!((chunks[0].start - 0.0).abs() < 0.01);
        assert!((chunks[0].end - 90.0).abs() < 0.01);
    }

    #[test]
    fn long_audio_hard_cut() {
        let chunks = plan_chunks(450.0, &[], 180.0);
        assert!(chunks.len() >= 2);
        assert!((chunks[0].start).abs() < 0.01);
        assert!((chunks[0].end - 180.0).abs() < 0.1);
    }

    #[test]
    fn silence_cut_preferred() {
        let silences = vec![(169.0, 171.0)];
        let chunks = plan_chunks(400.0, &silences, 180.0);
        assert!(chunks.len() >= 2);

        assert!(chunks[0].end > 168.0 && chunks[0].end < 172.0);
    }

    #[test]
    fn speech_to_silences_basic() {
        let speech = vec![(0.0, 5.0), (8.0, 12.0)];
        let sil = speech_to_silences(&speech, 12.0, 0.3);
        assert_eq!(sil.len(), 1);
        assert!((sil[0].0 - 5.0).abs() < 0.01);
        assert!((sil[0].1 - 8.0).abs() < 0.01);
    }

    #[test]
    fn short_tail_under_15s_merges_into_previous() {
        let chunks = plan_chunks(194.9, &[], 180.0);
        assert_eq!(chunks.len(), 1);
        assert!((chunks[0].start).abs() < 0.01);
        assert!((chunks[0].end - 194.9).abs() < 0.1);
    }

    #[test]
    fn tail_at_least_15s_stays_separate() {
        let chunks = plan_chunks(195.0, &[], 180.0);
        assert_eq!(chunks.len(), 2);
        assert!((chunks[0].end - 180.0).abs() < 0.1);
        assert!((chunks[1].end - 195.0).abs() < 0.1);
        assert!((chunks[1].end - chunks[1].start - 15.0).abs() < 0.1);
    }

    #[test]
    fn micro_pause_beats_blind_cut() {
        let silences = vec![(179.0, 179.2)];
        let chunks = plan_chunks(450.0, &silences, 180.0);
        assert!(chunks.len() >= 2);
        let cut = chunks[0].end;
        assert!(
            cut > 178.9 && cut < 179.3,
            "切点没落在短停顿上，而是盲切了: {cut}"
        );
    }

    #[test]
    fn micro_pause_does_not_widen_the_cap() {
        let silences = vec![(185.0, 185.2)];
        let chunks = plan_chunks(450.0, &silences, 180.0);
        assert!(
            (chunks[0].end - 180.0).abs() < 0.1,
            "上限被拖走了: {}",
            chunks[0].end
        );
    }

    #[test]
    fn merge_short_tail_direct() {
        let mut chunks = vec![
            Chunk {
                start: 0.0,
                end: 60.0,
            },
            Chunk {
                start: 60.0,
                end: 120.0,
            },
            Chunk {
                start: 120.0,
                end: 125.0,
            },
        ];
        merge_short_segments(&mut chunks);
        assert_eq!(chunks.len(), 2);
        assert!((chunks[1].end - 125.0).abs() < 1e-6);
        assert!((chunks[1].end - chunks[1].start - 65.0).abs() < 1e-6);
    }

    #[test]
    fn merge_midstream_micro_chunk_into_previous() {
        let mut chunks = vec![
            Chunk {
                start: 60.0,
                end: 84.25,
            },
            Chunk {
                start: 84.25,
                end: 84.46,
            },
            Chunk {
                start: 84.46,
                end: 114.46,
            },
        ];
        merge_short_segments(&mut chunks);
        assert_eq!(chunks.len(), 2);
        assert!((chunks[0].start - 60.0).abs() < 1e-6);
        assert!((chunks[0].end - 84.46).abs() < 1e-6);
        assert!((chunks[1].start - 84.46).abs() < 1e-6);
        assert!((chunks[1].end - 114.46).abs() < 1e-6);
    }

    #[test]
    fn merge_leading_micro_chunk_into_next() {
        let mut chunks = vec![
            Chunk {
                start: 0.0,
                end: 0.3,
            },
            Chunk {
                start: 0.3,
                end: 30.0,
            },
        ];
        merge_short_segments(&mut chunks);
        assert_eq!(chunks.len(), 1);
        assert!((chunks[0].start).abs() < 1e-6);
        assert!((chunks[0].end - 30.0).abs() < 1e-6);
    }

    #[test]
    fn plan_chunks_never_emits_micro_chunks() {
        let silences = vec![(84.3, 86.0), (113.5, 114.0), (143.6, 144.2)];
        let chunks = plan_chunks(160.0, &silences, 30.0);
        assert!(chunks.len() >= 2);
        for c in &chunks {
            assert!(
                c.end - c.start >= MIN_TAIL_SEGMENT_SEC - 0.01,
                "micro chunk slipped through: {:.2}-{:.2}",
                c.start,
                c.end
            );
        }

        assert!((chunks[0].start).abs() < 0.01);
        assert!((chunks.last().unwrap().end - 160.0).abs() < 0.01);
        for w in chunks.windows(2) {
            assert!((w[0].end - w[1].start).abs() < 1e-6);
        }
    }

    #[test]
    fn silence_cut_then_short_tail_merges() {
        let silences = vec![(169.0, 171.0)];
        let chunks = plan_chunks(184.0, &silences, 180.0);
        assert_eq!(chunks.len(), 1, "short tail after silence cut must merge");
        assert!((chunks[0].start).abs() < 0.01);
        assert!((chunks[0].end - 184.0).abs() < 0.1);

        assert!(chunks[0].end > chunks[0].start);
    }

    #[test]
    fn silence_cut_tail_at_least_15s_stays() {
        let silences = vec![(169.0, 171.0)];
        let chunks = plan_chunks(185.0, &silences, 180.0);
        assert_eq!(chunks.len(), 2);
        assert!(chunks[0].end > 168.0 && chunks[0].end < 172.0);
        assert!((chunks[1].end - 185.0).abs() < 0.1);
        assert!((chunks[1].end - chunks[1].start - 15.0).abs() < 0.15);
    }

    #[test]
    fn equal_length_pauses_cut_near_target() {
        let mut speech = Vec::new();
        let mut t = 0.0_f32;
        while t + 8.0 < 300.0 {
            speech.push((t, t + 7.4));
            t += 8.0;
        }
        let silences = speech_to_silences(&speech, 300.0, MIN_SILENCE_MICRO);
        let chunks = plan_chunks(300.0, &silences, 60.0);
        assert!(
            chunks[0].end > 55.0 && chunks[0].end <= 60.0,
            "同长度停顿里没选最靠目标的那条，切在 {}",
            chunks[0].end
        );
    }

    #[test]
    fn longer_pause_beats_closer_pause() {
        let silences = vec![(50.0, 50.7), (58.0, 58.5)];
        let chunks = plan_chunks(450.0, &silences, 60.0);
        let cut = chunks[0].end;
        assert!((cut - 50.35).abs() < 0.05, "更长的停顿没被选中，切在 {cut}");
    }

    #[test]
    fn hard_cut_uses_quiet_point_when_no_pause_exists() {
        let mut quiet = |around: f32| Some(around - 1.2);
        let chunks = plan_chunks_with_quiet(300.0, &[], 60.0, &mut quiet);
        assert!(
            (chunks[0].end - 58.8).abs() < 0.05,
            "能量点没被用上，切在 {}",
            chunks[0].end
        );

        let last = chunks.last().unwrap();
        assert!((last.end - 300.0).abs() < 0.01);
    }

    fn approx(pairs: &[(f64, f64)], expected: &[(f64, f64)]) {
        assert_eq!(pairs.len(), expected.len(), "windows: {pairs:?}");
        for ((s, e), (es, ee)) in pairs.iter().zip(expected) {
            assert!(
                (s - es).abs() < 0.01 && (e - ee).abs() < 0.01,
                "{pairs:?} vs {expected:?}"
            );
        }
    }

    #[test]
    fn refine_windows_merge_close_segments_and_pad() {
        // 0.5s 间隔应合并；10s 远的另一段独立；每段垫边 0.4（起点不垫出负数）。
        let wins = refine_windows(&[(0.0, 2.0), (2.5, 4.0), (10.0, 12.0)]);
        approx(&wins, &[(0.0, 4.4), (9.6, 12.4)]);
        // 恰好 2.0s 的间隔不合并；空输入保持空。
        let wins = refine_windows(&[(0.0, 1.0), (3.0, 4.0)]);
        approx(&wins, &[(0.0, 1.4), (2.6, 4.4)]);
        assert!(refine_windows(&[]).is_empty());
        // 乱序输入也能处理。
        let wins = refine_windows(&[(10.0, 12.0), (0.0, 2.0)]);
        approx(&wins, &[(0.0, 2.4), (9.6, 12.4)]);
    }

    #[test]
    fn refine_word_times_drops_words_in_long_silence_and_clamps_stretched_ones() {
        let segments = [(10.0, 12.0), (20.0, 22.0)];
        let times = [
            (5.0, 6.0),   // 远在静音区，丢弃
            (8.0, 8.5),   // 离窗口太远，丢弃
            (8.8, 9.5),   // 窗口垫边吸附区内，保留并夹到窗口头 9.6
            (10.2, 10.8), // 段内，正常
            (11.0, 15.0), // 结尾伸进静音，夹到窗口尾 12.4
        ];
        let out = refine_word_times(&times, &segments);
        assert_eq!(out[0], None);
        assert_eq!(out[1], None);
        let (s, e) = out[2].expect("near-window word attaches");
        assert!((s - 9.6).abs() < 0.01 && (e - 9.6).abs() < 0.01, "{s}-{e}");
        assert_eq!(out[3], Some((10.2, 10.8)));
        let (s, e) = out[4].expect("stretched word is clamped, not dropped");
        assert!(
            (s - 11.0).abs() < 0.01 && (e - 12.4).abs() < 0.01,
            "{s}-{e}"
        );
    }

    #[test]
    fn refine_word_times_drops_hallucinated_sentence_in_noise_span() {
        // 复刻 06:05 那条：词落在两段真实语音之间几十秒的无语音区时整句丢弃；
        // 真语音在 411.7 才出现，411.9 的词保留。
        let segments = [(300.0, 320.0), (411.7, 414.2)];
        let times = [(365.96, 366.67), (374.12, 385.95), (411.9, 412.6)];
        let out = refine_word_times(&times, &segments);
        assert_eq!(out[0], None);
        assert_eq!(out[1], None);
        assert_eq!(out[2], Some((411.9, 412.6)));
    }

    #[test]
    fn refine_word_times_clamps_end_to_next_word_start() {
        let segments = [(10.0, 20.0)];
        let times = [(11.5, 12.2), (12.1, 12.3)];
        let out = refine_word_times(&times, &segments);
        let (_, e0) = out[0].expect("first kept");
        let (s1, _) = out[1].expect("second kept");
        assert!(e0 <= s1 + 1e-9, "前词结尾 {e0} 不得越过后词开头 {s1}");
    }

    #[test]
    fn refine_word_times_clamps_words_past_the_window_tail() {
        // 窗口 9.6..12.4：整体落在窗口后的词要么塌到窗口尾，要么因超容差丢弃。
        let segments = [(10.0, 12.0)];
        let times = [(12.6, 12.8), (13.4, 13.6)];
        let out = refine_word_times(&times, &segments);
        assert_eq!(out[0], Some((12.4, 12.4)), "{out:?}");
        assert_eq!(out[1], None, "{out:?}");
    }

    #[test]
    fn refine_word_times_without_vad_is_a_no_op() {
        let times = [(1.0, 2.0), (100.0, 200.0)];
        let out = refine_word_times(&times, &[]);
        assert_eq!(out, vec![Some((1.0, 2.0)), Some((100.0, 200.0))]);
    }

    fn chunk_bounds(chunks: &[Chunk]) -> Vec<(f32, f32)> {
        chunks.iter().map(|c| (c.start, c.end)).collect()
    }

    #[test]
    fn refined_plan_accumulates_fragments_to_target() {
        // 正常连续说话（间隔 <2s 的段先合并成片段）：片段累积接近 60s 断块，
        // 超长片段在内部停顿处切，块界不切开语音。
        let speech = [(0.0, 20.0), (21.0, 40.0), (41.0, 70.0), (72.0, 100.0)];
        let chunks = plan_chunks_refined(100.0, &speech, 60.0);
        let got = chunk_bounds(&chunks);
        assert_eq!(got.len(), 3, "{got:?}");
        assert!(
            (got[0].0 - 0.0).abs() < 0.01 && (got[0].1 - 40.5).abs() < 0.05,
            "{got:?}"
        );
        assert!(
            (got[1].0 - 40.5).abs() < 0.05 && (got[1].1 - 70.4).abs() < 0.05,
            "{got:?}"
        );
        assert!(
            (got[2].0 - 71.6).abs() < 0.01 && (got[2].1 - 100.0).abs() < 0.01,
            "{got:?}"
        );
    }

    #[test]
    fn refined_plan_never_extends_past_media_duration() {
        // 语音贴到文件尾：垫边不得把末块推出时长（压缩映射与切音频都按块界走）。
        let speech = [(0.0, 40.0), (60.0, 100.0)];
        let chunks = plan_chunks_refined(100.0, &speech, 60.0);
        for c in &chunks {
            assert!(c.end <= 100.0 + 1e-6, "{:?}", chunk_bounds(&chunks));
        }
        assert!((chunks.last().unwrap().end - 100.0).abs() < 1e-6);
    }

    #[test]
    fn transcript_blocks_tile_close_speech_as_one_block() {
        // 间隔 <2s 的语音合成一块，块界就是片段本身（不加垫边）。
        let blocks = transcript_align_blocks(&[(0.5, 3.0), (4.0, 9.0)]);
        approx(&blocks, &[(0.5, 9.0)]);
        assert!(transcript_align_blocks(&[]).is_empty());
    }

    #[test]
    fn transcript_blocks_split_overlong_fragments_at_pauses() {
        // 一段连续 400s 的语音（内部停顿 0.6s 都短于合并阈值）：块必须在内部停顿处
        // 切开并首尾相接，单块不得超过 180s。
        let mut speech = Vec::new();
        let mut t = 0.0_f64;
        while t + 10.0 < 400.0 {
            speech.push((t, t + 9.4));
            t += 10.0;
        }
        let blocks = transcript_align_blocks(&speech);
        assert!(blocks.len() >= 3, "{blocks:?}");
        assert!((blocks[0].0).abs() < 0.01, "{blocks:?}");
        assert!(
            (blocks.last().unwrap().1 - 389.4).abs() < 0.01,
            "{blocks:?}"
        );
        for b in &blocks {
            assert!(b.1 - b.0 <= TRANSCRIPT_BLOCK_MAX_SEC + 0.01, "{b:?}");
        }
        for w in blocks.windows(2) {
            assert!((w[0].1 - w[1].0).abs() < 1e-6, "块必须首尾相接: {blocks:?}");
        }
    }

    #[test]
    fn refined_plan_breaks_at_long_silence_below_target() {
        // 12s 语音 + 10s 静音：远低于 60s 目标也要在此断块，静音不进窗口。
        let speech = [(0.0, 12.0), (22.0, 30.0)];
        let chunks = plan_chunks_refined(60.0, &speech, 60.0);
        let got = chunk_bounds(&chunks);
        assert_eq!(got.len(), 2, "{got:?}");
        assert!((got[0].1 - 12.4).abs() < 0.01, "{got:?}");
        assert!((got[1].0 - 21.6).abs() < 0.01, "{got:?}");
    }

    #[test]
    fn refined_plan_splits_single_overlong_fragment_at_internal_silence() {
        let speech = [(0.0, 50.0), (50.5, 100.0), (101.0, 150.0)];
        let chunks = plan_chunks_refined(150.0, &speech, 60.0);
        assert!(chunks.len() >= 2, "{:?}", chunk_bounds(&chunks));
        assert!((chunks[0].start - 0.0).abs() < 0.01);
        assert!((chunks.last().unwrap().end - 150.0).abs() < 0.01);
        for w in chunks.windows(2) {
            assert!(
                (w[0].end - w[1].start).abs() < 0.01,
                "内部切点应连续: {:?}",
                chunk_bounds(&chunks)
            );
        }
        for c in &chunks {
            assert!(c.end - c.start <= 110.0, "单块不应远超目标: {c:?}");
        }
    }

    #[test]
    fn refined_plan_trims_edge_silence() {
        // 首尾长静音不进块。
        let speech = [(30.0, 40.0)];
        let chunks = plan_chunks_refined(120.0, &speech, 60.0);
        let got = chunk_bounds(&chunks);
        assert_eq!(got.len(), 1, "{got:?}");
        assert!(
            (got[0].0 - 29.6).abs() < 0.01 && (got[0].1 - 40.4).abs() < 0.01,
            "{got:?}"
        );

        let speech = [(0.0, 55.0), (57.0, 62.0), (80.0, 85.0)];
        let chunks = plan_chunks_refined(100.0, &speech, 60.0);
        let got = chunk_bounds(&chunks);
        assert_eq!(got.len(), 3, "{got:?}");
        assert!(
            (got[2].1 - 85.4).abs() < 0.01,
            "尾块独立保留（不跨长静音合并）: {got:?}"
        );
    }

    #[test]
    fn refined_plan_pads_only_the_outer_edges_of_an_overlong_fragment() {
        // 单片超过目标被内部切开：首块起点、末块终点各垫 0.4s（保住字头字尾），
        // 内部分界仍共享同一切点、不重叠。
        let speech = [(10.0, 50.0), (50.5, 90.0), (91.0, 110.0)];
        let chunks = plan_chunks_refined(130.0, &speech, 30.0);
        let got = chunk_bounds(&chunks);
        assert!(got.len() >= 2, "{got:?}");
        assert!((got[0].0 - 9.6).abs() < 0.01, "首块应垫到片段前: {got:?}");
        assert!(
            (got.last().unwrap().1 - 110.4).abs() < 0.01,
            "末块应垫到片段后: {got:?}"
        );
        for w in got.windows(2) {
            assert!(
                (w[0].1 - w[1].0).abs() < 1e-6,
                "内部分界应共享同一切点: {got:?}"
            );
        }
    }

    #[test]
    fn refine_word_times_flattens_out_of_order_starts() {
        // 第二个词起点比第一个还早（对齐器乱序）：只压词尾救不回这一对，
        // 起点必须按词序抬平，最终每对都是 前结尾 ≤ 后开头。
        let segments = [(10.0, 20.0)];
        let times = [(15.0, 16.0), (11.0, 12.0), (17.0, 18.0)];
        let out = refine_word_times(&times, &segments);
        let kept: Vec<(f64, f64)> = out.iter().map(|o| o.expect("kept")).collect();
        for w in kept.windows(2) {
            assert!(
                w[0].1 <= w[1].0 + 1e-9 && w[0].0 <= w[1].0 + 1e-9,
                "仍倒序: {kept:?}"
            );
        }
    }

    #[test]
    fn compression_map_pieces_skip_long_silences_with_seams() {
        // chunk 0..100，两段语音；中间静音被整段拿掉，片段间保留 0.3s 接缝。
        let map = build_compression_map(0.0, 100.0, &[(10.0, 20.0), (30.0, 40.0)])
            .expect("有压缩价值时应建图");
        let pieces = map.pieces();
        assert_eq!(pieces.len(), 2, "{pieces:?}");
        assert!(
            (pieces[0].0 - 9.6).abs() < 0.01 && (pieces[0].1 - 20.4).abs() < 0.01,
            "{pieces:?}"
        );
        assert!(
            (pieces[1].0 - 29.6).abs() < 0.01 && (pieces[1].1 - 40.4).abs() < 0.01,
            "{pieces:?}"
        );
        assert!(
            (map.compressed_duration() - 21.9).abs() < 0.01,
            "{}",
            map.compressed_duration()
        );
    }

    #[test]
    fn compression_map_round_trips_speech_times_and_folds_seams() {
        let map = build_compression_map(0.0, 100.0, &[(10.0, 20.0), (30.0, 40.0)]).unwrap();
        assert!((map.map_start(5.0) - 14.6).abs() < 0.01);
        assert!((map.map_end(5.0) - 14.6).abs() < 0.01);
        // 接缝区（压缩时间 10.8..11.1）：开始归下一片段、结束归上一片段。
        assert!((map.map_start(11.0) - 29.6).abs() < 0.01);
        assert!((map.map_end(11.0) - 20.4).abs() < 0.01);
        assert!((map.map_end(999.0) - 40.4).abs() < 0.01);
    }

    #[test]
    fn compression_map_none_when_nothing_to_compress() {
        // 整块都是语音：恒等映射，不建图（走原路）。
        assert!(build_compression_map(0.0, 100.0, &[(0.0, 100.0)]).is_none());
        assert!(build_compression_map(0.0, 100.0, &[]).is_none());
        assert!(build_compression_map(50.0, 60.0, &[(10.0, 20.0)]).is_none());
    }

    #[test]
    fn refined_plan_without_speech_falls_back_to_hard_chunks() {
        let chunks = plan_chunks_refined(150.0, &[], 60.0);
        assert!(chunks.len() >= 2, "{:?}", chunk_bounds(&chunks));
        assert!((chunks[0].start).abs() < 0.01);
        assert!((chunks.last().unwrap().end - 150.0).abs() < 0.01);
    }

    #[test]
    fn aed_filter_keeps_short_utterances_and_padded_speech_but_drops_long_nonspeech() {
        let vad = vec![
            (72.80, 73.66),   // 0.86s 短口头禅，无 AED speech → 必须保留
            (275.03, 289.55), // 14.52s 纯电动工具，无 AED speech → 剔除
            (300.00, 304.00), // 4.0s，AED speech 在边界容差 0.25s 内 → 保留
            (623.99, 624.48), // 0.49s 短词，无 AED speech → 必须保留
            (728.50, 737.92), // 9.42s 纯合唱，无 AED speech → 剔除
            (1048.0, 1051.8), // 3.8s 有 speech 重叠 → 保留
        ];
        let aed_speech = vec![
            (304.15, 305.00), // 距 304.00 仅 0.15s <= 0.25s 容差
            (359.86, 374.76), // VAD 未检出的电锯误报 → 不得反向加入
            (1048.5, 1050.2),
        ];
        let kept = filter_vad_with_aed(&vad, &aed_speech);
        assert_eq!(
            kept,
            vec![
                (72.80, 73.66),
                (300.00, 304.00),
                (623.99, 624.48),
                (1048.0, 1051.8),
            ]
        );
    }

    #[test]
    fn aed_filter_fails_open_when_it_would_drop_every_vad_segment() {
        let vad = vec![(10.0, 14.0), (20.0, 26.0)];
        let kept = filter_vad_with_aed(&vad, &[]);
        assert_eq!(kept, vad, "不得静默清空全部 VAD 候选");
        assert!(filter_vad_with_aed(&[], &[(0.0, 5.0)]).is_empty());
    }

    #[test]
    fn aed_filter_fails_open_when_aed_speech_is_empty_even_with_mixed_lengths() {
        let vad = vec![(0.0, 0.8), (10.0, 40.0)];
        let kept = filter_vad_with_aed(&vad, &[]);
        assert_eq!(kept, vad, "AED 全程零 speech 时不得误删混合候选中的长段");
    }

    #[test]
    fn aed_filter_includes_exact_pad_boundary_and_fails_open_on_invalid_aed() {
        let vad = vec![(10.0, 14.0), (20.0, 24.0), (30.0, 34.0)];
        let boundary = vec![(9.0, 9.75), (34.25, 35.0)];
        assert_eq!(
            filter_vad_with_aed(&vad, &boundary),
            vec![(10.0, 14.0), (30.0, 34.0)],
            "恰好相距 0.25s 容差端点应判为重叠"
        );
        assert_eq!(
            filter_vad_with_aed(&vad, &[(10.0, 11.0), (f32::NAN, 12.0)]),
            vad,
            "AED 含 NaN 区间应 fail-open"
        );
        assert_eq!(
            filter_vad_with_aed(&vad, &[(15.0, 14.0)]),
            vad,
            "AED 含倒置区间应 fail-open"
        );
    }
}

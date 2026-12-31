//! 成品字幕文档：已经断好句的带时间条目，加手工编辑（增删拆合、撤销重做）
//! 与 SRT / VTT / ASS / LRC 成品导出。
//!
//! 与 `timeline::render` 的分工必须分清：
//! - timeline 是词级原始数据，`render` 负责重新断句、生成新的条目序列
//!   （历史导出、CLI render 走这条路）；
//! - 本模块只处理已经断好的成品条目，导出逐字使用条目文字与起止时间，
//!   **不重新断句、不改写**。条目顺序与时间原样落盘（只重新编号、跳过
//!   正文为空的条目，与管线导出的既有口径一致），因此用户手工设定的
//!   重叠或乱序时间不会被导出路径悄悄改掉。
//!
//! `cues_from_timeline` 是唯一的交界：打开完成任务 / 历史结果时，用原始
//! timeline JSON 重新生成一次成品条目（或在编辑器里点「重新生成」），
//! 生成后一切编辑都只动本模块的条目，不再回 timeline。

use std::collections::BTreeMap;

use crate::subtitle::styled::{AssStyle, oneasr_style_comment};
use crate::text_script::TextScript;
use crate::timeline::{Cue, Timeline};

mod split;
pub use split::{SplitResult, SplitTarget};
mod undo;

use undo::{History, Patch};

/// 成品字幕的四种格式（外部打开、保存与导出共用同一套判定）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FinishedFormat {
    Srt,
    Vtt,
    Ass,
    Lrc,
}

impl FinishedFormat {
    pub fn from_extension(ext: &str) -> Option<Self> {
        match ext
            .trim()
            .trim_start_matches('.')
            .to_ascii_lowercase()
            .as_str()
        {
            "srt" => Some(Self::Srt),
            "vtt" => Some(Self::Vtt),
            "ass" => Some(Self::Ass),
            "lrc" => Some(Self::Lrc),
            _ => None,
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Srt => "srt",
            Self::Vtt => "vtt",
            Self::Ass => "ass",
            Self::Lrc => "lrc",
        }
    }
}

/// 卡拉OK 的一段逐字计时：正文片段与它自己的时长（毫秒，ASS 的厘秒 ×10）。
/// 与条目纯文本分开存放——条目文字被编辑后，这份计时按 `(起, 止, 正文)`
/// 精确键匹配原条目，改掉文字的条目自然失效、撤销回来又重新命中。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KaraokeSegment {
    pub duration_ms: u64,
    pub text: String,
}

/// 一份成品字幕文档：条目序列 + 文档样式 + 各自上次保存时的基线（判脏）
/// + 条目与样式共用的撤销 / 重做历史。
///
/// 每个手工操作只记一处局部补丁（见 `undo` 子模块：改字/改时间 1 条、
/// 增删拆合是受影响的相邻几条、改样式是两份样式参数），不再把整张条目表
/// 克隆进历史栈；唯一整表记账的是 `replace_all`——重做必须能回到生成后
/// 的整表，没有局部公式可重算。条目与样式补丁同栈同序：撤销严格按编辑
/// 先后逆序退一步当下那一步，不分种类。撤销 / 重做永不重新计算条目
/// ——这保证了编辑历史与导出都不会碰断句结果。保存基线仍留一份条目整表
/// 与一份样式（只在新建与 `mark_saved` 时更新，不是每次编辑），判脏仍用
/// 比较，故「撤销回基线即干净」的语义与旧整表快照实现一致。
#[derive(Debug, Clone)]
pub struct FinishedDoc {
    cues: Vec<Cue>,
    saved: Vec<Cue>,
    style: AssStyle,
    saved_style: AssStyle,
    cue_styles: Vec<Option<AssStyle>>,
    saved_cue_styles: Vec<Option<AssStyle>>,
    // 纯文本另存改变条数时保留完整的 ASS 基线，避免截掉末尾覆盖。
    ass_baseline: Option<Vec<Option<AssStyle>>>,
    history: History,
    rev: u64,
}

impl FinishedDoc {
    /// 以给定条目新建文档：重新编号（序号只是展示位，不进领域状态），
    /// 并把这份条目表记为「已保存」基线。样式取本机默认。
    pub fn new(cues: Vec<Cue>) -> Self {
        Self::new_with_style(cues, AssStyle::default())
    }

    /// 以给定条目与样式新建文档：样式先钳制，条目与样式一并记为
    /// 「已保存」基线（新建即干净）。从外部 ASS 恢复样式时用这条路把
    /// `parse_oneasr_style` 的结果带进来，而不是新建后再改一遍（那会
    /// 留一步假的样式撤销并把文档标脏）。
    pub fn new_with_style(cues: Vec<Cue>, style: AssStyle) -> Self {
        Self::new_with_styles(cues, style, Vec::new())
    }
    pub fn new_with_styles(
        cues: Vec<Cue>,
        style: AssStyle,
        mut cue_styles: Vec<Option<AssStyle>>,
    ) -> Self {
        cue_styles.resize(cues.len(), None);
        for item in &mut cue_styles {
            *item = item.take().map(AssStyle::clamped);
        }
        let cues = renumbered(cues);
        let style = style.clamped();
        Self {
            saved: cues.clone(),
            saved_cue_styles: cue_styles.clone(),
            cue_styles,
            ass_baseline: None,
            cues,
            saved_style: style.clone(),
            style,
            history: History::new(),
            rev: 0,
        }
    }

    /// 文档内容或样式每次实际发生修改（含撤销/重做）时单调递增。
    pub fn revision(&self) -> u64 {
        self.rev
    }

    /// 当前文档样式（只读）。要改样式走 [`Self::set_style`]，那条路带撤销。
    pub fn style(&self) -> &AssStyle {
        &self.style
    }

    /// 改文档样式并记入与条目共用的撤销栈（一步）：新样式先钳制，钳制后
    /// 与当前相同则无操作成功返回（不留痕、不作废重做线，与条目编辑同口径）。
    pub fn set_style(&mut self, style: AssStyle) -> bool {
        let after = style.clamped();
        if after == self.style {
            return true;
        }
        let patch = Patch::style(self.style.clone(), after);
        patch.apply_forward(&mut self.cues, &mut self.style, &mut self.cue_styles);
        self.history.record(patch);
        self.rev = self.rev.wrapping_add(1);
        true
    }

    pub fn cue_styles(&self) -> &[Option<AssStyle>] {
        &self.cue_styles
    }
    pub fn cue_style(&self, ix: usize) -> Option<&AssStyle> {
        self.cue_styles.get(ix)?.as_ref()
    }
    pub fn effective_style_for(&self, ix: usize) -> &AssStyle {
        self.cue_style(ix).unwrap_or(&self.style)
    }
    pub fn cue_style_override_count(&self) -> usize {
        self.cue_styles.iter().flatten().count()
    }
    pub fn has_cue_style_overrides(&self) -> bool {
        self.cue_styles.iter().any(Option::is_some)
    }
    pub fn set_cue_style(&mut self, ix: usize, style: Option<AssStyle>) -> bool {
        let Some(before) = self.cue_styles.get(ix) else {
            return false;
        };
        let after = style.map(AssStyle::clamped);
        if *before != after {
            self.apply_patch(Patch::CueStyle {
                ix,
                before: before.clone(),
                after,
            });
        }
        true
    }
    pub fn clear_cue_style(&mut self, ix: usize) -> bool {
        self.set_cue_style(ix, None)
    }
    pub fn clear_all_cue_styles(&mut self) -> bool {
        if self.has_cue_style_overrides() {
            self.apply_patch(Patch::AllCueStyles {
                before: self.cue_styles.clone(),
                after: vec![None; self.len()],
            });
        }
        true
    }

    fn edit_cues(
        &mut self,
        start: usize,
        before: Vec<Cue>,
        after: Vec<Cue>,
        after_styles: Vec<Option<AssStyle>>,
    ) {
        debug_assert_eq!(after.len(), after_styles.len());
        let before_styles = self.cue_styles[start..start + before.len()].to_vec();
        self.apply_patch(Patch::Cues {
            start,
            before,
            after,
            before_styles,
            after_styles,
        });
    }
    pub fn cues(&self) -> &[Cue] {
        &self.cues
    }

    pub fn len(&self) -> usize {
        self.cues.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cues.is_empty()
    }

    pub fn get(&self, ix: usize) -> Option<&Cue> {
        self.cues.get(ix)
    }

    /// 与上次保存的条目表或样式不一致即脏；撤销回基线自动变干净，
    /// 不需要额外标记。样式是否单独脏见 [`Self::style_dirty`]。
    pub fn is_dirty(&self) -> bool {
        self.cues != self.saved || self.style_dirty()
    }

    /// 样式基线包含逐条覆盖表，改字或改时间不改变样式，
    /// 只改了样式的文档条目不脏（看各自维度时用这条）。
    /// 当当前与基线均无任何逐条覆盖时，单纯增删拆合条目不触发样式脏。
    pub fn style_dirty(&self) -> bool {
        let baseline = self.ass_baseline.as_ref().unwrap_or(&self.saved_cue_styles);
        self.style != self.saved_style || !cue_styles_equal(&self.cue_styles, baseline)
    }

    /// 把当前条目表与样式一并记为已保存基线（写盘成功后调用，如保存为
    /// 带 `OneAsrStyle` 元数据的 ASS）。
    pub fn mark_saved(&mut self) {
        self.saved = self.cues.clone();
        self.saved_style = self.style.clone();
        self.saved_cue_styles.clone_from(&self.cue_styles);
        self.ass_baseline = None;
    }

    /// 只把条目表记为已保存基线，样式基线不动：保存为不写样式的格式
    /// （SRT / VTT / LRC）后调用——条目维度清脏，样式维度仍如实报脏。
    pub fn mark_cues_saved(&mut self) {
        self.saved = self.cues.clone();
        if self.saved.len() != self.saved_cue_styles.len() {
            self.ass_baseline
                .get_or_insert_with(|| self.saved_cue_styles.clone());
            self.saved_cue_styles.resize(self.saved.len(), None);
        }
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    pub fn undo(&mut self) -> bool {
        let changed = self
            .history
            .undo(&mut self.cues, &mut self.style, &mut self.cue_styles);
        if changed {
            self.rev = self.rev.wrapping_add(1);
        }
        changed
    }

    pub fn redo(&mut self) -> bool {
        let changed = self
            .history
            .redo(&mut self.cues, &mut self.style, &mut self.cue_styles);
        if changed {
            self.rev = self.rev.wrapping_add(1);
        }
        changed
    }

    /// 执行一处已组装好的局部补丁并记入历史：应用与记录走同一条路，
    /// 调用点只负责在改动前抓好受影响的那几条（`before`）与改法（`after`）。
    /// 无效 / 无变化的编辑必须在到达这里之前返回——它们不留痕、也不作废
    /// 重做线（与旧整表实现一致）。
    fn apply_patch(&mut self, patch: Patch) {
        patch.apply_forward(&mut self.cues, &mut self.style, &mut self.cue_styles);
        self.history.record(patch);
        self.rev = self.rev.wrapping_add(1);
    }

    /// 改一条文字（逐字采用，不做任何文本加工）。
    pub fn set_text(&mut self, ix: usize, text: impl Into<String>) -> bool {
        let Some(before) = self.cues.get(ix).cloned() else {
            return false;
        };
        let text = text.into();
        if before.text == text {
            return true;
        }
        let mut after = before.clone();
        after.text = text;
        self.edit_cues(
            ix,
            vec![before],
            vec![after],
            vec![self.cue_styles[ix].clone()],
        );
        true
    }

    /// 改一条的起止时间（毫秒）。结束早于开始时拒绝且不留痕——
    /// 时间轴上没有「负时长条目」，拒绝比悄悄钳制更可预期。
    pub fn set_times(&mut self, ix: usize, start_ms: u64, end_ms: u64) -> Result<(), String> {
        if end_ms < start_ms {
            return Err("end time is before start time".to_string());
        }
        let Some(cue) = self.cues.get(ix) else {
            return Err("cue index out of range".to_string());
        };
        if cue.start_ms == start_ms && cue.end_ms == end_ms {
            return Ok(());
        }
        let before = cue.clone();
        let mut after = before.clone();
        after.start_ms = start_ms;
        after.end_ms = end_ms;
        self.edit_cues(
            ix,
            vec![before],
            vec![after],
            vec![self.cue_styles[ix].clone()],
        );
        Ok(())
    }

    /// 一次改一条的文字与起止时间（编辑行提交时用）：只压一步撤销，
    /// 避免「撤销一次只回退时间、文字还在」的半步状态。时间非法时整单拒绝。
    pub fn set_cue(
        &mut self,
        ix: usize,
        text: impl Into<String>,
        start_ms: u64,
        end_ms: u64,
    ) -> Result<(), String> {
        if end_ms < start_ms {
            return Err("end time is before start time".to_string());
        }
        let Some(cue) = self.cues.get(ix) else {
            return Err("cue index out of range".to_string());
        };
        let text = text.into();
        if cue.start_ms == start_ms && cue.end_ms == end_ms && cue.text == text {
            return Ok(());
        }
        let before = cue.clone();
        let mut after = before.clone();
        after.start_ms = start_ms;
        after.end_ms = end_ms;
        after.text = text;
        self.edit_cues(
            ix,
            vec![before],
            vec![after],
            vec![self.cue_styles[ix].clone()],
        );
        Ok(())
    }

    /// 在 `ix` 之后插入一条空白条目并返回其位置。
    /// 时间取与左邻的衔接：从左邻结束开始，能给一秒就给一秒，
    /// 右邻开始得早就停在右邻开始处（不制造重叠）。
    pub fn insert_after(&mut self, ix: Option<usize>) -> Option<usize> {
        let at = match ix {
            Some(ix) if ix < self.cues.len() => ix + 1,
            _ => self.cues.len(),
        };
        let (start_ms, end_ms) = if at == 0 {
            (0, 1_000)
        } else {
            let start_ms = self.cues[at - 1].end_ms;
            let end_ms = match self.cues.get(at) {
                Some(next) => (start_ms + 1_000).min(next.start_ms).max(start_ms),
                None => start_ms + 1_000,
            };
            (start_ms, end_ms)
        };
        self.edit_cues(
            at,
            Vec::new(),
            vec![Cue {
                index: at + 1,
                start_ms,
                end_ms,
                text: String::new(),
            }],
            vec![None],
        );
        Some(at)
    }

    pub fn delete(&mut self, ix: usize) -> bool {
        let Some(before) = self.cues.get(ix).cloned() else {
            return false;
        };
        self.edit_cues(ix, vec![before], Vec::new(), vec![]);
        true
    }

    /// 把 `ix` 与下一条合并：时间取并集，文字按书写体系拼接
    /// （拉丁词之间补空格、CJK 直接相连）。
    pub fn merge_with_next(&mut self, ix: usize) -> bool {
        let (Some(left), Some(right)) =
            (self.cues.get(ix).cloned(), self.cues.get(ix + 1).cloned())
        else {
            return false;
        };
        let merged = Cue {
            index: left.index,
            start_ms: left.start_ms.min(right.start_ms),
            end_ms: left.end_ms.max(right.end_ms),
            text: join_texts(&left.text, &right.text),
        };
        self.edit_cues(
            ix,
            vec![left, right],
            vec![merged],
            vec![
                self.cue_styles[ix]
                    .clone()
                    .or_else(|| self.cue_styles[ix + 1].clone()),
            ],
        );
        true
    }

    /// 批量删除若干条（任意下标；重复与越界忽略）：整批只记一步撤销，
    /// 未删条目的逐条样式与逐字计时键原样保留。
    pub fn delete_many(&mut self, indices: &[usize]) -> bool {
        let mut idxs: Vec<usize> = indices
            .iter()
            .copied()
            .filter(|&ix| ix < self.cues.len())
            .collect();
        idxs.sort_unstable();
        idxs.dedup();
        if idxs.is_empty() {
            return false;
        }
        let start = idxs[0];
        let end = *idxs.last().unwrap_or(&start);
        let mut removed = idxs.into_iter().peekable();
        let mut before = Vec::with_capacity(end - start + 1);
        let mut after = Vec::new();
        let mut before_styles = Vec::with_capacity(end - start + 1);
        let mut after_styles = Vec::new();
        for ix in start..=end {
            before.push(self.cues[ix].clone());
            before_styles.push(self.cue_styles[ix].clone());
            if removed.peek() == Some(&ix) {
                removed.next();
                continue;
            }
            after.push(self.cues[ix].clone());
            after_styles.push(self.cue_styles[ix].clone());
        }
        self.apply_patch(Patch::Cues {
            start,
            before,
            after,
            before_styles,
            after_styles,
        });
        true
    }

    /// 连续合并 `start..=end`：时间取并集、文字按书写体系拼接，样式沿用
    /// 区间内第一条非空覆盖（与两条合并的规则一致）。整段只记一步撤销。
    pub fn merge_range(&mut self, start: usize, end: usize) -> bool {
        if start >= end || end >= self.cues.len() {
            return false;
        }
        let before: Vec<Cue> = self.cues[start..=end].to_vec();
        let before_styles: Vec<Option<AssStyle>> = self.cue_styles[start..=end].to_vec();
        let mut merged = before[0].clone();
        merged.start_ms = before.iter().map(|c| c.start_ms).min().unwrap_or(0);
        merged.end_ms = before.iter().map(|c| c.end_ms).max().unwrap_or(0);
        merged.text = before
            .iter()
            .map(|c| c.text.as_str())
            .fold(String::new(), |acc, text| join_texts(&acc, text));
        let style = before_styles.iter().find_map(|s| s.clone());
        self.apply_patch(Patch::Cues {
            start,
            before,
            after: vec![merged],
            before_styles,
            after_styles: vec![style],
        });
        true
    }

    /// 批量改正文（查找替换全部）：只替换给定条目，时间、样式覆盖与
    /// 其它条目的逐字计时都不动；整批只记一步撤销。
    pub fn set_texts(&mut self, edits: &[(usize, String)]) -> bool {
        let mut map: BTreeMap<usize, String> = BTreeMap::new();
        for (ix, text) in edits {
            if *ix < self.cues.len() {
                map.insert(*ix, text.clone());
            }
        }
        let changed: Vec<usize> = map
            .iter()
            .filter(|(ix, text)| self.cues[**ix].text != **text)
            .map(|(ix, _)| *ix)
            .collect();
        if changed.is_empty() {
            return false;
        }
        let start = changed[0];
        let end = *changed.last().unwrap_or(&start);
        let before = self.cues[start..=end].to_vec();
        let before_styles = self.cue_styles[start..=end].to_vec();
        let mut after = before.clone();
        for (ix, text) in map {
            if (start..=end).contains(&ix) {
                after[ix - start].text = text;
            }
        }
        let after_styles = before_styles.clone();
        self.apply_patch(Patch::Cues {
            start,
            before,
            after,
            before_styles,
            after_styles,
        });
        true
    }

    /// 给一组条目设置或清除逐条样式覆盖：整批只记一步撤销，其余条目不动。
    pub fn set_cue_styles(&mut self, indices: &[usize], style: Option<AssStyle>) -> bool {
        let mut idxs: Vec<usize> = indices
            .iter()
            .copied()
            .filter(|&ix| ix < self.cues.len())
            .collect();
        idxs.sort_unstable();
        idxs.dedup();
        if idxs.is_empty() {
            return true;
        }
        let after_one = style.map(AssStyle::clamped);
        let before: Vec<Option<AssStyle>> =
            idxs.iter().map(|&ix| self.cue_styles[ix].clone()).collect();
        let after: Vec<Option<AssStyle>> = idxs.iter().map(|_| after_one.clone()).collect();
        if before == after {
            return true;
        }
        self.apply_patch(Patch::CueStyles {
            indices: idxs,
            before,
            after,
        });
        true
    }

    /// 把一组条目整体平移 `delta_ms` 时允许的位移：不能把任何条目推到负时间，
    /// 不能穿透未选中的相邻条目，也不能加重已有重叠。已有重叠时只允许朝
    /// 消除重叠的方向移动（左压到前一条则禁左，右压到后一条则禁右）。
    /// 返回值钳在安全区间内；非法输入回 0。
    pub fn clamp_group_shift(cues: &[Cue], indices: &[usize], delta_ms: i64) -> i64 {
        let mut idxs: Vec<usize> = indices
            .iter()
            .copied()
            .filter(|&ix| ix < cues.len())
            .collect();
        idxs.sort_unstable();
        idxs.dedup();
        if idxs.is_empty() {
            return 0;
        }
        let mut selected_mask = vec![false; cues.len()];
        for &ix in &idxs {
            selected_mask[ix] = true;
        }
        let mut prefix_max_end: Vec<Option<u64>> = vec![None; cues.len()];
        let mut max_end: Option<u64> = None;
        for (ix, cue) in cues.iter().enumerate() {
            prefix_max_end[ix] = max_end;
            if !selected_mask[ix] {
                max_end = Some(max_end.map_or(cue.end_ms, |end| end.max(cue.end_ms)));
            }
        }
        let mut suffix_min_start: Vec<Option<u64>> = vec![None; cues.len()];
        let mut min_start: Option<u64> = None;
        for ix in (0..cues.len()).rev() {
            suffix_min_start[ix] = min_start;
            if !selected_mask[ix] {
                min_start =
                    Some(min_start.map_or(cues[ix].start_ms, |start| start.min(cues[ix].start_ms)));
            }
        }
        let mut lo = i64::MIN / 4;
        let mut hi = i64::MAX / 4;
        for &ix in &idxs {
            let cue = &cues[ix];
            lo = lo.max(-(cue.start_ms as i64));
            if let Some(prev_end) = prefix_max_end[ix] {
                let boundary = prev_end as i64 - cue.start_ms as i64;
                // 已与前面的未选条目重叠/相接时禁止继续向左；有间隙时可左移
                // 到刚好贴上，不能穿过去。
                lo = lo.max(if boundary >= 0 { 0 } else { boundary });
            }
            if let Some(next_start) = suffix_min_start[ix] {
                let boundary = next_start as i64 - cue.end_ms as i64;
                // 已与后面的未选条目重叠/相接时禁止继续向右；有间隙时可右移
                // 到刚好贴上，不能穿过去。
                hi = hi.min(if boundary <= 0 { 0 } else { boundary });
            }
        }
        if lo > hi {
            return 0;
        }
        delta_ms.clamp(lo, hi)
    }

    /// 批量平移一组条目的时间（同一补丁、一步撤销）。返回实际位移；
    /// 位移被钳成 0 或没有有效条目时返回 None，不留痕。
    pub fn shift_times(&mut self, indices: &[usize], delta_ms: i64) -> Option<i64> {
        let mut idxs: Vec<usize> = indices
            .iter()
            .copied()
            .filter(|&ix| ix < self.cues.len())
            .collect();
        idxs.sort_unstable();
        idxs.dedup();
        if idxs.is_empty() {
            return None;
        }
        let applied = Self::clamp_group_shift(&self.cues, &idxs, delta_ms);
        if applied == 0 {
            return None;
        }
        let start = idxs[0];
        let end = *idxs.last().unwrap_or(&start);
        let before = self.cues[start..=end].to_vec();
        let before_styles = self.cue_styles[start..=end].to_vec();
        let mut after = before.clone();
        for &ix in &idxs {
            let slot = &mut after[ix - start];
            slot.start_ms = (slot.start_ms as i64 + applied) as u64;
            slot.end_ms = (slot.end_ms as i64 + applied) as u64;
        }
        let after_styles = before_styles.clone();
        self.apply_patch(Patch::Cues {
            start,
            before,
            after,
            before_styles,
            after_styles,
        });
        Some(applied)
    }

    /// 用新条目替换 `start..=end`（局部重新断句/转写/生成时间轴共用）：
    /// 新条目继承区间首条的逐条样式覆盖，整段只记一步撤销；未涉及的条目
    /// 及其逐字计时原样保留。
    pub fn replace_range(&mut self, start: usize, end: usize, new_cues: Vec<Cue>) -> bool {
        if start >= self.cues.len() || end < start || end >= self.cues.len() {
            return false;
        }
        let before = self.cues[start..=end].to_vec();
        let before_styles = self.cue_styles[start..=end].to_vec();
        let inherited = self.cue_styles[start].clone();
        // 同条数替换（如局部重算时间轴）逐条保留原样式；条数变化时
        // 新条目继承区间首条样式，与拆分口径一致。
        let after_styles = if new_cues.len() == before.len() {
            before_styles.clone()
        } else {
            vec![inherited; new_cues.len()]
        };
        if before == new_cues && before_styles == after_styles {
            return false;
        }
        self.apply_patch(Patch::Cues {
            start,
            before,
            after: new_cues,
            before_styles,
            after_styles,
        });
        true
    }

    /// 整表替换（从 timeline 重新生成时用）：补丁范围是整表（唯一例外，
    /// 见 `undo` 子模块），故「重新生成」随时可撤销回编辑中的版本、重做
    /// 可回到生成后的表，不会静默吞掉手工修改。即使新表与当前相同也记
    /// 一步（与旧整表实现一致：它无条件压栈）。
    pub fn replace_all(&mut self, cues: Vec<Cue>) {
        let before = self.cues.clone();
        let new_len = cues.len();
        self.edit_cues(0, before, renumbered(cues), vec![None; new_len]);
    }

    pub fn to_srt(&self) -> String {
        render_finished(&self.cues, FinishedFormat::Srt)
    }

    pub fn to_vtt(&self) -> String {
        render_finished(&self.cues, FinishedFormat::Vtt)
    }

    pub fn to_lrc(&self) -> String {
        render_finished(&self.cues, FinishedFormat::Lrc)
    }

    pub fn to_ass(&self) -> String {
        insert_oneasr_style_marker(
            render_finished(&self.cues, FinishedFormat::Ass),
            &self.style,
            &super::styled::oneasr_cue_styles_comment(&self.cues, &self.cue_styles),
        )
    }

    pub fn export(&self, format: FinishedFormat) -> String {
        if format == FinishedFormat::Ass {
            self.to_ass()
        } else {
            render_finished(&self.cues, format)
        }
    }
}

/// 在 ASS 文本头一行后插入文档样式的专有元数据注释（`OneAsrStyle`）：
/// 对白本身是成品导出的逐字直写、没有样式通道，样式靠这行注释随文件
/// 往返（`styled::parse_oneasr_style` 读）。找不到换行就原样返回，宁可
/// 没有标记也不拼坏文本。
fn insert_oneasr_style_marker(rendered: String, style: &AssStyle, extra: &str) -> String {
    let Some(split) = rendered.find('\n') else {
        return rendered;
    };
    let mut out = String::with_capacity(rendered.len() + 512);
    out.push_str(&rendered[..=split]);
    out.push_str(&oneasr_style_comment(style));
    out.push_str(extra);
    out.push_str(&rendered[split + 1..]);
    out
}

fn cue_styles_equal(a: &[Option<AssStyle>], b: &[Option<AssStyle>]) -> bool {
    (a.iter().all(Option::is_none) && b.iter().all(Option::is_none)) || a == b
}

fn renumbered(mut cues: Vec<Cue>) -> Vec<Cue> {
    for (ix, cue) in cues.iter_mut().enumerate() {
        cue.index = ix + 1;
    }
    cues
}

/// 两段文字的拼接规则：拉丁字母相邻时补一个空格（否则单词粘连），
/// 其余情况（CJK、标点开头）直接相连。
fn join_texts(left: &str, right: &str) -> String {
    let left = left.trim_end();
    let right = right.trim_start();
    if left.is_empty() {
        return right.to_string();
    }
    if right.is_empty() {
        return left.to_string();
    }
    let needs_space = left
        .chars()
        .next_back()
        .is_some_and(|c| c.is_ascii_alphanumeric())
        && right
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric());
    if needs_space {
        format!("{left} {right}")
    } else {
        format!("{left}{right}")
    }
}

/// 成品条目 → SRT / VTT / ASS / LRC，逐条直写。
///
/// 与管线里的 `to_srt_from_cues` 有意不同：管线导出会排序、钳制重叠、
/// 丢弃空条目（那是「重新生成」的口径）；成品导出是「编辑结果落盘」——
/// 条目顺序与起止时间原样保留，只重新编号，并跳过正文为空的条目
/// （空条目留在文档里是为了继续编辑它，不该落盘成空字幕）。
pub fn render_finished(cues: &[Cue], format: FinishedFormat) -> String {
    let visible: Vec<&Cue> = cues
        .iter()
        .filter(|cue| !cue.text.trim().is_empty())
        .collect();
    match format {
        FinishedFormat::Srt => {
            let mut out = String::new();
            for (ix, cue) in visible.iter().enumerate() {
                out.push_str(&(ix + 1).to_string());
                out.push('\n');
                out.push_str(&format!(
                    "{} --> {}\n",
                    crate::subtitle::srt::format_ms_to_srt_time(cue.start_ms),
                    crate::subtitle::srt::format_ms_to_srt_time(cue.end_ms),
                ));
                out.push_str(cue.text.trim());
                out.push_str("\n\n");
            }
            out
        }
        FinishedFormat::Vtt => {
            let mut out = String::from("WEBVTT\n\n");
            for cue in &visible {
                out.push_str(&format!(
                    "{} --> {}\n",
                    crate::subtitle::vtt::format_ms_to_vtt_time(cue.start_ms),
                    crate::subtitle::vtt::format_ms_to_vtt_time(cue.end_ms),
                ));
                out.push_str(cue.text.trim());
                out.push_str("\n\n");
            }
            out
        }
        FinishedFormat::Ass => {
            // 无词级时间的成品条目只写普通对白行，不伪造卡拉OK词时间：
            // 逐词高亮继续由 timeline 渲染（历史导出）负责。
            let style = crate::subtitle::ass::KaraokeStyle::default();
            let mut out = String::new();
            crate::subtitle::ass::header(&mut out, &style);
            for cue in &visible {
                let body = cue.text.trim().replace('\n', "\\N");
                out.push_str(&format!(
                    "Dialogue: 0,{},{},Karaoke,,0,0,0,,{}\n",
                    crate::subtitle::ass::fmt_ass_time(cue.start_ms),
                    crate::subtitle::ass::fmt_ass_time(cue.end_ms),
                    body,
                ));
            }
            out
        }
        FinishedFormat::Lrc => {
            if visible.is_empty() {
                return String::new();
            }
            let mut out = String::from("[by:OneAsr]\n");
            for cue in &visible {
                let body = crate::subtitle::lrc::collapse_lrc_text(&cue.text);
                out.push_str(&format!(
                    "[{}]{}\n",
                    crate::subtitle::lrc::format_ms_to_lrc_time(cue.start_ms),
                    body,
                ));
            }
            out
        }
    }
}

/// 毫秒 → SRT 时间戳（编辑框展示与默认值共用，不另抄一份格式）。
pub fn format_srt_timestamp(total_ms: u64) -> String {
    crate::subtitle::srt::format_ms_to_srt_time(total_ms)
}

/// 解析入口：按格式分发，任一条可读条目都没有就整份拒绝
/// （空文件不该变成一份「打开成功但空」的文档，让人对着空表困惑）。
pub fn parse_finished(text: &str, format: FinishedFormat) -> Result<Vec<Cue>, String> {
    let cues = match format {
        FinishedFormat::Srt => parse_srt(text),
        FinishedFormat::Vtt => parse_vtt(text),
        FinishedFormat::Ass => parse_ass(text),
        FinishedFormat::Lrc => crate::subtitle::lrc::parse_lrc(text),
    };
    if cues.is_empty() {
        return Err("no cues found in subtitle text".to_string());
    }
    Ok(renumbered(cues))
}

fn normalized_lines(text: &str) -> String {
    text.trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n")
}

/// SRT 解析：序号行可选，时间行之后到块尾都是正文（多行原样保留，
/// 只去掉每行尾空白与块首尾空行）。结束时间后的定位参数忽略。
pub fn parse_srt(text: &str) -> Vec<Cue> {
    let normalized = normalized_lines(text);
    let mut cues = Vec::new();
    for block in normalized.split("\n\n") {
        let lines: Vec<&str> = block.lines().collect();
        let Some(at) = lines.iter().position(|line| line.contains("-->")) else {
            continue;
        };
        let Some((start_ms, end_ms)) = parse_timing_line(lines[at]) else {
            continue;
        };
        let body = clean_body(&lines[at + 1..]);
        if body.is_empty() {
            continue;
        }
        cues.push(Cue {
            index: cues.len() + 1,
            start_ms,
            end_ms,
            text: body,
        });
    }
    cues
}

/// 判定一份 SRT 原文能否原地覆写（GUI「保存」回原文件）：严格、保守。
///
/// 只有解析后重渲染能逐字复现原文（允许的两处归一化见下）的文本才返回
/// `true`，即「规范且无损」。宽容解析（[`parse_srt`]）会静默丢弃或改写
/// 的东西一律判不安全，GUI 应保留它们能打开、但强制走另存：
/// - 跳块 / 丢块：序号不从 1 起连续、整块没有可读时间行（如注释块）、
///   正文为空的块、时间行不在块首（前面有杂行）、正文行里出现 ` --> `；
/// - 时间附加字段：结束时间之后的 `align:` / `position:` 等定位参数
///   （重渲染不写它们，往返不等即被识破）；
/// - 异常排版：时间戳不是规范 `HH:MM:SS,mmm`、箭头两侧空格异常、块间
///   不是恰好一个空行、开头/行尾空白、多余空行、孤立 `\r`、BOM；
/// - 时间区间不合法：`end < start`。
///
/// 允许的归一化只有两处，都不承载内容：CRLF 换行改写为 LF（规范重渲染
/// 的行尾），以及文件末块省略结尾空行（或连最后一个换行也省）。
/// 时间重叠 / 乱序不在检查内：成品导出逐字保留，能无损往返（见
/// `render_finished`）。
///
/// 用「往返逐字相等」当尺子而不是逐条手写清单：今后解析路径新增任何
/// 丢弃点（跳块、吞字段），重渲染立刻不等、自动判不安全，不用在每个
/// 丢弃点补判定。本函数不替换宽容解析——`parse_srt` 原样保留供另存。
pub fn srt_safe_to_overwrite(text: &str) -> bool {
    if text.is_empty() || text.starts_with('\u{feff}') {
        return false;
    }
    let normalized = text.replace("\r\n", "\n");
    if normalized.contains('\r') {
        return false;
    }
    let cues = parse_srt(&normalized);
    if cues.is_empty() {
        return false;
    }
    if cues
        .iter()
        .any(|cue| cue.end_ms < cue.start_ms || cue.text.lines().any(|line| line.contains("-->")))
    {
        return false;
    }
    let rendered = render_finished(&cues, FinishedFormat::Srt);
    // rendered 恒以 "\n\n" 收尾（每块一个空行含末块）。允许的仅剩两种
    // 末尾省略：省掉结尾空行（单个 \n），或省掉全部尾部换行。
    normalized == rendered
        || rendered
            .strip_suffix('\n')
            .is_some_and(|without_last_newline| normalized == without_last_newline)
        || rendered
            .strip_suffix("\n\n")
            .is_some_and(|without_final_blank| normalized == without_final_blank)
}

/// WebVTT 解析：`WEBVTT` 头、cue 标识行、`NOTE` 注释块都跳过，
/// 其余按 SRT 同法读时间行与正文。
pub fn parse_vtt(text: &str) -> Vec<Cue> {
    let normalized = normalized_lines(text);
    let mut cues = Vec::new();
    let mut lines = normalized.lines().peekable();
    // 头行（以及它后面紧跟着的空行由块逻辑自然吃掉）。
    if lines
        .peek()
        .is_some_and(|line| line.trim_start().starts_with("WEBVTT"))
    {
        lines.next();
    }
    let mut block: Vec<&str> = Vec::new();
    let flush = |block: &mut Vec<&str>, cues: &mut Vec<Cue>| {
        if block.is_empty() {
            return;
        }
        if block[0].trim_start().starts_with("NOTE") {
            block.clear();
            return;
        }
        if let Some(at) = block.iter().position(|line| line.contains("-->"))
            && let Some((start_ms, end_ms)) = parse_timing_line(block[at])
        {
            let body = clean_body(&block[at + 1..]);
            if !body.is_empty() {
                cues.push(Cue {
                    index: cues.len() + 1,
                    start_ms,
                    end_ms,
                    text: body,
                });
            }
        }
        block.clear();
    };
    for line in lines {
        if line.trim().is_empty() {
            flush(&mut block, &mut cues);
        } else {
            block.push(line);
        }
    }
    flush(&mut block, &mut cues);
    cues
}

/// ASS 解析：按 `[Events]` 的 `Format:` 行定位 Start / End / Text 列
/// （没有任何的ASS文件顺序并不统一），正文去掉样式标签、`\N` 还原成换行。
fn ass_dialogues(text: &str) -> Vec<(u64, u64, String)> {
    let normalized = normalized_lines(text);
    let (mut start_ix, mut end_ix, mut text_ix) = (1usize, 2usize, 9usize);
    let mut dialogues = Vec::new();
    for line in normalized.lines() {
        let line = line.trim_start();
        if let Some(rest) = line.strip_prefix("Format:") {
            let names: Vec<&str> = rest.split(',').map(|name| name.trim()).collect();
            for (ix, name) in names.iter().enumerate() {
                match name.to_ascii_lowercase().as_str() {
                    "start" => start_ix = ix,
                    "end" => end_ix = ix,
                    "text" => text_ix = ix,
                    _ => {}
                }
            }
            continue;
        }
        let Some(rest) = line.strip_prefix("Dialogue:") else {
            continue;
        };
        let fields: Vec<&str> = rest.splitn(10, ',').collect();
        let (Some(start_raw), Some(end_raw), Some(text_raw)) = (
            fields.get(start_ix),
            fields.get(end_ix),
            fields.get(text_ix),
        ) else {
            continue;
        };
        let (Some(start_ms), Some(end_ms)) = (parse_timestamp(start_raw), parse_timestamp(end_raw))
        else {
            continue;
        };
        if is_ass_drawing_entry(text_raw) {
            continue;
        }
        dialogues.push((
            start_ms,
            end_ms,
            text_raw.replace(super::styled::ASS_SOFT_BREAK, ""),
        ));
    }
    dialogues
}

/// ASS 解析：按 `[Events]` 的 `Format:` 行定位 Start / End / Text 列，
/// 正文去掉样式标签、换行符还原成换行；矢量绘图条目不是对白，跳过。
pub fn parse_ass(text: &str) -> Vec<Cue> {
    let mut cues = Vec::new();
    for (start_ms, end_ms, raw) in ass_dialogues(text) {
        let body = clean_ass_text(&raw);
        if body.is_empty() {
            continue;
        }
        cues.push(Cue {
            index: cues.len() + 1,
            start_ms,
            end_ms,
            text: body,
        });
    }
    cues
}

/// ASS 解析（带卡拉OK计时）：条目口径与 `parse_ass` 完全一致，
/// 第二元是该条的逐字计时段；没有 `\k` 类标签的条目段列表为空。
pub fn parse_ass_karaoke(text: &str) -> Vec<(Cue, Vec<KaraokeSegment>)> {
    let mut out = Vec::new();
    for (start_ms, end_ms, raw) in ass_dialogues(text) {
        let body = clean_ass_text(&raw);
        if body.is_empty() {
            continue;
        }
        let segments = normalize_karaoke_segments(ass_karaoke_segments(&raw), &body);
        out.push((
            Cue {
                index: out.len() + 1,
                start_ms,
                end_ms,
                text: body,
            },
            segments,
        ));
    }
    out
}

/// 一条 ASS 对白是不是矢量绘图（背景形状）而非台词：标签块里任意位置
/// 开了绘制模式（`\pN`，本应用圆角框的 `\pos(... )\an7\p1` 就不在
/// 块首），或正文已是路径命令的形状（`m`/`l`/`b`/`s` 后跟坐标）。
fn is_ass_drawing_entry(raw: &str) -> bool {
    let mut in_tag = false;
    let mut tag = String::new();
    for ch in raw.chars() {
        match ch {
            '{' if !in_tag => {
                in_tag = true;
                tag.clear();
            }
            '}' if in_tag => {
                in_tag = false;
                let bytes = tag.as_bytes();
                // \p<数字> 出现在块的任意位置都算（\pos 的 o 不是数字，天然排除）。
                if bytes
                    .windows(3)
                    .any(|w| w[0] == b'\\' && w[1] == b'p' && w[2].is_ascii_digit())
                {
                    return true;
                }
            }
            _ if in_tag => tag.push(ch),
            _ => {}
        }
    }
    let cleaned = clean_ass_text(raw);
    let mut tokens = cleaned.split_whitespace();
    matches!(tokens.next(), Some("m" | "l" | "b" | "s"))
        && tokens.next().is_some_and(|token| {
            token
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_digit() || c == '-' || c == '.')
        })
}

/// 标签块里最后一个卡拉OK时长的厘秒值（`\k`/`\K`/`\kf`/`\ko`），
/// 负数按 0（无意义的时长不值得整条丢弃）。
fn tag_karaoke_cs(tag: &str) -> Option<u64> {
    let bytes = tag.as_bytes();
    let mut found = None;
    let mut i = 0;
    while i + 1 < bytes.len() {
        if bytes[i] == b'\\' && (bytes[i + 1] == b'k' || bytes[i + 1] == b'K') {
            let mut j = i + 2;
            if j < bytes.len() && (bytes[j] == b'f' || bytes[j] == b'o') {
                j += 1;
            }
            let start = j;
            if j < bytes.len() && bytes[j] == b'-' {
                j += 1;
            }
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j > start {
                let digits = &tag[start..j];
                found = Some(if digits.starts_with('-') {
                    0
                } else {
                    digits.parse::<u64>().unwrap_or(0)
                });
                i = j;
                continue;
            }
        }
        i += 1;
    }
    found
}

/// 一段原始对白片段的纯文本：`\N`→换行、`\h`→空格、去标签，不做首尾裁剪
/// （与 `clean_ass_text` 同步骤，只少最后的 trim，供逐字计时对齐用）。
fn ass_piece_plain(raw: &str) -> String {
    let joined = raw.replace("\\N", "\n").replace("\\h", " ");
    let mut out = String::new();
    let mut in_tag = false;
    for ch in joined.chars() {
        match ch {
            '{' => in_tag = true,
            '}' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

/// 把一条对白原始文本按卡拉OK标签切成计时段；没有任何卡拉OK标签时返回空。
/// 首个标签之前的文字时长记 0（libass 里它在开始瞬间就已唱完）。
fn ass_karaoke_segments(raw: &str) -> Vec<KaraokeSegment> {
    let mut segments = Vec::new();
    let mut current_ms = 0u64;
    let mut piece = String::new();
    let mut in_tag = false;
    let mut tag = String::new();
    let mut found = false;
    for ch in raw.chars() {
        match ch {
            '{' if !in_tag => {
                in_tag = true;
                tag.clear();
            }
            '}' if in_tag => {
                in_tag = false;
                if let Some(cs) = tag_karaoke_cs(&tag) {
                    found = true;
                    segments.push(KaraokeSegment {
                        duration_ms: current_ms,
                        text: ass_piece_plain(&piece),
                    });
                    piece.clear();
                    current_ms = cs.saturating_mul(10);
                }
            }
            _ if !in_tag => piece.push(ch),
            _ => tag.push(ch),
        }
    }
    if !found {
        return Vec::new();
    }
    segments.push(KaraokeSegment {
        duration_ms: current_ms,
        text: ass_piece_plain(&piece),
    });
    segments
}

/// 把计时段的拼接文本对齐到条目正文（`clean_ass_text` 已 trim 过）：
/// 头尾空白从首尾段扣掉，无字又无时长的空段丢弃；对不齐就整条作废返回空，
/// 宁可没有逐字高亮，也不能拿错位的字节范围去涂字。
fn normalize_karaoke_segments(
    mut segments: Vec<KaraokeSegment>,
    target: &str,
) -> Vec<KaraokeSegment> {
    if segments.is_empty() {
        return segments;
    }
    let joined: String = segments.iter().map(|seg| seg.text.as_str()).collect();
    if joined.trim() != target {
        return Vec::new();
    }
    let lead = joined.len() - joined.trim_start().len();
    let mut removed = 0;
    for seg in &mut segments {
        while removed < lead {
            let Some(ch_len) = seg.text.chars().next().map(char::len_utf8) else {
                break;
            };
            seg.text.drain(..ch_len);
            removed += ch_len;
        }
        if removed >= lead {
            break;
        }
    }
    let trail = joined.len() - joined.trim_end().len();
    let mut removed = 0;
    for seg in segments.iter_mut().rev() {
        while removed < trail {
            let Some(ch) = seg.text.chars().last() else {
                break;
            };
            if !ch.is_whitespace() {
                break;
            }
            seg.text.pop();
            removed += ch.len_utf8();
        }
        if removed >= trail {
            break;
        }
    }
    while segments
        .first()
        .is_some_and(|seg| seg.text.is_empty() && seg.duration_ms == 0)
    {
        segments.remove(0);
    }
    while segments.last().is_some_and(|seg| seg.text.is_empty()) {
        segments.pop();
    }
    let rejoined: String = segments.iter().map(|seg| seg.text.as_str()).collect();
    if rejoined != target {
        return Vec::new();
    }
    segments
}

fn clean_body(lines: &[&str]) -> String {
    let mut body: Vec<&str> = lines.iter().map(|line| line.trim_end()).collect();
    while body.first().is_some_and(|line| line.trim().is_empty()) {
        body.remove(0);
    }
    while body.last().is_some_and(|line| line.trim().is_empty()) {
        body.pop();
    }
    body.join("\n").trim().to_string()
}

fn clean_ass_text(raw: &str) -> String {
    let joined = raw.replace("\\N", "\n").replace("\\h", " ");
    let mut out = String::new();
    let mut in_tag = false;
    for ch in joined.chars() {
        match ch {
            '{' => in_tag = true,
            '}' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.trim().to_string()
}

/// `start --> end` 一行：只取箭头两侧的第一段时间戳，
/// 结束时间后面的对齐 / 定位参数不影响读时间。
fn parse_timing_line(line: &str) -> Option<(u64, u64)> {
    let (start, end) = line.split_once("-->")?;
    let start_ms = parse_timestamp(start.split_whitespace().next_back()?)?;
    let end_ms = parse_timestamp(end.split_whitespace().next()?)?;
    Some((start_ms, end_ms))
}

/// 时间戳 → 毫秒。兼容 SRT（逗号）、VTT / ASS（点号）、
/// `mm:ss.mmm`、`ss.mmm` 与纯秒数；小数位数不足三位时按位补齐
/// （ASS 的厘秒 `0:00:01.20` 是 1200ms，不是 120ms）。
pub fn parse_timestamp(raw: &str) -> Option<u64> {
    let raw = raw.trim().replace(',', ".");
    let (whole, fraction) = match raw.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (raw.as_str(), ""),
    };
    if whole.is_empty() || !fraction.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let parts: Vec<&str> = whole.split(':').collect();
    if parts.is_empty() || parts.len() > 3 {
        return None;
    }
    let mut total_ms: u64 = 0;
    for part in &parts {
        if part.is_empty() || !part.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let value: u64 = part.parse().ok()?;
        total_ms = total_ms.checked_mul(60)?.checked_add(value)?;
    }
    if fraction.is_empty() {
        return total_ms.checked_mul(1_000);
    }
    let mut millis: u64 = 0;
    for (digit_ix, ch) in fraction.chars().take(3).enumerate() {
        let digit = ch.to_digit(10)? as u64;
        millis += digit * 10u64.pow(2 - digit_ix as u32);
    }
    total_ms.checked_mul(1_000)?.checked_add(millis)
}

/// 用原始 timeline 重新生成成品条目，并附带每条字幕的卡拉OK逐字计时
/// （经同一套 `timeline::render` ASS 路径，壳层不复制分字规则）。
/// 时间戳保留与 `.srt` 一致的毫秒精度（ASS 仅 10ms 精度），确保加载已保存
/// `.srt` 历史结果时可直接按 `(start_ms, end_ms, text)` 挂上逐字计时。
/// 从 `timeline::render` 的结果直接提取字幕条目与卡拉OK逐字计时（不二次渲染或重解 SRT）。
pub fn cues_and_karaoke_from_rendered(
    rendered: &crate::timeline::Rendered,
) -> Vec<(Cue, Vec<KaraokeSegment>)> {
    let mut cues: Vec<Cue> = rendered
        .sentences
        .translation_sentences
        .iter()
        .map(|sentence| Cue {
            index: sentence.sentence_id,
            start_ms: sentence.start_ms,
            end_ms: sentence.end_ms,
            text: sentence.text.clone(),
        })
        .collect();
    crate::timeline::enforce_monotonic(&mut cues);

    let mut ass_cues = rendered
        .ass
        .as_deref()
        .map(parse_ass_karaoke)
        .unwrap_or_default()
        .into_iter()
        .peekable();

    let mut out = Vec::with_capacity(cues.len());
    for cue in cues {
        let mut segments = Vec::new();
        while let Some((ass_cue, _)) = ass_cues.peek() {
            let near = ass_cue.start_ms.abs_diff(cue.start_ms) <= 20
                && ass_cue.end_ms.abs_diff(cue.end_ms) <= 20;
            if near && ass_cue.text == cue.text {
                segments = ass_cues.next().map(|(_, s)| s).unwrap_or_default();
                break;
            }
            if ass_cue.start_ms + 20 < cue.start_ms {
                ass_cues.next();
            } else {
                break;
            }
        }
        out.push((cue, segments));
    }
    out
}

pub fn cues_and_karaoke_from_timeline(
    timeline: &Timeline,
    preset: Option<&str>,
    script: TextScript,
    transcript: Option<&str>,
    beautify: bool,
) -> Result<Vec<(Cue, Vec<KaraokeSegment>)>, String> {
    let rendered = crate::timeline::render(
        timeline,
        &crate::timeline::RenderOptions {
            preset: preset.map(str::to_owned),
            script,
            transcript: transcript.map(str::to_owned),
            srt: false,
            vtt: false,
            ass: true,
            lrc: false,
            lrc_length_ms: None,
            json: false,
            min_cue_duration_ms: Some(crate::timeline::DEFAULT_MIN_CUE_DURATION_MS),
            beautify,
        },
    )?;
    Ok(cues_and_karaoke_from_rendered(&rendered))
}

/// 用原始 timeline 重新生成成品条目：这是本模块与 `timeline::render`
/// 之间唯一的交界（打开完成任务 / 历史、或编辑器里显式「重新生成」）。
/// 生成后条目就是成品文档，之后的编辑与导出不再回 timeline。
pub fn cues_from_timeline(
    timeline: &Timeline,
    preset: Option<&str>,
    script: TextScript,
    transcript: Option<&str>,
    beautify: bool,
) -> Result<Vec<Cue>, String> {
    Ok(
        cues_and_karaoke_from_timeline(timeline, preset, script, transcript, beautify)?
            .into_iter()
            .map(|(cue, _)| cue)
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cue(start_ms: u64, end_ms: u64, text: &str) -> Cue {
        Cue {
            index: 0,
            start_ms,
            end_ms,
            text: text.to_string(),
        }
    }

    #[test]
    fn batch_delete_merge_and_texts_are_one_undo_step_and_keep_styles() {
        let style = AssStyle {
            font_size: 80.0,
            ..Default::default()
        };
        let mut d = FinishedDoc::new_with_styles(
            vec![
                cue(0, 1000, "一"),
                cue(1000, 2000, "二"),
                cue(2000, 3000, "三"),
                cue(3000, 4000, "四"),
            ],
            AssStyle::default(),
            vec![Some(style.clone()), None, None, None],
        );
        // 批删两条（非连续）只一步撤销，且保留剩余条目的样式覆盖。
        assert!(d.delete_many(&[1, 3]));
        assert_eq!(d.len(), 2);
        assert_eq!(d.cue_style(0), Some(&style));
        assert!(d.undo());
        assert_eq!(d.len(), 4);
        assert_eq!(d.cue_style(0), Some(&style));
        assert!(!d.can_undo());

        // 连续合并 0..=2 只一步撤销，文字按中文直接相连、时间取并集、沿用首条样式。
        assert!(d.merge_range(0, 2));
        assert_eq!(d.len(), 2);
        assert_eq!(d.get(0).unwrap().text, "一二三");
        assert_eq!(d.get(0).unwrap().start_ms, 0);
        assert_eq!(d.get(0).unwrap().end_ms, 3000);
        assert_eq!(d.cue_style(0), Some(&style));
        assert!(d.undo());
        assert_eq!(d.len(), 4);

        // 批量改正文（替换全部）保留时间与样式、只一步撤销。
        assert!(d.set_texts(&[(0, "改一".into()), (2, "改三".into())]));
        assert_eq!(d.get(0).unwrap().text, "改一");
        assert_eq!(d.get(2).unwrap().text, "改三");
        assert_eq!(d.get(0).unwrap().start_ms, 0);
        assert_eq!(d.cue_style(0), Some(&style));
        assert!(d.undo());
        assert_eq!(d.get(0).unwrap().text, "一");
    }

    #[test]
    fn batch_style_and_shift_are_single_patches_with_bounds() {
        let style = AssStyle {
            bold: true,
            ..Default::default()
        };
        let mut d = FinishedDoc::new(vec![
            cue(1000, 2000, "a"),
            cue(2000, 3000, "b"),
            cue(3000, 4000, "c"),
        ]);
        assert!(d.set_cue_styles(&[0, 2], Some(style.clone())));
        assert_eq!(d.cue_style(0), Some(&style));
        assert_eq!(d.cue_style(1), None);
        assert_eq!(d.cue_style(2), Some(&style));
        assert!(d.undo());
        assert!(d.cue_style(0).is_none() && d.cue_style(2).is_none());

        // 负时间与相邻未选条目都限制整组位移；整组只一步撤销。
        let clamped = FinishedDoc::clamp_group_shift(d.cues(), &[0, 1], -5000);
        assert_eq!(clamped, -1000, "不能把首条推到负时间");
        assert_eq!(
            FinishedDoc::clamp_group_shift(d.cues(), &[1], 5000),
            0,
            "不能撞进下一条"
        );
        assert_eq!(d.shift_times(&[0, 1], 5000), None);
        assert_eq!(d.shift_times(&[0, 1], -500), Some(-500));
        assert_eq!(d.get(0).unwrap().start_ms, 500);
        assert_eq!(d.get(1).unwrap().end_ms, 2500);
        assert!(d.undo());
        assert_eq!(d.get(0).unwrap().start_ms, 1000);
    }

    #[test]
    fn clamp_group_shift_relieves_existing_overlap_without_crossing_neighbors() {
        // 选中条 500..1500 已与前面的未选条 0..1000 重叠：向左会加重重叠，必须钳 0；
        // 向右是消除重叠的方向，允许到刚好贴上后一条 2000..3000。
        let cues = vec![
            cue(0, 1000, "前"),
            cue(500, 1500, "选"),
            cue(2000, 3000, "后"),
        ];
        assert_eq!(FinishedDoc::clamp_group_shift(&cues, &[1], -100), 0);
        assert_eq!(FinishedDoc::clamp_group_shift(&cues, &[1], 200), 200);
        assert_eq!(FinishedDoc::clamp_group_shift(&cues, &[1], 2000), 500);

        // 选中条已与后一条重叠：向右加重/穿透必须钳 0；向左可消除重叠。
        let cues = vec![
            cue(0, 500, "前"),
            cue(1000, 2000, "选"),
            cue(1700, 2600, "后"),
        ];
        assert_eq!(FinishedDoc::clamp_group_shift(&cues, &[1], 100), 0);
        assert_eq!(FinishedDoc::clamp_group_shift(&cues, &[1], -100), -100);
        // 左移受前一条间隙与负时间双重约束：前条到 500，选中 1000..2000，
        // 可左移到 500（-500），再往前不行。
        assert_eq!(FinishedDoc::clamp_group_shift(&cues, &[1], -500), -500);
        assert_eq!(FinishedDoc::clamp_group_shift(&cues, &[1], -900), -500);

        // 两侧都已有重叠：任何方向都会加重一侧，只能原地不动。
        let cues = vec![
            cue(0, 1200, "前"),
            cue(500, 1500, "选"),
            cue(1300, 2000, "后"),
        ];
        assert_eq!(FinishedDoc::clamp_group_shift(&cues, &[1], -100), 0);
        assert_eq!(FinishedDoc::clamp_group_shift(&cues, &[1], 100), 0);

        // 非连续多选：中间未选条挡住右移，左移不能穿过前一条。
        let cues = vec![
            cue(0, 400, "前"),
            cue(600, 900, "选1"),
            cue(1000, 1300, "中"),
            cue(1400, 1700, "选2"),
        ];
        assert_eq!(FinishedDoc::clamp_group_shift(&cues, &[1, 3], 100), 100);
        assert_eq!(FinishedDoc::clamp_group_shift(&cues, &[1, 3], 300), 100);
        assert_eq!(FinishedDoc::clamp_group_shift(&cues, &[1, 3], -100), -100);
        assert_eq!(FinishedDoc::clamp_group_shift(&cues, &[1, 3], -500), -100);
    }

    #[test]
    fn replace_range_and_split_at_text_preserve_styles_and_undo() {
        let style = AssStyle {
            italic: true,
            ..Default::default()
        };
        let mut d = FinishedDoc::new_with_styles(
            vec![cue(0, 2000, "甲乙丙丁"), cue(2000, 3000, "保留")],
            AssStyle::default(),
            vec![Some(style.clone()), None],
        );
        // 按正文光标拆：时间按字符比例切，样式复制给两段，一步撤销。
        let split = d.split_at_text(0, 9).expect("split at byte 9");
        assert_eq!(split, 1);
        assert_eq!(d.len(), 3);
        assert_eq!(d.get(0).unwrap().text, "甲乙丙");
        assert_eq!(d.get(1).unwrap().text, "丁");
        assert_eq!(d.get(0).unwrap().end_ms, 1500);
        assert_eq!(d.get(1).unwrap().start_ms, 1500);
        assert_eq!(d.cue_style(0), Some(&style));
        assert_eq!(d.cue_style(1), Some(&style));
        assert_eq!(d.get(2).unwrap().text, "保留");
        assert!(d.undo());
        assert_eq!(d.len(), 2);
        assert_eq!(d.get(0).unwrap().text, "甲乙丙丁");

        // 局部替换区间：新条目继承区间首条样式，未涉及条目不动。
        assert!(d.replace_range(
            0,
            0,
            vec![
                cue(0, 800, "新一"),
                cue(800, 1600, "新二"),
                cue(1600, 2000, "新三")
            ]
        ));
        assert_eq!(d.len(), 4);
        assert_eq!(d.get(0).unwrap().text, "新一");
        assert_eq!(d.cue_style(0), Some(&style));
        assert_eq!(d.cue_style(1), Some(&style));
        assert_eq!(d.cue_style(2), Some(&style));
        assert_eq!(d.get(3).unwrap().text, "保留");
        assert!(d.undo());
        assert_eq!(d.len(), 2);
        // 同条数局部替换（重算时间轴）：逐条保留各自样式。
        let mut d2 = FinishedDoc::new_with_styles(
            vec![cue(0, 1000, "一"), cue(1000, 2000, "二")],
            AssStyle::default(),
            vec![Some(style.clone()), None],
        );
        assert!(d2.replace_range(0, 1, vec![cue(50, 950, "一"), cue(1050, 1950, "二")]));
        assert_eq!(d2.cue_style(0), Some(&style));
        assert_eq!(d2.cue_style(1), None);
        assert_eq!(d2.get(0).unwrap().start_ms, 50);
    }

    #[test]
    fn cue_override_dirty_history() {
        let mut d = FinishedDoc::new(vec![cue(0, 1000, "甲乙")]);
        assert!(!d.to_ass().contains("OneAsrCueStyles:"));
        let raw = AssStyle {
            font_size: 9999.,
            ..Default::default()
        };
        let valid = raw.clone().clamped();
        assert!(!d.set_cue_style(1, Some(raw.clone())));
        assert!(d.set_cue_style(0, Some(raw.clone())));
        assert_eq!(d.cue_style(0), Some(&valid));
        assert!(d.style_dirty());
        d.mark_cues_saved();
        assert!(d.style_dirty());
        assert!(d.to_ass().contains("; OneAsrCueStyles:"));
        d.set_text(0, "改");
        d.set_times(0, 100, 900).unwrap();
        d.set_style(valid.clone());
        assert_eq!(d.cue_style(0), Some(&valid));
        assert!(d.undo() && d.undo() && d.undo());
        assert_eq!(d.get(0).unwrap().text, "甲乙");
        assert_eq!(d.get(0).unwrap().start_ms, 0);
        assert!(d.set_cue_style(0, Some(raw)) && d.can_redo());
        assert!(d.undo() && !d.is_dirty());
        assert!(d.clear_all_cue_styles() && d.can_redo());
        assert!(d.redo() && d.redo() && d.redo() && d.redo());
        assert_eq!(d.style(), &valid);
        d.mark_saved();
        assert!(!d.is_dirty());
    }

    #[test]
    fn cue_override_structure() {
        let raw = AssStyle {
            font_size: 9999.,
            ..Default::default()
        };
        let a = Some(raw.clone().clamped());
        let b = Some(AssStyle::default());
        let mut d = FinishedDoc::new_with_styles(
            vec![cue(0, 1000, "甲乙"), cue(1000, 2000, "丙丁")],
            raw.clone(),
            vec![Some(raw)],
        );
        assert_eq!(d.style(), a.as_ref().unwrap());
        assert_eq!(d.cue_styles(), [a.clone(), None]);
        assert!(!d.is_dirty() && !d.can_undo());
        d.set_cue_style(1, b.clone());
        let orig = d.cue_styles.clone();
        for at in [None, Some(300)] {
            let ix = match at {
                None => d.split(0),
                Some(ms) => d.split_at(0, ms),
            };
            assert_eq!(ix, Some(1));
            assert_eq!(d.cue_style(1), a.as_ref());
            assert_eq!(d.cue_styles(), [a.clone(), a.clone(), b.clone()]);
            assert!(d.undo());
            assert_eq!(d.cue_styles(), orig);
        }
        d.insert_after(Some(0));
        assert_eq!(d.cue_styles(), [a.clone(), None, b.clone()]);
        assert!(d.undo() && d.delete(0));
        assert_eq!(d.cue_styles(), std::slice::from_ref(&b));
        assert!(d.undo() && d.merge_with_next(0));
        assert_eq!(d.cue_styles(), std::slice::from_ref(&a));
        assert!(d.undo());
        assert_eq!(d.cue_styles(), orig);
        d.clear_cue_style(0);
        assert!(d.merge_with_next(0));
        assert_eq!(d.cue_styles(), [b]);
        assert!(d.undo() && d.undo());
        d.replace_all(vec![cue(0, 2000, "新")]);
        assert_eq!(d.cue_styles(), [None]);
        assert!(d.undo());
        assert_eq!(d.cue_styles(), orig);
        d.clear_all_cue_styles();
        assert_eq!(d.cue_styles(), [None, None]);
        assert!(d.undo());
        assert_eq!(d.cue_styles(), orig);
        d.mark_saved();
        d.delete(1);
        d.mark_cues_saved();
        assert_eq!(d.saved.len(), d.saved_cue_styles.len());
        assert!(d.style_dirty() && d.undo() && !d.style_dirty());
    }

    #[test]
    fn plain_doc_structural_edits_keep_style_clean() {
        let mut d = FinishedDoc::new(vec![cue(0, 1000, "甲乙"), cue(1000, 2000, "丙丁")]);
        assert!(!d.style_dirty());
        d.insert_after(Some(0));
        assert!(!d.style_dirty(), "无样式覆盖时插入条目不应标脏样式");
        d.split(0);
        assert!(!d.style_dirty(), "无样式覆盖时拆分条目不应标脏样式");
        d.delete(1);
        assert!(!d.style_dirty(), "无样式覆盖时删除条目不应标脏样式");
        d.merge_with_next(0);
        assert!(!d.style_dirty(), "无样式覆盖时合并条目不应标脏样式");
        d.replace_all(vec![cue(0, 500, "重排")]);
        assert!(!d.style_dirty(), "无样式覆盖时重新生成不应标脏样式");
        d.mark_cues_saved();
        assert!(!d.style_dirty());
    }

    #[test]
    fn timestamp_parsing_accepts_srt_vtt_ass_and_bare_seconds() {
        assert_eq!(parse_timestamp("00:00:01,000"), Some(1_000));
        assert_eq!(parse_timestamp("00:00:01.500"), Some(1_500));
        assert_eq!(parse_timestamp("00:01.500"), Some(1_500), "mm:ss.mmm");
        assert_eq!(parse_timestamp("62.5"), Some(62_500), "纯秒数带小数");
        assert_eq!(parse_timestamp("62"), Some(62_000), "纯秒数整数");
        assert_eq!(parse_timestamp("1:02:03.5"), Some(3_723_500));
        assert_eq!(
            parse_timestamp("0:00:01.20"),
            Some(1_200),
            "ASS 厘秒补齐到毫秒，不许读成 120ms"
        );
        assert_eq!(
            parse_timestamp("0:00:01.1234"),
            Some(1_123),
            "超三位小数截断"
        );
        assert_eq!(parse_timestamp(""), None);
        assert_eq!(parse_timestamp("abc"), None);
        assert_eq!(parse_timestamp("-1.5"), None);
        assert_eq!(parse_timestamp("1:2:3:4.5"), None, "四段不是时间戳");
        assert_eq!(parse_timestamp("00:00:0a,000"), None);
    }

    #[test]
    fn srt_parsing_reads_multiline_bodies_and_ignores_position_settings() {
        let raw = "\u{feff}1\r\n00:00:00,020 --> 00:00:01,040\r\n第一行\r\n第二行\r\n\r\n00:00:02,000 --> 00:00:03,500 align:start position:10%\r\n无序号条目\r\n\r\n3\n00:00:04,000 --> 00:00:05,000\n\n";
        let cues = parse_srt(raw);
        assert_eq!(cues.len(), 2, "末尾空正文条目不入文档：{cues:?}");
        assert_eq!(cues[0].start_ms, 20);
        assert_eq!(cues[0].end_ms, 1_040);
        assert_eq!(cues[0].text, "第一行\n第二行");
        assert_eq!(cues[1].text, "无序号条目");
        assert_eq!(cues[1].index, 2, "序号按文档顺序重排");
    }

    #[test]
    fn srt_safe_to_overwrite_accepts_only_canonical_roundtrippable_srt() {
        let canonical = "1\n00:00:01,000 --> 00:00:02,000\n你好\n\n2\n00:00:03,000 --> 00:00:04,500\n世界\n第二行\n\n";
        assert!(srt_safe_to_overwrite(canonical), "规范 LF 全文应可原地覆盖");
        // 唯二允许的归一化：CRLF 行尾、末块省略结尾空行/换行（不承载内容）。
        assert!(
            srt_safe_to_overwrite(&canonical.replace('\n', "\r\n")),
            "CRLF 规范全文应可原地覆盖（重写为 LF）"
        );
        assert!(
            srt_safe_to_overwrite(canonical.strip_suffix('\n').expect("single newline")),
            "末块省掉结尾空行应可原地覆盖"
        );
        assert!(
            srt_safe_to_overwrite(canonical.trim_end_matches('\n')),
            "末块省掉全部尾部换行应可原地覆盖"
        );
        // 本模块自己导出的 SRT 必然安全（保存一次之后可以一直原地保存）。
        let doc = FinishedDoc::new(vec![cue(0, 1_000, "一"), cue(1_000, 2_500, "二")]);
        assert!(srt_safe_to_overwrite(&doc.to_srt()), "{}", doc.to_srt());
    }

    #[test]
    fn srt_safe_to_overwrite_rejects_lossy_or_noncanonical_srt() {
        let cases: &[(&str, &str)] = &[
            ("", "空文本"),
            ("\u{feff}1\n00:00:01,000 --> 00:00:02,000\n你好\n\n", "BOM"),
            (
                "1\n00:00:01,000 --> 00:00:02,000\n你好\n\n3\n00:00:03,000 --> 00:00:04,000\n世界\n\n",
                "序号跳块 1→3",
            ),
            (
                "2\n00:00:01,000 --> 00:00:02,000\n你好\n\n",
                "序号不从 1 起",
            ),
            ("00:00:01,000 --> 00:00:02,000\n你好\n\n", "缺序号行"),
            (
                "1\n00:00:01,000 --> 00:00:02,000\n你好\n\n这段没有时间行\n\n2\n00:00:03,000 --> 00:00:04,000\n世界\n\n",
                "中间无时间行的丢块",
            ),
            (
                "1\n00:00:01,000 --> 00:00:02,000\n\n2\n00:00:03,000 --> 00:00:04,000\n世界\n\n",
                "空正文块",
            ),
            (
                "1\n00:00:01,000 --> 00:00:02,000 align:start position:10%\n你好\n\n",
                "结束时间后的定位附加字段",
            ),
            (
                "1\n00:00:01.000 --> 00:00:02.000\n你好\n\n",
                "点号时间戳非规范",
            ),
            (
                "1\n00:00:01,000  -->  00:00:02,000\n你好\n\n",
                "箭头两侧双空格",
            ),
            (
                "1\n00:00:01,000 --> 00:00:02,000\n你好\n\n\n2\n00:00:03,000 --> 00:00:04,000\n世界\n\n",
                "块间两个空行",
            ),
            ("\n1\n00:00:01,000 --> 00:00:02,000\n你好\n\n", "开头空行"),
            (
                "1\n00:00:01,000 --> 00:00:02,000\n你好 \n\n",
                "正文行尾空白",
            ),
            (
                "1\n00:00:01,000 --> 00:00:02,000\n你好\n假的时间 --> 行\n\n",
                "正文行里出现箭头",
            ),
            (
                "1\n00:00:02,000 --> 00:00:01,000\n你好\n\n",
                "结束时间早于开始",
            ),
            ("1\r00:00:01,000 --> 00:00:02,000\r你好\r\r", "孤立 CR 行尾"),
        ];
        for (raw, why) in cases {
            assert!(!srt_safe_to_overwrite(raw), "应判不安全：{why}");
        }
        // 宽容解析原样保留供另存：附加字段那份仍能读出条目与时间，
        // 只是不能原地覆写（覆写会把定位字段吞掉）。
        let with_position = "1\n00:00:01,000 --> 00:00:02,000 align:start position:10%\n你好\n\n";
        let parsed = parse_srt(with_position);
        assert_eq!(parsed.len(), 1, "宽容解析应仍能打开带定位字段的 SRT");
        assert_eq!(parsed[0].text, "你好");
        assert_eq!((parsed[0].start_ms, parsed[0].end_ms), (1_000, 2_000));
    }

    #[test]
    fn vtt_parsing_skips_header_identifier_and_note_blocks() {
        let raw = "WEBVTT - 示例\n\nNOTE 这段是注释\n跨两行\n\ncue-1\n00:01.000 --> 00:02.500\n你好世界\n\n00:03.000 --> 00:04.000\n第二条\n";
        let cues = parse_vtt(raw);
        assert_eq!(cues.len(), 2, "{cues:?}");
        assert_eq!(cues[0].start_ms, 1_000);
        assert_eq!(cues[0].text, "你好世界");
        assert_eq!(cues[1].end_ms, 4_000);
    }

    #[test]
    fn ass_parsing_maps_columns_by_the_format_line_and_strips_tags() {
        let raw = "[Events]\nFormat: Layer, Start, End, Style, Name, Text\nDialogue: 0,0:00:00.20,0:00:01.04,Default,,{\\i1}嗯。\\N第二行\\h尾\nDialogue: 0,0:00:02.00,0:00:03.00,Default,,好的\n";
        let cues = parse_ass(raw);
        assert_eq!(cues.len(), 2, "{cues:?}");
        assert_eq!(cues[0].start_ms, 200);
        assert_eq!(cues[0].end_ms, 1_040);
        assert_eq!(cues[0].text, "嗯。\n第二行 尾");
        assert_eq!(cues[1].text, "好的");
    }

    #[test]
    fn ass_karaoke_parses_centisecond_segments_separately_from_text() {
        let raw = "[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:01.00,0:00:02.56,Default,,0,0,0,,{\\k47}Hello {\\k17}there {\\k92}now.\nDialogue: 0,0:00:03.00,0:00:04.00,Default,,0,0,0,,{\\K30}fill {\\kf20}sweep {\\ko10}out\nDialogue: 0,0:00:05.00,0:00:06.00,Default,,0,0,0,,没有卡拉OK的普通行\n";
        let parsed = parse_ass_karaoke(raw);
        assert_eq!(parsed.len(), 3, "{parsed:?}");
        assert_eq!(parsed[0].0.text, "Hello there now.");
        assert_eq!(
            parsed[0].1,
            [
                KaraokeSegment {
                    duration_ms: 470,
                    text: "Hello ".into()
                },
                KaraokeSegment {
                    duration_ms: 170,
                    text: "there ".into()
                },
                KaraokeSegment {
                    duration_ms: 920,
                    text: "now.".into()
                },
            ]
        );
        assert_eq!(parsed[0].0.start_ms, 1_000);
        assert_eq!(parsed[0].0.end_ms, 2_560);
        // \K / \kf / \ko 与 \k 同样按厘秒计时。
        assert_eq!(
            parsed[1]
                .1
                .iter()
                .map(|seg| seg.duration_ms)
                .collect::<Vec<_>>(),
            [300, 200, 100]
        );
        assert_eq!(parsed[1].0.text, "fill sweep out");
        // 没有卡拉OK标签的条目：文本照常入文档，计时段为空。
        assert!(parsed[2].1.is_empty(), "普通行不该伪造逐字计时");
        assert_eq!(parsed[2].0.text, "没有卡拉OK的普通行");
        // 与不带计时的解析口径一致（同条目、同顺序）。
        assert_eq!(
            parsed
                .iter()
                .map(|(cue, _)| cue.text.clone())
                .collect::<Vec<_>>(),
            parse_ass(raw)
                .iter()
                .map(|cue| cue.text.clone())
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn lrc_finished_format_round_trips_preserving_order() {
        assert_eq!(
            FinishedFormat::from_extension("lrc"),
            Some(FinishedFormat::Lrc)
        );
        assert_eq!(
            FinishedFormat::from_extension(".LRC"),
            Some(FinishedFormat::Lrc)
        );
        assert_eq!(FinishedFormat::Lrc.extension(), "lrc");
        assert!(parse_finished("[by:OneAsr]\n", FinishedFormat::Lrc).is_err());

        let cues = vec![
            Cue {
                index: 1,
                start_ms: 12_345,
                end_ms: 16_000,
                text: "First\nline".into(),
            },
            Cue {
                index: 2,
                start_ms: 16_000,
                end_ms: 20_000,
                text: "你好\n世界".into(),
            },
        ];
        let rendered = render_finished(&cues, FinishedFormat::Lrc);
        assert_eq!(
            rendered,
            "[by:OneAsr]\n[00:12.35]First line\n[00:16.00]你好世界\n"
        );
        let reparsed = parse_finished(&rendered, FinishedFormat::Lrc).expect("parse lrc");
        assert_eq!(reparsed.len(), 2);
        assert_eq!(reparsed[0].start_ms, 12_350);
        assert_eq!(reparsed[0].text, "First line");
        assert_eq!(reparsed[1].start_ms, 16_000);
        assert_eq!(reparsed[1].text, "你好世界");
    }

    #[test]
    fn ass_karaoke_skips_vector_drawing_entries() {
        let raw = "[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,{\\pos(100,100)\\p1}m 0 0 l 100 0 100 100{\\p0}\nDialogue: 0,0:00:03.00,0:00:04.00,Default,,0,0,0,,{\\k50}台词\n";
        let parsed = parse_ass_karaoke(raw);
        assert_eq!(parsed.len(), 1, "绘图条目不该变成字幕行: {parsed:?}");
        assert_eq!(parsed[0].0.text, "台词");
        assert_eq!(parse_ass(raw).len(), 1, "普通 ASS 解析同样跳过绘图条目");
    }

    #[test]
    fn parse_finished_rejects_a_file_with_no_readable_cues() {
        assert!(parse_finished("什么都没有\n", FinishedFormat::Srt).is_err());
        assert!(parse_finished("", FinishedFormat::Vtt).is_err());
        assert!(parse_finished("[Events]\n", FinishedFormat::Ass).is_err());
    }

    #[test]
    fn finished_export_writes_times_and_order_verbatim() {
        // 有意的重叠 + 乱序：成品导出是编辑结果落盘，不许排序或钳制时间。
        let doc = FinishedDoc::new(vec![
            cue(1_500, 3_000, "先出现的条目"),
            cue(1_000, 3_500, "时间更早但排在后面"),
            cue(0, 500, "   "),
        ]);
        let srt = doc.to_srt();
        assert!(
            srt.contains("00:00:01,500 --> 00:00:03,000\n先出现的条目"),
            "{srt}"
        );
        assert!(
            srt.contains("00:00:01,000 --> 00:00:03,500\n时间更早但排在后面"),
            "重叠与乱序必须原样保留（管线的 normalize 会改掉它们）：{srt}"
        );
        assert!(!srt.contains("00:00:00,000"), "纯空白条目不落盘：{srt}");
        assert_eq!(srt.matches("-->").count(), 2);
        // contains 只验「在」，必须再验「顺序」：排序导出会把第二条提前。
        let first_at = srt.find("先出现的条目").expect("first cue text");
        let second_at = srt.find("时间更早但排在后面").expect("second cue text");
        assert!(
            first_at < second_at,
            "条目顺序必须原样保留（排序导出会改变它）：{srt}"
        );
        assert!(
            srt.starts_with("1\n00:00:01,500"),
            "第一条必须是文档第一条且编号从 1 起：{srt}"
        );

        let vtt = doc.to_vtt();
        assert!(vtt.starts_with("WEBVTT\n\n"), "{vtt}");
        assert!(vtt.contains("00:00:01.500 --> 00:00:03.000"), "{vtt}");

        let ass = doc.to_ass();
        assert!(ass.contains("[Events]"), "{ass}");
        assert!(
            ass.contains("Dialogue: 0,0:00:01.50,0:00:03.00"),
            "ASS 用厘秒时间：{ass}"
        );
        assert!(!ass.contains("\\k"), "成品 ASS 不伪造逐词时间：{ass}");
    }

    #[test]
    fn srt_round_trips_through_parse_and_export() {
        let doc = FinishedDoc::new(vec![
            cue(20, 1_040, "第一行\n第二行"),
            cue(1_200, 2_500, "好的。"),
        ]);
        let reparsed = parse_finished(&doc.to_srt(), FinishedFormat::Srt).expect("parse back");
        assert_eq!(reparsed, doc.cues());
    }

    #[test]
    fn editing_text_and_times_tracks_dirty_and_undo_redo() {
        let mut doc = FinishedDoc::new(vec![cue(0, 1_000, "一"), cue(1_000, 2_000, "二")]);
        assert!(!doc.is_dirty());
        assert!(!doc.can_undo());

        doc.set_text(0, "一改");
        assert!(doc.is_dirty());
        assert!(doc.can_undo());

        doc.set_times(1, 1_100, 2_200).expect("times");
        assert_eq!(doc.cues()[1].start_ms, 1_100);

        assert!(doc.undo());
        assert_eq!(doc.cues()[1].start_ms, 1_000, "撤销只回上一步时间改动");
        assert!(doc.can_redo());
        assert!(doc.undo());
        assert!(!doc.is_dirty(), "撤销回保存基线即干净");
        assert!(doc.redo());
        assert_eq!(doc.cues()[0].text, "一改");

        // 新改动作废重做线。
        doc.set_text(1, "二改");
        assert!(!doc.can_redo(), "新编辑之后不许再 redo 到旧未来");
    }

    #[test]
    fn set_times_rejects_end_before_start_without_touching_history() {
        let mut doc = FinishedDoc::new(vec![cue(1_000, 2_000, "一")]);
        assert!(doc.set_times(0, 2_000, 1_000).is_err());
        assert_eq!(
            (
                doc.cues()[0].start_ms,
                doc.cues()[0].end_ms,
                doc.cues()[0].text.as_str()
            ),
            (1_000, 2_000, "一"),
            "被拒绝的修改不该改动原条目"
        );
        assert!(!doc.can_undo(), "被拒绝的修改不该留下撤销步");
        assert!(!doc.is_dirty());
    }

    #[test]
    fn timed_split_uses_word_edges_and_keeps_playhead_exact() {
        let original = cue(100, 2100, "good morning friends");
        let timing =
            [("good", 1200), (" morning", 500), (" friends", 300)].map(|(text, duration_ms)| {
                KaraokeSegment {
                    text: text.into(),
                    duration_ms,
                }
            });
        for (target, at, left) in [
            (SplitTarget::Cursor(4), 1300, "good"),
            (SplitTarget::Cursor(5), 1300, "good"),
            (SplitTarget::Smart, 1800, "good morning"),
            (SplitTarget::Playhead(1400), 1400, "good"),
        ] {
            let mut doc = FinishedDoc::new(vec![original.clone()]);
            let result = doc
                .split_with_timing(0, original.clone(), target, &timing)
                .unwrap();
            assert_eq!(doc.get(0).unwrap().text, left);
            assert_eq!(doc.get(0).unwrap().end_ms, at);
            assert_eq!(doc.get(1).unwrap().start_ms, at);
            for (part, cue) in result.timing.unwrap().iter().zip(doc.cues()) {
                assert_eq!(
                    part.iter().map(|s| s.text.as_str()).collect::<String>(),
                    cue.text
                );
                assert_eq!(
                    part.iter().map(|s| s.duration_ms).sum::<u64>(),
                    cue.end_ms - cue.start_ms
                );
            }
            assert!(doc.undo());
            assert_eq!(doc.get(0).unwrap().text, original.text);
            assert!(doc.redo());
            assert_eq!(doc.get(0).unwrap().end_ms, at);
        }
    }

    #[test]
    fn natural_split_protects_words_and_uses_breaks() {
        for (text, left, right) in [
            (
                "Today we discuss internationalization today",
                "Today we discuss",
                "internationalization today",
            ),
            ("Don't re-enter the room", "Don't re-enter", "the room"),
            ("你好，今天怎么样？", "你好，", "今天怎么样？"),
            (
                "Hello world!\nWelcome back.",
                "Hello world!",
                "Welcome back.",
            ),
        ] {
            let mut doc = FinishedDoc::new(vec![cue(0, 2000, text)]);
            assert_eq!(doc.split(0), Some(1));
            assert_eq!(doc.get(0).unwrap().text, left);
            assert_eq!(doc.get(1).unwrap().text, right);
            assert!(doc.undo());
            assert_eq!(doc.get(0).unwrap().text, text);
        }
    }

    #[test]
    fn natural_split_rejects_invalid_cuts() {
        for text in [
            "",
            " ",
            "字",
            "internationalization",
            "I'm",
            "high-quality",
            "3.14159",
            "Hello!",
            "🙂",
            "hello !",
        ] {
            let mut doc = FinishedDoc::new(vec![cue(0, 2000, text)]);
            assert_eq!(doc.split(0), None, "{text}");
            assert_eq!(doc.split_at(0, 350), None, "{text}");
            assert!(!doc.undo());
        }
        assert_eq!(
            FinishedDoc::new(vec![cue(10, 11, "two words")]).split(0),
            None
        );
    }

    #[test]
    fn split_at_precise_time_and_text() {
        let mut doc = FinishedDoc::new(vec![
            cue(100, 1100, "hello world"),
            cue(1200, 2200, "春夏秋冬"),
        ]);
        let before = doc.cues().to_vec();
        for (ix, at) in [(0, 99), (0, 100), (0, 1100), (0, 1101), (2, 350)] {
            assert_eq!(doc.split_at(ix, at), None);
        }
        assert!(!doc.undo());
        assert_eq!(doc.split_at(0, 350), Some(1));
        assert_eq!(doc.cues()[0].end_ms, 350);
        assert_eq!(doc.cues()[1].start_ms, 350);
        assert_eq!(doc.cues()[0].text, "hello");
        assert_eq!(doc.cues()[1].text, "world");
        assert!(doc.undo());
        assert_eq!(doc.cues(), before);
        assert_eq!(doc.split_at(1, 1950), Some(2));
        assert_eq!(doc.cues()[1].text, "春夏秋");
        assert_eq!(doc.cues()[2].text, "冬");
        // 只有一个字或没有正文时，即使播放头在内部也不能切出空条。
        for (text, at) in [("", 200), ("字", 200), ("字", 500)] {
            let mut single = FinishedDoc::new(vec![cue(0, 1000, text)]);
            assert_eq!(single.split_at(0, at), None);
            assert_eq!(single.get(0).unwrap().text, text);
            assert!(!single.can_undo());
        }
    }

    #[test]
    fn insert_delete_split_and_merge_only_touch_their_own_cues() {
        let mut doc = FinishedDoc::new(vec![cue(0, 2_000, "你好世界"), cue(3_000, 4_000, "再见")]);

        let at = doc.insert_after(Some(0)).expect("insert");
        assert_eq!(at, 1);
        assert_eq!(doc.cues()[1].start_ms, 2_000);
        assert_eq!(
            doc.cues()[1].end_ms,
            3_000,
            "右邻开始在先时停在右邻之前，不制造重叠"
        );
        assert_eq!(doc.cues()[2].index, 3, "插入后重新编号");

        assert!(doc.delete(1));
        assert_eq!(doc.len(), 2);

        let second = doc.split(0).expect("split");
        assert_eq!(second, 1);
        assert_eq!(doc.cues()[0].end_ms, 1_000, "时间中点");
        assert_eq!(doc.cues()[1].start_ms, 1_000);
        assert_eq!(doc.cues()[0].text, "你好");
        assert_eq!(doc.cues()[1].text, "世界");

        // 撤销拆分，再验合并（CJK 直接相连、拉丁补空格）。
        assert!(doc.undo());
        assert_eq!(doc.len(), 2);
        assert!(doc.merge_with_next(0));
        assert_eq!(doc.cues()[0].text, "你好世界再见");
        assert_eq!(doc.cues()[0].end_ms, 4_000, "合并取时间并集");

        let mut latin = FinishedDoc::new(vec![cue(0, 1_000, "hello"), cue(1_000, 2_000, "world")]);
        assert!(latin.merge_with_next(0));
        assert_eq!(latin.cues()[0].text, "hello world", "拉丁词之间要补空格");
    }

    #[test]
    fn replace_all_is_undoable_so_regeneration_never_swallows_edits() {
        let mut doc = FinishedDoc::new(vec![cue(0, 1_000, "编辑过的")]);
        doc.set_text(0, "手工改过");
        doc.replace_all(vec![cue(0, 1_000, "重新生成的")]);
        assert_eq!(doc.cues()[0].text, "重新生成的");
        assert!(doc.undo());
        assert_eq!(
            doc.cues()[0].text,
            "手工改过",
            "撤销重新生成必须回到手工编辑版"
        );
    }

    #[test]
    fn set_cue_changes_text_and_times_in_one_undo_step() {
        let mut doc = FinishedDoc::new(vec![cue(0, 1_000, "旧")]);
        doc.set_cue(0, "新", 100, 900).expect("set cue");
        assert_eq!(doc.cues()[0].text, "新");
        assert_eq!(doc.cues()[0].start_ms, 100);
        assert!(doc.undo(), "一整行修改应一步撤销，而不是半步");
        assert_eq!(doc.cues()[0].text, "旧");
        assert_eq!(doc.cues()[0].start_ms, 0);
        assert!(!doc.can_undo(), "只压了一步就只该退一步");

        assert!(doc.set_cue(0, "x", 900, 100).is_err(), "时间倒挂整单拒绝");
        assert_eq!(doc.cues()[0].text, "旧", "被拒绝时文字也不该落下半单");
    }

    #[test]
    fn noop_and_rejected_edits_leave_history_and_redo_line_untouched() {
        let mut doc = FinishedDoc::new(vec![cue(0, 1_000, "一"), cue(1_000, 2_000, "二")]);
        doc.set_text(0, "一改");
        assert!(doc.undo());
        assert!(!doc.can_undo());
        assert!(doc.can_redo(), "撤销后应有一条可重做线");
        // 全部无效/无变化编辑：不留撤销步，也不作废重做线（旧整表实现语义）。
        assert!(doc.set_text(0, "一"), "同文本 set_text 是 no-op 成功");
        assert!(!doc.set_text(99, "x"), "越界 set_text 失败");
        doc.set_times(0, 0, 1_000).expect("同时间 no-op");
        doc.set_cue(0, "一", 0, 1_000).expect("同条 no-op");
        assert!(doc.set_times(0, 2_000, 1_000).is_err(), "时间倒挂拒绝");
        assert!(doc.set_cue(0, "x", 2_000, 1_000).is_err(), "整单拒绝");
        assert!(!doc.delete(99), "越界删除失败");
        assert!(!doc.merge_with_next(1), "末条无下一条可合");
        assert_eq!(doc.split(99), None, "越界拆分失败");
        assert!(!doc.can_undo(), "无变化/被拒绝的编辑不该留下撤销步");
        assert!(doc.can_redo(), "无变化/被拒绝的编辑不该作废重做线");
        assert!(doc.redo(), "重做线应仍可走回「一改」");
        assert_eq!(doc.cues()[0].text, "一改");
    }

    #[test]
    fn undo_history_is_capped_at_100_steps_and_redo_refills_it() {
        let mut doc = FinishedDoc::new(vec![cue(0, 1_000, "v0")]);
        for i in 1..=150 {
            doc.set_text(0, format!("v{i}"));
        }
        assert_eq!(doc.cues()[0].text, "v150");
        // 与旧整表栈同一上限：150 步只保留最近 100 步，最旧 50 步已丢弃。
        for _ in 0..100 {
            assert!(doc.undo(), "应能退满 100 步");
        }
        assert_eq!(doc.cues()[0].text, "v50", "退满 100 步回到 v50");
        assert!(!doc.can_undo(), "第 101 步已被上限丢弃");
        assert!(!doc.undo());
        for _ in 0..100 {
            assert!(doc.redo(), "重做同样应能走满 100 步");
        }
        assert_eq!(doc.cues()[0].text, "v150");
        assert!(!doc.can_redo());
        assert!(doc.can_undo(), "重做完应重新攒满撤销栈");
    }

    #[test]
    fn mark_saved_rebases_dirty_so_undo_and_redo_track_it() {
        let mut doc = FinishedDoc::new(vec![cue(0, 1_000, "一")]);
        doc.set_text(0, "二");
        assert!(doc.is_dirty());
        doc.mark_saved();
        assert!(!doc.is_dirty(), "保存后以当前表为基线");
        assert!(doc.undo());
        assert!(doc.is_dirty(), "撤销到保存基线之前应重新变脏");
        assert!(doc.redo());
        assert!(!doc.is_dirty(), "重做回保存基线应自动变干净");
        // 手工改回基线同值同样干净（整表比较语义不变）。
        doc.set_text(0, "一");
        assert!(doc.is_dirty());
        doc.set_text(0, "二");
        assert!(!doc.is_dirty());
    }

    #[test]
    fn structural_edits_on_a_large_doc_undo_and_redo_exactly() {
        let initial: Vec<Cue> = (0..200)
            .map(|i| {
                cue(
                    i as u64 * 1_000,
                    i as u64 * 1_000 + 900,
                    &format!("第{i}条"),
                )
            })
            .collect();
        let mut doc = FinishedDoc::new(initial);
        // new() 会重编序号（1..200），期望以文档内实际条目为准，不是工厂值（0 号）。
        let initial = doc.cues().to_vec();
        let at = doc.insert_after(Some(99)).expect("insert");
        doc.set_text(at, "插入条");
        assert!(doc.delete(0));
        doc.split(49).expect("split");
        // 合并点选远离插入条的位置（插入条在删除/拆分挪移后约在 100），免得被并掉。
        assert!(doc.merge_with_next(150), "合并应成功");
        let last = doc.len() - 1;
        doc.set_cue(last, "末条改", 9_999_000, 9_999_900)
            .expect("set last");
        // 六步编辑（set_text 插入条、其余各一）全部撤销 -> 与初始逐条相等且不脏。
        let mut steps = 0;
        while doc.undo() {
            steps += 1;
        }
        assert_eq!(steps, 6, "expected 6 recorded edits");
        assert_eq!(
            doc.cues(),
            initial.as_slice(),
            "整表撤销后序号/时间/文字应与初始完全一致"
        );
        assert!(!doc.is_dirty(), "回到保存基线应不脏");
        // 六步重做 -> 回到编辑终态，末条与插入条改法都在。
        let mut redone = 0;
        while doc.redo() {
            redone += 1;
        }
        assert_eq!(redone, 6);
        assert_eq!(doc.cues()[doc.len() - 1].text, "末条改");
        assert!(doc.cues().iter().any(|cue| cue.text == "插入条"));
        assert!(doc.is_dirty());
    }

    #[test]
    fn style_and_cues_share_one_ordered_undo_stack() {
        let mut doc = FinishedDoc::new(vec![cue(0, 1_000, "一")]);
        assert!(!doc.is_dirty() && !doc.style_dirty());
        let mut styled = doc.style().clone();
        styled.font_size = 96.0;
        styled.bold = true;

        doc.set_text(0, "二");
        assert!(doc.set_style(styled.clone()));
        doc.set_times(0, 100, 900).expect("times");
        assert!(doc.is_dirty() && doc.style_dirty());

        // 逆序退：先时间、再样式、最后文字——每步只动栈顶那一维。
        assert!(doc.undo());
        assert_eq!((doc.cues()[0].start_ms, doc.cues()[0].end_ms), (0, 1_000));
        assert_eq!(doc.style().font_size, 96.0, "样式步还没退到");
        assert_eq!(doc.cues()[0].text, "二");

        assert!(doc.undo());
        assert_eq!(doc.style(), &AssStyle::default(), "样式应回到基线默认");
        assert!(!doc.style_dirty());
        assert_eq!(doc.cues()[0].text, "二", "文字步还没退到");
        assert!(doc.is_dirty(), "条目维度仍脏");

        assert!(doc.undo());
        assert_eq!(doc.cues()[0].text, "一");
        assert!(
            !doc.is_dirty() && !doc.style_dirty(),
            "全退回基线应两维皆净"
        );
        assert!(!doc.can_undo());

        // 正序重做三步回到编辑终态。
        assert!(doc.redo() && doc.redo() && doc.redo());
        assert_eq!(doc.cues()[0].text, "二");
        assert_eq!((doc.cues()[0].start_ms, doc.cues()[0].end_ms), (100, 900));
        assert_eq!(doc.style(), &styled);
        assert!(!doc.can_redo());
    }

    #[test]
    fn style_dirty_and_mark_saved_track_cues_and_style_independently() {
        let mut doc = FinishedDoc::new_with_style(vec![cue(0, 1_000, "一")], AssStyle::default());
        assert!(!doc.is_dirty(), "新建即干净");
        doc.set_text(0, "二");
        let mut styled = doc.style().clone();
        styled.font_size = 80.0;
        doc.set_style(styled);
        // 只标条目已存：条目维度清掉，样式维度仍脏，整体仍脏。
        doc.mark_cues_saved();
        assert!(doc.style_dirty(), "mark_cues_saved 不该动样式基线");
        assert!(doc.is_dirty());
        assert!(doc.undo(), "退掉样式步后样式回基线");
        assert!(!doc.is_dirty(), "条目已标存 + 样式回到基线应整体干净");
        // mark_saved 一并标存两维：再改样式+重做回来后标存即净。
        assert!(doc.redo());
        assert!(doc.style_dirty());
        doc.mark_saved();
        assert!(!doc.is_dirty() && !doc.style_dirty());
    }

    #[test]
    fn set_style_noop_leaves_history_and_redo_untouched_and_clamps() {
        let mut doc = FinishedDoc::new(vec![cue(0, 1_000, "一")]);
        let mut styled = doc.style().clone();
        styled.font_size = 9_999.0;
        assert!(doc.set_style(styled), "超限值应被钳制后应用并成功");
        assert_eq!(
            doc.style().font_size,
            crate::subtitle::styled::FONT_SIZE_MAX,
            "字号钳到上限"
        );
        assert!(doc.undo());
        assert!(doc.can_redo());
        // 与当前相同（钳制后）的 set_style 是无操作：不留痕、不作废重做。
        assert!(doc.set_style(doc.style().clone()));
        assert!(!doc.can_undo());
        assert!(doc.can_redo(), "无操作不应作废重做线");
        assert!(doc.redo());
        assert_eq!(
            doc.style().font_size,
            crate::subtitle::styled::FONT_SIZE_MAX
        );
    }

    #[test]
    fn new_with_style_starts_clean_at_the_clamped_style() {
        let style = AssStyle {
            font_size: 1.0,
            alignment: crate::subtitle::styled::AssAlignment::TopCenter,
            ..Default::default()
        };
        let doc = FinishedDoc::new_with_style(vec![cue(0, 1_000, "一")], style);
        assert!(!doc.is_dirty() && !doc.style_dirty(), "新建即两维皆净");
        assert_eq!(
            doc.style().font_size,
            crate::subtitle::styled::FONT_SIZE_MIN
        );
        assert_eq!(
            doc.style().alignment,
            crate::subtitle::styled::AssAlignment::TopCenter
        );
    }

    #[test]
    fn to_ass_carries_the_doc_style_marker_for_reimport() {
        let style = AssStyle {
            font_size: 88.0,
            alignment: crate::subtitle::styled::AssAlignment::Center,
            ..Default::default()
        };
        let doc = FinishedDoc::new_with_style(vec![cue(0, 1_000, "一")], style);
        let ass = doc.to_ass();
        assert!(
            ass.contains("; OneAsrStyle: "),
            "to_ass 应带样式标记: {ass}"
        );
        assert_eq!(
            crate::subtitle::styled::parse_oneasr_style(&ass),
            Some(doc.style().clone()),
            "成品 ASS 应能读回文档样式"
        );
        let exported = doc.export(FinishedFormat::Ass);
        assert!(
            exported.contains("; OneAsrStyle: "),
            "export(Ass) 同样带标记"
        );
        assert!(!doc.to_srt().contains("OneAsrStyle"), "SRT 不写样式标记");
    }

    #[test]
    fn ass_drawing_with_p_tag_not_first_in_block_is_not_a_cue() {
        // 本应用圆角框的绘制行：\p1 在 \pos/\an 之后、且不以路径命令 m 开头
        // 时，旧的「块首才认 \p」判法会漏检、把坐标当正文。
        let raw = "[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,{\\pos(10,10)\\an7\\p1}100 100 200 200\nDialogue: 1,0:00:01.00,0:00:02.00,Default,,0,0,0,,{\\pos(20,20)\\an2}台词\n";
        let cues = parse_ass(raw);
        assert_eq!(cues.len(), 1, "只有台词行应入文档: {cues:?}");
        assert_eq!(cues[0].text, "台词");
        let parsed_k = parse_ass_karaoke(raw);
        assert_eq!(parsed_k.len(), 1);
        assert_eq!(parsed_k[0].0.text, "台词");
    }

    #[test]
    fn timeline_regenerates_finished_cues_once_then_doc_edits_stay_local() {
        let timeline = Timeline::from_words(
            "clip.wav",
            "zh",
            "standard",
            vec![(0.0, 2.4)],
            false,
            vec![
                crate::subtitle::segmenter::WordToken {
                    word: "你好".into(),
                    start: 0.0,
                    end: 0.6,
                },
                crate::subtitle::segmenter::WordToken {
                    word: "世界".into(),
                    start: 0.6,
                    end: 1.2,
                },
                crate::subtitle::segmenter::WordToken {
                    word: "再见".into(),
                    start: 1.2,
                    end: 2.4,
                },
            ],
        );
        // 文稿模式：原稿行界保留（两行 = 两条），不重新断句。
        let cues = cues_from_timeline(
            &timeline,
            Some("standard"),
            TextScript::Original,
            Some("你好\n世界再见"),
            false,
        )
        .expect("render from timeline");
        assert_eq!(cues.len(), 2, "{cues:?}");
        assert_eq!(cues[0].text, "你好");
        assert_eq!(cues[1].text, "世界再见");

        // 自动模式：由断句决定条目；编辑后的导出只用编辑过的条目。
        let auto = cues_from_timeline(
            &timeline,
            Some("standard"),
            TextScript::Original,
            None,
            false,
        )
        .expect("render auto");
        assert!(!auto.is_empty());
        let original_first = auto[0].text.clone();
        let mut doc = FinishedDoc::new(auto);
        doc.set_text(0, "手工成品");
        let srt = doc.to_srt();
        assert!(srt.contains("手工成品"), "{srt}");
        assert!(
            !srt.contains(&original_first),
            "导出必须只用编辑后的文档，不许回到 timeline 重新生成：{srt}"
        );
    }

    #[test]
    fn timeline_provides_karaoke_segments_aligned_with_millisecond_cues() {
        let timeline = Timeline::from_words(
            "clip.wav",
            "zh",
            "standard",
            vec![(0.0, 2.4)],
            false,
            vec![
                crate::subtitle::segmenter::WordToken {
                    word: "你好".into(),
                    start: 0.005,
                    end: 0.605,
                },
                crate::subtitle::segmenter::WordToken {
                    word: "世界".into(),
                    start: 0.605,
                    end: 1.205,
                },
            ],
        );
        let pairs = cues_and_karaoke_from_timeline(
            &timeline,
            Some("standard"),
            TextScript::Original,
            None,
            false,
        )
        .expect("render with karaoke");
        assert_eq!(pairs.len(), 1);
        let (cue, segments) = &pairs[0];
        assert_eq!(cue.start_ms, 5);
        assert_eq!(cue.end_ms, 1205);
        assert!(
            segments.len() >= 2,
            "带词级时间戳的 timeline 必须产出逐词卡拉 OK 分段：{segments:?}"
        );
        let joined: String = segments.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(joined, cue.text);
    }

    #[test]
    fn revision_tracks_actual_mutations_only() {
        let mut doc = FinishedDoc::new(vec![cue(0, 1000, "hello")]);
        let r0 = doc.revision();
        assert!(doc.set_text(0, "hello"));
        assert_eq!(doc.revision(), r0, "同文编辑不得递增 revision");
        assert!(doc.set_style(doc.style().clone()));
        assert_eq!(doc.revision(), r0, "同样式编辑不得递增 revision");
        assert!(!doc.undo());
        assert!(!doc.redo());
        assert_eq!(doc.revision(), r0, "空栈撤销/重做不得递增 revision");

        assert!(doc.set_text(0, "world"));
        let r1 = doc.revision();
        assert!(r1 > r0);
        let mut next_style = doc.style().clone();
        next_style.italic = !next_style.italic;
        assert!(doc.set_style(next_style));
        let r2 = doc.revision();
        assert!(r2 > r1);
        assert!(doc.undo());
        let r3 = doc.revision();
        assert!(r3 > r2);
        assert!(doc.redo());
        assert!(doc.revision() > r3);
    }
}

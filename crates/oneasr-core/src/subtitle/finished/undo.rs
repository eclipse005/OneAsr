//! `FinishedDoc` 的撤销/重做增量：局部可逆补丁 + 有界历史栈（条目与样式共用）。
//!
//! 旧实现每个手工操作都克隆整张条目表压入撤销栈，100 步上限下是
//! 100 份全表拷贝（大文稿 + 长文本时内存不成比例）。这里每次编辑只记
//! 受影响范围的补丁：条目补丁表示从 `start` 起把 `before` 这几条换成
//! `after` 这几条（单条改字/改时间记 1 条，插入/删除记 1 条，拆分记
//! 1→2 条，合并记 2→1 条——与操作影响的条目数成正比，与整表大小无关）；
//! 样式补丁记改前/改后两份样式参数（固定大小的标量集合，布局无关）。
//!
//! 两类补丁进同一条有序历史栈：撤销严格按编辑先后逆序发生，最新一步
//! 在最上面，无论它是改字、改时间还是改样式。样式各记一份全量参数是
//! 这类编辑的局部单位（没有比它更小的可逆部分有意义地拆分开）。
//!
//! 唯一整表例外是整表替换（`replace_all`，从 timeline 重新生成）：补丁范围
//! 就是全表，`before`/`after` 都是整表拷贝，这与「重做必须能回到生成后
//! 的表、没有公式可重算」的要求一致，属显式例外而非每次编辑的常态。
//!
//! 深度语义保持一致：上限 [`MAX_HISTORY`]，压栈超限丢最旧一步；
//! 新编辑作废重做线；撤销/重做的栈间搬移不对称（重做压回撤销栈同样受上限
//! 约束）。`FinishedDoc` 的脏标记不归这里管——它仍与保存基线比较
//! （基线只在新建/保存时留一份），故撤销回基线自动变干净的语义不变。
//!
//! 条目 `index` 是纯展示位（恒为位置 +1），不在补丁的相等性里起作用：
//! 补丁应用后从受影响位置起重编后续序号，长度不变的补丁只重编被替换的
//! 那几条（改字/改时间不触碰后面几百条的序号）。

use std::collections::VecDeque;

use crate::subtitle::styled::AssStyle;
use crate::timeline::Cue;

/// 撤销 / 重做栈的最大深度（补丁的条数）：与旧整表快照栈同一个上限，
/// 只是每一步的内存从整表降到被改的几条（样式补丁是固定大小参数）。
pub(super) const MAX_HISTORY: usize = 100;

/// 一步可逆编辑：要么替换条目表的一小段范围，要么替换整份样式参数。
/// 两者同栈、同顺序、同上限，撤销/重做不区分种类地按栈顶顺序行事。
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Patch {
    /// 在 `start` 处把 `before` 换成 `after`（或反向）。
    /// `before` / `after` 只含受影响的那几条，除整表替换外不含全表。
    Cues {
        start: usize,
        before: Vec<Cue>,
        after: Vec<Cue>,
        before_styles: Vec<Option<AssStyle>>,
        after_styles: Vec<Option<AssStyle>>,
    },
    CueStyle {
        ix: usize,
        before: Option<AssStyle>,
        after: Option<AssStyle>,
    },
    AllCueStyles {
        before: Vec<Option<AssStyle>>,
        after: Vec<Option<AssStyle>>,
    },
    /// 选中若干条的局部样式覆盖：只记这些下标改前/改后的覆盖值。
    CueStyles {
        indices: Vec<usize>,
        before: Vec<Option<AssStyle>>,
        after: Vec<Option<AssStyle>>,
    },
    /// 样式整体替换：参数是固定大小标量，整份记账即局部。
    Style { before: AssStyle, after: AssStyle },
}

impl Patch {
    #[cfg(test)]
    pub(super) fn new(start: usize, before: Vec<Cue>, after: Vec<Cue>) -> Self {
        Self::Cues {
            start,
            before_styles: vec![None; before.len()],
            after_styles: vec![None; after.len()],
            before,
            after,
        }
    }

    pub(super) fn style(before: AssStyle, after: AssStyle) -> Self {
        Self::Style { before, after }
    }

    /// 正向应用（编辑当下与重做共用同一条路）。
    pub(super) fn apply_forward(
        &self,
        cues: &mut Vec<Cue>,
        style: &mut AssStyle,
        styles: &mut Vec<Option<AssStyle>>,
    ) {
        match self {
            Self::Cues {
                start,
                before,
                after,
                after_styles,
                ..
            } => {
                styles.splice(*start..*start + before.len(), after_styles.iter().cloned());
                Self::apply_cues(cues, *start, before, after);
            }
            Self::CueStyle { ix, after, .. } => styles[*ix] = after.clone(),
            Self::AllCueStyles { after, .. } => styles.clone_from(after),
            Self::CueStyles { indices, after, .. } => {
                for (ix, value) in indices.iter().zip(after.iter()) {
                    if let Some(slot) = styles.get_mut(*ix) {
                        *slot = value.clone();
                    }
                }
            }
            Self::Style { after, .. } => *style = after.clone(),
        }
    }

    /// 反向应用（撤销）。
    pub(super) fn apply_inverse(
        &self,
        cues: &mut Vec<Cue>,
        style: &mut AssStyle,
        styles: &mut Vec<Option<AssStyle>>,
    ) {
        match self {
            Self::Cues {
                start,
                before,
                after,
                before_styles,
                ..
            } => {
                styles.splice(*start..*start + after.len(), before_styles.iter().cloned());
                Self::apply_cues(cues, *start, after, before);
            }
            Self::CueStyle { ix, before, .. } => styles[*ix] = before.clone(),
            Self::AllCueStyles { before, .. } => styles.clone_from(before),
            Self::CueStyles {
                indices, before, ..
            } => {
                for (ix, value) in indices.iter().zip(before.iter()) {
                    if let Some(slot) = styles.get_mut(*ix) {
                        *slot = value.clone();
                    }
                }
            }
            Self::Style { before, .. } => *style = before.clone(),
        }
    }

    fn apply_cues(cues: &mut Vec<Cue>, start: usize, removed: &[Cue], inserted: &[Cue]) {
        // splice 的返回迭代器必须消费完替换才落盘；收集成 Vec 顺带把
        // 被替换掉的旧条目丢弃（补丁里已另存了一份，不靠这里续命）。
        let _: Vec<Cue> = cues
            .splice(start..start + removed.len(), inserted.iter().cloned())
            .collect();
        // 序号是位置的派生量：长度变了，其后每条的序号都错位，需要一路
        // 重编到表尾；长度没变就只需把被替换的几条编对，之后的不动。
        let renumber_end = if removed.len() == inserted.len() {
            (start + inserted.len()).min(cues.len())
        } else {
            cues.len()
        };
        for (ix, cue) in cues
            .iter_mut()
            .enumerate()
            .skip(start)
            .take(renumber_end - start)
        {
            cue.index = ix + 1;
        }
    }
}

/// 有界的撤销/重做历史：补丁数组，栈顶是最近一步（条目与样式同栈）。
#[derive(Debug, Clone, Default)]
pub(super) struct History {
    undo: VecDeque<Patch>,
    redo: Vec<Patch>,
}

impl History {
    pub(super) fn new() -> Self {
        Self::default()
    }

    pub(super) fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub(super) fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// 记录一步已执行的编辑：前进到新版本之后没有「未来」，旧重做线作废。
    pub(super) fn record(&mut self, patch: Patch) {
        self.redo.clear();
        self.push_undo(patch);
    }

    fn push_undo(&mut self, patch: Patch) {
        self.undo.push_back(patch);
        if self.undo.len() > MAX_HISTORY {
            self.undo.pop_front();
        }
    }

    /// 退一步：栈顶补丁反向应用，补丁本身搬到重做栈供正向重放。
    /// 不分条目/样式——栈顶是什么就退什么，保证编辑过的交叉顺序原样逆放。
    pub(super) fn undo(
        &mut self,
        cues: &mut Vec<Cue>,
        style: &mut AssStyle,
        styles: &mut Vec<Option<AssStyle>>,
    ) -> bool {
        let Some(patch) = self.undo.pop_back() else {
            return false;
        };
        patch.apply_inverse(cues, style, styles);
        self.redo.push(patch);
        true
    }

    /// 前进一步：栈顶补丁正向应用，补丁压回撤销栈（上限与新编辑同口径：
    /// 超限丢最旧一步，与旧整表栈经 `push_undo` 回压的行为一致）。
    pub(super) fn redo(
        &mut self,
        cues: &mut Vec<Cue>,
        style: &mut AssStyle,
        styles: &mut Vec<Option<AssStyle>>,
    ) -> bool {
        let Some(patch) = self.redo.pop() else {
            return false;
        };
        patch.apply_forward(cues, style, styles);
        self.push_undo(patch);
        true
    }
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

    fn texts(cues: &[Cue]) -> Vec<&str> {
        cues.iter().map(|cue| cue.text.as_str()).collect()
    }

    fn indexes(cues: &[Cue]) -> Vec<usize> {
        cues.iter().map(|cue| cue.index).collect()
    }

    #[test]
    fn patch_growing_and_shrinking_renumbers_the_suffix() {
        let mut cues = vec![
            Cue {
                index: 1,
                ..cue(0, 1_000, "一")
            },
            Cue {
                index: 2,
                ..cue(1_000, 2_000, "二")
            },
            Cue {
                index: 3,
                ..cue(2_000, 3_000, "三")
            },
        ];
        let mut style = AssStyle::default();
        let mut styles = vec![None; cues.len()];
        // 1 条换 2 条（拆分形状）：其后每条序号顺延一位。
        let split = Patch::new(
            1,
            vec![cues[1].clone()],
            vec![cue(1_000, 1_500, "二上"), cue(1_500, 2_000, "二下")],
        );
        split.apply_forward(&mut cues, &mut style, &mut styles);
        assert_eq!(texts(&cues), ["一", "二上", "二下", "三"]);
        assert_eq!(indexes(&cues), [1, 2, 3, 4], "插入后全表重新编号");
        // 反向应用必须逐条逐序号回到原样，样式不受条目补丁扰动。
        split.apply_inverse(&mut cues, &mut style, &mut styles);
        assert_eq!(texts(&cues), ["一", "二", "三"]);
        assert_eq!(indexes(&cues), [1, 2, 3]);
        assert_eq!(cues[1].start_ms, 1_000);
        assert_eq!(cues[1].end_ms, 2_000);

        // 0 条换 1 条（插入形状）再 1 条换 0 条（删除形状）。
        let insert = Patch::new(2, Vec::new(), vec![cue(2_000, 2_500, "插")]);
        insert.apply_forward(&mut cues, &mut style, &mut styles);
        assert_eq!(texts(&cues), ["一", "二", "插", "三"]);
        assert_eq!(indexes(&cues), [1, 2, 3, 4]);
        insert.apply_inverse(&mut cues, &mut style, &mut styles);
        assert_eq!(texts(&cues), ["一", "二", "三"]);
        assert_eq!(indexes(&cues), [1, 2, 3]);
    }

    #[test]
    fn patch_same_length_only_touches_its_own_cues() {
        let mut cues = vec![
            Cue {
                index: 1,
                ..cue(0, 1_000, "一")
            },
            Cue {
                index: 2,
                ..cue(1_000, 2_000, "二")
            },
            Cue {
                index: 3,
                ..cue(2_000, 3_000, "三")
            },
        ];
        let mut style = AssStyle::default();
        let mut styles = vec![None; cues.len()];
        let patch = Patch::new(0, vec![cues[0].clone()], vec![cue(0, 900, "一改")]);
        patch.apply_forward(&mut cues, &mut style, &mut styles);
        assert_eq!(texts(&cues), ["一改", "二", "三"]);
        assert_eq!(indexes(&cues), [1, 2, 3]);
        patch.apply_inverse(&mut cues, &mut style, &mut styles);
        assert_eq!(texts(&cues), ["一", "二", "三"]);
        assert_eq!(cues[0].end_ms, 1_000);
    }

    #[test]
    fn style_patch_applies_and_reverses_without_touching_cues() {
        let mut cues = vec![Cue {
            index: 1,
            ..cue(0, 1_000, "一")
        }];
        let mut style = AssStyle::default();
        let mut styles = vec![None; cues.len()];
        let before = style.clone();
        let mut after = before.clone();
        after.font_size = 96.0;
        after.bold = true;
        let patch = Patch::style(before.clone(), after.clone());
        patch.apply_forward(&mut cues, &mut style, &mut styles);
        assert_eq!(style, after);
        assert_eq!(texts(&cues), ["一"]);
        patch.apply_inverse(&mut cues, &mut style, &mut styles);
        assert_eq!(style, before);
        assert_eq!(texts(&cues), ["一"]);
    }

    #[test]
    fn history_undo_redo_round_trip_and_new_record_clears_redo() {
        let mut cues = vec![Cue {
            index: 1,
            ..cue(0, 1_000, "一")
        }];
        let mut style = AssStyle::default();
        let mut styles = vec![None; cues.len()];
        let mut history = History::new();
        assert!(!history.can_undo() && !history.can_redo());
        assert!(
            !history.undo(&mut cues, &mut style, &mut styles),
            "空栈撤销是 no-op"
        );

        let first = Patch::new(0, vec![cues[0].clone()], vec![cue(0, 1_000, "二")]);
        first.apply_forward(&mut cues, &mut style, &mut styles);
        history.record(first);
        let second = Patch::new(0, vec![cues[0].clone()], vec![cue(0, 1_000, "三")]);
        second.apply_forward(&mut cues, &mut style, &mut styles);
        history.record(second);
        assert!(history.can_undo());

        assert!(history.undo(&mut cues, &mut style, &mut styles));
        assert_eq!(texts(&cues), ["二"]);
        assert!(history.undo(&mut cues, &mut style, &mut styles));
        assert_eq!(texts(&cues), ["一"]);
        assert!(!history.can_undo());
        assert!(history.can_redo());

        assert!(history.redo(&mut cues, &mut style, &mut styles));
        assert_eq!(texts(&cues), ["二"]);

        // 退到「二」之后走一条新编辑：旧的「三」重做线必须作废，
        // 且新撤销只能回到「二」、不能跳进旧未来。
        let branch = Patch::new(0, vec![cues[0].clone()], vec![cue(0, 1_000, "二改")]);
        branch.apply_forward(&mut cues, &mut style, &mut styles);
        history.record(branch);
        assert!(!history.can_redo(), "新编辑之后不许再 redo 到旧未来");
        assert!(history.undo(&mut cues, &mut style, &mut styles));
        assert_eq!(texts(&cues), ["二"]);
        assert!(history.redo(&mut cues, &mut style, &mut styles));
        assert_eq!(texts(&cues), ["二改"]);
    }

    #[test]
    fn cues_and_style_patches_share_one_ordered_history() {
        // 交错编辑：改字 → 改样式 → 改时间。三步同栈，撤销必须按逆序
        // 逐个只退栈顶那一步（不许条目/样式各退各的跳步）。
        let mut cues = vec![Cue {
            index: 1,
            ..cue(0, 1_000, "一")
        }];
        let mut style = AssStyle::default();
        let mut styles = vec![None; cues.len()];
        let mut history = History::new();

        let text_patch = Patch::new(0, vec![cues[0].clone()], vec![cue(0, 1_000, "二")]);
        text_patch.apply_forward(&mut cues, &mut style, &mut styles);
        history.record(text_patch);

        let mut styled = style.clone();
        styled.font_size = 96.0;
        let style_patch = Patch::style(style.clone(), styled.clone());
        style_patch.apply_forward(&mut cues, &mut style, &mut styles);
        history.record(style_patch);

        let time_patch = Patch::new(
            0,
            vec![Cue {
                index: 1,
                ..cue(0, 1_000, "二")
            }],
            vec![cue(100, 900, "二")],
        );
        time_patch.apply_forward(&mut cues, &mut style, &mut styles);
        history.record(time_patch);

        assert!(
            history.undo(&mut cues, &mut style, &mut styles),
            "第一退应只退时间步"
        );
        assert_eq!((cues[0].start_ms, cues[0].end_ms), (0, 1_000));
        assert_eq!(style.font_size, 96.0, "样式步还没退到");
        assert_eq!(texts(&cues), ["二"]);

        assert!(
            history.undo(&mut cues, &mut style, &mut styles),
            "第二退应只退样式步"
        );
        assert_eq!(style.font_size, 64.0);
        assert_eq!(texts(&cues), ["二"], "文字步还没退到");

        assert!(
            history.undo(&mut cues, &mut style, &mut styles),
            "第三退应只退文字步"
        );
        assert_eq!(texts(&cues), ["一"]);
        assert!(!history.can_undo());

        // 重做同样按正序走满三步。
        assert!(history.redo(&mut cues, &mut style, &mut styles));
        assert_eq!(texts(&cues), ["二"]);
        assert!(history.redo(&mut cues, &mut style, &mut styles));
        assert_eq!(style.font_size, 96.0);
        assert!(history.redo(&mut cues, &mut style, &mut styles));
        assert_eq!((cues[0].start_ms, cues[0].end_ms), (100, 900));
        assert!(!history.can_redo());
    }

    #[test]
    fn history_is_capped_and_drops_the_oldest_patches() {
        let mut cues: Vec<Cue> = Vec::new();
        let mut style = AssStyle::default();
        let mut styles = vec![None; cues.len()];
        let mut history = History::new();
        // 空补丁只占栈位不改表；要验的是「超过上限后能退的步数恰为上限」。
        for _ in 0..(MAX_HISTORY + 5) {
            history.record(Patch::new(0, Vec::new(), Vec::new()));
        }
        let mut steps = 0;
        while history.undo(&mut cues, &mut style, &mut styles) {
            steps += 1;
        }
        assert_eq!(steps, MAX_HISTORY, "超限的最旧步必须已被丢弃");
        assert!(!history.can_undo());
        // 退出的步数全部进了重做栈，且重做同样能走满上限步。
        let mut redone = 0;
        while history.redo(&mut cues, &mut style, &mut styles) {
            redone += 1;
        }
        assert_eq!(redone, MAX_HISTORY);
        assert!(!history.can_redo());
        assert!(history.can_undo(), "重做完应重新攒满撤销栈");
    }
}

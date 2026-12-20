//! 同一屏上的视觉决策：谁是唯一主按钮、选中行怎么画、顶栏写什么。
//!
//! 渲染点只问这里，不再各写一份条件。改一处，队列 / 文稿 / 历史 / 热词 / 字幕一起跟着变。

use crate::design::tokens::size;

/// 队列页四个「开始 / 添加」里谁是主按钮。详情里的多选开始与批量条同屏，永远让位。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct QueuePrimaries {
    pub empty_add: bool,
    pub batch_start: bool,
    pub detail_multi_start: bool,
    /// 头部是「全部开始」时它是否为主按钮。头部改画「全部停止」时调用方不用这一位。
    pub header_start: bool,
}

/// `auto_rows == 0` 时空态「添加」在场（含「只有文稿任务」那一页）。
/// 选中 ≥2 时浮动批量条在场，主按钮归它。
pub(crate) fn queue_primaries(auto_rows: usize, selected: usize) -> QueuePrimaries {
    if auto_rows == 0 {
        QueuePrimaries {
            empty_add: true,
            batch_start: false,
            detail_multi_start: false,
            header_start: false,
        }
    } else if selected >= 2 {
        QueuePrimaries {
            empty_add: false,
            batch_start: true,
            detail_multi_start: false,
            header_start: false,
        }
    } else {
        QueuePrimaries {
            empty_add: false,
            batch_start: false,
            detail_multi_start: false,
            header_start: true,
        }
    }
}

/// 文稿页谁拥有唯一主按钮。优先级：空态添加 > 批量条 > 选文稿 > 脏文档保存 > 头部全部开始。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TranscriptCommit {
    EmptyAdd,
    BatchStart,
    PickScript,
    Save,
    HeaderStart,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct TranscriptFacts {
    pub script_rows: usize,
    pub selected: usize,
    pub unpaired: bool,
    pub can_save: bool,
}

pub(crate) fn transcript_commit(facts: TranscriptFacts) -> TranscriptCommit {
    if facts.script_rows == 0 {
        TranscriptCommit::EmptyAdd
    } else if facts.selected >= 2 {
        TranscriptCommit::BatchStart
    } else if facts.unpaired {
        TranscriptCommit::PickScript
    } else if facts.can_save {
        TranscriptCommit::Save
    } else {
        TranscriptCommit::HeaderStart
    }
}

/// 历史列表层的主按钮。导出浮层是另一层，确认按钮始终是那一层的主按钮。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct HistoryPrimaries {
    pub batch_export: bool,
    pub detail_export: bool,
    pub go_queue: bool,
    pub export_confirm: bool,
}

/// 批量条在勾选 ≥2 时挂上。此时详情导出降为次按钮；只勾一条时详情导出仍是主按钮。
pub(crate) fn history_primaries(visible: usize, checked: usize) -> HistoryPrimaries {
    let batch = visible > 0 && checked >= 2;
    HistoryPrimaries {
        batch_export: batch,
        detail_export: visible > 0 && checked == 1,
        go_queue: visible == 0,
        export_confirm: true,
    }
}

/// 空态「新建词组」已经是主按钮时，头部保存降为次按钮。
pub(crate) fn hotwords_save_is_primary(has_group: bool) -> bool {
    has_group
}

/// 列表行选中框。单选与多选同一套：浅强调底 + 1px 内描边，没有左侧色条。
/// 描边由调用方绝对定位，不改行高和内边距。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ListRowChrome {
    pub accent_fill: bool,
    pub inset_border: bool,
    pub leading_bar_px: f32,
}

pub(crate) fn list_row_chrome(selected: bool) -> ListRowChrome {
    ListRowChrome {
        accent_fill: selected,
        inset_border: selected,
        leading_bar_px: 0.0,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CueFill {
    Surface,
    Raised,
    AccentSoft,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CueBorder {
    None,
    /// 选中（含同时在播放）：实色强调描边。
    Accent,
    /// 正在编辑：更淡的描边，不和选中框抢。
    Editing,
}

/// 字幕条目的三种一眼能分开的状态，外加编辑中。没有左侧色条。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CueChrome {
    pub fill: CueFill,
    pub border: CueBorder,
    pub leading_bar_px: f32,
    pub index_accent: bool,
    pub index_bold: bool,
}

pub(crate) fn cue_chrome(editing: bool, active: bool, selected: bool) -> CueChrome {
    let (fill, border) = if editing {
        (CueFill::Raised, CueBorder::Editing)
    } else if active && selected {
        (CueFill::AccentSoft, CueBorder::Accent)
    } else if active {
        (CueFill::AccentSoft, CueBorder::None)
    } else if selected {
        (CueFill::Raised, CueBorder::Accent)
    } else {
        (CueFill::Surface, CueBorder::None)
    };
    CueChrome {
        fill,
        border,
        leading_bar_px: 0.0,
        index_accent: active,
        index_bold: selected,
    }
}

/// 顶栏左槽。图标轨只剩图标时必须写出导航名；侧栏展开后导航名就在旁边，这里只放当前对象。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PageHeading {
    Place(&'static str),
    Object(String),
}

pub(crate) fn sidebar_is_icon_rail(settled_width: f32) -> bool {
    settled_width <= size::SIDEBAR_COMPACT
}

pub(crate) fn page_heading(
    icon_rail: bool,
    nav_label: &'static str,
    object: String,
) -> PageHeading {
    if icon_rail {
        PageHeading::Place(nav_label)
    } else {
        PageHeading::Object(object)
    }
}

/// 展开顶栏的那一句。数量、空态和文档标题页内已经有了，这里只在「恰好一个对象」时写它的名字。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ContextObject {
    OneName { count: usize, name: Option<String> },
    Quiet,
}

pub(crate) fn context_label(object: ContextObject) -> String {
    match object {
        ContextObject::OneName {
            count: 1,
            name: Some(name),
        } if !name.is_empty() => name,
        ContextObject::OneName { .. } | ContextObject::Quiet => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exactly_one(flags: &[bool]) -> bool {
        flags.iter().filter(|flag| **flag).count() == 1
    }

    #[test]
    fn queue_has_one_primary_when_empty_and_when_multi_selected() {
        let empty = queue_primaries(0, 0);
        assert!(
            empty.empty_add && !empty.header_start && !empty.batch_start,
            "空队列的主按钮必须是空态添加，头部全部开始要降下来：{empty:?}"
        );
        assert!(!empty.detail_multi_start, "空队列没有详情里的第二个开始");
        let auto_empty = queue_primaries(0, 3);
        assert_eq!(
            auto_empty, empty,
            "没有自动任务时（只剩文稿任务）同样是空态添加，选中数不算"
        );

        let one = queue_primaries(4, 1);
        assert!(
            one.header_start && !one.batch_start && !one.empty_add,
            "单选时主按钮回到头部全部开始：{one:?}"
        );

        let multi = queue_primaries(4, 2);
        assert!(
            multi.batch_start && !multi.header_start && !multi.detail_multi_start,
            "多选时只有批量条的开始是主按钮，头部和详情都要让位：{multi:?}"
        );
        assert!(queue_primaries(4, 5).batch_start);

        for (rows, selected) in [(0, 0), (0, 4), (3, 0), (3, 1), (3, 2), (8, 6)] {
            let p = queue_primaries(rows, selected);
            assert!(
                exactly_one(&[
                    p.empty_add,
                    p.batch_start,
                    p.detail_multi_start,
                    p.header_start,
                ]),
                "队列开始类按钮必须恰好一个主按钮：rows={rows} selected={selected} {p:?}"
            );
        }
    }

    #[test]
    fn transcript_has_one_primary_for_batch_save_pick_and_empty() {
        let facts = |rows, selected, unpaired, can_save| TranscriptFacts {
            script_rows: rows,
            selected,
            unpaired,
            can_save,
        };
        assert_eq!(
            transcript_commit(facts(0, 0, false, false)),
            TranscriptCommit::EmptyAdd
        );
        assert_eq!(
            transcript_commit(facts(0, 3, true, true)),
            TranscriptCommit::EmptyAdd,
            "空页优先于保存和选文稿"
        );
        assert_eq!(
            transcript_commit(facts(3, 2, true, true)),
            TranscriptCommit::BatchStart,
            "批量条在场时它是唯一主按钮，脏文档保存和选文稿都让位"
        );
        assert_eq!(
            transcript_commit(facts(3, 1, true, false)),
            TranscriptCommit::PickScript
        );
        assert_eq!(
            transcript_commit(facts(3, 1, false, true)),
            TranscriptCommit::Save,
            "文档打开且能保存时，保存是主按钮，头部全部开始让位"
        );
        assert_eq!(
            transcript_commit(facts(3, 0, false, false)),
            TranscriptCommit::HeaderStart
        );
        assert_eq!(
            transcript_commit(facts(3, 1, false, false)),
            TranscriptCommit::HeaderStart
        );
    }

    #[test]
    fn history_batch_bar_owns_export_and_detail_steps_down() {
        let none = history_primaries(5, 0);
        assert!(
            !none.batch_export && !none.detail_export && !none.go_queue,
            "有记录但没勾选时列表上没有导出主按钮：{none:?}"
        );
        let one = history_primaries(5, 1);
        assert!(
            one.detail_export && !one.batch_export,
            "只勾一条时批量条不挂，详情导出保持主按钮：{one:?}"
        );
        let batch = history_primaries(5, 2);
        assert!(
            batch.batch_export && !batch.detail_export,
            "勾选 ≥2 时批量导出是主按钮，详情导出必须降下来：{batch:?}"
        );
        assert!(
            batch.export_confirm,
            "导出浮层里的确认按钮始终是那一层的主按钮"
        );
        let empty = history_primaries(0, 0);
        assert!(
            empty.go_queue && !empty.batch_export && !empty.detail_export,
            "空历史的主按钮是前往语音转录：{empty:?}"
        );
        for (visible, checked) in [(0, 0), (4, 0), (4, 1), (4, 2), (4, 9)] {
            let p = history_primaries(visible, checked);
            assert!(
                exactly_one(&[p.batch_export, p.detail_export, p.go_queue])
                    || (!p.batch_export && !p.detail_export && !p.go_queue),
                "历史列表层至多一个主按钮：visible={visible} checked={checked} {p:?}"
            );
            assert!(p.export_confirm);
        }
    }

    #[test]
    fn hotwords_save_steps_down_when_the_library_is_empty() {
        assert!(
            !hotwords_save_is_primary(false),
            "没有当前词组时头部保存必须是次按钮，空态新建才是主按钮"
        );
        assert!(hotwords_save_is_primary(true));
    }

    #[test]
    fn selected_rows_use_an_inset_border_and_no_leading_bar() {
        let on = list_row_chrome(true);
        let off = list_row_chrome(false);
        assert_eq!(on.leading_bar_px, 0.0, "选中行不能再画左侧色条");
        assert_eq!(off.leading_bar_px, 0.0);
        assert!(on.accent_fill && on.inset_border);
        assert!(!off.accent_fill && !off.inset_border);
        assert_ne!(on, off);
    }

    #[test]
    fn cue_states_stay_distinct_without_a_leading_bar() {
        let active = cue_chrome(false, true, false);
        let selected = cue_chrome(false, false, true);
        let both = cue_chrome(false, true, true);
        let idle = cue_chrome(false, false, false);
        let editing = cue_chrome(true, true, true);
        for chrome in [active, selected, both, idle, editing] {
            assert_eq!(
                chrome.leading_bar_px, 0.0,
                "字幕条目不能再画左侧色条：{chrome:?}"
            );
        }
        assert_eq!(active.fill, CueFill::AccentSoft);
        assert_eq!(active.border, CueBorder::None);
        assert!(active.index_accent && !active.index_bold);
        assert_eq!(selected.fill, CueFill::Raised);
        assert_eq!(selected.border, CueBorder::Accent);
        assert!(!selected.index_accent && selected.index_bold);
        assert_eq!(both.fill, CueFill::AccentSoft);
        assert_eq!(both.border, CueBorder::Accent);
        assert!(both.index_accent && both.index_bold);
        assert_ne!(
            (
                active.fill,
                active.border,
                active.index_accent,
                active.index_bold
            ),
            (
                selected.fill,
                selected.border,
                selected.index_accent,
                selected.index_bold
            )
        );
        assert_ne!(
            (both.fill, both.border, both.index_bold),
            (active.fill, active.border, active.index_bold)
        );
        assert_eq!(editing.fill, CueFill::Raised);
        assert_eq!(editing.border, CueBorder::Editing);
        assert_ne!(editing.border, both.border);
    }

    #[test]
    fn page_heading_uses_the_nav_label_only_on_the_icon_rail() {
        assert!(sidebar_is_icon_rail(size::SIDEBAR_COMPACT));
        assert!(sidebar_is_icon_rail(size::SIDEBAR_COMPACT - 1.0));
        assert!(!sidebar_is_icon_rail(size::SIDEBAR_COMPACT + 1.0));

        let nav = "语音转录";
        assert_eq!(
            page_heading(true, nav, "clip.wav".into()),
            PageHeading::Place(nav),
            "图标轨必须写出导航名，否则只剩图标时不知道自己在哪一页"
        );
        assert_eq!(
            page_heading(false, nav, String::new()),
            PageHeading::Object(String::new()),
            "侧栏展开时空对象不能复读导航名"
        );
        assert_eq!(
            page_heading(false, nav, "clip.wav".into()),
            PageHeading::Object("clip.wav".into())
        );
        assert_ne!(
            page_heading(false, nav, String::new()),
            PageHeading::Place(nav)
        );
    }

    #[test]
    fn expanded_context_names_one_object_and_stays_quiet_otherwise() {
        assert_eq!(
            context_label(ContextObject::OneName {
                count: 1,
                name: Some("a.wav".into()),
            }),
            "a.wav"
        );
        assert_eq!(
            context_label(ContextObject::OneName {
                count: 2,
                name: Some("a.wav".into()),
            }),
            "",
            "多选的数量已经在批量条上，顶栏不再复读"
        );
        assert_eq!(
            context_label(ContextObject::OneName {
                count: 0,
                name: None,
            }),
            ""
        );
        assert_eq!(
            context_label(ContextObject::OneName {
                count: 1,
                name: Some(String::new()),
            }),
            ""
        );
        assert_eq!(context_label(ContextObject::Quiet), "");
    }
}

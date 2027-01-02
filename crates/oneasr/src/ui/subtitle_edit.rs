use gpui_kit::component::ActiveTheme as _;
use std::ops::Range;
use std::rc::Rc;

use crate::ui::menu::{ContextMenuExt, DropdownMenuExt, OneAsrMenu, OneAsrMenuItem};
use gpui_kit::assets::IconName;
use gpui_kit::base::{Scrollbar, v_virtual_list};
use gpui_kit::component::input::{IndentInline, Input, OutdentInline, Textarea};
use gpui_kit::component::{Disableable, Icon, Selectable as _, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use oneasr_core::subtitle::quality::QualityIssueKind;

use crate::app::OneAsrApp;
use crate::app::subtitle_edit::{SubtitleLocalKind, SubtitleOpenRequest};
use crate::design::ink;
use crate::design::motion;
use crate::design::tokens::{fs, layout, radius, size, space};
use crate::i18n::{self, L, ShortcutPlatform, t};
use crate::keymap::{self, ShortcutHandler, ShortcutScope};
use crate::ui::MenuHandler;
use crate::ui::btn;
use crate::ui::subtitle_style;

const NUM_W: f32 = 28.0;
const TIME_W: f32 = 98.0;
const TIME_W_COMPACT: f32 = 96.0;
// 英文表头 "Words"/"Chars" 在 META 字号下宽于 30px，给 48px 避免表头折行或裁切。
const COUNT_W: f32 = 48.0;
const CUE_ROW_H: f32 = 40.0;
/// 精简档编辑时开始/结束两个时间框纵向叠放在同一个时间列里，行高给足 2×22 + 间距。
const CUE_ROW_MINIMAL_H: f32 = 52.0;
const CUE_ROW_EXTRA_LINE_H: f32 = 22.0;

use subtitle_style::CueListTier;

/// 表头、展示行、编辑行、测高与列表工具栏共用的列宽模型。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CueColumnSpec {
    pub tier: CueListTier,
    pub tw: f32,
    pub gap: f32,
    pub pad_left: f32,
    pub pad_right: f32,
}

impl CueColumnSpec {
    pub fn new(tier: CueListTier, tw: f32) -> Self {
        Self {
            tier,
            tw,
            gap: if tier == CueListTier::Full {
                space::S3
            } else {
                space::S2
            },
            pad_left: space::S4,
            pad_right: size::SCROLLBAR_GUTTER + space::S1,
        }
    }

    pub fn show_end_col(self) -> bool {
        self.tier != CueListTier::Minimal
    }

    pub fn show_count_col(self) -> bool {
        self.tier == CueListTier::Full
    }

    pub fn is_minimal(self) -> bool {
        self.tier == CueListTier::Minimal
    }

    /// 非编辑态固定列 + 间距总宽（序号、起止/时间入口、正文 flex、可选计数列）。
    pub fn fixed_px(self) -> f32 {
        let time_cols = if self.show_end_col() { 2.0 } else { 1.0 };
        let count_w = if self.show_count_col() { COUNT_W } else { 0.0 };
        let gaps = if self.show_count_col() {
            4.0
        } else if self.show_end_col() {
            3.0
        } else {
            2.0
        };
        self.pad_left + NUM_W + self.tw * time_cols + count_w + self.pad_right + self.gap * gaps
    }
}

// 与编辑态小号多行输入框的内边距、外框对齐，切换时正文不横跳。
fn cue_text_inset() -> Pixels {
    gpui_kit::component::Size::Small.input_px() + px(1.)
}

fn time_w(width: layout::Width) -> f32 {
    if matches!(width, layout::Width::Compact) {
        TIME_W_COMPACT
    } else {
        TIME_W
    }
}

fn dropdown_items(
    items: Vec<(String, Option<&'static str>, MenuHandler)>,
    empty_label: &'static str,
) -> impl Fn(OneAsrMenu, &mut Window, &mut App) -> OneAsrMenu {
    move |menu, _, _| {
        let mut menu = menu;
        if items.is_empty() {
            return menu.item(OneAsrMenuItem::new(empty_label).disabled(true));
        }
        for (label, tooltip, handler) in &items {
            let handler = handler.clone();
            let mut item =
                OneAsrMenuItem::new(label.clone()).on_click(move |e, w, cx| (*handler)(e, w, cx));
            if let Some(tip) = *tooltip {
                item = item.tooltip(tip);
            }
            menu = menu.item(item);
        }
        menu
    }
}

pub fn actions(app: &OneAsrApp, width: layout::Width, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let state = app.subtitle_state();
    let has_doc = state.is_some();
    if !has_doc {
        return div().into_any_element();
    }
    let dirty = app.subtitle_dirty();
    let can_undo = state.is_some_and(|state| state.doc.can_undo());
    let can_redo = state.is_some_and(|state| state.doc.can_redo());
    // 无回写来源时保存同样可用：save_subtitle 会走另存为，不在按钮上拦。
    let can_save = dirty;
    let save_tip = if !dirty {
        t(L::S_NO_CHANGES).to_owned()
    } else if app.subtitle_save_as_needed() {
        let style_dirty = state.is_some_and(|state| state.doc.style_dirty());
        let label = t(if style_dirty {
            L::SE_SAVE_AS_ASS_TIP
        } else {
            L::SE_SAVE_AS_TIP
        });
        format!("{label} ({})", crate::i18n::shortcut("{mod}S"))
    } else {
        format!("{} ({})", t(L::S_SAVE), crate::i18n::shortcut("{mod}S"))
    };
    let undo_tip = format!("{} ({})", t(L::UNDO), crate::i18n::shortcut("{mod}Z"));
    let redo_tip = format!(
        "{} ({})",
        t(L::SE_REDO),
        crate::i18n::shortcut("{mod}Shift+Z")
    );
    let has_regen = state.is_some_and(|state| state.regen.is_some());
    let regen_tip = if has_regen {
        t(L::SE_REGENERATE_TIP).to_owned()
    } else {
        t(L::SE_NO_TIMELINE_TIP).to_owned()
    };

    // 头部层级：主操作（保存）一个实色主按钮，文件级次操作（导入/导出）用带图标次按钮，
    // 行内轻量动作（撤销/重做/另存/重生成）统一为带图标 ghost，不再混排裸文字。
    let import_subtitles = btn::secondary("se-import-subtitles")
        .small()
        .icon(IconName::FolderOpen)
        .label(t(L::SE_IMPORT_SUBTITLES))
        .accessibility_label(t(L::SE_IMPORT_SUBTITLES))
        .tooltip(t(L::SE_IMPORT_HINT))
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            this.pick_subtitle_open(cx);
        }));

    let save_button = btn::primary("se-save")
        .small()
        .icon(IconName::Save)
        .label(t(L::S_SAVE))
        .accessibility_label(t(L::S_SAVE))
        .tooltip(save_tip)
        .disabled(!can_save)
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.save_subtitle(cx)));

    let export_items: Vec<(String, Option<&'static str>, MenuHandler)> = [
        (
            t(L::SE_EXPORT_SRT),
            None,
            oneasr_core::subtitle::finished::FinishedFormat::Srt,
        ),
        (
            t(L::SE_EXPORT_VTT),
            None,
            oneasr_core::subtitle::finished::FinishedFormat::Vtt,
        ),
        (
            t(L::SE_EXPORT_ASS),
            Some(t(L::SE_EXPORT_ASS_TIP)),
            oneasr_core::subtitle::finished::FinishedFormat::Ass,
        ),
        (
            t(L::SE_EXPORT_LRC),
            None,
            oneasr_core::subtitle::finished::FinishedFormat::Lrc,
        ),
    ]
    .into_iter()
    .map(|(label, tooltip, format)| {
        let handler: MenuHandler =
            Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.pick_subtitle_export(format, cx)
            }));
        (label.to_owned(), tooltip, handler)
    })
    .collect();
    let export_button = crate::ui::dropdown_button(
        &ink,
        btn::secondary("se-export")
            .small()
            .icon(IconName::Download)
            .label(t(L::SE_EXPORT))
            .accessibility_label(t(L::SE_EXPORT))
            .tooltip(t(L::SE_EXPORT))
            .disabled(!has_doc),
    )
    .dropdown_menu_with_anchor(
        Anchor::TopRight,
        dropdown_items(export_items, t(L::SE_NO_CUE)),
    );

    if width.is_wide() {
        return div()
            .flex()
            .items_center()
            .gap(px(space::S2))
            .child(import_subtitles)
            .child(
                btn::ghost("se-undo")
                    .small()
                    .icon(IconName::Undo)
                    .label(t(L::UNDO))
                    .accessibility_label(t(L::UNDO))
                    .tooltip(undo_tip)
                    .disabled(!can_undo)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.subtitle_undo(cx))),
            )
            .child(
                btn::ghost("se-redo")
                    .small()
                    .icon(IconName::Redo)
                    .label(t(L::SE_REDO))
                    .accessibility_label(t(L::SE_REDO))
                    .tooltip(redo_tip)
                    .disabled(!can_redo)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.subtitle_redo(cx))),
            )
            .child(save_button)
            .child(
                btn::ghost("se-save-as")
                    .small()
                    .icon(IconName::FileDown)
                    .label(t(L::SE_SAVE_AS))
                    .accessibility_label(t(L::SE_SAVE_AS))
                    .tooltip(t(L::SE_SAVE_AS))
                    .disabled(!has_doc)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.pick_subtitle_save_as(cx);
                    })),
            )
            .child(export_button)
            .child(
                btn::ghost("se-regenerate")
                    .small()
                    .icon(IconName::RefreshCw)
                    .label(t(L::SE_REGENERATE))
                    .accessibility_label(t(L::SE_REGENERATE))
                    .tooltip(regen_tip)
                    .disabled(!has_regen)
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.regenerate_subtitle(window, cx);
                    })),
            )
            .into_any_element();
    }

    // 紧凑窗：头部只留高频项，其余收进「更多」菜单（都真执行、都有键盘路径）。
    let more_items: Vec<(String, Option<IconName>, bool, MenuHandler)> = vec![
        (
            t(L::SE_SAVE_AS).to_owned(),
            Some(IconName::Save),
            !has_doc,
            Rc::new(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.pick_subtitle_save_as(cx);
            })),
        ),
        (
            t(L::UNDO).to_owned(),
            None,
            !can_undo,
            Rc::new(cx.listener(|this, _: &ClickEvent, _, cx| this.subtitle_undo(cx))),
        ),
        (
            t(L::SE_REDO).to_owned(),
            None,
            !can_redo,
            Rc::new(cx.listener(|this, _: &ClickEvent, _, cx| this.subtitle_redo(cx))),
        ),
        (
            t(L::SE_REGENERATE).to_owned(),
            Some(IconName::RefreshCw),
            !has_regen,
            Rc::new(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.regenerate_subtitle(window, cx);
            })),
        ),
    ];
    let more_label = t(L::TASK_MORE);
    div()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .child(import_subtitles)
        .child(save_button)
        .child(export_button)
        .child(
            btn::icon("se-more", IconName::Ellipsis, more_label)
                .small()
                .h(px(size::CONTROL_ROW))
                .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                    let mut menu = menu;
                    for (label, icon, disabled, handler) in &more_items {
                        let handler = handler.clone();
                        let item = OneAsrMenuItem::new(label.clone()).disabled(*disabled);
                        let item = match icon {
                            Some(icon) => item.icon(*icon),
                            None => item,
                        };
                        menu = menu.item(item.on_click(move |e, w, cx| (*handler)(e, w, cx)));
                    }
                    menu
                }),
        )
        .into_any_element()
}

pub fn render(app: &OneAsrApp, window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let width = layout::Width::from_px(f32::from(window.viewport_size().width));
    let tw = time_w(width);
    if app.subtitle_state().is_none() {
        return render_empty_document(app, &ink, window, cx);
    }
    let layout = subtitle_style::editor_body_layout(app, window);
    let toolbar = render_toolbar(app, width, &ink, window, cx);
    let list_area = if layout.show_list {
        render_cue_list_area(app, &layout, &ink, tw, window, cx)
    } else {
        if let Some(state) = app.subtitle_state() {
            state.scroll_anchor.reset();
        }
        div().into_any_element()
    };
    let body_row = render_body_row(app, &layout, list_area, window, cx);
    render_editor_root(app, toolbar, body_row, window, cx)
}

/// 空文档不挂检查器，预览宽度跟「检查器关闭」同一条规则，避免再写一个 0.44。
fn render_empty_document(
    app: &OneAsrApp,
    ink: &crate::design::Ink,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let layout = subtitle_style::settled_body_layout(app, window, false);
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .child(
                    div()
                        .h_full()
                        .w(px(layout.preview_w))
                        .flex_shrink_0()
                        .min_w_0()
                        .child(subtitle_style::preview(app, layout, window, cx)),
                )
                .child(empty_body(app, ink, window, cx)),
        )
        .child(super::subtitle_tracks::tracks(app, window, cx))
        .into_any_element()
}

fn toolbar_title(title: String, doc_meta: String, ink: &crate::design::Ink) -> AnyElement {
    div()
        .id("subtitle-doc-title")
        .test_support()
        .min_w_0()
        .flex_1()
        .flex()
        .flex_col()
        .gap(px(1.0))
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(fs::BODY))
                .font_weight(FontWeight(600.0))
                .text_color(ink.fg)
                .child(title),
        )
        .child(
            div()
                .id("subtitle-doc-meta")
                .test_support()
                .aria_label(doc_meta.clone())
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .child(doc_meta),
        )
        .into_any_element()
}

fn toolbar_edit_hint(ink: &crate::design::Ink, progress: f32, label: String) -> AnyElement {
    div()
        .id("subtitle-edit-hint")
        .test_support()
        .flex_shrink_0()
        .whitespace_nowrap()
        .px(px(space::S2))
        .py(px(2.0))
        .rounded(px(radius::PILL))
        .border_1()
        .border_color(ink.border)
        .bg(ink.surface)
        .text_size(px(fs::META))
        .text_color(ink.muted)
        .opacity(progress)
        .child(label)
        .into_any_element()
}

fn toolbar_dirty_pill(ink: &crate::design::Ink, progress: f32) -> AnyElement {
    div()
        .id("subtitle-dirty")
        .test_support()
        .flex_shrink_0()
        .px(px(space::S2))
        .py(px(2.0))
        .rounded(px(radius::PILL))
        .bg(ink.warn_soft)
        .text_size(px(fs::META))
        .text_color(ink.warn)
        .opacity(progress)
        .child(t(L::TR_UNSAVED))
        .into_any_element()
}

fn toolbar_icon(id: &'static str, icon: IconName, label: &'static str) -> btn::OneAsrButton {
    btn::icon(id, icon, label).small().w(px(26.)).h(px(26.))
}

fn toolbar_close_button(cx: &mut Context<OneAsrApp>) -> AnyElement {
    toolbar_icon(
        "se-close-subtitle",
        IconName::Close,
        t(L::SE_CLOSE_SUBTITLE),
    )
    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
        this.request_close_subtitle(window, cx);
    }))
    .into_any_element()
}

fn toolbar_style_button(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let inspector_open = app.style_state().inspector_open;
    toolbar_icon(
        "se-style-toggle",
        IconName::SlidersHorizontal,
        t(L::SE_STYLE_TOGGLE),
    )
    .selected(inspector_open)
    .toggled(inspector_open)
    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
        this.toggle_style_inspector(window, cx);
    }))
    .into_any_element()
}

fn multi_select_actions(
    app: &OneAsrApp,
    merge_available: bool,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let offset_open = app.subtitle_offset_open;
    let overrides = &app.settings().keybindings;
    let merge_tip = tip_with_shortcut(
        t(L::SE_MERGE_SELECTED),
        &keymap::shortcut_hint("cue-merge", overrides),
    );
    let delete_tip = tip_with_shortcut(
        t(L::SE_DELETE_SELECTED),
        &keymap::shortcut_hint("cue-delete", overrides),
    );
    let copy_tip = tip_with_shortcut(
        t(L::SE_COPY_TEXT),
        &keymap::shortcut_hint("cue-copy", overrides),
    );
    let offset_tip = tip_with_shortcut(
        t(L::SE_ADJUST_TIME),
        &keymap::shortcut_hint("offset-panel", overrides),
    );
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(space::S2))
        .child(
            btn::ghost("se-merge-selected")
                .small()
                .w(px(26.0))
                .h(px(26.0))
                .icon(IconName::Merge)
                .accessibility_label(t(L::SE_MERGE_SELECTED))
                .tooltip(merge_tip)
                .disabled(!merge_available)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.subtitle_merge_cue(cx);
                })),
        )
        .child(
            btn::danger_ghost("se-delete-selected")
                .small()
                .w(px(26.0))
                .h(px(26.0))
                .icon(IconName::Trash)
                .accessibility_label(t(L::SE_DELETE_SELECTED))
                .tooltip(delete_tip)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.subtitle_delete_cue(cx);
                })),
        )
        .child(
            btn::ghost("se-copy-selected")
                .small()
                .w(px(26.0))
                .h(px(26.0))
                .icon(IconName::Copy)
                .accessibility_label(t(L::SE_COPY_TEXT))
                .tooltip(copy_tip)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.subtitle_copy_text(cx);
                })),
        )
        .child(
            btn::ghost("se-offset-selected")
                .small()
                .w(px(26.0))
                .h(px(26.0))
                .icon(IconName::Clock)
                .accessibility_label(t(L::SE_ADJUST_TIME))
                .tooltip(offset_tip)
                .toggled(offset_open)
                .selected(offset_open)
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    let open = !this.subtitle_offset_open;
                    this.pick_offset_panel(open, window, cx);
                })),
        )
        .into_any_element()
}

fn split_action(app: &OneAsrApp, ix: Option<usize>) -> (&'static str, bool) {
    let Some((state, ix)) = app.subtitle_state().zip(ix) else {
        return (t(L::SE_SPLIT_CUE), false);
    };
    let now = app.style_state().position_ms;
    let inside = state
        .doc
        .get(ix)
        .is_some_and(|cue| cue.start_ms < now && now < cue.end_ms);
    let label = if inside {
        t(L::SC_SPLIT_AT_PLAYHEAD)
    } else {
        t(L::SE_SPLIT_AUTO)
    };
    (
        label,
        state.selection_count() < 2 && state.doc.can_split(ix),
    )
}

fn single_select_actions(
    app: &OneAsrApp,
    selection_count: usize,
    selected: Option<usize>,
    merge_available: bool,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let (split_label, can_split) = split_action(app, selected);
    let overrides = &app.settings().keybindings;
    let delete_tip = tip_with_shortcut(
        t(L::SE_DELETE_CUE),
        &keymap::shortcut_hint("cue-delete", overrides),
    );
    let merge_tip = tip_with_shortcut(
        t(L::SE_MERGE_CUE),
        &keymap::shortcut_hint("cue-merge", overrides),
    );
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(space::S2))
        .child(
            toolbar_icon("se-add-cue", IconName::Plus, t(L::SE_ADD_CUE)).on_click(cx.listener(
                |this, _: &ClickEvent, window, cx| {
                    this.subtitle_add_cue(window, cx);
                },
            )),
        )
        .child(cue_op_button(
            btn::danger_ghost("se-delete-cue"),
            t(L::SE_DELETE_CUE),
            if selection_count == 0 {
                t(L::SE_NO_CUE).to_owned()
            } else {
                delete_tip
            },
            IconName::Trash,
            selection_count == 0,
            cx,
            |this, cx| this.subtitle_delete_cue(cx),
        ))
        .child(cue_op_button(
            btn::ghost("se-split-cue"),
            t(L::SE_SPLIT_CUE),
            if selected.is_none() {
                t(L::SE_NO_CUE).to_owned()
            } else if !can_split {
                t(L::SE_NO_SPLIT_POINT).to_owned()
            } else {
                split_label.to_owned()
            },
            IconName::Scissors,
            !can_split,
            cx,
            |this, cx| this.subtitle_split_cue(cx),
        ))
        .child(cue_op_button(
            btn::ghost("se-merge-cue"),
            t(L::SE_MERGE_CUE),
            if merge_available {
                merge_tip
            } else {
                t(L::SE_NO_CUE).to_owned()
            },
            IconName::Merge,
            !merge_available,
            cx,
            |this, cx| this.subtitle_merge_cue(cx),
        ))
        .into_any_element()
}

fn toolbar_actions(
    app: &OneAsrApp,
    selection_count: usize,
    selected: Option<usize>,
    merge_available: bool,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let inner = if selection_count >= 2 {
        multi_select_actions(app, merge_available, cx)
    } else {
        single_select_actions(app, selection_count, selected, merge_available, cx)
    };
    // 与详情检查器同一口径：单选/多选模式切换只从 72% 轻淡入，底色与几何不动。
    let progress = motion::enter_progress(
        (
            "se-toolbar-actions-mode",
            if selection_count >= 2 {
                "multi"
            } else {
                "single"
            },
        ),
        cx.theme().motion_tokens().duration_fast,
        window,
        cx,
    );
    div()
        .flex_shrink_0()
        .opacity(motion::inspector_mode_opacity(progress))
        .child(inner)
        .into_any_element()
}

fn build_tools_menu(
    app_entity: Entity<OneAsrApp>,
    selection_count: usize,
    menu: OneAsrMenu,
) -> OneAsrMenu {
    let mut menu = menu
        .item(
            OneAsrMenuItem::new(crate::i18n::shortcut(t(L::SE_FIND_TIP)))
                .icon(IconName::Search)
                .on_click({
                    let app = app_entity.clone();
                    move |_, window, cx| {
                        app.update(cx, |this, cx| {
                            this.open_subtitle_find(false, window, cx);
                        });
                    }
                }),
        )
        .item(
            OneAsrMenuItem::new(t(L::SE_QUALITY_TOGGLE).to_owned())
                .icon(IconName::ListChecks)
                .on_click({
                    let app = app_entity.clone();
                    move |_, _, cx| {
                        app.update(cx, |this, cx| this.toggle_subtitle_quality(cx));
                    }
                }),
        )
        .item(OneAsrMenuItem::separator())
        .item(
            OneAsrMenuItem::new(t(L::SE_LOCAL_SMART).to_owned())
                .icon(IconName::WandSparkles)
                .disabled(selection_count == 0)
                .on_click({
                    let app = app_entity.clone();
                    move |_, _, cx| {
                        app.update(cx, |this, cx| {
                            this.subtitle_local_start(SubtitleLocalKind::SmartSegment, cx)
                        });
                    }
                }),
        );
    menu = menu.item(OneAsrMenuItem::separator());
    for (label, format) in [
        (
            t(L::SE_EXPORT_SELECTED_SRT),
            oneasr_core::subtitle::finished::FinishedFormat::Srt,
        ),
        (
            t(L::SE_EXPORT_SELECTED_VTT),
            oneasr_core::subtitle::finished::FinishedFormat::Vtt,
        ),
        (
            t(L::SE_EXPORT_SELECTED_ASS),
            oneasr_core::subtitle::finished::FinishedFormat::Ass,
        ),
        (
            t(L::SE_EXPORT_SELECTED_LRC),
            oneasr_core::subtitle::finished::FinishedFormat::Lrc,
        ),
    ] {
        let app = app_entity.clone();
        menu = menu.item(
            OneAsrMenuItem::new(label.to_owned())
                .disabled(selection_count == 0)
                .on_click(move |_, _, cx| {
                    app.update(cx, |this, cx| {
                        this.pick_subtitle_export_selected(format, cx)
                    });
                }),
        );
    }
    menu
}

fn tools_menu_button(app_entity: Entity<OneAsrApp>, selection_count: usize) -> AnyElement {
    toolbar_icon("se-tools-menu", IconName::Ellipsis, t(L::SE_TOOLS))
        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
            build_tools_menu(app_entity.clone(), selection_count, menu)
        })
        .into_any_element()
}

fn render_toolbar(
    app: &OneAsrApp,
    _width: layout::Width,
    ink: &crate::design::Ink,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let Some(state) = app.subtitle_state() else {
        return div().into_any_element();
    };
    let title = state.title.clone();
    let kind_label = state.source_kind_label().to_owned();
    let cue_summary =
        i18n::se_cue_summary(state.doc.len(), state.total_units(), state.is_char_based());
    let doc_meta = format!("{kind_label} · {cue_summary}");
    let dirty = app.subtitle_dirty();
    let edit_hint_sample = motion::presence_sample(
        "se-edit-hint-presence",
        app.subtitle_edit.is_some(),
        cx.theme().motion_tokens().duration_fast,
        window,
        cx,
    );
    let dirty_sample = motion::presence_sample(
        "se-dirty-presence",
        dirty,
        cx.theme().motion_tokens().duration_fast,
        window,
        cx,
    );
    let selected = state.selected;
    let selection_count = state.selection_count();
    let selection_contiguous = state.contiguous_selection();
    let merge_available = if selection_count >= 2 {
        matches!(selection_contiguous, Some((start, end)) if end > start)
    } else {
        selected.is_some_and(|ix| ix + 1 < state.doc.len())
    };
    let actions = toolbar_actions(app, selection_count, selected, merge_available, window, cx);
    let tools = tools_menu_button(cx.entity(), selection_count);
    let edit_hint = if app
        .subtitle_edit
        .as_ref()
        .is_some_and(|(_, start, end, _)| {
            start.read(cx).focus_handle(cx).is_focused(window)
                || end.read(cx).focus_handle(cx).is_focused(window)
        }) {
        t(L::SE_EDIT_TIME_HINT).to_owned()
    } else {
        i18n::se_editing_hint(
            &keymap::shortcut_hint("cue-split-edit", &app.settings().keybindings),
            if keymap::split_on_enter(&app.settings().keybindings, false) {
                if cfg!(target_os = "macos") {
                    "Cmd+Enter"
                } else {
                    "Ctrl+Enter"
                }
            } else {
                "Enter"
            },
            app.ui_lang(),
        )
    };
    let shortcuts_tip = format!(
        "{} ({})",
        t(L::SC_SHEET_TITLE),
        keymap::shortcut_hint("shortcuts-toggle", &app.settings().keybindings)
    );
    let shortcuts_button = toolbar_icon("se-shortcuts", IconName::Keyboard, t(L::SC_SHEET_TITLE))
        .tooltip(shortcuts_tip)
        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
            this.toggle_shortcut_sheet(window, cx);
        }));
    div()
        .id("subtitle-toolbar")
        .test_support()
        .w_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .px(px(space::S4))
        .py(px(space::S2))
        .border_b_1()
        .border_color(ink.border)
        .bg(ink.raised)
        .child(toolbar_title(title, doc_meta, ink))
        .when(edit_hint_sample.should_render(), |this| {
            this.child(toolbar_edit_hint(ink, edit_hint_sample.progress, edit_hint))
        })
        .when(dirty_sample.should_render(), |this| {
            this.child(toolbar_dirty_pill(ink, dirty_sample.progress))
        })
        .child(toolbar_close_button(cx))
        .child(toolbar_style_button(app, cx))
        .child(shortcuts_button)
        .when(app.subtitle_local_preview.is_none(), |bar| {
            bar.child(div().flex_shrink_0().w(px(1.0)).h(px(16.0)).bg(ink.control))
                .child(actions)
                .child(tools)
        })
        .into_any_element()
}

fn empty_cue_list(cx: &mut Context<OneAsrApp>) -> AnyElement {
    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .p(px(space::S4))
        .child(
            btn::secondary("se-add-first-cue")
                .icon(IconName::Plus)
                .label(t(L::SE_ADD_CUE))
                .tooltip(t(L::SE_ADD_CUE))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.subtitle_add_cue(window, cx);
                })),
        )
        .into_any_element()
}

const ISSUE_HEIGHT: f32 = 26.;
type IssueRows = std::collections::BTreeMap<usize, Vec<QualityIssueKind>>;

struct FindRenderCtx {
    query: String,
    total: usize,
    current_ix: usize,
    current: Option<oneasr_core::subtitle::search::FindMatch>,
    ranges_by_cue: std::collections::HashMap<usize, Vec<(usize, usize)>>,
}

fn build_find_render_ctx(
    app: &OneAsrApp,
    find: &crate::app::subtitle_edit::SubtitleFindState,
    index_by_cue: bool,
    cx: &App,
) -> Rc<FindRenderCtx> {
    let query = find.query.read(cx).value().to_string();
    if query.is_empty() {
        return Rc::new(FindRenderCtx {
            query,
            total: 0,
            current_ix: 0,
            current: None,
            ranges_by_cue: std::collections::HashMap::new(),
        });
    }
    let matches = app.subtitle_find_matches(cx);
    let total = matches.len();
    let current_ix = find.current.min(total.saturating_sub(1));
    let current = matches.get(current_ix).cloned();
    let mut ranges_by_cue: std::collections::HashMap<usize, Vec<(usize, usize)>> =
        std::collections::HashMap::new();
    if index_by_cue {
        for m in matches {
            ranges_by_cue
                .entry(m.cue_ix)
                .or_default()
                .push((m.start, m.end));
        }
    }
    Rc::new(FindRenderCtx {
        query,
        total,
        current_ix,
        current,
        ranges_by_cue,
    })
}

fn cue_item_sizes(
    issues: &IssueRows,
    state: &crate::app::subtitle_edit::SubtitleDocState,
    text_w: f32,
    tier: CueListTier,
) -> (Rc<Vec<Size<Pixels>>>, Rc<Vec<f32>>) {
    state.cached_cue_sizes(
        text_w,
        issues,
        ISSUE_HEIGHT,
        cue_base_row_height(tier),
        |text, avail_px| {
            // 编辑态与展示态同口径按原文折行算高，多行条目不缩行。
            cue_row_height(wrapped_line_count(text, avail_px), tier)
        },
    )
}

#[allow(clippy::too_many_arguments)]
fn cue_virtual_list(
    issues: IssueRows,
    find_ctx: Option<Rc<FindRenderCtx>>,
    app: &OneAsrApp,
    spec: CueColumnSpec,
    item_sizes: Rc<Vec<Size<Pixels>>>,
    row_heights: Rc<Vec<f32>>,
    anchor_pending: Rc<std::cell::RefCell<Option<crate::app::subtitle_edit::PendingCueAnchor>>>,
    ink: &crate::design::Ink,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let anchor_scroll = app.subtitle_scroll.clone();
    div()
        .relative()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .child(
            div()
                .relative()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .w_full()
                .child(
                    canvas(
                        move |bounds, _window, _cx| {
                            // 一次性锚点修正：在 VirtualList prepaint 之前 set_offset 并立即 take 掉，
                            // 同一帧列表就按修正后的 offset 排版；之后若有 scroll_to_item（查找导航/
                            // 播放跟随/主动跳转）会在 VirtualList prepaint 里覆盖它，导航优先。
                            if let Some(pending) = anchor_pending.borrow_mut().take() {
                                let view_h: f32 = bounds.size.height.into();
                                let y = pending.resolve_y(view_h);
                                anchor_scroll.set_offset(point(px(0.), px(y)));
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0()
                    .size_full(),
                )
                .child(
                    v_virtual_list(cx.entity(), "subtitle-cues", item_sizes, {
                        move |app, range, window, cx| {
                            let mut rows = Vec::with_capacity(range.len());
                            for ix in range {
                                let cached_h = row_heights.get(ix).copied();
                                let row = cue_row(
                                    app,
                                    ix,
                                    spec,
                                    cached_h,
                                    find_ctx.as_deref(),
                                    window,
                                    cx,
                                );
                                if let Some(kinds) = issues.get(&ix) {
                                    let ink = crate::design::ink(cx);
                                    let label = kinds
                                        .iter()
                                        .map(|k| quality_kind_label(*k))
                                        .collect::<Vec<_>>()
                                        .join("  ·  ");
                                    let focus = window
                                        .use_keyed_state(
                                            ElementId::Name(
                                                format!("se-quality-issue-focus-{ix}").into(),
                                            ),
                                            cx,
                                            |_, cx| cx.focus_handle(),
                                        )
                                        .read(cx)
                                        .clone()
                                        .tab_index(0)
                                        .tab_stop(true);
                                    let flag = div()
                                        .id(ElementId::Name(
                                            format!("se-quality-issue-{ix}").into(),
                                        ))
                                        .test_support()
                                        .track_focus(&focus)
                                        .tab_index(0)
                                        .role(Role::Button)
                                        .aria_label(label.clone())
                                        .focus_visible(|s| s.bg(ink.accent_soft))
                                        .h(px(ISSUE_HEIGHT))
                                        .flex_shrink_0()
                                        .flex()
                                        .items_center()
                                        .px(px(space::S4))
                                        .text_size(px(fs::META))
                                        .bg(ink.warn_soft)
                                        .text_color(ink.warn)
                                        .child(format!("#{}   {label}", ix + 1))
                                        .on_click(cx.listener(
                                            move |this, _: &ClickEvent, window, cx| {
                                                this.jump_to_subtitle_issue(ix, window, cx)
                                            },
                                        ));
                                    rows.push(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .w_full()
                                            .child(flag)
                                            .child(row)
                                            .into_any_element(),
                                    );
                                } else {
                                    rows.push(row);
                                }
                            }
                            rows
                        }
                    })
                    .track_scroll(&app.subtitle_scroll)
                    .bg(ink.surface),
                ),
        )
        .child(Scrollbar::vertical(&app.subtitle_scroll))
        .into_any_element()
}

fn populated_cue_list(
    app: &OneAsrApp,
    state: &crate::app::subtitle_edit::SubtitleDocState,
    layout: &subtitle_style::SubtitleBodyLayout,
    ink: &crate::design::Ink,
    tw: f32,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let char_based = state.is_char_based();
    let spec = CueColumnSpec::new(layout.list_tier, tw);
    let mut list_wrap = div()
        .id("subtitle-list-wrap")
        .test_support()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .child(selection_bar(app, spec, window, cx));
    let find_slide = app.subtitle_find.as_ref().map(|find| {
        (
            find.open,
            overlay_slide("se-find-presence", find.open, window, cx),
        )
    });
    let find_ctx = match (&app.subtitle_find, find_slide) {
        (Some(find), Some((open, (mounted, _, _)))) if mounted => {
            Some(build_find_render_ctx(app, find, open, cx))
        }
        _ => None,
    };
    let mut find_card_mounted = false;
    if let (Some((open, (mounted, progress, offset))), Some(ctx)) = (find_slide, find_ctx.as_ref())
        && let Some(card) = find_card(app, spec, ctx, open, mounted, progress, offset, window, cx)
    {
        find_card_mounted = true;
        list_wrap = list_wrap.child(card);
    }
    let mut issues = IssueRows::new();
    if app.subtitle_quality_open {
        let all = app.subtitle_quality_issues();
        for issue in &all {
            issues.entry(issue.cue_ix).or_default().push(issue.kind);
        }
        list_wrap = list_wrap.child(quality_panel(app, &issues, all.len(), cx));
    }
    let panel_key = (find_card_mounted as u64)
        | ((app.subtitle_quality_open as u64) << 1)
        | (((find_card_mounted && app.subtitle_find.as_ref().is_some_and(|f| f.replace)) as u64)
            << 2);
    let text_w = cue_text_width(layout, tw);
    let (item_sizes, row_heights) = cue_item_sizes(&issues, state, text_w, spec.tier);
    let anchor_pending = state.scroll_anchor.pending.clone();
    {
        let current_off: f32 = app.subtitle_scroll.offset().y.into();
        let viewport_h: f32 = app.subtitle_scroll.bounds().size.height.into();
        let issue_h: f32 = window.pixel_snap(px(ISSUE_HEIGHT)).into();
        let issues_ref = &issues;
        state.scroll_anchor.note_rendered_metrics(
            crate::app::subtitle_edit::CueMetricInputs {
                doc_id: state.doc_id,
                panel_key,
                current_off,
                sizes: &item_sizes,
                row_heights: &row_heights,
                viewport_h,
            },
            || {
                let mut acc = 0.0_f32;
                let mut cue_tops = Vec::with_capacity(item_sizes.len());
                for (ix, size) in item_sizes.iter().enumerate() {
                    let h: f32 = window.pixel_snap(size.height).into();
                    let flag = if issues_ref.contains_key(&ix) {
                        issue_h
                    } else {
                        0.0
                    };
                    cue_tops.push(acc + flag);
                    acc += h;
                }
                (cue_tops, acc)
            },
        );
    }
    let highlight_ctx = find_slide
        .and_then(|(open, _)| open.then(|| find_ctx.clone()))
        .flatten();
    list_wrap = list_wrap
        .child(header_row(ink, spec, char_based))
        .child(cue_virtual_list(
            issues,
            highlight_ctx,
            app,
            spec,
            item_sizes,
            row_heights,
            anchor_pending,
            ink,
            cx,
        ));
    if let Some(card) = offset_card(app, window, cx) {
        list_wrap = list_wrap.child(card);
    }
    list_wrap.into_any_element()
}

fn render_cue_list_area(
    app: &OneAsrApp,
    layout: &subtitle_style::SubtitleBodyLayout,
    ink: &crate::design::Ink,
    tw: f32,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let Some(state) = app.subtitle_state() else {
        return div().into_any_element();
    };
    if state.doc.is_empty() {
        state.scroll_anchor.reset();
        return empty_cue_list(cx);
    }
    if let Some(preview) = app.subtitle_local_preview.as_ref() {
        state.scroll_anchor.reset();
        return review_panel(app, preview, window, cx);
    }
    populated_cue_list(app, state, layout, ink, tw, window, cx)
}

fn render_body_row(
    app: &OneAsrApp,
    layout: &subtitle_style::SubtitleBodyLayout,
    list_area: AnyElement,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let inspector_open = app.style_state().inspector_open;
    let (inspector_visible, inspector_opacity, inspector_slide_x) =
        subtitle_style::inspector_presence(app, window, cx);
    div()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .min_w_0()
        .flex()
        .child(
            div()
                .h_full()
                .w(px(layout.preview_w))
                .flex_shrink_0()
                .min_w_0()
                .child(subtitle_style::preview(app, *layout, window, cx)),
        )
        .when(layout.show_list, |row| {
            row.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(list_area),
            )
        })
        .when(inspector_open || inspector_visible, |row| {
            let drawer_mode = layout.inspector_drawer;
            let drawer_w = (subtitle_style::PANEL_W).min(layout.preview_w).max(0.0);
            let panel = subtitle_style::inspector(
                app,
                window,
                cx,
                subtitle_style::InspectorFrame {
                    fixed: true,
                    opacity: inspector_opacity,
                    slide_x: inspector_slide_x,
                    interactive: inspector_open,
                    drawer_w: if drawer_mode { drawer_w } else { 0.0 },
                },
            );
            if drawer_mode {
                // 附着于预览右侧的非模态抽屉：右缘钉在列表左缘（list_w 之外），
                // 开合与退场都绝不盖住字幕列表。退场层不带交互（inspector 已处理）。
                row.child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .right(px(layout.list_w))
                        .w(px(drawer_w))
                        .when(inspector_open, |el| el.occlude())
                        .child(panel),
                )
            } else if inspector_open {
                row.child(panel)
            } else {
                row.child(div().absolute().right_0().top_0().bottom_0().child(panel))
            }
        })
        .into_any_element()
}

fn subtitle_command_allowed(
    handler: ShortcutHandler,
    list_focused: bool,
    surface: bool,
    inspector_open: bool,
) -> bool {
    match handler {
        ShortcutHandler::SelectPrev
        | ShortcutHandler::SelectNext
        | ShortcutHandler::ExtendPrev
        | ShortcutHandler::ExtendNext
        | ShortcutHandler::SelectToStart
        | ShortcutHandler::SelectToEnd
        | ShortcutHandler::BeginEdit
        | ShortcutHandler::DeleteCue
        | ShortcutHandler::CopyCueText => list_focused,
        ShortcutHandler::AlignStart
        | ShortcutHandler::AlignEnd
        | ShortcutHandler::SplitAtPlayhead => list_focused || !inspector_open,
        ShortcutHandler::MergeCues
        | ShortcutHandler::ToggleOffsetPanel
        | ShortcutHandler::NextQualityIssue => list_focused || surface,
        _ => false,
    }
}

fn dispatch_subtitle_command(
    this: &mut OneAsrApp,
    handler: ShortcutHandler,
    row_ix: Option<usize>,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> bool {
    match handler {
        ShortcutHandler::BeginEdit => {
            let ix = row_ix.or_else(|| this.subtitle_state().and_then(|state| state.selected));
            if let Some(ix) = ix {
                this.begin_subtitle_edit(ix, window, cx);
            }
            true
        }
        ShortcutHandler::DeleteCue => {
            if let Some(ix) = row_ix
                && !this
                    .subtitle_state()
                    .is_some_and(|state| state.is_selected(ix))
            {
                this.select_subtitle_cue(ix, cx);
            }
            this.subtitle_delete_cue(cx);
            true
        }
        ShortcutHandler::CopyCueText => {
            this.subtitle_copy_text(cx);
            true
        }
        ShortcutHandler::MergeCues => {
            this.subtitle_merge_cue(cx);
            true
        }
        ShortcutHandler::ToggleOffsetPanel => {
            let open = !this.subtitle_offset_open;
            this.pick_offset_panel(open, window, cx);
            true
        }
        ShortcutHandler::NextQualityIssue => {
            this.jump_to_next_subtitle_issue(window, cx);
            true
        }
        ShortcutHandler::AlignStart => {
            this.subtitle_align_cue_edge_to_playhead(true, cx);
            true
        }
        ShortcutHandler::AlignEnd => {
            this.subtitle_align_cue_edge_to_playhead(false, cx);
            true
        }
        ShortcutHandler::SplitAtPlayhead => {
            this.subtitle_split_at_playhead(cx);
            true
        }
        ShortcutHandler::SelectPrev | ShortcutHandler::SelectNext => {
            let delta = if handler == ShortcutHandler::SelectNext {
                1
            } else {
                -1
            };
            this.select_subtitle_relative(delta, window, cx);
            if row_ix.is_some() {
                this.subtitle_focus.focus(window, cx);
            }
            true
        }
        ShortcutHandler::ExtendPrev | ShortcutHandler::ExtendNext => {
            let delta = if handler == ShortcutHandler::ExtendNext {
                1
            } else {
                -1
            };
            this.extend_subtitle_selection(delta, cx);
            if row_ix.is_some() {
                this.subtitle_focus.focus(window, cx);
            }
            true
        }
        ShortcutHandler::SelectToStart | ShortcutHandler::SelectToEnd => {
            this.select_subtitle_to_edge(handler == ShortcutHandler::SelectToEnd, cx);
            if row_ix.is_some() {
                this.subtitle_focus.focus(window, cx);
            }
            true
        }
        _ => false,
    }
}

fn handle_subtitle_shortcut(
    this: &mut OneAsrApp,
    ev: &KeyDownEvent,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) {
    let key = &ev.keystroke;
    // Esc 优先：拖拽 → 倍速浮层 → 快捷键一览 → 查找 → 偏移 → 质量 → 检查器抽屉 → 多选，
    // 文档与撤销栈丝毫不动。
    if key.key.eq_ignore_ascii_case("escape") {
        if this.style_state().timeline.cue_drag.is_some() {
            this.cancel_cue_drag(cx);
            cx.stop_propagation();
            return;
        }
        if this.style_state().speed_popover_open {
            this.close_speed_popover(true, window, cx);
            cx.stop_propagation();
            return;
        }
        if this.close_shortcut_sheet(cx) {
            cx.stop_propagation();
            return;
        }
        if this.subtitle_style.renaming_preset_id.is_some() {
            this.cancel_rename_user_preset(cx);
            cx.stop_propagation();
            return;
        }
        if this.subtitle_style.gallery {
            this.subtitle_style.close_scenes();
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if this.subtitle_find.as_ref().is_some_and(|find| find.open) {
            this.close_subtitle_find(window, cx);
            cx.stop_propagation();
            return;
        }
        if this.subtitle_offset_open {
            this.pick_offset_panel(false, window, cx);
            this.subtitle_focus.focus(window, cx);
            cx.stop_propagation();
            return;
        }
        if this.subtitle_local_preview.is_some() {
            this.cancel_subtitle_local(cx);
            this.subtitle_focus.focus(window, cx);
            cx.stop_propagation();
            return;
        }
        if this.subtitle_quality_open && this.subtitle_edit.is_none() {
            this.toggle_subtitle_quality(cx);
            cx.stop_propagation();
            return;
        }
        if this.style_state().inspector_open
            && subtitle_style::editor_body_layout(this, window).inspector_drawer
            && !this.subtitle_text_input_focused(window, cx)
            && !this.inspector_control_owns_focus(window, cx)
        {
            this.toggle_style_inspector(window, cx);
            cx.stop_propagation();
            return;
        }
        if !this.subtitle_text_input_focused(window, cx) && this.collapse_subtitle_selection(cx) {
            cx.stop_propagation();
            return;
        }
    }
    // 偏移面板打开时输入框自己收键，但同一个开关键必须能把它关掉。
    if this.subtitle_offset_open {
        let platform = ShortcutPlatform::current();
        let matched = {
            let overrides = &this.settings().keybindings;
            keymap::match_command(
                key,
                &[ShortcutScope::SubtitleList],
                false,
                overrides,
                platform,
            )
        };
        if matched.is_some_and(|spec| spec.handler == ShortcutHandler::ToggleOffsetPanel) {
            this.pick_offset_panel(false, window, cx);
            cx.stop_propagation();
            return;
        }
    }
    if this.subtitle_text_input_focused(window, cx) {
        return;
    }
    // 播放键在捕获阶段处理，避免空格同时激活子按钮。
    if this.handle_player_key(key, window, cx) {
        cx.stop_propagation();
        return;
    }
    if this.subtitle_local_preview.is_some() {
        return;
    }
    let list_focused = this.subtitle_focus.is_focused(window);
    let surface = this.player_surface_owns_keys(window, cx);
    let inspector_open = this.style_state().inspector_open;
    let platform = ShortcutPlatform::current();
    let matched = {
        let overrides = &this.settings().keybindings;
        keymap::match_command(
            key,
            &[ShortcutScope::SubtitleList],
            false,
            overrides,
            platform,
        )
    };
    let Some(spec) = matched else {
        return;
    };
    if !subtitle_command_allowed(spec.handler, list_focused, surface, inspector_open) {
        return;
    }
    if dispatch_subtitle_command(this, spec.handler, None, window, cx) {
        cx.stop_propagation();
    }
}

fn render_editor_root(
    app: &OneAsrApp,
    toolbar: AnyElement,
    body_row: AnyElement,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .track_focus(&app.subtitle_focus)
        .key_context("SubtitleEdit")
        .on_action(cx.listener(|this, _: &crate::TranscriptFind, window, cx| {
            this.open_subtitle_find(false, window, cx);
        }))
        .on_action(
            cx.listener(|this, _: &crate::TranscriptReplace, window, cx| {
                this.open_subtitle_find(true, window, cx);
            }),
        )
        .child(toolbar)
        .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
            handle_subtitle_shortcut(this, ev, window, cx);
        }))
        .child(body_row)
        .child(super::subtitle_tracks::tracks(app, window, cx))
        .into_any_element()
}

fn tip_with_shortcut(label: &str, chord: &str) -> String {
    format!("{label} ({chord})")
}

fn cue_op_button(
    button: btn::OneAsrButton,
    label: &'static str,
    tip: String,
    icon: IconName,
    disabled: bool,
    cx: &mut Context<OneAsrApp>,
    on_click: impl Fn(&mut OneAsrApp, &mut Context<OneAsrApp>) + 'static,
) -> AnyElement {
    button
        .small()
        .w(px(26.0))
        .h(px(26.0))
        .icon(icon)
        .accessibility_label(label)
        .tooltip(tip)
        .disabled(disabled)
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| on_click(this, cx)))
        .into_any_element()
}

/// 正文列宽：列表实宽减去当前形态下表头/行真正占掉的固定列和间距。
/// 列表没挂上时没有正文列，返回下限，不用整窗宽度去估。
fn cue_text_width_px(app: &OneAsrApp, window: &Window, tw: f32) -> f32 {
    cue_text_width(&subtitle_style::editor_body_layout(app, window), tw)
}

pub(crate) fn cue_text_width(layout: &subtitle_style::SubtitleBodyLayout, tw: f32) -> f32 {
    if !layout.show_list {
        return 40.0;
    }
    (layout.list_w - CueColumnSpec::new(layout.list_tier, tw).fixed_px()).max(40.0)
}

/// 按可用宽度估算折行数：CJK 按全角、ASCII 按约半角计宽，硬换行逐段累加。
fn wrapped_line_count(text: &str, avail_px: f32) -> usize {
    if avail_px <= 0.0 {
        return text.lines().count().max(1);
    }
    text.lines()
        .map(|line| {
            let width: f32 = line
                .chars()
                .map(|ch| {
                    if ch.is_ascii() {
                        fs::BODY * 0.55
                    } else {
                        fs::BODY
                    }
                })
                .sum();
            ((width / avail_px).ceil() as usize).max(1)
        })
        .sum::<usize>()
        .max(1)
}

fn cue_base_row_height(tier: CueListTier) -> f32 {
    if tier == CueListTier::Minimal {
        CUE_ROW_MINIMAL_H
    } else {
        CUE_ROW_H
    }
}

fn cue_row_height(lines: usize, tier: CueListTier) -> f32 {
    let base = cue_base_row_height(tier);
    base + (lines.saturating_sub(1) as f32) * CUE_ROW_EXTRA_LINE_H
}

fn header_row(ink: &crate::design::Ink, spec: CueColumnSpec, char_based: bool) -> AnyElement {
    let unit_col = t(if char_based {
        L::TR_COL_CHARS
    } else {
        L::TR_COL_WORDS
    });
    div()
        .id("subtitle-header")
        .test_support()
        .w_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(px(spec.gap))
        .pl(px(spec.pad_left))
        .pr(px(spec.pad_right))
        .py(px(space::S2))
        .border_b_1()
        .border_color(ink.border)
        .bg(ink.raised)
        .text_size(px(fs::META))
        .text_color(ink.faint)
        .child(
            div()
                .w(px(NUM_W))
                .flex_shrink_0()
                .whitespace_nowrap()
                .child(t(L::TR_COL_INDEX)),
        )
        .child(
            div()
                .w(px(spec.tw))
                .flex_shrink_0()
                .whitespace_nowrap()
                .child(t(if spec.is_minimal() {
                    L::SE_COL_TIME
                } else {
                    L::SE_COL_START
                })),
        )
        .when(spec.show_end_col(), |row| {
            row.child(
                div()
                    .w(px(spec.tw))
                    .flex_shrink_0()
                    .whitespace_nowrap()
                    .child(t(L::SE_COL_END)),
            )
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .pl(cue_text_inset())
                .child(t(L::TR_COL_TEXT)),
        )
        .when(spec.show_count_col(), |row| {
            row.child(
                div()
                    .id("subtitle-col-units")
                    .test_support()
                    .aria_label(unit_col)
                    .w(px(COUNT_W))
                    .flex_shrink_0()
                    .flex()
                    .justify_end()
                    .whitespace_nowrap()
                    .child(unit_col),
            )
        })
        .into_any_element()
}

fn cycle_edit_field(
    app: &OneAsrApp,
    backwards: bool,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) {
    let Some((_, start, end, text)) = &app.subtitle_edit else {
        return;
    };
    let fields = [
        start.read(cx).focus_handle(cx),
        end.read(cx).focus_handle(cx),
        text.read(cx).focus_handle(cx),
    ];
    if let Some(current) = fields.iter().position(|field| field.is_focused(window)) {
        cx.stop_propagation();
        let step = if backwards { fields.len() - 1 } else { 1 };
        fields[(current + step) % fields.len()].focus(window, cx);
        cx.notify();
    }
}

/// 逐字高亮只在样式里的卡拉 OK 开关打开时显示（与预览浮层同口径）。
fn karaoke_highlight_range(enabled: bool, range: Option<Range<usize>>) -> Option<Range<usize>> {
    if enabled { range } else { None }
}

fn cue_find_highlights(
    find_ctx: Option<&FindRenderCtx>,
    ix: usize,
    ink: &crate::design::Ink,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let Some(find_ctx) = find_ctx else {
        return Vec::new();
    };
    let Some(ranges) = find_ctx.ranges_by_cue.get(&ix) else {
        return Vec::new();
    };
    ranges
        .iter()
        .copied()
        .map(|(start, end)| {
            let is_current = find_ctx
                .current
                .as_ref()
                .is_some_and(|m| m.cue_ix == ix && m.start == start && m.end == end);
            (
                start..end,
                if is_current {
                    HighlightStyle {
                        color: Some(ink.on_accent),
                        background_color: Some(ink.accent),
                        ..Default::default()
                    }
                } else {
                    HighlightStyle {
                        background_color: Some(ink.warn_soft),
                        ..Default::default()
                    }
                },
            )
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn cue_row_base(
    ix: usize,
    height: f32,
    spec: CueColumnSpec,
    bg: gpui_kit::Hsla,
    index_color: gpui_kit::Hsla,
    index_bold: bool,
    leading_bar_px: f32,
    ink: &crate::design::Ink,
) -> Stateful<Div> {
    div()
        .id(ElementId::Name(format!("cue-{ix}").into()))
        .relative()
        .w_full()
        .h(px(height))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(px(spec.gap))
        .pl(px(spec.pad_left))
        .pr(px(spec.pad_right))
        .border_b_1()
        .border_color(ink.border)
        .bg(bg)
        .when(leading_bar_px > 0.0, |el| {
            el.child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .bottom_0()
                    .w(px(leading_bar_px))
                    .bg(ink.accent),
            )
        })
        .child(
            div()
                .w(px(NUM_W))
                .flex_shrink_0()
                .text_size(px(fs::META))
                .text_color(index_color)
                .when(index_bold, |el| el.font_weight(FontWeight(600.0)))
                .font_features(crate::design::tabular())
                .whitespace_nowrap()
                .child(format!("{}", ix + 1)),
        )
}

#[allow(clippy::too_many_arguments)]
fn cue_row(
    app: &OneAsrApp,
    ix: usize,
    spec: CueColumnSpec,
    cached_height: Option<f32>,
    find_ctx: Option<&FindRenderCtx>,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let Some(state) = app.subtitle_state() else {
        return div().into_any_element();
    };
    let Some(cue) = state.doc.get(ix) else {
        return div().into_any_element();
    };
    let cue = cue.clone();
    let units = state.cue_units(ix);
    let selected = state.is_selected(ix);
    let primary = state.selected == Some(ix);
    let now = app.style_state().position_ms;
    let active = cue.start_ms <= now && now < cue.end_ms;
    let mut highlights: Vec<(Range<usize>, HighlightStyle)> = karaoke_highlight_range(
        app.effective_style().karaoke_enabled,
        app.karaoke_highlight_range(&cue, now),
    )
    .map(|range| {
        vec![(
            range,
            HighlightStyle {
                color: Some(ink.warn),
                ..Default::default()
            },
        )]
    })
    .unwrap_or_default();
    highlights.extend(cue_find_highlights(find_ctx, ix, &ink));
    let editing = app
        .subtitle_edit
        .as_ref()
        .filter(|(at, _, _, _)| *at == ix)
        .map(|(_, start, end, text)| (start.clone(), end.clone(), text.clone()));
    let height = cached_height.unwrap_or_else(|| {
        cue_row_height(
            wrapped_line_count(&cue.text, cue_text_width_px(app, window, spec.tw)),
            spec.tier,
        )
    });
    let chrome = crate::ui::policy::cue_chrome(editing.is_some(), active, selected);
    let bg = match chrome.fill {
        crate::ui::policy::CueFill::Raised => ink.raised,
        crate::ui::policy::CueFill::AccentSoft => ink.accent_soft,
        crate::ui::policy::CueFill::Surface => ink.surface,
    };
    let index_color = if chrome.index_accent {
        ink.accent
    } else if chrome.index_bold {
        ink.fg
    } else {
        ink.faint
    };
    let row = cue_row_base(
        ix,
        height,
        spec,
        bg,
        index_color,
        chrome.index_bold,
        chrome.leading_bar_px,
        &ink,
    );
    if let Some((start_state, end_state, text_state)) = editing {
        let split_tip = i18n::se_split_at_cursor_tip(
            &keymap::shortcut_hint("cue-split-edit", &app.settings().keybindings),
            app.ui_lang(),
        );
        return cue_row_editing(
            row,
            ix,
            spec,
            height,
            units,
            &ink,
            start_state,
            end_state,
            text_state,
            split_tip,
            window,
            cx,
        );
    }
    let no_primary = app
        .subtitle_state()
        .is_some_and(|state| state.selected.is_none());
    cue_row_view(
        row, ix, cue, spec, height, active, selected, primary, no_primary, units, highlights, &ink,
        window, cx,
    )
}

/// 用双击前的实际排版命中 UTF-8 字节位置，避免输入框内边距和比例字体造成偏移。
pub(super) fn edit_at_pointer(
    app: &mut OneAsrApp,
    ix: usize,
    layout: Option<&TextLayout>,
    position: Point<Pixels>,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) {
    // 窄胶囊（纯色条）没有绘制文本 layout：直接落到正文起点，绝不读未挂载布局。
    let hit = layout.map(|layout| {
        layout
            .index_for_position(position)
            .unwrap_or_else(|edge| edge)
    });
    app.begin_subtitle_edit(ix, window, cx);
    if let Some((row, _, _, input)) = &app.subtitle_edit
        && *row == ix
    {
        input.update(cx, |field, cx| {
            let text = field.value();
            let mut offset = match hit {
                Some(hit) => text.floor_char_boundary(hit.min(text.len())),
                None => 0,
            };
            if let Some(layout) = layout
                && let Some(ch) = text[offset..].chars().next()
                && let Some(left) = layout.position_for_index(offset)
                && let Some(right) = layout.position_for_index(offset + ch.len_utf8())
                && left.y == right.y
                && position.x > left.x + (right.x - left.x) * 0.5
            {
                offset += ch.len_utf8();
            }
            field.set_selected_range(offset..offset, cx);
        });
    }
}

fn handle_cue_edit_key(
    this: &mut OneAsrApp,
    ev: &KeyDownEvent,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) {
    let key = &ev.keystroke;
    if key.key.eq_ignore_ascii_case("escape") {
        cx.stop_propagation();
        this.cancel_subtitle_edit(cx);
        this.subtitle_focus.focus(window, cx);
        return;
    }
    if key.key == "tab"
        && !key.modifiers.control
        && !key.modifiers.platform
        && !key.modifiers.alt
        && key.modifiers.shift
    {
        cycle_edit_field(this, true, window, cx);
        return;
    }
    let platform = ShortcutPlatform::current();
    let matched = {
        let overrides = &this.settings().keybindings;
        keymap::match_command(key, &[ShortcutScope::CueEditing], true, overrides, platform)
    };
    let Some(spec) = matched else {
        return;
    };
    match spec.handler {
        ShortcutHandler::ContinueEditPrev => {
            cx.stop_propagation();
            this.continue_subtitle_edit(-1, window, cx);
        }
        ShortcutHandler::ContinueEditNext => {
            cx.stop_propagation();
            this.continue_subtitle_edit(1, window, cx);
        }
        ShortcutHandler::SplitEditAtCursor => {
            // 回车由正文输入框处理，保留时间框提交与输入法选词。
            if (key.key == "enter" && !key.modifiers.alt && !key.modifiers.shift)
                || !this.subtitle_edit.as_ref().is_some_and(|(_, _, _, field)| {
                    let field = field.read(cx);
                    field.focus_handle(cx).is_focused(window) && !field.is_composing()
                })
            {
                return;
            }
            cx.stop_propagation();
            this.subtitle_split_edit_at_cursor(window, cx);
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn cue_row_editing(
    row: Stateful<Div>,
    ix: usize,
    spec: CueColumnSpec,
    height: f32,
    units: usize,
    ink: &crate::design::Ink,
    start_state: Entity<gpui_kit::component::input::InputState>,
    end_state: Entity<gpui_kit::component::input::InputState>,
    text_state: Entity<gpui_kit::component::input::TextareaState>,
    split_tip: String,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let fields = [
        start_state.read(cx).focus_handle(cx),
        end_state.read(cx).focus_handle(cx),
        text_state.read(cx).focus_handle(cx),
    ];
    let field = |index: usize| {
        div()
            .bg(ink.surface)
            .rounded(px(radius::CONTROL))
            .border_1()
            .border_color(if fields[index].is_focused(window) {
                ink.accent
            } else {
                ink.control
            })
    };
    let time_input =
        |index, state: &Entity<gpui_kit::component::input::InputState>, input_h: f32| {
            field(index)
                .w(px(spec.tw))
                .flex_shrink_0()
                .px(px(space::S1))
                .child(
                    Input::new(state)
                        .px(px(0.))
                        .text_size(px(fs::META))
                        .appearance(false)
                        .focus_bordered(false)
                        .h(px(input_h)),
                )
        };
    let textarea_h = if spec.is_minimal() {
        (height - 14.0).max(28.0)
    } else {
        (height - 12.0).max(28.0)
    };
    let row = row.test_support();
    if spec.is_minimal() {
        // 列模型与表头/展示行一致：序号(NUM_W) + 时间列(spec.tw) + 正文(flex_1)。
        // 时间列内叠放完整的开始与结束输入框；拆句按钮放进正文格外侧内部，不增列。
        let time_stack = div()
            .w(px(spec.tw))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(space::S1))
            .child(
                div()
                    .id("se-start-time-box")
                    .test_support()
                    .w(px(spec.tw))
                    .flex_shrink_0()
                    .child(time_input(0, &start_state, 22.0)),
            )
            .child(
                div()
                    .id("se-end-time-box")
                    .test_support()
                    .w(px(spec.tw))
                    .flex_shrink_0()
                    .child(time_input(1, &end_state, 22.0)),
            );
        return row
            .child(time_stack)
            .child(
                field(2)
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(space::S1))
                    .child(
                        div().flex_1().min_w_0().child(
                            Textarea::new(&text_state)
                                .small()
                                .px(px(0.))
                                .text_size(px(fs::BODY))
                                .pt(px(2.0))
                                .appearance(false)
                                .bordered(false)
                                .h(px(textarea_h)),
                        ),
                    )
                    .child(
                        btn::icon(
                            "se-split-at-cursor",
                            IconName::Scissors,
                            t(L::SE_SPLIT_AT_CURSOR),
                        )
                        .small()
                        .w(px(22.0))
                        .flex_shrink_0()
                        .tooltip(split_tip)
                        .on_click(cx.listener(
                            |this, _: &ClickEvent, window, cx| {
                                this.subtitle_split_edit_at_cursor(window, cx);
                            },
                        )),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .border_1()
                    .border_color(ink.accent.alpha(0.35)),
            )
            .capture_action(cx.listener(|this, _: &IndentInline, window, cx| {
                cycle_edit_field(this, false, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &OutdentInline, window, cx| {
                cycle_edit_field(this, true, window, cx)
            }))
            .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                handle_cue_edit_key(this, ev, window, cx);
            }))
            .into_any_element();
    }
    row.child(time_input(0, &start_state, 28.0))
        .child(time_input(1, &end_state, 28.0))
        .child(
            field(2).flex_1().min_w_0().child(
                Textarea::new(&text_state)
                    .small()
                    .px(px(0.))
                    .text_size(px(fs::BODY))
                    .pt(px(2.0))
                    .appearance(false)
                    .bordered(false)
                    .h(px(textarea_h)),
            ),
        )
        .child(
            btn::icon(
                "se-split-at-cursor",
                IconName::Scissors,
                t(L::SE_SPLIT_AT_CURSOR),
            )
            .small()
            .tooltip(split_tip)
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.subtitle_split_edit_at_cursor(window, cx);
            })),
        )
        .when(spec.show_count_col(), |row| {
            row.child(count_cell(ix, units, ink.muted))
        })
        .child(
            div()
                .absolute()
                .inset_0()
                .border_1()
                .border_color(ink.accent.alpha(0.35)),
        )
        // Kit 输入框优先分发缩进动作；未绑定动作时由原始按键处理。
        .capture_action(cx.listener(|this, _: &IndentInline, window, cx| {
            cycle_edit_field(this, false, window, cx)
        }))
        .capture_action(cx.listener(|this, _: &OutdentInline, window, cx| {
            cycle_edit_field(this, true, window, cx)
        }))
        .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
            handle_cue_edit_key(this, ev, window, cx);
        }))
        .into_any_element()
}

fn handle_cue_row_key(
    this: &mut OneAsrApp,
    ix: usize,
    ev: &KeyDownEvent,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) {
    let key = &ev.keystroke;
    let platform = ShortcutPlatform::current();
    let matched = {
        let overrides = &this.settings().keybindings;
        keymap::match_command(
            key,
            &[ShortcutScope::SubtitleList],
            false,
            overrides,
            platform,
        )
    };
    let Some(spec) = matched else {
        return;
    };
    match spec.handler {
        ShortcutHandler::BeginEdit
        | ShortcutHandler::DeleteCue
        | ShortcutHandler::CopyCueText
        | ShortcutHandler::SelectPrev
        | ShortcutHandler::SelectNext
        | ShortcutHandler::ExtendPrev
        | ShortcutHandler::ExtendNext
        | ShortcutHandler::SelectToStart
        | ShortcutHandler::SelectToEnd
        | ShortcutHandler::MergeCues
        | ShortcutHandler::ToggleOffsetPanel
        | ShortcutHandler::NextQualityIssue => {
            dispatch_subtitle_command(this, spec.handler, Some(ix), window, cx);
        }
        _ => return,
    }
    cx.stop_propagation();
}

#[allow(clippy::too_many_arguments)]
fn cue_row_view(
    row: Stateful<Div>,
    ix: usize,
    cue: oneasr_core::Cue,
    spec: CueColumnSpec,
    height: f32,
    active: bool,
    selected: bool,
    primary: bool,
    no_primary: bool,
    units: usize,
    highlights: Vec<(Range<usize>, HighlightStyle)>,
    ink: &crate::design::Ink,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let aria_label = format!("{} · {}", cue.text.replace('\n', " "), t(L::SE_EDIT_TIP));
    // 只有当前选中行（没有选中时第一条）进 Tab 序。每行都是 Tab 站会把焦点困在列表里。
    // 句柄按条目下标保留：元素上的 tab_index 建的是测试看不见的隐式句柄。
    let primary_tab = primary || (no_primary && ix == 0);
    let focus = window
        .use_keyed_state(
            ElementId::Name(format!("cue-focus-{ix}").into()),
            cx,
            |_, cx| cx.focus_handle(),
        )
        .read(cx)
        .clone()
        .tab_index(0)
        .tab_stop(primary_tab);
    let cue_start_ms = cue.start_ms;
    let time_children: Vec<AnyElement> = if spec.show_end_col() {
        vec![
            time_cell(cue_start_ms, spec.tw, ink.muted).into_any_element(),
            time_cell(cue.end_ms, spec.tw, ink.muted).into_any_element(),
        ]
    } else {
        vec![compact_time_cell(
            ix,
            cue_start_ms,
            cue.end_ms,
            spec.tw,
            oneasr_core::i18n::ui_lang(),
            cx.entity(),
        )]
    };
    let label = StyledText::new(cue.text).with_highlights(highlights);
    let layout = label.layout().clone();
    let app_entity = cx.entity();
    row.test_support()
        .track_focus(&focus)
        .role(Role::Button)
        .aria_label(aria_label)
        .accessibility_id(format!("cue-{ix}"))
        .aria_selected(selected)
        .tab_index(0)
        .tab_stop(primary_tab)
        .focus_visible(|style| style.border_color(ink.accent))
        .when(!active && !selected, |el| {
            el.hover(|style| style.bg(ink.row_hover))
        })
        .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
            handle_cue_row_key(this, ix, ev, window, cx);
        }))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                this.prepare_subtitle_context_selection(ix, cx);
            }),
        )
        .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
            if matches!(ev,ClickEvent::Keyboard(k) if k.button==KeyboardButton::Space)
                || !this.commit_and_focus_subtitles(window, cx)
            {
                return;
            }
            let mods = ev.modifiers();
            let shift = mods.shift;
            let ctrl_or_cmd = mods.control || mods.platform;
            let plain = this.click_subtitle_cue(ix, shift, ctrl_or_cmd, cx);
            if plain {
                this.seek_to_cue_selection(cue_start_ms as i64, window, cx);
                if ev.click_count() >= 2 {
                    edit_at_pointer(this, ix, Some(&layout), ev.position(), window, cx);
                }
            }
        }))
        .when(active, |this| {
            this.child(
                div()
                    .absolute()
                    .left(px(4.))
                    .top(px((height / 2.0 - 2.5).max(0.0)))
                    .w(px(5.))
                    .h(px(5.))
                    .rounded_full()
                    .bg(ink.accent),
            )
        })
        .when(primary, |this| {
            this.child(
                div()
                    .absolute()
                    .inset_0()
                    .border_1()
                    .border_color(ink.accent),
            )
        })
        .children(time_children)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(fs::BODY))
                .text_color(ink.fg)
                .overflow_hidden()
                .pl(cue_text_inset())
                .child(label),
        )
        .when(spec.show_count_col(), |row| {
            row.child(count_cell(ix, units, ink.muted))
        })
        .context_menu(move |menu, _, cx| cue_context_menu(app_entity.clone(), ix, menu, cx))
        .into_any_element()
}

fn compact_time_cell(
    ix: usize,
    start_ms: u64,
    end_ms: u64,
    width: f32,
    lang: oneasr_core::i18n::UiLang,
    app_entity: Entity<OneAsrApp>,
) -> AnyElement {
    let tip = i18n::se_compact_time_tip(start_ms, end_ms, lang);
    // 紧凑时间入口：显示开始时间，tooltip 给完整起止；点击（或行聚焦按 Enter）进入双时间编辑。
    btn::ghost(ElementId::Name(format!("cue-time-{ix}").into()))
        .small()
        .w(px(width))
        .h(px(28.))
        .flex_shrink_0()
        .px(px(space::S1))
        .label(oneasr_core::subtitle::finished::format_srt_timestamp(
            start_ms,
        ))
        .accessibility_label(tip.clone())
        .tooltip(tip)
        .on_click(move |_, window, cx| {
            // 阻止冒泡到整行 on_click：行点击开头的 commit_and_focus_subtitles 会把刚开的编辑立即关掉。
            cx.stop_propagation();
            app_entity.update(cx, |this, cx| this.begin_subtitle_edit(ix, window, cx));
        })
        .into_any_element()
}

struct CueMenuChords {
    edit: keymap::KeyChord,
    merge: keymap::KeyChord,
    align_start: keymap::KeyChord,
    align_end: keymap::KeyChord,
    copy: keymap::KeyChord,
    select_all: keymap::KeyChord,
    select_to_start: keymap::KeyChord,
    select_to_end: keymap::KeyChord,
    delete: keymap::KeyChord,
}

fn menu_chord(
    id: &str,
    overrides: &std::collections::BTreeMap<String, String>,
) -> keymap::KeyChord {
    let platform = crate::i18n::ShortcutPlatform::current();
    keymap::command_by_id(id)
        .map(|spec| keymap::effective_chord(spec, overrides, platform))
        .unwrap_or_default()
}

fn cue_context_menu_edit_items(
    app_entity: Entity<OneAsrApp>,
    ix: usize,
    menu: OneAsrMenu,
    sel_count: usize,
    merge_ready: bool,
    chords: &CueMenuChords,
    can_split: bool,
) -> OneAsrMenu {
    menu.item(
        OneAsrMenuItem::new(t(L::TR_EDIT_LINE))
            .icon(IconName::PenLine)
            .shortcut_chord(chords.edit.clone())
            .on_click({
                let app = app_entity.clone();
                move |_, window, cx| {
                    app.update(cx, |this, cx| this.begin_subtitle_edit(ix, window, cx));
                }
            }),
    )
    .item(
        OneAsrMenuItem::new(t(L::SE_SPLIT_CUE))
            .icon(IconName::Scissors)
            .disabled(!can_split)
            .on_click({
                let app = app_entity.clone();
                move |_, _, cx| {
                    app.update(cx, |this, cx| {
                        this.select_subtitle_cue(ix, cx);
                        this.subtitle_split_cue(cx);
                    });
                }
            }),
    )
    .item(
        OneAsrMenuItem::new(if sel_count >= 2 {
            t(L::SE_MERGE_SELECTED)
        } else {
            t(L::SE_MERGE_CUE)
        })
        .icon(IconName::Merge)
        .shortcut_chord(chords.merge.clone())
        .disabled(!merge_ready)
        .on_click({
            let app = app_entity.clone();
            move |_, _, cx| {
                app.update(cx, |this, cx| this.subtitle_merge_cue(cx));
            }
        }),
    )
    .item(
        OneAsrMenuItem::new(t(L::SE_ALIGN_START))
            .icon(IconName::ArrowLeftToLine)
            .shortcut_chord(chords.align_start.clone())
            .on_click({
                let app = app_entity.clone();
                move |_, _, cx| {
                    app.update(cx, |this, cx| {
                        this.select_subtitle_cue(ix, cx);
                        this.subtitle_align_cue_edge_to_playhead(true, cx);
                    });
                }
            }),
    )
    .item(
        OneAsrMenuItem::new(t(L::SE_ALIGN_END))
            .icon(IconName::ArrowRightToLine)
            .shortcut_chord(chords.align_end.clone())
            .on_click({
                let app = app_entity;
                move |_, _, cx| {
                    app.update(cx, |this, cx| {
                        this.select_subtitle_cue(ix, cx);
                        this.subtitle_align_cue_edge_to_playhead(false, cx);
                    });
                }
            }),
    )
}

#[allow(clippy::too_many_arguments)]
fn cue_context_menu_actions(
    app_entity: Entity<OneAsrApp>,
    menu: OneAsrMenu,
    sel_count: usize,
    has_selection: bool,
    range_blocked: bool,
    chords: &CueMenuChords,
) -> OneAsrMenu {
    let menu = menu
        .item(OneAsrMenuItem::separator())
        .item(
            OneAsrMenuItem::new(t(L::SE_COPY_TEXT))
                .icon(IconName::Copy)
                .shortcut_chord(chords.copy.clone())
                .disabled(!has_selection)
                .on_click({
                    let app = app_entity.clone();
                    move |_, _, cx| {
                        app.update(cx, |this, cx| this.subtitle_copy_text(cx));
                    }
                }),
        )
        .item(
            OneAsrMenuItem::new(t(L::SE_SELECT_ALL))
                .shortcut_chord(chords.select_all.clone())
                .disabled(!has_selection)
                .on_click({
                    let app = app_entity.clone();
                    move |_, _, cx| {
                        app.update(cx, |this, cx| this.subtitle_select_all(cx));
                    }
                }),
        )
        .item(
            OneAsrMenuItem::new(t(L::SE_COLLAPSE_SELECTION))
                .disabled(sel_count <= 1)
                .on_click({
                    let app = app_entity.clone();
                    move |_, _, cx| {
                        app.update(cx, |this, cx| {
                            this.collapse_subtitle_selection(cx);
                        });
                    }
                }),
        )
        .item(
            OneAsrMenuItem::new(t(L::SE_SELECT_TO_START))
                .shortcut_chord(chords.select_to_start.clone())
                .disabled(!has_selection)
                .on_click({
                    let app = app_entity.clone();
                    move |_, _, cx| {
                        app.update(cx, |this, cx| this.select_subtitle_to_edge(false, cx));
                    }
                }),
        )
        .item(
            OneAsrMenuItem::new(t(L::SE_SELECT_TO_END))
                .shortcut_chord(chords.select_to_end.clone())
                .disabled(!has_selection)
                .on_click({
                    let app = app_entity.clone();
                    move |_, _, cx| {
                        app.update(cx, |this, cx| this.select_subtitle_to_edge(true, cx));
                    }
                }),
        )
        .item(
            OneAsrMenuItem::new(t(L::SE_PLAY_SELECTION))
                .icon(IconName::CirclePlay)
                .disabled(!has_selection || range_blocked)
                .on_click({
                    let app = app_entity.clone();
                    move |_, window, cx| {
                        app.update(cx, |this, cx| this.play_subtitle_selection(window, cx));
                    }
                }),
        )
        .item(OneAsrMenuItem::separator())
        .item(
            OneAsrMenuItem::new(t(L::SE_LOCAL_SMART).to_owned())
                .icon(IconName::WandSparkles)
                .disabled(!has_selection)
                .on_click({
                    let app = app_entity.clone();
                    move |_, _, cx| {
                        app.update(cx, |this, cx| {
                            this.subtitle_local_start(SubtitleLocalKind::SmartSegment, cx)
                        });
                    }
                }),
        );
    menu.item(OneAsrMenuItem::separator()).item(
        OneAsrMenuItem::new(t(L::SE_DELETE_CUE))
            .icon(IconName::Trash)
            .shortcut_chord(chords.delete.clone())
            .danger()
            .disabled(!has_selection)
            .on_click({
                let app = app_entity;
                move |_, _, cx| {
                    app.update(cx, |this, cx| this.subtitle_delete_cue(cx));
                }
            }),
    )
}

pub(super) fn cue_context_menu(
    app_entity: Entity<OneAsrApp>,
    ix: usize,
    menu: OneAsrMenu,
    cx: &App,
) -> OneAsrMenu {
    let (sel_count, merge_ready, has_selection, range_blocked, chords) = {
        let app = app_entity.read(cx);
        let Some(state) = app.subtitle_state() else {
            return menu;
        };
        let contiguous = state.contiguous_selection();
        let merge_ready = if state.selection_count() >= 2 {
            matches!(contiguous, Some((a, b)) if b > a)
        } else {
            state.selected.is_some_and(|ix| ix + 1 < state.doc.len())
        };
        let overrides = &app.settings().keybindings;
        (
            state.selection_count(),
            merge_ready,
            state.selection_count() > 0,
            state.selection_count() >= 2 && contiguous.is_none(),
            CueMenuChords {
                edit: menu_chord("cue-edit", overrides),
                merge: menu_chord("cue-merge", overrides),
                align_start: menu_chord("align-start", overrides),
                align_end: menu_chord("align-end", overrides),
                copy: menu_chord("cue-copy", overrides),
                select_all: keymap::KeyChord::parse("cmd-a").unwrap_or_default(),
                select_to_start: menu_chord("select-to-start", overrides),
                select_to_end: menu_chord("select-to-end", overrides),
                delete: menu_chord("cue-delete", overrides),
            },
        )
    };
    let menu = cue_context_menu_edit_items(
        app_entity.clone(),
        ix,
        menu,
        sel_count,
        merge_ready,
        &chords,
        split_action(app_entity.read(cx), Some(ix)).1,
    );
    cue_context_menu_actions(
        app_entity,
        menu,
        sel_count,
        has_selection,
        range_blocked,
        &chords,
    )
}

fn overlay_slide(
    id: &'static str,
    open: bool,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> (bool, f32, Pixels) {
    let rest = px(space::S3);
    let distance = cx
        .theme()
        .motion_tokens()
        .distance_medium
        .to_pixels(window.rem_size());
    let slide = if distance > rest { rest } else { distance };
    let sample = motion::presence_sample(
        id,
        open,
        cx.theme().motion_tokens().duration_fast,
        window,
        cx,
    );
    let offset = motion::overlay_slide_offset(id, open, sample.should_render(), -slide, window, cx);
    (sample.should_render(), sample.progress, offset)
}

fn selection_bar(
    app: &OneAsrApp,
    spec: CueColumnSpec,
    _window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let Some(state) = app.subtitle_state() else {
        return div().into_any_element();
    };
    let total = state.doc.len();
    let selected = state.selection_count();
    let count_text = i18n::se_status_selection(selected, total, app.ui_lang());
    let range_text = state
        .selection_time_bounds()
        .filter(|_| selected >= 2)
        .map(|(start, end)| i18n::se_status_range(start, end, app.ui_lang()));
    let job_running = app.subtitle_local_job.is_some();
    let has_selection = selected > 0;
    let range_blocked = app.range_playback_blocked();
    let play_tip = if range_blocked {
        t(L::SE_RANGE_NEEDS_CONTIGUOUS)
    } else {
        t(L::SE_PLAY_SELECTION)
    };
    let find_tip = crate::i18n::shortcut(t(L::SE_FIND_TIP));
    let quality_open = app.subtitle_quality_open;
    let bar = div()
        .id("se-selection-bar")
        .test_support()
        .aria_label(t(L::SE_SELECTION_ACTIONS))
        .w_full()
        .flex_shrink_0()
        .h(px(34.))
        .flex()
        .items_center()
        .gap(px(if spec.tier == CueListTier::Full {
            space::S2
        } else {
            space::S1
        }))
        .pl(px(spec.pad_left))
        .pr(px(spec.pad_right))
        .border_b_1()
        .border_color(ink.border)
        .bg(ink.surface)
        .child(
            div()
                .id("se-selection-count")
                .test_support()
                .aria_label(count_text.clone())
                .flex_shrink_0()
                .text_size(px(fs::META))
                .text_color(if selected >= 2 {
                    ink.accent_fg
                } else {
                    ink.muted
                })
                .font_features(crate::design::tabular())
                .child(count_text),
        )
        .when_some(range_text.filter(|_| spec.show_count_col()), |row, text| {
            row.child(
                div()
                    .id("se-selection-range")
                    .test_support()
                    .aria_label(text.clone())
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(fs::META))
                    .text_color(ink.faint)
                    .font_features(crate::design::tabular())
                    .child(text),
            )
        })
        .when(job_running, |row| {
            row.child(
                div()
                    .id("se-local-status")
                    .test_support()
                    .flex_shrink_0()
                    .text_size(px(fs::META))
                    .text_color(ink.warn)
                    .child(t(L::SE_LOCAL_RUNNING)),
            )
        })
        .child(div().flex_1().min_w_0())
        .child(
            btn::icon("se-selection-find", IconName::Search, find_tip.clone())
                .small()
                .w(px(24.))
                .h(px(24.))
                .tab_stop(true)
                .tooltip(find_tip)
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.open_subtitle_find(false, window, cx);
                })),
        )
        .child(
            btn::icon("se-selection-play", IconName::CirclePlay, play_tip)
                .small()
                .w(px(24.))
                .h(px(24.))
                .tab_stop(true)
                .tooltip(play_tip)
                .disabled(!has_selection || range_blocked)
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.play_subtitle_selection(window, cx);
                })),
        )
        .child(
            btn::icon(
                "se-selection-quality",
                IconName::ListChecks,
                t(L::SE_QUALITY_TOGGLE),
            )
            .small()
            .w(px(24.))
            .h(px(24.))
            .tab_stop(true)
            .tooltip(t(L::SE_QUALITY_TOGGLE))
            .toggled(quality_open)
            .selected(quality_open)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.toggle_subtitle_quality(cx);
            })),
        );
    bar.into_any_element()
}

fn card_field(
    input: &Entity<gpui_kit::component::input::InputState>,
    label: &'static str,
    window: &Window,
    cx: &App,
) -> Div {
    let ink = ink(cx);
    let focused = input.read(cx).focus_handle(cx).is_focused(window);
    div()
        .flex_1()
        .min_w_0()
        .h(px(28.))
        .px(px(space::S2))
        .flex()
        .items_center()
        .rounded(px(radius::CONTROL))
        .border_1()
        .border_color(if focused { ink.accent } else { ink.control })
        .bg(ink.raised)
        .child(
            div().flex_1().min_w_0().child(
                Input::new(input)
                    .appearance(false)
                    .focus_bordered(false)
                    .small()
                    .px_0()
                    .aria_label(label),
            ),
        )
}

#[allow(clippy::too_many_arguments)]
fn find_card(
    app: &OneAsrApp,
    spec: CueColumnSpec,
    find_ctx: &FindRenderCtx,
    open: bool,
    mounted: bool,
    progress: f32,
    offset: Pixels,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Option<AnyElement> {
    let find = app.subtitle_find.as_ref()?;
    if !mounted {
        return None;
    }
    let ink = ink(cx);
    let total = find_ctx.total;
    let current = find_ctx.current_ix;
    let count_text = if find_ctx.query.is_empty() {
        String::new()
    } else if total == 0 {
        t(L::SE_FIND_NO_MATCH).to_owned()
    } else {
        format!("{} / {}", current + 1, total)
    };
    let replace = find.replace;
    let case_sensitive = find.case_sensitive;
    let selection_only = find.selection_only;
    let replacement_input = find.replacement.clone();
    let query_input = find.query.clone();
    let exiting = !open;
    let nav_disabled = total == 0 || exiting;
    let icon_btn = |id: &'static str, icon: IconName, label: &'static str| {
        btn::icon(id, icon, label)
            .small()
            .w(px(24.))
            .h(px(24.))
            .flex_shrink_0()
            .tooltip(label)
    };
    let _ = offset;
    let mut card = div()
        .id("se-find-card")
        .test_support()
        .relative()
        .flex_shrink_0()
        .w_full()
        .opacity(progress)
        .bg(ink.surface)
        .border_b_1()
        .border_color(ink.border)
        .pl(px(spec.pad_left))
        .pr(px(spec.pad_right))
        .py(px(space::S2))
        .flex()
        .flex_col()
        .gap(px(space::S2))
        .when(!exiting, |el| el.occlude())
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S1))
                .child(Icon::new(IconName::Search).xsmall().text_color(ink.faint))
                .child(card_field(
                    &find.query,
                    t(L::SE_FIND_PLACEHOLDER),
                    window,
                    cx,
                ))
                .when(!count_text.is_empty(), |row| {
                    row.child(
                        div()
                            .id("se-find-count")
                            .test_support()
                            .aria_label(count_text.clone())
                            .flex_shrink_0()
                            .px(px(space::S1))
                            .text_size(px(fs::META))
                            .font_features(crate::design::tabular())
                            .text_color(if total == 0 { ink.danger } else { ink.muted })
                            .child(count_text),
                    )
                })
                .child(
                    icon_btn("se-find-prev", IconName::ChevronUp, t(L::SE_FIND_PREV))
                        .disabled(nav_disabled)
                        .when(!exiting, |el| {
                            el.on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.navigate_subtitle_find(true, window, cx);
                            }))
                        }),
                )
                .child(
                    icon_btn("se-find-next", IconName::ChevronDown, t(L::SE_FIND_NEXT))
                        .disabled(nav_disabled)
                        .when(!exiting, |el| {
                            el.on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.navigate_subtitle_find(false, window, cx);
                            }))
                        }),
                )
                .child(
                    icon_btn("se-find-close", IconName::Close, t(L::SE_FIND_CLOSE)).when(
                        !exiting,
                        |el| {
                            el.on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.close_subtitle_find(window, cx);
                            }))
                        },
                    ),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S1))
                .flex_wrap()
                .child(
                    btn::icon(
                        "se-find-case",
                        IconName::CaseSensitive,
                        t(L::TR_CASE_SENSITIVE),
                    )
                    .small()
                    .w(px(24.))
                    .h(px(24.))
                    .tooltip(t(L::TR_CASE_SENSITIVE))
                    .toggled(case_sensitive)
                    .selected(case_sensitive)
                    .when(!exiting, |el| {
                        el.on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            if let Some(find) = this.subtitle_find.as_mut() {
                                find.case_sensitive = !find.case_sensitive;
                                find.current = 0;
                            }
                            this.locate_subtitle_find_first(window, cx);
                        }))
                    }),
                )
                .child(
                    btn::secondary("se-find-selection-only")
                        .small()
                        .label(t(L::SE_FIND_SELECTION_ONLY))
                        .toggled(selection_only)
                        .selected(selection_only)
                        .when(!exiting, |el| {
                            el.on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                if let Some(find) = this.subtitle_find.as_mut() {
                                    find.selection_only = !find.selection_only;
                                    find.current = 0;
                                }
                                this.locate_subtitle_find_first(window, cx);
                            }))
                        }),
                )
                .child(
                    btn::secondary("se-find-replace-toggle")
                        .small()
                        .label(t(L::SE_FIND_REPLACE_TOGGLE))
                        .toggled(replace)
                        .selected(replace)
                        .tab_stop(true)
                        .when(!exiting, |el| {
                            el.on_click(cx.listener({
                                let replacement_input = replacement_input.clone();
                                let query_input = query_input.clone();
                                move |this, _: &ClickEvent, window, cx| {
                                    let open_replace =
                                        if let Some(find) = this.subtitle_find.as_mut() {
                                            find.replace = !find.replace;
                                            find.replace
                                        } else {
                                            return;
                                        };
                                    cx.notify();
                                    if open_replace {
                                        replacement_input
                                            .read(cx)
                                            .focus_handle(cx)
                                            .focus(window, cx);
                                    } else {
                                        query_input.read(cx).focus_handle(cx).focus(window, cx);
                                    }
                                }
                            }))
                        }),
                ),
        )
        .when(replace, |card| {
            card.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(space::S1))
                    .child(card_field(
                        &find.replacement,
                        t(L::SE_REPLACE_PLACEHOLDER),
                        window,
                        cx,
                    ))
                    .child(
                        btn::secondary("se-find-replace-one")
                            .small()
                            .label(t(L::SE_FIND_REPLACE_ONE))
                            .disabled(exiting)
                            .when(!exiting, |el| {
                                el.on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.replace_subtitle_matches(false, window, cx);
                                }))
                            }),
                    )
                    .child(
                        btn::secondary("se-find-replace-all")
                            .small()
                            .label(t(L::SE_FIND_REPLACE_ALL))
                            .disabled(exiting)
                            .when(!exiting, |el| {
                                el.on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.replace_subtitle_matches(true, window, cx);
                                }))
                            }),
                    ),
            )
        });
    let _ = &mut card;
    Some(card.into_any_element())
}

fn offset_card(
    app: &OneAsrApp,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Option<AnyElement> {
    let input = app.subtitle_offset_input.as_ref()?;
    let open = app.subtitle_offset_open;
    let (mounted, progress, offset) = overlay_slide("se-offset-presence", open, window, cx);
    if !mounted {
        return None;
    }
    let ink = ink(cx);
    let exiting = !open;
    Some(
        div()
            .id("se-offset-card")
            .test_support()
            .absolute()
            .opacity(progress)
            .top(px(space::S2) + offset)
            .right(px(space::S3))
            .w(px(300.))
            .max_w_full()
            .bg(ink.surface)
            .border_1()
            .border_color(ink.border)
            .rounded(px(radius::CARD))
            .shadow_md()
            .p(px(space::S3))
            .flex()
            .flex_col()
            .gap(px(space::S2))
            .when(!exiting, |el| el.occlude())
            .child(
                div()
                    .text_size(px(fs::META))
                    .font_weight(FontWeight(600.0))
                    .text_color(ink.fg)
                    .child(t(L::SE_OFFSET_TITLE)),
            )
            .child(
                div()
                    .text_size(px(fs::META))
                    .text_color(ink.muted)
                    .child(t(L::SE_OFFSET_HINT)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::S1))
                    .child(card_field(input, t(L::SE_OFFSET_PLACEHOLDER), window, cx))
                    .child(
                        btn::ghost("se-offset-minus")
                            .small()
                            .label("-100 ms")
                            .accessibility_label(t(L::SE_SHIFT_EARLIER))
                            .tooltip(t(L::SE_SHIFT_EARLIER))
                            .tab_stop(true)
                            .disabled(exiting)
                            .when(!exiting, |el| {
                                el.on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.step_subtitle_offset_input(-100, window, cx);
                                }))
                            }),
                    )
                    .child(
                        btn::ghost("se-offset-plus")
                            .small()
                            .label("+100 ms")
                            .accessibility_label(t(L::SE_SHIFT_LATER))
                            .tooltip(t(L::SE_SHIFT_LATER))
                            .tab_stop(true)
                            .disabled(exiting)
                            .when(!exiting, |el| {
                                el.on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.step_subtitle_offset_input(100, window, cx);
                                }))
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(space::S1))
                    .child(
                        btn::ghost("se-offset-cancel")
                            .small()
                            .label(t(L::SE_LOCAL_CANCEL))
                            .tab_stop(true)
                            .when(!exiting, |el| {
                                el.on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.pick_offset_panel(false, window, cx);
                                }))
                            }),
                    )
                    .child(
                        btn::primary("se-offset-apply")
                            .small()
                            .label(t(L::SE_OFFSET_APPLY))
                            .tab_stop(true)
                            .disabled(exiting)
                            .when(!exiting, |el| {
                                el.on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.apply_subtitle_offset_input(window, cx);
                                }))
                            }),
                    ),
            )
            .into_any_element(),
    )
}

fn quality_kind_label(kind: QualityIssueKind) -> &'static str {
    match kind {
        QualityIssueKind::EmptyText => t(L::SE_QUALITY_EMPTY_TEXT),
        QualityIssueKind::TimeOrder => t(L::SE_QUALITY_TIME_ORDER),
        QualityIssueKind::TooShort => t(L::SE_QUALITY_TOO_SHORT),
        QualityIssueKind::Overlap => t(L::SE_QUALITY_OVERLAP),
        QualityIssueKind::TooLong => t(L::SE_QUALITY_TOO_LONG),
        QualityIssueKind::FastReading => t(L::SE_QUALITY_FAST_READING),
    }
}

fn quality_panel(
    app: &OneAsrApp,
    issues: &IssueRows,
    count: usize,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let current = app.subtitle_state().and_then(|state| state.selected);
    let prev = issues
        .keys()
        .rev()
        .find(|&&ix| current.is_none_or(|cur| ix < cur))
        .or_else(|| issues.keys().next_back())
        .copied();
    let next = issues
        .keys()
        .find(|&&ix| current.is_none_or(|cur| ix > cur))
        .or_else(|| issues.keys().next())
        .copied();
    let mut bar = div()
        .id("se-quality-panel")
        .test_support()
        .w_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .px(px(space::S3))
        .h(px(38.))
        .gap(px(space::S2))
        .bg(ink.surface)
        .border_b_1()
        .border_color(ink.border)
        .text_size(px(fs::META))
        .text_color(ink.fg)
        .child(
            div()
                .font_weight(FontWeight(600.))
                .child(t(L::SE_QUALITY_TITLE)),
        )
        .child(
            div()
                .id("se-quality-count")
                .test_support()
                .flex_1()
                .text_color(if count == 0 { ink.accent_fg } else { ink.warn })
                .child(if count == 0 {
                    t(L::SE_QUALITY_CLEAN).to_owned()
                } else {
                    i18n::se_quality_count(count, app.ui_lang())
                }),
        );
    for (id, icon, label, target) in [
        (
            "se-quality-prev",
            IconName::ChevronUp,
            L::SE_ISSUE_PREV,
            prev,
        ),
        (
            "se-quality-next",
            IconName::ChevronDown,
            L::SE_ISSUE_NEXT,
            next,
        ),
    ] {
        if let Some(ix) = target {
            bar = bar.child(toolbar_icon(id, icon, t(label)).on_click(cx.listener(
                move |this, _: &ClickEvent, window, cx| this.jump_to_subtitle_issue(ix, window, cx),
            )));
        }
    }
    bar.child(
        toolbar_icon("se-quality-close", IconName::Close, t(L::SE_FIND_CLOSE))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_subtitle_quality(cx))),
    )
    .into_any_element()
}

fn review_section(
    cues: &[oneasr_core::Cue],
    start: usize,
    after: bool,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let id = if after {
        "se-review-after"
    } else {
        "se-review-before"
    };
    let mut section = div()
        .id(id)
        .test_support()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .gap(px(space::S1))
        .p(px(space::S3))
        .rounded(px(radius::CARD))
        .bg(if after {
            ink.accent.alpha(0.07)
        } else {
            ink.raised
        })
        .child(
            div()
                .text_size(px(fs::META))
                .font_weight(FontWeight(600.))
                .text_color(if after { ink.accent_fg } else { ink.muted })
                .child(t(if after {
                    L::SE_LOCAL_AFTER
                } else {
                    L::SE_LOCAL_BEFORE
                })),
        );
    for (n, cue) in cues.iter().enumerate() {
        let ms = cue.start_ms;
        let clock = |ms: u64| {
            format!(
                "{}.{:03}",
                crate::app::subtitle_style::format_clock(ms),
                ms % 1000
            )
        };
        let focus = window
            .use_keyed_state(
                ElementId::Name(format!("{id}-{n}-focus").into()),
                cx,
                |_, cx| cx.focus_handle(),
            )
            .read(cx)
            .clone()
            .tab_index(0)
            .tab_stop(true);
        section = section.child(
            div()
                .id(ElementId::Name(format!("{id}-{n}").into()))
                .test_support()
                .track_focus(&focus)
                .tab_index(0)
                .role(Role::Button)
                .aria_label(format!(
                    "#{}   {}",
                    start + n + 1,
                    cue.text.replace('\n', " ")
                ))
                .focus_visible(|d| d.bg(ink.accent_soft))
                .flex()
                .flex_col()
                .flex_shrink_0()
                .gap(px(space::S1))
                .py(px(space::S1))
                .hover(|d| d.bg(ink.hover))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.seek_to_cue_selection(ms as i64, window, cx)
                }))
                .child(
                    div()
                        .text_color(ink.muted)
                        .font_features(crate::design::tabular())
                        .text_size(px(fs::META))
                        .child(format!(
                            "#{}    {} – {}",
                            start + n + 1,
                            clock(ms),
                            clock(cue.end_ms)
                        )),
                )
                .child(
                    div()
                        .text_size(px(fs::BODY))
                        .text_color(ink.fg)
                        .child(cue.text.clone()),
                ),
        );
    }
    section.into_any_element()
}

fn review_panel(
    app: &OneAsrApp,
    preview: &crate::app::subtitle_edit::SubtitleLocalPreview,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let lang = app.ui_lang();
    let total = preview.changes.len();
    let Some((before, after)) = preview.changes.get(preview.current) else {
        return div().into_any_element();
    };
    let original = &preview.original[before.clone()];
    let suggested = &preview.new_cues[after.clone()];
    let kind = match original.len().cmp(&suggested.len()) {
        std::cmp::Ordering::Greater => L::SE_REVIEW_MERGE,
        std::cmp::Ordering::Less => L::SE_REVIEW_SPLIT,
        _ if original
            .iter()
            .zip(suggested)
            .all(|(a, b)| a.text == b.text) =>
        {
            L::SE_REVIEW_TIME
        }
        _ => L::SE_REVIEW_ADJUST,
    };
    let mut nav = div()
        .flex()
        .items_center()
        .flex_shrink_0()
        .gap(px(space::S2))
        .text_size(px(fs::META))
        .child(div().flex_1().text_color(ink.accent_fg).child(t(kind)))
        .child(
            div()
                .text_color(ink.muted)
                .font_features(crate::design::tabular())
                .child(format!("{} / {total}", preview.current + 1)),
        );
    for (id, icon, label, forward) in [
        (
            "se-review-prev",
            IconName::ChevronUp,
            L::SE_REVIEW_PREV,
            false,
        ),
        (
            "se-review-next",
            IconName::ChevronDown,
            L::SE_REVIEW_NEXT,
            true,
        ),
    ] {
        nav = nav.child(
            toolbar_icon(id, icon, t(label))
                .disabled(total < 2)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    if let Some(p) = this.subtitle_local_preview.as_mut() {
                        let len = p.changes.len();
                        p.current = (p.current + if forward { 1 } else { len - 1 }) % len;
                        let (a, b) = &p.changes[p.current];
                        if let Some(ms) = p.original[a.clone()]
                            .first()
                            .or_else(|| p.new_cues[b.clone()].first())
                            .map(|c| c.start_ms)
                        {
                            this.seek_to_cue_selection(ms as i64, window, cx);
                        }
                        cx.notify();
                    }
                })),
        );
    }
    div()
        .id("se-local-preview")
        .test_support()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .bg(ink.surface)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_shrink_0()
                .px(px(space::S3))
                .py(px(space::S2))
                .gap(px(space::S1))
                .border_b_1()
                .border_color(ink.border)
                .child(
                    div()
                        .text_size(px(fs::BODY))
                        .font_weight(FontWeight(600.))
                        .text_color(ink.fg)
                        .child(format!(
                            "{} · {}",
                            preview.kind.label(),
                            t(L::SE_LOCAL_PREVIEW)
                        )),
                )
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .child(format!(
                            "#{}–#{}    {} → {}",
                            preview.range.0 + 1,
                            preview.range.1 + 1,
                            i18n::se_local_cues(preview.original.len(), lang),
                            i18n::se_local_cues(preview.new_cues.len(), lang)
                        )),
                )
                .when(preview.timing_at_risk, |header| {
                    header.child(
                        div()
                            .id("se-review-timing-warning")
                            .test_support()
                            .text_size(px(fs::META))
                            .text_color(ink.warn)
                            .child(t(L::SE_REVIEW_TIMING_WARNING)),
                    )
                })
                .child(nav),
        )
        .child(
            div()
                .id(ElementId::Name(
                    format!("se-review-scroll-{}-{}", preview.doc_id, preview.current).into(),
                ))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(space::S3))
                        .p(px(space::S3))
                        .child(review_section(
                            original,
                            preview.range.0 + before.start,
                            false,
                            window,
                            cx,
                        ))
                        .child(review_section(
                            suggested,
                            preview.range.0 + after.start,
                            true,
                            window,
                            cx,
                        )),
                ),
        )
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(space::S2))
                .p(px(space::S2))
                .border_t_1()
                .border_color(ink.border)
                .child(
                    btn::ghost("se-local-cancel")
                        .small()
                        .label(t(L::SE_LOCAL_CANCEL))
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.cancel_subtitle_local(cx);
                            this.subtitle_focus.focus(window, cx);
                        })),
                )
                .child(
                    btn::primary("se-local-apply")
                        .small()
                        .label(t(L::SE_LOCAL_APPLY))
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.confirm_subtitle_local(cx);
                            this.subtitle_focus.focus(window, cx);
                        })),
                ),
        )
        .into_any_element()
}

fn time_cell(ms: u64, tw: f32, color: gpui_kit::Hsla) -> Div {
    div()
        .w(px(tw))
        .flex_shrink_0()
        .text_size(px(fs::META))
        .text_color(color)
        .font_features(crate::design::tabular())
        .whitespace_nowrap()
        .child(oneasr_core::subtitle::finished::format_srt_timestamp(ms))
}

fn count_cell(ix: usize, count: usize, color: gpui_kit::Hsla) -> impl IntoElement {
    let label = count.to_string();
    div()
        .id(ElementId::Name(format!("cue-units-{ix}").into()))
        .test_support()
        .aria_label(label.clone())
        .w(px(COUNT_W))
        .flex_shrink_0()
        .flex()
        .justify_end()
        .text_size(px(fs::META))
        .text_color(color)
        .font_features(crate::design::tabular())
        .child(label)
}

/// 最近一条完成记录的行：整行可点直接打开（走原 `request_open_subtitle`），
/// 名字单行截断、时间靠右静默；状态只改底色（hover/focus），不改几何。
fn recent_row(
    ix: usize,
    request: SubtitleOpenRequest,
    name: String,
    created_at: String,
    ink: &crate::design::Ink,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    div()
        .id(ElementId::Name(format!("se-recent-{ix}").into()))
        .test_support()
        .w_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(px(space::S3))
        .px(px(space::S3))
        .py(px(space::S2))
        .rounded(px(radius::CONTROL))
        .role(Role::Button)
        .aria_label(name.clone())
        .accessibility_id(format!("se-recent-{ix}"))
        .tab_index(0)
        .focus_visible(|style| style.bg(ink.hover))
        .hover(|style| style.bg(ink.hover))
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.request_open_subtitle(request.clone(), window, cx);
        }))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(fs::BODY))
                .text_color(ink.fg)
                .child(name),
        )
        .child(
            div()
                .flex_shrink_0()
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .font_features(crate::design::tabular())
                .child(created_at),
        )
        .into_any_element()
}

fn empty_body(
    app: &OneAsrApp,
    ink: &crate::design::Ink,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    // 只读内存里的历史状态（启动载入 / 新完成前插），render 不做 IO。
    let recent = app.subtitle_recent_opens(cx);
    let mut column = div()
        .id(ElementId::Name("se-empty-enter".into()))
        .w_full()
        .max_w(px(360.0))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(space::S3))
        .child(
            btn::primary("se-empty-open")
                .icon(IconName::FolderOpen)
                .label(t(L::SE_IMPORT_SUBTITLES))
                .accessibility_label(t(L::SE_IMPORT_SUBTITLES))
                .tooltip(t(L::SE_IMPORT_HINT))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.pick_subtitle_open(cx);
                })),
        );
    if recent.is_empty() {
        column = column.child(
            div()
                .id("se-format-hint")
                .test_support()
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .child(t(L::SE_FORMAT_HINT)),
        );
    }
    for (ix, (request, name, created_at)) in recent.into_iter().enumerate() {
        column = column.child(recent_row(ix, request, name, created_at, ink, cx));
    }
    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .p(px(space::S4))
        .child(column.opacity(motion::enter_progress(
            "se-empty-enter",
            cx.theme().motion_tokens().duration_fast,
            window,
            cx,
        )))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{CueColumnSpec, cue_row_height, cue_text_width, karaoke_highlight_range};
    use crate::design::tokens::{size, space};
    use crate::ui::chrome::{expanded_sidebar_width, settled_sidebar_width};
    use crate::ui::subtitle_style::{CueListTier, PANEL_W, body_layout};
    use oneasr_core::i18n::UiLang;

    fn side(lang: UiLang) -> f32 {
        expanded_sidebar_width(lang)
    }

    #[test]
    fn karaoke_highlight_range_honors_style_toggle() {
        assert_eq!(karaoke_highlight_range(false, Some(0..4)), None);
        assert_eq!(karaoke_highlight_range(true, Some(0..4)), Some(0..4));
        assert_eq!(karaoke_highlight_range(true, None), None);
    }

    #[test]
    fn nav_labels_set_the_sidebar_the_layout_reads() {
        assert_eq!(side(UiLang::Zh), 124.0);
        assert_eq!(side(UiLang::En), 196.0);
        assert_eq!(size::SIDEBAR_COMPACT, 56.0);
        assert_eq!(settled_sidebar_width(1360.0, None, UiLang::En), 196.0);
        assert_eq!(settled_sidebar_width(1360.0, Some(true), UiLang::Zh), 56.0);
        assert_eq!(settled_sidebar_width(1024.0, None, UiLang::Zh), 56.0);
        assert_eq!(
            settled_sidebar_width(1024.0, Some(false), UiLang::En),
            196.0
        );
    }

    #[test]
    fn inspector_open_keeps_the_cue_list_at_1360_in_both_languages() {
        let zh = body_layout(1360.0, side(UiLang::Zh), true, false);
        let en = body_layout(1360.0, side(UiLang::En), true, false);
        for (name, layout) in [("zh", zh), ("en", en)] {
            assert!(layout.show_list, "{name}");
            assert!(layout.inspector_fixed && !layout.inspector_drawer, "{name}");
            assert!(
                (layout.preview_w - 350.0).abs() < 0.01,
                "{name} preview {}",
                layout.preview_w
            );
            assert!(layout.compact_transport);
            assert!(layout.compact_clock);
            assert!(layout.preview_w < super::subtitle_style::transport_min_px(false, false));
            let text = cue_text_width(&layout, 98.0);
            assert!(
                (text - 230.0).abs() < 0.01,
                "{name} text column {text}, expected 230"
            );
            assert!(text < layout.list_w && text < layout.content_w);
        }
        assert_eq!(zh.list_tier, CueListTier::Full);
        assert!((zh.list_w - 586.0).abs() < 0.01, "{}", zh.list_w);
        assert_eq!(en.list_tier, CueListTier::Compact);
        assert!((en.list_w - 514.0).abs() < 0.01, "{}", en.list_w);
        assert!((en.content_w - 1164.0).abs() < 0.01, "{}", en.content_w);
    }

    #[test]
    fn wide_1600_keeps_full_columns_and_the_full_transport() {
        let zh = body_layout(1600.0, side(UiLang::Zh), true, false);
        let en = body_layout(1600.0, side(UiLang::En), true, false);
        for (name, layout) in [("zh", zh), ("en", en)] {
            assert!(layout.show_list, "{name}");
            assert!(layout.inspector_fixed, "{name}");
            assert_eq!(layout.list_tier, CueListTier::Full, "{name}");
            assert!(!layout.compact_transport, "{name}");
            assert!(!layout.compact_clock, "{name}");
            let text = cue_text_width(&layout, 98.0);
            assert!(text >= 230.0 && text < layout.list_w, "{name} {text}");
        }
        assert!((en.preview_w - 446.0).abs() < 0.5, "en {}", en.preview_w);
        assert!(
            (zh.preview_w / zh.content_w - 0.33).abs() < 0.02,
            "zh {}",
            zh.preview_w
        );
    }

    #[test]
    fn below_1010_keeps_list_and_drawer_and_extreme_narrow_holds_360_324() {
        let layout = body_layout(1024.0, size::SIDEBAR_COMPACT, true, false);
        assert!(layout.show_list);
        assert!(layout.inspector_drawer && !layout.inspector_fixed);
        assert!(layout.list_w >= 360.0);
        assert!((layout.preview_w + layout.list_w - layout.content_w).abs() < 0.01);

        // 英文 880 强制展开侧栏（196）：内容 684，精简列表 360，预览最多 324。
        let extreme = body_layout(880.0, 196.0, true, false);
        assert!((extreme.content_w - 684.0).abs() < 0.01);
        assert!(extreme.show_list && extreme.inspector_drawer);
        assert!(extreme.preview_w <= 324.01, "preview {}", extreme.preview_w);
        assert!(
            (extreme.list_w - 360.0).abs() < 0.01,
            "list {}",
            extreme.list_w
        );
        assert_eq!(extreme.list_tier, CueListTier::Minimal);
        assert!(extreme.compact_transport);

        // 1010 边界恰好回到并排三栏；差一丝仍走预览侧抽屉且列表不减。
        let exact = body_layout(1010.0 + PANEL_W - PANEL_W, 0.0, true, false);
        assert!(!exact.inspector_drawer && exact.show_list && exact.inspector_fixed);
        assert!(exact.list_w >= 360.0 - 0.01 && exact.preview_w >= 350.0 - 0.01);
        let just_under = body_layout(1009.9, 0.0, true, false);
        assert!(just_under.inspector_drawer && just_under.show_list && just_under.list_w >= 360.0);

        // 抽屉关闭时 1010 以下列表同样在场。
        let closed = body_layout(880.0, 196.0, false, false);
        assert!(closed.show_list && closed.list_w >= 360.0);
    }

    #[test]
    fn minimal_column_spec_shares_one_fixed_model_for_360_floor() {
        let spec = CueColumnSpec::new(CueListTier::Minimal, 96.0);
        assert_eq!(spec.fixed_px(), 176.0);
        assert_eq!(spec.pad_left, space::S4);
        assert!(!spec.show_end_col() && !spec.show_count_col());
        assert_eq!(cue_row_height(1, CueListTier::Minimal), 52.0);
        assert_eq!(cue_row_height(2, CueListTier::Minimal), 74.0);
        assert_eq!(cue_row_height(1, CueListTier::Compact), 40.0);
        let extreme = body_layout(880.0, 196.0, true, false);
        assert!((cue_text_width(&extreme, 96.0) - 184.0).abs() < 0.01);
    }

    #[test]
    fn collapsed_sidebar_gives_the_reclaimed_width_to_preview_and_list() {
        for lang in [UiLang::Zh, UiLang::En] {
            let expanded = side(lang);
            let open = body_layout(1360.0, expanded, true, false);
            let shut = body_layout(1360.0, size::SIDEBAR_COMPACT, true, false);
            let gained = (shut.preview_w + shut.list_w) - (open.preview_w + open.list_w);
            assert!(
                (gained - (expanded - size::SIDEBAR_COMPACT)).abs() < 0.6,
                "{lang:?} gained {gained}"
            );
            assert!(shut.show_list && shut.inspector_fixed, "{lang:?}");
        }
        let en = body_layout(1360.0, size::SIDEBAR_COMPACT, true, false);
        assert_eq!(en.list_tier, CueListTier::Full);
        assert!(en.list_w > 580.0);
    }

    #[test]
    fn cue_text_width_shrinks_with_the_inspector_and_stays_inside_the_list() {
        for (lang, sidebar) in [(UiLang::Zh, 124.0), (UiLang::En, 196.0)] {
            let closed = body_layout(1360.0, sidebar, false, false);
            let open = body_layout(1360.0, sidebar, true, false);
            let closed_text = cue_text_width(&closed, 98.0);
            let open_text = cue_text_width(&open, 98.0);
            assert!(open_text < closed_text, "{lang:?}");
            assert!(closed_text < closed.list_w);
            assert!(open_text < open.list_w);
            assert!(open_text < open.content_w);
            assert!(closed_text < 1360.0 && open_text < 1360.0);
        }
    }

    #[test]
    fn fullscreen_inspector_stays_fixed_on_a_narrow_window() {
        let layout = body_layout(1024.0, size::SIDEBAR_COMPACT, true, true);
        assert!(layout.inspector_fixed);
        assert!(!layout.show_list);
        assert!(!layout.inspector_drawer);
    }
}

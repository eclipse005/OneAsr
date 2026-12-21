use gpui_kit::component::ActiveTheme as _;
use std::ops::Range;
use std::rc::Rc;

use crate::ui::menu::{ContextMenuExt, DropdownMenuExt, OneAsrMenu, OneAsrMenuItem};
use gpui_kit::assets::IconName;
use gpui_kit::base::{Scrollbar, v_virtual_list};
use gpui_kit::component::input::{IndentInline, Input, OutdentInline, Textarea};
use gpui_kit::component::{Disableable, Selectable as _, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::app::subtitle_edit::SubtitleOpenRequest;
use crate::design::ink;
use crate::design::motion;
use crate::design::tokens::{fs, layout, radius, size, space};
use crate::i18n::{self, L, t};
use crate::ui::MenuHandler;
use crate::ui::btn;
use crate::ui::subtitle_style;

const NUM_W: f32 = 28.0;
const TIME_W: f32 = 98.0;
const TIME_W_COMPACT: f32 = 96.0;
// 英文表头 "Words"/"Chars" 在 META 字号下宽于 30px，给 48px 避免表头折行或裁切。
const COUNT_W: f32 = 48.0;
const CUE_ROW_H: f32 = 40.0;
const CUE_ROW_EXTRA_LINE_H: f32 = 22.0;

fn time_w(width: layout::Width) -> f32 {
    if matches!(width, layout::Width::Compact) {
        TIME_W_COMPACT
    } else {
        TIME_W
    }
}

fn dropdown_items(
    items: Vec<(String, MenuHandler)>,
    empty_label: &'static str,
) -> impl Fn(OneAsrMenu, &mut Window, &mut App) -> OneAsrMenu {
    move |menu, _, _| {
        let mut menu = menu;
        if items.is_empty() {
            return menu.item(OneAsrMenuItem::new(empty_label).disabled(true));
        }
        for (label, handler) in &items {
            let handler = handler.clone();
            menu = menu.item(
                OneAsrMenuItem::new(label.clone()).on_click(move |e, w, cx| (*handler)(e, w, cx)),
            );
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
        t(if style_dirty {
            L::SE_SAVE_AS_ASS_TIP
        } else {
            L::SE_SAVE_AS_TIP
        })
        .to_owned()
    } else {
        t(L::S_SAVE).to_owned()
    };
    let has_regen = state.is_some_and(|state| state.regen.is_some());
    let regen_tip = if has_regen {
        t(L::SE_REGENERATE_TIP).to_owned()
    } else {
        t(L::SE_NO_TIMELINE_TIP).to_owned()
    };

    let import_subtitles = btn::secondary("se-import-subtitles")
        .small()
        .icon(IconName::FolderOpen)
        .label(t(L::SE_IMPORT_SUBTITLES))
        .accessibility_label(t(L::SE_IMPORT_SUBTITLES))
        .tooltip(t(L::SE_IMPORT_HINT))
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            this.pick_subtitle_open(cx);
        }));

    let save_button = btn::secondary("se-save")
        .small()
        .icon(IconName::Save)
        .label(t(L::S_SAVE))
        .accessibility_label(t(L::S_SAVE))
        .tooltip(save_tip)
        .disabled(!can_save)
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.save_subtitle(cx)));

    let export_items: Vec<(String, MenuHandler)> = [
        (
            t(L::SE_EXPORT_SRT),
            oneasr_core::subtitle::finished::FinishedFormat::Srt,
        ),
        (
            t(L::SE_EXPORT_VTT),
            oneasr_core::subtitle::finished::FinishedFormat::Vtt,
        ),
        (
            t(L::SE_EXPORT_ASS),
            oneasr_core::subtitle::finished::FinishedFormat::Ass,
        ),
    ]
    .into_iter()
    .map(|(label, format)| {
        let handler: MenuHandler =
            Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.pick_subtitle_export(format, cx)
            }));
        (label.to_owned(), handler)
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
                    .label(t(L::UNDO))
                    .accessibility_label(t(L::UNDO))
                    .tooltip(t(L::UNDO))
                    .disabled(!can_undo)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.subtitle_undo(cx))),
            )
            .child(
                btn::ghost("se-redo")
                    .small()
                    .label(t(L::SE_REDO))
                    .accessibility_label(t(L::SE_REDO))
                    .tooltip(t(L::SE_REDO))
                    .disabled(!can_redo)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.subtitle_redo(cx))),
            )
            .child(save_button)
            .child(
                btn::secondary("se-save-as")
                    .small()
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
    let Some(state) = app.subtitle_state() else {
        // 空文档不挂检查器，预览宽度跟「检查器关闭」同一条规则，避免再写一个 0.44。
        let layout = subtitle_style::settled_body_layout(app, window, false);
        return div()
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
                    .child(empty_body(app, &ink, window, cx)),
            )
            .child(super::subtitle_tracks::tracks(app, window, cx))
            .into_any_element();
    };
    let layout = subtitle_style::editor_body_layout(app, window);

    let title = state.title.clone();
    let kind_label = state.source_kind_label().to_owned();
    let cue_summary =
        i18n::se_cue_summary(state.doc.len(), state.total_units(), state.is_char_based());
    let doc_meta = format!("{kind_label} · {cue_summary}");
    let char_based = state.is_char_based();
    // dirty 含未回车的活动编辑输入（app.subtitle_dirty）。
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
    let item_sizes: Rc<Vec<Size<Pixels>>> = Rc::new(
        state
            .doc
            .cues()
            .iter()
            .map(|cue| {
                // 编辑态与展示态同口径按原文折行算高，多行条目不缩行。
                let lines = wrapped_line_count(&cue.text, cue_text_width_px(app, window, tw));
                size(px(0.0), px(cue_row_height(lines)))
            })
            .collect(),
    );

    let toolbar = div()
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
        .child(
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
                ),
        )
        .when(edit_hint_sample.should_render(), |this| {
            this.child(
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
                    .opacity(edit_hint_sample.progress)
                    .child(t(L::SE_EDITING_HINT)),
            )
        })
        .when(dirty_sample.should_render(), |this| {
            this.child(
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
                    .opacity(dirty_sample.progress)
                    .child(t(L::TR_UNSAVED)),
            )
        })
        .child(
            btn::ghost("se-close-subtitle")
                .small()
                .icon(IconName::Close)
                .label(t(L::SE_CLOSE_SUBTITLE))
                .accessibility_label(t(L::SE_CLOSE_SUBTITLE))
                .tooltip(t(L::SE_CLOSE_SUBTITLE))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.request_close_subtitle(window, cx);
                })),
        )
        .child(
            btn::secondary("se-style-toggle")
                .when(!app.style_state().inspector_open, |b| {
                    b.bg(ink.surface).border_color(ink.control)
                })
                .small()
                .icon(IconName::SlidersHorizontal)
                .label(t(L::SE_STYLE_TOGGLE))
                .accessibility_label(t(L::SE_STYLE_TOGGLE))
                .tooltip(t(L::SE_STYLE_TOGGLE))
                .selected(app.style_state().inspector_open)
                .toggled(app.style_state().inspector_open)
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.toggle_style_inspector(window, cx);
                })),
        )
        .child(div().flex_shrink_0().w(px(1.0)).h(px(16.0)).bg(ink.control))
        .child(
            btn::secondary("se-add-cue")
                .bg(ink.surface)
                .border_color(ink.control)
                .small()
                .icon(IconName::Plus)
                .label(t(L::SE_ADD_CUE))
                .accessibility_label(t(L::SE_ADD_CUE))
                .tooltip(t(L::SE_ADD_CUE))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.subtitle_add_cue(window, cx);
                })),
        )
        .child(cue_op_button(
            btn::danger_ghost("se-delete-cue"),
            t(L::SE_DELETE_CUE),
            IconName::Trash,
            selected.is_none(),
            cx,
            |this, cx| this.subtitle_delete_cue(cx),
        ))
        .child(cue_op_button(
            btn::ghost("se-split-cue"),
            t(L::SE_SPLIT_CUE),
            IconName::Scissors,
            selected.is_none(),
            cx,
            |this, cx| this.subtitle_split_cue(cx),
        ))
        .child(cue_op_button(
            btn::ghost("se-merge-cue"),
            t(L::SE_MERGE_CUE),
            IconName::Merge,
            selected.is_none() || selected.is_some_and(|ix| ix + 1 >= state.doc.len()),
            cx,
            |this, cx| this.subtitle_merge_cue(cx),
        ));

    let list_area: AnyElement = if state.doc.is_empty() {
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
    } else {
        div()
            .id("subtitle-list-wrap")
            .test_support()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .child(header_row(&ink, tw, char_based, layout.compact_list))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_col()
                    .child(
                        v_virtual_list(cx.entity(), "subtitle-cues", item_sizes, {
                            move |app, range, window, cx| {
                                let mut rows = Vec::with_capacity(range.len());
                                for ix in range {
                                    rows.push(cue_row(app, ix, tw, window, cx));
                                }
                                rows
                            }
                        })
                        .track_scroll(&app.subtitle_scroll)
                        .bg(ink.surface),
                    )
                    .child(Scrollbar::vertical(&app.subtitle_scroll)),
            )
            .into_any_element()
    };

    let inspector_open = app.style_state().inspector_open;
    let (inspector_visible, inspector_opacity) =
        subtitle_style::inspector_presence(app, window, cx);
    let body_row = div()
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
                .child(subtitle_style::preview(app, layout, window, cx)),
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
            let panel = subtitle_style::inspector(
                app,
                window,
                cx,
                if inspector_open {
                    layout.inspector_fixed
                } else {
                    true
                },
                inspector_opacity,
            );
            if inspector_open {
                row.child(panel)
            } else {
                row.child(div().absolute().right_0().top_0().bottom_0().child(panel))
            }
        });
    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .track_focus(&app.subtitle_focus)
        .key_context("SubtitleEdit")
        .child(toolbar)
        .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
            // Esc 优先：拖拽中放弃预览，文档与撤销栈丝毫不动。
            if ev.keystroke.key.eq_ignore_ascii_case("escape")
                && this.style_state().timeline.cue_drag.is_some()
            {
                this.cancel_cue_drag(cx);
                cx.stop_propagation();
                return;
            }
            if this.subtitle_text_input_focused(window, cx) {
                return;
            }
            // 播放键在捕获阶段处理，避免空格同时激活子按钮。
            if this.handle_player_key(&ev.keystroke, window, cx) {
                cx.stop_propagation();
                return;
            }
            let m = &ev.keystroke.modifiers;
            let list_focused = this.subtitle_focus.is_focused(window);
            if m.control
                || m.alt
                || m.platform
                || m.shift
                || (!list_focused && this.style_state().inspector_open)
            {
                return;
            }
            match ev.keystroke.key.as_str() {
                "enter" | "f2" if list_focused => {
                    if let Some(ix) = this.subtitle_state().and_then(|state| state.selected) {
                        this.begin_subtitle_edit(ix, window, cx);
                    }
                }
                "up" | "down" if list_focused => {
                    let delta = if ev.keystroke.key == "down" { 1 } else { -1 };
                    this.move_subtitle_selection(delta, cx);
                    if let Some(ms) = this
                        .subtitle_state()
                        .and_then(|s| s.selected.and_then(|ix| s.doc.get(ix)).map(|c| c.start_ms))
                    {
                        this.seek_to_ms(ms as i64, window, cx);
                    }
                }
                "delete" if list_focused => this.subtitle_delete_cue(cx),
                "[" => {
                    this.subtitle_align_cue_edge_to_playhead(true, cx);
                }
                "]" => {
                    this.subtitle_align_cue_edge_to_playhead(false, cx);
                }
                "s" | "S" => {
                    this.subtitle_split_at_playhead(cx);
                }
                _ => return,
            }
            cx.stop_propagation();
        }))
        .child(body_row)
        .child(super::subtitle_tracks::tracks(app, window, cx))
        .into_any_element()
}

fn cue_op_button(
    button: btn::OneAsrButton,
    label: &'static str,
    icon: IconName,
    disabled: bool,
    cx: &mut Context<OneAsrApp>,
    on_click: impl Fn(&mut OneAsrApp, &mut Context<OneAsrApp>) + 'static,
) -> AnyElement {
    button
        .small()
        .icon(icon)
        .label(label)
        .accessibility_label(label)
        .tooltip(if disabled { t(L::SE_NO_CUE) } else { label })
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
    (layout.list_w - list_column_fixed_px(layout.compact_list, tw)).max(40.0)
}

/// 与 `header_row` / `cue_row` 的 padding、间距、列宽同一套数。
/// 紧凑形态收起字数/词数列，并把列间距从 S3 收到 S2。
pub(crate) fn list_column_fixed_px(compact: bool, tw: f32) -> f32 {
    let gap = if compact { space::S2 } else { space::S3 };
    let gaps = if compact { 3.0 } else { 4.0 };
    let count = if compact { 0.0 } else { COUNT_W };
    space::S4 + NUM_W + tw * 2.0 + count + size::SCROLLBAR_GUTTER + space::S1 + gap * gaps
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

fn cue_row_height(lines: usize) -> f32 {
    CUE_ROW_H + (lines.saturating_sub(1) as f32) * CUE_ROW_EXTRA_LINE_H
}

fn header_row(ink: &crate::design::Ink, tw: f32, char_based: bool, compact: bool) -> AnyElement {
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
        .gap(px(if compact { space::S2 } else { space::S3 }))
        .pl(px(space::S4))
        .pr(px(size::SCROLLBAR_GUTTER + space::S1))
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
                .w(px(tw))
                .flex_shrink_0()
                .whitespace_nowrap()
                .child(t(L::SE_COL_START)),
        )
        .child(
            div()
                .w(px(tw))
                .flex_shrink_0()
                .whitespace_nowrap()
                .child(t(L::SE_COL_END)),
        )
        .child(div().flex_1().min_w_0().child(t(L::TR_COL_TEXT)))
        .when(!compact, |row| {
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

fn cue_row(
    app: &OneAsrApp,
    ix: usize,
    tw: f32,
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
    let selected = state.selected == Some(ix);
    let now = app.style_state().position_ms;
    let active = cue.start_ms <= now && now < cue.end_ms;
    // 只有带真实卡拉OK计时的条目才有逐字高亮；普通条目只靠行底色示意播放行，
    // 绝不按字数估算进度。已唱与当前词同色、只文字变色（不加粗、词不设
    // 背景——移动小色块即原来的当前词底色）。
    let highlights: Vec<(Range<usize>, HighlightStyle)> = karaoke_highlight_range(
        app.effective_style().karaoke_enabled,
        state.highlight_range(&cue, now),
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
    let editing = app
        .subtitle_edit
        .as_ref()
        .filter(|(at, _, _, _)| *at == ix)
        .map(|(_, start, end, text)| (start.clone(), end.clone(), text.clone()));
    let compact = subtitle_style::editor_body_layout(app, window).compact_list;
    let height = cue_row_height(wrapped_line_count(
        &cue.text,
        cue_text_width_px(app, window, tw),
    ));

    // 播放中、选中、两者同时：填充、描边和序号各不相同，且都不用左侧色条。
    // 描边绝对定位，行高不跟着状态跳。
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
    let mut row = div()
        .id(ElementId::Name(format!("cue-{ix}").into()))
        .test_support()
        .relative()
        .w_full()
        .h(px(height))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(px(if compact { space::S2 } else { space::S3 }))
        .pl(px(space::S4))
        .pr(px(size::SCROLLBAR_GUTTER + space::S1))
        .border_b_1()
        .border_color(ink.border)
        .bg(bg)
        .when(chrome.leading_bar_px > 0.0, |el| {
            el.child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .bottom_0()
                    .w(px(chrome.leading_bar_px))
                    .bg(ink.accent),
            )
        })
        .child(
            div()
                .w(px(NUM_W))
                .flex_shrink_0()
                .text_size(px(fs::META))
                .text_color(index_color)
                .when(chrome.index_bold, |el| el.font_weight(FontWeight(600.0)))
                .font_features(crate::design::tabular())
                .whitespace_nowrap()
                .child(format!("{}", ix + 1)),
        );

    if let Some((start_state, end_state, text_state)) = editing {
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
        let time_input = |index, state: &Entity<gpui_kit::component::input::InputState>| {
            field(index)
                .w(px(tw))
                .flex_shrink_0()
                .px(px(space::S1))
                .child(
                    Input::new(state)
                        .px(px(0.))
                        .text_size(px(fs::META))
                        .appearance(false)
                        .focus_bordered(false)
                        .h(px(28.0)),
                )
        };
        row = row
            .child(time_input(0, &start_state))
            .child(time_input(1, &end_state))
            .child(
                field(2).flex_1().min_w_0().child(
                    Textarea::new(&text_state)
                        .small()
                        .text_size(px(fs::BODY))
                        .pt(px(2.0))
                        .appearance(false)
                        .bordered(false)
                        .h(px((height - 12.0).max(28.0))),
                ),
            )
            .when(!compact, |row| row.child(count_cell(ix, units, ink.muted)))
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
                let key = &ev.keystroke;
                if key.key.eq_ignore_ascii_case("escape") {
                    cx.stop_propagation();
                    this.cancel_subtitle_edit(cx);
                    this.subtitle_focus.focus(window, cx);
                } else if key.key == "tab"
                    && !key.modifiers.control
                    && !key.modifiers.platform
                    && !key.modifiers.alt
                {
                    cycle_edit_field(this, key.modifiers.shift, window, cx);
                }
            }));
        return row.into_any_element();
    }

    let aria_label = format!("{} · {}", cue.text.replace('\n', " "), t(L::SE_EDIT_TIP));
    // 只有当前选中行（没有选中时第一条）进 Tab 序。每行都是 Tab 站会把焦点困在列表里。
    // 句柄按条目下标保留：元素上的 tab_index 建的是测试看不见的隐式句柄。
    let primary_tab = selected || (state.selected.is_none() && ix == 0);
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
    row = row
        .track_focus(&focus)
        .role(Role::Button)
        .aria_label(aria_label)
        .accessibility_id(format!("cue-{ix}"))
        .aria_selected(selected)
        .tab_index(0)
        .tab_stop(primary_tab)
        .focus_visible(|style| style.border_color(ink.accent))
        .when(!active && !selected, |el| {
            el.hover(|style| style.bg(ink.hover))
        })
        .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
            match ev.keystroke.key.as_str() {
                "enter" | "f2" => this.begin_subtitle_edit(ix, window, cx),
                "delete" => {
                    this.select_subtitle_cue(ix, cx);
                    this.subtitle_delete_cue(cx);
                }
                // 行自己拿到焦点时，上下键仍要换条，然后把焦点交回列表。
                // 下一记方向键走列表的捕获处理，不必每行都停在 Tab 序里。
                "up" | "down" => {
                    if ev.keystroke.modifiers.modified() {
                        return;
                    }
                    let delta = if ev.keystroke.key == "down" { 1 } else { -1 };
                    this.move_subtitle_selection(delta, cx);
                    if let Some(ms) = this.subtitle_state().and_then(|s| {
                        s.selected
                            .and_then(|index| s.doc.get(index))
                            .map(|cue| cue.start_ms)
                    }) {
                        this.seek_to_ms(ms as i64, window, cx);
                    }
                    this.subtitle_focus.focus(window, cx);
                }
                _ => return,
            }
            cx.stop_propagation();
        }))
        .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
            if matches!(ev,ClickEvent::Keyboard(k) if k.button==KeyboardButton::Space)
                || !this.commit_and_focus_subtitles(window, cx)
            {
                return;
            }
            this.select_subtitle_cue(ix, cx);
            this.seek_to_ms(cue.start_ms as i64, window, cx);
            if ev.click_count() >= 2 {
                this.begin_subtitle_edit(ix, window, cx);
            }
        }))
        .when(
            chrome.border == crate::ui::policy::CueBorder::Accent,
            |this| {
                this.child(
                    div()
                        .absolute()
                        .inset_0()
                        .border_1()
                        .border_color(ink.accent),
                )
            },
        )
        .child(time_cell(cue.start_ms, tw, ink.muted))
        .child(time_cell(cue.end_ms, tw, ink.muted))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(fs::BODY))
                .text_color(ink.fg)
                .overflow_hidden()
                .child(StyledText::new(cue.text.clone()).with_highlights(highlights)),
        )
        .when(!compact, |row| row.child(count_cell(ix, units, ink.muted)));

    let edit_at = ix;
    let edit_handler: MenuHandler =
        Rc::new(cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.begin_subtitle_edit(edit_at, window, cx)
        }));
    let split_at = ix;
    let split_handler: MenuHandler = Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
        this.select_subtitle_cue(split_at, cx);
        this.subtitle_split_cue(cx);
    }));
    let merge_at = ix;
    let merge_handler: MenuHandler = Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
        this.select_subtitle_cue(merge_at, cx);
        this.subtitle_merge_cue(cx);
    }));
    let align_handler = |start| -> MenuHandler {
        Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.select_subtitle_cue(ix, cx);
            this.subtitle_align_cue_edge_to_playhead(start, cx);
        }))
    };
    let align_start = align_handler(true);
    let align_end = align_handler(false);
    let delete_at = ix;
    let delete_handler: MenuHandler = Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
        this.select_subtitle_cue(delete_at, cx);
        this.subtitle_delete_cue(cx);
    }));
    let has_next = state.doc.get(ix + 1).is_some();
    row.context_menu(move |menu, _, _| {
        let edit = edit_handler.clone();
        let split = split_handler.clone();
        let merge = merge_handler.clone();
        let delete = delete_handler.clone();
        let start = align_start.clone();
        let end = align_end.clone();
        menu.item(
            OneAsrMenuItem::new(t(L::TR_EDIT_LINE))
                .icon(IconName::PenLine)
                .on_click(move |e, w, cx| (*edit)(e, w, cx)),
        )
        .item(
            OneAsrMenuItem::new(t(L::SE_SPLIT_CUE))
                .icon(IconName::Scissors)
                .on_click(move |e, w, cx| (*split)(e, w, cx)),
        )
        .item(
            OneAsrMenuItem::new(t(L::SE_MERGE_CUE))
                .icon(IconName::Merge)
                .disabled(!has_next)
                .on_click(move |e, w, cx| (*merge)(e, w, cx)),
        )
        .item(
            OneAsrMenuItem::new(t(L::SE_ALIGN_START))
                .icon(IconName::ArrowLeftToLine)
                .on_click(move |e, w, cx| (*start)(e, w, cx)),
        )
        .item(
            OneAsrMenuItem::new(t(L::SE_ALIGN_END))
                .icon(IconName::ArrowRightToLine)
                .on_click(move |e, w, cx| (*end)(e, w, cx)),
        )
        .item(OneAsrMenuItem::separator())
        .item(
            OneAsrMenuItem::new(t(L::SE_DELETE_CUE))
                .icon(IconName::Trash)
                .danger()
                .on_click(move |e, w, cx| (*delete)(e, w, cx)),
        )
    })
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
    use super::{cue_text_width, karaoke_highlight_range};
    use crate::design::tokens::size;
    use crate::ui::chrome::{expanded_sidebar_width, settled_sidebar_width};
    use crate::ui::subtitle_style::{self, body_layout};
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
        // 用户在窄窗里手动展开，落定宽度跟标签走，不按 1024 再收成图标轨。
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
            assert!(layout.inspector_fixed, "{name}");
            assert!(
                (layout.preview_w - 350.0).abs() < 0.01,
                "{name} preview {}",
                layout.preview_w
            );
            assert!(layout.compact_transport, "{name}");
            assert!(layout.compact_clock, "{name}");
            assert!(layout.preview_w < subtitle_style::transport_min_px(false, false));
            let text = cue_text_width(&layout, 98.0);
            assert!(
                (text - 230.0).abs() < 0.01,
                "{name} text column {text}, expected 230"
            );
            assert!(
                text < layout.list_w,
                "{name} text {text} list {}",
                layout.list_w
            );
            assert!(text < layout.content_w);
        }
        assert!(!zh.compact_list, "zh list {}", zh.list_w);
        assert!((zh.list_w - 586.0).abs() < 0.01, "{}", zh.list_w);
        assert!(en.compact_list, "en list {}", en.list_w);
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
            assert!(!layout.compact_list, "{name} list {}", layout.list_w);
            assert!(
                !layout.compact_transport,
                "{name} preview {}",
                layout.preview_w
            );
            assert!(!layout.compact_clock, "{name}");
            assert!(layout.preview_w >= subtitle_style::transport_min_px(false, false));
            let text = cue_text_width(&layout, 98.0);
            assert!(text >= 230.0, "{name} {text}");
            assert!(text < layout.list_w);
        }
        assert!(
            (en.preview_w - 446.0).abs() < 0.5,
            "en 1600 preview {}",
            en.preview_w
        );
        assert!(
            (zh.preview_w / zh.content_w - 0.33).abs() < 0.02,
            "zh 1600 preview {} / content {}",
            zh.preview_w,
            zh.content_w
        );
    }

    #[test]
    fn narrow_1024_falls_back_to_preview_plus_inspector() {
        let layout = body_layout(1024.0, size::SIDEBAR_COMPACT, true, false);
        assert!(!layout.show_list);
        assert!(!layout.inspector_fixed);
        assert_eq!(layout.list_w, 0.0);
        assert_eq!(cue_text_width(&layout, 96.0), 40.0);
        // 两栏时预览拿回 0.44，完整播控（含 ±5 秒和毫秒）仍然放得下。
        assert!(!layout.compact_transport);
        assert!(layout.content_w < subtitle_style::PANEL_W + 350.0 + 514.0);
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
        assert!(!en.compact_list, "collapsed en list {}", en.list_w);
        assert!(en.list_w > 580.0);
    }

    #[test]
    fn cue_text_width_shrinks_with_the_inspector_and_stays_inside_the_list() {
        for (lang, sidebar) in [(UiLang::Zh, 124.0), (UiLang::En, 196.0)] {
            let closed = body_layout(1360.0, sidebar, false, false);
            let open = body_layout(1360.0, sidebar, true, false);
            let closed_text = cue_text_width(&closed, 98.0);
            let open_text = cue_text_width(&open, 98.0);
            assert!(
                open_text < closed_text,
                "{lang:?} open {open_text} closed {closed_text}"
            );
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
    }
}

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::{Scrollbar, v_virtual_list};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenuItem};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{Disableable, Icon, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::{HistoryView, OneAsrApp};
use crate::design::tokens::{fs, layout, radius, size, space};
use crate::design::{Ink, ink};
use crate::history::HistoryEntry;
use crate::i18n::{self, L, t};
use crate::ui::btn;

pub fn context(_app: &OneAsrApp, _cx: &App) -> AnyElement {
    div().into_any_element()
}

pub fn actions(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let (
        filtered_empty,
        all_checked,
        selected,
        export_count,
        export_open,
        current_formats,
        available,
    ) = {
        let view = app.history_view().read(cx);
        let state = view.state();
        let filtered = state.filtered();
        let all_checked = !filtered.is_empty()
            && filtered
                .iter()
                .all(|entry| state.checked().contains(&entry.id));
        let selected_entries = state.selected_entries();
        // 单行导出时浮层只列这一条可用的格式；顶部多选按勾选集合算。
        let available = match state.export() {
            Some(export) => export.available.clone(),
            None => crate::history::available_formats(&selected_entries),
        };
        // 单行导出时浮层里显示这一条，而不是顶部勾选数。
        let export_count = state
            .export()
            .map(|export| export.ids.len())
            .unwrap_or(selected_entries.len());
        (
            filtered.is_empty(),
            all_checked,
            selected_entries.len(),
            export_count,
            state.export().is_some(),
            state.export().map(|e| e.formats.clone()),
            available,
        )
    };

    div()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .child(
            Checkbox::new("history-select-all")
                .checked(all_checked)
                .label(t(L::HISTORY_SELECT_ALL))
                .disabled(filtered_empty)
                .on_change(
                    cx.listener(move |this, on: &bool, _, cx| this.toggle_all_history(*on, cx)),
                ),
        )
        .child(export_popover(
            export_open,
            current_formats,
            available,
            export_count,
            cx,
        ))
        .child(
            btn::ghost("history-delete")
                .icon(IconName::Trash)
                .label(t(L::HISTORY_DELETE))
                .disabled(selected == 0)
                .tooltip(if selected == 0 {
                    t(L::WHY_NO_SELECTION)
                } else {
                    t(L::HISTORY_DELETE)
                })
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.confirm_delete_history(window, cx)
                })),
        )
        .into_any_element()
}

pub(crate) fn render_view(
    view: &HistoryView,
    window: &mut Window,
    cx: &mut Context<HistoryView>,
) -> AnyElement {
    let ink = ink(cx);
    let width = layout::Width::from_px(f32::from(window.viewport_size().width));
    let state = view.state();
    let entries = state.filtered();
    let visible_count = entries.len();
    let selected = state.selected_entries().len();

    let search = view.search_input().map(|input_state| {
        let focused = input_state.read(cx).focus_handle(cx).is_focused(window);
        div()
            .w_full()
            .h(px(size::CONTROL_FIELD))
            .px(px(space::S3))
            .flex()
            .items_center()
            .rounded(px(radius::CONTROL))
            .border_1()
            .border_color(if focused { ink.accent } else { ink.border })
            .bg(ink.surface)
            .child(
                Input::new(input_state)
                    .appearance(false)
                    .focus_bordered(false)
                    .h(px(size::CONTROL_FIELD_INNER)),
            )
    });

    let empty = entries.is_empty();
    let body: AnyElement = if empty {
        if state.search_active() {
            no_match_body(&ink, cx)
        } else {
            empty_body(&ink, cx)
        }
    } else {
        history_list(view, entries, cx)
    };

    // 空历史：既没有日期分组也没有条目数，留着那条 272 px 的左栏就只剩一块
    // 空背景板（1920 px 下 272×838 孤立在左侧）。改为顶部一行（搜索框）+
    // 居中的空状态卡，整页一条阅读线。
    if empty {
        let mut column = div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(space::S4));
        if let Some(search) = search {
            column = column.child(
                div()
                    .w_full()
                    .max_w(px(420.0))
                    .flex_shrink_0()
                    .child(search),
            );
        }
        return div()
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .p(px(space::S4))
            .child(column.child(body))
            .into_any_element();
    }

    if width.is_wide() {
        let mut rail = div()
            .id("history-rail")
            .test_support()
            .w(px(280.0))
            .flex_shrink_0()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(space::S4))
            .p(px(space::S4))
            .bg(ink.raised)
            .border_1()
            .border_color(ink.border)
            .rounded(px(radius::CARD))
            .child(
                div()
                    .text_size(px(fs::CARD_TITLE))
                    .font_weight(FontWeight(600.0))
                    .text_color(ink.fg)
                    .child(i18n::history_day_count(visible_count)),
            )
            .child(
                div()
                    .text_size(px(fs::META))
                    .text_color(ink.muted)
                    .child(i18n::history_selected(selected)),
            );
        if let Some(search) = search {
            rail = rail.child(search);
        }

        return div()
            .size_full()
            .min_h_0()
            .flex()
            .gap(px(space::S4))
            .p(px(space::S4))
            .bg(ink.bg)
            .child(rail)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(body),
            )
            .into_any_element();
    }

    let mut content = div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(space::S4));
    if let Some(search) = search {
        content = content.child(search);
    }
    content = content.child(body);

    div()
        .relative()
        .size_full()
        .min_h_0()
        .flex()
        .flex_col()
        .child(content)
        .into_any_element()
}

#[derive(Clone)]
enum Line {
    Day {
        label: String,
        meta: String,
        first: bool,
    },
    Entry(Box<HistoryEntry>),
}

const DAY_LINE_H: f32 = 40.0;
const ENTRY_LINE_H: f32 = 56.0;

fn build_lines(entries: &[&HistoryEntry]) -> Vec<Line> {
    let mut lines = Vec::with_capacity(entries.len() + 4);
    for (ix, (day, group)) in crate::history::group_by_day(entries)
        .into_iter()
        .enumerate()
    {
        lines.push(Line::Day {
            label: crate::i18n::history_day_label(&day),
            meta: crate::i18n::history_day_count(group.len()),
            first: ix > 0,
        });
        for entry in group {
            lines.push(Line::Entry(Box::new(entry.clone())));
        }
    }
    lines
}

fn history_list(
    view: &HistoryView,
    entries: Vec<&HistoryEntry>,
    cx: &mut Context<HistoryView>,
) -> AnyElement {
    let lines: Rc<Vec<Line>> = Rc::new(build_lines(&entries));
    let sizes: Rc<Vec<Size<Pixels>>> = Rc::new(
        lines
            .iter()
            .map(|line| {
                let height = match line {
                    Line::Day { .. } => DAY_LINE_H,
                    Line::Entry(_) => ENTRY_LINE_H,
                };
                size(px(0.0), px(height))
            })
            .collect(),
    );
    let for_rows = lines.clone();

    div()
        .id("history-list-wrap")
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .child(
            v_virtual_list(
                cx.entity(),
                "history-list",
                sizes,
                move |view, range, _, cx| {
                    let ink = ink(cx);
                    let mut rows = Vec::with_capacity(range.len());
                    for ix in range {
                        if let Some(line) = for_rows.get(ix) {
                            rows.push(match line {
                                Line::Day { label, meta, first } => {
                                    day_header(label, meta, *first, &ink).into_any_element()
                                }
                                Line::Entry(entry) => history_row(view, entry, &ink, cx),
                            });
                        }
                    }
                    rows
                },
            )
            .track_scroll(view.scroll()),
        )
        .child(Scrollbar::vertical(view.scroll()))
        .into_any_element()
}

fn day_header(label: &str, meta: &str, first: bool, ink: &Ink) -> Div {
    div()
        .w_full()
        .h(px(DAY_LINE_H))
        .px(px(space::S3))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(space::S3))
        .when(first, |this| this.pt(px(space::S3)))
        .child(
            div()
                .text_size(px(fs::BODY))
                .font_weight(FontWeight(600.0))
                .text_color(ink.fg)
                .child(label.to_owned()),
        )
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(meta.to_owned()),
        )
}

fn history_row(
    view: &HistoryView,
    entry: &HistoryEntry,
    ink: &Ink,
    cx: &mut Context<HistoryView>,
) -> AnyElement {
    let id = entry.id.clone();
    let checked = view.state().checked().contains(&entry.id);
    let check_id = id.clone();
    let check = Checkbox::new(ElementId::Name(format!("hist-check-{id}").into()))
        .checked(checked)
        .on_change(cx.listener(move |this, on: &bool, _, cx| {
            this.on_toggle_row_checked(&check_id, *on, cx);
        }));

    let icon = if entry.alignment {
        IconName::FileText
    } else {
        IconName::AudioLines
    };

    let facts = div().flex().items_center().child(chip(
        crate::i18n::source_language_short(&entry.language, oneasr_core::i18n::ui_lang()),
        ink,
    ));

    let open_dir = entry.dir.clone();
    let export_id = id.clone();
    let export = btn::ghost(ElementId::Name(format!("hist-export-{id}").into()))
        .small()
        .icon(IconName::Download)
        .accessibility_label(t(L::HISTORY_EXPORT_ONE))
        .tooltip(t(L::HISTORY_EXPORT_ONE))
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            // 先弹格式浮层，选完格式再选目录。
            let _ = this.begin_export_one(&export_id, cx);
        }));
    let delete_id = id.clone();
    let reveal = btn::ghost(ElementId::Name(format!("hist-reveal-{id}").into()))
        .small()
        .icon(IconName::Folder)
        .accessibility_label(t(L::TASK_OPEN_OUTPUT_DIR))
        .tooltip(t(L::TASK_OPEN_OUTPUT_DIR))
        .on_click(cx.listener({
            let open_dir = open_dir.clone();
            move |this, _: &ClickEvent, _, cx| {
                this.on_open_dir(&open_dir, cx);
            }
        }));
    let remove = btn::ghost(ElementId::Name(format!("hist-remove-{id}").into()))
        .small()
        .icon(IconName::Trash)
        .accessibility_label(t(L::HISTORY_DELETE))
        .tooltip(t(L::HISTORY_DELETE))
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.on_delete_entry(&delete_id, window, cx);
        }));

    div()
        .id(ElementId::Name(format!("hist-row-{id}").into()))
        .test_support()
        .w_full()
        .flex()
        .items_center()
        .gap(px(space::S3))
        .px(px(space::S3))
        .py(px(space::S3))
        .rounded(px(radius::CONTROL))
        .hover(|style| style.bg(ink.raised))
        // 右键菜单里的每一条都绑在这一行自己的 `id` / `dir` 上（不是“先勾选再
        // 操作”那套）：右键不改勾选集合，所以菜单项永远不会把范围偷偷放大。
        // 行的 ElementId 也从记录 id 来，两行不共用一份菜单状态。
        .context_menu({
            let export: crate::ui::MenuHandler = Rc::new(cx.listener({
                let id = id.clone();
                move |this, _: &ClickEvent, _, cx| {
                    // 先弹格式浮层，选完格式再选目录（与行上按钮同一条路）。
                    let _ = this.begin_export_one(&id, cx);
                }
            }));
            let reveal: crate::ui::MenuHandler = Rc::new(cx.listener({
                let dir = open_dir.clone();
                move |this, _: &ClickEvent, _, cx| this.on_open_dir(&dir, cx)
            }));
            let copy: crate::ui::MenuHandler = Rc::new(cx.listener({
                let dir = open_dir.clone();
                move |this, _: &ClickEvent, _, cx| this.on_copy_path(&dir, cx)
            }));
            let remove: crate::ui::MenuHandler = Rc::new(cx.listener({
                let id = id.clone();
                move |this, _: &ClickEvent, window, cx| this.on_delete_entry(&id, window, cx)
            }));
            move |menu, _, _| {
                let export = export.clone();
                let reveal = reveal.clone();
                let copy = copy.clone();
                let remove = remove.clone();
                menu.item(
                    PopupMenuItem::new(t(L::HISTORY_EXPORT_ONE))
                        .icon(IconName::Download)
                        .on_click(move |e, w, cx| (*export)(e, w, cx)),
                )
                .item(
                    PopupMenuItem::new(t(L::TASK_OPEN_OUTPUT_DIR))
                        .icon(IconName::Folder)
                        .on_click(move |e, w, cx| (*reveal)(e, w, cx)),
                )
                .item(
                    PopupMenuItem::new(t(L::S_COPY_PATH))
                        .icon(IconName::Copy)
                        .on_click(move |e, w, cx| (*copy)(e, w, cx)),
                )
                .item(PopupMenuItem::separator())
                .item(
                    PopupMenuItem::new(t(L::HISTORY_DELETE))
                        .icon(IconName::Trash)
                        .danger()
                        .on_click(move |e, w, cx| (*remove)(e, w, cx)),
                )
            }
        })
        .child(check)
        .child(
            div()
                .w(px(18.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .child(Icon::new(icon).size(px(14.0)).text_color(ink.muted)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(fs::BODY))
                        .text_color(ink.fg)
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(entry.name.clone()),
                )
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.faint)
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(crate::ui::timing::facts_with_timing(
                            ink,
                            entry.id.as_str(),
                            &facts_line(entry),
                            &entry.stages,
                            entry
                                .stages
                                .iter()
                                .map(|(_, ms)| *ms)
                                .sum::<u64>()
                                .max((entry.process_sec * 1000.0) as u64),
                            Some(entry.media_sec),
                        )),
                ),
        )
        .child(facts)
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(short_stamp(&entry.created_at)),
        )
        .child(export)
        .child(reveal)
        .child(remove)
        .into_any_element()
}

fn facts_line(entry: &HistoryEntry) -> String {
    let mut parts = Vec::new();
    if entry.size_bytes > 0 {
        parts.push(crate::app::task::format_bytes(entry.size_bytes));
    }
    parts.push(crate::app::task::format_duration(entry.media_sec).to_string());

    parts.join(" · ")
}

/// 识别语言在历史行里只是元信息：一行 12px 的次要文字就够了，
/// 不必再给它一个带底色的框（框会被读成可点的筛选标签）。
fn chip(text: String, ink: &Ink) -> Div {
    div()
        .text_size(px(fs::META))
        .text_color(ink.muted)
        .child(text)
}

fn export_popover(
    open: bool,
    current_formats: Option<std::collections::BTreeSet<String>>,
    available: std::collections::BTreeSet<String>,
    selected: usize,
    cx: &mut Context<OneAsrApp>,
) -> Popover {
    type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
    type BoolHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;
    type OpenHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;
    let formats = current_formats.unwrap_or_else(|| available.clone());
    let items: Vec<(String, bool, BoolHandler)> = ["srt", "vtt", "txt", "ass", "json"]
        .into_iter()
        .filter(|f| available.contains(*f))
        .map(|format| {
            let id = format.to_owned();
            let checked = formats.contains(format);
            let handler: BoolHandler = Rc::new(cx.listener(move |this, on: &bool, _, cx| {
                this.toggle_history_export_format(&id, *on, cx);
            }));
            (format.to_owned(), checked, handler)
        })
        .collect();
    let on_open: OpenHandler = Rc::new(cx.listener(|this, open: &bool, _, cx| {
        if *open {
            // 行内导出已经把范围写进 state；受控浮层打开时不能再按勾选重算一遍，
            // 否则单行范围会被空勾选覆盖并立刻关掉。
            if this.history_view().read(cx).state().export().is_none() {
                this.begin_history_export(cx);
            }
        } else {
            this.dismiss_history_export(cx);
        }
    }));
    let cancel: ClickHandler =
        Rc::new(cx.listener(|this, _: &ClickEvent, _, cx| this.dismiss_history_export(cx)));
    let confirm: ClickHandler =
        Rc::new(cx.listener(|this, _: &ClickEvent, _, cx| this.pick_history_export_dir(cx)));

    let escape = std::rc::Rc::new(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
        if ev.keystroke.key.eq_ignore_ascii_case("escape") {
            this.dismiss_history_export(cx);
        }
    }));
    Popover::new("history-export-popover")
        .open(open)
        .on_open_change(move |open, window, cx| on_open(open, window, cx))
        .trigger(
            btn::secondary("history-export")
                .icon(IconName::Download)
                .label(t(L::HISTORY_EXPORT))
                // 单行导出由行内按钮发起：勾选为空也要让这个受控浮层能显示出来。
                .disabled(selected == 0 && !open),
        )
        .content(move |_, _, cx| {
            let ink = ink(cx);
            let mut rows = div().flex().flex_col().gap(px(space::S2));
            for (format, checked, handler) in &items {
                let name = format.to_ascii_uppercase();
                let handler = handler.clone();
                rows = rows.child(
                    Checkbox::new(ElementId::Name(format!("history-fmt-{format}").into()))
                        .checked(*checked)
                        .label(name)
                        .on_change(move |on, window, cx| handler(on, window, cx)),
                );
            }
            div()
                .w(px(240.0))
                .p(px(space::S4))
                .flex()
                .flex_col()
                .gap(px(space::S3))
                .on_key_down({
                    let escape = escape.clone();
                    move |ev: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                        escape(ev, window, cx)
                    }
                })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(fs::BODY))
                                .font_weight(FontWeight(600.0))
                                .text_color(ink.fg)
                                .child(t(L::HISTORY_EXPORT_TITLE)),
                        )
                        .child(
                            div()
                                .text_size(px(fs::META))
                                .text_color(ink.muted)
                                .child(i18n::history_selected(selected)),
                        ),
                )
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.faint)
                        .child(t(L::HISTORY_EXPORT_FORMATS)),
                )
                .child(rows)
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(space::S2))
                        .child(
                            btn::ghost("history-export-cancel")
                                .small()
                                .label(t(L::HISTORY_EXPORT_CANCEL))
                                .on_click({
                                    let cancel = cancel.clone();
                                    move |e, w, cx| cancel(e, w, cx)
                                }),
                        )
                        .child(
                            btn::primary("history-export-confirm")
                                .small()
                                .label(t(L::HISTORY_EXPORT))
                                .disabled(formats.is_empty())
                                .on_click({
                                    let confirm = confirm.clone();
                                    move |e, w, cx| confirm(e, w, cx)
                                }),
                        ),
                )
        })
}

fn empty_body(ink: &crate::design::Ink, cx: &mut Context<HistoryView>) -> AnyElement {
    crate::ui::empty_state(
        ink,
        "history-empty-title",
        IconName::FolderClock,
        t(L::HISTORY_EMPTY),
        t(L::HISTORY_EMPTY_HINT),
        btn::primary("history-go-queue")
            .icon(IconName::ArrowLeft)
            .label(t(L::GUIDE_GO_QUEUE))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.on_go_queue(cx);
            }))
            .into_any_element(),
    )
    .into_any_element()
}

/// 搜索无结果：安静的次级空状态。原来这里铺了一层整块 `ink.hover` 当背景，
/// 在浅色主题下像一块被选中的大白板；现在与其它空状态同一个中性卡，
/// 唯一的动作就是清掉搜索。
fn no_match_body(ink: &crate::design::Ink, cx: &mut Context<HistoryView>) -> AnyElement {
    crate::ui::empty_state(
        ink,
        "history-no-match-title",
        IconName::Search,
        t(L::HISTORY_NO_MATCH),
        t(L::HISTORY_NO_MATCH_HINT),
        btn::secondary("history-clear-search")
            .icon(IconName::X)
            .label(t(L::HISTORY_CLEAR_SEARCH))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.on_clear_search(window, cx);
            }))
            .into_any_element(),
    )
    .into_any_element()
}

fn short_stamp(stamp: &str) -> String {
    stamp
        .get(5..16)
        .map(str::to_owned)
        .unwrap_or_else(|| stamp.to_owned())
}

#[cfg(test)]
mod tests {
    use super::short_stamp;

    #[test]
    fn row_stamp_drops_the_year() {
        assert_eq!(short_stamp("2026-11-07 15:23:43"), "11-07 15:23");
        assert_eq!(short_stamp("nonsense"), "nonsense");
    }
}

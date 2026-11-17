//! 历史屏：成功任务的本地副本 + 手动 / 批量导出。
//!
//! 不复制转写流程：这一屏只读 `{app_root}/history/*`；导出用记录里的 timeline
//! 按当次设置重新渲染，旧记录没有 timeline 时才回退到复制已有文件。

use std::rc::Rc;

use gpui_kit::assets::IconName;

use gpui_kit::base::{Scrollbar, v_virtual_list};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{Disableable, Icon, Sizable, Size as CompSize};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::design::tokens::{fs, radius, size, space};
use crate::design::{Ink, ink};
use crate::history::HistoryEntry;
use crate::i18n::{self, L, t};
use crate::ui::btn;

/// 顶条左侧：筛选后的记录数。
pub fn context(app: &OneAsrApp, cx: &App) -> AnyElement {
    let ink = ink(cx);
    div()
        .text_size(px(fs::BODY))
        .text_color(ink.muted)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .child(i18n::history_count(app.filtered_history().len()))
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.faint)
                        .child(t(L::HISTORY_LOCAL_ONLY)),
                ),
        )
        .into_any_element()
}

/// 顶条右侧：全选 / 导出 / 删除。删除连磁盘目录一起删，所以要第二声确认。
pub fn actions(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let filtered = app.filtered_history();
    let all_checked = !filtered.is_empty()
        && filtered
            .iter()
            .all(|entry| app.history_checked.contains(&entry.id));
    let selected = app.selected_history_entries().len();
    // 按钮文字固定：不随选中数量变成「导出（2）」，宽度也不跳。
    div()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .child(
            Checkbox::new("history-select-all")
                .checked(all_checked)
                .label(t(L::HISTORY_SELECT_ALL))
                .disabled(filtered.is_empty())
                .on_click(
                    cx.listener(move |this, on: &bool, _, cx| this.toggle_all_history(*on, cx)),
                ),
        )
        .child(export_popover(app, selected, cx))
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

pub fn render(app: &OneAsrApp, window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let entries = app.filtered_history();

    let mut content = div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(space::S4));

    // 搜索框常驻：空态也要能搜（用户可能只是搜索词没匹配）。
    let mut tools = div().flex().items_center().gap(px(space::S2));
    if let Some(state) = app.history_search.as_ref() {
        let focused = state.read(cx).focus_handle(cx).is_focused(window);
        tools = tools.child(
            div()
                .w(px(360.0))
                .h(px(size::CONTROL_FIELD))
                .px(px(space::S3))
                .flex()
                .items_center()
                .rounded(px(radius::CONTROL))
                .border_1()
                .border_color(if focused { ink.accent } else { ink.border })
                .bg(ink.surface)
                .child(
                    Input::new(state)
                        .appearance(false)
                        .focus_bordered(false)
                        .h(px(size::CONTROL_FIELD_INNER)),
                ),
        );
    }
    if app.history_search.is_some() {
        content = content.child(tools);
    }

    if entries.is_empty() {
        content = content.child(if app.history_search_active() {
            no_match_body(&ink, cx)
        } else {
            empty_body(&ink, cx)
        });
        return content.into_any_element();
    }

    content = content
        .child(summary_strip(&entries, &ink))
        .child(history_list(app, entries, cx));

    let mut page = div()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col();
    page = page.child(content);
    page.into_any_element()
}

/// 按天分组的列表：历史是「按时间回忆」，不是「按字段比较」。
///
/// 表格把每条压成六个字段，用户真正问的两件事（这条拿到了什么、我现在要它干
/// 什么）都答不了。分组列表把这些放进行内，并让「今天 / 昨天」一眼可扫。
/// 列表的一行：要么是日期分组头，要么是一条记录。
///
/// 分组头与记录进同一个扁平列表，虚拟列表才有稳定的下标可用；`Vec<Item>` 在
/// 这里每次渲染重建（只 clone 记录结构，不读盘），行本身只为可见范围创建。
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
        let total: f64 = group.iter().map(|e| e.media_sec).sum();
        lines.push(Line::Day {
            label: crate::i18n::history_day_label(&day),
            meta: crate::i18n::history_day_meta(group.len(), &crate::i18n::duration_human(total)),
            first: ix > 0,
        });
        for entry in group {
            lines.push(Line::Entry(Box::new(entry.clone())));
        }
    }
    lines
}

fn history_list(
    app: &OneAsrApp,
    entries: Vec<&HistoryEntry>,
    cx: &mut Context<OneAsrApp>,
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
                move |app, range, _, cx| {
                    let ink = ink(cx);
                    let mut rows = Vec::with_capacity(range.len());
                    for ix in range {
                        if let Some(line) = for_rows.get(ix) {
                            rows.push(match line {
                                Line::Day { label, meta, first } => {
                                    day_header(label, meta, *first, &ink).into_any_element()
                                }
                                Line::Entry(entry) => {
                                    history_row(app, entry, &ink, cx).into_any_element()
                                }
                            });
                        }
                    }
                    rows
                },
            )
            .track_scroll(&app.history_scroll),
        )
        .child(Scrollbar::vertical(&app.history_scroll))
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
    app: &OneAsrApp,
    entry: &HistoryEntry,
    ink: &Ink,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let id = entry.id.clone();
    let checked = app.history_checked.contains(&entry.id);
    let check_id = id.clone();
    let check = Checkbox::new(ElementId::Name(format!("hist-check-{id}").into()))
        .checked(checked)
        .on_click(cx.listener(move |this, on: &bool, _, cx| {
            this.toggle_history_checked(&check_id, *on, cx);
        }));

    // 类型：文稿对齐 / 识别转写。图标 + 文字，不只靠颜色。
    let (icon, kind) = if entry.alignment {
        (IconName::TextAlignStart, t(L::HISTORY_MODE_ALIGN))
    } else {
        (IconName::AudioLines, t(L::HISTORY_MODE_TRANSCRIBE))
    };

    // 行内事实：格式 / 条数 / 语言 / 时长 / 倍速 —— 都是「我拿到了什么」。
    let mut facts = div().flex().items_center().flex_wrap().gap(px(space::S2));
    for format in &entry.formats {
        facts = facts.child(chip(format.to_ascii_uppercase(), ink));
    }
    if let Some(cues) = entry.cues {
        facts = facts.child(chip(crate::i18n::history_cues(cues), ink));
    }
    facts = facts.child(chip(
        crate::i18n::source_language_short(&entry.language, oneasr_core::i18n::ui_lang()),
        ink,
    ));
    facts = facts.child(chip(crate::i18n::duration_human(entry.media_sec), ink));
    if entry.process_sec > 0.5 {
        facts = facts.child(chip(
            crate::i18n::history_speed(entry.media_sec / entry.process_sec),
            ink,
        ));
    }

    // 菜单项的回调先建好再交进菜单：`dropdown_menu` 的闭包活得比这次渲染久，
    // 直接把 `&mut Context` 借进去会逃出生命周期。
    type ClickHandler = std::rc::Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
    let on_export: ClickHandler = {
        let target = id.clone();
        std::rc::Rc::new(
            cx.listener(move |this, _: &ClickEvent, _, cx| this.export_history_entry(&target, cx)),
        )
    };
    let on_reveal: ClickHandler = {
        let target = id.clone();
        std::rc::Rc::new(
            cx.listener(move |this, _: &ClickEvent, _, cx| this.reveal_history_entry(&target, cx)),
        )
    };
    let on_delete: ClickHandler = {
        let target = id.clone();
        std::rc::Rc::new(cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.delete_history_entry(&target, window, cx)
        }))
    };
    let more = btn::ghost(ElementId::Name(format!("hist-more-{id}").into()))
        .small()
        .icon(IconName::Ellipsis)
        .accessibility_label(t(L::HISTORY_MORE))
        .tooltip(t(L::HISTORY_MORE))
        .dropdown_menu(move |menu, _, _| {
            let export = on_export.clone();
            let reveal = on_reveal.clone();
            let delete = on_delete.clone();
            menu.item(
                PopupMenuItem::new(t(L::HISTORY_EXPORT))
                    .icon(IconName::Download)
                    .on_click(move |e, w, cx| (*export)(e, w, cx)),
            )
            .item(
                PopupMenuItem::new(t(L::TASK_OPEN_OUTPUT_DIR))
                    .icon(IconName::Folder)
                    .on_click(move |e, w, cx| (*reveal)(e, w, cx)),
            )
            .separator()
            .item(
                PopupMenuItem::new(t(L::HISTORY_DELETE))
                    .icon(IconName::Trash)
                    .on_click(move |e, w, cx| (*delete)(e, w, cx)),
            )
        });

    div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(space::S3))
        .px(px(space::S3))
        .py(px(space::S3))
        .rounded(px(radius::CONTROL))
        .hover(|style| style.bg(ink.raised))
        .child(check)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .child(Icon::new(icon).size(px(14.0)).text_color(ink.muted))
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .child(kind),
                ),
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
                        .child(entry.source.display().to_string()),
                ),
        )
        .child(facts)
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(short_stamp(&entry.created_at)),
        )
        .child(more)
}

fn chip(text: String, ink: &Ink) -> Div {
    div()
        .px(px(6.0))
        .py(px(1.0))
        .rounded(px(radius::PILL))
        .bg(ink.raised)
        .text_size(px(fs::META))
        .text_color(ink.muted)
        .child(text)
}

/// 概览条：进来先知道「一共跑了多少」，不用去统计屏。
fn summary_strip(entries: &[&HistoryEntry], ink: &Ink) -> Div {
    let total: f64 = entries.iter().map(|e| e.media_sec).sum();
    let spent: f64 = entries.iter().map(|e| e.process_sec).sum();
    let speed = if spent > 0.5 { total / spent } else { 0.0 };
    div()
        .w_full()
        .flex()
        .items_center()
        .text_size(px(fs::META))
        .text_color(ink.muted)
        .child(crate::i18n::history_summary(
            entries.len(),
            &crate::i18n::duration_human(total),
            speed,
        ))
}

/// 导出菜单：官方 `Popover`，定位、Esc、点击外部关闭与焦点归还都由组件负责。
fn export_popover(app: &OneAsrApp, selected: usize, cx: &mut Context<OneAsrApp>) -> Popover {
    type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
    type BoolHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;
    type OpenHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;
    let open = app.history_export.is_some();
    let available = crate::history::available_formats(&app.selected_history_entries());
    let formats = app
        .history_export
        .as_ref()
        .map(|e| e.formats.clone())
        .unwrap_or_else(|| available.clone());
    let items: Vec<(String, bool, BoolHandler)> = ["srt", "txt", "ass"]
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
            this.begin_history_export(cx);
        } else {
            this.history_export = None;
            cx.notify();
        }
    }));
    let cancel: ClickHandler = Rc::new(cx.listener(|this, _: &ClickEvent, _, cx| {
        this.history_export = None;
        cx.notify();
    }));
    let confirm: ClickHandler =
        Rc::new(cx.listener(|this, _: &ClickEvent, _, cx| this.pick_history_export_dir(cx)));

    let escape = std::rc::Rc::new(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
        if ev.keystroke.key.eq_ignore_ascii_case("escape") {
            this.history_export = None;
            cx.notify();
        }
    }));
    Popover::new("history-export-popover")
        .open(open)
        .on_open_change(move |open, window, cx| on_open(open, window, cx))
        .trigger(
            btn::secondary("history-export")
                .icon(IconName::Download)
                .label(t(L::HISTORY_EXPORT))
                .disabled(selected == 0),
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
                        .on_click(move |on, window, cx| handler(on, window, cx)),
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

fn empty_body(ink: &crate::design::Ink, cx: &mut Context<OneAsrApp>) -> AnyElement {
    div()
        .flex_1()
        .h_full()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(space::S3))
        .child(
            Icon::new(IconName::FolderClock)
                .with_size(CompSize::Large)
                .text_color(ink.faint),
        )
        .child(
            div()
                .text_size(px(fs::SECTION))
                .font_weight(FontWeight(600.0))
                .text_color(ink.fg)
                .child(t(L::HISTORY_EMPTY)),
        )
        .child(
            div()
                .text_size(px(fs::BODY))
                .text_color(ink.muted)
                .child(t(L::HISTORY_EMPTY_HINT)),
        )
        .child(
            btn::secondary("history-go-queue")
                .icon(IconName::ArrowLeft)
                .label(t(L::GUIDE_GO_QUEUE))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.go_screen(crate::ui::Screen::Queue, window, cx);
                })),
        )
        .into_any_element()
}

/// 搜索无匹配：和「一条记录都没有」分开说，并给一个清空搜索的出口。
///
/// 之前两者共用 `HISTORY_EMPTY`，搜不到时告诉用户「还没有历史记录」，
/// 还会把「去队列」当成建议——但记录其实都在，只是被过滤掉了。
fn no_match_body(ink: &crate::design::Ink, cx: &mut Context<OneAsrApp>) -> AnyElement {
    div()
        .flex_1()
        .h_full()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(space::S3))
        .bg(ink.hover)
        .child(
            Icon::new(IconName::Search)
                .with_size(CompSize::Large)
                .text_color(ink.faint),
        )
        .child(
            div()
                .text_size(px(fs::SECTION))
                .font_weight(FontWeight(600.0))
                .text_color(ink.fg)
                .child(t(L::HISTORY_NO_MATCH)),
        )
        .child(
            div()
                .text_size(px(fs::BODY))
                .text_color(ink.muted)
                .child(t(L::HISTORY_NO_MATCH_HINT)),
        )
        .child(
            btn::secondary("history-clear-search")
                .icon(IconName::X)
                .label(t(L::HISTORY_CLEAR_SEARCH))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.clear_history_search(window, cx);
                })),
        )
        .into_any_element()
}

/// `2026-11-07 15:23:43` → `11-07 15:23`；表头已经写了“时间”，年份不重复。
fn short_stamp(stamp: &str) -> String {
    stamp
        .get(5..16)
        .map(str::to_owned)
        .unwrap_or_else(|| stamp.to_owned())
}

#[cfg(test)]
mod tests {
    use super::short_stamp;

    /// 时间戳只留「月-日 时:分」：分组头已经有日期，行里再带年份是噪音。
    #[test]
    fn row_stamp_drops_the_year() {
        assert_eq!(short_stamp("2026-11-07 15:23:43"), "11-07 15:23");
        assert_eq!(short_stamp("nonsense"), "nonsense");
    }
}

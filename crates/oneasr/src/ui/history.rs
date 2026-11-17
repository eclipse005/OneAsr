//! 历史屏：成功任务的本地副本 + 手动 / 批量导出。
//!
//! 不复制转写流程：这一屏只读 `{app_root}/history/*`；导出用记录里的 timeline
//! 按当次设置重新渲染，旧记录没有 timeline 时才回退到复制已有文件。

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::Input;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::table::{Column, DataTable, TableDelegate, TableState};
use gpui_kit::component::{Disableable, Icon, Sizable, Size};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::design::ink;
use crate::design::tokens::{fs, radius, size, space};
use crate::i18n::{self, L, t};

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
    let ink = ink(cx);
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
        .child({
            let delete = Button::new("history-delete")
                .ghost()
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
                }));
            if selected == 0 {
                crate::ui::quiet_disabled(delete, &ink)
            } else {
                delete
            }
        })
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

    content = content.child(history_table(app, entries, window, cx));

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

/// 表格的一行：先把文案与格式算好，渲染时不再读盘、不再查语言表。
#[derive(Clone, PartialEq)]
struct TableRow {
    id: String,
    stamp: String,
    name: String,
    source: String,
    language: String,
    duration: String,
    mode: String,
    alignment: bool,
    checked: bool,
}

struct HistoryTable {
    app: Entity<OneAsrApp>,
    rows: Vec<TableRow>,
    /// 文件名列宽：窄窗口收窄保证「时长」可见，宽窗口放大填满画布。
    file_width: f32,
}

impl TableDelegate for HistoryTable {
    fn columns_count(&self, _: &App) -> usize {
        6
    }

    fn rows_count(&self, _: &App) -> usize {
        self.rows.len()
    }

    fn column(&self, ix: usize, _: &App) -> Column {
        let base = |key: &str, name: &str| {
            Column::new(key.to_owned(), name.to_owned())
                .resizable(false)
                .movable(false)
        };
        match ix {
            // 勾选与类型列不参与表格自己的选择，点击只落到 Checkbox 上。
            0 => base("check", "").width(px(40.0)).selectable(false),
            1 => base("mode", t(L::HISTORY_COL_MODE))
                .width(px(110.0))
                .selectable(false),
            2 => base("time", t(L::HISTORY_COL_TIME))
                .width(px(132.0))
                .text_right(),
            3 => base("file", t(L::HISTORY_COL_FILE))
                .width(px(self.file_width))
                .min_width(px(160.0))
                .max_width(px(1400.0)),
            4 => base("lang", t(L::HISTORY_COL_LANG)).width(px(80.0)),
            _ => base("duration", t(L::HISTORY_COL_DURATION))
                .width(px(92.0))
                .text_right(),
        }
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let ink = ink(cx);
        let Some(row) = self.rows.get(row_ix) else {
            return div().into_any_element();
        };
        let text = |value: String, color, numeric: bool| {
            div()
                .size_full()
                .flex()
                .items_center()
                .when(numeric, |this| {
                    this.justify_end().font_features(crate::design::tabular())
                })
                .text_size(px(fs::META))
                .text_color(color)
                .overflow_hidden()
                .whitespace_nowrap()
                .child(value)
        };
        match col_ix {
            0 => {
                let app = self.app.clone();
                let id = row.id.clone();
                let checked = row.checked;
                let name = row.id.clone();
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .child(
                        Checkbox::new(ElementId::Name(format!("history-check-{name}").into()))
                            .checked(checked)
                            .accessibility_label(i18n::history_select(&row.name))
                            .on_click(move |on, _, cx| {
                                app.update(cx, |app, cx| app.toggle_history_checked(&id, *on, cx));
                            }),
                    )
                    .into_any_element()
            }
            1 => {
                let icon = if row.alignment {
                    IconName::TextAlignStart
                } else {
                    IconName::AudioLines
                };
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .gap(px(space::S1))
                    .child(Icon::new(icon).small().text_color(ink.faint))
                    .child(
                        div()
                            .text_size(px(fs::META))
                            .text_color(ink.muted)
                            .whitespace_nowrap()
                            .child(row.mode.clone()),
                    )
                    .into_any_element()
            }
            2 => text(row.stamp.clone(), ink.muted, true).into_any_element(),
            3 => div()
                .size_full()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .overflow_hidden()
                .whitespace_nowrap()
                .child(
                    div()
                        .flex_shrink_0()
                        .max_w(px(240.0))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(fs::BODY))
                        .text_color(ink.fg)
                        .child(row.name.clone()),
                )
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(fs::META))
                        .text_color(ink.faint)
                        .child(format!("· {}", row.source)),
                )
                .into_any_element(),
            4 => text(row.language.clone(), ink.muted, false).into_any_element(),
            _ => text(row.duration.clone(), ink.muted, true).into_any_element(),
        }
    }

    fn cell_label(&self, row_ix: usize, col_ix: usize, _: &App) -> Option<SharedString> {
        let row = self.rows.get(row_ix)?;
        Some(
            match col_ix {
                0 => String::new(),
                1 => row.mode.clone(),
                2 => row.stamp.clone(),
                3 => format!("{} · {}", row.name, row.source),
                4 => row.language.clone(),
                _ => row.duration.clone(),
            }
            .into(),
        )
    }
}

fn table_rows(app: &OneAsrApp, entries: &[&crate::history::HistoryEntry]) -> Vec<TableRow> {
    entries
        .iter()
        .map(|entry| {
            let language = if oneasr_core::lang::source_language_by_id(&entry.language).is_some() {
                crate::i18n::source_language_short(&entry.language, oneasr_core::i18n::ui_lang())
            } else {
                "—".to_owned()
            };
            let duration = crate::app::task::format_duration(entry.media_sec);
            TableRow {
                id: entry.id.clone(),
                stamp: short_stamp(&entry.created_at),
                name: entry.name.clone(),
                source: entry.source.display().to_string(),
                language,
                duration: duration.to_string(),
                mode: if entry.alignment {
                    t(L::HISTORY_MODE_ALIGN).to_owned()
                } else {
                    t(L::HISTORY_MODE_TRANSCRIBE).to_owned()
                },
                alignment: entry.alignment,
                checked: app.history_checked.contains(&entry.id),
            }
        })
        .collect()
}

fn history_table(
    app: &OneAsrApp,
    entries: Vec<&crate::history::HistoryEntry>,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let rows = table_rows(app, &entries);
    let app_entity = cx.entity();
    let initial = rows.clone();
    // 文件名列吃剩余宽度：先减掉侧栏与画布 padding，再减掉其它五列的固定宽。
    // 用 viewport 分档会在英文侧栏变宽后仍然溢出（880 真机验证过）。
    let labels: Vec<&str> = crate::ui::Screen::ALL
        .iter()
        .map(|screen| screen.nav_label())
        .collect();
    let canvas =
        f32::from(window.viewport_size().width) - size::sidebar_width(&labels) - space::S6 * 2.0;
    let file_width = history_file_width(canvas);
    // 表格状态挂在窗口上：切屏再回来滚动位置还在，delegate 里的数据随筛选刷新。
    let holder = window.use_keyed_state("history-table", cx, move |window, cx| {
        cx.new(|cx| {
            TableState::new(
                HistoryTable {
                    app: app_entity,
                    rows: initial,
                    file_width,
                },
                window,
                cx,
            )
            .row_selectable(false)
            .sortable(false)
            .col_movable(false)
            .col_resizable(false)
        })
    });
    let table = holder.read(cx).clone();
    if table.read(cx).delegate().file_width != file_width {
        table.update(cx, |state, cx| {
            state.delegate_mut().file_width = file_width;
            state.refresh(cx);
        });
    }
    if table.read(cx).delegate().rows != rows {
        table.update(cx, |state, cx| {
            state.delegate_mut().rows = rows;
            state.refresh(cx);
        });
    }
    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .child(
            DataTable::new(&table)
                .stripe(false)
                .bordered(false)
                .header_row_height(px(34.0)),
        )
        .into_any_element()
}

/// 文件名列 = 画布宽 − 其它五列（40/110/132/80/92），再夹到 160–1400。
///
/// 用 viewport 分档会在英文侧栏变宽后仍然溢出；这个函数直接吃画布宽，单测覆盖 880。
fn history_file_width(canvas: f32) -> f32 {
    const OTHER_COLUMNS: f32 = 40.0 + 110.0 + 132.0 + 80.0 + 92.0;
    (canvas - OTHER_COLUMNS).clamp(160.0, 1400.0)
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
            Button::new("history-export")
                .secondary()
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
                            Button::new("history-export-cancel")
                                .ghost()
                                .small()
                                .label(t(L::HISTORY_EXPORT_CANCEL))
                                .on_click({
                                    let cancel = cancel.clone();
                                    move |e, w, cx| cancel(e, w, cx)
                                }),
                        )
                        .child(
                            Button::new("history-export-confirm")
                                .primary()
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
        .bg(ink.hover)
        .child(
            Icon::new(IconName::FolderClock)
                .with_size(Size::Large)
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
            Button::new("history-go-queue")
                .secondary()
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
                .with_size(Size::Large)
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
            Button::new("history-clear-search")
                .secondary()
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
    use super::history_file_width;

    /// 880 英文侧栏（canvas 669）下，六列必须仍然装得下；断骨：把上限去掉，
    /// 400 的 canvas 会得到负的文件列宽，表格重新溢出。
    #[test]
    fn history_file_column_fits_the_narrow_canvas() {
        assert_eq!(history_file_width(669.0), 215.0);
        assert_eq!(history_file_width(200.0), 160.0);
        assert_eq!(history_file_width(2000.0), 1400.0);
    }
}

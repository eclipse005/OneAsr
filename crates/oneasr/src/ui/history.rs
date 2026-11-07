//! 历史屏：成功任务的本地副本 + 手动 / 批量导出。
//!
//! 不复制转写流程：这一屏只读 `{app_root}/history/*`，导出就是把选中的记录
//! 按格式复制到用户挑的目录。格式以当时真正存下来的为准，缺 TXT 时从字幕派生。

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::hover_card::HoverCard;
use gpui_kit::component::input::Input;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Disableable, Icon, Sizable, Size};
use gpui_kit::*;

use crate::app::{HistoryExport, OneAsrApp};
use crate::design::ink;
use crate::design::tokens::{fs, radius, size, space};
use crate::i18n::{self, L, t};

/// 顶条左侧：筛选后的记录数。
pub fn context(app: &OneAsrApp, cx: &App) -> AnyElement {
    let ink = ink(cx);
    div()
        .text_size(px(fs::BODY))
        .text_color(ink.muted)
        .child(i18n::history_count(app.filtered_history().len()))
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
        .child(
            Button::new("history-export")
                .secondary()
                .icon(IconName::Download)
                .label(t(L::HISTORY_EXPORT))
                .disabled(selected == 0)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.begin_history_export(cx))),
        )
        .child(
            Button::new("history-delete")
                .ghost()
                .icon(IconName::Trash)
                .label(t(L::HISTORY_DELETE))
                .disabled(selected == 0)
                .on_click(
                    cx.listener(|this, _: &ClickEvent, _, cx| this.delete_history_selected(cx)),
                ),
        )
        .into_any_element()
}

pub fn render(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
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
        tools = tools.child(
            div()
                .w(px(360.0))
                .h(px(size::CONTROL_FIELD))
                .px(px(space::S3))
                .flex()
                .items_center()
                .rounded(px(radius::CONTROL))
                .border_1()
                .border_color(ink.border)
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
        content = content.child(empty_body(&ink));
        return content.into_any_element();
    }

    content = content.child(header(&ink));

    let mut list = div()
        .id("history-list")
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_y_scrollbar()
        .flex()
        .flex_col();
    for entry in &entries {
        list = list.child(row(app, entry, &ink, cx));
    }
    content = content.child(list);

    let mut page = div()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col();
    page = page.child(content);
    if let Some(export) = app.history_export.as_ref() {
        page = page.child(export_overlay(
            export,
            app.selected_history_entries().len(),
            cx,
        ));
    }
    page.into_any_element()
}

/// 导出菜单：贴着顶条右侧的小面板，不再用居中大遮罩。
fn export_overlay(
    export: &HistoryExport,
    selected: usize,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let mut formats = div().flex().flex_col().gap(px(space::S2));
    // 固定显示顺序：SRT → TXT → ASS。BTreeSet 的字母序会把 ASS 顶到最前面。
    for format in ["srt", "txt", "ass"]
        .into_iter()
        .filter(|f| export.available.contains(*f))
    {
        let checked = export.formats.contains(format);
        let name = format.to_ascii_uppercase();
        let format = format.to_owned();
        formats = formats.child(
            Checkbox::new(ElementId::Name(format!("hist-menu-{format}").into()))
                .checked(checked)
                .label(name)
                .on_click(cx.listener(move |this, on: &bool, _, cx| {
                    this.toggle_history_export_format(&format, *on, cx)
                })),
        );
    }

    div()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .right(px(0.0))
        .bottom(px(0.0))
        // 透明背板：点空白处收菜单；面板是它的兄弟节点，点面板不会关。
        .child(
            div()
                .id("history-export-backdrop")
                .absolute()
                .top(px(0.0))
                .left(px(0.0))
                .right(px(0.0))
                .bottom(px(0.0))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.history_export = None;
                    cx.notify();
                })),
        )
        .child(
            div()
                .absolute()
                .top(px(space::S2))
                .right(px(space::S6))
                .w(px(260.0))
                .p(px(space::S4))
                .flex()
                .flex_col()
                .gap(px(space::S3))
                .rounded(px(radius::CARD))
                .border_1()
                .border_color(ink.border)
                .bg(ink.surface)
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
                        .flex()
                        .flex_col()
                        .gap(px(space::S2))
                        .child(
                            div()
                                .text_size(px(fs::META))
                                .text_color(ink.faint)
                                .child(t(L::HISTORY_EXPORT_FORMATS)),
                        )
                        .child(formats),
                )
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
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.history_export = None;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("history-export-confirm")
                                .primary()
                                .small()
                                .label(t(L::HISTORY_EXPORT))
                                .disabled(export.formats.is_empty())
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.pick_history_export_dir(cx)
                                })),
                        ),
                ),
        )
        .into_any_element()
}

fn empty_body(ink: &crate::design::Ink) -> AnyElement {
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
        .into_any_element()
}

/// `2026-11-07 15:23:43` → `11-07 15:23`；表头已经写了“时间”，年份不重复。
fn short_stamp(stamp: &str) -> String {
    stamp
        .get(5..16)
        .map(str::to_owned)
        .unwrap_or_else(|| stamp.to_owned())
}

fn header(ink: &crate::design::Ink) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(space::S4))
        .px(px(space::S3))
        .py(px(space::S2))
        .border_b_1()
        .border_color(ink.border)
        .child(div().w(px(24.0)))
        .child(div().w(px(24.0)))
        .child(cell(ink, 160.0, t(L::HISTORY_COL_TIME)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(t(L::HISTORY_COL_FILE)),
        )
        .child(cell(ink, 72.0, t(L::HISTORY_COL_LANG)))
        .child(cell(ink, 88.0, t(L::HISTORY_COL_DURATION)))
}

fn cell(ink: &crate::design::Ink, width: f32, label: &str) -> Div {
    div()
        .w(px(width))
        .flex_shrink_0()
        .text_size(px(fs::META))
        .text_color(ink.faint)
        .child(label.to_owned())
}

fn row(
    app: &OneAsrApp,
    entry: &crate::history::HistoryEntry,
    ink: &crate::design::Ink,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let id = entry.id.clone();
    let checked = app.history_checked.contains(&entry.id);
    let language = oneasr_core::lang::source_language_by_id(&entry.language)
        .map(|l| l.short)
        .unwrap_or("—");
    let duration = oneasr_core::format_process_ms((entry.media_sec * 1000.0).round() as u64);
    let (mode_icon, mode_label) = if entry.alignment {
        (IconName::TextAlignStart, t(L::HISTORY_MODE_ALIGN))
    } else {
        (IconName::AudioLines, t(L::HISTORY_MODE_TRANSCRIBE))
    };

    div()
        .id(ElementId::Name(format!("history-{}", entry.id).into()))
        .role(Role::ListItem)
        .aria_label(format!(
            "{} · {} · {}",
            entry.created_at, entry.name, entry.language
        ))
        .accessibility_id(format!("history-{}", entry.id))
        .flex()
        .items_center()
        .gap(px(space::S4))
        .px(px(space::S3))
        .py(px(space::S2))
        .border_b_1()
        .border_color(ink.border)
        .hover(|s| s.bg(ink.raised))
        .child(
            Checkbox::new(ElementId::Name(
                format!("history-check-{}", entry.id).into(),
            ))
            .checked(checked)
            .on_click(
                cx.listener(move |this, on: &bool, _, cx| {
                    this.toggle_history_checked(&id, *on, cx)
                }),
            ),
        )
        .child(
            HoverCard::new(ElementId::Name(format!("history-mode-{}", entry.id).into()))
                .trigger(
                    div()
                        .id(ElementId::Name(
                            format!("history-mode-trigger-{}", entry.id).into(),
                        ))
                        .w(px(24.0))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .aria_label(mode_label)
                        .child(Icon::new(mode_icon).small().text_color(ink.faint)),
                )
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.fg)
                        .child(mode_label),
                ),
        )
        .child(
            div()
                .w(px(160.0))
                .flex_shrink_0()
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .child(short_stamp(&entry.created_at)),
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
        .child(
            div()
                .w(px(72.0))
                .flex_shrink_0()
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .child(language.to_owned()),
        )
        .child(
            div()
                .w(px(88.0))
                .flex_shrink_0()
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .child(duration),
        )
        .into_any_element()
}

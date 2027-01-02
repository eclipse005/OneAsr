use std::rc::Rc;

use crate::ui::menu::{ContextMenuExt, OneAsrMenuItem};
use gpui_kit::assets::IconName;
use gpui_kit::base::{POPUP_PRIORITY, Positioner, Scrollbar, layer_priority, v_virtual_list};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::Input;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{ActiveTheme as _, Disableable, Icon, Sizable, ThemeStyled};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::{HistoryEvent, HistoryView, OneAsrApp};
use crate::design::tokens::{fs, layout, radius, size, space};
use crate::design::{Ink, ink, motion};
use crate::history::HistoryEntry;
use crate::i18n::{self, L, t};
use crate::ui::btn;

pub fn actions() -> Div {
    div()
}

pub(crate) fn render_view(
    view: &HistoryView,
    window: &mut Window,
    cx: &mut Context<HistoryView>,
) -> AnyElement {
    let ink = ink(cx);
    let state = view.state();
    let entries = state.filtered();
    let (visible_count, selected) = state.visible_and_selected_counts();

    let search = view.search_input().map(|input_state| {
        let focused = input_state.read(cx).focus_handle(cx).is_focused(window);
        div()
            .id("history-search")
            .test_support()
            .w_full()
            .max_w(px(340.0))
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

    // 内缩缝与页眉标题同一条响应式 gutter：搜索框左缘、日期标题与行首复选框
    // 落在同一竖线上；工具条底色与底边框仍铺满整行，列表通宽不套卡片。
    let width = layout::Width::from_px(f32::from(window.viewport_size().width));
    let gutter = width.gutter();

    let empty = entries.is_empty();
    let body: AnyElement = if empty {
        if state.search_active() {
            no_match_body(&ink, cx)
        } else {
            return empty_body(&ink, cx);
        }
    } else {
        history_list(view, &entries, selected >= 2, gutter, cx)
    };

    // 计数紧跟在搜索框右边（筛选时能立刻看到条数）；以前 justify_between 把它推到最右端，宽窗口下孤零零挂在边缘还会被裁掉。
    // 工具条本身通宽铺满（底色与 1px 底边框满行），只有内容按 gutter 内缩与标题对齐。
    let mut toolbar = div()
        .id("history-toolbar")
        .test_support()
        .w_full()
        .flex()
        .items_center()
        .gap(px(space::S3))
        .flex_shrink_0()
        .px(px(gutter))
        .pt(px(space::S4))
        .pb(px(space::S3))
        .bg(ink.bg)
        .border_b_1()
        .border_color(ink.border);
    if let Some(search) = search {
        toolbar = toolbar.child(search);
    }
    let mut summary = i18n::history_day_count(visible_count);
    if selected > 0 {
        summary.push_str(" · ");
        summary.push_str(&i18n::history_selected(selected));
    }
    toolbar = toolbar.child(
        div()
            .id("history-summary")
            .test_support()
            .flex_shrink_0()
            .text_size(px(fs::META))
            .text_color(ink.muted)
            .font_features(crate::design::tabular())
            .aria_label(summary.clone())
            .child(summary),
    );
    let all_checked = !empty && entries.iter().all(|e| state.checked().contains(&e.id));
    toolbar = toolbar.child(div().flex_1()).child(
        Checkbox::new("history-select-all")
            .checked(all_checked)
            .label(t(L::HISTORY_SELECT_ALL))
            .disabled(empty)
            .on_change(cx.listener(|this, on: &bool, window, cx| {
                this.focus().focus(window, cx);
                this.toggle_all(*on, cx);
            })),
    );
    let list = div()
        .relative()
        .flex_1()
        .min_w_0()
        .when(width.is_wide(), |d| d.min_w(px(layout::QUEUE_LIST_MIN_W)))
        .min_h_0()
        .flex()
        .flex_col()
        .bg(ink.surface)
        .child(toolbar)
        .child(body)
        .children(batch_bar(
            selected,
            !empty && !all_checked,
            &ink,
            window,
            cx,
        ));
    let workbench = div().size_full().min_h_0().flex().child(list);
    if width.is_wide() {
        let detail_w = if matches!(width, layout::Width::ExtraWide) {
            layout::DETAIL_PANEL_WIDE_W
        } else {
            layout::DETAIL_PANEL_W
        };
        workbench
            .child(
                div()
                    .w(px(detail_w))
                    .flex_shrink_0()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(detail(view, &entries, false, &ink, window, cx)),
            )
            .into_any_element()
    } else {
        workbench
            .flex_col()
            .when(selected == 1, |d| {
                d.child(detail(view, &entries, true, &ink, window, cx))
            })
            .into_any_element()
    }
}

#[derive(Clone)]
enum Line {
    Day {
        label: String,
        meta: String,
        /// 非首组：与上一组之间画一条 1px 分隔线（首组由工具条的底线分隔）。
        separated: bool,
    },
    Entry(Box<HistoryEntry>),
    /// 多选底部悬浮批量栏可见时的尾留白，避免长列表滚到底后末行被批量栏遮挡。
    Spacer,
}

const DAY_LINE_H: f32 = 40.0;
const ENTRY_LINE_H: f32 = 56.0;
const BATCH_BAR_SPACER_H: f32 = 72.0;

fn build_lines(entries: &[&HistoryEntry], batch_clearance: bool) -> Vec<Line> {
    let groups = crate::history::group_by_day(entries);
    // 只有一天时，工具条上的「N 条」和日头是同一句，日头不再复读。
    let show_count = groups.len() > 1;
    let mut lines = Vec::with_capacity(entries.len() + 5);
    for (ix, (day, group)) in groups.into_iter().enumerate() {
        lines.push(Line::Day {
            label: crate::i18n::history_day_label(&day),
            meta: if show_count {
                crate::i18n::history_day_count(group.len())
            } else {
                String::new()
            },
            separated: ix > 0,
        });
        for entry in group {
            lines.push(Line::Entry(Box::new(entry.clone())));
        }
    }
    if batch_clearance && !entries.is_empty() {
        lines.push(Line::Spacer);
    }
    lines
}

fn history_list(
    view: &HistoryView,
    entries: &[&HistoryEntry],
    batch_clearance: bool,
    gutter: f32,
    cx: &mut Context<HistoryView>,
) -> AnyElement {
    let lines: Rc<Vec<Line>> = Rc::new(build_lines(entries, batch_clearance));
    let sizes: Rc<Vec<Size<Pixels>>> = Rc::new(
        lines
            .iter()
            .map(|line| {
                let height = match line {
                    Line::Day { .. } => DAY_LINE_H,
                    Line::Entry(_) => ENTRY_LINE_H,
                    Line::Spacer => BATCH_BAR_SPACER_H,
                };
                size(px(0.0), px(height))
            })
            .collect(),
    );
    let for_rows = lines.clone();

    div()
        .id("history-list-wrap")
        // test_support 必须写在 track_focus 前面，观察层才能看见这个句柄。
        .test_support()
        .track_focus(view.focus())
        // 滚动条按最近的 relative 祖先锚定，否则会跨过工具栏分隔线。
        .relative()
        .key_context("History")
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .bg(ink(cx).surface)
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _: &MouseUpEvent, _, _| this.end_row_swipe()),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(|this, _: &MouseUpEvent, _, _| this.cancel_row_swipe()),
        )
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
                                Line::Day {
                                    label,
                                    meta,
                                    separated,
                                } => day_header(label, meta, *separated, gutter, &ink, cx)
                                    .into_any_element(),
                                Line::Entry(entry) => history_row(view, entry, gutter, &ink, cx),
                                Line::Spacer => {
                                    div().w_full().h(px(BATCH_BAR_SPACER_H)).into_any_element()
                                }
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

fn day_header(
    label: &str,
    meta: &str,
    separated: bool,
    gutter: f32,
    ink: &Ink,
    cx: &mut Context<HistoryView>,
) -> Div {
    div()
        .w_full()
        .h(px(DAY_LINE_H))
        // 左右内缩与工具条共用同一条 gutter 竖线，确保「全选」「N 条」与行尾操作同缘对齐。
        .pl(px(gutter))
        .pr(px(gutter))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(space::S3))
        .when(separated, |this| this.border_t_1().border_color(ink.border))
        // 菜单开着时点日头等于点在菜单外：收起目标行高亮（菜单本身由其屏障层处理关闭）。
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _: &MouseDownEvent, _, cx| this.clear_menu_target(cx)),
        )
        .child(
            div()
                .text_size(px(fs::BODY))
                .font_weight(FontWeight(600.0))
                .text_color(ink.fg)
                .child(label.to_owned()),
        )
        .when(!meta.is_empty(), |this| {
            this.child(
                div()
                    .text_size(px(fs::META))
                    .text_color(ink.faint)
                    .child(meta.to_owned()),
            )
        })
}

/// 行底色的优先级：右键菜单打开期间目标行最优先（hover 路径被菜单屏障截走，
/// 它只能靠常驻底色指方向），其次是已勾选（accent_soft 常驻），其余只有 hover 轻反馈。
/// 三种状态都只改底色，不碰边框宽度与内边距，布局不会跳。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowTone {
    MenuTarget,
    Checked,
    Idle,
}

fn row_tone(checked: bool, menu_active: bool) -> RowTone {
    if menu_active {
        RowTone::MenuTarget
    } else if checked {
        RowTone::Checked
    } else {
        RowTone::Idle
    }
}

fn history_row(
    view: &HistoryView,
    entry: &HistoryEntry,
    gutter: f32,
    ink: &Ink,
    cx: &mut Context<HistoryView>,
) -> AnyElement {
    let id = entry.id.clone();
    let checked = view.state().checked().contains(&entry.id);
    let row_chrome = crate::ui::policy::list_row_chrome(checked);
    let selected_count = view.state().checked().len();
    let batch_menu = checked && selected_count >= 2;
    let menu_active = view.menu_target() == Some(entry.id.as_str());
    let check = div()
        .id(ElementId::Name(format!("hist-check-{id}").into()))
        .test_support()
        .flex_shrink_0()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener({
                let id = id.clone();
                move |this, ev: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.focus().focus(window, cx);
                    if !ev.modifiers.shift {
                        this.on_row_swipe_down(&id, true, cx);
                    }
                }
            }),
        )
        .on_click(cx.listener({
            let id = id.clone();
            move |this, ev: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.on_row_click(&id, ev.modifiers().shift, true, cx);
            }
        }))
        .child(Checkbox::new(ElementId::Name(format!("hist-mark-{id}").into())).checked(checked));

    let ext = entry
        .source
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");
    let icon = if oneasr_core::media::is_video_ext(ext) {
        IconName::Video
    } else if entry.alignment {
        IconName::FileText
    } else {
        IconName::AudioLines
    };

    let facts = div()
        .flex()
        .items_center()
        .flex_shrink_0()
        .whitespace_nowrap()
        .child(chip(
            language_badge(&entry.language, oneasr_core::i18n::ui_lang()),
            ink,
        ));

    let open_dir = entry.dir.clone();
    let export_id = id.clone();
    let export = btn::icon(
        ElementId::Name(format!("hist-export-{id}").into()),
        IconName::Download,
        t(L::HISTORY_EXPORT_ONE),
    )
    .small()
    .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
        cx.stop_propagation();
        let _ = this.begin_export_one(&export_id, ev.position(), cx);
    }));
    div()
        .id(ElementId::Name(format!("hist-row-{id}").into()))
        .test_support()
        .relative()
        .w_full()
        // 高度必须等于列表槽位（ENTRY_LINE_H）：内容自然高度比槽位大，
        // 不定高时行框溢出压住下一行，鼠标贴边界时两行同时命中 hover。
        // 内容居中，定高后只是整体上移几像素，不裁字。
        .h(px(ENTRY_LINE_H))
        .flex()
        .items_center()
        .gap(px(space::S3))
        // 左右内缩与工具条、日期头共用同一条 gutter 竖线。
        // 已勾选行用浅强调底加 1px 内描边（与队列行同一套），不再画左侧色条。
        .pl(px(gutter))
        .pr(px(gutter))
        .py(px(space::S3))
        // 底色优先级见 row_tone：菜单目标行 raised、已勾选行 accent_soft；
        // 只有闲置行吃 hover 轻反馈，已勾选行 hover 时不被 raised 盖掉。
        .when(
            matches!(row_tone(checked, menu_active), RowTone::MenuTarget),
            |this| this.bg(ink.raised),
        )
        .when(
            matches!(row_tone(checked, menu_active), RowTone::Checked),
            |this| this.bg(ink.accent_soft),
        )
        .when(row_chrome.inset_border, |this| {
            this.child(
                div()
                    .absolute()
                    .inset_0()
                    .border_1()
                    .border_color(ink.accent.alpha(0.45)),
            )
        })
        .when(row_chrome.leading_bar_px > 0.0, |this| {
            this.child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .w(px(row_chrome.leading_bar_px))
                    .bg(ink.accent),
            )
        })
        .when(
            matches!(row_tone(checked, menu_active), RowTone::Idle),
            |this| this.hover(|style| style.bg(ink.row_hover)),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener({
                let id = id.clone();
                move |this, ev: &MouseDownEvent, window, cx| {
                    this.focus().focus(window, cx);
                    this.on_row_context_down(&id, ev.position, cx);
                }
            }),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener({
                let id = id.clone();
                move |this, ev: &MouseDownEvent, window, cx| {
                    this.focus().focus(window, cx);
                    if !ev.modifiers.shift {
                        this.on_row_swipe_down(
                            &id,
                            ev.modifiers.control || ev.modifiers.platform,
                            cx,
                        );
                    }
                }
            }),
        )
        .on_mouse_move(cx.listener({
            let id = id.clone();
            move |this, ev: &MouseMoveEvent, _, cx| {
                this.on_row_swipe_move(&id, ev.pressed_button == Some(MouseButton::Left), cx)
            }
        }))
        .on_click(cx.listener({
            let id = id.clone();
            move |this, ev: &ClickEvent, window, cx| {
                this.focus().focus(window, cx);
                this.on_row_click(
                    &id,
                    ev.modifiers().shift,
                    ev.modifiers().control || ev.modifiers().platform,
                    cx,
                );
            }
        }))
        .context_menu({
            let cancel = Rc::new(cx.listener(|this, _: &(), _, cx| this.clear_menu_target(cx)));
            let export_many: crate::ui::MenuHandler =
                Rc::new(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                    let at = this.menu_target_point().unwrap_or_else(|| ev.position());
                    this.clear_menu_target(cx);
                    let _ = this.begin_export_checked_at(at, cx);
                }));
            let remove_many: crate::ui::MenuHandler =
                Rc::new(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.clear_menu_target(cx);
                    this.on_delete_checked(window, cx);
                }));
            let export: crate::ui::MenuHandler = Rc::new(cx.listener({
                let id = id.clone();
                move |this, ev: &ClickEvent, _, cx| {
                    // 从右键按下处展开；菜单项自己的点击位置是兜底。
                    let at = this.menu_target_point().unwrap_or_else(|| ev.position());
                    this.clear_menu_target(cx);
                    let _ = this.begin_export_one(&id, at, cx);
                }
            }));
            let reveal: crate::ui::MenuHandler = Rc::new(cx.listener({
                let dir = open_dir.clone();
                move |this, _: &ClickEvent, _, cx| {
                    this.clear_menu_target(cx);
                    this.on_open_dir(&dir, cx)
                }
            }));
            let copy: crate::ui::MenuHandler = Rc::new(cx.listener({
                let dir = open_dir.clone();
                move |this, _: &ClickEvent, _, cx| {
                    this.clear_menu_target(cx);
                    this.on_copy_path(&dir, cx)
                }
            }));
            let remove: crate::ui::MenuHandler = Rc::new(cx.listener({
                let id = id.clone();
                move |this, _: &ClickEvent, window, cx| {
                    this.clear_menu_target(cx);
                    this.on_delete_entry(&id, window, cx)
                }
            }));
            let target = entry.clone();
            let edit: crate::ui::MenuHandler =
                Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.clear_menu_target(cx);
                    cx.emit(HistoryEvent::OpenSubtitle(id.clone()));
                }));
            move |menu, _, _| {
                let cancel = cancel.clone();
                let menu = menu.on_cancel(move |w, cx| cancel(&(), w, cx));
                if batch_menu {
                    let lang = oneasr_core::i18n::ui_lang();
                    let export_many = export_many.clone();
                    let remove_many = remove_many.clone();
                    return menu
                        .item(
                            OneAsrMenuItem::new(i18n::export_selected_in(lang, selected_count))
                                .icon(IconName::Download)
                                .on_click(move |e, w, cx| (*export_many)(e, w, cx)),
                        )
                        .item(OneAsrMenuItem::separator())
                        .item(
                            OneAsrMenuItem::new(i18n::delete_selected_in(lang, selected_count))
                                .icon(IconName::Trash)
                                .danger()
                                .on_click(move |e, w, cx| (*remove_many)(e, w, cx)),
                        );
                }
                let export = export.clone();
                let reveal = reveal.clone();
                let copy = copy.clone();
                let remove = remove.clone();
                let edit = edit.clone();
                menu.item(
                    OneAsrMenuItem::new(t(L::HISTORY_EDIT))
                        .icon(IconName::FileText)
                        .disabled(!crate::history::can_open_in_editor(&target))
                        .on_click(move |e, w, cx| (*edit)(e, w, cx)),
                )
                .item(
                    OneAsrMenuItem::new(t(L::HISTORY_EXPORT_ONE))
                        .icon(IconName::Download)
                        .on_click(move |e, w, cx| (*export)(e, w, cx)),
                )
                .item(
                    OneAsrMenuItem::new(t(L::TASK_OPEN_OUTPUT_DIR))
                        .icon(IconName::Folder)
                        .on_click(move |e, w, cx| (*reveal)(e, w, cx)),
                )
                .item(
                    OneAsrMenuItem::new(t(L::S_COPY_PATH))
                        .icon(IconName::Copy)
                        .on_click(move |e, w, cx| (*copy)(e, w, cx)),
                )
                .item(OneAsrMenuItem::separator())
                .item(
                    OneAsrMenuItem::new(t(L::HISTORY_DELETE))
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
                        .text_ellipsis()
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
                            entry_total_ms(entry),
                            Some(entry.media_sec),
                        )),
                ),
        )
        .child(facts)
        .child(
            div()
                .flex_shrink_0()
                .whitespace_nowrap()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(short_stamp(&entry.created_at)),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S3))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(export),
        )
        .into_any_element()
}

fn pill(text: String, ink: &Ink) -> Div {
    div()
        .px(px(space::S2))
        .py(px(2.))
        .bg(ink.surface)
        .border_1()
        .border_color(ink.border)
        .rounded(px(radius::PILL))
        .text_size(px(fs::META))
        .text_color(ink.muted)
        .flex_shrink_0()
        .child(text)
}

fn accent_pill(text: String, ink: &Ink) -> Div {
    div()
        .px(px(space::S2))
        .py(px(2.))
        .bg(ink.accent_soft)
        .rounded(px(radius::PILL))
        .text_size(px(fs::META))
        .font_weight(FontWeight(500.))
        .text_color(ink.accent_fg)
        .flex_shrink_0()
        .child(text)
}

fn speed_pill(text: String, ink: &Ink) -> Div {
    div()
        .px(px(space::S1))
        .py(px(1.))
        .bg(ink.hover)
        .rounded(px(radius::PILL))
        .text_size(px(fs::META))
        .text_color(ink.muted)
        .flex_shrink_0()
        .child(text)
}

fn formats(rows: &[&HistoryEntry], regen_note: bool, ink: &Ink) -> Div {
    // 导出菜单允许跳过缺少格式的记录，摘要只展示每条都能导出的格式。
    let mut common = crate::history::available_formats(rows);
    for entry in rows {
        let available = crate::history::available_formats(&[entry]);
        common.retain(|ext| available.contains(ext));
    }
    let label = if rows.len() == 1 {
        L::HISTORY_FORMATS
    } else {
        L::HISTORY_COMMON
    };
    let pills = div()
        .flex()
        .flex_wrap()
        .gap(px(space::S1))
        .when(common.is_empty(), |d| d.child(chip("—".into(), ink)))
        .children(common.into_iter().map(|ext| pill(ext.to_uppercase(), ink)));
    let content = div()
        .flex()
        .flex_col()
        .gap(px(space::S1))
        .child(pills)
        .when(regen_note, |d| {
            d.child(chip(t(L::HISTORY_REGEN).into(), ink))
        });
    crate::ui::kv_section(t(label), content, ink)
}

fn detail(
    view: &HistoryView,
    visible: &[&HistoryEntry],
    strip: bool,
    ink: &Ink,
    window: &mut Window,
    cx: &mut Context<HistoryView>,
) -> AnyElement {
    use crate::app::task::{format_bytes, format_duration};
    let id = if strip {
        "history-detail-strip"
    } else {
        "history-detail"
    };
    let detail_scroll = view.detail_scroll();
    let wrap = |content: AnyElement| {
        div()
            .id(id)
            .test_support()
            .relative()
            .w_full()
            .min_h_0()
            .flex()
            .flex_col()
            .when(strip, |d| d.max_h(px(210.)).flex_shrink_0().border_t_1())
            .when(!strip, |d| d.flex_1().border_l_1())
            .border_color(ink.border)
            .bg(ink.raised)
            .child(
                div()
                    .id("history-detail-scroll")
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .track_scroll(detail_scroll)
                    .child(content),
            )
            .child(Scrollbar::vertical(detail_scroll))
            .into_any_element()
    };
    let selected = view.state().selected_entries();
    let n = selected.len();
    let lang = oneasr_core::i18n::ui_lang();
    let body = div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .pl(px(if strip { space::S3 } else { space::S4 }))
        .pr(px(if strip {
            space::S3
        } else {
            size::SCROLLBAR_GUTTER + space::S2
        }))
        .py(px(if strip { space::S3 } else { space::S4 }))
        .gap(px(space::S3))
        .text_color(ink.fg)
        .text_size(px(fs::BODY))
        .opacity(motion::inspector_opacity(id, n, window, cx));
    let title = div()
        .text_size(px(fs::CARD_TITLE))
        .font_weight(FontWeight(600.))
        .text_color(ink.fg)
        .child(if n > 1 {
            i18n::history_selection_title(lang, n)
        } else {
            t(L::HISTORY_DETAIL).to_owned()
        });
    if let [e] = selected.as_slice() {
        let kind_badge = if e.alignment {
            accent_pill(t(L::HISTORY_ALIGN).into(), ink)
        } else {
            pill(t(L::SCR_QUEUE).into(), ink)
        };
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(space::S2))
            .child(title)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .child(kind_badge)
                    .when(strip, |d| {
                        d.child(
                            btn::icon("history-detail-close", IconName::X, t(L::CLOSE))
                                .xsmall()
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.clear_checked(cx);
                                })),
                        )
                    }),
            );
        let facts = format!(
            "{} · {} · {}",
            facts_line(e),
            language_badge(&e.language, lang),
            e.created_at
        );
        let body = body
            .child(header)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(space::S1))
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .text_size(px(fs::BODY))
                            .font_weight(FontWeight(500.))
                            .text_color(ink.fg)
                            .child(e.name.clone()),
                    )
                    .child(chip(facts, ink).font_features(crate::design::tabular())),
            )
            .child(single_actions(
                e,
                view.editable(),
                ink,
                crate::ui::policy::history_primaries(visible.len(), n).detail_export,
                cx,
            ));
        return wrap(
            if strip {
                body
            } else {
                run_details(
                    body,
                    e,
                    view.preview(),
                    view.selected_timeline_source(),
                    ink,
                    cx,
                )
            }
            .into_any_element(),
        );
    }
    let rows = if n == 0 { visible } else { &selected };
    let aligned = rows.iter().filter(|e| e.alignment).count();
    let transcribed = rows.len() - aligned;
    let kinds = div()
        .flex()
        .flex_wrap()
        .gap(px(space::S2))
        .when(transcribed > 0, |d| {
            d.child(pill(format!("{} {transcribed}", t(L::SCR_QUEUE)), ink))
        })
        .when(aligned > 0, |d| {
            d.child(accent_pill(
                format!("{} {aligned}", t(L::HISTORY_ALIGN)),
                ink,
            ))
        });
    let duration = format_duration(rows.iter().map(|e| e.media_sec).sum());
    if n == 0 {
        return wrap(
            body.id("history-detail-empty")
                .test_support()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(space::S1))
                        .child(title)
                        .child(chip(t(L::HISTORY_GUIDE).into(), ink)),
                )
                .child(crate::ui::kv_section(
                    t(L::HISTORY_VISIBLE),
                    div()
                        .text_size(px(fs::BODY))
                        .text_color(ink.fg)
                        .font_features(crate::design::tabular())
                        .child(rows.len().to_string()),
                    ink,
                ))
                .child(crate::ui::kv_section(
                    t(L::HISTORY_DURATION),
                    div()
                        .text_size(px(fs::BODY))
                        .text_color(ink.fg)
                        .font_features(crate::design::tabular())
                        .child(duration),
                    ink,
                ))
                .child(kinds)
                .into_any_element(),
        );
    }
    let bytes = rows
        .iter()
        .fold(0u64, |sum, e| sum.saturating_add(e.size_bytes));
    wrap(
        body.id("history-detail-multi")
            .test_support()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(space::S1))
                    .child(title)
                    .child(
                        chip(format!("{} · {duration}", format_bytes(bytes)), ink)
                            .font_features(crate::design::tabular()),
                    ),
            )
            .child(kinds)
            .child(formats(rows, false, ink))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(space::S2))
                    .child(
                        btn::secondary("history-detail-multi-export")
                            .small()
                            .icon(IconName::Download)
                            .bg(ink.surface)
                            .border_color(ink.control)
                            .label(i18n::export_selected_in(lang, n))
                            .on_click(cx.listener(|this, ev: &ClickEvent, _, cx| {
                                this.begin_export_checked_at(ev.position(), cx);
                            })),
                    )
                    .child(
                        btn::danger_ghost("history-detail-multi-delete")
                            .small()
                            .icon(IconName::Trash)
                            .label(i18n::delete_selected_in(lang, n))
                            .on_click(cx.listener(|this, _: &ClickEvent, w, cx| {
                                this.on_delete_checked(w, cx)
                            })),
                    )
                    .child(
                        btn::ghost("history-detail-multi-clear")
                            .small()
                            .text_color(ink.muted)
                            .label(t(L::HISTORY_CLEAR))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.clear_checked(cx);
                            })),
                    ),
            )
            .into_any_element(),
    )
}

fn single_actions(
    e: &HistoryEntry,
    editable: bool,
    ink: &Ink,
    export_primary: bool,
    cx: &mut Context<HistoryView>,
) -> Div {
    let export = e.id.clone();
    let edit = e.id.clone();
    let delete = e.id.clone();
    let dir = e.dir.clone();
    let path = dir.clone();
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(space::S1))
        .child(
            btn::commit("history-detail-export", export_primary)
                .small()
                .icon(IconName::Download)
                .label(t(L::HISTORY_EXPORT_MORE))
                .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                    this.begin_export_one(&export, ev.position(), cx);
                })),
        )
        .child(
            btn::secondary("history-detail-edit")
                .small()
                .icon(IconName::FileText)
                .bg(ink.surface)
                .border_color(ink.control)
                .label(t(L::HISTORY_EDIT))
                .disabled(!editable)
                .when(!editable, |b| b.tooltip(t(L::HISTORY_NO_EDIT)))
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                    cx.emit(HistoryEvent::OpenSubtitle(edit.clone()))
                })),
        )
        .child(
            btn::icon(
                "history-detail-reveal",
                IconName::Folder,
                t(L::TASK_OPEN_OUTPUT_DIR),
            )
            .small()
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.on_open_dir(&dir, cx))),
        )
        .child(
            btn::icon(
                "history-detail-copy-path",
                IconName::Copy,
                t(L::S_COPY_PATH),
            )
            .small()
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.on_copy_path(&path, cx))),
        )
        .child(
            btn::danger_icon(
                "history-detail-delete",
                IconName::Trash,
                t(L::HISTORY_DELETE),
            )
            .small()
            .on_click(
                cx.listener(move |this, _: &ClickEvent, w, cx| {
                    this.on_delete_entry(&delete, w, cx)
                }),
            ),
        )
}

/// 详情页「模型组合」文案：
/// 有来源快照按实际 PipelinePlan 快照展示（无需时间轴 / 内置时间轴 / 外置短名）；
/// 旧记录缺字段时不凭当前设置猜测，也不把旧配置里的 aligner_model 当成已用模型——
/// 文稿对齐固定 CTC 是管线不变式，普通转写只展示记录里的转写模型。
pub(crate) fn history_stack_label(
    e: &HistoryEntry,
    timing_source: Option<crate::history::TimelineSourceSnapshot>,
    lang: oneasr_core::i18n::UiLang,
) -> String {
    use crate::history::TimelineSourceSnapshot;
    use oneasr_core::ModelId;

    let asr_label = if e.alignment {
        String::new()
    } else {
        match e.asr_model.to_ascii_lowercase().as_str() {
            "0.6b" => Some(ModelId::Qwen3Asr06B),
            "1.7b" => Some(ModelId::Qwen3Asr17B),
            _ => ModelId::try_parse_asr(&e.asr_model),
        }
        .map(|m| m.label(lang).to_owned())
        .unwrap_or_else(|| e.asr_model.clone())
    };
    let timing_label = match timing_source {
        Some(TimelineSourceSnapshot::None) => L::TIMING_NONE.get(lang).to_owned(),
        Some(TimelineSourceSnapshot::Native) => L::MODELS_BADGE_NATIVE_TIMING.get(lang).to_owned(),
        Some(TimelineSourceSnapshot::External { model }) => model.short_label().to_owned(),
        None if e.alignment => ModelId::OmniAsrCtc300M.short_label().to_owned(),
        None => String::new(),
    };
    [asr_label, timing_label]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

fn run_details(
    mut body: Div,
    e: &HistoryEntry,
    preview: Option<&crate::history::HistoryPreview>,
    timeline_source: Option<crate::history::TimelineSourceSnapshot>,
    ink: &Ink,
    cx: &mut Context<HistoryView>,
) -> Div {
    let lang = oneasr_core::i18n::ui_lang();
    if let Some(p) = preview.filter(|p| !p.lines.is_empty()) {
        let id = e.id.clone();
        body =
            body.child(
                div()
                    .id("history-detail-preview")
                    .test_support()
                    .flex()
                    .flex_col()
                    .gap(px(space::S1))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(space::S2))
                            .child(chip(t(L::HISTORY_PREVIEW).into(), ink))
                            .child(pill(p.format.clone(), ink))
                            .child(div().flex_1())
                            .child(
                                btn::icon(
                                    "history-detail-copy-text",
                                    IconName::Copy,
                                    t(L::HISTORY_COPY),
                                )
                                .xsmall()
                                .on_click(cx.listener(
                                    move |this, _: &ClickEvent, _, cx| this.copy_text(&id, cx),
                                )),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .bg(ink.surface)
                            .border_1()
                            .border_color(ink.border)
                            .rounded(px(radius::CONTROL))
                            .p(px(space::S3))
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .text_size(px(fs::META))
                            .line_height(relative(fs::LINE_META))
                            .text_color(ink.fg)
                            .children(p.lines.iter().map(|line| {
                                div().w_full().min_w_0().truncate().child(line.clone())
                            }))
                            .when(p.truncated, |d| d.child(chip("…".into(), ink))),
                    ),
            );
    }
    let stack = history_stack_label(e, timeline_source, lang);
    let params = [
        match e.preset.as_str() {
            "short" => t(L::S_SEG_SHORT),
            "loose" => t(L::S_SEG_LOOSE),
            "standard" => t(L::S_SEG_NORMAL),
            v => v,
        },
        match e.script.as_str() {
            "simplified" => t(L::S_HAN_SIMPLIFIED),
            "traditional" => t(L::S_HAN_TRADITIONAL),
            "original" => "",
            v => v,
        },
        if e.beautify { t(L::POLISHED) } else { "" },
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" · ");
    let ms = entry_total_ms(e);
    let peak = e.stages.iter().map(|(_, ms)| *ms).max().unwrap_or(0).max(1);
    let total = div()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .child(i18n::process_ms(ms))
        .children(
            crate::app::task::realtime_factor_label(Some(e.media_sec), ms, lang)
                .map(|s| speed_pill(s, ink)),
        );
    let stages = div()
        .id("history-detail-stages")
        .test_support()
        .flex()
        .flex_col()
        .gap(px(space::S2))
        .font_features(crate::design::tabular())
        .child(total)
        .children(e.stages.iter().map(|(label, time)| {
            let busiest = *time == peak && *time > 0;
            div()
                .flex()
                .flex_col()
                .gap(px(space::S1))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .text_size(px(fs::META))
                        .child(
                            div()
                                .text_color(if busiest { ink.fg } else { ink.muted })
                                .font_weight(if busiest {
                                    FontWeight(500.)
                                } else {
                                    FontWeight(400.)
                                })
                                .child(label.clone()),
                        )
                        .child(
                            div()
                                .text_color(if busiest { ink.accent } else { ink.fg })
                                .font_weight(if busiest {
                                    FontWeight(600.)
                                } else {
                                    FontWeight(400.)
                                })
                                .child(i18n::process_ms(*time)),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(3.))
                        .rounded_full()
                        .bg(ink.hover)
                        .overflow_hidden()
                        .child(
                            div()
                                .h_full()
                                .rounded_full()
                                .w(relative(*time as f32 / peak as f32))
                                .bg(if busiest {
                                    ink.accent
                                } else {
                                    ink.muted.alpha(0.35)
                                }),
                        ),
                )
        }));
    body.when(!stack.is_empty(), |d| {
        d.child(crate::ui::kv_section(
            t(L::QUEUE_MODEL_STACK),
            div()
                .id("history-model-stack")
                .test_support()
                .min_w_0()
                .text_size(px(fs::BODY))
                .text_color(ink.fg)
                .aria_label(stack.clone())
                .child(stack.clone()),
            ink,
        ))
    })
    .when(!params.is_empty(), |d| {
        d.child(crate::ui::kv_text(t(L::HISTORY_PARAMS), params, ink))
    })
    .child(formats(&[e], e.has_timeline, ink))
    .when(ms > 0 || !e.stages.is_empty(), |d| {
        d.child(crate::ui::kv_section(t(L::HISTORY_STAGES), stages, ink))
    })
    .child(crate::ui::kv_section(
        t(L::HISTORY_SOURCE),
        div()
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .text_size(px(fs::META))
            .text_color(ink.muted)
            .child(e.source.display().to_string()),
        ink,
    ))
}

fn batch_bar(
    count: usize,
    can_select_all: bool,
    ink: &Ink,
    window: &mut Window,
    cx: &mut Context<HistoryView>,
) -> Option<AnyElement> {
    let visible = count >= 2;
    let sample = motion::presence_sample(
        "history-batch-bar-presence",
        visible,
        cx.theme().motion_tokens().duration_normal,
        window,
        cx,
    );
    let offset = motion::overlay_slide_offset(
        "history-batch-bar-presence",
        visible,
        sample.should_render(),
        cx.theme()
            .motion_tokens()
            .distance_medium
            .to_pixels(window.rem_size()),
        window,
        cx,
    );
    let cache = window.use_keyed_state("history-batch-bar-snapshot", cx, |_, _| {
        std::cell::RefCell::new((0usize, false))
    });
    if visible {
        *cache.read(cx).borrow_mut() = (count, can_select_all);
    }
    if !sample.should_render() {
        return None;
    }
    let (count, can_select_all) = *cache.read(cx).borrow();
    let count_label = i18n::history_selected(count);

    let bar_base = div()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .px(px(space::S3))
        .py(px(6.0))
        .rounded(px(radius::PANEL))
        .bg(ink.surface)
        .border_1()
        .border_color(ink.border)
        .shadow_lg()
        .opacity(sample.progress)
        .relative()
        .top(offset);

    let bar: AnyElement = if visible {
        bar_base
            .id("history-batch-bar")
            .test_support()
            .occlude()
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .id("history-batch-count")
                    .test_support()
                    .px(px(space::S2))
                    .py(px(2.0))
                    .rounded(px(radius::PILL))
                    .bg(ink.accent_soft)
                    .text_size(px(fs::META))
                    .font_weight(FontWeight(600.0))
                    .text_color(ink.accent_fg)
                    .child(count_label),
            )
            .when(can_select_all, |d| {
                d.child(
                    btn::ghost("history-batch-select-all")
                        .small()
                        .label(t(L::QUEUE_SELECT_ALL))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.toggle_all(true, cx);
                        })),
                )
            })
            .child(div().w(px(1.0)).h(px(16.0)).bg(ink.border))
            .child(
                btn::commit(
                    "history-batch-export",
                    crate::ui::policy::history_primaries(count, count).batch_export,
                )
                .small()
                .label(t(L::HISTORY_BATCH_EXPORT))
                .icon(IconName::Download)
                .on_click(cx.listener(|this, ev: &ClickEvent, _, cx| {
                    this.begin_export_checked_at(ev.position(), cx);
                })),
            )
            .child(
                btn::danger_ghost("history-batch-delete")
                    .small()
                    .label(t(L::HISTORY_BATCH_DELETE))
                    .icon(IconName::Trash)
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, w, cx| this.on_delete_checked(w, cx)),
                    ),
            )
            .child(
                btn::icon(
                    "history-batch-clear",
                    IconName::X,
                    t(L::QUEUE_CLEAR_SELECTION),
                )
                .small()
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.clear_checked(cx);
                })),
            )
            .into_any_element()
    } else {
        // 退场期间只绘制静态影子，不挂交互或角色，避免拦下鼠标与键盘事件。
        bar_base
            .id("history-batch-bar-exiting")
            .test_support()
            .child(
                div()
                    .px(px(space::S2))
                    .py(px(2.0))
                    .rounded(px(radius::PILL))
                    .bg(ink.accent_soft)
                    .text_size(px(fs::META))
                    .font_weight(FontWeight(600.0))
                    .text_color(ink.accent_fg)
                    .child(count_label),
            )
            .into_any_element()
    };

    Some(
        div()
            .absolute()
            .bottom(px(20.0))
            .left(px(space::S4))
            .right(px(space::S4))
            .flex()
            .justify_center()
            .child(bar)
            .into_any_element(),
    )
}

fn facts_line(entry: &HistoryEntry) -> String {
    let mut parts = Vec::new();
    if entry.size_bytes > 0 {
        parts.push(crate::app::task::format_bytes(entry.size_bytes));
    }
    parts.push(crate::app::task::format_duration(entry.media_sec).to_string());

    parts.join(" · ")
}

/// 历史行与详情面板共用的总耗时：阶段之和与 process_sec 都四舍五入到毫秒。
fn entry_total_ms(entry: &HistoryEntry) -> u64 {
    entry
        .stages
        .iter()
        .map(|(_, ms)| *ms)
        .sum::<u64>()
        .max((entry.process_sec * 1000.0).round() as u64)
}

/// 历史页的语言徽标：同一界面语言下统一用大写语言代码（自动检测仍走本地化标签），
/// 不再出现 zh 界面下「中文 / EN」混排。
fn language_badge(id: &str, lang: oneasr_core::i18n::UiLang) -> String {
    if oneasr_core::lang::is_auto_language(id) {
        return i18n::source_language_short(id, lang);
    }
    oneasr_core::lang::source_language_by_id(id)
        .map(|language| language.id.to_uppercase())
        .unwrap_or_else(|| id.to_uppercase())
}

fn chip(text: String, ink: &Ink) -> Div {
    div()
        .text_size(px(fs::META))
        .text_color(ink.muted)
        .child(text)
}

struct ExportFocusTrack {
    was_open: std::cell::Cell<bool>,
    previous: std::cell::RefCell<Option<FocusHandle>>,
}

/// 历史导出浮层：在展开点处长出来。外层容器（见 ui::render）钉在
/// 展开点上，这里只管内容与开合。
///
/// 打开与退场彻底分离：逻辑打开才挂活动 `Popover`（焦点、角色、命中、外部点击关闭都在它身上）；
/// 逻辑关闭当帧卸载活动层，退场期间只画无角色、无交互、不遮挡的最后一次快照，静止后清掉快照。
pub(crate) fn export_popover(
    app: &OneAsrApp,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Option<(Point<Pixels>, AnyElement)> {
    let (current, fallback_focus) = {
        let view = app.history_view().read(cx);
        (
            view.state().export().map(|e| {
                (
                    view.export_anchor(),
                    e.formats.clone(),
                    e.available.clone(),
                    e.ids.len(),
                )
            }),
            view.focus().clone(),
        )
    };
    let open = current.is_some();
    let sample = motion::presence_sample(
        "history-export-presence",
        open,
        cx.theme().motion_tokens().duration_normal,
        window,
        cx,
    );
    let offset = motion::overlay_slide_offset(
        "history-export-presence",
        open,
        sample.should_render(),
        -cx.theme()
            .motion_tokens()
            .distance_medium
            .to_pixels(window.rem_size()),
        window,
        cx,
    );
    let effective_open = open || sample.should_render();
    let progress = sample.progress;

    type ExportSnapshot = (
        Point<Pixels>,
        std::collections::BTreeSet<String>,
        std::collections::BTreeSet<String>,
        usize,
    );
    let cache = window.use_keyed_state("history-export-snapshot", cx, |_, _| {
        std::cell::RefCell::new(None::<ExportSnapshot>)
    });
    let origin_probe = window.use_keyed_state("history-export-panel-origin", cx, |_, _| {
        std::cell::Cell::new(None::<Point<Pixels>>)
    });
    let focus_track =
        window.use_keyed_state("history-export-focus-track", cx, |_, _| ExportFocusTrack {
            was_open: std::cell::Cell::new(false),
            previous: std::cell::RefCell::new(None),
        });

    let was_open = focus_track.read(cx).was_open.replace(open);
    if open && !was_open {
        focus_track.read(cx).previous.replace(window.focused(cx));
    } else if !open && was_open {
        // 活动 Popover 在逻辑关闭当帧卸载，不会走它自身的受控关闭还焦点流程；
        // 这里延迟把焦点还给打开前的目标（不在树里则回历史列表句柄），避免焦点悬空。
        let previous = focus_track.read(cx).previous.borrow_mut().take();
        window.defer(cx, move |window, cx| {
            if let Some(prev) = previous.filter(|f| f.is_rendered(window)) {
                prev.focus(window, cx);
            } else {
                fallback_focus.focus(window, cx);
            }
        });
    }

    if !effective_open {
        // 退场播完：清理最后一次快照与量测缓存，不残留实体/焦点状态。
        cache.read(cx).take();
        origin_probe.read(cx).set(None);
        return None;
    }

    if !open {
        // 纯绘制退场层：不用 Popover、不用 Popup、不 occlude、不挂 Role/按钮/点击/焦点/悬停，
        // 控件影子只留 id 与 aria_disabled(true)，让底层控件真实命中。
        let Some(snapshot) = cache.read(cx).borrow().clone() else {
            cache.read(cx).take();
            return None;
        };
        let (anchor, formats, available, selected) = snapshot;
        let base_origin = origin_probe.read(cx).get()?;
        let ink = ink(cx);
        let mut grid = div().grid().grid_cols(2).gap(px(space::S2));
        for format in ["srt", "vtt", "txt", "ass", "lrc", "json"]
            .into_iter()
            .filter(|f| available.contains(*f))
        {
            let checked = formats.contains(format);
            let name = format.to_ascii_uppercase();
            grid = grid.child(
                div()
                    .id(ElementId::Name(format!("history-fmt-{format}").into()))
                    .test_support()
                    .aria_disabled(true)
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .child(
                        div()
                            .size(px(14.0))
                            .flex_shrink_0()
                            .rounded(px(3.0))
                            .border_1()
                            .border_color(if checked { ink.accent } else { ink.control })
                            .bg(if checked { ink.accent } else { ink.surface })
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(checked, |this| {
                                this.child(
                                    Icon::new(IconName::Check)
                                        .size(px(10.0))
                                        .text_color(ink.surface),
                                )
                            }),
                    )
                    .child(name),
            );
        }
        let exit_panel = div()
            .id("history-export-panel")
            .test_support()
            .w(px(184.0))
            .flex()
            .flex_col()
            .gap(px(space::S2))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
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
                            .text_color(ink.faint)
                            .child(i18n::history_selected(selected)),
                    ),
            )
            .child(grid)
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(space::S2))
                    .child(
                        div()
                            .id("history-export-cancel")
                            .test_support()
                            .aria_disabled(true)
                            .h(px(size::CONTROL_ROW))
                            .px(px(space::S2))
                            .rounded(px(radius::CONTROL))
                            .flex()
                            .items_center()
                            .text_size(px(fs::META))
                            .text_color(ink.muted)
                            .child(t(L::HISTORY_EXPORT_CANCEL)),
                    )
                    .child(
                        div()
                            .id("history-export-confirm")
                            .test_support()
                            .aria_disabled(true)
                            .h(px(size::CONTROL_ROW))
                            .px(px(space::S2))
                            .rounded(px(radius::CONTROL))
                            .flex()
                            .items_center()
                            .text_size(px(fs::META))
                            .font_weight(FontWeight(500.0))
                            .text_color(ink.fg)
                            .child(t(L::HISTORY_EXPORT)),
                    ),
            )
            .opacity(progress)
            .relative()
            .top(offset);

        // p_3 内边距（0.75rem）：把内层面板原点反推回外层表面原点，退场首帧与末次打开帧像素对齐。
        let pad = window.rem_size() * 0.75;
        let surface_origin = point(base_origin.x - pad, base_origin.y - pad);
        let exit_surface = div()
            .top_0()
            .left_0()
            .popover_style(cx)
            .p_3()
            .child(exit_panel);
        let el = deferred(
            Positioner::corner(Anchor::TopLeft, surface_origin)
                .margin(px(0.))
                .child(exit_surface),
        )
        .with_priority(layer_priority(POPUP_PRIORITY))
        .into_any_element();
        return Some((anchor, el));
    }

    if let Some(current) = current {
        cache.read(cx).replace(Some(current));
    }
    let (anchor, formats, available, selected) = cache.read(cx).borrow().clone()?;
    type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
    type BoolHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;
    type OpenHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;
    let items: Vec<(String, bool, BoolHandler)> = ["srt", "vtt", "txt", "ass", "lrc", "json"]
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
        // 只有「关」需要处理：开合由各入口按钮直接写状态，浮层点外部关闭时走这里。
        if !*open {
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
    let origin_for_paint = origin_probe.clone();
    Some((
        anchor,
        Popover::new("history-export-popover")
            .anchor(Anchor::TopRight)
            .open(open)
            .on_open_change(move |open, window, cx| on_open(open, window, cx))
            .trigger(
                btn::secondary("history-export-anchor")
                    .w(px(1.))
                    .h(px(1.))
                    .p(px(0.))
                    .opacity(0.),
            )
            .content(move |_, _, cx| {
                let ink = ink(cx);
                // 格式两列排：一列清单又高又窄，浮层显得空。
                let mut grid = div().grid().grid_cols(2).gap(px(space::S2));
                for (format, checked, handler) in &items {
                    let name = format.to_ascii_uppercase();
                    let handler = handler.clone();
                    grid = grid.child(
                        Checkbox::new(ElementId::Name(format!("history-fmt-{format}").into()))
                            .checked(*checked)
                            .label(name)
                            .disabled(!open)
                            .when(open, |el| {
                                el.on_change(move |on, window, cx| handler(on, window, cx))
                            }),
                    );
                }
                div()
                    .id("history-export-panel")
                    .test_support()
                    // 不再自带内边距：Popover 表面已有 p_3，双层内边距是又宽又空的来源。
                    .w(px(184.0))
                    .flex()
                    .flex_col()
                    .gap(px(space::S2))
                    .when(open, |el| {
                        el.on_key_down({
                            let escape = escape.clone();
                            move |ev: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                                escape(ev, window, cx)
                            }
                        })
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(space::S2))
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
                                    .text_color(ink.faint)
                                    .child(i18n::history_selected(selected)),
                            ),
                    )
                    .child(grid)
                    .child(
                        canvas(
                            {
                                let origin_for_paint = origin_for_paint.clone();
                                move |b, _, cx| {
                                    origin_for_paint
                                        .read(cx)
                                        .set(Some(point(b.origin.x, b.origin.y - offset)));
                                }
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(space::S2))
                            .child(
                                btn::ghost("history-export-cancel")
                                    .small()
                                    .label(t(L::HISTORY_EXPORT_CANCEL))
                                    .disabled(!open)
                                    .when(open, |el| {
                                        el.on_click({
                                            let cancel = cancel.clone();
                                            move |e, w, cx| cancel(e, w, cx)
                                        })
                                    }),
                            )
                            .child(
                                btn::primary("history-export-confirm")
                                    .small()
                                    .label(t(L::HISTORY_EXPORT))
                                    .disabled(!open || formats.is_empty())
                                    .when(open, |el| {
                                        el.on_click({
                                            let confirm = confirm.clone();
                                            move |e, w, cx| confirm(e, w, cx)
                                        })
                                    }),
                            ),
                    )
                    .opacity(progress)
                    .relative()
                    .top(offset)
            })
            .into_any_element(),
    ))
}

/// 空态不套大卡片：图标、标题、一行必要提示与主操作在页面底上居中即可。
fn centered_empty(content: Div) -> AnyElement {
    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .px(px(space::S4))
        .child(content)
        .into_any_element()
}

fn empty_body(ink: &crate::design::Ink, cx: &mut Context<HistoryView>) -> AnyElement {
    centered_empty(crate::ui::empty_content(
        ink,
        "history-empty-title",
        IconName::FolderClock,
        t(L::HISTORY_EMPTY),
        t(L::HISTORY_EMPTY_HINT),
        btn::primary("history-go-queue")
            .icon(IconName::ListChecks)
            .label(t(L::GUIDE_GO_QUEUE))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.on_go_queue(cx);
            }))
            .into_any_element(),
    ))
}

fn no_match_body(ink: &crate::design::Ink, cx: &mut Context<HistoryView>) -> AnyElement {
    centered_empty(crate::ui::empty_content(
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
    ))
}

fn short_stamp(stamp: &str) -> String {
    stamp
        .get(5..16)
        .map(str::to_owned)
        .unwrap_or_else(|| stamp.to_owned())
}

#[cfg(test)]
mod tests {
    use super::{
        Line, RowTone, build_lines, entry_total_ms, language_badge, row_tone, short_stamp,
    };
    use crate::history::HistoryEntry;
    use std::path::PathBuf;

    #[test]
    fn stack_label_uses_plan_snapshot_and_never_guesses_legacy_from_settings() {
        use crate::history::TimelineSourceSnapshot as S;
        use oneasr_core::ModelId;
        use oneasr_core::i18n::UiLang;

        let mut e = entry("a", "2026-11-25");
        e.asr_model = ModelId::Qwen3Asr06B.as_str().to_owned();
        e.aligner_model = ModelId::OmniAsrCtc300M.as_str().to_owned();
        e.alignment = false;
        // 即使旧 aligner_model 写的是 CTC，快照说 Ultra 就展示 Ultra；快照说内置就不展示 CTC。
        assert_eq!(
            super::history_stack_label(
                &e,
                Some(S::External {
                    model: ModelId::QwenAlignUltra
                }),
                UiLang::En
            ),
            "Qwen3-ASR 0.6B · Ultra"
        );
        assert_eq!(
            super::history_stack_label(&e, Some(S::Native), UiLang::En),
            "Qwen3-ASR 0.6B · Built-in timing"
        );
        assert_eq!(
            super::history_stack_label(&e, Some(S::Native), UiLang::Zh),
            "Qwen3-ASR 0.6B · 内置时间轴"
        );
        assert_eq!(
            super::history_stack_label(&e, Some(S::None), UiLang::Zh),
            "Qwen3-ASR 0.6B · 无需时间轴"
        );
        assert_eq!(
            super::history_stack_label(&e, Some(S::None), UiLang::En),
            "Qwen3-ASR 0.6B · No timeline needed"
        );
        assert_eq!(
            super::history_stack_label(
                &e,
                Some(S::External {
                    model: ModelId::OmniAsrCtc300M
                }),
                UiLang::Zh
            ),
            "Qwen3-ASR 0.6B · CTC"
        );
        // 旧记录缺字段：不把旧 aligner_model（CTC）当成实际来源，也不读全局设置。
        assert_eq!(
            super::history_stack_label(&e, None, UiLang::Zh),
            "Qwen3-ASR 0.6B"
        );
        // 文稿任务旧记录固定 CTC 不变式；新快照为 CTC 时也显示短名 CTC。
        e.alignment = true;
        assert_eq!(super::history_stack_label(&e, None, UiLang::Zh), "CTC");
        assert_eq!(
            super::history_stack_label(
                &e,
                Some(S::External {
                    model: ModelId::OmniAsrCtc300M
                }),
                UiLang::En
            ),
            "CTC"
        );
    }

    fn entry(id: &str, day: &str) -> HistoryEntry {
        HistoryEntry {
            id: id.to_owned(),
            created_at: format!("{day} 12:00:00"),
            day: day.to_owned(),
            name: format!("{id}.wav"),
            stem: id.to_owned(),
            source: PathBuf::from(format!("{id}.wav")),
            language: "zh".to_owned(),
            media_sec: 12.0,
            process_sec: 2.0,
            formats: Vec::new(),
            dir: PathBuf::from(id),
            has_timeline: false,
            preset: "standard".to_owned(),
            script: String::new(),
            beautify: false,
            has_transcript: false,
            alignment: false,
            asr_model: "0.6b".to_owned(),
            aligner_model: "ultra".to_owned(),
            size_bytes: 512,
            stages: Vec::new(),
        }
    }

    #[test]
    fn language_badge_is_consistent_in_each_locale() {
        use oneasr_core::i18n::UiLang;
        for lang in [UiLang::Zh, UiLang::En] {
            assert_eq!(language_badge("zh", lang), "ZH");
            assert_eq!(language_badge("en", lang), "EN");
            assert_eq!(language_badge("yue", lang), "YUE");
            assert!(
                language_badge("zh", lang) != language_badge("en", lang),
                "中英文不能一个像中文名一个大写代码：{lang:?}"
            );
        }
        assert_eq!(language_badge("unknown-x", UiLang::Zh), "UNKNOWN-X");
    }

    #[test]
    fn history_row_and_detail_round_process_time_the_same_way() {
        let mut e = entry("round", "2026-11-25");
        e.process_sec = 1.6;
        assert_eq!(entry_total_ms(&e), 1600);
        e.process_sec = 0.0006;
        assert_eq!(entry_total_ms(&e), 1, "不足 1ms 要四舍五入，不能截断成 0");
        e.stages = vec![("asr".into(), 250)];
        assert_eq!(entry_total_ms(&e), 250);
    }

    #[test]
    fn row_stamp_drops_the_year() {
        assert_eq!(short_stamp("2026-11-07 15:23:43"), "11-07 15:23");
        assert_eq!(short_stamp("nonsense"), "nonsense");
    }

    #[test]
    fn menu_target_outranks_checked_and_idle_stays_plain() {
        assert_eq!(row_tone(false, true), RowTone::MenuTarget);
        assert_eq!(row_tone(true, true), RowTone::MenuTarget);
        assert_eq!(row_tone(true, false), RowTone::Checked);
        assert_eq!(row_tone(false, false), RowTone::Idle);
    }

    #[test]
    fn only_later_day_groups_are_separated_by_a_hairline() {
        let today = entry("today", "2026-11-25");
        let yesterday = entry("yesterday", "2026-11-24");
        let lines = build_lines(&[&today, &yesterday], false);
        let separated: Vec<bool> = lines
            .iter()
            .filter_map(|line| match line {
                Line::Day { separated, .. } => Some(*separated),
                Line::Entry(_) | Line::Spacer => None,
            })
            .collect();
        assert_eq!(
            separated,
            vec![false, true],
            "首组由工具条底线分隔、不该再叠一条；后续组才画满宽 1px 分隔线"
        );
    }

    #[test]
    fn a_single_day_group_does_not_repeat_the_toolbar_count() {
        let today = entry("today", "2026-11-25");
        let yesterday = entry("yesterday", "2026-11-24");
        let one_day = build_lines(&[&today], false);
        let meta = |lines: &[Line]| {
            lines.iter().find_map(|line| match line {
                Line::Day { meta, .. } => Some(meta.clone()),
                Line::Entry(_) | Line::Spacer => None,
            })
        };
        assert_eq!(
            meta(&one_day).as_deref(),
            Some(""),
            "只有一天时工具条已经写了条数，日头不能再写一遍"
        );
        let two_days = build_lines(&[&today, &yesterday], false);
        let counts: Vec<&str> = two_days
            .iter()
            .filter_map(|line| match line {
                Line::Day { meta, .. } => Some(meta.as_str()),
                Line::Entry(_) | Line::Spacer => None,
            })
            .collect();
        assert_eq!(counts.len(), 2);
        assert!(
            counts.iter().all(|meta| !meta.is_empty()),
            "跨天时每一天自己的条数仍然要留着：{counts:?}"
        );
    }
}

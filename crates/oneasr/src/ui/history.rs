use std::rc::Rc;

use crate::ui::menu::{ContextMenuExt, OneAsrMenuItem};
use gpui_kit::assets::IconName;
use gpui_kit::base::{Scrollbar, v_virtual_list};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::Input;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{ActiveTheme as _, Disableable, Icon, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::{HistoryView, OneAsrApp};
use crate::design::tokens::{fs, layout, radius, size, space};
use crate::design::{Ink, ink, motion};
use crate::history::HistoryEntry;
use crate::i18n::{self, L, t};
use crate::ui::btn;

pub fn actions(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    // 导出浮层不在这里渲染（它按点击位置挂在根上，见 ui::render），
    // 这里只需要勾选计数与开合态。
    let (filtered_empty, all_checked, selected, export_open) = {
        let view = app.history_view().read(cx);
        let state = view.state();
        let filtered = state.filtered();
        let all_checked = !filtered.is_empty()
            && filtered
                .iter()
                .all(|entry| state.checked().contains(&entry.id));
        let selected_entries = state.selected_entries();
        (
            filtered.is_empty(),
            all_checked,
            selected_entries.len(),
            state.export().is_some(),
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
        .child(
            btn::secondary("history-export")
                .icon(IconName::Download)
                .label(t(L::HISTORY_EXPORT))
                .disabled(selected == 0 && !export_open)
                .on_click(cx.listener(|this, ev: &ClickEvent, _, cx| {
                    this.toggle_history_export_at(ev.position(), cx)
                })),
        )
        .child(
            btn::danger_ghost("history-delete")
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
    let state = view.state();
    let entries = state.filtered();
    let visible_count = entries.len();
    let selected = state.selected_entries().len();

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
    let gutter = layout::Width::from_px(f32::from(window.viewport_size().width)).gutter();

    let empty = entries.is_empty();
    let body: AnyElement = if empty {
        if state.search_active() {
            no_match_body(&ink, cx)
        } else {
            empty_body(&ink, cx)
        }
    } else {
        history_list(view, entries, gutter, cx)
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
    toolbar = toolbar.child(div().flex_1());

    // 列表通宽不套卡片，直接与工具条的分隔线相接（列表自带 surface 底）；
    // 内容只按 gutter 内缩与标题对齐。空态在页面底上居中，不套卡片。
    div()
        .size_full()
        .min_h_0()
        .flex()
        .flex_col()
        .child(toolbar)
        .child(body)
        .into_any_element()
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
            separated: ix > 0,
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
    gutter: f32,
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
        .track_focus(view.focus())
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
            cx.listener(|this, _: &MouseUpEvent, _, _| this.end_row_swipe()),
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
        // 左缘与工具条搜索框、行内复选框共用同一条 gutter 内缩缝；日期组之间一条满宽 1px 线。
        .pl(px(gutter))
        .pr(px(size::SCROLLBAR_GUTTER + space::S1))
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
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(meta.to_owned()),
        )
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
    let selected_count = view.state().selected_entries().len();
    let batch_menu = checked && selected_count >= 2;
    let menu_active = view.menu_target() == Some(entry.id.as_str());
    // 复选框只显示勾选态，不接点击：整行的点击才是开关（与向导格式卡同一先例）。
    // 两处都接的话，点复选框会触发两次、互相抵消。
    let check = Checkbox::new(ElementId::Name(format!("hist-check-{id}").into())).checked(checked);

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

    let facts = div().flex().items_center().child(chip(
        crate::i18n::source_language_short(&entry.language, oneasr_core::i18n::ui_lang()),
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
        // 按钮点击已在各自处理函数里停传播，能到行上的都是空白处（或复选框）。
        cx.stop_propagation();
        let _ = this.begin_export_one(&export_id, ev.position(), cx);
    }));
    let delete_id = id.clone();
    let reveal = btn::icon(
        ElementId::Name(format!("hist-reveal-{id}").into()),
        IconName::Folder,
        t(L::TASK_OPEN_OUTPUT_DIR),
    )
    .small()
    .on_click(cx.listener({
        let open_dir = open_dir.clone();
        move |this, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            this.on_open_dir(&open_dir, cx);
        }
    }));
    let remove = btn::danger_icon(
        ElementId::Name(format!("hist-remove-{id}").into()),
        IconName::Trash,
        t(L::HISTORY_DELETE),
    )
    .small()
    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
        cx.stop_propagation();
        this.on_delete_entry(&delete_id, window, cx);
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
        // 左缘与工具条搜索框、日期头共用同一条 gutter 内缩缝，复选框与日期标题同线。
        .pl(px(gutter))
        .pr(px(size::SCROLLBAR_GUTTER + space::S1))
        .py(px(space::S3))
        .rounded(px(radius::CONTROL))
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
        .when(checked, |this| {
            this.child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .w(px(3.0))
                    .bg(ink.accent),
            )
        })
        .when(
            matches!(row_tone(checked, menu_active), RowTone::Idle),
            |this| this.hover(|style| style.bg(ink.raised)),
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
                        this.on_row_swipe_down(&id, cx);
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
                this.on_row_click(&id, ev.modifiers().shift, cx);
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
                menu.item(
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
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S3))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(export)
                .child(reveal)
                .child(remove),
        )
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

fn chip(text: String, ink: &Ink) -> Div {
    div()
        .text_size(px(fs::META))
        .text_color(ink.muted)
        .child(text)
}

/// 历史导出浮层：在展开点处长出来。外层容器（见 ui::render）钉在
/// 展开点上，这里只管内容与开合；触发器是 1px 隐形按钮，Popover 按它定位。
pub(crate) fn export_popover(
    app: &OneAsrApp,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Option<(Point<Pixels>, Popover)> {
    let view = app.history_view().read(cx);
    let current = view.state().export().map(|e| {
        (
            view.export_anchor(),
            e.formats.clone(),
            e.available.clone(),
            e.ids.len(),
        )
    });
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
    if !effective_open {
        return None;
    }
    // 关闭后业务状态已清空，退场继续显示最后一次选择与锚点。
    let cache = window.use_keyed_state("history-export-snapshot", cx, |_, _| {
        std::cell::RefCell::new(None)
    });
    if current.is_some() {
        cache.read(cx).replace(current);
    }
    let (anchor, formats, available, selected) = cache.read(cx).borrow().clone()?;
    type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
    type BoolHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;
    type OpenHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;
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
    Some((
        anchor,
        Popover::new("history-export-popover")
            .open(effective_open)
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
                let mut grid = div().grid().grid_cols(2).gap(px(space::S1));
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
            }),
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
            .icon(IconName::ArrowLeft)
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
    use super::{Line, RowTone, build_lines, row_tone, short_stamp};
    use crate::history::HistoryEntry;
    use std::path::PathBuf;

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
        let lines = build_lines(&[&today, &yesterday]);
        let separated: Vec<bool> = lines
            .iter()
            .filter_map(|line| match line {
                Line::Day { separated, .. } => Some(*separated),
                Line::Entry(_) => None,
            })
            .collect();
        assert_eq!(
            separated,
            vec![false, true],
            "首组由工具条底线分隔、不该再叠一条；后续组才画满宽 1px 分隔线"
        );
    }
}

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::{Scrollbar, v_virtual_list};
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::{ContextMenuExt, DropdownMenu, PopupMenuItem};
use gpui_kit::component::{Disableable, Icon, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::app::task::{StagedTranscript, Task, TaskPageKind, TaskStatus};
use crate::design::ink;
use crate::design::motion;
use crate::design::tokens::{fs, layout, radius, size, space};
use crate::i18n::{self, L, t};
use crate::ui::btn;

pub fn context(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let task = app.match_selected_task();
    let can_step = app.queue_view_indices(TaskPageKind::Script).len() > 1;

    let (title, second) = match task {
        None => (
            t(L::TR_NO_TASK_TITLE).to_owned(),
            t(L::TR_NO_TASK_HINT).to_owned(),
        ),
        Some(task) => {
            let transcript_name = task
                .script()
                .and_then(|t| t.path.as_ref())
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned());
            let stats = match task.script() {
                Some(st) => {
                    let mut s = i18n::transcript_size(
                        st.line_count(),
                        st.unit_count(),
                        st.is_char_based(),
                        oneasr_core::i18n::ui_lang(),
                    );
                    if let Some(rate) = task
                        .duration_seconds()
                        .and_then(|secs| st.speech_rate(secs))
                    {
                        s.push_str(" · ");
                        s.push_str(&i18n::transcript_rate(rate.per_second, !rate.spaced));
                    }
                    s
                }
                None => t(L::TR_NONE_ROW).to_owned(),
            };
            let second = match transcript_name {
                Some(name) => format!("{name} · {stats}"),
                None => stats,
            };
            (task.name.clone(), second)
        }
    };

    let lines = div()
        .flex()
        .flex_col()
        .min_w_0()
        .gap(px(2.0))
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(fs::BODY))
                .font_weight(FontWeight(500.0))
                .text_color(ink.fg)
                .child(title),
        )
        .child(
            div()
                .id("transcript-context-meta")
                .test_support()
                .aria_label(second.clone())
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(second),
        );

    div()
        .flex()
        .items_center()
        .gap(px(space::S4))
        .children(task.is_some().then(|| {
            btn::ghost("tr-back")
                .small()
                .icon(IconName::ArrowLeft)
                .label(t(L::TR_BACK))
                .tooltip(t(L::TR_BACK_TIP))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.go_to_queue(cx)))
        }))
        .children(task.is_some().then(|| {
            btn::ghost("tr-prev")
                .small()
                .icon(IconName::ChevronLeft)
                .accessibility_label(t(L::TR_PREV))
                .tooltip(t(L::TR_PREV))
                .disabled(!can_step)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.select_prev_task(cx);
                }))
        }))
        .children(task.is_some().then(|| {
            btn::ghost("tr-next")
                .small()
                .icon(IconName::ChevronRight)
                .accessibility_label(t(L::TR_NEXT))
                .tooltip(t(L::TR_NEXT))
                .disabled(!can_step)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.select_next_task(cx);
                }))
        }))
        .child(div().flex_1().min_w_0().child(lines))
        .into_any_element()
}

pub fn actions(app: &OneAsrApp, width: layout::Width, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let specs = script_action_specs(app, cx);
    let compact = matches!(width, layout::Width::Compact);

    let mut row = div().flex().items_center().gap(px(space::S2));
    let unsaved = specs
        .iter()
        .any(|spec| spec.action == ScriptAction::Save && spec.enabled);
    if !compact && unsaved {
        row = row.child(
            div()
                .text_size(px(fs::META))
                .text_color(ink(cx).warn)
                .child(t(L::TR_UNSAVED)),
        );
    }
    for spec in specs
        .iter()
        .filter(|spec| !compact || spec.action.is_primary())
    {
        row = row.child(spec_button(spec));
    }
    if compact {
        let folded: Vec<&ScriptActionSpec> = specs
            .iter()
            .filter(|spec| !spec.action.is_primary())
            .collect();
        if !folded.is_empty() {
            row = row.child(overflow_menu(folded));
        }
    }
    row.into_any_element()
}

/// 文稿匹配页的布局壳：宽屏时配对列表在左、编辑区在右，工作区贴边
/// 铺满、无沟槽，相邻面板以 1px 细线分隔；窄屏时配对列表收成顶部条带。
/// 空态与编辑态共用，保证切任务时框架不跳。
fn with_match_list(
    app: &OneAsrApp,
    width: layout::Width,
    cx: &mut Context<OneAsrApp>,
    body: AnyElement,
) -> AnyElement {
    let ink = ink(cx);
    if width.is_wide() {
        return div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .bg(ink.bg)
            .child(match_list_panel(app, &ink, cx))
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
    let mut column = div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .bg(ink.bg);
    if let Some(strip) = match_strip(app, &ink, cx) {
        column = column.child(strip);
    }
    column.child(body).into_any_element()
}

/// 宽屏头部（匹配页级批量动作）：清空本页、挂载文稿、添加配对、全部开始，
/// 与自动页同构但只作用于文稿任务；原稿级动作留在右侧检查器。
pub fn match_actions(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let matched: Vec<&Task> = app
        .queue_view_indices(TaskPageKind::Script)
        .into_iter()
        .map(|ix| &app.tasks()[ix])
        .collect();
    let has_matched = !matched.is_empty();
    let first_ready_pending = matched
        .iter()
        .find(|t| t.status == TaskStatus::Pending && t.has_script());
    let blocked = first_ready_pending
        .and_then(|task| app.start_blocker_for(task))
        .map(|reason| i18n::short_reason_in(app.ui_lang(), &reason));
    let can_start = first_ready_pending.is_some() && blocked.is_none();

    let armed = app.clear_armed_for(TaskPageKind::Script);
    let mut clear = btn::ghost("match-clear")
        .icon(IconName::Trash)
        .label(if armed {
            t(L::QUEUE_CLEAR_CONFIRM)
        } else {
            t(L::QUEUE_CLEAR)
        })
        .min_w(px(88.0))
        .disabled(!has_matched)
        .tooltip(if has_matched {
            t(L::QUEUE_CLEAR)
        } else {
            t(L::WHY_NO_MATCHED)
        })
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.clear_all(cx)));
    if armed && has_matched {
        clear = clear.danger();
    }

    let mut start = btn::primary("match-start-all")
        .icon(IconName::Play)
        .label(t(L::QUEUE_START_ALL))
        .min_w(px(104.0))
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.start_all(cx)));
    start = match blocked {
        Some(short) => start.disabled(true).tooltip(short),
        None if can_start => start,
        None if matched
            .iter()
            .any(|t| t.status == TaskStatus::Pending && t.needs_script()) =>
        {
            start.disabled(true).tooltip(t(L::WHY_NO_SCRIPT))
        }
        None if has_matched => start.disabled(true).tooltip(t(L::WHY_NO_PENDING)),
        None => start.disabled(true).tooltip(t(L::WHY_NO_MATCHED)),
    };

    // 与自动页同一套主键（同槽位、同尺寸）：本页有在跑/排队的行就显示停止，
    // 否则全部开始。判定只看文稿页任务——自动页在跑时这里照样能开始本页。
    let primary: AnyElement =
        match crate::ui::queue::queue_primary(matched.iter().map(|task| task.status)) {
            crate::ui::queue::QueuePrimary::Stop => btn::secondary("match-stop-all")
                .icon(Icon::default().data(btn::STOP_GLYPH))
                .label(t(L::QUEUE_STOP_ALL))
                .min_w(px(104.0))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.stop_all(cx)))
                .into_any_element(),
            crate::ui::queue::QueuePrimary::Start { .. } => start.into_any_element(),
        };

    div()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .child(clear)
        .child(attach_menu_button(app, "match-attach", true, cx))
        .child(
            btn::secondary("match-add")
                .icon(IconName::Plus)
                .label(t(L::MATCH_ADD_PAIR))
                .accessibility_label(t(L::MATCH_ADD_PAIR))
                .tooltip(t(L::MATCH_ADD_PAIR))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.pick_files(cx);
                })),
        )
        .child(primary)
        .into_any_element()
}

/// 「挂载文稿」下拉：列出还没挂文稿的任务，选中即打开文件选择挂上去。
/// 没有可挂的任务时按钮禁用并说明原因，不给一个点了没反应的入口。
fn attach_menu_button(
    app: &OneAsrApp,
    id: &'static str,
    expanded: bool,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let unmatched: Vec<&Task> = app
        .queue_view_indices(TaskPageKind::Auto)
        .into_iter()
        .map(|ix| &app.tasks()[ix])
        .collect();
    let has_unmatched = !unmatched.is_empty();
    let items: Vec<(String, ActionHandler)> = unmatched
        .iter()
        .map(|task| {
            let task_id = task.id.clone();
            let handler: ActionHandler =
                Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.pick_transcript(&task_id, cx)
                }));
            (task.name.clone(), handler)
        })
        .collect();
    let empty_label = t(L::MATCH_NO_MEDIA_TO_ATTACH);
    let tooltip = if has_unmatched {
        t(L::MATCH_ATTACH).to_owned()
    } else {
        empty_label.to_owned()
    };

    let button = if expanded {
        let button = btn::secondary(id)
            .icon(IconName::FileText)
            .label(t(L::MATCH_ATTACH))
            .accessibility_label(t(L::MATCH_ATTACH))
            .tooltip(tooltip)
            .disabled(!has_unmatched);
        crate::ui::dropdown_button(&ink, button)
    } else {
        btn::ghost(id)
            .small()
            .h(px(size::CONTROL_ROW))
            .icon(IconName::FileText)
            .accessibility_label(t(L::MATCH_ATTACH))
            .tooltip(tooltip)
            .disabled(!has_unmatched)
    };
    button
        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
            let mut menu = menu;
            if items.is_empty() {
                return menu.item(PopupMenuItem::new(empty_label).disabled(true));
            }
            for (label, handler) in &items {
                let handler = handler.clone();
                menu = menu.item(
                    PopupMenuItem::new(label.clone())
                        .on_click(move |e, w, cx| (*handler)(e, w, cx)),
                );
            }
            menu
        })
        .into_any_element()
}

fn match_list_panel(
    app: &OneAsrApp,
    ink: &crate::design::Ink,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let indices = app.queue_view_indices(TaskPageKind::Script);
    let count = indices.len();
    let header = div()
        .w_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(space::S2))
        .px(px(space::S3))
        .py(px(space::S2))
        .border_b_1()
        .border_color(ink.border)
        .bg(ink.raised)
        .child(
            div()
                .text_size(px(fs::BODY))
                .font_weight(FontWeight(600.0))
                .text_color(ink.fg)
                .child(t(L::MATCH_LIST_TITLE)),
        )
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .font_features(crate::design::tabular())
                .child(count.to_string()),
        );

    let body: AnyElement = if indices.is_empty() {
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .p(px(space::S4))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(space::S2))
                    .child(
                        div()
                            .text_size(px(fs::BODY))
                            .font_weight(FontWeight(600.0))
                            .text_color(ink.fg)
                            .child(t(L::MATCH_EMPTY)),
                    )
                    .child(
                        div()
                            .text_size(px(fs::META))
                            .text_color(ink.muted)
                            .child(t(L::MATCH_EMPTY_HINT)),
                    ),
            )
            .into_any_element()
    } else {
        let sizes = app.queue_item_sizes_for(TaskPageKind::Script);
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .child(
                v_virtual_list(cx.entity(), "match-list", sizes, {
                    let indices = indices.clone();
                    move |app, range, _window, cx| {
                        let mut rows = Vec::with_capacity(range.len());
                        for view_ix in range {
                            if let Some(&task_ix) = indices.get(view_ix)
                                && let Some(task) = app.tasks().get(task_ix)
                            {
                                let selected = app.match_selected_id() == Some(task.id.as_str());
                                rows.push(match_row(app, task, selected, cx));
                            }
                        }
                        rows
                    }
                })
                .track_scroll(&app.match_scroll),
            )
            .child(Scrollbar::vertical(&app.match_scroll))
            .into_any_element()
    };

    div()
        .id("match-list-panel")
        .test_support()
        .w(px(284.0))
        .flex_shrink_0()
        .min_h_0()
        .flex()
        .flex_col()
        // 左栏贴边直角，只以右边一条 1px 细线贴着编辑区。
        .border_r_1()
        .border_color(ink.border)
        .bg(ink.surface)
        .overflow_hidden()
        .track_focus(&app.match_focus)
        .key_context("Transcript")
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.clear_match_selection(cx)))
        .child(header)
        .child(body)
        .into_any_element()
}

fn match_strip(
    app: &OneAsrApp,
    ink: &crate::design::Ink,
    cx: &mut Context<OneAsrApp>,
) -> Option<AnyElement> {
    let indices = app.queue_view_indices(TaskPageKind::Script);
    if indices.is_empty() {
        return None;
    }
    let sizes = app.queue_item_sizes_for(TaskPageKind::Script);
    let strip_primary =
        crate::ui::queue::queue_primary(indices.iter().map(|&ix| app.tasks()[ix].status));
    let toolbar = div()
        .w_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .px(px(space::S3))
        .py(px(space::S2))
        .border_b_1()
        .border_color(ink.border)
        .bg(ink.raised)
        .child(
            div()
                .text_size(px(fs::BODY))
                .font_weight(FontWeight(600.0))
                .text_color(ink.fg)
                .child(t(L::MATCH_LIST_TITLE)),
        )
        .child(div().flex_1())
        .child(attach_menu_button(app, "match-strip-attach", false, cx))
        .child(
            btn::ghost("match-strip-add")
                .small()
                .icon(IconName::Plus)
                .label(t(L::MATCH_ADD_PAIR))
                .accessibility_label(t(L::MATCH_ADD_PAIR))
                .tooltip(t(L::MATCH_ADD_PAIR))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.pick_files(cx);
                })),
        )
        .child(match strip_primary {
            crate::ui::queue::QueuePrimary::Stop => btn::ghost("match-strip-stop")
                .small()
                .icon(Icon::default().data(btn::STOP_GLYPH))
                .label(t(L::QUEUE_STOP_ALL))
                .accessibility_label(t(L::QUEUE_STOP_ALL))
                .tooltip(t(L::QUEUE_STOP_ALL))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.stop_all(cx)))
                .into_any_element(),
            crate::ui::queue::QueuePrimary::Start { .. } => btn::ghost("match-strip-start")
                .small()
                .icon(IconName::Play)
                .label(t(L::QUEUE_START_ALL))
                .accessibility_label(t(L::QUEUE_START_ALL))
                .tooltip(t(L::QUEUE_START_ALL))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.start_all(cx)))
                .into_any_element(),
        });

    Some(
        div()
            .id("match-strip")
            .test_support()
            .w_full()
            .h(px(184.0))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .border_b_1()
            .border_color(ink.border)
            .bg(ink.surface)
            .track_focus(&app.match_focus)
            .key_context("Transcript")
            .child(toolbar)
            .child(
                div()
                    .id("match-strip-list-wrap")
                    .test_support()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_col()
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.clear_match_selection(cx)),
                    )
                    .child(
                        v_virtual_list(cx.entity(), "match-strip-list", sizes, {
                            let indices = indices.clone();
                            move |app, range, _window, cx| {
                                let mut rows = Vec::with_capacity(range.len());
                                for view_ix in range {
                                    if let Some(&task_ix) = indices.get(view_ix)
                                        && let Some(task) = app.tasks().get(task_ix)
                                    {
                                        let selected =
                                            app.match_selected_id() == Some(task.id.as_str());
                                        rows.push(match_row(app, task, selected, cx));
                                    }
                                }
                                rows
                            }
                        })
                        .track_scroll(&app.match_scroll),
                    )
                    .child(Scrollbar::vertical(&app.match_scroll)),
            )
            .into_any_element(),
    )
}

fn match_status_label(task: &Task) -> &'static str {
    if task.interrupted {
        return t(L::TASK_INTERRUPTED);
    }
    match task.status {
        TaskStatus::Pending => t(L::TASK_PENDING),
        TaskStatus::Queued => t(L::TASK_QUEUED),
        TaskStatus::Processing => t(L::TASK_RUNNING),
        TaskStatus::Done => t(L::TASK_DONE),
        TaskStatus::Error => t(L::TASK_FAILED),
    }
}

fn match_row(
    app: &OneAsrApp,
    task: &Task,
    selected: bool,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let id = task.id.clone();
    let script_locked = task.status.locks_transcript_actions();
    let row_locked = task.status.locks_row_actions();
    let (script_label, dirty) = match task.script() {
        Some(staged) => {
            let name = staged
                .path
                .as_ref()
                .and_then(|path| path.file_name())
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| t(L::SCRIPT_LABEL).to_owned());
            let detail = if staged.dirty() {
                format!("{name} · {}", i18n::script_unsaved(staged.line_count()))
            } else {
                format!("{name} · {}", i18n::script_lines(staged.line_count()))
            };
            (detail, staged.dirty())
        }
        None => (t(L::TR_NONE_ROW).to_owned(), false),
    };
    let status = match_status_label(task);
    let icon = if oneasr_core::media::is_video_ext(&task.format) {
        IconName::Video
    } else {
        IconName::AudioLines
    };

    // 执行 / 停止：与队列行同一套语义（排队中或运行中点按即停止）。
    let run_id = id.clone();
    let run_button: AnyElement =
        if matches!(task.status, TaskStatus::Processing | TaskStatus::Queued) {
            let label = t(L::TASK_STOP_ALIGN);
            btn::ghost(ElementId::Name(format!("match-stop-{run_id}").into()))
                .small()
                .h(px(32.0))
                .w(px(32.0))
                .icon(Icon::default().data(btn::STOP_GLYPH))
                .accessibility_label(label)
                .tooltip(label)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.stop_task(&run_id, cx);
                }))
                .into_any_element()
        } else {
            let blocked = app.start_blocker_for(task);
            let verb = t(L::TASK_START_ALIGN);
            let mut button = btn::ghost(ElementId::Name(format!("match-run-{run_id}").into()))
                .small()
                .h(px(32.0))
                .w(px(32.0))
                .icon(IconName::Play)
                .accessibility_label(verb)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.start_task(&run_id, cx);
                }));
            button = match &blocked {
                Some(reason) => button
                    .disabled(true)
                    .tooltip(i18n::short_reason_in(app.ui_lang(), reason)),
                None => button.tooltip(verb),
            };
            button.into_any_element()
        };

    // 更多菜单：更换 / 移除文稿、打开文件夹、删除任务（更换走脏检查入口）。
    let replace_id = id.clone();
    let replace: ActionHandler = Rc::new(cx.listener(move |this, _: &ClickEvent, window, cx| {
        this.replace_transcript_for(&replace_id, window, cx);
    }));
    let remove_script_id = id.clone();
    let remove_script: ActionHandler = Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
        this.remove_transcript(&remove_script_id, cx)
    }));
    let open_path = task.path.clone();
    let open_folder: ActionHandler = Rc::new(
        cx.listener(move |this, _: &ClickEvent, _, cx| this.open_task_folder(&open_path, cx)),
    );
    let remove_task_id = id.clone();
    let remove_task: ActionHandler = Rc::new(
        cx.listener(move |this, _: &ClickEvent, _, cx| this.remove_task(&remove_task_id, cx)),
    );
    let more_label = t(L::TASK_MORE);
    let menu_button = btn::ghost(ElementId::Name(format!("match-more-{id}").into()))
        .small()
        .h(px(32.0))
        .w(px(32.0))
        .icon(IconName::Ellipsis)
        .accessibility_label(more_label)
        .tooltip(more_label)
        .dropdown_menu_with_anchor(Anchor::TopRight, {
            let replace = replace.clone();
            let remove_script = remove_script.clone();
            let open_folder = open_folder.clone();
            let remove_task = remove_task.clone();
            move |menu, _, _| {
                let replace = replace.clone();
                let remove_script = remove_script.clone();
                let open_folder = open_folder.clone();
                let remove_task = remove_task.clone();
                menu.item(
                    PopupMenuItem::new(t(L::MATCH_REPLACE))
                        .icon(IconName::FileText)
                        .disabled(script_locked)
                        .on_click(move |e, w, cx| (*replace)(e, w, cx)),
                )
                .item(
                    PopupMenuItem::new(t(L::TR_REMOVE))
                        .icon(IconName::Trash)
                        .disabled(script_locked)
                        .on_click(move |e, w, cx| (*remove_script)(e, w, cx)),
                )
                .item(
                    PopupMenuItem::new(t(L::TASK_OPEN_DIR))
                        .icon(IconName::Folder)
                        .on_click(move |e, w, cx| (*open_folder)(e, w, cx)),
                )
                .item(PopupMenuItem::separator())
                .item(
                    PopupMenuItem::new(t(L::TASK_REMOVE))
                        .icon(IconName::Trash)
                        .danger()
                        .disabled(row_locked)
                        .on_click(move |e, w, cx| (*remove_task)(e, w, cx)),
                )
            }
        });

    let click_id = id.clone();
    let right_click_id = id.clone();
    let mut row = div()
        .id(ElementId::Name(format!("match-row-{id}").into()))
        .test_support()
        .h(px(size::ROW_2))
        .w_full()
        .flex_shrink_0()
        .relative()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .px(px(space::S3))
        .border_b_1()
        .border_color(ink.border)
        .bg(if selected {
            ink.accent_soft
        } else {
            ink.surface
        })
        .role(Role::ListItem)
        .aria_label(format!("{} · {status}", task.name))
        .accessibility_id(format!("match-task-{id}"))
        .aria_selected(selected)
        .when(selected, |this| {
            this.child(
                div()
                    .absolute()
                    .inset_0()
                    .border_1()
                    .border_color(ink.accent.alpha(0.45)),
            )
        })
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            this.select_match(&click_id, cx);
        }))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                this.select_match(&right_click_id, cx);
            }),
        )
        .child(
            div()
                .w(px(40.0))
                .h(px(40.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(radius::CONTROL))
                .bg(ink.raised)
                .child(Icon::new(icon).small().text_color(ink.muted)),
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
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(fs::BODY))
                        .font_weight(FontWeight(500.0))
                        .text_color(ink.fg)
                        .child(task.name.clone()),
                )
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(fs::META))
                        .text_color(if dirty { ink.warn } else { ink.muted })
                        .child(script_label),
                ),
        )
        .child(
            div()
                .flex_shrink_0()
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .whitespace_nowrap()
                .child(status),
        )
        .child(run_button)
        .child(menu_button);
    if !selected {
        row = row.hover(|style| style.bg(ink.hover));
    }
    row.into_any_element()
}

fn inspector_actions(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let specs = script_action_specs(app, cx);
    let save = specs.iter().find(|spec| spec.action == ScriptAction::Save);
    let secondary: Vec<&ScriptActionSpec> = specs
        .iter()
        .filter(|spec| spec.action != ScriptAction::Save)
        .collect();

    div()
        .flex()
        .flex_col()
        .gap(px(space::S2))
        .children(save.map(inspector_save_button))
        .child(
            div()
                .id("transcript-inspector-tools")
                .test_support()
                .w_full()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .children(secondary.into_iter().map(inspector_tool_button)),
        )
        .into_any_element()
}

fn inspector_save_button(spec: &ScriptActionSpec) -> AnyElement {
    let handler = spec.handler.clone();
    btn::primary(spec.action.element_id())
        .w_full()
        .icon(spec.icon)
        .label(spec.label)
        .accessibility_label(spec.label)
        .tooltip(spec.why.clone())
        .disabled(!spec.enabled)
        .on_click(move |e, w, cx| (*handler)(e, w, cx))
        .into_any_element()
}

fn inspector_tool_button(spec: &ScriptActionSpec) -> AnyElement {
    let handler = spec.handler.clone();
    btn::secondary(spec.action.element_id())
        .flex_1()
        .icon(spec.icon)
        .accessibility_label(spec.label)
        .tooltip(spec.why.clone())
        .disabled(!spec.enabled)
        .on_click(move |e, w, cx| (*handler)(e, w, cx))
        .into_any_element()
}

type ActionHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ScriptAction {
    Save,
    Split,
    Polish,
    Reread,
    Remove,
}

impl ScriptAction {
    fn is_primary(self) -> bool {
        matches!(self, Self::Save | Self::Split)
    }

    fn element_id(self) -> &'static str {
        match self {
            Self::Save => "tr-save",
            Self::Split => "tr-smart",
            Self::Polish => "tr-polish",
            Self::Reread => "tr-reread",
            Self::Remove => "tr-remove",
        }
    }
}

struct ScriptActionSpec {
    action: ScriptAction,
    label: &'static str,
    icon: IconName,
    enabled: bool,
    why: String,
    handler: ActionHandler,
}

fn script_action_specs(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> Vec<ScriptActionSpec> {
    let task = app.match_selected_task();
    let script = task.and_then(|t| t.script());
    let has_script = script.is_some();
    let locked = task.is_some_and(|t| t.status.locks_transcript_actions());
    let can_edit = has_script && !locked;
    let can_save =
        can_edit && script.is_some_and(|t| t.dirty()) && script.is_some_and(|t| t.path.is_some());
    let task_id = task.map(|t| t.id.clone()).unwrap_or_default();

    let why_no_edit = if task.is_none() {
        t(L::WHY_NO_TASK)
    } else if !has_script {
        t(L::WHY_NO_SCRIPT)
    } else {
        t(L::WHY_LOCKED)
    };
    let why_no_save = if !has_script {
        if task.is_none() {
            t(L::WHY_NO_TASK)
        } else {
            t(L::WHY_NO_SCRIPT)
        }
    } else if locked {
        t(L::WHY_LOCKED)
    } else {
        t(L::S_NO_CHANGES)
    };

    let spec =
        |action: ScriptAction, label: &'static str, icon: IconName, enabled: bool, why: String| {
            let id = task_id.clone();
            let handler: ActionHandler = Rc::new(cx.listener(
                move |this: &mut OneAsrApp, _: &ClickEvent, window, cx| match action {
                    ScriptAction::Save => this.save_transcript(&id, cx),
                    ScriptAction::Split => this.smart_break(&id, cx),
                    ScriptAction::Polish => this.request_polish(&id, window, cx),
                    ScriptAction::Reread => this.reread_transcript(&id, window, cx),
                    ScriptAction::Remove => this.remove_transcript(&id, cx),
                },
            ));
            ScriptActionSpec {
                action,
                label,
                icon,
                enabled,
                why,
                handler,
            }
        };

    vec![
        spec(
            ScriptAction::Save,
            t(L::TR_SAVE),
            IconName::Save,
            can_save,
            if can_save {
                format!("{} · {}", t(L::TR_SAVE_TIP), t(L::SAVE_SHORTCUT))
            } else {
                why_no_save.to_owned()
            },
        ),
        spec(
            ScriptAction::Split,
            t(L::TR_SPLIT),
            IconName::Scissors,
            can_edit,
            if can_edit {
                t(L::TR_SPLIT_TIP).to_owned()
            } else {
                why_no_edit.to_owned()
            },
        ),
        spec(
            ScriptAction::Polish,
            t(L::TR_POLISH),
            IconName::WandSparkles,
            can_edit,
            if can_edit {
                t(L::TR_POLISH_TIP).to_owned()
            } else {
                why_no_edit.to_owned()
            },
        ),
        spec(
            ScriptAction::Reread,
            t(L::TR_RELOAD),
            IconName::RefreshCw,
            can_edit,
            if can_edit {
                t(L::TR_RELOAD_TIP).to_owned()
            } else {
                why_no_edit.to_owned()
            },
        ),
        spec(
            ScriptAction::Remove,
            t(L::TR_REMOVE),
            IconName::Trash,
            can_edit,
            if can_edit {
                t(L::TR_REMOVE_TIP).to_owned()
            } else if locked {
                t(L::WHY_LOCKED).to_owned()
            } else {
                if task.is_none() {
                    t(L::WHY_NO_TASK)
                } else {
                    t(L::WHY_NO_INPUT)
                }
                .to_owned()
            },
        ),
    ]
}

fn spec_button(spec: &ScriptActionSpec) -> AnyElement {
    let handler = spec.handler.clone();
    let mut button = btn::ghost(spec.action.element_id())
        .icon(spec.icon)
        .accessibility_label(spec.label)
        .tooltip(spec.why.clone())
        .disabled(!spec.enabled)
        .on_click(move |e, w, cx| (*handler)(e, w, cx));
    button = if spec.action == ScriptAction::Save {
        button.primary().label(spec.label)
    } else {
        button
    };
    button.into_any_element()
}

fn overflow_menu(specs: Vec<&ScriptActionSpec>) -> impl IntoElement {
    let label = t(L::TASK_MORE);
    let rows: Vec<(String, IconName, bool, ActionHandler)> = specs
        .iter()
        .map(|spec| {
            (
                spec.label.to_owned(),
                spec.icon,
                spec.enabled,
                spec.handler.clone(),
            )
        })
        .collect();
    btn::ghost("tr-more")
        .small()
        .h(px(size::CONTROL_ROW))
        .icon(IconName::Ellipsis)
        .accessibility_label(label)
        .tooltip(label)
        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
            let mut menu = menu;
            for (label, icon, enabled, handler) in &rows {
                let handler = handler.clone();
                menu = menu.item(
                    PopupMenuItem::new(label.clone())
                        .icon(*icon)
                        .disabled(!enabled)
                        .on_click(move |e, w, cx| (*handler)(e, w, cx)),
                );
            }
            menu
        })
}

const TEXT_COLUMN_LEFT: f32 = space::S4 + 32.0 + space::S4;

pub(crate) const TRANSCRIPT_ROW_H: f32 = 40.0;

const GUIDE_GRAB_PX: f32 = 6.0;

const READOUT_MAX_W: f32 = 220.0;

const LATIN_CHARS_PER_WORD: f32 = 5.5;

/// 预算直接用 StagedTranscript 缓存的整份计量语言（正文主导文字系统定下，
/// 任务语言只兜底）：任务语言标错时这里已经是正文的语言，字/词上限与列头
/// 计数、智能断句一致，日文/韩文/泰文也不会被套成中文的上限。
pub(crate) fn budget_for_transcript(
    preset: &str,
    staged: &StagedTranscript,
) -> oneasr_core::sentence_boundary::SubtitleLineBudget {
    oneasr_core::sentence_boundary::subtitle_line_budget(preset, staged.measure_language())
}

pub(crate) fn guide_offset(limit_chars: f32, char_based: bool) -> f32 {
    let em = fs::BODY;
    limit_chars * if char_based { em } else { em * 0.5 }
}

pub(crate) fn clamped_guide_offset(raw: f32, _unit: f32, content_w: f32) -> f32 {
    if content_w <= 0.0 {
        return raw.max(0.0);
    }
    let max = (content_w - TEXT_COLUMN_LEFT - space::S4).max(0.0);
    raw.clamp(0.0, max)
}

pub(crate) fn snapped_guide_offset(raw: f32, unit: f32) -> f32 {
    if unit.is_nan() || unit <= 0.0 {
        return raw.clamp(0.0, fs::BODY * 160.0);
    }
    let clamped = raw.clamp(0.0, unit * 160.0);
    (clamped / unit).round() * unit
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum ReadoutAnchor {
    After(f32),
    Before(f32),
}

pub(crate) fn readout_anchor(guide_x: f32, content_w: f32) -> ReadoutAnchor {
    let gap = GUIDE_GRAB_PX * 2.0 + space::S1;
    let line = TEXT_COLUMN_LEFT + guide_x;
    if line + gap + READOUT_MAX_W <= content_w {
        ReadoutAnchor::After(line + gap)
    } else {
        ReadoutAnchor::Before((content_w - (line - gap)).max(0.0))
    }
}

pub fn render(app: &OneAsrApp, window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let width = layout::Width::from_px(f32::from(window.viewport_size().width));
    let task_opt = app.match_selected_task();
    let staged_opt = task_opt.and_then(|task| task.script());
    let (Some(task), Some(staged)) = (task_opt, staged_opt) else {
        let empty_task_id = match (task_opt, staged_opt) {
            (Some(task), None) => Some(task.id.clone()),
            _ => None,
        };
        let body = empty_state(app, cx, empty_task_id);
        if app.queue_view_indices(TaskPageKind::Script).is_empty() {
            return body;
        }
        return with_match_list(app, width, cx, body);
    };

    let budget = budget_for_transcript(&app.settings().subtitle_length_preset, staged);
    let guide_x = app
        .transcript_guide()
        .unwrap_or_else(|| guide_offset(budget.display_chars as f32, budget.char_based));
    // 派生行与行指标由 StagedTranscript 缓存（set_text 时重建）：这里只借 Rc，
    // 不再逐帧克隆全部行字符串、也不再对全部行重扫字符数。
    let lines = staged.lines().clone();
    let metrics = staged.line_metrics().clone();
    let over_budget_count = metrics
        .iter()
        .filter(|&&(_, units)| line_exceeds_budget_count(units, budget))
        .count();
    let body_width = window
        .use_keyed_state(
            ElementId::Name("transcript-body-width".into()),
            cx,
            |_, _| Rc::new(std::cell::Cell::new(0.0_f32)),
        )
        .read(cx)
        .clone();
    let guide_x = clamped_guide_offset(guide_x, guide_unit(budget.char_based), body_width.get());
    let drag = app.is_dragging_guide();
    let readout = (drag || app.is_hovering_guide()).then(|| {
        let units = (guide_x / guide_unit(budget.char_based)).round().max(0.0) as usize;
        let over = metrics
            .iter()
            .filter(|&&(_, line_units)| line_units > units)
            .count();
        i18n::guide_readout(units, over, budget.char_based, oneasr_core::i18n::ui_lang())
    });
    let body_w = body_width.get();
    let edit_ix = app
        .transcript_edit
        .as_ref()
        .filter(|(id, _, _)| id == &task.id)
        .map(|(_, at, _)| *at);
    let item_sizes: Rc<Vec<Size<Pixels>>> = Rc::new(
        metrics
            .iter()
            .enumerate()
            .map(|(ix, &(chars, _))| {
                size(
                    px(0.0),
                    px(row_height_for(
                        chars,
                        budget.char_based,
                        body_w,
                        edit_ix == Some(ix),
                    )),
                )
            })
            .collect(),
    );
    let task_id = task.id.clone();
    let body_width_for_rows = body_width.clone();
    let metrics_for_rows = metrics.clone();
    let list = v_virtual_list(
        cx.entity(),
        "transcript-lines",
        item_sizes,
        move |app, range, window, cx| {
            let mut rows = Vec::with_capacity(range.len());
            for ix in range {
                if let Some(line) = lines.get(ix) {
                    let editing = app
                        .transcript_edit
                        .as_ref()
                        .is_some_and(|(id, at, _)| id == &task_id && *at == ix);
                    let (over_budget, height, units) = match metrics_for_rows.get(ix) {
                        Some(&(chars, units)) => (
                            line_exceeds_budget_count(units, budget),
                            row_height_for(
                                chars,
                                budget.char_based,
                                body_width_for_rows.get(),
                                editing,
                            ),
                            units,
                        ),
                        // 指标缺失（理论不可达：与行同源派生）时回落到扫描版，行为不变。
                        None => (
                            line_exceeds_budget(line, budget),
                            transcript_row_height(
                                line,
                                budget.char_based,
                                body_width_for_rows.get(),
                                editing,
                            ),
                            line_units(line, budget.char_based),
                        ),
                    };
                    rows.push(
                        line_row(
                            app,
                            &task_id,
                            ix,
                            line,
                            LineRowStyle {
                                height,
                                over_budget,
                                dragging_guide: drag,
                                units,
                            },
                            window,
                            cx,
                        )
                        .into_any_element(),
                    );
                }
            }
            rows
        },
    )
    .track_scroll(&app.transcript_scroll)
    .bg(ink.surface);

    let guide = div()
        .id("transcript-guide")
        .test_support()
        .occlude()
        .cursor_col_resize()
        .tooltip(|window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(t(L::TR_GUIDE_HANDLE)).build(window, cx)
        })
        .absolute()
        .top_0()
        .bottom_0()
        .left(px(TEXT_COLUMN_LEFT + guide_x - GUIDE_GRAB_PX))
        .w(px(GUIDE_GRAB_PX * 2.0 + 1.0))
        .flex()
        .justify_center()
        .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
            this.set_guide_hover(*hovered, cx);
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.start_guide_drag(
                    guide_x,
                    f32::from(ev.position.x),
                    guide_unit(budget.char_based),
                    cx,
                );
            }),
        )
        .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
            this.move_guide_drag(
                ev.pressed_button == Some(MouseButton::Left),
                f32::from(ev.position.x),
                snapped_guide_offset,
                cx,
            );
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _: &MouseUpEvent, _, cx| {
                this.end_guide_drag(cx);
            }),
        )
        .child(
            div()
                .w(px(1.0))
                .h_full()
                .bg(if drag || app.is_hovering_guide() {
                    ink.accent
                } else {
                    ink.control
                }),
        )
        .child(
            div()
                .absolute()
                .top(px(space::S1))
                .left(px(GUIDE_GRAB_PX - 3.0))
                .w(px(6.0))
                .h(px(12.0))
                .rounded(px(radius::PILL))
                .bg(if drag || app.is_hovering_guide() {
                    ink.accent
                } else {
                    ink.control
                }),
        );

    let readout = readout
        .map(|text| guide_readout_label(text, readout_anchor(guide_x, body_width.get()), &ink));

    let document = div()
        .id("transcript-document")
        .test_support()
        .flex()
        .flex_col()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .child(header(&ink, readout, budget.char_based))
        .child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .on_children_prepainted({
                    let body_width = body_width.clone();
                    move |bounds: Vec<Bounds<Pixels>>, window, _| {
                        let Some(first) = bounds.first() else {
                            return;
                        };
                        let width = f32::from(first.size.width);
                        if (body_width.get() - width).abs() > 0.5 {
                            body_width.set(width);
                            window.request_animation_frame();
                        }
                    }
                })
                .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                    this.move_guide_drag(
                        ev.pressed_button == Some(MouseButton::Left),
                        f32::from(ev.position.x),
                        snapped_guide_offset,
                        cx,
                    );
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseUpEvent, _, cx| {
                        this.end_guide_drag(cx);
                    }),
                )
                .on_mouse_up_out(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseUpEvent, _, cx| {
                        this.end_guide_drag(cx);
                    }),
                )
                .child(list)
                .child(Scrollbar::vertical(&app.transcript_scroll))
                .when(drag, |this| {
                    this.child(
                        div()
                            .id("transcript-guide-drag-shield")
                            .test_support()
                            .absolute()
                            .inset_0()
                            .occlude()
                            .cursor_col_resize()
                            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                                this.move_guide_drag(
                                    ev.pressed_button == Some(MouseButton::Left),
                                    f32::from(ev.position.x),
                                    snapped_guide_offset,
                                    cx,
                                );
                            }))
                            .on_mouse_up(
                                MouseButton::Left,
                                cx.listener(|this, _: &MouseUpEvent, _, cx| {
                                    this.end_guide_drag(cx);
                                }),
                            ),
                    )
                })
                .child(guide),
        );

    if width.is_wide() {
        // 三栏贴边铺满：列表右细线、检查器左细线分隔，不留外边距与沟槽。
        return div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .bg(ink.bg)
            .child(match_list_panel(app, &ink, cx))
            .child(document.flex_1().min_w_0().bg(ink.surface))
            .child(inspector_panel(
                app,
                task,
                staged,
                budget,
                over_budget_count,
                &ink,
                cx,
            ))
            .into_any_element();
    }

    let mut column = div().flex_1().min_h_0().w_full().flex().flex_col();
    if let Some(strip) = match_strip(app, &ink, cx) {
        column = column.child(strip);
    }
    column.child(document).into_any_element()
}

struct LineRowStyle {
    height: f32,
    over_budget: bool,
    dragging_guide: bool,
    /// 本行计量单位数（按词语言是词数、按字语言是字数），右侧数字与列头同口径。
    units: usize,
}

fn line_row(
    app: &OneAsrApp,
    task_id: &str,
    ix: usize,
    line: &str,
    style: LineRowStyle,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let LineRowStyle {
        height,
        over_budget,
        dragging_guide,
        units,
    } = style;
    let ink = ink(cx);
    let editing = app
        .transcript_edit
        .as_ref()
        .filter(|(id, at, _)| id == task_id && *at == ix)
        .map(|(_, _, state)| state.clone());
    let focused = editing
        .as_ref()
        .is_some_and(|state| state.read(cx).focus_handle(cx).is_focused(window));
    let bg = if editing.is_some() {
        ink.raised
    } else if over_budget {
        ink.warn_soft
    } else {
        ink.surface
    };
    let mut row = div()
        .id(ElementId::Name(format!("line-{task_id}-{ix}").into()))
        .test_support()
        .w_full()
        .h(px(height))
        .flex()
        .items_center()
        .gap(px(space::S4))
        .pl(px(space::S4))
        .pr(px(size::SCROLLBAR_GUTTER + space::S1))
        .bg(bg)
        .border_b_1()
        .border_color(ink.border)
        .child(
            div()
                .w(px(32.0))
                .flex_shrink_0()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .font_features(crate::design::tabular())
                .child(format!("{}", ix + 1)),
        );
    if let Some(state) = editing {
        row = row
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                        if ev.keystroke.key.eq_ignore_ascii_case("escape") {
                            cx.stop_propagation();
                            this.cancel_transcript_line(cx);
                        }
                    }))
                    .child(
                        Input::new(&state)
                            .appearance(false)
                            .focus_bordered(false)
                            .h(px(24.0)),
                    ),
            )
            .child(
                div()
                    .id(ElementId::Name(format!("line-units-{task_id}-{ix}").into()))
                    .test_support()
                    .aria_label(units.to_string())
                    .w(px(56.0))
                    .flex()
                    .justify_end()
                    .text_size(px(fs::META))
                    .text_color(ink.faint)
                    .font_features(crate::design::tabular())
                    .child(units.to_string()),
            )
            .when(focused, |this| {
                this.child(
                    div()
                        .absolute()
                        .inset_0()
                        .border_1()
                        .border_color(ink.accent),
                )
            });
    } else {
        let task_id = task_id.to_owned();
        let key_task = task_id.clone();
        let click_task = task_id.clone();
        let hover_bg = if over_budget {
            ink.warn_soft.blend(ink.warn.opacity(0.10))
        } else {
            ink.hover
        };
        let aria_label = if over_budget {
            format!(
                "{} · {} · {}",
                line,
                t(L::TR_EDIT_TIP),
                t(L::TR_OVER_BUDGET)
            )
        } else {
            format!("{} · {}", line, t(L::TR_EDIT_TIP))
        };
        row = row
            .role(Role::Button)
            .aria_label(aria_label)
            .accessibility_id(format!("line-{task_id}-{ix}"))
            .tab_index(0)
            .focus_visible(|style| style.border_color(ink.accent))
            .when(!dragging_guide, |this| {
                this.hover(|style| style.bg(hover_bg))
            })
            .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
                if ev.keystroke.key == "enter" || ev.keystroke.key == " " {
                    this.begin_edit_transcript_line(&key_task, ix, window, cx);
                }
            }))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                if this.is_dragging_guide() {
                    return;
                }
                this.begin_edit_transcript_line(&click_task, ix, window, cx);
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(fs::BODY))
                    .text_color(ink.fg)
                    .child(line.to_owned()),
            )
            .child(
                div()
                    .id(ElementId::Name(format!("line-units-{task_id}-{ix}").into()))
                    .test_support()
                    .aria_label(units.to_string())
                    .w(px(56.0))
                    .flex()
                    .justify_end()
                    .text_size(px(fs::META))
                    .text_color(ink.faint)
                    .font_features(crate::design::tabular())
                    .child(units.to_string()),
            );
        let edit: crate::ui::MenuHandler = Rc::new(cx.listener({
            let edit_id = task_id.clone();
            move |this, _: &ClickEvent, window, cx| {
                this.begin_edit_transcript_line(&edit_id, ix, window, cx);
            }
        }));
        let copy: crate::ui::MenuHandler = {
            let copy_text = line.to_owned();
            Rc::new(cx.listener(move |this, _, _, cx| {
                this.copy_transcript_line(&copy_text, cx);
            }))
        };
        return row
            .context_menu(move |menu, _, _| {
                let edit = edit.clone();
                let copy = copy.clone();
                menu.item(
                    PopupMenuItem::new(t(L::TR_EDIT_LINE))
                        .icon(IconName::PenLine)
                        .on_click(move |e, w, cx| (*edit)(e, w, cx)),
                )
                .item(
                    PopupMenuItem::new(t(L::TR_COPY_LINE))
                        .icon(IconName::Copy)
                        .on_click(move |e, w, cx| (*copy)(e, w, cx)),
                )
            })
            .into_any_element();
    }
    row.into_any_element()
}

/// 扫描版行单位（只在缓存指标缺失时回落）：与缓存版同口径走 core 的
/// `count_line_units`；同族 profile 的 `token_units` 相同，按字/按词各用
/// 一个代表语言即可。
fn line_units(line: &str, char_based: bool) -> usize {
    oneasr_core::sentence_boundary::count_line_units(line, if char_based { "zh" } else { "en" })
}

/// 计数版：单位数由 StagedTranscript 预计算，渲染热路径走这里不重扫文本。
fn line_exceeds_budget_count(
    units: usize,
    budget: oneasr_core::sentence_boundary::SubtitleLineBudget,
) -> bool {
    units > budget.limit as usize
}

/// 一行文稿在给定正文宽度下折成几行视觉行。字符宽按 guide 的同一模型
/// （char_based 每字一 em，西文每字半 em），只用来估行高，不参与排版本身。
fn wrapped_visual_lines_count(chars: usize, char_based: bool, text_w: f32) -> usize {
    if text_w <= 0.0 {
        return 1;
    }
    let char_w = if char_based { fs::BODY } else { fs::BODY * 0.5 };
    let est = chars as f32 * char_w;
    ((est / text_w).ceil() as usize).max(1)
}

/// 逻辑行高：逻辑行编号不变，视觉换行只是把这一行撑高。
/// 编辑态始终单行（输入框横向滚动），正文宽度未测出时按单行。
pub(crate) fn transcript_row_height(
    line: &str,
    char_based: bool,
    body_width: f32,
    editing: bool,
) -> f32 {
    row_height_for(line.chars().count(), char_based, body_width, editing)
}

fn row_height_for(chars: usize, char_based: bool, body_width: f32, editing: bool) -> f32 {
    if editing || body_width <= 0.0 {
        return TRANSCRIPT_ROW_H;
    }
    // 正文宽度要扣掉行内布局占位：序号列（TEXT_COLUMN_LEFT 含左内边距）、
    // 列间距、字数列 56 与右内边距，余下的才是文本列宽。
    let text_w =
        body_width - TEXT_COLUMN_LEFT - space::S4 - 56.0 - (size::SCROLLBAR_GUTTER + space::S1);
    let lines = wrapped_visual_lines_count(chars, char_based, text_w);
    TRANSCRIPT_ROW_H + (lines - 1) as f32 * (fs::BODY * 1.6)
}

fn line_exceeds_budget(
    line: &str,
    budget: oneasr_core::sentence_boundary::SubtitleLineBudget,
) -> bool {
    line_units(line, budget.char_based) > budget.limit as usize
}

fn inspector_panel(
    app: &OneAsrApp,
    task: &Task,
    staged: &StagedTranscript,
    budget: oneasr_core::sentence_boundary::SubtitleLineBudget,
    over_budget_count: usize,
    ink: &crate::design::Ink,
    cx: &mut Context<OneAsrApp>,
) -> impl IntoElement {
    let settings = app.settings();
    let formats = crate::ui::enabled_formats_label(settings);
    let budget_value = format!(
        "{} {}",
        budget.limit,
        if budget.char_based {
            t(L::TR_UNIT_CHARS)
        } else {
            t(L::TR_WORDS)
        }
    );
    let stats = i18n::transcript_size(
        staged.line_count(),
        staged.unit_count(),
        staged.is_char_based(),
        oneasr_core::i18n::ui_lang(),
    );

    let mut panel = div()
        .id("transcript-inspector")
        .test_support()
        .w(px(layout::DETAIL_PANEL_W))
        .flex_shrink_0()
        .min_h_0()
        .flex()
        .flex_col()
        .gap(px(space::S4))
        .p(px(space::S5))
        .bg(ink.raised)
        // 右栏贴边直角，只以左边一条 1px 细线贴着编辑区。
        .border_l_1()
        .border_color(ink.border)
        .overflow_y_scroll()
        .child(
            div()
                .text_size(px(fs::CARD_TITLE))
                .font_weight(FontWeight(600.0))
                .text_color(ink.fg)
                .child(t(L::TR_DETAIL_TITLE)),
        )
        .child(
            div()
                .text_size(px(fs::BODY))
                .font_weight(FontWeight(500.0))
                .text_color(ink.fg)
                .child(task.name.clone()),
        )
        .child(
            div()
                .id("transcript-inspector-stats")
                .test_support()
                .aria_label(stats.clone())
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .child(stats),
        )
        .child(
            crate::ui::kv_text(t(L::TR_LINE_BUDGET), budget_value.clone(), ink)
                .id("transcript-inspector-budget")
                .test_support()
                .aria_label(budget_value),
        )
        .child(crate::ui::kv_text(t(L::S_FORMATS), formats, ink));

    if over_budget_count > 0 {
        panel = panel.child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .px(px(space::S3))
                .py(px(space::S2))
                .rounded(px(radius::CONTROL))
                .bg(ink.warn_soft)
                .text_size(px(fs::META))
                .text_color(ink.warn)
                .child(Icon::new(IconName::TriangleAlert).small())
                .child(i18n::transcript_over_budget(over_budget_count)),
        );
    }

    panel.child(inspector_actions(app, cx))
}

pub(crate) fn guide_unit(char_based: bool) -> f32 {
    if char_based {
        fs::BODY
    } else {
        fs::BODY * 0.5 * LATIN_CHARS_PER_WORD
    }
}

fn guide_readout_label(
    text: String,
    anchor: ReadoutAnchor,
    ink: &crate::design::Ink,
) -> impl IntoElement {
    let label = div()
        .id("transcript-guide-readout")
        .test_support()
        .absolute()
        .top(px(space::S1))
        .max_w(px(READOUT_MAX_W))
        .overflow_hidden()
        .whitespace_nowrap()
        .px(px(space::S2))
        .py(px(space::S1))
        .rounded(px(radius::PILL))
        .bg(ink.raised)
        .border_1()
        .border_color(ink.border)
        .text_size(px(fs::META))
        .text_color(ink.fg)
        .font_features(crate::design::tabular());
    let label = match anchor {
        ReadoutAnchor::After(left) => label.left(px(left)),
        ReadoutAnchor::Before(right) => label.right(px(right)),
    };
    label.aria_label(text.clone()).child(text).with_animation(
        ElementId::Name("guide-readout-in".into()),
        motion::enter(motion::DUR_MICRO),
        |this, p| this.opacity(p),
    )
}

fn header(ink: &crate::design::Ink, readout: Option<impl IntoElement>, char_based: bool) -> Div {
    let head = div()
        .relative()
        .flex()
        .items_center()
        .gap(px(space::S4))
        .pl(px(space::S4))
        .pr(px(size::SCROLLBAR_GUTTER + space::S1))
        .py(px(space::S2))
        .border_b_1()
        .border_color(ink.border)
        .bg(ink.raised)
        .child(
            div()
                .w(px(32.0))
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(t(L::TR_COL_INDEX)),
        );
    head.child(
        div()
            .flex_1()
            .min_w_0()
            .text_size(px(fs::META))
            .text_color(ink.faint)
            .child(t(L::TR_COL_TEXT)),
    )
    .child(
        div()
            .id("transcript-col-units")
            .test_support()
            .aria_label(t(if char_based {
                L::TR_COL_CHARS
            } else {
                L::TR_COL_WORDS
            }))
            .w(px(56.0))
            .flex()
            .justify_end()
            .text_size(px(fs::META))
            .text_color(ink.faint)
            .child(t(if char_based {
                L::TR_COL_CHARS
            } else {
                L::TR_COL_WORDS
            })),
    )
    .children(readout)
}

fn picker_row(
    task: &Task,
    trailing: AnyElement,
    cx: &mut Context<OneAsrApp>,
    on_click: impl Fn(&mut OneAsrApp, &mut Context<OneAsrApp>) + 'static,
) -> AnyElement {
    let ink = ink(cx);
    let id = task.id.clone();
    let ext = task.path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let icon = if oneasr_core::media::is_video_ext(ext) {
        IconName::Video
    } else {
        IconName::AudioLines
    };
    div()
        .id(format!("tr-pick-{id}"))
        .test_support()
        .w_full()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .px(px(space::S2))
        .py(px(space::S1))
        .rounded(px(radius::CONTROL))
        .hover(|s| s.bg(ink.hover))
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| on_click(this, cx)))
        .child(Icon::new(icon).small().text_color(ink.muted))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(fs::BODY))
                .text_color(ink.fg)
                .child(task.name.clone()),
        )
        .child(trailing)
        .into_any_element()
}

fn empty_state(
    app: &OneAsrApp,
    cx: &mut Context<OneAsrApp>,
    task_id: Option<String>,
) -> AnyElement {
    let ink = ink(cx);
    let matched: Vec<&Task> = app
        .queue_view_indices(TaskPageKind::Script)
        .into_iter()
        .map(|ix| &app.tasks()[ix])
        .collect();
    let unmatched: Vec<&Task> = app
        .queue_view_indices(TaskPageKind::Auto)
        .into_iter()
        .map(|ix| &app.tasks()[ix])
        .collect();

    let mut actions = div().flex().items_center().gap(px(space::S2));
    let mut block;
    let mut pickers: Vec<AnyElement> = Vec::new();

    if let Some(id) = task_id {
        // 选中了任务但它还没挂文稿：直接给挂载入口。
        actions = actions.child(
            btn::primary("tr-pick")
                .icon(IconName::FileText)
                .label(t(L::TR_PICK))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.pick_transcript(&id, cx);
                })),
        );
        block = crate::ui::empty_content(
            &ink,
            "tr-empty-title",
            IconName::FileText,
            t(L::TR_NONE_ROW),
            t(L::TR_PAIR_HINT),
            actions.into_any_element(),
        );
    } else if !matched.is_empty() {
        actions = actions.child(
            btn::primary("tr-add-pair")
                .icon(IconName::Plus)
                .label(t(L::MATCH_ADD_PAIR))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.pick_files(cx);
                })),
        );
        // 已有配对任务、尚未选中时，唯一任务列表已由外壳在宽屏左侧 / 窄屏顶部条
        // 渲染（可滚动、可切换）；这里只留简洁引导，不再把同一批任务重复列一遍——
        // 窄窗高度有限，重复 picker 会把空态挤得截断。
        block = crate::ui::empty_content(
            &ink,
            "tr-empty-title",
            IconName::FileText,
            t(L::TR_NO_TASK_EMPTY),
            t(L::TR_NO_TASK_EMPTY_HINT),
            actions.into_any_element(),
        );
    } else {
        actions = actions.child(
            btn::primary("tr-add-pair")
                .icon(IconName::Plus)
                .label(t(L::MATCH_ADD_PAIR))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.pick_files(cx);
                })),
        );
        block = crate::ui::empty_content(
            &ink,
            "tr-empty-title",
            IconName::FileText,
            t(L::MATCH_EMPTY),
            t(L::MATCH_EMPTY_HINT),
            actions.into_any_element(),
        );
        for task in unmatched.iter().take(6) {
            let task_id = task.id.clone();
            pickers.push(picker_row(
                task,
                div()
                    .flex_shrink_0()
                    .text_size(px(fs::META))
                    .text_color(ink.accent_fg)
                    .child(t(L::MATCH_ATTACH))
                    .into_any_element(),
                cx,
                move |this, cx| this.pick_transcript(&task_id, cx),
            ));
        }
    }

    if !pickers.is_empty() {
        block = block.child(
            div()
                .id("transcript-pickers")
                .test_support()
                .w_full()
                .mt(px(space::S3))
                .border_t_1()
                .border_color(ink.border)
                .pt(px(space::S3))
                .flex()
                .flex_col()
                .gap(px(space::S1))
                .children(pickers),
        );
    }

    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .px(px(space::S4))
        .py(px(space::S6))
        .bg(ink.bg)
        .child(block)
        .into_any_element()
}

#[cfg(test)]
mod tests {

    use super::{
        ReadoutAnchor, clamped_guide_offset, guide_offset, guide_unit, line_exceeds_budget,
        readout_anchor, snapped_guide_offset,
    };
    use crate::design::tokens::{fs, space};

    #[test]
    fn over_budget_uses_characters_for_cjk_and_words_for_latin() {
        let zh = oneasr_core::sentence_boundary::subtitle_line_budget("standard", "zh");
        let en = oneasr_core::sentence_boundary::subtitle_line_budget("standard", "en");

        assert!(!line_exceeds_budget(
            "一二三四五六七八九十一二三四五六七八九十一",
            zh
        ));
        assert!(line_exceeds_budget(
            "一二三四五六七八九十一二三四五六七八九十一二三",
            zh
        ));
        assert!(!line_exceeds_budget(
            "one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen",
            en
        ));
        assert!(line_exceeds_budget(
            "one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen",
            en
        ));
    }

    #[test]
    fn row_height_for_matches_scanning_version() {
        use super::{line_exceeds_budget_count, row_height_for, transcript_row_height};
        let long = "字".repeat(120);
        for line in ["短", long.as_str(), "one two three four five six seven"] {
            let chars = line.chars().count();
            for char_based in [true, false] {
                assert_eq!(
                    row_height_for(chars, char_based, 480.0, false),
                    transcript_row_height(line, char_based, 480.0, false)
                );
            }
            let zh = oneasr_core::sentence_boundary::subtitle_line_budget("standard", "zh");
            assert_eq!(
                line_exceeds_budget_count(super::line_units(line, true), zh),
                super::line_exceeds_budget(line, zh)
            );
        }
        assert_eq!(
            row_height_for(999, true, 480.0, true),
            transcript_row_height("x", true, 480.0, true)
        );
    }

    #[test]
    fn guide_defaults_track_the_subtitle_length_budget() {
        assert_eq!(guide_offset(22.0, true), 22.0 * fs::BODY);
        assert_eq!(guide_offset(16.0, true), 16.0 * fs::BODY);

        assert_eq!(guide_offset(88.0, false), 88.0 * fs::BODY * 0.5);
    }

    #[test]
    fn guide_unit_matches_the_default_offsets_step() {
        assert_eq!(guide_unit(true), fs::BODY, "中日韩 1em（1 字）");
        assert_eq!(
            guide_unit(false),
            fs::BODY * 0.5 * super::LATIN_CHARS_PER_WORD,
            "拉丁 1 词（5.5 × 0.5em）"
        );

        assert_eq!(guide_offset(1.0, true), guide_unit(true));
        assert_eq!(guide_offset(22.0, true), 22.0 * guide_unit(true));
        assert_eq!(guide_offset(88.0, false), 16.0 * guide_unit(false));
    }

    #[test]
    fn budget_follows_actual_script_when_task_language_mismatches() {
        use crate::app::task::StagedTranscript;
        use oneasr_core::transcript::{Transcript, TranscriptKind};

        let staged = |text: &str, task_language: &str| {
            StagedTranscript::from_core_with_language(
                &Transcript {
                    text: text.into(),
                    kind: TranscriptKind::Plain,
                    original: String::new(),
                    encoding: None,
                },
                None,
                task_language,
            )
        };

        // 任务语言标错（en/auto）时，中文文稿仍按字计、上限取中文的 22。
        for lang in ["auto", "en"] {
            let zh_staged = staged("预计投资总额达到375亿。\n自2011年转型以来，华谊", lang);
            let b = super::budget_for_transcript("standard", &zh_staged);
            assert!(b.char_based, "lang={lang} 下中文文稿必须按字计");
            assert_eq!(b.limit, 22);
            assert_eq!(zh_staged.measure_language(), "zh");
        }

        // 任务语言是 zh、英文文稿按词计、上限 16。
        let en_staged = staged("This is an English subtitle line with enough words.", "zh");
        let b = super::budget_for_transcript("standard", &en_staged);
        assert!(!b.char_based, "英文文稿应按词计");
        assert_eq!(b.limit, 16);
        assert_eq!(en_staged.measure_language(), "en");

        // 自动任务下韩文不套中文上限：标准档 20，不是 22。
        let ko_staged = staged("이것은 한국어 자막 텍스트입니다", "auto");
        assert_eq!(ko_staged.measure_language(), "ko");
        let b = super::budget_for_transcript("standard", &ko_staged);
        assert!(b.char_based);
        assert_eq!(b.limit, 20);

        // 自动任务下日文认自己的 profile（计量语言是 ja，不是 zh）。
        let ja_staged = staged("日本語の字幕を分割します", "auto");
        assert_eq!(ja_staged.measure_language(), "ja");
        assert!(super::budget_for_transcript("standard", &ja_staged).char_based);
    }

    #[test]
    fn dragging_snaps_to_whole_characters() {
        let unit = fs::BODY;
        assert_eq!(snapped_guide_offset(308.0, unit), 308.0, "整格不动");
        assert_eq!(snapped_guide_offset(303.0, unit), 308.0, "差半个字吸到格上");
        assert_eq!(snapped_guide_offset(297.0, unit), 294.0, "往前吸一格");

        assert_eq!(snapped_guide_offset(104.0, 7.0), 105.0);
    }

    #[test]
    fn long_logical_line_wraps_visually_and_grows_the_row() {
        // 432 字的逻辑行在窄正文里要折多行，行高随视觉行数增长（编号仍是同一行）。
        let long = "字".repeat(432);
        let wide = super::transcript_row_height(&long, true, 1400.0, false);
        let narrow = super::transcript_row_height(&long, true, 700.0, false);
        assert!(wide > super::TRANSCRIPT_ROW_H, "长行必须撑高行：{wide}");
        assert!(narrow > wide, "正文越窄折行越多、行越高：{narrow} > {wide}");
        // 短行、编辑态、宽度未测出时保持单行高。
        assert_eq!(
            super::transcript_row_height("你好世界", true, 1400.0, false),
            super::TRANSCRIPT_ROW_H
        );
        assert_eq!(
            super::transcript_row_height(&long, true, 1400.0, true),
            super::TRANSCRIPT_ROW_H
        );
        assert_eq!(
            super::transcript_row_height(&long, true, 0.0, false),
            super::TRANSCRIPT_ROW_H
        );
        assert_eq!(
            super::wrapped_visual_lines_count(90, true, fs::BODY * 30.0),
            3
        );
    }

    #[test]
    fn snapping_keeps_the_guide_inside_the_text_column() {
        let unit = fs::BODY;
        assert_eq!(snapped_guide_offset(-10_000.0, unit), 0.0);
        assert_eq!(snapped_guide_offset(0.0, unit), 0.0);
        assert_eq!(snapped_guide_offset(unit, unit), unit);
        assert_eq!(snapped_guide_offset(10_000.0, unit), unit * 160.0);
        assert_eq!(snapped_guide_offset(-10_000.0, 0.0), 0.0);
    }

    #[test]
    fn a_narrower_card_pulls_the_guide_back_inside() {
        let unit = fs::BODY;
        assert_eq!(clamped_guide_offset(700.0, unit, 900.0), 700.0);
        let pulled = clamped_guide_offset(700.0, unit, 400.0);
        assert_eq!(pulled, 400.0 - super::TEXT_COLUMN_LEFT - space::S4);
        assert!(pulled < 700.0);
        assert_eq!(clamped_guide_offset(0.0, unit, 10.0), 0.0);
        assert_eq!(clamped_guide_offset(-20.0, unit, 900.0), 0.0);
        assert_eq!(clamped_guide_offset(700.0, unit, 0.0), 700.0);
    }

    #[test]
    fn the_readout_flips_left_and_hugs_the_line() {
        let content = 900.0;
        let gap = super::GUIDE_GRAB_PX * 2.0 + space::S1;
        let line = super::TEXT_COLUMN_LEFT + 100.0;

        assert_eq!(
            readout_anchor(100.0, content),
            ReadoutAnchor::After(line + gap)
        );

        match readout_anchor(700.0, content) {
            ReadoutAnchor::Before(right) => {
                let readout_right = content - right;
                assert!(
                    (readout_right - (super::TEXT_COLUMN_LEFT + 700.0 - gap)).abs() < 1e-3,
                    "翻边后读数的右边缘必须贴着线：{readout_right}"
                );
            }
            other => panic!("靠右时必须翻到线的左侧，实际 {other:?}"),
        }

        assert_eq!(readout_anchor(9_000.0, content), ReadoutAnchor::Before(0.0));

        for guide in [-50.0, 0.0, 100.0, 700.0, 9_000.0] {
            for content in [400.0, 800.0] {
                if let ReadoutAnchor::Before(right) = readout_anchor(guide, content) {
                    assert!(
                        right >= 0.0,
                        "guide={guide} content={content} → right={right}"
                    );
                }
            }
        }
    }
}

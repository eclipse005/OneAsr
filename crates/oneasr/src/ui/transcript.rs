use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::{Scrollbar, v_virtual_list};
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::input::{Editor, GutterStyle};
use gpui_kit::component::menu::{ContextMenuExt, DropdownMenu, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Disableable, Icon, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::app::task::{StagedTranscript, Task, TaskPageKind, TaskStatus};
use crate::design::ink;

use crate::design::tokens::{fs, layout, radius, size, space};
use crate::i18n::{self, L, t};
use crate::ui::btn;

const TWO_PANE_MIN: f32 = 1080.;
const LIST_HEADER_H: f32 = 36.;
// 紧凑窗口顶栏列表恰好露出整 2 行，避免第 3 行被字中腰斩，同时把更多高度留给编辑器。
const COMPACT_STRIP_H: f32 = LIST_HEADER_H + size::ROW_2 * 2. + 1.;

type ActionHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

pub fn match_actions(
    app: &OneAsrApp,
    width: layout::Width,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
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
        .accessibility_label(if armed {
            t(L::QUEUE_CLEAR_CONFIRM)
        } else {
            t(L::QUEUE_CLEAR)
        })
        .when(width.is_wide(), |b| {
            b.label(if armed {
                t(L::QUEUE_CLEAR_CONFIRM)
            } else {
                t(L::QUEUE_CLEAR)
            })
            .min_w(px(88.0))
        })
        .disabled(!has_matched)
        .tooltip(if armed {
            t(L::QUEUE_CLEAR_CONFIRM)
        } else if has_matched {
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
        .child(
            btn::secondary("match-add")
                .icon(IconName::Plus)
                .label(t(L::MATCH_ADD_TASK))
                .accessibility_label(t(L::MATCH_ADD_TASK))
                .tooltip(t(L::MATCH_ADD_TASK_TIP))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.pick_files(cx);
                })),
        )
        .child(primary)
        .into_any_element()
}

fn pill(
    id: &'static str,
    label: impl Into<SharedString>,
    ink: &crate::design::Ink,
) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .flex_shrink_0()
        .rounded(px(radius::PILL))
        .px(px(space::S2))
        .bg(ink.warn_soft)
        .text_color(ink.warn)
        .text_size(px(fs::META))
        .child(label.into())
}

fn match_list_panel(
    viewport: f32,
    app: &OneAsrApp,
    ink: &crate::design::Ink,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let indices = app.queue_view_indices(TaskPageKind::Script);
    let count = indices.len();
    let wide = viewport >= TWO_PANE_MIN;
    let unpaired = indices
        .iter()
        .filter(|&&ix| !app.tasks()[ix].has_script())
        .count();
    let header = div()
        .w_full()
        .h(px(LIST_HEADER_H))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .px(px(space::S3))
        .border_b_1()
        .border_color(ink.border)
        .bg(ink.raised)
        .child(
            div()
                .flex_1()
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
        )
        .when(unpaired > 0, |d| {
            d.child(pill(
                "match-unpaired-badge",
                i18n::match_unpaired_count(unpaired, app.ui_lang()),
                ink,
            ))
        });

    let body = {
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
        .id(if wide {
            "match-list-panel"
        } else {
            "match-strip"
        })
        .test_support()
        .when(wide, |d| {
            d.w(px(if viewport >= 1280. { 344. } else { 312. }))
                .border_r_1()
        })
        .when(!wide, |d| d.w_full().h(px(COMPACT_STRIP_H)).border_b_1())
        .flex_shrink_0()
        .min_h_0()
        .flex()
        .flex_col()
        // 左栏贴边直角，只以右边一条 1px 细线贴着编辑区。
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

fn script_name(st: &StagedTranscript) -> String {
    st.path
        .as_ref()
        .and_then(|p| p.file_name())
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| t(L::SCRIPT_LABEL).to_owned())
}

fn same_stem(a: &std::path::Path, b: &std::path::Path) -> bool {
    let key = |p: &std::path::Path| p.file_stem().map(|s| s.to_string_lossy().to_lowercase());
    matches!((key(a), key(b)), (Some(x), Some(y)) if x == y)
}

/// 同名自动配对时只展示简短格式标（SRT / TXT），避免与上方媒体名逐字重复；
/// 仅当挂载了不同名文稿时才展示完整文稿文件名。
fn script_row_label(task: &Task, st: &StagedTranscript) -> String {
    if let Some(path) = st.path.as_deref()
        && same_stem(path, &task.path)
        && let Some(ext) = path.extension().and_then(|e| e.to_str())
        && !ext.is_empty()
    {
        return ext.to_ascii_uppercase();
    }
    script_name(st)
}

fn drop_target<E: InteractiveElement>(el: E, task: &Task, cx: &mut Context<OneAsrApp>) -> E {
    let id = task.id.clone();
    el.can_drop(|drag, _, _| drag.is::<ExternalPaths>())
        .on_drop(cx.listener(move |this, paths: &ExternalPaths, window, cx| {
            cx.stop_propagation();
            this.external_drag_over = false;
            let paths = paths.paths();
            if let [path] = paths
                && path
                    .extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|ext| {
                        oneasr_core::transcript::TRANSCRIPT_EXTS
                            .iter()
                            .any(|e| ext.eq_ignore_ascii_case(e))
                    })
            {
                this.attach_dropped_transcript(&id, path.clone(), window, cx);
            } else {
                this.add_paths(paths.to_vec(), cx)
            }
            cx.notify();
        }))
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

    let has_script = task.has_script();
    let label = t(if has_script {
        L::MATCH_REPLACE
    } else {
        L::MATCH_ATTACH
    });
    let status = match_status_label(task);
    let color = match task.status {
        _ if !has_script => ink.warn,
        TaskStatus::Done => ink.success,
        TaskStatus::Error => ink.danger,
        TaskStatus::Processing => ink.accent_fg,
        _ if selected => ink.accent_fg,
        _ => ink.muted,
    };
    let detail = div()
        .flex()
        .items_center()
        .min_w_0()
        .text_size(px(fs::META))
        .text_color(ink.muted)
        .whitespace_nowrap();
    let filename = |st: &StagedTranscript| {
        div()
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .child(script_row_label(task, st))
    };
    let detail = if task.interrupted || task.status != TaskStatus::Pending {
        detail
            .child(
                div()
                    .flex_shrink_0()
                    .text_color(if task.interrupted { ink.warn } else { color })
                    .child(status),
            )
            .when_some(task.script(), |d, st| d.child(" · ").child(filename(st)))
    } else if let Some(st) = task.script() {
        let suffix = if st.dirty() {
            t(L::TR_UNSAVED).to_owned()
        } else {
            i18n::script_lines_in(app.ui_lang(), st.line_count())
        };
        detail.child(filename(st)).child(
            div()
                .flex_shrink_0()
                .when(st.dirty(), |d| d.text_color(ink.warn))
                .child(format!(" · {suffix}")),
        )
    } else {
        detail
            .text_color(ink.warn)
            .text_ellipsis()
            .child(t(L::MATCH_UNPAIRED))
    };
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
                .h(px(28.0))
                .w(px(28.0))
                .icon(Icon::default().data(btn::STOP_GLYPH))
                .accessibility_label(label)
                .tooltip(label)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.stop_task(&run_id, cx);
                }))
                .into_any_element()
        } else {
            let blocked = app.start_blocker_for(task);
            let verb = t(L::TASK_START_ALIGN);
            let mut button = btn::ghost(ElementId::Name(format!("match-run-{run_id}").into()))
                .small()
                .h(px(28.0))
                .w(px(28.0))
                .icon(IconName::Play)
                .accessibility_label(verb)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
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

    let replace_id = id.clone();
    let replace: ActionHandler = Rc::new(cx.listener(move |this, _: &ClickEvent, window, cx| {
        cx.stop_propagation();
        this.select_match(&replace_id, cx);
        if has_script {
            this.replace_transcript_for(&replace_id, window, cx);
        } else {
            this.pick_transcript(&replace_id, cx);
        }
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
    let remove_task: ActionHandler = Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
        cx.stop_propagation();
        this.remove_task(&remove_task_id, cx)
    }));

    let attach = btn::ghost(ElementId::Name(format!("match-attach-{id}").into()))
        .small()
        .size(px(28.))
        .icon(IconName::FileText)
        .when(!has_script, |b| b.text_color(ink.warn))
        .accessibility_label(label)
        .tooltip(if script_locked {
            t(L::WHY_LOCKED)
        } else {
            label
        })
        .disabled(script_locked)
        .on_click({
            let f = replace.clone();
            move |e, w, c| f(e, w, c)
        });
    let delete = btn::ghost(ElementId::Name(format!("match-delete-{id}").into()))
        .small()
        .size(px(28.))
        .icon(IconName::Trash)
        .accessibility_label(t(L::TASK_REMOVE))
        .tooltip(if row_locked {
            t(L::WHY_LOCKED)
        } else {
            t(L::TASK_REMOVE)
        })
        .disabled(row_locked)
        .on_click({
            let f = remove_task.clone();
            move |e, w, c| f(e, w, c)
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
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.match_focus.focus(window, cx);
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
                .w(px(36.0))
                .h(px(36.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(radius::CONTROL))
                .bg(ink.raised)
                .child(Icon::new(icon).small().text_color(color)),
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
                .child(detail),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(2.))
                .flex_shrink_0()
                .child(attach)
                .child(run_button)
                .child(delete),
        );
    if !selected {
        row = row.hover(|s| s.bg(ink.hover));
    }
    drop_target(row, task, cx)
        .context_menu(move |menu, _, _| {
            let replace = replace.clone();
            let remove_script = remove_script.clone();
            let open_folder = open_folder.clone();
            let remove_task = remove_task.clone();
            menu.item(
                PopupMenuItem::new(label)
                    .icon(IconName::FileText)
                    .disabled(script_locked)
                    .on_click(move |e, w, cx| (*replace)(e, w, cx)),
            )
            .item(
                PopupMenuItem::new(t(L::TR_REMOVE))
                    .icon(IconName::Trash)
                    .disabled(script_locked || !has_script)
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
        })
        .into_any_element()
}
/// 预算直接用 StagedTranscript 缓存的整份计量语言（正文主导文字系统定下，
/// 任务语言只兜底）：任务语言标错时这里已经是正文的语言，字/词上限与列头
/// 计数、智能断句一致，日文/韩文/泰文也不会被套成中文的上限。
pub(crate) fn budget_for_transcript(
    preset: &str,
    staged: &StagedTranscript,
) -> oneasr_core::sentence_boundary::SubtitleLineBudget {
    oneasr_core::sentence_boundary::subtitle_line_budget(preset, staged.measure_language())
}

pub fn render(app: &OneAsrApp, window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let viewport = f32::from(window.viewport_size().width);
    // 文稿页只需两栏，可以比全局宽屏布局更早展开。
    let wide = viewport >= TWO_PANE_MIN;
    let empty = div()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .bg(ink.surface);
    if app.queue_view_indices(TaskPageKind::Script).is_empty() {
        return empty
            .id("match-empty")
            .test_support()
            .child(super::empty_content(
                &ink,
                "match-empty-title",
                IconName::FileText,
                t(L::MATCH_EMPTY),
                t(L::MATCH_ADD_TASK_TIP),
                btn::primary("match-empty-add")
                    .icon(IconName::Plus)
                    .label(t(L::MATCH_ADD_TASK))
                    .on_click(cx.listener(|this, _, _, cx| this.pick_files(cx)))
                    .into_any_element(),
            ))
            .into_any_element();
    }
    let body =
        match app.match_selected_task() {
            None => empty
                .id("transcript-no-selection")
                .test_support()
                .child(super::empty_content(
                    &ink,
                    "tr-empty-title",
                    IconName::FileText,
                    t(L::TR_NO_TASK_TITLE),
                    t(L::TR_NO_TASK_EMPTY_HINT),
                    div().into_any_element(),
                ))
                .into_any_element(),
            Some(task) => {
                if let Some(st) = task.script() {
                    document(app, task, st, wide, cx)
                } else {
                    let id = task.id.clone();
                    drop_target(
                        empty
                            .id("transcript-unpaired")
                            .test_support()
                            .gap(px(space::S3))
                            .px(px(space::S6)),
                        task,
                        cx,
                    )
                    .child(super::empty_content(
                        &ink,
                        "tr-empty-title",
                        IconName::FileText,
                        t(L::TR_NONE_ROW),
                        t(L::TR_UNPAIRED_HINT),
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(space::S3))
                            .child(
                                div()
                                    .max_w(px(520.0))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .rounded(px(radius::PILL))
                                    .px(px(space::S3))
                                    .py(px(space::S1))
                                    .bg(ink.raised)
                                    .text_size(px(fs::META))
                                    .text_color(ink.muted)
                                    .child(task.name.clone()),
                            )
                            .child(
                                btn::primary("tr-pick-script")
                                    .icon(IconName::FileText)
                                    .label(t(L::TR_PICK))
                                    .disabled(task.status.locks_transcript_actions())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.pick_transcript(&id, cx)
                                    })),
                            )
                            .into_any_element(),
                    ))
                    .into_any_element()
                }
            }
        };
    div()
        .flex_1()
        .w_full()
        .min_h_0()
        .flex()
        .when(!wide, |d| d.flex_col())
        .child(match_list_panel(viewport, app, &ink, cx))
        .child(body)
        .into_any_element()
}

fn document_actions(
    task: &Task,
    st: &StagedTranscript,
    wide: bool,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let locked = task.status.locks_transcript_actions();
    let can_save = !locked && st.dirty() && st.path.is_some();
    let id = task.id.clone();
    let smart = btn::ghost("tr-smart")
        .small()
        .icon(IconName::Scissors)
        .when(wide, |b| b.label(t(L::TR_SPLIT)))
        .accessibility_label(t(L::TR_SPLIT))
        .tooltip(t(if locked {
            L::WHY_LOCKED
        } else {
            L::TR_SPLIT_TIP
        }))
        .disabled(locked)
        .on_click(cx.listener(move |this, _, _, cx| this.smart_break(&id, cx)));
    let id = task.id.clone();
    let polish: ActionHandler =
        Rc::new(cx.listener(move |this, _, window, cx| this.request_polish(&id, window, cx)));
    let id = task.id.clone();
    let reload: ActionHandler =
        Rc::new(cx.listener(move |this, _, window, cx| this.reread_transcript(&id, window, cx)));
    let mut actions = div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(space::S2))
        .child(smart);
    if wide {
        actions = actions
            .child(
                btn::ghost("tr-polish")
                    .small()
                    .icon(IconName::WandSparkles)
                    .label(t(L::TR_POLISH))
                    .tooltip(t(if locked {
                        L::WHY_LOCKED
                    } else {
                        L::TR_POLISH_TIP
                    }))
                    .disabled(locked)
                    .on_click(move |e, w, c| polish(e, w, c)),
            )
            .child(
                btn::ghost("tr-reread")
                    .small()
                    .icon(IconName::RefreshCw)
                    .accessibility_label(t(L::TR_RELOAD))
                    .tooltip(t(if locked {
                        L::WHY_LOCKED
                    } else {
                        L::TR_RELOAD_TIP
                    }))
                    .disabled(locked)
                    .on_click(move |e, w, c| reload(e, w, c)),
            );
    } else {
        actions = actions.child(
            btn::ghost("tr-more")
                .small()
                .icon(IconName::Ellipsis)
                .accessibility_label(t(L::TASK_MORE))
                .tooltip(t(L::TASK_MORE))
                .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                    let polish = polish.clone();
                    let reload = reload.clone();
                    menu.item(
                        PopupMenuItem::new(t(L::TR_POLISH))
                            .icon(IconName::WandSparkles)
                            .disabled(locked)
                            .on_click(move |e, w, c| polish(e, w, c)),
                    )
                    .item(
                        PopupMenuItem::new(t(L::TR_RELOAD))
                            .icon(IconName::RefreshCw)
                            .disabled(locked)
                            .on_click(move |e, w, c| reload(e, w, c)),
                    )
                }),
        );
    }
    let id = task.id.clone();
    let save = if can_save {
        btn::primary("tr-save")
    } else {
        btn::secondary("tr-save")
    };
    actions.child(
        save.small()
            .icon(IconName::Save)
            .label(t(if wide { L::TR_SAVE } else { L::S_SAVE }))
            .disabled(!can_save)
            .tooltip(t(if locked {
                L::WHY_LOCKED
            } else if can_save {
                L::TR_SAVE_TIP
            } else {
                L::S_NO_CHANGES
            }))
            .on_click(cx.listener(move |this, _, _, cx| this.save_transcript(&id, cx))),
    )
}

fn document(
    app: &OneAsrApp,
    task: &Task,
    st: &StagedTranscript,
    wide: bool,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let lang = app.ui_lang();
    let ed = app
        .transcript_editor
        .as_ref()
        .expect("mounted script editor");
    let script_file = script_name(st);
    let mut stats =
        i18n::transcript_size(st.line_count(), st.unit_count(), st.is_char_based(), lang);
    if let Some(rate) = task
        .duration_seconds()
        .and_then(|secs| st.speech_rate(secs))
    {
        stats.push_str(" · ");
        stats.push_str(&i18n::transcript_rate(rate.per_second, !rate.spaced));
    }
    let meta = format!("{script_file} · {stats}");
    let header_script = script_row_label(task, st);
    let header = div()
        .id("transcript-doc-bar")
        .test_support()
        .w_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(space::S3))
        .border_b_1()
        .border_color(ink.border)
        .bg(ink.surface)
        .px(px(space::S4))
        .py(px(space::S2))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::S2))
                        .min_w_0()
                        .child(
                            div()
                                .id("transcript-doc-title")
                                .test_support()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(fs::BODY))
                                .font_weight(FontWeight(600.))
                                .text_color(ink.fg)
                                .child(task.name.clone()),
                        )
                        .when(st.dirty(), |d| {
                            d.child(pill("transcript-dirty-badge", t(L::TR_UNSAVED), &ink))
                        }),
                )
                .child(
                    // 文件名先截断，行数 / 词数 / 语速固定不收缩，窄窗与英文按钮下也保持完整可读。
                    div()
                        .id("transcript-context-meta")
                        .test_support()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(space::S1))
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .aria_label(meta)
                        .child(
                            div()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(header_script),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .whitespace_nowrap()
                                .font_features(crate::design::tabular())
                                .child(format!("· {stats}")),
                        ),
                ),
        )
        .child(document_actions(task, st, wide, cx));

    let budget = budget_for_transcript(&app.settings().subtitle_length_preset, st);
    let label = i18n::transcript_budget_pill(budget.limit as usize, budget.char_based, lang);
    let out_formats =
        i18n::transcript_output_format(&super::enabled_formats_label(app.settings()), lang);
    let over = ed.over_count();
    let strip = || {
        div()
            .w_full()
            .flex_shrink_0()
            .px(px(space::S4))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(space::S3))
            .text_size(px(fs::META))
            .text_color(ink.muted)
            .bg(ink.raised)
            .border_color(ink.border)
            .whitespace_nowrap()
    };
    let diag = strip()
        .id("transcript-diag-bar")
        .test_support()
        .h(px(32.))
        .border_b_1()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .min_w_0()
                .overflow_hidden()
                .child(
                    div()
                        .id("transcript-budget-badge")
                        .test_support()
                        .flex_shrink_0()
                        .aria_label(label.clone())
                        .child(label),
                )
                .child(div().flex_shrink_0().text_color(ink.faint).child("·"))
                .child(
                    div()
                        .id("transcript-format-badge")
                        .test_support()
                        .flex_shrink_0()
                        .text_color(ink.faint)
                        .child(out_formats),
                )
                .when(st.is_srt_line_count_mismatch(), |d| {
                    d.child(div().flex_shrink_0().text_color(ink.faint).child("·"))
                        .child(
                            div()
                                .id("transcript-srt-mismatch")
                                .test_support()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_color(ink.warn)
                                .child(t(L::TR_SRT_COUNT_CHANGED)),
                        )
                }),
        )
        .when(over > 0, |d| {
            let jump_label = i18n::transcript_over_budget_jump(over, lang);
            let jump_tip = t(L::TR_OVER_BUDGET_TIP);
            d.child(
                // 独立琥珀语义按钮：悬停与聚焦仍保持琥珀警戒态，不被默认幽灵按钮刷成青色。
                div()
                    .id("transcript-over-budget")
                    .test_support()
                    .flex_shrink_0()
                    .h(px(24.))
                    .px(px(space::S2))
                    .rounded(px(radius::PILL))
                    .border_1()
                    .border_color(ink.warn.alpha(0.28))
                    .bg(ink.warn_soft)
                    .hover(|s| {
                        s.bg(ink.warn.alpha(0.22))
                            .border_color(ink.warn.alpha(0.45))
                    })
                    .focus_visible(|s| s.border_color(ink.warn))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .text_size(px(fs::META))
                    .font_weight(FontWeight(500.))
                    .text_color(ink.warn)
                    .role(Role::Button)
                    .tab_index(0)
                    .aria_label(jump_label.clone())
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(jump_tip).build(window, cx)
                    })
                    .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                        if ev.keystroke.key == "enter" || ev.keystroke.key == " " {
                            this.jump_next_over_budget_line(window, cx);
                            cx.stop_propagation();
                        }
                    }))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.jump_next_over_budget_line(window, cx)
                    }))
                    .child(
                        Icon::new(IconName::TriangleAlert)
                            .xsmall()
                            .text_color(ink.warn),
                    )
                    .child(jump_label),
            )
        });
    let editor = Editor::new(&ed.state)
        .h_full()
        .w_full()
        .appearance(false)
        .bordered(false)
        .readonly(task.status.locks_transcript_actions())
        .aria_label(t(L::TR_EDITOR_ARIA))
        .font_family(cx.theme().font_family.clone())
        .text_size(px(fs::BODY))
        .line_height(relative(1.65))
        .gutter_style(
            GutterStyle::default()
                .with_line_number_color(ink.faint)
                .with_active_line_number_color(ink.fg)
                .with_line_number_font_size(px(fs::META))
                .with_gap(px(14.)),
        );
    let wrap = drop_target(
        div()
            .id("transcript-editor-wrap")
            .test_support()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .bg(ink.surface),
        task,
        cx,
    )
    .child(editor);
    let row = ed.cursor_line.min(st.lines().len().saturating_sub(1));
    let line_text = st.lines().get(row).map(String::as_str).unwrap_or("");
    let units = oneasr_core::sentence_boundary::count_line_units(line_text, st.measure_language());
    let status = i18n::transcript_cursor_status(
        row + 1,
        units,
        budget.limit as usize,
        budget.char_based,
        lang,
    );
    let footer = strip()
        .id("transcript-editor-footer")
        .test_support()
        .h(px(28.))
        .border_t_1()
        .child(
            div()
                .id("transcript-cursor-status")
                .test_support()
                .font_features(crate::design::tabular())
                .aria_label(status.clone())
                .when(units > budget.limit as usize, |d| d.text_color(ink.warn))
                .child(status),
        )
        .when(wide, |d| {
            d.child(
                div()
                    .id("transcript-editor-hints")
                    .test_support()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_color(ink.faint)
                    .child(t(L::TR_EDITOR_HINTS)),
            )
        });
    div()
        .id("transcript-document")
        .test_support()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .flex()
        .flex_col()
        .bg(ink.surface)
        .child(header)
        .child(diag)
        .child(wrap)
        .child(footer)
        .into_any_element()
}

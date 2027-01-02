use gpui_kit::component::Selectable as _;
use std::rc::Rc;

use crate::ui::menu::{ContextMenuExt, DropdownMenuExt, OneAsrMenuItem};
use gpui_kit::assets::IconName;
use gpui_kit::base::{Scrollbar, v_virtual_list};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::hover_card::HoverCard;
use gpui_kit::component::input::{Editor, GutterStyle, Redo, Undo};
use gpui_kit::component::{ActiveTheme as _, Disableable, Icon, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::app::task::{StagedTranscript, Task, TaskPageKind, TaskStatus};
use crate::app::transcript::{
    HistoryOp, PRESETS, TranscriptEditorState, TranscriptLengthRule, clamp_limit,
};
use crate::design::{ink, motion};
use gpui_kit::base::motion::{PresenceSample, spring};
mod search;

fn presence(
    id: &'static str,
    show: bool,
    enter_duration: std::time::Duration,
    window: &mut Window,
    cx: &mut App,
) -> PresenceSample {
    motion::presence_sample(id, show, enter_duration, window, cx)
}

fn cached_label(
    id: &'static str,
    label: Option<String>,
    window: &mut Window,
    cx: &mut App,
) -> String {
    let cache = window.use_keyed_state(id, cx, |_, _| std::cell::RefCell::new(String::new()));
    let mut last = cache.read(cx).borrow_mut();
    if let Some(text) = label {
        *last = text;
    }
    last.clone()
}

use gpui_kit::component::{input::Input, tooltip::Tooltip};

use crate::design::tokens::{fs, layout, radius, size, space};
use crate::i18n::{self, L, t};
use crate::ui::btn;

const TWO_PANE_MIN: f32 = 1080.;

fn transcript_facts(app: &OneAsrApp) -> crate::ui::policy::TranscriptFacts {
    let task = app.match_selected_task();
    crate::ui::policy::TranscriptFacts {
        script_rows: app.queue_view_indices(TaskPageKind::Script).len(),
        selected: app.selected_count_for(TaskPageKind::Script),
        unpaired: task.is_some_and(|task| task.script().is_none()),
        can_save: task.is_some_and(|task| {
            !task.status.locks_transcript_actions()
                && task
                    .script()
                    .is_some_and(|st| st.dirty() && st.can_save_in_place())
        }),
    }
}
// 紧凑窗口顶栏列表恰好露出整 2 行，避免第 3 行被字中腰斩，同时把更多高度留给编辑器。
const COMPACT_STRIP_H: f32 = size::ROW_2 * 2. + 1.;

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
    let header_owns = matches!(
        crate::ui::policy::transcript_commit(transcript_facts(app)),
        crate::ui::policy::TranscriptCommit::HeaderStart
    );
    let ready_pending: Vec<&Task> = matched
        .iter()
        .copied()
        .filter(|t| t.status == TaskStatus::Pending && t.has_script())
        .collect();
    let blocked = ready_pending
        .iter()
        .find_map(|task| app.start_blocker_for(task))
        .map(|reason| i18n::short_reason_in(app.ui_lang(), &reason));
    let can_start = !ready_pending.is_empty() && blocked.is_none();

    let armed = app.clear_armed_for(TaskPageKind::Script);
    let mut clear = btn::danger_ghost("match-clear")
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

    let mut start = btn::commit("match-start-all", header_owns)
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

    let add = btn::secondary("match-add")
        .icon(IconName::Plus)
        .label(L::MATCH_ADD_TASK.get(app.ui_lang()))
        .accessibility_label(L::MATCH_ADD_TASK.get(app.ui_lang()))
        .tooltip(t(L::MATCH_ADD_TASK_TIP))
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            this.pick_files(cx);
        }));
    let add = if has_matched {
        add.secondary()
    } else {
        add.ghost()
    };

    div()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .child(clear)
        .child(add)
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
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let indices = app.queue_view_indices(TaskPageKind::Script);
    let total = indices.len();
    let wide = viewport >= TWO_PANE_MIN;
    let body = {
        let sizes = app.queue_item_sizes_for(TaskPageKind::Script);
        let multi_mode = app.selected_count_for(TaskPageKind::Script) >= 2;
        let batch_ctx = multi_mode.then(|| build_match_batch_ctx(app, cx));
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .child(
                v_virtual_list(cx.entity(), "match-list", sizes, {
                    move |app, range, window, cx| {
                        // 与队列页同一条尾留白：行高表多出来的下标要还一个空行，
                        // 否则虚拟列表按下标 zip 时后面的行会错位。
                        let row_count = indices.len();
                        let mut blocker_memo = std::collections::HashMap::<
                            (&str, Option<&str>, bool),
                            Option<String>,
                        >::new();
                        let mut rows = Vec::with_capacity(range.len());
                        for view_ix in range {
                            if view_ix >= row_count {
                                rows.push(
                                    div()
                                        .w_full()
                                        .h(px(crate::app::BATCH_BAR_CLEARANCE))
                                        .into_any_element(),
                                );
                                continue;
                            }
                            let Some(task) = indices
                                .get(view_ix)
                                .and_then(|&task_ix| app.tasks().get(task_ix))
                            else {
                                rows.push(div().w_full().h(px(size::ROW_2)).into_any_element());
                                continue;
                            };
                            let selected = app.is_row_selected(TaskPageKind::Script, &task.id);
                            rows.push(match_row(
                                app,
                                task,
                                selected,
                                multi_mode,
                                batch_ctx.as_ref(),
                                &mut blocker_memo,
                                window,
                                cx,
                            ));
                        }
                        rows
                    }
                })
                .track_scroll(&app.match_scroll),
            )
            .child(Scrollbar::vertical(&app.match_scroll))
            .children(match_batch_bar(app, ink, total, window, cx))
            .into_any_element()
    };

    let area_add: ActionHandler = Rc::new(cx.listener(|this, _: &ClickEvent, _, cx| {
        this.pick_files(cx);
    }));
    let area_select_all: ActionHandler = Rc::new(cx.listener(|this, _: &ClickEvent, _, cx| {
        this.select_all_on_page(TaskPageKind::Script, cx);
    }));
    let area_clear: ActionHandler = Rc::new(cx.listener(|this, _: &ClickEvent, _, cx| {
        this.clear_all(cx);
    }));
    let select_all_disabled = total == 0 || app.all_selected_for(TaskPageKind::Script);
    let clear_armed = app.clear_armed_for(TaskPageKind::Script);
    let clear_disabled = total == 0;

    list_drop_target(div(), cx)
        .id(if wide {
            "match-list-panel"
        } else {
            "match-strip"
        })
        .test_support()
        .when(wide, |d| {
            d.w(relative(1. / 3.)).min_w(px(320.)).border_r_1()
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
        .on_action(cx.listener(|this, _: &crate::TranscriptFind, w, cx| {
            this.open_transcript_search(false, w, cx)
        }))
        .on_action(cx.listener(|this, _: &crate::TranscriptReplace, w, cx| {
            this.open_transcript_search(true, w, cx)
        }))
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            if this.consume_row_swipe_click() {
                return;
            }
            this.clear_match_selection(cx);
        }))
        .context_menu(move |menu, _, _| {
            let add = area_add.clone();
            let select_all = area_select_all.clone();
            let clear = area_clear.clone();
            menu.item(
                OneAsrMenuItem::new(t(L::MATCH_ADD_TASK))
                    .icon(IconName::Plus)
                    .on_click(move |e, w, c| (*add)(e, w, c)),
            )
            .item(
                OneAsrMenuItem::new(t(L::QUEUE_SELECT_ALL))
                    .icon(IconName::Check)
                    .disabled(select_all_disabled)
                    .on_click(move |e, w, c| (*select_all)(e, w, c)),
            )
            .item(OneAsrMenuItem::separator())
            .item(
                OneAsrMenuItem::new(if clear_armed {
                    t(L::QUEUE_CLEAR_CONFIRM)
                } else {
                    t(L::QUEUE_CLEAR)
                })
                .icon(IconName::Trash)
                .danger()
                .disabled(clear_disabled)
                .on_click(move |e, w, c| (*clear)(e, w, c)),
            )
        })
        .child(body)
        .into_any_element()
}

#[derive(Clone, Default)]
struct MatchBatchSnapshot {
    count: usize,
    total: usize,
    can_start: bool,
    has_active: bool,
    removable: bool,
}

fn match_batch_bar(
    app: &OneAsrApp,
    ink: &crate::design::Ink,
    total: usize,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Option<AnyElement> {
    let ids = app.selected_ids_for(TaskPageKind::Script);
    let visible = ids.len() >= 2;
    let sample = presence(
        "match-batch-bar-presence",
        visible,
        cx.theme().motion_tokens().duration_normal,
        window,
        cx,
    );
    let offset = motion::overlay_slide_offset(
        "match-batch-bar-presence",
        visible,
        sample.should_render(),
        cx.theme()
            .motion_tokens()
            .distance_medium
            .to_pixels(window.rem_size()),
        window,
        cx,
    );
    let cache = window.use_keyed_state("match-batch-bar-snapshot", cx, |_, _| {
        std::cell::RefCell::new(MatchBatchSnapshot::default())
    });
    if visible {
        let tasks: Vec<&Task> = ids
            .iter()
            .filter_map(|id| app.tasks().iter().find(|t| t.id == *id))
            .collect();
        let startable: Vec<&Task> = tasks
            .iter()
            .copied()
            .filter(|t| {
                !matches!(t.status, TaskStatus::Processing | TaskStatus::Queued) && t.has_script()
            })
            .collect();
        let can_start = !startable.is_empty()
            && startable
                .iter()
                .all(|task| app.start_blocker_for(task).is_none());
        let has_active = tasks
            .iter()
            .any(|t| matches!(t.status, TaskStatus::Processing | TaskStatus::Queued));
        let removable = tasks.iter().any(|t| !t.status.locks_row_actions());
        *cache.read(cx).borrow_mut() = MatchBatchSnapshot {
            count: tasks.len(),
            total,
            can_start,
            has_active,
            removable,
        };
    }
    if !sample.should_render() {
        return None;
    }
    let snap = cache.read(cx).borrow().clone();
    let count_label = i18n::selected_count_in(app.ui_lang(), snap.count);
    let narrow_bar = f32::from(window.viewport_size().width) < layout::WIDE_MIN;
    let bar_base = div()
        .flex()
        .items_center()
        .gap(px(if narrow_bar { 2.0 } else { space::S1 }))
        .px(px(if narrow_bar { space::S1 } else { space::S2 }))
        .py(px(5.0))
        .max_w_full()
        .min_w_0()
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
            .id("match-batch-bar")
            .test_support()
            .occlude()
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .id("match-batch-count")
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
            .when(snap.count < snap.total, |d| {
                let label = L::QUEUE_SELECT_ALL.get(app.ui_lang());
                let button = if narrow_bar {
                    btn::ghost("match-batch-select-all")
                        .small()
                        .icon(IconName::Check)
                        .accessibility_label(label)
                        .tooltip(label)
                } else {
                    btn::ghost("match-batch-select-all").small().label(label)
                };
                d.child(button.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.select_all_on_page(TaskPageKind::Script, cx);
                })))
            })
            .child(div().w(px(1.0)).h(px(16.0)).bg(ink.border))
            .child(
                btn::commit(
                    "match-batch-start",
                    matches!(
                        crate::ui::policy::transcript_commit(transcript_facts(app)),
                        crate::ui::policy::TranscriptCommit::BatchStart
                    ),
                )
                .small()
                .icon(IconName::Play)
                .accessibility_label(t(L::TASK_START_ALIGN))
                .tooltip(t(L::TASK_START_ALIGN))
                .disabled(!snap.can_start)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.start_selected_on_page(TaskPageKind::Script, cx);
                })),
            )
            .when(snap.has_active, |d| {
                d.child(
                    btn::secondary("match-batch-stop")
                        .small()
                        .icon(Icon::default().data(btn::STOP_GLYPH))
                        .accessibility_label(t(L::TASK_STOP_ALIGN))
                        .tooltip(t(L::TASK_STOP_ALIGN))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.stop_selected_on_page(TaskPageKind::Script, cx);
                        })),
                )
            })
            .child(
                btn::danger_icon("match-batch-remove", IconName::Trash, t(L::TASK_REMOVE))
                    .small()
                    .disabled(!snap.removable)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.remove_selected_on_page(TaskPageKind::Script, cx);
                    })),
            )
            .child(
                btn::icon(
                    "match-batch-clear",
                    IconName::X,
                    t(L::QUEUE_CLEAR_SELECTION),
                )
                .small()
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.clear_match_selection(cx);
                })),
            )
            .into_any_element()
    } else {
        bar_base
            .id("match-batch-bar-exiting")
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
            .bottom(px(space::S3))
            .left(px(space::S2))
            .right(px(space::S2))
            .flex()
            .min_w_0()
            .max_w_full()
            .justify_center()
            .child(bar)
            .into_any_element(),
    )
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

fn list_drop_target<E: InteractiveElement>(el: E, cx: &mut Context<OneAsrApp>) -> E {
    el.can_drop(|drag, _, _| drag.is::<ExternalPaths>())
        .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
            cx.stop_propagation();
            this.external_drag_over = false;
            this.add_paths(paths.paths().to_vec(), cx);
            cx.notify();
        }))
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

fn border_alpha(
    states: &mut std::collections::HashMap<String, gpui_kit::base::motion::TransitionState<f32>>,
    id: &str,
    selected: bool,
    window: &mut Window,
    cx: &mut App,
) -> f32 {
    states
        .entry(id.to_owned())
        .or_default()
        .sample(
            if selected { 1.0 } else { 0.0 },
            if selected {
                motion::enter_transition(cx.theme().motion_tokens().duration_fast, cx)
            } else {
                motion::exit_transition(cx)
            },
            window,
            cx,
        )
        .value
}

#[cfg(test)]
mod motion_tests {
    use super::{border_alpha, motion};
    #[gpui_kit::test]
    fn motion_match_remount(cx: &mut gpui_kit::TestAppContext) {
        let mut states = Default::default();
        let probe = motion::motion_probe(cx, move |mode, w, cx| {
            if mode == 2 {
                return border_alpha(&mut states, "other", false, w, cx);
            }
            border_alpha(&mut states, "selected", mode == 1, w, cx)
        });
        assert_eq!(probe(cx, 0, 0).0, 0.);
        assert_eq!(probe(cx, 1, 0).0, 0.);
        assert_eq!(probe(cx, 1, 150).0, 1.);
        probe(cx, 2, 0);
        assert_eq!(probe(cx, 1, 0), (1., 0));
    }
}

struct MatchBatchCtx {
    count: usize,
    start_disabled: bool,
    has_active: bool,
    remove_disabled: bool,
    start: ActionHandler,
    stop: ActionHandler,
    remove: ActionHandler,
}

fn match_blocker_memo<'a>(
    app: &OneAsrApp,
    task: &'a Task,
    memo: &mut std::collections::HashMap<(&'a str, Option<&'a str>, bool), Option<String>>,
) -> Option<String> {
    if task.needs_script() {
        return Some(t(L::WHY_NO_SCRIPT).to_owned());
    }
    // 与队列页同一口径：源文件可用性在共享 memo 之外按行单独判断。
    if let Some(reason) = task.source_blocker_in(app.ui_lang()) {
        return Some(reason);
    }
    let key = (
        task.language.as_str(),
        task.hotword_group.as_deref(),
        task.has_script(),
    );
    memo.entry(key)
        .or_insert_with(|| app.start_blocker_for(task))
        .clone()
}

fn build_match_batch_ctx(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> Rc<MatchBatchCtx> {
    let mut memo = std::collections::HashMap::new();
    let mut count = 0usize;
    let mut has_startable = false;
    let mut has_blocker = false;
    let mut has_active = false;
    let mut removable = false;
    for task in app.tasks().iter().filter(|t| {
        t.page_kind() == TaskPageKind::Script && app.is_row_selected(TaskPageKind::Script, &t.id)
    }) {
        count += 1;
        if matches!(task.status, TaskStatus::Processing | TaskStatus::Queued) {
            has_active = true;
        } else if task.has_script() {
            has_startable = true;
            if !has_blocker && match_blocker_memo(app, task, &mut memo).is_some() {
                has_blocker = true;
            }
        }
        if !task.status.locks_row_actions() {
            removable = true;
        }
    }
    Rc::new(MatchBatchCtx {
        count,
        start_disabled: !has_startable || has_blocker,
        has_active,
        remove_disabled: !removable,
        start: Rc::new(cx.listener(|this, _: &ClickEvent, _, cx| {
            this.start_selected_on_page(TaskPageKind::Script, cx);
        })),
        stop: Rc::new(cx.listener(|this, _: &ClickEvent, _, cx| {
            this.stop_selected_on_page(TaskPageKind::Script, cx);
        })),
        remove: Rc::new(cx.listener(|this, _: &ClickEvent, _, cx| {
            this.remove_selected_on_page(TaskPageKind::Script, cx);
        })),
    })
}

#[allow(clippy::too_many_arguments)]
fn match_row<'a>(
    app: &OneAsrApp,
    task: &'a Task,
    selected: bool,
    multi_mode: bool,
    batch_ctx: Option<&Rc<MatchBatchCtx>>,
    blocker_memo: &mut std::collections::HashMap<(&'a str, Option<&'a str>, bool), Option<String>>,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let id = task.id.clone();
    let alpha = border_alpha(
        &mut app.match_borders.borrow_mut(),
        &task.id,
        selected,
        window,
        cx,
    );
    let script_locked = task.status.locks_transcript_actions();
    let row_locked = task.status.locks_row_actions();

    let has_script = task.has_script();
    let label = t(if has_script {
        L::MATCH_REPLACE
    } else {
        L::MATCH_ATTACH
    });
    let status = match_status_label(task);
    let error_message = (task.status == TaskStatus::Error && !task.interrupted)
        .then_some(task.error.as_deref())
        .flatten();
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
        let status_el: AnyElement = if let Some(message) = error_message {
            let err_id = task.id.clone();
            let message = message.to_owned();
            let aria = format!("{status} · {message}");
            HoverCard::new(ElementId::Name(format!("match-err-{}", task.id).into()))
                .anchor(Anchor::TopLeft)
                .open_delay(motion::DELAY_HOVER_OPEN)
                .close_delay(motion::DELAY_HOVER_CLOSE)
                .trigger(
                    div()
                        .id(ElementId::Name(format!("match-row-err-{}", task.id).into()))
                        .test_support()
                        .flex_shrink_0()
                        .aria_label(aria)
                        .text_color(if task.interrupted { ink.warn } else { color })
                        .child(status),
                )
                .content(move |_, window, cx| {
                    let p = motion::enter_progress(
                        ("match-err-in", err_id.clone()),
                        cx.theme().motion_tokens().duration_fast,
                        window,
                        cx,
                    );
                    div()
                        .w(px(360.0))
                        .flex()
                        .flex_col()
                        .gap(px(space::S1))
                        .child(
                            div()
                                .text_size(px(fs::META))
                                .text_color(ink.fg)
                                .child(message.clone()),
                        )
                        .opacity(p)
                })
                .into_any_element()
        } else {
            div()
                .flex_shrink_0()
                .text_color(if task.interrupted { ink.warn } else { color })
                .child(status)
                .into_any_element()
        };
        detail
            .child(status_el)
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

    // 执行 / 停止：与队列行同一套语义（排队中或运行中点按即停止）；
    // 非运行态的文案与图标与右键菜单共用 start_verb（完成态为「重新匹配」+ RotateCw）。
    let start_verb = crate::ui::queue::start_verb(task, TaskPageKind::Script, app.ui_lang());
    let start_block_reason = match_blocker_memo(app, task, blocker_memo);
    let run_id = id.clone();
    let menu_run_id = id.clone();
    let menu_start: ActionHandler = Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
        this.start_task(&menu_run_id, cx);
    }));
    let show_menu_start = !row_locked && task.status != TaskStatus::Queued;
    let run_button: AnyElement =
        if matches!(task.status, TaskStatus::Processing | TaskStatus::Queued) {
            let label = t(L::TASK_STOP_ALIGN);
            btn::icon(
                ElementId::Name(format!("match-stop-{run_id}").into()),
                Icon::default().data(btn::STOP_GLYPH),
                label,
            )
            .small()
            .h(px(28.0))
            .w(px(28.0))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.stop_task(&run_id, cx);
            }))
            .into_any_element()
        } else {
            let verb = start_verb.label;
            let mut button = btn::icon(
                ElementId::Name(format!("match-run-{run_id}").into()),
                start_verb.icon,
                verb,
            )
            .small()
            .h(px(28.0))
            .w(px(28.0))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.start_task(&run_id, cx);
            }));
            button = match &start_block_reason {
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
    let recheck_id = id.clone();
    let recheck_source: ActionHandler = Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
        cx.stop_propagation();
        this.recheck_source(&recheck_id, cx);
    }));
    let source_unavailable = task.source_availability.is_unavailable();
    let remove_task_id = id.clone();
    let remove_task: ActionHandler = Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
        cx.stop_propagation();
        this.remove_task(&remove_task_id, cx)
    }));
    let copy_error: Option<ActionHandler> = task.error.clone().map(|message| {
        let message = message.clone();
        Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| this.copy_error(&message, cx)))
            as ActionHandler
    });

    let attach = btn::icon(
        ElementId::Name(format!("match-attach-{id}").into()),
        Icon::new(IconName::FileText).when(!has_script, |b| b.text_color(ink.warn)),
        label,
    )
    .small()
    .size(px(28.))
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
    let delete = btn::danger_icon(
        ElementId::Name(format!("match-delete-{id}").into()),
        IconName::Trash,
        t(L::TASK_REMOVE),
    )
    .small()
    .size(px(28.))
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
    let down_id = id.clone();
    let move_id = id.clone();
    let check_id = id.clone();
    let check_down_id = id.clone();
    let right_click_id = id.clone();
    let row_group: SharedString = format!("match-row-{id}").into();
    let batch_ctx = (multi_mode && selected)
        .then(|| batch_ctx.cloned())
        .flatten();
    let mut row = div()
        .id(ElementId::Name(format!("match-row-{id}").into()))
        .test_support()
        .group(row_group.clone())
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
        .when(alpha > 0.001, |this| {
            this.child(
                div()
                    .absolute()
                    .inset_0()
                    .border_1()
                    .id(ElementId::Name(
                        format!("match-sel-frame-{}", task.id).into(),
                    ))
                    .border_color(ink.accent.alpha(0.45))
                    .opacity(alpha),
            )
        })
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                if ev.modifiers.shift {
                    return;
                }
                this.match_focus.focus(window, cx);
                this.begin_row_swipe(
                    TaskPageKind::Script,
                    &down_id,
                    false,
                    ev.modifiers.control || ev.modifiers.platform,
                );
            }),
        )
        .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
            if ev.pressed_button == Some(MouseButton::Left) {
                this.update_row_swipe(TaskPageKind::Script, &move_id, cx);
            } else {
                this.end_row_swipe();
            }
        }))
        .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
            this.match_focus.focus(window, cx);
            cx.stop_propagation();
            if this.consume_row_swipe_click() {
                return;
            }
            let mods = ev.modifiers();
            if mods.shift {
                this.range_select_row(TaskPageKind::Script, &click_id, cx);
            } else if mods.control || mods.platform {
                this.toggle_select_row(TaskPageKind::Script, &click_id, cx);
            } else {
                this.select_match(&click_id, cx);
            }
        }))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                this.match_focus.focus(window, cx);
                this.prepare_context_menu_selection(TaskPageKind::Script, &right_click_id, cx);
            }),
        )
        .child({
            let show_check = multi_mode;
            div()
                .id(ElementId::Name(format!("match-check-{id}").into()))
                .test_support()
                .role(Role::CheckBox)
                .aria_label(t(L::QUEUE_TOGGLE_SELECT))
                .aria_toggled(if selected {
                    accesskit::Toggled::True
                } else {
                    accesskit::Toggled::False
                })
                .relative()
                .w(px(36.0))
                .h(px(36.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(radius::CONTROL))
                .bg(if selected && multi_mode {
                    ink.accent_soft
                } else {
                    ink.raised
                })
                .when(!(selected && multi_mode), |d| d.hover(|s| s.bg(ink.hover)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        if ev.modifiers.shift {
                            return;
                        }
                        this.match_focus.focus(window, cx);
                        this.begin_row_swipe(
                            TaskPageKind::Script,
                            &check_down_id,
                            true,
                            ev.modifiers.control || ev.modifiers.platform,
                        );
                    }),
                )
                .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                    this.match_focus.focus(window, cx);
                    cx.stop_propagation();
                    if this.consume_row_swipe_click() {
                        return;
                    }
                    if ev.modifiers().shift {
                        this.range_select_row(TaskPageKind::Script, &check_id, cx);
                    } else {
                        this.toggle_select_row(TaskPageKind::Script, &check_id, cx);
                    }
                }))
                .child(
                    div()
                        .opacity(if show_check { 0.0 } else { 1.0 })
                        .when(!show_check, |d| {
                            d.group_hover(row_group.clone(), |s| s.opacity(0.0))
                        })
                        .child(Icon::new(icon).small().text_color(color)),
                )
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .opacity(if show_check { 1.0 } else { 0.0 })
                        .when(!show_check, |d| {
                            d.group_hover(row_group.clone(), |s| s.opacity(1.0))
                        })
                        .child(
                            // 外层选择槽独占可达选择入口；内部复选框仅作视觉呈现。
                            Checkbox::new(ElementId::Name(format!("match-checkbox-{id}").into()))
                                .checked(selected)
                                .role(Option::<Role>::None)
                                .tab_stop(false),
                        ),
                )
        })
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
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(attach)
                .when(task.source_availability.is_unavailable(), |d| {
                    let recheck_id = task.id.clone();
                    d.child(
                        btn::icon(
                            ElementId::Name(format!("source-recheck-match-{}", task.id).into()),
                            IconName::RefreshCw,
                            t(L::SOURCE_RECHECK),
                        )
                        .small()
                        .h(px(28.0))
                        .w(px(28.0))
                        .tooltip(t(L::SOURCE_RECHECK))
                        .on_click(cx.listener(
                            move |this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                this.recheck_source(&recheck_id, cx);
                            },
                        )),
                    )
                })
                .child(run_button)
                .child(delete),
        );
    if !selected {
        row = row.hover(|s| s.bg(ink.row_hover));
    }
    drop_target(row, task, cx)
        .context_menu(move |menu, _, _| {
            if let Some(batch) = &batch_ctx {
                let lang = oneasr_core::i18n::ui_lang();
                let start = batch.start.clone();
                let mut menu = menu.item(
                    OneAsrMenuItem::new(i18n::start_selected_in(lang, batch.count))
                        .icon(IconName::Play)
                        .disabled(batch.start_disabled)
                        .on_click(move |e, w, cx| (*start)(e, w, cx)),
                );
                if batch.has_active {
                    let stop = batch.stop.clone();
                    menu = menu.item(
                        OneAsrMenuItem::new(i18n::stop_selected_in(lang, batch.count))
                            .icon(Icon::default().data(btn::STOP_GLYPH))
                            .on_click(move |e, w, cx| (*stop)(e, w, cx)),
                    );
                }
                let remove = batch.remove.clone();
                return menu.item(OneAsrMenuItem::separator()).item(
                    OneAsrMenuItem::new(i18n::remove_selected_in(lang, batch.count))
                        .icon(IconName::Trash)
                        .danger()
                        .disabled(batch.remove_disabled)
                        .on_click(move |e, w, cx| (*remove)(e, w, cx)),
                );
            }
            let replace = replace.clone();
            let remove_script = remove_script.clone();
            let open_folder = open_folder.clone();
            let remove_task = remove_task.clone();
            let mut menu = menu;
            if show_menu_start {
                let handler = menu_start.clone();
                menu = menu.item(
                    OneAsrMenuItem::new(start_verb.label)
                        .icon(start_verb.icon)
                        .disabled(start_block_reason.is_some())
                        .on_click(move |e, w, cx| (*handler)(e, w, cx)),
                );
            }
            let mut menu = menu
                .item(
                    OneAsrMenuItem::new(label)
                        .icon(IconName::FileText)
                        .disabled(script_locked)
                        .on_click(move |e, w, cx| (*replace)(e, w, cx)),
                )
                .item(
                    OneAsrMenuItem::new(t(L::TR_REMOVE))
                        .icon(IconName::Trash)
                        .disabled(script_locked || !has_script)
                        .on_click(move |e, w, cx| (*remove_script)(e, w, cx)),
                );
            if let Some(copy) = copy_error.clone() {
                menu = menu.item(
                    OneAsrMenuItem::new(t(L::COPY_ERROR))
                        .icon(IconName::Clipboard)
                        .on_click(move |e, w, cx| (*copy)(e, w, cx)),
                );
            }
            let menu = if source_unavailable {
                menu.item(
                    OneAsrMenuItem::new(t(L::SOURCE_RECHECK))
                        .icon(IconName::RefreshCw)
                        .on_click({
                            let recheck = recheck_source.clone();
                            move |e, w, c| (*recheck)(e, w, c)
                        }),
                )
            } else {
                menu
            };
            menu.item(
                OneAsrMenuItem::new(t(L::TASK_OPEN_DIR))
                    .icon(IconName::Folder)
                    .on_click(move |e, w, cx| (*open_folder)(e, w, cx)),
            )
            .item(OneAsrMenuItem::separator())
            .item(
                OneAsrMenuItem::new(t(L::TASK_REMOVE))
                    .icon(IconName::Trash)
                    .danger()
                    .disabled(row_locked)
                    .on_click(move |e, w, cx| (*remove_task)(e, w, cx)),
            )
        })
        .into_any_element()
}
const GUIDE_GRAB_PX: f32 = 6.;
const READOUT_MAX_W: f32 = 190.;
fn guide_unit(chars: bool) -> f32 {
    if chars {
        fs::BODY
    } else {
        fs::BODY * 0.5 * 5.5
    }
}
fn guide_offset(n: u32, chars: bool) -> f32 {
    n as f32 * guide_unit(chars)
}
fn clamped_guide_offset(raw: f32, w: f32, left: f32) -> f32 {
    if w <= 0. {
        return raw.max(0.);
    }
    raw.clamp(0., (w - left - GUIDE_GRAB_PX - 1.).max(0.))
}
fn snapped_guide_limit(raw: f32, chars: bool) -> u32 {
    clamp_limit((raw / guide_unit(chars)).round() as u32, chars)
}
#[derive(Debug, PartialEq)]
enum ReadoutAnchor {
    After(f32),
    Before(f32),
}
fn readout_anchor(x: f32, w: f32) -> ReadoutAnchor {
    let gap = GUIDE_GRAB_PX + space::S1;
    if x + gap + READOUT_MAX_W <= w {
        ReadoutAnchor::After(x + gap)
    } else {
        ReadoutAnchor::Before((w - x + gap).clamp(0., (w - READOUT_MAX_W).max(0.)))
    }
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
        return list_drop_target(empty, cx)
            .id("match-empty")
            .test_support()
            // 空页没有左栏列表，快捷键上下文得挂在这一页上，
            // 否则第一行出现之前 Ctrl+O 等绑定没有落点。
            .track_focus(&app.match_focus)
            .key_context("Transcript")
            .child(super::empty_content(
                &ink,
                "match-empty-title",
                IconName::FileText,
                t(L::MATCH_EMPTY),
                t(L::MATCH_ADD_TASK_TIP),
                btn::commit(
                    "match-empty-add",
                    matches!(
                        crate::ui::policy::transcript_commit(transcript_facts(app)),
                        crate::ui::policy::TranscriptCommit::EmptyAdd
                    ),
                )
                .icon(IconName::Plus)
                .label(L::MATCH_ADD_TASK.get(app.ui_lang()))
                .on_click(cx.listener(|this, _, _, cx| this.pick_files(cx)))
                .into_any_element(),
            ))
            .into_any_element();
    }
    let body = match app.match_selected_task() {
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
                document(window, app, task, st, wide, cx)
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
                            btn::commit(
                                "tr-pick-script",
                                matches!(
                                    crate::ui::policy::transcript_commit(transcript_facts(app)),
                                    crate::ui::policy::TranscriptCommit::PickScript
                                ),
                            )
                            .icon(IconName::FileText)
                            .label(t(L::TR_PICK))
                            .disabled(task.status.locks_transcript_actions())
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.pick_transcript(&id, cx)),
                            ),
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
        .min_w_0()
        .flex()
        .when(!wide, |d| d.flex_col())
        .child(match_list_panel(viewport, app, &ink, window, cx))
        .child(body)
        .into_any_element()
}

// 工具栏点击不会自动让输入框失焦。先处理未提交的数字，避免延迟的 Blur 覆盖按钮选择。
fn leave_length_input(
    app: &mut OneAsrApp,
    preset_limit: Option<u32>,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) {
    let Some(ed) = app.transcript_editor.as_ref() else {
        return;
    };
    let input = ed.len_input.clone();
    if !input.read(cx).focus_handle(cx).is_focused(window) {
        return;
    }
    let focus = ed.state.read(cx).focus_handle(cx);
    if let Some(n) = preset_limit {
        input.update(cx, |s, cx| s.set_value(n.to_string(), window, cx));
    } else if let Ok(n) = input.read(cx).value().trim().parse::<u32>()
        && let Some(st) = app.match_selected_task().and_then(|task| task.script())
    {
        let lang = st.measure_language().to_owned();
        app.set_transcript_custom_limit(n, &lang, st.is_char_based(), cx);
    }
    window.focus(&focus, cx);
}

fn capture_history(
    app: &mut OneAsrApp,
    op: HistoryOp,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) {
    if let Some(ed) = &mut app.transcript_editor
        && ed.state.read(cx).focus_handle(cx).is_focused(window)
    {
        ed.history.pending_history = Some(op);
    }
}

// 只有空栈动作会从正文编辑器冒泡，其他输入框的动作继续传递。
fn empty_history(app: &mut OneAsrApp, op: HistoryOp, cx: &mut Context<OneAsrApp>) {
    if let Some(ed) = &mut app.transcript_editor
        && ed.history.pending_history == Some(op)
    {
        ed.history.pending_history = None;
        match op {
            HistoryOp::Undo => ed.history.can_undo = false,
            HistoryOp::Redo => ed.history.can_redo = false,
        }
        cx.notify();
        cx.stop_propagation();
    } else {
        cx.propagate();
    }
}

fn document_actions(
    tip: String,
    ed: &TranscriptEditorState,
    task: &Task,
    st: &StagedTranscript,
    wide: bool,
    save_owns: bool,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let locked = task.status.locks_transcript_actions();
    let can_save = !locked && st.dirty() && st.can_save_in_place();
    let id = task.id.clone();
    let smart = btn::icon("tr-smart", IconName::Scissors, t(L::TR_SPLIT))
        .small()
        .tooltip(if locked {
            t(L::WHY_LOCKED).to_string()
        } else {
            tip
        })
        .disabled(locked)
        .on_click(cx.listener(move |this, _, window, cx| {
            leave_length_input(this, None, window, cx);
            this.smart_break(&id, cx)
        }));
    let id = task.id.clone();
    let polish: ActionHandler =
        Rc::new(cx.listener(move |this, _, window, cx| this.request_polish(&id, window, cx)));
    let id = task.id.clone();
    let reload: ActionHandler =
        Rc::new(cx.listener(move |this, _, window, cx| this.reread_transcript(&id, window, cx)));
    let cluster = || {
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(space::S1))
    };
    let mut history = cluster();
    for (id, icon, tip, op, enabled) in [
        (
            "tr-undo",
            IconName::Undo2,
            L::TR_UNDO_TIP,
            HistoryOp::Undo,
            ed.history.can_undo,
        ),
        (
            "tr-redo",
            IconName::Redo2,
            L::TR_REDO_TIP,
            HistoryOp::Redo,
            ed.history.can_redo,
        ),
    ] {
        let tip_text = if locked {
            t(L::WHY_LOCKED).to_owned()
        } else {
            crate::i18n::shortcut(t(tip))
        };
        history = history.child(
            btn::icon(id, icon, tip_text.clone())
                .small()
                .tooltip(tip_text)
                .disabled(locked || !enabled)
                .on_click(cx.listener(move |this, _, window, cx| {
                    leave_length_input(this, None, window, cx);
                    if let Some(ed) = &this.transcript_editor {
                        window.focus(&ed.state.read(cx).focus_handle(cx), cx);
                        match op {
                            HistoryOp::Undo => window.dispatch_action(Box::new(Undo), cx),
                            HistoryOp::Redo => window.dispatch_action(Box::new(Redo), cx),
                        }
                    }
                })),
        );
    }
    let mut actions = cluster()
        .child(
            btn::icon(
                "tr-find",
                IconName::Search,
                crate::i18n::shortcut(t(L::TR_FIND_TIP)),
            )
            .small()
            .selected(ed.search_open)
            .on_click(cx.listener(|this, _, w, cx| this.open_transcript_search(false, w, cx))),
        )
        .child(smart);
    if wide {
        actions = actions
            .child(
                btn::icon("tr-polish", IconName::WandSparkles, t(L::TR_POLISH))
                    .small()
                    .tooltip(t(if locked {
                        L::WHY_LOCKED
                    } else {
                        L::TR_POLISH_TIP
                    }))
                    .disabled(locked)
                    .on_click(move |e, w, c| polish(e, w, c)),
            )
            .child(
                btn::icon("tr-reread", IconName::RefreshCw, t(L::TR_RELOAD))
                    .small()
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
            btn::icon("tr-more", IconName::Ellipsis, t(L::TASK_MORE))
                .small()
                .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                    let polish = polish.clone();
                    let reload = reload.clone();
                    menu.item(
                        OneAsrMenuItem::new(t(L::TR_POLISH))
                            .icon(IconName::WandSparkles)
                            .disabled(locked)
                            .on_click(move |e, w, c| polish(e, w, c)),
                    )
                    .item(
                        OneAsrMenuItem::new(t(L::TR_RELOAD))
                            .icon(IconName::RefreshCw)
                            .disabled(locked)
                            .on_click(move |e, w, c| reload(e, w, c)),
                    )
                }),
        );
    }
    let id = task.id.clone();
    let save = btn::commit("tr-save", save_owns);
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(space::S2))
        .child(history)
        .child(
            div()
                .h(px(14.))
                .w(px(1.))
                .bg(ink(cx).border)
                .flex_shrink_0(),
        )
        .child(actions)
        .child(
            save.small()
                .icon(IconName::Save)
                .label(t(if wide { L::TR_SAVE } else { L::S_SAVE }))
                .disabled(!can_save)
                .tooltip(t(if locked {
                    L::WHY_LOCKED
                } else if st.path.is_some() && !st.can_save_in_place() {
                    L::TR_SAVE_READONLY_FORMAT
                } else if can_save {
                    L::TR_SAVE_TIP
                } else if st.dirty() && st.path.is_none() {
                    L::TR_SAVE_NO_PATH
                } else {
                    L::S_NO_CHANGES
                }))
                .on_click(cx.listener(move |this, _, _, cx| this.save_transcript(&id, cx))),
        )
}

fn length_controls(
    window: &mut Window,
    app: &OneAsrApp,
    st: &StagedTranscript,
    wide: bool,
    ed: &crate::app::transcript::TranscriptEditorState,
    budget: oneasr_core::sentence_boundary::SubtitleLineBudget,
    cx: &mut Context<OneAsrApp>,
) -> (AnyElement, AnyElement) {
    let ink = ink(cx);
    let lang = app.ui_lang();
    let chars = budget.char_based;
    let active_ix = PRESETS
        .iter()
        .position(|p| app.transcript_rule(chars) == TranscriptLengthRule::Preset(*p));
    let thumb = presence(
        "tr-len-thumb-presence",
        active_ix.is_some(),
        cx.theme().motion_tokens().duration_fast,
        window,
        cx,
    );
    let last = window.use_keyed_state("tr-last-preset", cx, |_, _| std::cell::Cell::new(1));
    if let Some(ix) = active_ix {
        last.read(cx).set(ix);
    }
    let pos = spring(
        "tr-preset-pos",
        last.read(cx).get() as f32,
        motion::spring_snappy(),
        window,
        cx,
    );
    let cells = window
        .use_keyed_state("tr-preset-cells", cx, |_, _| {
            Rc::new(std::cell::RefCell::new(Vec::new()))
        })
        .read(cx)
        .clone();
    let rect = super::segmented::thumb_rect(&cells.borrow(), pos);
    let presets = div()
        .id("tr-len-presets")
        .test_support()
        .flex()
        .flex_shrink_0()
        .items_center()
        .rounded(px(radius::PILL))
        .bg(ink.surface)
        .border_1()
        .border_color(ink.border)
        .px(px(2.))
        .py(px(1.));
    let mut row = div()
        .flex()
        .items_center()
        .on_children_prepainted(super::segmented::measure_cells(cells));
    for (preset, (id, name)) in PRESETS.into_iter().zip([
        ("tr-len-short", L::TR_SHORT),
        ("tr-len-standard", L::TR_STANDARD),
        ("tr-len-loose", L::TR_LOOSE),
    ]) {
        let input_focus = ed.len_input.read(cx).focus_handle(cx);
        let focus =
            crate::ui::keyed_tab_focus(window, cx, ElementId::Name(format!("{id}-focus").into()));
        let rule = TranscriptLengthRule::Preset(preset);
        let n = rule.budget(st.measure_language()).limit;
        let active = app.transcript_rule(chars) == rule;
        let title = format!("{} {n}", name.get(lang));
        let tip = format!(
            "{title} · {}",
            i18n::transcript_budget_pill(n as usize, chars, lang)
        );
        row = row.child(
            div()
                .id(id)
                .test_support()
                .track_focus(&focus)
                .aria_label(tip.clone())
                .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                .role(Role::Button)
                .tab_index(0)
                // 鼠标按下时保留数字框焦点，点击确认后再交给正文。
                .on_mouse_down(MouseButton::Left, move |_, window, _| {
                    if input_focus.is_focused(window) {
                        window.prevent_default();
                    }
                })
                .focus_visible(|s| s.bg(ink.hover))
                .h(px(22.))
                .px(px(space::S2))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(radius::PILL))
                .text_color(ink.muted)
                .font_weight(FontWeight(500.))
                .when(active, |d| d.text_color(ink.accent_fg))
                .when(!active, |d| d.hover(|d| d.bg(ink.hover)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    leave_length_input(this, Some(n), window, cx);
                    this.set_transcript_preset(preset, chars, cx)
                }))
                .child(if wide { title } else { n.to_string() }),
        );
    }
    let presets = presets.child(
        div()
            .relative()
            .when(thumb.should_render(), |d| {
                d.children(rect.map(|(x, w)| {
                    div()
                        .id("tr-len-thumb")
                        .test_support()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(px(x))
                        .w(px(w))
                        .rounded(px(radius::PILL))
                        .bg(ink.accent_soft)
                        .opacity(thumb.progress)
                }))
            })
            .child(row),
    );
    let number = div()
        .id("tr-len-input")
        .test_support()
        .flex_shrink_0()
        .flex()
        .items_center()
        .w(px(44.))
        .h(px(26.))
        .font_features(crate::design::tabular())
        .aria_label(t(L::TR_LEN_INPUT))
        .tooltip(|w, cx| Tooltip::new(t(L::TR_LEN_INPUT)).build(w, cx))
        .child(
            // Input 自带的 h 只用于多行，单行高度通过 Styled 覆盖 xsmall 默认值。
            Styled::h(Input::new(&ed.len_input).xsmall(), px(26.))
                .w_full()
                .bg(ink.surface)
                .text_center()
                .bordered(true)
                .aria_label(t(L::TR_LEN_INPUT)),
        );
    (presets.into_any_element(), number.into_any_element())
}

fn editor_wrap(
    window: &mut Window,
    task: &Task,
    st: &StagedTranscript,
    ed: &crate::app::transcript::TranscriptEditorState,
    budget: oneasr_core::sentence_boundary::SubtitleLineBudget,
    lang: oneasr_core::i18n::UiLang,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let chars = budget.char_based;
    let over = ed.over_count();
    let editor = Editor::new(&ed.state)
        .h_full()
        .w_full()
        .min_w_0()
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
    let geo = ed.geometry.get();
    let left = if geo.text_left > 0. {
        geo.text_left
    } else {
        56.
    };
    let w = geo.editor_wrap_width;
    // 拖动时保留像素位置，只有数字读数取整。松手后从当前位置吸附到整数刻度。
    let raw = ed
        .guide_drag
        .map_or_else(|| guide_offset(budget.limit, chars), |(_, raw)| raw);
    let offset = clamped_guide_offset(raw, w, left);
    let drag = ed.guide_drag.is_some();
    let offset = spring(
        "transcript-guide-offset",
        offset,
        motion::spring_snappy().with_epsilon(0.5).with_travel(!drag),
        window,
        cx,
    );
    let x = left + offset;
    let show = drag || ed.guide_hover;
    let color = if show { ink.accent } else { ink.control };
    let guide = div()
        .id("transcript-guide")
        .test_support()
        .occlude()
        .cursor_col_resize()
        .aria_label(t(L::TR_GUIDE_HANDLE))
        .tooltip(|w, cx| Tooltip::new(t(L::TR_GUIDE_HANDLE)).build(w, cx))
        .absolute()
        .top_0()
        .bottom_0()
        .left(px(x - GUIDE_GRAB_PX))
        .w(px(GUIDE_GRAB_PX * 2. + 1.))
        .flex()
        .justify_center()
        .on_hover(cx.listener(|this, h: &bool, _, cx| {
            if let Some(ed) = &mut this.transcript_editor {
                ed.guide_hover = *h;
                cx.notify();
            }
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                if let Some(ed) = &mut this.transcript_editor {
                    ed.guide_drag = Some((f32::from(e.position.x) - offset, offset));
                    cx.notify();
                }
            }),
        )
        .child(div().h_full().w(px(1.)).bg(color))
        .child(
            div()
                .absolute()
                .id("transcript-guide-tab")
                .test_support()
                .top_0()
                .left(px(GUIDE_GRAB_PX - 3.))
                .w(px(6.))
                .h(px(8.))
                .rounded_b(px(radius::PILL))
                .bg(color),
        );
    let state = ed.state.clone();
    let geometry = ed.geometry.clone();
    let measure = st.measure_language().to_owned();
    let end_drag =
        |this: &mut OneAsrApp, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<OneAsrApp>| {
            if let Some(ed) = &mut this.transcript_editor
                && ed.guide_drag.take().is_some()
            {
                cx.notify();
            }
        };
    let readout = presence(
        "transcript-guide-readout-presence",
        show,
        cx.theme().motion_tokens().duration_normal,
        window,
        cx,
    );
    let offset = motion::overlay_slide_offset(
        "transcript-guide-readout-presence",
        show,
        readout.should_render(),
        -cx.theme()
            .motion_tokens()
            .distance_medium
            .to_pixels(window.rem_size()),
        window,
        cx,
    );
    let surface = div()
        .relative()
        .flex_1()
        .min_h_0()
        .min_w_0()
        .w_full()
        .overflow_hidden()
        .child(editor)
        .child(guide)
        .when(readout.should_render(), |d| {
            let text = cached_label(
                "tr-readout-text",
                show.then(|| i18n::guide_readout(budget.limit, over, chars, lang)),
                window,
                cx,
            );
            let pill = div()
                .id("transcript-guide-readout")
                .test_support()
                .aria_label(text.clone())
                .absolute()
                .opacity(readout.progress)
                .top(px(space::S2) + offset)
                .rounded(px(radius::PILL))
                .bg(ink.accent_soft)
                .text_color(ink.accent_fg)
                .text_size(px(fs::META))
                .px(px(space::S2))
                .py(px(space::S1))
                .max_w(px(READOUT_MAX_W))
                .whitespace_nowrap()
                .child(text);
            d.child(match readout_anchor(x, w) {
                ReadoutAnchor::After(l) => pill.left(px(l)),
                ReadoutAnchor::Before(r) => pill.right(px(r)),
            })
        })
        .when(drag, |d| {
            d.child(
                div()
                    .id("transcript-guide-drag-shield")
                    .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _, cx| {
                        let Some(ed) = &mut this.transcript_editor else {
                            return;
                        };
                        let Some((delta, _)) = ed.guide_drag else {
                            return;
                        };
                        if e.pressed_button != Some(MouseButton::Left) {
                            ed.guide_drag = None;
                            cx.notify();
                            return;
                        }
                        let raw = f32::from(e.position.x) - delta;
                        ed.guide_drag = Some((delta, raw));
                        cx.notify();
                        let n = snapped_guide_limit(raw, chars);
                        if n != budget.limit {
                            this.set_transcript_custom_limit(n, &measure, chars, cx);
                        }
                    }))
                    .on_mouse_up(MouseButton::Left, cx.listener(end_drag))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(end_drag))
                    .test_support()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .cursor_col_resize(),
            )
        });
    // 搜索卡是浮层：挂在 overflow_hidden 的兄弟层，进场位移和阴影才不会被切角。
    drop_target(
        div()
            .on_children_prepainted(move |bounds, window, cx| {
                let Some(first) = bounds.first() else { return };
                let width = f32::from(first.size.width);
                let ed = state.read(cx);
                // 标尺相对编辑器外框定位。input_bounds 已经内缩了左侧的 6px。
                let left = ed
                    .range_to_bounds(&(0..1))
                    .map(|b| f32::from(b.origin.x - first.origin.x))
                    .or_else(|| {
                        Some(
                            f32::from(
                                ed.text_bounds()?.origin.x - ed.input_bounds().origin.x
                                    + ed.text_origin_offset()?,
                            ) + 6.,
                        )
                    })
                    .unwrap_or(56.);
                let mut g = geometry.get();
                if (g.editor_wrap_width - width).abs() > 0.5 || (g.text_left - left).abs() > 0.5 {
                    g.editor_wrap_width = width;
                    g.text_left = left;
                    geometry.set(g);
                    window.request_animation_frame();
                }
            })
            .id("transcript-editor-wrap")
            .relative()
            .test_support()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .w_full()
            .flex()
            .flex_col()
            .bg(ink.surface),
        task,
        cx,
    )
    .child(surface)
    .children(search::card(
        ed,
        task.status.locks_transcript_actions(),
        window,
        cx,
    ))
    .into_any_element()
}

fn document(
    window: &mut Window,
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
    let budget = app.transcript_budget_for(st);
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
    let dirty = presence(
        "tr-dirty-presence",
        st.dirty(),
        cx.theme().motion_tokens().duration_fast,
        window,
        cx,
    );
    let warning = presence(
        "tr-over-presence",
        ed.over_count() > 0,
        cx.theme().motion_tokens().duration_fast,
        window,
        cx,
    );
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
                        .when(dirty.should_render(), |d| {
                            let label = cached_label(
                                "tr-dirty-text",
                                st.dirty().then(|| t(L::TR_UNSAVED).to_string()),
                                window,
                                cx,
                            );
                            d.child(
                                div()
                                    .child(pill("transcript-dirty-badge", label, &ink))
                                    .opacity(dirty.progress),
                            )
                        }),
                )
                .child(
                    // 文件名先截断，行数 / 词数 / 语速固定不收缩，窄窗与英文按钮下也保持完整可读。
                    div()
                        .id("transcript-context-meta")
                        .test_support()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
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
        .child(document_actions(
            i18n::transcript_split_tip(budget.limit, budget.char_based, lang),
            ed,
            task,
            st,
            wide,
            matches!(
                crate::ui::policy::transcript_commit(transcript_facts(app)),
                crate::ui::policy::TranscriptCommit::Save
            ),
            cx,
        ));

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
    let (presets, number) = length_controls(window, app, st, wide, ed, budget, cx);
    let diag = strip()
        .id("transcript-diag-bar")
        .test_support()
        .h(px(36.))
        .border_b_1()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .min_w_0()
                .overflow_hidden()
                .child(presets)
                .child(number)
                .child(
                    div()
                        .id("transcript-budget-badge")
                        .test_support()
                        .flex_shrink_0()
                        .aria_label(label)
                        .child(i18n::transcript_unit(
                            budget.limit as usize,
                            budget.char_based,
                            lang,
                        )),
                )
                .child(div().flex_shrink_0().text_color(ink.faint).child("·"))
                .child(
                    div()
                        .id("transcript-format-badge")
                        .test_support()
                        .min_w(px(64.0))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_color(ink.faint)
                        .child(out_formats),
                )
                .when(st.is_srt_line_count_mismatch(), |d| {
                    d.child(div().flex_shrink_0().text_color(ink.faint).child("·"))
                        .child(
                            div()
                                .id("transcript-srt-mismatch")
                                .test_support()
                                .min_w(px(56.0))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_color(ink.warn)
                                .child(L::TR_SRT_COUNT_CHANGED.get(lang)),
                        )
                }),
        )
        .when(warning.should_render(), |d| {
            let jump_label = cached_label(
                "tr-warning-text",
                (over > 0).then(|| i18n::transcript_over_budget_jump(over, lang)),
                window,
                cx,
            );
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
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .text_size(px(fs::META))
                    .font_weight(FontWeight(500.))
                    .text_color(ink.warn)
                    .aria_label(jump_label.clone())
                    .when(over > 0, |d| {
                        let focus = crate::ui::keyed_tab_focus(
                            window,
                            cx,
                            ElementId::Name("transcript-over-budget-focus".into()),
                        );
                        d.track_focus(&focus)
                            .hover(|s| {
                                s.bg(ink.warn.alpha(0.22))
                                    .border_color(ink.warn.alpha(0.45))
                            })
                            .focus_visible(|s| s.border_color(ink.warn))
                            .role(Role::Button)
                            .tab_index(0)
                            .tooltip(move |window, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(jump_tip)
                                    .build(window, cx)
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.jump_next_over_budget_line(window, cx)
                            }))
                    })
                    .child(
                        Icon::new(IconName::TriangleAlert)
                            .xsmall()
                            .text_color(ink.warn),
                    )
                    .child(jump_label)
                    .opacity(warning.progress),
            )
        });
    let wrap = editor_wrap(window, task, st, ed, budget, lang, cx);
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
                    .child(crate::i18n::shortcut(t(L::TR_EDITOR_HINTS))),
            )
        });
    div()
        .id("transcript-workspace")
        .test_support()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .flex()
        .flex_col()
        .bg(ink.surface)
        .child(
            div()
                .id("transcript-document")
                .key_context("TranscriptDoc")
                .capture_action(cx.listener(|this, _: &Undo, w, cx| {
                    capture_history(this, HistoryOp::Undo, w, cx)
                }))
                .capture_action(cx.listener(|this, _: &Redo, w, cx| {
                    capture_history(this, HistoryOp::Redo, w, cx)
                }))
                .on_action(
                    cx.listener(|this, _: &Undo, _, cx| empty_history(this, HistoryOp::Undo, cx)),
                )
                .on_action(
                    cx.listener(|this, _: &Redo, _, cx| empty_history(this, HistoryOp::Redo, cx)),
                )
                .on_action(cx.listener(|this, _: &crate::TranscriptFind, w, cx| {
                    this.open_transcript_search(false, w, cx)
                }))
                .on_action(cx.listener(|this, _: &crate::TranscriptReplace, w, cx| {
                    this.open_transcript_search(true, w, cx)
                }))
                .test_support()
                .flex_1()
                .w_full()
                .min_w_0()
                .min_h_0()
                .flex()
                .flex_col()
                .bg(ink.surface)
                .child(header)
                .child(diag)
                .child(wrap)
                .child(footer),
        )
        .into_any_element()
}

#[cfg(test)]
mod guide_tests {
    use super::{
        ReadoutAnchor, clamped_guide_offset, fs, guide_offset, readout_anchor, snapped_guide_limit,
    };

    #[gpui_kit::test]
    fn match_source_blocker_is_outside_shared_memo_cache(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        use oneasr_core::ModelId;

        let dir = crate::app::task::TaskTestDir::new();
        crate::app::pin_test_data_root();
        cx.update(gpui_kit::init);
        let app = cx.update(|cx| cx.new(|cx| crate::app::OneAsrApp::new(cx, Vec::new())));
        let asr = ModelId::Qwen3Asr06B;
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.update_settings(cx, |s| {
                    s.select_asr_model(asr);
                    let aligner = s.timeline_aligner();
                    s.set_model_dir(
                        asr,
                        oneasr_core::model::testing::install_catalog_dir(asr, &dir.0),
                    );
                    s.set_model_dir(
                        aligner,
                        oneasr_core::model::testing::install_catalog_dir(aligner, &dir.0),
                    );
                });
            });
        });

        let good_path = dir.0.join("match-good.wav");
        std::fs::write(&good_path, b"media").unwrap();
        let mut good = crate::app::task::Task::from_path(good_path, "zh");
        good.hotword_group = Some("group".into());
        let bad_path = dir.0.join("match-missing.wav");
        let mut bad = crate::app::task::Task::from_path(bad_path, "zh");
        bad.hotword_group = Some("group".into());

        for missing_first in [false, true] {
            let mut memo = std::collections::HashMap::new();
            let (bad_res, good_res) = cx.update(|cx| {
                let a = app.read(cx);
                if missing_first {
                    let b = super::match_blocker_memo(a, &bad, &mut memo);
                    let g = super::match_blocker_memo(a, &good, &mut memo);
                    (b, g)
                } else {
                    let g = super::match_blocker_memo(a, &good, &mut memo);
                    let b = super::match_blocker_memo(a, &bad, &mut memo);
                    (b, g)
                }
            });
            assert!(bad_res.is_some(), "文稿页缺失源文件必须被拦下");
            assert!(
                good_res.is_none(),
                "文稿页共享 memo 不能污染可用行：{good_res:?}"
            );
        }
    }
    #[test]
    fn guide_snaps_and_clamps() {
        assert_eq!(guide_offset(10, true), fs::BODY * 10.);
        assert_eq!(guide_offset(8, false), fs::BODY * 22.);
        assert_eq!(snapped_guide_limit(17.6 * fs::BODY, true), 18);
        assert_eq!(snapped_guide_limit(-2., false), 4);
        assert_eq!(snapped_guide_limit(9000., false), 60);
        assert_eq!(snapped_guide_limit(9000., true), 80);
        assert_eq!(clamped_guide_offset(1000., 900., 42.), 851.);
        assert!(matches!(
            readout_anchor(100., 900.),
            ReadoutAnchor::After(_)
        ));
        assert!(matches!(readout_anchor(880.,900.),ReadoutAnchor::Before(r) if r>=20.));
    }
}

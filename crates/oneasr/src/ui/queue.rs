use gpui_kit::component::ActiveTheme as _;
use std::rc::Rc;
use std::time::Instant;

use crate::ui::menu::{ContextMenuExt, DropdownMenuExt, OneAsrMenu, OneAsrMenuItem};
use gpui_kit::assets::IconName;
use gpui_kit::base::{Scrollbar, v_virtual_list};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::clipboard::Clipboard;
use gpui_kit::component::hover_card::HoverCard;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::{Disableable, Icon, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::app::task::{Task, TaskPageKind, TaskStatus};
use crate::design::tokens::{fs, layout, radius, size, space};
use crate::design::{Ink, ink, motion};
use crate::i18n::{self, L, t};
use crate::ui::MenuHandler;
use crate::ui::btn;
use oneasr_core::i18n::UiLang;

const STATUS_COL: f32 = 140.0;
const STATUS_COL_COMPACT: f32 = 104.0;

const STATUS_GAP: f32 = 24.0;
const STATUS_GAP_COMPACT: f32 = 12.0;

const LANG_CHIP_W: f32 = 84.0;
const LANG_CHIP_W_COMPACT: f32 = 72.0;

pub fn render(app: &OneAsrApp, window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let width = layout::Width::from_px(f32::from(window.viewport_size().width));
    let compact = matches!(width, layout::Width::Compact);
    // 自动转写页只展示自动任务（没挂文稿的）；挂了文稿的归文稿匹配页，
    // 两页共享同一份任务表与调度，靠 page_kind 分视图。
    let indices = app.queue_view_indices(TaskPageKind::Auto);
    let total_rows = indices.len();
    if indices.is_empty() {
        if app.tasks().is_empty() {
            return empty_state(app, &ink, cx);
        }
        return matched_only_empty(app, &ink, cx);
    }

    // 行高表由队列状态按视图任务数缓存：渲染只借 Rc，不再每帧重建上千项。
    let item_sizes = app.queue_item_sizes_for(TaskPageKind::Auto);
    let multi_mode = app.selected_count_for(TaskPageKind::Auto) >= 2;
    let batch_menu = multi_mode.then(|| batch_row_menu_spec(app, TaskPageKind::Auto, cx));
    let selected_start = app
        .selected_task()
        .map(|task| StartAction::resolve(app, task));
    let area_menu = queue_area_menu(app, cx);
    let list = div()
        .id("queue-list-wrap")
        .test_support()
        // 滚动条按最近的 relative 祖先锚定，否则会跨过工具栏分隔线。
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            if this.consume_row_swipe_click() {
                return;
            }
            this.clear_selection(cx);
        }))
        .bg(ink.surface)
        .context_menu(move |menu, _, _| queue_area_menu_items(&area_menu, menu))
        .child(
            v_virtual_list(cx.entity(), "queue-list", item_sizes, {
                let selected_start = selected_start.clone();
                let batch_menu = batch_menu.clone();
                move |app, range, window, cx| {
                    // 行高表在多选时多一条尾留白。回调必须按可见下标逐个返回，
                    // 虚拟列表是按下标 zip 的，少返回一项后面的行就会错位。
                    let row_count = indices.len();
                    let selected_id = app.selected_id();
                    let mut blocker_memo = BlockerMemo::new();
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
                        let Some(task) = indices.get(view_ix).and_then(|&ix| app.tasks().get(ix))
                        else {
                            rows.push(div().w_full().h(px(size::ROW_2)).into_any_element());
                            continue;
                        };
                        let start = match &selected_start {
                            Some(start) if Some(task.id.as_str()) == selected_id => start.clone(),
                            _ => StartAction::resolve_memo(app, task, &mut blocker_memo),
                        };
                        rows.push(
                            row(
                                app,
                                task,
                                start,
                                multi_mode,
                                batch_menu.as_ref(),
                                compact,
                                window,
                                cx,
                            )
                            .into_any_element(),
                        );
                    }
                    rows
                }
            })
            .track_scroll(&app.queue_scroll),
        )
        .child(Scrollbar::vertical(&app.queue_scroll))
        .when(!app.tasks().is_empty(), |this| {
            this.child(
                div()
                    .id("queue-drop-footer")
                    .test_support()
                    .w_full()
                    .h(px(40.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(space::S2))
                    .border_t_1()
                    .border_color(ink.border)
                    .bg(ink.raised)
                    .text_size(px(fs::META))
                    .text_color(ink.muted)
                    .hover(|s| s.bg(ink.hover))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        this.pick_files(cx);
                    }))
                    .child(Icon::new(IconName::Plus).small())
                    .child(t(L::QUEUE_DROP_FOOTER)),
            )
        });

    let banner = app.start_blocker().map(|reason| {
        div()
            .id("queue-blocked")
            .w_full()
            .px(px(space::S4))
            .py(px(space::S2))
            .flex()
            .items_center()
            .gap(px(space::S2))
            .bg(ink.warn_soft)
            .border_b_1()
            .border_color(ink.border)
            .text_size(px(fs::META))
            .text_color(ink.warn)
            .child(
                Icon::new(IconName::TriangleAlert)
                    .small()
                    .text_color(ink.warn),
            )
            .child(div().flex_1().min_w_0().child(i18n::queue_blocked(&reason)))
            .child(
                btn::ghost("queue-blocked-models")
                    .small()
                    .label(t(L::GUIDE_GO_MODELS))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.open_models(cx))),
            )
    });

    let mut list_column = div()
        .relative()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .flex()
        .flex_col()
        .when(width.is_wide(), |this| {
            this.min_w(px(layout::QUEUE_LIST_MIN_W))
        });
    if let Some(banner) = banner {
        list_column = list_column.child(banner);
    }
    let list_column = list_column
        .child(list)
        .children(queue_batch_bar(app, &ink, total_rows, window, cx));

    if width.is_wide() {
        // 工作区贴边铺满：无外边距、无面板间沟槽，列表与详情之间只留
        // 详情面板左边的一条 1px 细线（见 detail_body）。
        return div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .bg(ink.bg)
            .child(
                list_column
                    .id("queue-list-card")
                    .test_support()
                    .bg(ink.surface),
            )
            .child(detail_panel(
                app,
                &ink,
                selected_start.as_ref(),
                width,
                window,
                cx,
            ))
            .into_any_element();
    }

    let mut column = div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .child(list_column);
    if let Some(strip) = narrow_detail_strip(app, &ink, selected_start.as_ref(), window, cx) {
        column = column.child(strip);
    }
    column.into_any_element()
}

fn narrow_detail_strip(
    app: &OneAsrApp,
    ink: &Ink,
    start: Option<&StartAction>,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Option<AnyElement> {
    if app.selected_count_for(TaskPageKind::Auto) >= 2 {
        return None;
    }
    app.selected_task()?;
    Some(
        div()
            .id("queue-detail-strip")
            .test_support()
            .w_full()
            .max_h(px(NARROW_DETAIL_H))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .border_t_1()
            .border_color(ink.border)
            .bg(ink.raised)
            .child(detail_body(
                app,
                ink,
                start,
                "queue-detail-strip-body",
                true,
                window,
                cx,
            ))
            .opacity(motion::enter_progress(
                "queue-narrow-detail",
                cx.theme().motion_tokens().duration_normal,
                window,
                cx,
            ))
            .into_any_element(),
    )
}

const NARROW_DETAIL_H: f32 = 210.0;

fn empty_state(app: &OneAsrApp, ink: &Ink, cx: &mut Context<OneAsrApp>) -> AnyElement {
    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(space::S4))
        .px(px(space::S4))
        .py(px(space::S6))
        .bg(ink.bg)
        .child(crate::ui::empty_content(
            ink,
            "queue-empty-title",
            IconName::AudioLines,
            t(L::QUEUE_EMPTY),
            t(L::QUEUE_EMPTY_HINT),
            empty_actions(cx),
        ))
        .children(readiness_panel(app, ink, cx))
        .into_any_element()
}

fn empty_actions(cx: &mut Context<OneAsrApp>) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .child(
            btn::commit(
                "queue-empty-add",
                crate::ui::policy::queue_primaries(0, 0).empty_add,
            )
            .icon(IconName::Plus)
            .label(t(L::QUEUE_ADD))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.pick_files(cx);
            })),
        )
        .into_any_element()
}

fn matched_only_empty(app: &OneAsrApp, ink: &Ink, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let block = crate::ui::empty_content(
        ink,
        "queue-auto-empty-title",
        IconName::AudioLines,
        t(L::QUEUE_EMPTY_AUTO_ONLY),
        t(L::QUEUE_EMPTY_AUTO_ONLY_HINT),
        div()
            .flex()
            .items_center()
            .gap(px(space::S2))
            .child(
                btn::commit(
                    "queue-auto-empty-add",
                    crate::ui::policy::queue_primaries(0, 0).empty_add,
                )
                .icon(IconName::Plus)
                .label(t(L::QUEUE_ADD))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.pick_files(cx);
                })),
            )
            .child(
                btn::secondary("queue-auto-empty-match")
                    .icon(IconName::FileText)
                    .label(t(L::NAV_TRANSCRIPT))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.go_screen(crate::ui::Screen::Transcript, window, cx);
                    })),
            )
            .into_any_element(),
    );

    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(space::S4))
        .px(px(space::S4))
        .py(px(space::S6))
        .bg(ink.bg)
        .child(block)
        .children(readiness_panel(app, ink, cx))
        .into_any_element()
}

fn readiness_panel(app: &OneAsrApp, ink: &Ink, cx: &mut Context<OneAsrApp>) -> Option<AnyElement> {
    let (asr, align) = app.engine_status();
    // 内置时间轴与转写共用一份权重，按实际需要的模型数计数。
    let external = align.skipped.is_none() && !app.settings().uses_native_timestamps();
    let total = 1 + usize::from(external);
    let ready = usize::from(asr.ready) + usize::from(external && align.ready);
    if ready == total {
        return None;
    }

    Some(
        div()
            .id("queue-readiness")
            .aria_label(crate::i18n::models_ready_summary(ready, total))
            .test_support()
            .w_full()
            .max_w(px(560.0))
            .flex_shrink_0()
            .min_w_0()
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(space::S3))
            .px(px(space::S4))
            .py(px(space::S3))
            .bg(ink.raised)
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .child(
                        div()
                            .flex_shrink_0()
                            .size(px(6.0))
                            .rounded_full()
                            .bg(ink.warn),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_x(px(space::S2))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_size(px(fs::META))
                                    .font_weight(FontWeight(600.0))
                                    .text_color(ink.fg)
                                    .child(t(L::QUEUE_READY_TITLE)),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_size(px(fs::META))
                                    .text_color(ink.warn)
                                    .child(crate::i18n::models_ready_summary(ready, total)),
                            )
                            .when_some(
                                crate::i18n::queue_readiness_missing_in(
                                    app.ui_lang(),
                                    &asr.label,
                                    asr.ready,
                                    asr.reason.as_deref(),
                                    &align.label,
                                    align.ready,
                                    align.skipped.is_some(),
                                    align.reason.as_deref(),
                                ),
                                |this, missing| {
                                    this.child(
                                        div()
                                            .id("queue-readiness-missing")
                                            .test_support()
                                            .max_w_full()
                                            .text_size(px(fs::META))
                                            .text_color(ink.muted)
                                            .child(missing),
                                    )
                                },
                            ),
                    ),
            )
            .child(
                btn::ghost("queue-ready-models")
                    .small()
                    .icon(IconName::Boxes)
                    .label(t(L::GUIDE_GO_MODELS))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.open_models(cx))),
            )
            .into_any_element(),
    )
}

fn detail_panel(
    app: &OneAsrApp,
    ink: &Ink,
    start: Option<&StartAction>,
    width: layout::Width,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> impl IntoElement {
    let detail_w = if matches!(width, layout::Width::ExtraWide) {
        layout::DETAIL_PANEL_WIDE_W
    } else {
        layout::DETAIL_PANEL_W
    };
    div()
        .w(px(detail_w))
        .flex_shrink_0()
        .min_h_0()
        .flex()
        .flex_col()
        .child(detail_body(
            app,
            ink,
            start,
            "queue-detail",
            false,
            window,
            cx,
        ))
}

fn detail_body(
    app: &OneAsrApp,
    ink: &Ink,
    start: Option<&StartAction>,
    id: &'static str,
    dismissible: bool,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let panel = div()
        .id(id)
        .test_support()
        .w_full()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .p(px(if dismissible { space::S4 } else { space::S5 }))
        .bg(ink.raised)
        // 宽屏详情是工作区右栏：不画四周框，只以左边一条 1px 细线贴着列表；
        // 窄屏详情带已由外层 border_t 分隔，这里不再画框。
        .when(!dismissible, |this| this.border_l_1())
        .border_color(ink.border)
        .overflow_y_scroll();

    let count = app.selected_count_for(TaskPageKind::Auto);
    let content = div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .gap(px(if dismissible { space::S3 } else { space::S4 }))
        .opacity(motion::inspector_opacity(id, count, window, cx));
    if count >= 2 {
        return panel
            .child(multi_detail_body(app, content, ink, cx))
            .into_any_element();
    }
    let Some(task) = app.selected_task() else {
        // 未选中行但队列里有任务在跑：右栏临时展示只读进度，不动用户选中状态。
        if let Some(running) = running_detail_task(app) {
            return panel
                .child(running_detail_body(app, running, content, ink, window, cx))
                .into_any_element();
        }
        return panel
            .child(empty_detail_body(app, content, ink))
            .into_any_element();
    };

    let status = status_text(task, app);
    // 队列位置按当前显示顺序现算，不存永久编号：删掉前面的任务后，这一行会前移，
    // 面板里的序号也跟着变小。状态不参与计算。
    let auto_indices = app.queue_view_indices(TaskPageKind::Auto);
    let task_ix = auto_indices
        .iter()
        .position(|&ix| app.tasks()[ix].id == task.id)
        .unwrap_or(0);
    let start = start
        .cloned()
        .unwrap_or_else(|| StartAction::resolve(app, task));
    let lang = oneasr_core::i18n::ui_lang();
    let settings = app.settings();
    let (asr, align, native_timestamps) = match task.models.as_ref() {
        Some(models) => (models.asr, models.aligner, models.native_timestamps),
        None => (
            settings.selected_asr_id(),
            settings.timeline_aligner(),
            settings.uses_native_timestamps(),
        ),
    };
    let stack = crate::ui::model_stack_label(asr, align, native_timestamps);
    let formats = crate::ui::enabled_formats_label(settings);
    let facts = format!(
        "{} · {} · {}",
        task.meta_size_label(lang),
        task.duration.label(),
        i18n::source_language_label(&task.language, lang),
    );
    let total_ms = task
        .timing
        .as_ref()
        .map(|timing| timing.total_ms)
        .unwrap_or(0);
    let (speed, time_value) = if total_ms > 0 {
        let total = i18n::process_ms(total_ms);
        match crate::app::task::realtime_factor_label(task.duration_seconds(), total_ms, lang) {
            Some(speed) => (Some(speed), total),
            None => (None, total),
        }
    } else {
        (None, String::new())
    };
    let output_file = task
        .output_file
        .as_ref()
        .and_then(|path| path.file_name())
        .map(|name| name.to_string_lossy().into_owned());
    let position = i18n::queue_position(task_ix + 1, auto_indices.len());

    let mut content = content
        .child(
            div()
                .flex()
                .items_start()
                .justify_between()
                .gap(px(space::S2))
                .child(
                    div()
                        .text_size(px(fs::CARD_TITLE))
                        .font_weight(FontWeight(600.0))
                        .text_color(ink.fg)
                        .child(t(L::QUEUE_DETAIL_TITLE)),
                )
                .child(
                    div()
                        .id("queue-detail-status")
                        .test_support()
                        .flex()
                        .items_center()
                        .min_w_0()
                        .overflow_hidden()
                        .gap(px(space::S2))
                        .child(status_tag(task, &status, "detail", window, cx))
                        .when(dismissible, |this| {
                            this.child(
                                btn::icon("queue-detail-close", IconName::X, t(L::CLOSE))
                                    .xsmall()
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.clear_selection(cx);
                                    })),
                            )
                        }),
                ),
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
                .id("queue-detail-facts")
                .test_support()
                .aria_label(facts.clone())
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .child(facts),
        )
        .child(crate::ui::kv_text(t(L::QUEUE_MODEL_STACK), stack, ink))
        .child(crate::ui::kv_section(
            t(L::QUEUE_POSITION),
            div()
                .id(ElementId::Name(format!("{id}-position").into()))
                .test_support()
                .text_size(px(fs::BODY))
                .text_color(ink.fg)
                .font_features(crate::design::tabular())
                .aria_label(position.clone())
                .child(position),
            ink,
        ));

    if let Some(message) = failure_message(task) {
        content = content.child(error_detail(task, message, &start, ink, cx));
    }

    content = content.child(crate::ui::kv_text(t(L::QUEUE_OUTPUT), formats, ink));

    if let Some(file) = output_file {
        let label = output_file_label(task.status, lang);
        content = content.child(
            div()
                .id("queue-detail-output-file")
                .test_support()
                .aria_label(format!("{label} · {file}"))
                .child(crate::ui::kv_text(label, file, ink)),
        );
    }

    if total_ms > 0 {
        content = content.child(crate::ui::kv_section(
            t(L::QUEUE_TIME),
            div()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .text_size(px(fs::BODY))
                .text_color(ink.fg)
                .font_features(crate::design::tabular())
                .child(time_value)
                .children(speed.map(|speed| {
                    div()
                        .px(px(space::S1))
                        .rounded(px(radius::PILL))
                        .bg(ink.hover)
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .child(speed)
                })),
            ink,
        ));
    }

    if task.status == TaskStatus::Processing {
        let (kv, bar) = progress_kv_and_bar(app, task, ink, window, cx);
        content = content.child(kv).child(bar);
    }

    let content = content.child(
        div()
            .flex()
            .flex_wrap()
            .gap(px(space::S2))
            .child(run_button(task, &start, StartButtonPlace::Detail, cx))
            .children(
                row_hotwords(app, task, task.status.locks_row_actions(), cx)
                    .as_ref()
                    .map(|hotwords| detail_hotwords(app, task, hotwords, ink)),
            )
            .child(row_actions(task, cx))
            .when(task.source_availability.is_unavailable(), |d| {
                let recheck_id = task.id.clone();
                d.child(
                    btn::ghost(ElementId::Name(
                        format!("source-recheck-detail-{}", task.id).into(),
                    ))
                    .small()
                    .icon(IconName::RefreshCw)
                    .label(t(L::SOURCE_RECHECK))
                    .tooltip(t(L::SOURCE_RECHECK))
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            this.recheck_source(&recheck_id, cx);
                        },
                    )),
                )
            }),
    );
    panel.child(content).into_any_element()
}

/// 当前任务面板底部动作排里的热词组 chip（播放钮之后、文稿之前），
/// 与任务列表的语言下拉同形态：显示当前组名或「无热词」，点开切换。
/// 门禁与行菜单一致（row_hotwords）：不支持的模型/语言时不出现。
fn detail_hotwords(
    app: &OneAsrApp,
    task: &Task,
    hotwords: &Rc<RowHotwords>,
    ink: &Ink,
) -> impl IntoElement {
    let lang = oneasr_core::i18n::ui_lang();
    let current = task
        .hotword_group
        .as_deref()
        .and_then(|id| app.hotword_store().group(id))
        .map(|group| oneasr_core::hotword::display_name(group, lang))
        .unwrap_or_else(|| t(L::HW_CHIP_NONE).to_owned());
    let hotwords = hotwords.clone();
    crate::ui::dropdown_button(
        ink,
        btn::secondary(ElementId::Name(
            format!("task-detail-hotwords-{}", task.id).into(),
        ))
        .small()
        .compact()
        .h(px(size::CONTROL_ROW))
        .icon(IconName::Tags)
        .label(current)
        .accessibility_label(t(L::QUEUE_HOTWORDS))
        .tooltip(t(L::QUEUE_HOTWORDS))
        .disabled(hotwords.disabled),
    )
    .dropdown_menu(move |menu, _, _| hotword_menu_items(&hotwords, menu))
}

/// 重跑/排队期间旧产物还在磁盘上，但属于上一次结果：详情栏明确标「上次输出」。
pub(crate) fn output_file_label(status: TaskStatus, lang: UiLang) -> &'static str {
    if matches!(status, TaskStatus::Processing | TaskStatus::Queued) {
        L::QUEUE_PREVIOUS_OUTPUT.get(lang)
    } else {
        L::QUEUE_OUTPUT_FILE.get(lang)
    }
}

/// 当前正在跑的任务（优先自动转写页）：供无选中时的只读进度详情使用。
fn running_detail_task(app: &OneAsrApp) -> Option<&Task> {
    app.tasks()
        .iter()
        .find(|t| t.page_kind() == TaskPageKind::Auto && t.status == TaskStatus::Processing)
        .or_else(|| {
            app.tasks()
                .iter()
                .find(|t| t.status == TaskStatus::Processing)
        })
}

/// 详情面板当前是否可见且展示了正在运行任务的主进度：
/// 此时底栏重复的主进度条只降低视觉权重，不移除批次运行信息。
pub(crate) fn detail_shows_main_progress(app: &OneAsrApp, width: layout::Width) -> bool {
    // queue::render 在 Auto 视图无行时走 empty_state / matched_only_empty 早退，不挂详情。
    if app.screen != crate::ui::Screen::Queue
        || app.queue_view_indices(TaskPageKind::Auto).is_empty()
        || app.selected_count_for(TaskPageKind::Auto) >= 2
    {
        return false;
    }
    match app.selected_task() {
        // 宽屏详情栏或窄屏 narrow_detail_strip 在选中 Processing 行时都展示主进度。
        Some(task) => task.status == TaskStatus::Processing,
        // 未选中时只有宽屏右栏 running_detail_body 展示运行任务进度。
        None => width.is_wide() && running_detail_task(app).is_some(),
    }
}

/// 阶段文案 + ETA 与进度条：选中详情与无选中只读进度共用同一构建。
fn progress_kv_and_bar(
    app: &OneAsrApp,
    task: &Task,
    ink: &Ink,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> (Div, AnyElement) {
    let label = app
        .progress()
        .unwrap_or_else(|| t(L::TASK_RUNNING).to_owned());
    // 详情主进度只看当前阶段是否可测：loading_asr 等 within=None 阶段返回 None，
    // 触发原生 Progress.loading(true)；有比例后传原始目标由 Progress 唯一一次补间。
    let fraction = app.main_progress_fraction();
    let progress_label = label.clone();
    let lang = app.ui_lang();
    let decision = app.remaining_display(lang);
    let eta_el = crate::ui::motion::rolling::remaining_rolling(
        "queue-detail-remaining",
        &decision,
        window,
        cx,
    );
    let stage_row = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(space::S2))
        .child(
            div()
                .id("queue-detail-stage-label")
                .test_support()
                .aria_label(progress_label.clone())
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(fs::BODY))
                .text_color(ink.fg)
                .child(progress_label),
        )
        .children(eta_el.map(|el| {
            div()
                .flex_shrink_0()
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .font_features(crate::design::tabular())
                .child(el)
        }));
    let body = div().flex().flex_col().gap(px(space::S1)).child(stage_row);
    let body = if fraction.is_none() {
        let hint = i18n::indeterminate_hint_in(app.progress_stage_key(), lang);
        body.child(
            div()
                .id("queue-detail-loading-hint")
                .test_support()
                .aria_label(hint.clone())
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .child(hint),
        )
    } else {
        body
    };
    let kv = crate::ui::kv_section(t(L::QUEUE_PROGRESS), body, ink);
    let job_scope = format!("queue-detail-progress-scope-{}", app.progress_job_key());
    // 以运行实例 key 包住 Progress 的 ElementId 作用域：跨 job 时内部补间重建并首帧
    // 直接落位，同任务内 Progress 自己按主题令牌唯一一次补间（业务层不重复补间）。
    let mut bar = Progress::new(format!("queue-detail-progress-{}", task.id))
        .w_full()
        .accessibility_label(label);
    bar = match fraction {
        Some(value) => bar.value(crate::design::motion::fraction_percent(value)),
        None => bar.loading(true),
    };
    let wrapped = div()
        .id(ElementId::Name(job_scope.into()))
        .w_full()
        .child(bar)
        .into_any_element();
    (kv, wrapped)
}

fn running_detail_body(
    app: &OneAsrApp,
    task: &Task,
    content: Div,
    ink: &Ink,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let status = status_text(task, app);
    let mut content = content
        .id("queue-detail-running")
        .test_support()
        .child(
            div()
                .flex()
                .items_start()
                .justify_between()
                .gap(px(space::S2))
                .child(
                    div()
                        .text_size(px(fs::CARD_TITLE))
                        .font_weight(FontWeight(600.0))
                        .text_color(ink.fg)
                        .child(t(L::QUEUE_DETAIL_TITLE)),
                )
                .child(status_tag(task, &status, "running", window, cx)),
        )
        .child(
            div()
                .text_size(px(fs::BODY))
                .font_weight(FontWeight(500.0))
                .text_color(ink.fg)
                .child(task.name.clone()),
        );

    let (kv, bar) = progress_kv_and_bar(app, task, ink, window, cx);
    content = content.child(kv).child(bar);

    if let Some(file) = task
        .output_file
        .as_ref()
        .and_then(|path| path.file_name())
        .map(|name| name.to_string_lossy().into_owned())
    {
        let label = output_file_label(task.status, app.ui_lang());
        content = content.child(
            div()
                .id("queue-detail-output-file")
                .test_support()
                .aria_label(format!("{label} · {file}"))
                .child(crate::ui::kv_text(label, file, ink)),
        );
    }
    content.into_any_element()
}

fn empty_detail_body(
    app: &OneAsrApp,
    panel: impl ParentElement + IntoElement,
    ink: &Ink,
) -> AnyElement {
    let settings = app.settings();
    let lang = oneasr_core::i18n::ui_lang();
    let stack = crate::ui::model_stack_label(
        settings.selected_asr_id(),
        settings.timeline_aligner(),
        settings.uses_native_timestamps(),
    );
    let formats = crate::ui::enabled_formats_label(settings);
    panel
        .child(
            div()
                .text_size(px(fs::CARD_TITLE))
                .font_weight(FontWeight(600.0))
                .text_color(ink.fg)
                .child(t(L::QUEUE_DETAIL_TITLE)),
        )
        .child(
            div()
                .text_size(px(fs::BODY))
                .text_color(ink.muted)
                .child(t(L::QUEUE_DETAIL_EMPTY)),
        )
        .child(crate::ui::kv_text(t(L::QUEUE_MODEL_STACK), stack, ink))
        .child(crate::ui::kv_text(
            t(L::QUEUE_LANG),
            i18n::source_language_label(&settings.language, lang),
            ink,
        ))
        .child(crate::ui::kv_text(t(L::QUEUE_OUTPUT), formats, ink))
        .child(crate::ui::kv_text(
            t(L::QUEUE_BATCH_SUMMARY),
            app.queue_summary(TaskPageKind::Auto),
            ink,
        ))
        .into_any_element()
}

fn multi_detail_body(
    app: &OneAsrApp,
    panel: impl ParentElement + IntoElement,
    ink: &Ink,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let lang = app.ui_lang();
    let tasks = selected_tasks_for(app, TaskPageKind::Auto);
    let count = tasks.len();
    let total_bytes: u64 = tasks.iter().map(|t| t.size_bytes).sum();
    let total_secs: f64 = tasks.iter().filter_map(|t| t.duration_seconds()).sum();
    let facts = if total_secs > 0.0 {
        format!(
            "{} · {}",
            crate::app::task::format_bytes(total_bytes),
            crate::app::task::format_duration(total_secs)
        )
    } else {
        crate::app::task::format_bytes(total_bytes)
    };
    let mut pending = 0usize;
    let mut queued = 0usize;
    let mut running = 0usize;
    let mut done = 0usize;
    let mut failed = 0usize;
    for task in &tasks {
        match task.status {
            TaskStatus::Pending => pending += 1,
            TaskStatus::Queued => queued += 1,
            TaskStatus::Processing => running += 1,
            TaskStatus::Done => done += 1,
            TaskStatus::Error => failed += 1,
        }
    }
    let can_start = tasks
        .iter()
        .any(|t| !matches!(t.status, TaskStatus::Processing | TaskStatus::Queued))
        && first_start_blocker(app, tasks.iter().copied()).is_none();
    let has_active = queued > 0 || running > 0;
    let removable = tasks.iter().any(|t| !t.status.locks_row_actions());

    let mut chips = div().flex().flex_wrap().gap(px(space::S2));
    for (n, label, bg, fg) in [
        (pending, t(L::TASK_PENDING), ink.surface, ink.muted),
        (queued, t(L::TASK_QUEUED), ink.surface, ink.fg),
        (running, t(L::TASK_RUNNING), ink.accent_soft, ink.accent_fg),
        (done, t(L::TASK_DONE), ink.success.alpha(0.12), ink.success),
        (failed, t(L::TASK_FAILED), ink.danger_soft, ink.danger),
    ] {
        if n > 0 {
            chips = chips.child(
                div()
                    .px(px(space::S2))
                    .py(px(3.0))
                    .rounded(px(radius::PILL))
                    .bg(bg)
                    .border_1()
                    .border_color(ink.border)
                    .text_size(px(fs::META))
                    .text_color(fg)
                    .child(format!("{label} {n}")),
            );
        }
    }

    panel
        .child(
            div()
                .id("queue-detail-multi")
                .test_support()
                .flex()
                .flex_col()
                .gap(px(space::S4))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(space::S1))
                        .child(
                            div()
                                .text_size(px(fs::CARD_TITLE))
                                .font_weight(FontWeight(600.0))
                                .text_color(ink.fg)
                                .child(i18n::selected_tasks_title_in(lang, count)),
                        )
                        .child(
                            div()
                                .text_size(px(fs::META))
                                .text_color(ink.muted)
                                .child(facts),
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
                                .text_color(ink.muted)
                                .child(t(L::QUEUE_MULTI_STATUS_TITLE)),
                        )
                        .child(chips),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(space::S2))
                        .child(
                            btn::commit(
                                "queue-detail-multi-start",
                                crate::ui::policy::queue_primaries(count, count).detail_multi_start,
                            )
                            .small()
                            .icon(IconName::Play)
                            .label(t(L::QUEUE_BATCH_START))
                            .disabled(!can_start)
                            .on_click(cx.listener(
                                |this, _: &ClickEvent, _, cx| {
                                    this.start_selected_on_page(TaskPageKind::Auto, cx);
                                },
                            )),
                        )
                        .when(has_active, |row| {
                            row.child(
                                btn::secondary("queue-detail-multi-stop")
                                    .small()
                                    .icon(Icon::default().data(btn::STOP_GLYPH))
                                    .label(t(L::QUEUE_BATCH_STOP))
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.stop_selected_on_page(TaskPageKind::Auto, cx);
                                    })),
                            )
                        })
                        .child(
                            btn::danger_ghost("queue-detail-multi-remove")
                                .small()
                                .icon(IconName::Trash)
                                .label(t(L::TASK_REMOVE))
                                .disabled(!removable)
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.remove_selected_on_page(TaskPageKind::Auto, cx);
                                })),
                        )
                        .child(
                            btn::ghost("queue-detail-multi-clear")
                                .small()
                                .label(t(L::QUEUE_CLEAR_SELECTION))
                                .text_color(ink.muted)
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.clear_selection(cx);
                                })),
                        ),
                )
                .child(
                    div()
                        .pt(px(space::S2))
                        .border_t_1()
                        .border_color(ink.border)
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .child(t(L::QUEUE_MULTI_HINT)),
                ),
        )
        .into_any_element()
}

#[derive(Clone, Default)]
struct BatchBarSnapshot {
    count: usize,
    total: usize,
    can_start: bool,
    start_why: Option<String>,
    has_active: bool,
    removable: bool,
}

fn batch_hotword_options(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> Option<Rc<RowHotwords>> {
    let asr = app.settings().selected_asr_id();
    let selected: Vec<&Task> = app
        .selected_ids_for(TaskPageKind::Auto)
        .into_iter()
        .filter_map(|id| app.tasks().iter().find(|t| t.id == id))
        .collect();
    let supported: Vec<&Task> = selected
        .iter()
        .copied()
        .filter(|t| !t.status.locks_row_actions() && asr.supports_hotwords(&t.language))
        .collect();
    let first = supported.first()?;
    let lang = app.ui_lang();
    let mut seen = std::collections::HashSet::new();
    let mut options: Vec<(String, String)> = Vec::new();
    for task in &supported {
        for (group_id, name) in
            app.hotword_store()
                .menu_options_for_model(asr, &task.language, lang)
        {
            if seen.insert(group_id.clone()) {
                options.push((group_id, name));
            }
        }
    }
    let all_same_group = supported
        .iter()
        .all(|t| t.hotword_group == first.hotword_group);
    let current = all_same_group
        .then(|| first.hotword_group.clone())
        .flatten();
    let none_checked = all_same_group && first.hotword_group.is_none();
    let entries: Vec<(String, bool, MenuHandler)> = options
        .into_iter()
        .map(|(group_id, name)| {
            let checked = current.as_deref() == Some(group_id.as_str());
            let pick: MenuHandler = Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.set_hotword_group_for_selected(TaskPageKind::Auto, Some(group_id.clone()), cx);
            }));
            (name, checked, pick)
        })
        .collect();
    let clear: MenuHandler = Rc::new(cx.listener(|this, _: &ClickEvent, _, cx| {
        this.set_hotword_group_for_selected(TaskPageKind::Auto, None, cx);
    }));
    Some(Rc::new(RowHotwords {
        disabled: false,
        none_checked,
        entries,
        clear,
    }))
}

fn queue_batch_bar(
    app: &OneAsrApp,
    ink: &Ink,
    total: usize,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Option<AnyElement> {
    let ids = app.selected_ids_for(TaskPageKind::Auto);
    let visible = ids.len() >= 2;
    let sample = motion::presence_sample(
        "queue-batch-bar-presence",
        visible,
        cx.theme().motion_tokens().duration_normal,
        window,
        cx,
    );
    let offset = motion::overlay_slide_offset(
        "queue-batch-bar-presence",
        visible,
        sample.should_render(),
        cx.theme()
            .motion_tokens()
            .distance_medium
            .to_pixels(window.rem_size()),
        window,
        cx,
    );
    let cache = window.use_keyed_state("queue-batch-bar-snapshot", cx, |_, _| {
        std::cell::RefCell::new(BatchBarSnapshot::default())
    });
    let hotwords = if visible {
        batch_hotword_options(app, cx)
    } else {
        None
    };
    if visible {
        let tasks = selected_tasks_for(app, TaskPageKind::Auto);
        let startable = tasks
            .iter()
            .copied()
            .filter(|t| !matches!(t.status, TaskStatus::Processing | TaskStatus::Queued));
        let blocked = first_start_blocker(app, startable);
        let can_start = tasks
            .iter()
            .any(|t| !matches!(t.status, TaskStatus::Processing | TaskStatus::Queued))
            && blocked.is_none();
        let has_active = tasks
            .iter()
            .any(|t| matches!(t.status, TaskStatus::Processing | TaskStatus::Queued));
        let removable = tasks.iter().any(|t| !t.status.locks_row_actions());
        let lang = app.ui_lang();
        *cache.read(cx).borrow_mut() = BatchBarSnapshot {
            count: tasks.len(),
            total,
            can_start,
            start_why: blocked.map(|reason| i18n::short_reason_in(lang, &reason)),
            has_active,
            removable,
        };
    }
    if !sample.should_render() {
        return None;
    }
    let snap = cache.read(cx).borrow().clone();
    let lang = app.ui_lang();
    let count_label = i18n::selected_count_in(lang, snap.count);

    let compact_bar = matches!(
        layout::Width::from_px(f32::from(window.viewport_size().width)),
        layout::Width::Compact
    );
    let bar_base = div()
        .flex()
        .items_center()
        .gap(px(if compact_bar { space::S1 } else { space::S2 }))
        .px(px(if compact_bar { space::S2 } else { space::S3 }))
        .py(px(6.0))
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
        let avail = app.settings().available_languages();
        let lang_items: Vec<(String, MenuHandler)> = {
            let mut ids: Vec<&'static str> =
                Vec::with_capacity(avail.ids.len() + usize::from(avail.supports_auto));
            if avail.supports_auto {
                ids.push(oneasr_core::lang::LANG_AUTO);
            }
            ids.extend(avail.ids);
            ids.into_iter()
                .map(|lang_id| {
                    let label = i18n::source_language_label(lang_id, lang);
                    let handler: MenuHandler =
                        Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.set_language_for_selected(TaskPageKind::Auto, lang_id, cx);
                        }));
                    (label, handler)
                })
                .collect()
        };
        bar_base
            .id("queue-batch-bar")
            .test_support()
            .occlude()
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .id("queue-batch-count")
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
                d.child(
                    btn::ghost("queue-batch-select-all")
                        .small()
                        .label(L::QUEUE_SELECT_ALL.get(lang))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.select_all_on_page(TaskPageKind::Auto, cx);
                        })),
                )
            })
            .child(div().w(px(1.0)).h(px(16.0)).bg(ink.border))
            .child(
                btn::commit(
                    "queue-batch-start",
                    crate::ui::policy::queue_primaries(total, ids.len()).batch_start,
                )
                .small()
                .icon(IconName::Play)
                .label(L::QUEUE_BATCH_START.get(lang))
                .disabled(!snap.can_start)
                .when_some(snap.start_why.clone(), |b, why| b.tooltip(why))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.start_selected_on_page(TaskPageKind::Auto, cx);
                })),
            )
            .when(snap.has_active, |d| {
                d.child(
                    btn::secondary("queue-batch-stop")
                        .small()
                        .icon(Icon::default().data(btn::STOP_GLYPH))
                        .label(L::QUEUE_BATCH_STOP.get(lang))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.stop_selected_on_page(TaskPageKind::Auto, cx);
                        })),
                )
            })
            .child(
                btn::secondary("queue-batch-lang")
                    .small()
                    .icon(IconName::Languages)
                    .label(L::QUEUE_BATCH_LANG.get(lang))
                    .disabled(!snap.removable)
                    .dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, _| {
                        let mut menu = menu.max_h(px(280.0)).min_w(px(196.0)).anchor_gap(px(12.0));
                        for (label, handler) in &lang_items {
                            let handler = handler.clone();
                            menu = menu.item(
                                OneAsrMenuItem::new(label.clone())
                                    .on_click(move |e, w, c| (*handler)(e, w, c)),
                            );
                        }
                        menu
                    }),
            )
            .when_some(hotwords, |d, hw| {
                d.child(
                    btn::secondary("queue-batch-hotwords")
                        .small()
                        .icon(IconName::Tags)
                        .label(L::QUEUE_BATCH_HOTWORDS.get(lang))
                        .dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, _| {
                            hotword_menu_items(&hw, menu.anchor_gap(px(12.0)))
                        }),
                )
            })
            .child(
                btn::danger_ghost("queue-batch-remove")
                    .small()
                    .icon(IconName::Trash)
                    .label(L::TASK_REMOVE.get(lang))
                    .disabled(!snap.removable)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.remove_selected_on_page(TaskPageKind::Auto, cx);
                    })),
            )
            .child(
                btn::icon(
                    "queue-batch-clear",
                    IconName::X,
                    L::QUEUE_CLEAR_SELECTION.get(lang),
                )
                .small()
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.clear_selection(cx);
                })),
            )
            .into_any_element()
    } else {
        // 退场期间只绘制静态影子，不挂交互或角色，避免拦下鼠标与键盘事件。
        bar_base
            .id("queue-batch-bar-exiting")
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
            .bottom(px(52.0))
            .left(px(space::S4))
            .right(px(space::S4))
            .flex()
            .min_w_0()
            .max_w_full()
            .justify_center()
            .child(bar)
            .into_any_element(),
    )
}

fn failure_message(task: &Task) -> Option<&str> {
    (task.status == TaskStatus::Error && !task.interrupted)
        .then_some(task.error.as_deref())
        .flatten()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct StartVerb {
    pub(crate) label: &'static str,
    pub(crate) icon: IconName,
}

/// 单条任务的启动/重跑描述：按钮图标、tooltip、可达名称与右键菜单共用这一份。
/// 完成态按页区分「重新转写」与「重新匹配」并用 RotateCw；错误重试与中断续跑保留各自语义。
pub(crate) fn start_verb(task: &Task, page: TaskPageKind, lang: UiLang) -> StartVerb {
    if task.interrupted {
        StartVerb {
            label: L::TASK_CONTINUE.get(lang),
            icon: IconName::Play,
        }
    } else if failure_message(task).is_some() {
        StartVerb {
            label: L::QUEUE_ERROR_RETRY.get(lang),
            icon: IconName::Play,
        }
    } else if task.status == TaskStatus::Done {
        StartVerb {
            label: if page == TaskPageKind::Script {
                L::MATCH_REMATCH.get(lang)
            } else {
                L::TASK_RETRANSCRIBE.get(lang)
            },
            icon: IconName::RotateCw,
        }
    } else if task.transcript.is_some() || page == TaskPageKind::Script {
        StartVerb {
            label: L::TASK_START_ALIGN.get(lang),
            icon: IconName::Play,
        }
    } else {
        StartVerb {
            label: L::TASK_START.get(lang),
            icon: IconName::Play,
        }
    }
}

type BlockerMemo<'a> = std::collections::HashMap<(&'a str, Option<&'a str>, bool), Option<String>>;

fn blocker_for_memo<'a>(
    app: &OneAsrApp,
    task: &'a Task,
    memo: &mut BlockerMemo<'a>,
) -> Option<String> {
    if task.needs_script() {
        return Some(t(L::WHY_NO_SCRIPT).to_owned());
    }
    // 源文件可用性必须按行判断、在共享 memo 之外：同语言同热词组的两行
    // 不能互相污染（一行存在、一行缺失时缓存不能混用）。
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

fn selected_tasks_for(app: &OneAsrApp, page: TaskPageKind) -> Vec<&Task> {
    app.tasks()
        .iter()
        .filter(|t| t.page_kind() == page && app.is_row_selected(page, &t.id))
        .collect()
}

fn start_block_memo<'a>(
    app: &OneAsrApp,
    task: &'a Task,
    memo: &mut BlockerMemo<'a>,
) -> Option<String> {
    blocker_for_memo(app, task, memo).map(|reason| i18n::short_reason_in(app.ui_lang(), &reason))
}

#[derive(Clone)]
struct StartAction {
    verb: &'static str,
    icon: IconName,
    blocked: bool,
    why: String,
}

impl StartAction {
    fn resolve(app: &OneAsrApp, task: &Task) -> Self {
        let mut memo = BlockerMemo::new();
        Self::resolve_memo(app, task, &mut memo)
    }

    fn resolve_memo<'a>(app: &OneAsrApp, task: &'a Task, memo: &mut BlockerMemo<'a>) -> Self {
        let spec = start_verb(task, TaskPageKind::Auto, app.ui_lang());
        let blocked = start_block_memo(app, task, memo);
        Self {
            blocked: blocked.is_some(),
            why: blocked.unwrap_or_else(|| spec.label.to_owned()),
            verb: spec.label,
            icon: spec.icon,
        }
    }
}

fn error_detail(
    task: &Task,
    message: &str,
    start: &StartAction,
    ink: &Ink,
    cx: &mut Context<OneAsrApp>,
) -> impl IntoElement {
    let retry_id = task.id.clone();

    div()
        .id(ElementId::Name(format!("err-detail-{}", task.id).into()))
        .test_support()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(space::S2))
        .p(px(space::S3))
        .rounded(px(radius::CONTROL))
        .bg(ink.danger_soft)
        .child(
            div()
                .text_size(px(fs::META))
                .font_weight(FontWeight(600.0))
                .text_color(ink.danger)
                .child(t(L::QUEUE_ERROR_TITLE)),
        )
        .child(
            div()
                .id(ElementId::Name(format!("err-text-{}", task.id).into()))
                .test_support()
                .w_full()
                .min_w_0()
                .text_size(px(fs::META))
                .line_height(crate::design::line_meta())
                .text_color(ink.fg)
                .aria_label(message.to_owned())
                .child(message.to_owned()),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .child(
                    Clipboard::new(ElementId::Name(format!("err-copy-{}", task.id).into()))
                        .small()
                        .label(t(L::QUEUE_ERROR_COPY))
                        .value(message.to_owned()),
                )
                .child(
                    btn::ghost(ElementId::Name(format!("err-retry-{}", task.id).into()))
                        .small()
                        .icon(start.icon)
                        .label(start.verb)
                        .accessibility_label(start.verb)
                        .disabled(start.blocked)
                        .tooltip(start.why.clone())
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.start_task(&retry_id, cx);
                        })),
                ),
        )
}

#[allow(clippy::too_many_arguments)]
fn row(
    app: &OneAsrApp,
    task: &Task,
    start: StartAction,
    multi_mode: bool,
    batch_menu: Option<&Rc<BatchRowMenuSpec>>,
    compact: bool,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> impl IntoElement {
    let ink = ink(cx);
    let status_col = if compact {
        STATUS_COL_COMPACT
    } else {
        STATUS_COL
    };
    let status_gap = if compact {
        STATUS_GAP_COMPACT
    } else {
        STATUS_GAP
    };
    let selected = app.is_row_selected(TaskPageKind::Auto, &task.id);
    // 单选和多选同一套框：浅强调底 + 1px 内描边。复选框仍在行首，不再另画一条色条。
    let row_chrome = crate::ui::policy::list_row_chrome(selected);
    let bg = if row_chrome.accent_fill {
        ink.accent_soft
    } else {
        ink.surface
    };
    let id = task.id.clone();
    let down_id = task.id.clone();
    let move_id = task.id.clone();
    let check_id = task.id.clone();
    let check_down_id = task.id.clone();
    let right_click_id = task.id.clone();
    let row_group: SharedString = format!("queue-row-{}", task.id).into();
    let status = status_text(task, app);
    let menu = row_menu_spec(app, task, &start, cx);
    let context = menu.clone();
    let batch_menu = (multi_mode && selected)
        .then(|| batch_menu.cloned())
        .flatten();

    let icon = if oneasr_core::media::is_video_ext(&task.format) {
        IconName::Video
    } else {
        IconName::AudioLines
    };

    let highlight = row_highlight(
        cx.background_executor().now(),
        task.status,
        task.status_changed_at,
        task.added_at,
    )
    .and_then(|elapsed| motion::event_fade_alpha(elapsed, motion::DUR_LAYER, cx));
    let row = div()
        .id(ElementId::Name(format!("row-{}", task.id).into()))
        .test_support()
        .group(row_group.clone())
        .h(px(size::ROW_2))
        .w_full()
        .relative()
        .flex()
        .items_center()
        .gap(px(space::S3))
        .px(px(space::S4))
        .border_b_1()
        .border_color(ink.border)
        .bg(bg)
        .role(Role::ListItem)
        .aria_label(format!("{} · {status}", task.name))
        .accessibility_id(format!("task-{}", task.id))
        .aria_selected(selected)
        .when_some(highlight, |this, alpha| {
            window.request_animation_frame();
            this.child(div().absolute().inset_0().bg(ink.accent_soft.alpha(alpha)))
        })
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
        .when(task.status == TaskStatus::Processing, |this| {
            let fraction = app
                .displayed_fraction(window, cx)
                .map(crate::design::motion::fraction_percent)
                .unwrap_or(0.0);
            this.child(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .h(px(2.0))
                    .w(relative(fraction / 100.0))
                    .bg(ink.accent),
            )
        })
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                if ev.modifiers.shift {
                    return;
                }
                this.queue_focus.focus(window, cx);
                this.begin_row_swipe(
                    TaskPageKind::Auto,
                    &down_id,
                    false,
                    ev.modifiers.control || ev.modifiers.platform,
                );
            }),
        )
        .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
            if ev.pressed_button == Some(MouseButton::Left) {
                this.update_row_swipe(TaskPageKind::Auto, &move_id, cx);
            } else {
                this.end_row_swipe();
            }
        }))
        .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
            cx.stop_propagation();
            if this.consume_row_swipe_click() {
                return;
            }
            this.queue_focus.focus(window, cx);
            let mods = ev.modifiers();
            if mods.shift {
                this.range_select_row(TaskPageKind::Auto, &id, cx);
            } else if mods.control || mods.platform {
                this.toggle_select_row(TaskPageKind::Auto, &id, cx);
            } else {
                this.select(&id, cx);
            }
        }))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                this.queue_focus.focus(window, cx);
                this.prepare_context_menu_selection(TaskPageKind::Auto, &right_click_id, cx);
            }),
        )
        .child({
            let show_check = multi_mode;
            div()
                .id(ElementId::Name(format!("queue-check-{}", task.id).into()))
                .test_support()
                .role(Role::CheckBox)
                .aria_label(t(L::QUEUE_TOGGLE_SELECT))
                .aria_toggled(if selected {
                    accesskit::Toggled::True
                } else {
                    accesskit::Toggled::False
                })
                .relative()
                .w(px(40.0))
                .h(px(40.0))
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
                        this.queue_focus.focus(window, cx);
                        this.begin_row_swipe(
                            TaskPageKind::Auto,
                            &check_down_id,
                            true,
                            ev.modifiers.control || ev.modifiers.platform,
                        );
                    }),
                )
                .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    if this.consume_row_swipe_click() {
                        return;
                    }
                    this.queue_focus.focus(window, cx);
                    if ev.modifiers().shift {
                        this.range_select_row(TaskPageKind::Auto, &check_id, cx);
                    } else {
                        this.toggle_select_row(TaskPageKind::Auto, &check_id, cx);
                    }
                }))
                .child(
                    div()
                        .opacity(if show_check { 0.0 } else { 1.0 })
                        .when(!show_check, |d| {
                            d.group_hover(row_group.clone(), |s| s.opacity(0.0))
                        })
                        .child(Icon::new(icon).small().text_color(ink.muted)),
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
                            // 外层选择槽是唯一可达选择入口；内部复选框只负责悬停/多选视觉，
                            // 不再以 CheckBox 角色或 Tab 停靠点暴露（尺寸、内边距、边框均不变）。
                            Checkbox::new(ElementId::Name(
                                format!("queue-checkbox-{}", task.id).into(),
                            ))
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
                        .text_size(px(fs::BODY))
                        .font_weight(FontWeight(500.0))
                        .text_color(ink.fg)
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(task.name.clone()),
                )
                .child(div().min_w_0().child(row_facts(app, task, &ink))),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(status_gap))
                .child(
                    div()
                        .id(ElementId::Name(format!("queue-status-{}", task.id).into()))
                        .test_support()
                        .w(px(status_col))
                        .flex_shrink_0()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .justify_end()
                        .gap(px(space::S1))
                        .overflow_hidden()
                        .child(status_tag(task, &status, "row", window, cx)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::S2))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(language_chip(app, task, compact, window, cx))
                        .when(task.source_availability.is_unavailable(), |d| {
                            let recheck_id = task.id.clone();
                            d.child(
                                btn::icon(
                                    ElementId::Name(
                                        format!("source-recheck-row-{}", task.id).into(),
                                    ),
                                    IconName::RefreshCw,
                                    t(L::SOURCE_RECHECK),
                                )
                                .small()
                                .h(px(32.0))
                                .w(px(32.0))
                                .tooltip(t(L::SOURCE_RECHECK))
                                .on_click(cx.listener(
                                    move |this, _: &ClickEvent, _, cx| {
                                        this.recheck_source(&recheck_id, cx);
                                    },
                                )),
                            )
                        })
                        .child(run_button(task, &start, StartButtonPlace::Row, cx))
                        .child(more_menu(task, &menu)),
                ),
        );

    let row = if selected {
        row
    } else {
        row.hover(|s| s.bg(ink.row_hover))
    };
    row.context_menu(move |menu, window, cx| match &batch_menu {
        Some(batch) => batch_menu_items(batch, menu, window, cx),
        None => row_menu_items(&context, true, menu, window, cx),
    })
}

fn row_highlight(
    now: Instant,
    status: TaskStatus,
    status_changed_at: Option<Instant>,
    added_at: Option<Instant>,
) -> Option<std::time::Duration> {
    let since = added_at.max(status_changed_at.filter(|_| status == TaskStatus::Done))?;
    let elapsed = now.saturating_duration_since(since);
    (elapsed < motion::DUR_LAYER).then_some(elapsed)
}

fn row_facts(app: &OneAsrApp, task: &Task, ink: &Ink) -> AnyElement {
    let facts = format!(
        "{} · {}",
        task.meta_size_label(app.ui_lang()),
        task.duration.label()
    );
    let (stages, total_ms) = timing_for_row(task.status, task.timing.as_ref());
    let timing = crate::ui::timing::facts_with_timing(
        ink,
        task.id.as_str(),
        &facts,
        &stages,
        total_ms,
        task.duration_seconds(),
    );
    match hotword_tag(app, task, ink) {
        None => timing,
        Some(tag) => div()
            .flex()
            .items_center()
            .gap(px(space::S2))
            .min_w_0()
            .child(div().min_w_0().overflow_hidden().child(timing))
            .child(tag)
            .into_any_element(),
    }
}

fn hotword_tag(app: &OneAsrApp, task: &Task, ink: &Ink) -> Option<AnyElement> {
    let group = app.hotword_store().group(task.hotword_group.as_deref()?)?;
    let name = oneasr_core::hotword::display_name(group, oneasr_core::i18n::ui_lang());
    Some(
        div()
            .id(ElementId::Name(format!("hw-tag-{}", task.id).into()))
            .test_support()
            .flex_shrink_0()
            .max_w(px(120.0))
            .flex()
            .items_center()
            .gap(px(space::S1))
            .px(px(space::S1))
            .rounded(px(radius::PILL))
            .bg(ink.hover)
            .text_size(px(fs::META))
            .text_color(ink.muted)
            .aria_label(format!("{} · {name}", t(L::QUEUE_HOTWORDS)))
            .child(Icon::new(IconName::Tags).small().text_color(ink.faint))
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(name),
            )
            .into_any_element(),
    )
}

fn timing_for_row(
    status: TaskStatus,
    timing: Option<&crate::app::task::TimingDetail>,
) -> (Vec<(String, u64)>, u64) {
    if status != TaskStatus::Done {
        return (Vec::new(), 0);
    }
    match timing.filter(|t| !t.stages.is_empty()) {
        Some(timing) => (timing.stages.clone(), timing.total_ms),
        None => (Vec::new(), 0),
    }
}

fn status_text(task: &Task, app: &OneAsrApp) -> String {
    if task.interrupted {
        return match task.resume_hint.as_deref() {
            Some(hint) => format!("{} · {hint}", t(L::TASK_INTERRUPTED)),
            None => t(L::TASK_INTERRUPTED).to_owned(),
        };
    }
    match task.status {
        TaskStatus::Processing => match app.progress() {
            Some(label) => label.to_owned(),
            None => t(L::TASK_RUNNING).to_owned(),
        },
        _ => status_label(task.status).to_owned(),
    }
}

fn row_actions(task: &Task, cx: &mut Context<OneAsrApp>) -> impl IntoElement {
    let open_path = task.path.clone();
    let remove_id = task.id.clone();

    let locked = task.status.locks_row_actions();

    let row = div().flex().items_center().gap(px(space::S1)).child(
        btn::icon(
            ElementId::Name(format!("open-{}", task.id).into()),
            IconName::Folder,
            t(L::TASK_OPEN_DIR),
        )
        .small()
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.open_task_folder(&open_path, cx);
        })),
    );

    row.child(
        btn::danger_icon(
            ElementId::Name(format!("remove-{}", task.id).into()),
            IconName::Trash,
            t(L::TASK_REMOVE),
        )
        .small()
        .disabled(locked)
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.remove_task(&remove_id, cx);
        })),
    )
}

fn status_label(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::Pending => t(L::TASK_PENDING),
        TaskStatus::Queued => t(L::TASK_QUEUED),
        TaskStatus::Processing => t(L::TASK_RUNNING),
        TaskStatus::Done => t(L::TASK_DONE),
        TaskStatus::Error => t(L::TASK_FAILED),
    }
}

fn processing_equalizer(
    slot_key: &str,
    id: &str,
    ink: &Ink,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    // equalizer_phase 在 reduce_motion 下返回 None 且不请求动画帧，柱高取中性 0.5。
    let phase = motion::equalizer_phase(("row-eq", format!("{slot_key}:{id}")), window, cx);
    let mut bars = div()
        .relative()
        .w(px(18.0))
        .h(px(16.0))
        .flex()
        .items_end()
        .justify_center()
        .gap(px(3.0));
    for (ix, offset) in [0.0_f32, 1.0 / 3.0, 2.0 / 3.0].into_iter().enumerate() {
        bars = bars.child(
            div()
                .id(ElementId::Name(
                    format!("row-eq-{slot_key}-{id}-{ix}").into(),
                ))
                .test_support()
                .w(px(2.5))
                .rounded(px(2.0))
                .bg(ink.accent)
                .h(px(5.0 + 9.0 * motion::equalizer_bar_wave(phase, offset))),
        );
    }
    bars.into_any_element()
}

fn status_tag(
    task: &Task,
    status: &str,
    slot_key: &str,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let state = task.status;
    let (dot, color) = match state {
        TaskStatus::Done => (ink.success, ink.success),
        TaskStatus::Error => (ink.danger, ink.danger),
        TaskStatus::Processing => (ink.accent, ink.accent_fg),
        TaskStatus::Queued => (ink.faint, ink.muted),
        TaskStatus::Pending => (ink.faint, ink.muted),
    };
    let failure = failure_message(task);

    let mut label = div()
        .min_w_0()
        .overflow_hidden()
        .text_ellipsis()
        .text_size(px(fs::META))
        .font_weight(FontWeight(500.0))
        .font_features(crate::design::tabular())
        .text_color(color)
        .whitespace_nowrap()
        .child(status.to_owned());
    if failure.is_some() {
        label = label
            .underline()
            .text_decoration_1()
            .text_decoration_color(ink.danger)
            .hover(|style| style.text_color(ink.fg));
    }

    // 均衡器放在状态文字前的固定槽位（Processing 圆点位）：不占行首选择框，
    // 鼠标悬停行切换复选框时它始终原位保留。
    let leading: AnyElement = if state == TaskStatus::Processing {
        div()
            .id(ElementId::Name(
                format!("queue-eq-{slot_key}-{}", task.id).into(),
            ))
            .test_support()
            .w(px(18.0))
            .h(px(16.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .child(processing_equalizer(slot_key, &task.id, &ink, window, cx))
            .into_any_element()
    } else {
        div()
            .flex_shrink_0()
            .size(px(6.0))
            .rounded_full()
            .bg(dot)
            .into_any_element()
    };
    let content = div()
        .min_w_0()
        .max_w_full()
        .flex()
        .items_center()
        .gap(px(space::S1))
        .overflow_hidden()
        .child(leading)
        .child(label)
        .into_any_element();

    let Some(message) = failure else {
        return content;
    };

    let message = message.to_owned();
    let err_id = task.id.clone();
    HoverCard::new(ElementId::Name(format!("err-{}", task.id).into()))
        .anchor(Anchor::TopLeft)
        .open_delay(motion::DELAY_HOVER_OPEN)
        .close_delay(motion::DELAY_HOVER_CLOSE)
        .trigger(content)
        .content(move |_, window, cx| {
            let p = motion::enter_progress(
                ("queue-err-in", err_id.clone()),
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
                        .child(message.to_owned()),
                )
                .opacity(p)
        })
        .into_any_element()
}

#[derive(Clone, Copy)]
enum StartButtonPlace {
    Row,
    Detail,
}

impl StartButtonPlace {
    fn key(self) -> &'static str {
        match self {
            StartButtonPlace::Row => "row",
            StartButtonPlace::Detail => "detail",
        }
    }
}
fn hit_height(place: StartButtonPlace) -> f32 {
    match place {
        StartButtonPlace::Row => 32.0,
        StartButtonPlace::Detail => size::CONTROL_ROW,
    }
}

fn run_button(
    task: &Task,
    start: &StartAction,
    place: StartButtonPlace,
    cx: &mut Context<OneAsrApp>,
) -> impl IntoElement {
    let id = task.id.clone();
    let place_key = place.key();
    let aligning = task.transcript.is_some();
    match task.status {
        TaskStatus::Processing | TaskStatus::Queued => {
            let label = if aligning {
                t(L::TASK_STOP_ALIGN)
            } else {
                t(L::TASK_STOP)
            };
            btn::icon(
                ElementId::Name(format!("stop-{place_key}-{}", task.id).into()),
                Icon::default().data(btn::STOP_GLYPH),
                label,
            )
            .small()
            .h(px(hit_height(place)))
            .w(px(hit_height(place)))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.stop_task(&id, cx);
            }))
            .into_any_element()
        }
        _ => btn::icon(
            ElementId::Name(format!("run-{place_key}-{}", task.id).into()),
            start.icon,
            start.verb,
        )
        .small()
        .h(px(hit_height(place)))
        .w(px(hit_height(place)))
        .disabled(start.blocked)
        .tooltip(start.why.clone())
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.start_task(&id, cx);
        }))
        .into_any_element(),
    }
}

fn language_chip(
    app: &OneAsrApp,
    task: &Task,
    compact: bool,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> impl IntoElement {
    let ink = ink(cx);
    let ui = app.ui_lang();
    let avail = if task.has_script() {
        app.settings().available_languages_for_transcript()
    } else {
        app.settings().available_languages()
    };
    let supported = avail.contains(&task.language);
    let locked = task.status.locks_row_actions();
    let id = task.id.clone();
    let lang_display = i18n::source_language_label(&task.language, ui);
    let tip = if supported {
        i18n::queue_language(&lang_display, ui)
    } else {
        i18n::queue_language_unsupported(&lang_display, ui)
    };

    let mut trigger = btn::secondary(ElementId::Name(format!("lang-{}", task.id).into()))
        .small()
        .compact()
        .h(px(size::CONTROL_ROW))
        .icon(if supported {
            IconName::Languages
        } else {
            IconName::TriangleAlert
        })
        .w(px(if compact {
            LANG_CHIP_W_COMPACT
        } else {
            LANG_CHIP_W
        }))
        .label(i18n::source_language_short(&task.language, ui))
        .accessibility_label(tip.clone())
        .tooltip(tip)
        .disabled(locked);
    if !supported {
        trigger = trigger
            .border_color(ink.warn)
            .bg(ink.warn_soft)
            .text_color(ink.warn);
    }
    let trigger = crate::ui::dropdown_button(&ink, trigger);

    let key = format!("queue-{}", task.id);
    let apply_id = id.clone();
    let footer = crate::ui::lang_picker::LangPickerFooter {
        label: t(L::TASK_LANGUAGE_ALL),
        on_click: Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.apply_language_to_all(&apply_id, cx);
            this.close_lang_picker(cx);
        })),
    };
    crate::ui::lang_picker::language_popover(
        app,
        crate::ui::lang_picker::LangPickerSpec {
            key,
            avail,
            current: &task.language,
            locked,
            footer: Some(footer),
        },
        trigger,
        move |this, lang, cx| {
            if let Some((active_key, _)) = this.lang_picker.as_ref()
                && let Some(task_id) = active_key.strip_prefix("queue-").map(str::to_owned)
            {
                this.set_language(&task_id, lang, cx);
            }
        },
        window,
        cx,
    )
}

struct QueueAreaMenu {
    start_disabled: bool,
    select_all_disabled: bool,
    clear_armed: bool,
    add: MenuHandler,
    start: MenuHandler,
    select_all: MenuHandler,
    clear: MenuHandler,
}

fn queue_area_menu(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> Rc<QueueAreaMenu> {
    let indices = app.queue_view_indices(TaskPageKind::Auto);
    let no_pending = match queue_primary(indices.iter().map(|&ix| app.tasks()[ix].status)) {
        QueuePrimary::Stop => true,
        QueuePrimary::Start { enabled } => !enabled,
    };
    let start = Rc::new(cx.listener(|this, _: &ClickEvent, _, cx| this.start_all(cx)));
    let add = Rc::new(cx.listener(|this, _: &ClickEvent, _, cx| this.pick_files(cx)));
    let select_all = Rc::new(cx.listener(|this, _: &ClickEvent, _, cx| {
        this.select_all_on_page(TaskPageKind::Auto, cx);
    }));
    let clear = Rc::new(cx.listener(|this, _: &ClickEvent, _, cx| this.clear_all(cx)));
    let pending_tasks = indices.iter().map(|&ix| &app.tasks()[ix]);
    Rc::new(QueueAreaMenu {
        start_disabled: no_pending || first_pending_blocker(app, pending_tasks).is_some(),
        select_all_disabled: indices.is_empty() || app.all_selected_for(TaskPageKind::Auto),
        clear_armed: app.clear_armed_for(TaskPageKind::Auto),
        add,
        start,
        select_all,
        clear,
    })
}

fn queue_area_menu_items(spec: &Rc<QueueAreaMenu>, menu: OneAsrMenu) -> OneAsrMenu {
    let add = spec.add.clone();
    let start = spec.start.clone();
    let select_all = spec.select_all.clone();
    let clear = spec.clear.clone();
    let start_disabled = spec.start_disabled;
    let select_all_disabled = spec.select_all_disabled;
    menu.item(
        OneAsrMenuItem::new(t(L::QUEUE_ADD_MEDIA))
            .icon(IconName::Plus)
            .shortcut_chord(primary_chord("o", false))
            .on_click(move |e, w, cx| (*add)(e, w, cx)),
    )
    .item(
        OneAsrMenuItem::new(t(L::QUEUE_START_ALL))
            .icon(IconName::Play)
            .shortcut_chord(primary_chord("a", true))
            .disabled(start_disabled)
            .on_click(move |e, w, cx| (*start)(e, w, cx)),
    )
    .item(
        OneAsrMenuItem::new(t(L::QUEUE_SELECT_ALL))
            .icon(IconName::Check)
            .shortcut_chord(primary_chord("a", false))
            .disabled(select_all_disabled)
            .on_click(move |e, w, cx| (*select_all)(e, w, cx)),
    )
    .item(OneAsrMenuItem::separator())
    .item(
        OneAsrMenuItem::new(if spec.clear_armed {
            t(L::QUEUE_CLEAR_CONFIRM)
        } else {
            t(L::QUEUE_CLEAR)
        })
        .icon(IconName::Trash)
        .danger()
        .on_click(move |e, w, cx| (*clear)(e, w, cx)),
    )
}

struct BatchRowMenuSpec {
    count: usize,
    start_disabled: bool,
    has_active: bool,
    remove_disabled: bool,
    start: MenuHandler,
    stop: MenuHandler,
    remove: MenuHandler,
    languages: Vec<(String, MenuHandler)>,
    hotwords: Option<Rc<RowHotwords>>,
}

fn batch_row_menu_spec(
    app: &OneAsrApp,
    page: TaskPageKind,
    cx: &mut Context<OneAsrApp>,
) -> Rc<BatchRowMenuSpec> {
    let tasks = selected_tasks_for(app, page);
    let count = tasks.len();
    let has_startable = tasks
        .iter()
        .any(|t| !matches!(t.status, TaskStatus::Processing | TaskStatus::Queued));
    let has_active = tasks
        .iter()
        .any(|t| matches!(t.status, TaskStatus::Processing | TaskStatus::Queued));
    let removable = tasks.iter().any(|t| !t.status.locks_row_actions());
    let avail = app.settings().available_languages();
    let ui = app.ui_lang();
    let mut lang_ids: Vec<&'static str> =
        Vec::with_capacity(avail.ids.len() + usize::from(avail.supports_auto));
    if avail.supports_auto {
        lang_ids.push(oneasr_core::lang::LANG_AUTO);
    }
    lang_ids.extend(avail.ids);
    let languages = lang_ids
        .into_iter()
        .map(|lang_id| {
            let label = i18n::source_language_label(lang_id, ui);
            let handler: MenuHandler = Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.set_language_for_selected(page, lang_id, cx);
            }));
            (label, handler)
        })
        .collect();

    Rc::new(BatchRowMenuSpec {
        count,
        start_disabled: !has_startable || first_start_blocker(app, tasks.iter().copied()).is_some(),
        has_active,
        remove_disabled: !removable,
        start: Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.start_selected_on_page(page, cx);
        })),
        stop: Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.stop_selected_on_page(page, cx);
        })),
        remove: Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.remove_selected_on_page(page, cx);
        })),
        languages,
        hotwords: batch_hotword_options(app, cx),
    })
}

fn batch_menu_items(
    spec: &Rc<BatchRowMenuSpec>,
    menu: OneAsrMenu,
    window: &mut Window,
    cx: &mut App,
) -> OneAsrMenu {
    let lang = oneasr_core::i18n::ui_lang();
    let start = spec.start.clone();
    let mut menu = menu.item(
        OneAsrMenuItem::new(i18n::start_selected_in(lang, spec.count))
            .icon(IconName::Play)
            .disabled(spec.start_disabled)
            .on_click(move |e, w, cx| (*start)(e, w, cx)),
    );
    if spec.has_active {
        let stop = spec.stop.clone();
        menu = menu.item(
            OneAsrMenuItem::new(i18n::stop_selected_in(lang, spec.count))
                .icon(Icon::default().data(btn::STOP_GLYPH))
                .on_click(move |e, w, cx| (*stop)(e, w, cx)),
        );
    }
    let languages = spec.languages.clone();
    let lang_disabled = spec.remove_disabled;
    menu = menu.submenu_with_icon(
        Some(IconName::Languages.into()),
        t(L::QUEUE_LANG),
        window,
        cx,
        move |sub, _, _| {
            let mut sub = sub.max_h(px(280.0)).min_w(px(196.0));
            for (label, handler) in &languages {
                let handler = handler.clone();
                sub = sub.item(
                    OneAsrMenuItem::new(label.clone())
                        .disabled(lang_disabled)
                        .on_click(move |e, w, cx| (*handler)(e, w, cx)),
                );
            }
            sub
        },
    );
    if let Some(hotwords) = spec.hotwords.clone() {
        menu = menu.submenu_with_icon(
            Some(IconName::Tags.into()),
            t(L::QUEUE_HOTWORDS),
            window,
            cx,
            move |sub, _, _| hotword_menu_items(&hotwords, sub),
        );
    }
    let remove = spec.remove.clone();
    menu.item(OneAsrMenuItem::separator())
        .item(batch_remove_item(
            i18n::remove_selected_in(lang, spec.count),
            spec,
            remove,
        ))
}

fn batch_remove_item(
    label: String,
    spec: &Rc<BatchRowMenuSpec>,
    remove: MenuHandler,
) -> OneAsrMenuItem {
    // 批量菜单只在选中 ≥2 行时出现；main.rs 的 Delete 此时同样走 remove_selected_on_page，
    // 语义完全一致才挂 shortcut_chord（Enter 在多选全忙时会变成「停止」，不挂）。
    OneAsrMenuItem::new(label)
        .icon(IconName::Trash)
        .danger()
        .disabled(spec.remove_disabled)
        .shortcut_chord(crate::keymap::KeyChord {
            key: "delete".to_owned(),
            ..Default::default()
        })
        .on_click(move |e, w, cx| (*remove)(e, w, cx))
}

fn primary_chord(key: &str, shift: bool) -> crate::keymap::KeyChord {
    crate::keymap::KeyChord {
        cmd: true,
        shift,
        key: key.to_owned(),
        ..Default::default()
    }
}

struct RowMenuSpec {
    start: Option<RowMenuItem>,
    hotwords: Option<Rc<RowHotwords>>,
    copy_error: Option<RowMenuItem>,
    recheck: Option<RowMenuItem>,
    open: MenuHandler,
    open_output: Option<MenuHandler>,
    remove: RowMenuItem,
}

struct RowMenuItem {
    label: String,
    icon: IconName,
    disabled: bool,
    handler: MenuHandler,
}

struct RowHotwords {
    disabled: bool,
    none_checked: bool,
    entries: Vec<(String, bool, MenuHandler)>,
    clear: MenuHandler,
}

fn row_menu_spec(
    app: &OneAsrApp,
    task: &Task,
    start: &StartAction,
    cx: &mut Context<OneAsrApp>,
) -> Rc<RowMenuSpec> {
    let locked = task.status.locks_row_actions();

    let start_item = (!locked && task.status != TaskStatus::Queued).then(|| RowMenuItem {
        label: start.verb.to_owned(),
        icon: start.icon,
        disabled: start.blocked,
        handler: Rc::new(cx.listener({
            let id = task.id.clone();
            move |this, _: &ClickEvent, _, cx| this.start_task(&id, cx)
        })),
    });

    let open_path = task.path.clone();
    let open: MenuHandler = Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
        this.open_task_folder(&open_path, cx);
    }));

    let open_output = (task.status == TaskStatus::Done)
        .then(|| task.output_file.clone())
        .flatten()
        .map(|path| {
            Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.open_task_folder(&path, cx);
            })) as MenuHandler
        });

    let copy_error = failure_message(task).map(|message| RowMenuItem {
        label: t(L::COPY_ERROR).to_owned(),
        icon: IconName::Clipboard,
        disabled: false,
        handler: Rc::new(cx.listener({
            let message = message.to_owned();
            move |this, _: &ClickEvent, _, cx| this.copy_error(&message, cx)
        })),
    });

    let remove_id = task.id.clone();
    let remove = RowMenuItem {
        label: t(L::TASK_REMOVE).to_owned(),
        icon: IconName::Trash,
        disabled: locked,
        handler: Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.remove_task(&remove_id, cx);
        })),
    };

    let recheck_id = task.id.clone();
    let recheck = task
        .source_availability
        .is_unavailable()
        .then(|| RowMenuItem {
            label: t(L::SOURCE_RECHECK).to_owned(),
            icon: IconName::RefreshCw,
            disabled: false,
            handler: Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.recheck_source(&recheck_id, cx);
            })) as MenuHandler,
        });

    Rc::new(RowMenuSpec {
        start: start_item,
        hotwords: row_hotwords(app, task, locked, cx),
        copy_error,
        recheck,
        open,
        open_output,
        remove,
    })
}

fn row_hotwords(
    app: &OneAsrApp,
    task: &Task,
    locked: bool,
    cx: &mut Context<OneAsrApp>,
) -> Option<Rc<RowHotwords>> {
    let asr = app.settings().selected_asr_id();
    if !asr.supports_hotwords(&task.language) {
        return None;
    }
    let lang = oneasr_core::i18n::ui_lang();
    let current = task.hotword_group.clone();
    let options = app
        .hotword_store()
        .menu_options_for_model(asr, &task.language, lang);
    let id = task.id.clone();
    let entries: Vec<(String, bool, MenuHandler)> = options
        .into_iter()
        .map(|(group_id, name)| {
            let checked = current.as_deref() == Some(group_id.as_str());
            let task_id = id.clone();
            let pick: MenuHandler = Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.set_hotword_group(&task_id, Some(group_id.clone()), cx);
            }));
            (name, checked, pick)
        })
        .collect();
    let clear_id = task.id.clone();
    let clear: MenuHandler = Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
        this.set_hotword_group(&clear_id, None, cx);
    }));
    Some(Rc::new(RowHotwords {
        disabled: locked,
        none_checked: current.is_none(),
        entries,
        clear,
    }))
}

/// 热词菜单项（无热词 + 各组）：行菜单子菜单与详情面板下拉共用一份构建。
fn hotword_menu_items(hotwords: &Rc<RowHotwords>, menu: OneAsrMenu) -> OneAsrMenu {
    let mut menu = menu.item(
        OneAsrMenuItem::new(t(L::HW_CHIP_NONE))
            .checked(hotwords.none_checked)
            .disabled(hotwords.disabled)
            .on_click({
                let clear = hotwords.clear.clone();
                move |e, w, cx| (*clear)(e, w, cx)
            }),
    );
    for (name, checked, pick) in &hotwords.entries {
        menu = menu.item(
            OneAsrMenuItem::new(name.clone())
                .checked(*checked)
                .disabled(hotwords.disabled)
                .on_click({
                    let pick = pick.clone();
                    move |e, w, cx| (*pick)(e, w, cx)
                }),
        );
    }
    menu
}

fn row_menu_items(
    spec: &Rc<RowMenuSpec>,
    include_start: bool,
    menu: OneAsrMenu,
    window: &mut Window,
    cx: &mut App,
) -> OneAsrMenu {
    let mut menu = menu;
    // 「…」菜单只收行上没常驻的项：开始已是行上的播放钮，不重复；
    // 右键菜单保留完整清单（含开始项）。
    if include_start && let Some(start) = &spec.start {
        let handler = start.handler.clone();
        menu = menu.item(
            OneAsrMenuItem::new(start.label.clone())
                .icon(start.icon)
                .disabled(start.disabled)
                .on_click(move |e, w, cx| (*handler)(e, w, cx)),
        );
    }

    if let Some(hotwords) = spec.hotwords.clone() {
        menu = menu.submenu_with_icon(
            Some(IconName::Tags.into()),
            t(L::QUEUE_HOTWORDS),
            window,
            cx,
            move |sub, _, _| hotword_menu_items(&hotwords, sub),
        );
    }

    if let Some(copy_error) = &spec.copy_error {
        let handler = copy_error.handler.clone();
        menu = menu.item(
            OneAsrMenuItem::new(copy_error.label.clone())
                .icon(IconName::Clipboard)
                .disabled(copy_error.disabled)
                .on_click(move |e, w, cx| (*handler)(e, w, cx)),
        );
    }

    if let Some(recheck) = &spec.recheck {
        let handler = recheck.handler.clone();
        menu = menu.item(
            OneAsrMenuItem::new(recheck.label.clone())
                .icon(IconName::RefreshCw)
                .disabled(recheck.disabled)
                .on_click(move |e, w, cx| (*handler)(e, w, cx)),
        );
    }

    let open = spec.open.clone();
    menu = menu.item(
        OneAsrMenuItem::new(t(L::TASK_OPEN_DIR))
            .icon(IconName::Folder)
            .on_click(move |e, w, cx| (*open)(e, w, cx)),
    );

    if let Some(open_output) = spec.open_output.clone() {
        menu = menu.item(
            OneAsrMenuItem::new(t(L::TASK_OPEN_OUTPUT_DIR))
                .icon(IconName::FolderOpen)
                .on_click(move |e, w, cx| (*open_output)(e, w, cx)),
        );
    }

    menu = menu.item(OneAsrMenuItem::separator());

    let remove = spec.remove.handler.clone();
    menu.item(
        OneAsrMenuItem::new(spec.remove.label.clone())
            .icon(IconName::Trash)
            .danger()
            .disabled(spec.remove.disabled)
            .on_click(move |e, w, cx| (*remove)(e, w, cx)),
    )
}

fn more_menu(task: &Task, spec: &Rc<RowMenuSpec>) -> impl IntoElement {
    let label = t(L::TASK_MORE);
    let spec = spec.clone();
    btn::icon(
        ElementId::Name(format!("more-{}", task.id).into()),
        IconName::Ellipsis,
        label,
    )
    .small()
    .h(px(32.0))
    .w(px(32.0))
    .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, window, cx| {
        row_menu_items(&spec, false, menu, window, cx)
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum QueuePrimary {
    Stop,
    Start { enabled: bool },
}

fn first_start_blocker<'a>(
    app: &OneAsrApp,
    tasks: impl IntoIterator<Item = &'a Task>,
) -> Option<String> {
    let mut memo = BlockerMemo::new();
    tasks
        .into_iter()
        .filter(|t| {
            !matches!(t.status, TaskStatus::Processing | TaskStatus::Queued) && !t.needs_script()
        })
        .find_map(|t| blocker_for_memo(app, t, &mut memo))
}

fn first_pending_blocker<'a>(
    app: &OneAsrApp,
    tasks: impl IntoIterator<Item = &'a Task>,
) -> Option<String> {
    let mut memo = BlockerMemo::new();
    tasks
        .into_iter()
        .filter(|t| t.status == TaskStatus::Pending && !t.needs_script())
        .find_map(|t| blocker_for_memo(app, t, &mut memo))
}

pub(crate) fn queue_primary(statuses: impl IntoIterator<Item = TaskStatus>) -> QueuePrimary {
    let mut pending = false;
    let mut active = false;
    for status in statuses {
        match status {
            TaskStatus::Pending => pending = true,
            TaskStatus::Queued | TaskStatus::Processing => active = true,
            TaskStatus::Done | TaskStatus::Error => {}
        }
    }
    if active {
        QueuePrimary::Stop
    } else {
        QueuePrimary::Start { enabled: pending }
    }
}

pub fn actions(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    // 头部批量动作按页收口：自动页的开始 / 清空只作用于自动任务。
    let auto_statuses: Vec<TaskStatus> = app
        .queue_view_indices(TaskPageKind::Auto)
        .into_iter()
        .map(|ix| app.tasks()[ix].status)
        .collect();
    let has_tasks = !auto_statuses.is_empty();
    let header_owns = crate::ui::policy::queue_primaries(
        auto_statuses.len(),
        app.selected_count_for(TaskPageKind::Auto),
    )
    .header_start;

    let primary = match queue_primary(auto_statuses.iter().copied()) {
        QueuePrimary::Stop => btn::secondary("stop-all")
            .icon(Icon::default().data(btn::STOP_GLYPH))
            .label(t(L::QUEUE_STOP_ALL))
            .min_w(px(104.0))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.stop_all(cx))),
        QueuePrimary::Start { enabled } => {
            let pending_tasks = app
                .queue_view_indices(TaskPageKind::Auto)
                .into_iter()
                .map(|ix| &app.tasks()[ix]);
            let blocked = first_pending_blocker(app, pending_tasks);
            let mut button = btn::commit("start-all", header_owns)
                .icon(IconName::Play)
                .label(t(L::QUEUE_START_ALL))
                .min_w(px(104.0))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.start_all(cx)));
            let start_key = crate::i18n::shortcut("{mod}Shift+A");
            button = match blocked {
                Some(reason) => {
                    let short = i18n::short_reason_in(app.ui_lang(), &reason);
                    button
                        .disabled(true)
                        .tooltip(format!("{short} ({start_key})"))
                }
                None if enabled => {
                    button.tooltip(format!("{} ({start_key})", t(L::QUEUE_START_ALL)))
                }
                None => {
                    let why = if has_tasks {
                        t(L::WHY_NO_PENDING)
                    } else {
                        t(L::WHY_QUEUE_EMPTY)
                    };
                    button
                        .disabled(true)
                        .tooltip(format!("{why} ({start_key})"))
                }
            };
            button
        }
    };

    div()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .child({
            let armed = app.clear_armed_for(TaskPageKind::Auto);
            (if armed && has_tasks {
                btn::danger("clear-all")
            } else {
                btn::danger_ghost("clear-all")
            })
            .icon(IconName::Trash)
            .label(if armed {
                t(L::QUEUE_CLEAR_CONFIRM)
            } else {
                t(L::QUEUE_CLEAR)
            })
            .min_w(px(88.0))
            .disabled(!has_tasks)
            .tooltip(if armed {
                t(L::QUEUE_CLEAR_CONFIRM)
            } else if has_tasks {
                t(L::QUEUE_CLEAR)
            } else {
                t(L::WHY_QUEUE_EMPTY)
            })
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.clear_all(cx)))
        })
        .child({
            let add = btn::secondary("add-media")
                .icon(IconName::Plus)
                .label(t(L::QUEUE_ADD))
                .tooltip(format!(
                    "{} ({})",
                    t(L::QUEUE_ADD),
                    crate::i18n::shortcut("{mod}O")
                ))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.pick_files(cx)));

            if has_tasks {
                add.secondary()
            } else {
                add.ghost()
            }
        })
        .child(primary)
        .into_any_element()
}

#[cfg(test)]
mod tests {

    #[test]
    fn done_uses_rerun_icon_and_label_while_retry_and_resume_keep_theirs() {
        use super::start_verb;
        use crate::app::task::{Task, TaskPageKind, TaskStatus};
        use gpui_kit::assets::IconName;
        use oneasr_core::i18n::UiLang;
        use std::path::PathBuf;

        let mut task = Task::from_path(PathBuf::from("clip.wav"), "zh");
        task.status = TaskStatus::Done;

        let zh_auto = start_verb(&task, TaskPageKind::Auto, UiLang::Zh);
        assert_eq!(zh_auto.icon, IconName::RotateCw);
        assert_eq!(zh_auto.label, "重新转写");
        assert_eq!(
            start_verb(&task, TaskPageKind::Auto, UiLang::En),
            super::StartVerb {
                label: "Retranscribe",
                icon: IconName::RotateCw
            },
        );
        assert_eq!(
            start_verb(&task, TaskPageKind::Script, UiLang::Zh),
            super::StartVerb {
                label: "重新匹配",
                icon: IconName::RotateCw
            },
        );
        assert_eq!(
            start_verb(&task, TaskPageKind::Script, UiLang::En),
            super::StartVerb {
                label: "Rematch",
                icon: IconName::RotateCw
            },
        );

        // 错误重试与中断续跑保留各自语义（即使中断也挂在 Error 或 Pending 上）。
        task.status = TaskStatus::Error;
        task.error = Some("boom".into());
        assert_eq!(
            start_verb(&task, TaskPageKind::Auto, UiLang::Zh),
            super::StartVerb {
                label: "重试",
                icon: IconName::Play
            },
        );
        assert_eq!(
            start_verb(&task, TaskPageKind::Auto, UiLang::En).label,
            "Retry",
        );
        task.interrupted = true;
        assert_eq!(
            start_verb(&task, TaskPageKind::Script, UiLang::Zh),
            super::StartVerb {
                label: "继续",
                icon: IconName::Play
            },
        );
        assert_eq!(
            start_verb(&task, TaskPageKind::Auto, UiLang::En).label,
            "Resume",
        );
    }

    #[test]
    fn output_file_label_marks_previous_output_only_while_rerunning() {
        use super::output_file_label;
        use crate::app::task::TaskStatus;
        use crate::i18n::L;
        use oneasr_core::i18n::UiLang;

        for status in [TaskStatus::Processing, TaskStatus::Queued] {
            assert_eq!(output_file_label(status, UiLang::Zh), "上次输出");
            assert_eq!(output_file_label(status, UiLang::En), "Previous output");
        }
        for status in [TaskStatus::Done, TaskStatus::Pending, TaskStatus::Error] {
            assert_eq!(
                output_file_label(status, UiLang::Zh),
                L::QUEUE_OUTPUT_FILE.get(UiLang::Zh)
            );
            assert_eq!(
                output_file_label(status, UiLang::En),
                L::QUEUE_OUTPUT_FILE.get(UiLang::En)
            );
        }
    }

    use super::{QueuePrimary, queue_primary, row_highlight, timing_for_row};
    use crate::app::task::TaskStatus;
    use crate::design::motion;
    use std::time::Instant;

    #[test]
    fn queue_shortcut_hints_match_static_main_rs_bindings() {
        use crate::i18n::{ShortcutPlatform, t};
        let chord_hint = |raw: &str| {
            crate::keymap::KeyChord::parse(raw)
                .expect("test chord")
                .format_for(ShortcutPlatform::current())
        };
        let noop = || -> crate::ui::MenuHandler { std::rc::Rc::new(|_, _, _| {}) };
        let area = std::rc::Rc::new(super::QueueAreaMenu {
            start_disabled: false,
            select_all_disabled: false,
            clear_armed: false,
            add: noop(),
            start: noop(),
            select_all: noop(),
            clear: noop(),
        });
        let menu = super::queue_area_menu_items(&area, crate::ui::menu::OneAsrMenu::default());
        let entries = menu.item_label_and_shortcut();
        assert_eq!(
            entries[0],
            (
                t(crate::i18n::L::QUEUE_ADD_MEDIA).to_owned(),
                Some(chord_hint("cmd-o"))
            ),
            "空白区菜单添加媒体必须标出 Ctrl/Cmd+O"
        );
        assert_eq!(
            entries[1].1,
            Some(chord_hint("cmd-shift-a")),
            "空白区菜单全部开始必须标出 Ctrl/Cmd+Shift+A"
        );
        assert_eq!(
            entries[2].1,
            Some(chord_hint("cmd-a")),
            "空白区菜单全选必须标出 Ctrl/Cmd+A"
        );
        assert_eq!(entries[3].1, None, "清空没有静态快捷键，不能挂假键位");

        let batch = std::rc::Rc::new(super::BatchRowMenuSpec {
            count: 2,
            start_disabled: false,
            has_active: false,
            remove_disabled: false,
            start: noop(),
            stop: noop(),
            remove: noop(),
            languages: Vec::new(),
            hotwords: None,
        });
        let remove_item = super::batch_remove_item("删除 2 项".to_owned(), &batch, noop());
        let menu = crate::ui::menu::OneAsrMenu::default().item(remove_item);
        let entries = menu.item_label_and_shortcut();
        assert_eq!(entries[0].1, Some(chord_hint("delete")));
    }

    #[gpui_kit::test]
    fn source_blocker_is_outside_shared_memo_cache(cx: &mut gpui_kit::TestAppContext) {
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

        let good_path = dir.0.join("same-lang-good.wav");
        std::fs::write(&good_path, b"media").unwrap();
        let mut good = crate::app::task::Task::from_path(good_path, "zh");
        good.hotword_group = Some("group".into());
        let bad_path = dir.0.join("same-lang-missing.wav");
        let mut bad = crate::app::task::Task::from_path(bad_path, "zh");
        bad.hotword_group = Some("group".into());

        for missing_first in [false, true] {
            let mut memo = super::BlockerMemo::new();
            let (good_res, bad_res) = cx.update(|cx| {
                let a = app.read(cx);
                if missing_first {
                    let b = super::blocker_for_memo(a, &bad, &mut memo);
                    let g = super::blocker_for_memo(a, &good, &mut memo);
                    (g, b)
                } else {
                    let g = super::blocker_for_memo(a, &good, &mut memo);
                    let b = super::blocker_for_memo(a, &bad, &mut memo);
                    (g, b)
                }
            });
            assert!(
                good_res.is_none(),
                "可用源文件不能被同语言缺失行连坐：{good_res:?}"
            );
            assert!(bad_res.is_some(), "缺失源文件必须被行级门禁拦下");
            assert!(
                bad_res
                    .as_deref()
                    .is_some_and(|m| m.contains("same-lang-missing.wav")),
                "拦截提示要点名缺失文件：{bad_res:?}"
            );
        }
    }

    #[test]
    fn detail_mode_key_only_tracks_panel_and_selection_mode() {
        use motion::detail_mode_key;
        let key = |count| detail_mode_key("queue-detail", count);
        assert_eq!(
            key(1),
            gpui_kit::ElementId::Name("queue-detail-single-enter".into())
        );
        assert_ne!(key(0), key(1));
        assert_ne!(key(0), key(2));
        assert_ne!(key(1), key(2));
        assert_eq!(key(2), key(5));
        assert_ne!(key(1), detail_mode_key("queue-detail-strip-body", 1));
    }

    #[test]
    fn motion_event_fade() {
        let now = Instant::now();
        let tail = motion::DUR_LAYER * 3 / 4;
        assert_eq!(
            row_highlight(
                now + tail,
                TaskStatus::Done,
                Some(now),
                Some(now - motion::DUR_LAYER)
            ),
            Some(tail)
        );
    }

    #[gpui_kit::test]
    fn motion_event_alpha(cx: &mut gpui_kit::TestAppContext) {
        cx.update(gpui_kit::init);
        cx.update(|cx| {
            let fade = |cx: &gpui_kit::App, elapsed| {
                motion::event_fade_alpha(elapsed, motion::DUR_LAYER, cx)
            };
            let alpha = fade(cx, motion::DUR_LAYER * 3 / 4).unwrap();
            assert!(alpha > 0. && alpha < 0.35, "alpha={alpha}");
            assert_eq!(fade(cx, motion::DUR_LAYER), None);
            cx.set_reduce_motion(true);
            assert_eq!(fade(cx, std::time::Duration::ZERO), None);
        });
    }

    #[test]
    fn a_finished_row_highlights_only_while_the_change_is_fresh() {
        let changed = Instant::now();
        assert!(row_highlight(changed, TaskStatus::Done, Some(changed), None).is_some());
        assert!(
            row_highlight(
                changed + motion::DUR_LAYER / 2,
                TaskStatus::Done,
                Some(changed),
                None
            )
            .is_some()
        );
        assert!(
            row_highlight(
                changed + motion::DUR_LAYER,
                TaskStatus::Done,
                Some(changed),
                None
            )
            .is_none(),
            "过期的高亮不能重播：判定不许只看元素是不是刚挂载"
        );
        assert!(
            row_highlight(
                changed + std::time::Duration::from_secs(60),
                TaskStatus::Done,
                Some(changed),
                None
            )
            .is_none()
        );
    }

    #[test]
    fn a_new_row_highlights_once_then_stops() {
        let added = Instant::now();
        assert!(row_highlight(added, TaskStatus::Pending, None, Some(added)).is_some());
        assert!(
            row_highlight(
                added + motion::DUR_LAYER,
                TaskStatus::Pending,
                None,
                Some(added)
            )
            .is_none(),
            "启动时从 index.json 恢复的行没有 added_at，本来就不闪；活下来的行也不能一直闪"
        );
        assert!(row_highlight(added, TaskStatus::Pending, None, None).is_none());
    }

    #[test]
    fn only_completion_counts_as_a_status_highlight() {
        let changed = Instant::now();
        for status in [
            TaskStatus::Pending,
            TaskStatus::Queued,
            TaskStatus::Processing,
            TaskStatus::Error,
        ] {
            assert!(
                row_highlight(changed, status, Some(changed), None).is_none(),
                "{status:?} 的变化不该播完成高亮"
            );
        }
    }

    #[test]
    fn timing_is_only_reported_for_finished_rows() {
        use crate::app::task::TimingDetail;
        let mut timing = TimingDetail::default();
        timing.push_stage("分段规划", 0);
        assert_eq!(
            timing_for_row(TaskStatus::Processing, Some(&timing))
                .0
                .len(),
            0
        );
        assert_eq!(timing_for_row(TaskStatus::Processing, Some(&timing)).1, 0);
        assert_eq!(timing_for_row(TaskStatus::Done, Some(&timing)).0.len(), 1);

        assert_eq!(timing_for_row(TaskStatus::Done, None).0.len(), 0);
    }

    #[test]
    fn queue_primary_stops_while_active_and_starts_when_idle() {
        assert_eq!(
            queue_primary([TaskStatus::Pending, TaskStatus::Queued]),
            QueuePrimary::Stop
        );
        assert_eq!(
            queue_primary([TaskStatus::Processing, TaskStatus::Pending]),
            QueuePrimary::Stop
        );
    }

    #[test]
    fn queue_primary_start_is_enabled_only_with_pending_rows() {
        assert_eq!(
            queue_primary([TaskStatus::Pending, TaskStatus::Done]),
            QueuePrimary::Start { enabled: true }
        );
        assert_eq!(
            queue_primary([TaskStatus::Done, TaskStatus::Error]),
            QueuePrimary::Start { enabled: false }
        );
        assert_eq!(queue_primary([]), QueuePrimary::Start { enabled: false });
    }
}

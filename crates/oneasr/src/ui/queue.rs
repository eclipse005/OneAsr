use gpui_kit::component::ActiveTheme as _;
use std::rc::Rc;
use std::time::Instant;

use gpui_kit::assets::IconName;
use gpui_kit::base::{Scrollbar, v_virtual_list};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::clipboard::Clipboard;
use gpui_kit::component::hover_card::HoverCard;
use gpui_kit::component::menu::{ContextMenuExt, DropdownMenu, PopupMenu, PopupMenuItem};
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
    if indices.is_empty() {
        if app.tasks().is_empty() {
            return empty_state(app, &ink, cx);
        }
        return matched_only_empty(app, &ink, cx);
    }

    // 行高表由队列状态按视图任务数缓存：渲染只借 Rc，不再每帧重建上千项。
    let item_sizes = app.queue_item_sizes_for(TaskPageKind::Auto);
    let selected_start = app
        .selected_task()
        .map(|task| StartAction::resolve(app, task));
    let area_menu = queue_area_menu(app, cx);
    let list = div()
        .id("queue-list-wrap")
        .test_support()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.clear_selection(cx)))
        .bg(ink.surface)
        .context_menu(move |menu, window, cx| queue_area_menu_items(&area_menu, menu, window, cx))
        .child(
            v_virtual_list(cx.entity(), "queue-list", item_sizes, {
                let selected_start = selected_start.clone();
                move |app, range, window, cx| {
                    let mut rows = Vec::with_capacity(range.len());
                    for view_ix in range {
                        if let Some(task) = indices.get(view_ix).and_then(|&ix| app.tasks().get(ix))
                        {
                            let start = match &selected_start {
                                Some(start) if Some(task.id.as_str()) == app.selected_id() => {
                                    start.clone()
                                }
                                _ => StartAction::resolve(app, task),
                            };
                            rows.push(
                                row(app, task, start, compact, window, cx).into_any_element(),
                            );
                        }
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
        let short = i18n::short_reason_in(app.ui_lang(), &reason);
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
            .child(div().flex_1().min_w_0().child(i18n::queue_blocked(&short)))
            .child(
                btn::ghost("queue-blocked-models")
                    .small()
                    .label(t(L::GUIDE_GO_MODELS))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.open_models(cx))),
            )
    });

    let mut list_column = div()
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
    let list_column = list_column.child(list);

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
            btn::primary("queue-empty-add")
                .icon(IconName::Plus)
                .label(t(L::QUEUE_ADD))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.pick_files(cx);
                })),
        )
        .child(
            btn::ghost("queue-empty-guide")
                .icon(IconName::Compass)
                .label(t(L::NAV_GUIDE))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.go_screen(crate::ui::Screen::Guide, window, cx);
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
                btn::primary("queue-auto-empty-add")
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
    let total = if align.skipped.is_some() { 1 } else { 2 };
    let ready = [asr.ready, align.ready]
        .iter()
        .filter(|ready| **ready)
        .count();
    if ready == total {
        return None;
    }

    Some(
        div()
            .id("queue-readiness")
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

/// 详情入场动画的身份：跟任务稳定 ID 走，不跟队列位置走——删掉前面的任务
/// 只改变序号显示，不该让同一任务的动画被当成新元素重播。
fn detail_enter_id(panel_id: &str, task_id: &str) -> ElementId {
    ElementId::Name(format!("{panel_id}-in-{task_id}").into())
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
        .gap(px(if dismissible { space::S3 } else { space::S4 }))
        .p(px(if dismissible { space::S4 } else { space::S5 }))
        .bg(ink.raised)
        // 宽屏详情是工作区右栏：不画四周框，只以左边一条 1px 细线贴着列表；
        // 窄屏详情带已由外层 border_t 分隔，这里不再画框。
        .when(!dismissible, |this| this.border_l_1())
        .border_color(ink.border)
        .overflow_y_scroll();

    let Some(task) = app.selected_task() else {
        return empty_detail_body(app, panel, ink);
    };
    let p = motion::enter_progress(
        detail_enter_id(id, &task.id),
        cx.theme().motion_tokens().duration_normal,
        window,
        cx,
    );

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
        task.size_label(),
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

    let mut panel = panel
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
                        .flex()
                        .items_center()
                        .gap(px(space::S2))
                        .child(status_tag(task, &status, cx))
                        .when(dismissible, |this| {
                            this.child(
                                btn::ghost("queue-detail-close")
                                    .xsmall()
                                    .icon(IconName::X)
                                    .accessibility_label(t(L::CLOSE))
                                    .tooltip(t(L::CLOSE))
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
        panel = panel.child(error_detail(task, message, &start, ink, cx));
    }

    panel = panel.child(crate::ui::kv_text(t(L::QUEUE_OUTPUT), formats, ink));

    if let Some(file) = output_file {
        panel = panel.child(crate::ui::kv_text(t(L::QUEUE_OUTPUT_FILE), file, ink));
    }

    if total_ms > 0 {
        panel = panel.child(crate::ui::kv_section(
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
        let label = app
            .progress()
            .unwrap_or_else(|| t(L::TASK_RUNNING).to_owned());
        let fraction = app.progress_fraction();
        let progress_label = label.clone();
        panel = panel.child(crate::ui::kv_section(
            t(L::QUEUE_PROGRESS),
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(space::S2))
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(fs::BODY))
                        .text_color(ink.fg)
                        .child(progress_label),
                )
                .children(app.remaining_estimate().map(|remaining| {
                    let text = crate::i18n::remaining(remaining);
                    div()
                        .flex_shrink_0()
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .font_features(crate::design::tabular())
                        .child(crate::ui::motion::rolling::rolling_digits(
                            "queue-detail-remaining",
                            &text,
                            window,
                            cx,
                        ))
                })),
            ink,
        ));
        let mut bar = Progress::new(format!("queue-detail-progress-{}", task.id))
            .w_full()
            .accessibility_label(label);
        bar = match fraction {
            Some(value) => bar.value(crate::design::motion::fraction_percent(value)),
            None => bar.loading(true),
        };
        panel = panel.child(bar);
    }

    // 任务切换交叉淡入：动画 id 带任务稳定 ID，换任务重播、同一任务重渲染续播（删前面的任务不重播）。
    panel
        .child(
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
                .child(row_actions(task, cx)),
        )
        .opacity(p)
        .relative()
        .top(motion::slide_offset(
            p,
            cx.theme().motion_tokens().distance_short,
            window,
        ))
        .into_any_element()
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
        Button::new(ElementId::Name(
            format!("task-detail-hotwords-{}", task.id).into(),
        ))
        .outline()
        .small()
        .compact()
        .h(px(size::CONTROL_ROW))
        .icon(IconName::Tags)
        .label(current)
        .accessibility_label(t(L::QUEUE_HOTWORDS))
        .tooltip(t(L::QUEUE_HOTWORDS))
        .disabled(hotwords.disabled),
    )
    .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, _| {
        hotword_menu_items(&hotwords, menu)
    })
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
            app.queue_summary(),
            ink,
        ))
        .into_any_element()
}

fn failure_message(task: &Task) -> Option<&str> {
    (task.status == TaskStatus::Error && !task.interrupted)
        .then_some(task.error.as_deref())
        .flatten()
}

fn start_verb(task: &Task) -> &'static str {
    if task.interrupted {
        t(L::TASK_CONTINUE)
    } else if failure_message(task).is_some() {
        t(L::QUEUE_ERROR_RETRY)
    } else if task.transcript.is_some() {
        t(L::TASK_START_ALIGN)
    } else {
        t(L::TASK_START)
    }
}

fn start_block(app: &OneAsrApp, task: &Task) -> Option<String> {
    app.start_blocker_for(task)
        .filter(|reason| i18n::is_model_reason(reason))
        .map(|reason| i18n::engine_reason(&reason).to_owned())
}

#[derive(Clone)]
struct StartAction {
    verb: &'static str,
    blocked: bool,
    why: String,
}

impl StartAction {
    fn resolve(app: &OneAsrApp, task: &Task) -> Self {
        let verb = start_verb(task);
        let blocked = start_block(app, task);
        Self {
            blocked: blocked.is_some(),
            why: blocked.unwrap_or_else(|| verb.to_owned()),
            verb,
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
                        .icon(IconName::Play)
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

fn row(
    app: &OneAsrApp,
    task: &Task,
    start: StartAction,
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
    let selected = app.selected_id() == Some(task.id.as_str());
    let bg = if selected {
        ink.accent_soft
    } else {
        ink.surface
    };
    let id = task.id.clone();
    let right_click_id = task.id.clone();
    let status = status_text(task, app);
    let menu = row_menu_spec(app, task, &start, cx);
    let context = menu.clone();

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
        .when(selected, |this| {
            this.child(
                div()
                    .absolute()
                    .inset_0()
                    .border_1()
                    .border_color(ink.accent.alpha(0.45)),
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
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            this.select(&id, cx);
        }))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                this.select(&right_click_id, cx);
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
                .child(if task.status == TaskStatus::Processing {
                    processing_equalizer(&task.id, &ink, window, cx)
                } else {
                    Icon::new(icon)
                        .small()
                        .text_color(ink.muted)
                        .into_any_element()
                }),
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
                        .w(px(status_col))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_end()
                        .gap(px(space::S1))
                        .child(status_tag(task, &status, cx)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::S2))
                        .child(language_chip(app, task, compact, window, cx))
                        .child(run_button(task, &start, StartButtonPlace::Row, cx))
                        .child(more_menu(task, &menu)),
                ),
        );

    let row = if selected {
        row
    } else {
        row.hover(|s| s.bg(ink.hover))
    };
    row.context_menu(move |menu, window, cx| row_menu_items(&context, true, menu, window, cx))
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
    let facts = format!("{} · {}", task.size_label(), task.duration.label());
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
        btn::ghost(ElementId::Name(format!("open-{}", task.id).into()))
            .small()
            .icon(IconName::Folder)
            .accessibility_label(t(L::TASK_OPEN_DIR))
            .tooltip(t(L::TASK_OPEN_DIR))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.open_task_folder(&open_path, cx);
            })),
    );

    row.child(
        btn::ghost(ElementId::Name(format!("remove-{}", task.id).into()))
            .small()
            .icon(IconName::Trash)
            .accessibility_label(t(L::TASK_REMOVE))
            .tooltip(t(L::TASK_REMOVE))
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

fn processing_equalizer(id: &str, ink: &Ink, window: &mut Window, cx: &mut App) -> AnyElement {
    let phase = motion::equalizer_phase(("row-eq", id.to_owned()), window, cx);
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
                .id(ElementId::Name(format!("row-eq-{id}-{ix}").into()))
                .w(px(2.5))
                .rounded(px(2.0))
                .bg(ink.accent)
                .h(px(5.0 + 9.0 * motion::equalizer_bar_wave(phase, offset))),
        );
    }
    bars.into_any_element()
}

fn status_tag(task: &Task, status: &str, cx: &mut Context<OneAsrApp>) -> AnyElement {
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

    let dot_el = div().size(px(6.0)).rounded_full().bg(dot);
    let content = div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(px(space::S1))
        .overflow_hidden()
        .child(dot_el)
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
            btn::ghost(ElementId::Name(
                format!("stop-{place_key}-{}", task.id).into(),
            ))
            .small()
            .h(px(hit_height(place)))
            .w(px(hit_height(place)))
            .icon(Icon::default().data(btn::STOP_GLYPH))
            .accessibility_label(label)
            .tooltip(label)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.stop_task(&id, cx);
            }))
            .into_any_element()
        }
        _ => btn::ghost(ElementId::Name(
            format!("run-{place_key}-{}", task.id).into(),
        ))
        .small()
        .h(px(hit_height(place)))
        .w(px(hit_height(place)))
        .icon(IconName::Play)
        .accessibility_label(start.verb)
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

    let mut trigger = Button::new(ElementId::Name(format!("lang-{}", task.id).into()))
        .outline()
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
    clear_armed: bool,
    add: MenuHandler,
    start: MenuHandler,
    clear: MenuHandler,
}

fn queue_area_menu(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> Rc<QueueAreaMenu> {
    let no_pending = match queue_primary(
        app.queue_view_indices(TaskPageKind::Auto)
            .into_iter()
            .map(|ix| app.tasks()[ix].status),
    ) {
        QueuePrimary::Stop => true,
        QueuePrimary::Start { enabled } => !enabled,
    };
    let start = Rc::new(cx.listener(|this, _: &ClickEvent, _, cx| this.start_all(cx)));
    let add = Rc::new(cx.listener(|this, _: &ClickEvent, _, cx| this.pick_files(cx)));
    let clear = Rc::new(cx.listener(|this, _: &ClickEvent, _, cx| this.clear_all(cx)));
    Rc::new(QueueAreaMenu {
        start_disabled: no_pending || app.start_blocker().is_some(),
        clear_armed: app.clear_armed_for(TaskPageKind::Auto),
        add,
        start,
        clear,
    })
}

fn queue_area_menu_items(
    spec: &Rc<QueueAreaMenu>,
    menu: PopupMenu,
    _window: &mut Window,
    _cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let add = spec.add.clone();
    let start = spec.start.clone();
    let clear = spec.clear.clone();
    let start_disabled = spec.start_disabled;
    menu.item(
        PopupMenuItem::new(t(L::QUEUE_ADD_MEDIA))
            .icon(IconName::Plus)
            .on_click(move |e, w, cx| (*add)(e, w, cx)),
    )
    .item(
        PopupMenuItem::new(t(L::QUEUE_START_ALL))
            .icon(IconName::Play)
            .disabled(start_disabled)
            .on_click(move |e, w, cx| (*start)(e, w, cx)),
    )
    .item(PopupMenuItem::separator())
    .item(
        PopupMenuItem::new(if spec.clear_armed {
            t(L::QUEUE_CLEAR_CONFIRM)
        } else {
            t(L::QUEUE_CLEAR)
        })
        .icon(IconName::Trash)
        .danger()
        .on_click(move |e, w, cx| (*clear)(e, w, cx)),
    )
}

struct RowMenuSpec {
    start: Option<RowMenuItem>,
    hotwords: Option<Rc<RowHotwords>>,
    copy_error: Option<RowMenuItem>,
    open: MenuHandler,
    open_output: Option<MenuHandler>,
    remove: RowMenuItem,
}

struct RowMenuItem {
    label: String,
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
        disabled: false,
        handler: Rc::new(cx.listener({
            let message = message.to_owned();
            move |this, _: &ClickEvent, _, cx| this.copy_error(&message, cx)
        })),
    });

    let remove_id = task.id.clone();
    let remove = RowMenuItem {
        label: t(L::TASK_REMOVE).to_owned(),
        disabled: locked,
        handler: Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.remove_task(&remove_id, cx);
        })),
    };

    Rc::new(RowMenuSpec {
        start: start_item,
        hotwords: row_hotwords(app, task, locked, cx),
        copy_error,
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
fn hotword_menu_items(hotwords: &Rc<RowHotwords>, menu: PopupMenu) -> PopupMenu {
    let mut menu = menu.item(
        PopupMenuItem::new(t(L::HW_CHIP_NONE))
            .checked(hotwords.none_checked)
            .disabled(hotwords.disabled)
            .on_click({
                let clear = hotwords.clear.clone();
                move |e, w, cx| (*clear)(e, w, cx)
            }),
    );
    for (name, checked, pick) in &hotwords.entries {
        menu = menu.item(
            PopupMenuItem::new(name.clone())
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
    menu: PopupMenu,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let mut menu = menu;
    // 「…」菜单只收行上没常驻的项：开始已是行上的播放钮，不重复；
    // 右键菜单保留完整清单（含开始项）。
    if include_start && let Some(start) = &spec.start {
        let handler = start.handler.clone();
        menu = menu.item(
            PopupMenuItem::new(start.label.clone())
                .icon(IconName::Play)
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
            PopupMenuItem::new(copy_error.label.clone())
                .icon(IconName::Clipboard)
                .disabled(copy_error.disabled)
                .on_click(move |e, w, cx| (*handler)(e, w, cx)),
        );
    }

    let open = spec.open.clone();
    menu = menu.item(
        PopupMenuItem::new(t(L::TASK_OPEN_DIR))
            .icon(IconName::Folder)
            .on_click(move |e, w, cx| (*open)(e, w, cx)),
    );

    if let Some(open_output) = spec.open_output.clone() {
        menu = menu.item(
            PopupMenuItem::new(t(L::TASK_OPEN_OUTPUT_DIR))
                .icon(IconName::FolderOpen)
                .on_click(move |e, w, cx| (*open_output)(e, w, cx)),
        );
    }

    menu = menu.item(PopupMenuItem::separator());

    let remove = spec.remove.handler.clone();
    menu.item(
        PopupMenuItem::new(spec.remove.label.clone())
            .icon(IconName::Trash)
            .danger()
            .disabled(spec.remove.disabled)
            .on_click(move |e, w, cx| (*remove)(e, w, cx)),
    )
}

fn more_menu(task: &Task, spec: &Rc<RowMenuSpec>) -> impl IntoElement {
    let label = t(L::TASK_MORE);
    let spec = spec.clone();
    btn::ghost(ElementId::Name(format!("more-{}", task.id).into()))
        .small()
        .h(px(32.0))
        .w(px(32.0))
        .icon(IconName::Ellipsis)
        .accessibility_label(label)
        .tooltip(label)
        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, window, cx| {
            row_menu_items(&spec, false, menu, window, cx)
        })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum QueuePrimary {
    Stop,
    Start { enabled: bool },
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

    let primary = match queue_primary(auto_statuses.iter().copied()) {
        QueuePrimary::Stop => btn::secondary("stop-all")
            .icon(Icon::default().data(btn::STOP_GLYPH))
            .label(t(L::QUEUE_STOP_ALL))
            .min_w(px(104.0))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.stop_all(cx))),
        QueuePrimary::Start { enabled } => {
            let blocked = app.start_blocker();
            let mut button = btn::primary("start-all")
                .icon(IconName::Play)
                .label(t(L::QUEUE_START_ALL))
                .min_w(px(104.0))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.start_all(cx)));
            button = match blocked {
                Some(reason) => {
                    let short = i18n::short_reason_in(app.ui_lang(), &reason);
                    button.disabled(true).tooltip(short)
                }
                None if enabled => button,
                None => {
                    let why = if has_tasks {
                        t(L::WHY_NO_PENDING)
                    } else {
                        t(L::WHY_QUEUE_EMPTY)
                    };
                    button.disabled(true).tooltip(why)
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
            let clear = btn::ghost("clear-all")
                .icon(IconName::Trash)
                .label(if armed {
                    t(L::QUEUE_CLEAR_CONFIRM)
                } else {
                    t(L::QUEUE_CLEAR)
                })
                .min_w(px(88.0))
                .disabled(!has_tasks)
                .tooltip(if has_tasks {
                    t(L::QUEUE_CLEAR)
                } else {
                    t(L::WHY_QUEUE_EMPTY)
                })
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.clear_all(cx)));
            if !has_tasks {
                clear
            } else if armed {
                clear.danger()
            } else {
                clear
            }
        })
        .child({
            let add = Button::new("add-media")
                .icon(IconName::Plus)
                .label(t(L::QUEUE_ADD))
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

    use super::{QueuePrimary, detail_enter_id, queue_primary, row_highlight, timing_for_row};
    use gpui_kit::ElementId;

    #[test]
    fn detail_enter_id_keys_on_task_identity_not_position() {
        // 动画身份跟任务走：删掉前面的任务后同一任务的入场动画不该被当成新元素重播。
        assert_eq!(
            detail_enter_id("queue-detail", "t838"),
            ElementId::Name("queue-detail-in-t838".into())
        );
        assert_ne!(
            detail_enter_id("queue-detail", "t838"),
            detail_enter_id("queue-detail", "t839")
        );
        assert_ne!(
            detail_enter_id("queue-detail", "t838"),
            detail_enter_id("queue-detail-strip-body", "t838")
        );
    }
    use crate::app::task::TaskStatus;
    use crate::design::motion;
    use std::time::Instant;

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

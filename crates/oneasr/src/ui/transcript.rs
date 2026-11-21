use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::{Scrollbar, v_virtual_list};
use gpui_kit::component::input::Input;
use gpui_kit::component::{Disableable, Icon, Sizable, Size as CompSize};
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::design::ink;
use crate::design::tokens::{fs, space};
use crate::i18n::{self, L, t};
use crate::ui::btn;

pub fn context(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let task = app.selected_task();
    let can_step = app.tasks.len() > 1;

    let (title, second) = match task {
        None => (
            t(L::TR_NO_TASK_TITLE).to_owned(),
            t(L::TR_NO_TASK_HINT).to_owned(),
        ),
        Some(task) => {
            let transcript_name = task
                .view_script()
                .and_then(|t| t.path.as_ref())
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned());
            let stats = match task.view_script() {
                Some(st) => {
                    let mut s = i18n::transcript_size(st.line_count(), st.char_count());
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
        .gap(px(2.0))
        .child(
            div()
                .text_size(px(fs::BODY))
                .font_weight(FontWeight(500.0))
                .text_color(ink.fg)
                .child(title),
        )
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(second),
        );

    div()
        .flex()
        .items_center()
        .gap(px(space::S4))
        .child(
            btn::ghost("tr-back")
                .small()
                .icon(IconName::ArrowLeft)
                .label(t(L::TR_BACK))
                .tooltip(t(L::TR_BACK_TIP))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.go_to_queue(cx))),
        )
        .child(
            btn::ghost("tr-prev")
                .small()
                .icon(IconName::ChevronLeft)
                .accessibility_label(t(L::TR_PREV))
                .tooltip(t(L::TR_PREV))
                .disabled(!can_step)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.select_prev_task(cx))),
        )
        .child(
            btn::ghost("tr-next")
                .small()
                .icon(IconName::ChevronRight)
                .accessibility_label(t(L::TR_NEXT))
                .tooltip(t(L::TR_NEXT))
                .disabled(!can_step)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.select_next_task(cx))),
        )
        .child(div().flex_1().min_w_0().child(lines))
        .into_any_element()
}

pub fn actions(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let task = app.selected_task();
    let id = task.map(|t| t.id.clone()).unwrap_or_default();
    let script = task.and_then(|t| t.view_script());
    let has_script = script.is_some();
    let has_input = task.is_some_and(|t| t.transcript.is_some());
    let locked = task.is_some_and(|t| t.status.locks_transcript_actions());
    let can_edit = has_script && !locked;
    let can_save =
        can_edit && script.is_some_and(|t| t.dirty()) && script.is_some_and(|t| t.path.is_some());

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

    let save_id = id.clone();
    let smart_id = id.clone();
    let polish_id = id.clone();
    let reread_id = id.clone();
    let remove_id = id.clone();

    let mut row = div().flex().items_center().gap(px(space::S2));
    if can_save {
        row = row.child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.warn)
                .child(t(L::TR_UNSAVED)),
        );
    }
    row = row
        .child(
            btn::primary("tr-save")
                .icon(IconName::Save)
                .label(t(L::TR_SAVE))
                .tooltip(if can_save {
                    format!("{} · {}", t(L::TR_SAVE_TIP), t(L::SAVE_SHORTCUT))
                } else {
                    why_no_save.to_owned()
                })
                .disabled(!can_save)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.save_transcript(&save_id, cx);
                })),
        )
        .child(
            btn::ghost("tr-smart")
                .icon(IconName::Scissors)
                .label(t(L::TR_SPLIT))
                .tooltip(if can_edit {
                    t(L::TR_SPLIT_TIP)
                } else {
                    why_no_edit
                })
                .disabled(!can_edit)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.smart_break(&smart_id, cx);
                })),
        )
        .child(
            btn::ghost("tr-polish")
                .icon(IconName::WandSparkles)
                .accessibility_label(t(L::TR_POLISH))
                .tooltip(if can_edit {
                    t(L::TR_POLISH_TIP)
                } else {
                    why_no_edit
                })
                .disabled(!can_edit)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.request_polish(&polish_id, window, cx);
                })),
        )
        .child(
            btn::ghost("tr-reread")
                .icon(IconName::RefreshCw)
                .accessibility_label(t(L::TR_RELOAD))
                .tooltip(if has_script {
                    t(L::TR_RELOAD_TIP)
                } else {
                    why_no_edit
                })
                .disabled(!has_script)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.reread_transcript(&reread_id, window, cx);
                })),
        )
        .child(
            btn::ghost("tr-remove")
                .icon(IconName::Trash)
                .accessibility_label(t(L::TR_REMOVE))
                .tooltip(if has_input {
                    t(L::TR_REMOVE_TIP)
                } else {
                    t(L::WHY_NO_INPUT)
                })
                .disabled(!has_input)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.remove_transcript(&remove_id, cx);
                })),
        );
    row.into_any_element()
}

const TEXT_COLUMN_LEFT: f32 = space::S4 + 32.0 + space::S4;

const GUIDE_GRAB_PX: f32 = 6.0;

pub(crate) fn guide_offset(limit_chars: f32, char_based: bool) -> f32 {
    let em = fs::BODY;
    limit_chars * if char_based { em } else { em * 0.5 }
}

pub(crate) fn snapped_guide_offset(raw: f32, unit: f32) -> f32 {
    if unit.is_nan() || unit <= 0.0 {
        return raw.clamp(fs::BODY * 3.0, fs::BODY * 160.0);
    }
    let clamped = raw.clamp(unit * 3.0, unit * 160.0);
    (clamped / unit).round() * unit
}

pub fn render(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let Some(task) = app.selected_task() else {
        return empty_state(cx, None);
    };
    let Some(staged) = task.view_script() else {
        return empty_state(cx, Some(task.id.clone()));
    };

    let budget = oneasr_core::sentence_boundary::subtitle_line_budget(
        &app.settings.subtitle_length_preset,
        &task.language,
    );
    let guide_x = app
        .transcript_guide
        .unwrap_or_else(|| guide_offset(budget.display_chars as f32, budget.char_based));
    let lines: Rc<Vec<String>> = Rc::new(staged.text().lines().map(ToOwned::to_owned).collect());
    let editing_ix = app
        .transcript_edit
        .as_ref()
        .filter(|(task_id, _, _)| task_id == &task.id)
        .map(|(_, at, _)| *at);
    let item_sizes: Rc<Vec<Size<Pixels>>> = Rc::new(
        (0..lines.len())
            .map(|ix| {
                let height = if Some(ix) == editing_ix { 42.0 } else { 38.0 };
                size(px(0.0), px(height))
            })
            .collect(),
    );
    let task_id = task.id.clone();
    let list = v_virtual_list(
        cx.entity(),
        "transcript-lines",
        item_sizes,
        move |app, range, window, cx| {
            let mut rows = Vec::with_capacity(range.len());
            for ix in range {
                if let Some(line) = lines.get(ix) {
                    rows.push(
                        line_row(
                            app,
                            &task_id,
                            ix,
                            line,
                            if Some(ix) == editing_ix { 42.0 } else { 38.0 },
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

    let drag = app.transcript_guide_drag.is_some();
    let guide = div()
        .id("transcript-guide")
        .occlude()
        .cursor_col_resize()
        .absolute()
        .top_0()
        .bottom_0()
        .left(px(TEXT_COLUMN_LEFT + guide_x - GUIDE_GRAB_PX))
        .w(px(GUIDE_GRAB_PX * 2.0 + 1.0))
        .flex()
        .justify_center()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                this.transcript_guide_drag = Some(crate::app::GuideDrag {
                    start_offset: guide_x,
                    start_x: f32::from(ev.position.x),
                    unit: guide_unit(budget.char_based),
                });
                cx.notify();
            }),
        )
        .child(
            div()
                .w(px(1.0))
                .h_full()
                .bg(if drag { ink.accent } else { ink.control }),
        );

    div()
        .flex()
        .flex_col()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .border_t_1()
        .border_color(ink.border)
        .child(header(&ink))
        .child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                    let Some(drag) = this.transcript_guide_drag.as_mut() else {
                        return;
                    };
                    if ev.pressed_button != Some(MouseButton::Left) {
                        this.transcript_guide_drag = None;
                        cx.notify();
                        return;
                    }
                    let now = f32::from(ev.position.x);
                    let snapped =
                        snapped_guide_offset(drag.start_offset + (now - drag.start_x), drag.unit);
                    if this.transcript_guide != Some(snapped) {
                        this.transcript_guide = Some(snapped);
                        cx.notify();
                    }
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseUpEvent, _, cx| {
                        if this.transcript_guide_drag.take().is_some() {
                            cx.notify();
                        }
                    }),
                )
                .child(list)
                .child(Scrollbar::vertical(&app.transcript_scroll))
                .child(guide),
        )
        .into_any_element()
}

fn line_row(
    app: &OneAsrApp,
    task_id: &str,
    ix: usize,
    line: &str,
    height: f32,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> impl IntoElement {
    let ink = ink(cx);
    let editing = app
        .transcript_edit
        .as_ref()
        .filter(|(id, at, _)| id == task_id && *at == ix)
        .map(|(_, _, state)| state.clone());
    let focused = editing
        .as_ref()
        .is_some_and(|state| state.read(cx).focus_handle(cx).is_focused(window));
    let mut row = div()
        .id(ElementId::Name(format!("line-{ix}").into()))
        .w_full()
        .h(px(height))
        .flex()
        .items_center()
        .gap(px(space::S4))
        .px(px(space::S4))
        .border_b_1()
        .border_color(if focused { ink.accent } else { ink.border })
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
                            .h(px(26.0)),
                    ),
            )
            .child(
                div()
                    .w(px(56.0))
                    .flex()
                    .justify_end()
                    .text_size(px(fs::META))
                    .text_color(ink.faint)
                    .font_features(crate::design::tabular())
                    .child(line.chars().count().to_string()),
            );
    } else {
        let task_id = task_id.to_owned();
        let key_task = task_id.clone();
        row = row
            .role(Role::Button)
            .aria_label(format!("{} · {}", line, t(L::TR_EDIT_TIP)))
            .accessibility_id(format!("line-{ix}"))
            .tab_index(0)
            .focus_visible(|style| style.border_b_2().border_color(ink.accent))
            .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
                if ev.keystroke.key == "enter" || ev.keystroke.key == " " {
                    this.begin_edit_transcript_line(&key_task, ix, window, cx);
                }
            }))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.begin_edit_transcript_line(&task_id, ix, window, cx);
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
                    .w(px(56.0))
                    .flex()
                    .justify_end()
                    .text_size(px(fs::META))
                    .text_color(ink.faint)
                    .font_features(crate::design::tabular())
                    .child(line.chars().count().to_string()),
            );
    }
    row
}

pub(crate) fn guide_unit(char_based: bool) -> f32 {
    if char_based { fs::BODY } else { fs::BODY * 0.5 }
}

fn header(ink: &crate::design::Ink) -> Div {
    let head = div()
        .flex()
        .items_center()
        .gap(px(space::S4))
        .px(px(space::S4))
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
            .w(px(56.0))
            .flex()
            .justify_end()
            .text_size(px(fs::META))
            .text_color(ink.faint)
            .child(t(L::TR_COL_CHARS)),
    )
}

fn empty_state(cx: &mut Context<OneAsrApp>, task_id: Option<String>) -> AnyElement {
    let ink = ink(cx);
    let has_task = task_id.is_some();
    let mut actions = div().flex().items_center().gap(px(space::S2));
    if let Some(id) = task_id {
        actions = actions.child(
            btn::secondary("tr-pick")
                .icon(IconName::FileText)
                .label(t(L::TR_PICK))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.pick_transcript(&id, cx);
                })),
        );
    } else {
        actions = actions.child(
            btn::secondary("tr-go-queue")
                .icon(IconName::ArrowLeft)
                .label(t(L::GUIDE_GO_QUEUE))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.go_to_queue(cx))),
        );
    }

    div()
        .flex_1()
        .h_full()
        .min_h_0()
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(space::S3))
                .child(
                    Icon::new(IconName::FileText)
                        .with_size(CompSize::Large)
                        .text_color(ink.faint),
                )
                .child(
                    div()
                        .text_size(px(fs::SECTION))
                        .font_weight(FontWeight(600.0))
                        .text_color(ink.fg)
                        .child(if has_task {
                            t(L::TR_NONE_ROW)
                        } else {
                            t(L::TR_NO_TASK_EMPTY)
                        }),
                )
                .child(
                    div()
                        .text_size(px(fs::BODY))
                        .text_color(ink.muted)
                        .child(if has_task {
                            t(L::TR_PAIR_HINT)
                        } else {
                            t(L::TR_NO_TASK_EMPTY_HINT)
                        }),
                )
                .child(actions),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {

    use super::{guide_offset, guide_unit, snapped_guide_offset};
    use crate::design::tokens::fs;

    #[test]
    fn guide_defaults_track_the_subtitle_length_budget() {
        assert_eq!(guide_offset(22.0, true), 22.0 * fs::BODY);
        assert_eq!(guide_offset(16.0, true), 16.0 * fs::BODY);

        assert_eq!(guide_offset(88.0, false), 88.0 * fs::BODY * 0.5);
    }

    #[test]
    fn guide_unit_matches_the_default_offsets_step() {
        assert_eq!(guide_unit(true), fs::BODY, "中日韩 1em");
        assert_eq!(guide_unit(false), fs::BODY * 0.5, "拉丁 0.5em");

        assert_eq!(guide_offset(1.0, true), guide_unit(true));
        assert_eq!(guide_offset(1.0, false), guide_unit(false));

        assert_eq!(guide_offset(22.0, true), 22.0 * guide_unit(true));
        assert_eq!(guide_offset(88.0, false), 88.0 * guide_unit(false));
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
    fn snapping_keeps_the_guide_inside_the_text_column() {
        let unit = fs::BODY;
        assert_eq!(snapped_guide_offset(-10_000.0, unit), unit * 3.0);
        assert_eq!(snapped_guide_offset(10_000.0, unit), unit * 160.0);
        assert_eq!(snapped_guide_offset(-10_000.0, 0.0), fs::BODY * 3.0);
    }
}

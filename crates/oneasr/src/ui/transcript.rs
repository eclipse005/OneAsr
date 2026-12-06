use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::{Scrollbar, v_virtual_list};
use gpui_kit::component::input::Input;
use gpui_kit::component::{Disableable, Icon, Sizable, Size as CompSize};
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::app::task::{StagedTranscript, Task};
use crate::design::ink;
use crate::design::motion;
use crate::design::tokens::{fs, layout, radius, space};
use crate::i18n::{self, L, t};
use crate::ui::btn;

pub fn context(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let task = app.selected_task();
    let can_step = app.tasks().len() > 1;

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
    div()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .children(action_buttons(app, cx))
        .into_any_element()
}

fn inspector_actions(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(space::S2))
        .children(action_buttons(app, cx))
        .into_any_element()
}

fn action_buttons(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> Vec<AnyElement> {
    let ink = ink(cx);
    let task = app.selected_task();
    let id = task.map(|t| t.id.clone()).unwrap_or_default();
    let script = task.and_then(|t| t.script());
    let has_script = script.is_some();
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
    let mut buttons = Vec::new();

    if can_save {
        buttons.push(
            div()
                .text_size(px(fs::META))
                .text_color(ink.warn)
                .child(t(L::TR_UNSAVED))
                .into_any_element(),
        );
    }
    buttons.push(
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
            }))
            .into_any_element(),
    );
    buttons.push(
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
            }))
            .into_any_element(),
    );
    buttons.push(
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
            }))
            .into_any_element(),
    );
    buttons.push(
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
            }))
            .into_any_element(),
    );
    buttons.push(
        btn::ghost("tr-remove")
            .icon(IconName::Trash)
            .accessibility_label(t(L::TR_REMOVE))
            .tooltip(if has_script {
                t(L::TR_REMOVE_TIP)
            } else {
                t(L::WHY_NO_INPUT)
            })
            .disabled(!has_script)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.remove_transcript(&remove_id, cx);
            }))
            .into_any_element(),
    );
    buttons
}

const TEXT_COLUMN_LEFT: f32 = space::S4 + 32.0 + space::S4;

/// 文稿行高：编辑态与非编辑态共用，进入编辑时不改变后续行的位置。
pub(crate) const TRANSCRIPT_ROW_H: f32 = 40.0;

const GUIDE_GRAB_PX: f32 = 6.0;

/// 参考线读数的最大宽度：它只是一句「18 字 · 7 行超长」，比这更长的是题外话。
const READOUT_MAX_W: f32 = 220.0;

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

/// 读数挂在哪一侧（已换算成相对正文层的定位）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum ReadoutAnchor {
    /// 挂在线右侧：`left` 像素，从正文左边缘量起。
    After(f32),
    /// 翻到线左侧：`right` 像素，从正文右边缘量起（贴边时是 0）。
    Before(f32),
}

/// 参考线读数按哪一侧摆。
///
/// 默认挂在线右侧；右侧放不下（按 `READOUT_MAX_W` 预留）就翻到左侧，并且用**右边缘**
/// 贴住线——翻过去以后还按左侧定位的话，读数会离线的左侧老远，看着像跟错了行。
/// 线被拖到文稿边缘之外时贴住右边界（`Before(0.0)`），不越出卡片。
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
    let Some(task) = app.selected_task() else {
        return empty_state(cx, None);
    };
    let Some(staged) = task.script() else {
        return empty_state(cx, Some(task.id.clone()));
    };

    let budget = oneasr_core::sentence_boundary::subtitle_line_budget(
        &app.settings().subtitle_length_preset,
        &task.language,
    );
    let guide_x = app
        .transcript_guide()
        .unwrap_or_else(|| guide_offset(budget.display_chars as f32, budget.char_based));
    let lines: Rc<Vec<String>> = Rc::new(staged.text().lines().map(ToOwned::to_owned).collect());
    let over_budget_count = lines
        .iter()
        .filter(|line| line_exceeds_budget(line, budget))
        .count();
    let drag = app.is_dragging_guide();
    // 拖动时参考线本身就是「这一行允许多长」，读数随吸附后的位置实时变。
    let readout = drag.then(|| {
        let units = (guide_x / guide_unit(budget.char_based)).round().max(0.0) as usize;
        let over = lines
            .iter()
            .filter(|line| line_units(line, budget.char_based) > units)
            .count();
        i18n::guide_readout(units, over, budget.char_based, oneasr_core::i18n::ui_lang())
    });
    // 读数的位置靠正文的实际宽度算。测而不算：内边距、检查器面板宽度这些布局
    // 常量一改，从视口宽度减出来的数字就会跟实际错位，读数会提前或延后越界。
    let body_width = window
        .use_keyed_state(
            ElementId::Name("transcript-body-width".into()),
            cx,
            |_, _| Rc::new(std::cell::Cell::new(0.0_f32)),
        )
        .read(cx)
        .clone();
    let item_sizes: Rc<Vec<Size<Pixels>>> = Rc::new(
        (0..lines.len())
            .map(|_| size(px(0.0), px(TRANSCRIPT_ROW_H)))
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
                    let over_budget = line_exceeds_budget(line, budget);
                    rows.push(
                        line_row(
                            app,
                            &task_id,
                            ix,
                            line,
                            LineRowStyle {
                                height: TRANSCRIPT_ROW_H,
                                over_budget,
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
                this.start_guide_drag(
                    guide_x,
                    f32::from(ev.position.x),
                    guide_unit(budget.char_based),
                    cx,
                );
            }),
        )
        .child(
            div()
                .w(px(1.0))
                .h_full()
                .bg(if drag { ink.accent } else { ink.control }),
        );

    // 读数挂在正文层上，不挂在线上：线拖到文稿右边缘时，它要能翻到线的左侧，
    // 而不是跟着线一起跑出卡片。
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
        .border_t_1()
        .border_color(ink.border)
        .child(header(&ink))
        .child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .on_children_prepainted({
                    let body_width = body_width.clone();
                    move |bounds: Vec<Bounds<Pixels>>, window, _| {
                        // 第一个孩子是文稿列表（`w_full`），它的宽度就是正文宽度。
                        let Some(first) = bounds.first() else {
                            return;
                        };
                        let width = f32::from(first.size.width);
                        if (body_width.get() - width).abs() > 0.5 {
                            body_width.set(width);
                            // 本帧的读数已经拿旧宽度画完了，量到变化必须再要一帧。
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
                .child(list)
                .child(Scrollbar::vertical(&app.transcript_scroll))
                .child(guide)
                .children(readout),
        );

    if width.is_wide() {
        return div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .gap(px(space::S4))
            .p(px(space::S4))
            .bg(ink.bg)
            .child(
                document
                    .flex_1()
                    .min_w_0()
                    .border_1()
                    .border_color(ink.border)
                    .rounded(px(radius::CARD))
                    .bg(ink.surface),
            )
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

    document.into_any_element()
}

struct LineRowStyle {
    height: f32,
    over_budget: bool,
}

fn line_row(
    app: &OneAsrApp,
    task_id: &str,
    ix: usize,
    line: &str,
    style: LineRowStyle,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> impl IntoElement {
    let LineRowStyle {
        height,
        over_budget,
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
    let bg = if focused {
        ink.accent_soft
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
        .px(px(space::S4))
        .bg(bg)
        .border_b_2()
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
                            .h(px(24.0)),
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
        // 可点的行必须有悬停反馈；超长行常驻 `warn_soft`，悬停时在同一族
        // 颜色上叠一层 warn（不是新的硬编码颜色），既不丢掉“这行超长”
        // 的提示，又能看出它可以点。只改颜色，不改几何。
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
            .hover(|style| style.bg(hover_bg))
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

fn line_units(line: &str, char_based: bool) -> usize {
    if char_based {
        line.chars().count()
    } else {
        line.split_whitespace().count()
    }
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
    let formats = [
        (settings.output_srt, "SRT"),
        (settings.output_txt, "TXT"),
        (settings.output_ass, "ASS"),
    ]
    .into_iter()
    .filter_map(|(enabled, name)| enabled.then_some(name))
    .collect::<Vec<_>>()
    .join(" · ");
    let budget_value = format!(
        "{} {}",
        budget.limit,
        if budget.char_based {
            t(L::TR_COL_CHARS)
        } else {
            t(L::TR_WORDS)
        }
    );
    let stats = i18n::transcript_size(staged.line_count(), staged.char_count());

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
        .border_1()
        .border_color(ink.border)
        .rounded(px(radius::CARD))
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
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .child(stats),
        )
        .child(inspector_section(t(L::TR_LINE_BUDGET), budget_value, ink))
        .child(inspector_section(t(L::S_FORMATS), formats, ink));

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

fn inspector_section(label: &str, value: String, ink: &crate::design::Ink) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(space::S1))
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(label.to_owned()),
        )
        .child(
            div()
                .text_size(px(fs::BODY))
                .text_color(ink.fg)
                .child(value),
        )
}

pub(crate) fn guide_unit(char_based: bool) -> f32 {
    if char_based { fs::BODY } else { fs::BODY * 0.5 }
}

/// 拖动参考线时钉在它顶端附近的读数：绝对定位，不占布局层。
///
/// `anchor` 由 `readout_anchor` 给出，决定挂在线右侧还是翻到左侧贴住线。
fn guide_readout_label(
    text: String,
    anchor: ReadoutAnchor,
    ink: &crate::design::Ink,
) -> impl IntoElement {
    let label = div()
        .id("transcript-guide-readout")
        .test_support()
        .absolute()
        .top(px(space::S2))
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
    label
        // 一个可读节点：读屏读到的是“18 字 · 7 行超长”，
        // 而不是被拆开的数字与单位。
        .aria_label(text.clone())
        .child(text)
        .with_animation(
            ElementId::Name("guide-readout-in".into()),
            motion::enter(motion::DUR_MICRO),
            |this, p| this.opacity(p),
        )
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

    use super::{
        ReadoutAnchor, guide_offset, guide_unit, line_exceeds_budget, readout_anchor,
        snapped_guide_offset,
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

    #[test]
    fn the_readout_flips_left_and_hugs_the_line() {
        let content = 900.0;
        let gap = super::GUIDE_GRAB_PX * 2.0 + space::S1;
        let line = super::TEXT_COLUMN_LEFT + 100.0;

        // 线靠左：读数照旧挂在线的右侧，左边缘留出 gap。
        assert_eq!(
            readout_anchor(100.0, content),
            ReadoutAnchor::After(line + gap)
        );

        // 线靠右：右侧放不下预留宽度 → 翻到线左侧，**右边缘**贴着线。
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

        // 线被拖到文稿之外（吸附上限远大于卡片宽度）：贴住右边界。
        assert_eq!(readout_anchor(9_000.0, content), ReadoutAnchor::Before(0.0));

        // 不变式：任何位置、任何宽度，读数都不会被推到右边界之外。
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

//! 文稿屏：逐行预览 + 断句 / 美化 / 重新读取 / 移除。
//!
//! 这一屏只负责"打磨文稿"。识别/打轴属于队列那一屏，两屏共用同一份选中状态：
//! 队列行的「文稿 · N 行」点进来就是这里（见 `docs/design/screens.md` §0.1）。

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::{Scrollbar, v_virtual_list};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::{Disableable, Icon, Sizable, Size as CompSize};
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::design::ink;
use crate::design::tokens::{fs, space};
use crate::i18n::{self, L, t};

// ── 顶条 ────────────────────────────────────────────────────────

/// 顶条左侧：返回队列 + 上一条/下一条 + 媒体名 + 文稿文件名 + 统计。
///
/// 屏幕名不在这里重复（侧栏已经说明了）；这里放的是"当前在处理哪个对象"。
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
            Button::new("tr-back")
                .ghost()
                .small()
                .icon(IconName::ArrowLeft)
                .label(t(L::TR_BACK))
                .tooltip(t(L::TR_BACK_TIP))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.go_to_queue(cx))),
        )
        .child(
            Button::new("tr-prev")
                .ghost()
                .small()
                .icon(IconName::ChevronLeft)
                .accessibility_label(t(L::TR_PREV))
                .tooltip(t(L::TR_PREV))
                .disabled(!can_step)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.select_prev_task(cx))),
        )
        .child(
            Button::new("tr-next")
                .ghost()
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

/// 顶条右侧：动作固定摆着，没有文稿 / 没选任务时按不可用处理。
pub fn actions(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let task = app.selected_task();
    let id = task.map(|t| t.id.clone()).unwrap_or_default();
    let script = task.and_then(|t| t.script());
    let has_script = script.is_some();
    let has_input = task.is_some_and(|t| t.transcript.is_some());
    let locked = task.is_some_and(|t| t.status.locks_transcript_actions());
    let can_edit = has_script && !locked;
    let can_save =
        can_edit && script.is_some_and(|t| t.dirty()) && script.is_some_and(|t| t.path.is_some());

    // 禁用就写清为什么：五个按钮共用这三种原因，别让用户点一下再等右下角提示。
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
        .child({
            let save = Button::new("tr-save")
                .primary()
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
                }));
            if can_save {
                save
            } else {
                crate::ui::quiet_disabled(save, &ink)
            }
        })
        .child(
            Button::new("tr-smart")
                .ghost()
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
            Button::new("tr-polish")
                .ghost()
                .icon(IconName::WandSparkles)
                .accessibility_label(t(L::TR_POLISH))
                .tooltip(if can_edit {
                    t(L::TR_POLISH_TIP)
                } else {
                    why_no_edit
                })
                .disabled(!can_edit)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.request_polish(&polish_id, cx);
                })),
        )
        .child(
            Button::new("tr-reread")
                .ghost()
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
            Button::new("tr-remove")
                .ghost()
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

// ── 正文 ────────────────────────────────────────────────────────

/// 正文列的左边距：列表 padding + 序号列宽 + 列间距（与 [`render`] 的行布局同一份）。
const TEXT_COLUMN_LEFT: f32 = space::S4 + 32.0 + space::S4;

/// 参考线的可拖点宽度：线只有 1px，可点区太窄就拖不住。
const GUIDE_GRAB_PX: f32 = 6.0;

/// 参考线默认位置：字幕长度预算换算成正文列内的像素偏移。
///
/// 中日韩按「字号 = 全角字宽」直接乘；以词计数的语言按每个显示字符半个字宽
/// （`display_chars` 已经是词 × 5.5）。字体是比例字体，所以这是个度量近似，
/// 但它与实际字幕排版用的是同一个预算，不会是另一套数字。
pub(crate) fn guide_offset(limit_chars: f32, char_based: bool) -> f32 {
    let em = fs::BODY;
    limit_chars * if char_based { em } else { em * 0.5 }
}

/// 拖动中的新偏移：**按字符格吸附**。
///
/// 线只能停在字符边界上（不会落在字中间）：一个汉字、一个全角标点都是一个
/// 字宽；比例字体的字母按半个字宽一格（见 [`guide_unit`]）。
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
    let Some(staged) = task.script() else {
        return empty_state(cx, Some(task.id.clone()));
    };

    // 参考线位置：默认跟「字幕长度」设置走，拖动后只在本会话内覆盖。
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

    // 参考线：1px 竖线盖在正文列上，超长行越过它就看得出来。
    //
    // 它带一个**只用来悬停**的命中框（`.occlude()` + `cursor_col_resize`），
    // 宽度就是拖动的可拉带（`GUIDE_GRAB_PX`），静止时里面只有 1px 可见。
    // 不挂任何 `on_mouse_*`：真正的事件处理在容器的 `on_mouse_down` 里按距离算——
    // 滚动层的命中层压在它后面，自己挂监听收不到（实测只有外层容器收到）。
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
                        // 松手事件丢了（拖出窗口）也要能收尾，不能让线粘着鼠标。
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

/// 一行文稿：序号列 + 正文/行内输入框 + 字数。
///
/// 虚拟列表按固定高度收行：普通 38、编辑 42；行内不再让内容撑高。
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
                    // Esc 在输入框的 key context 里会被组件先接走；capture 阶段
                    // 先一步取消编辑，才能做到“Esc 放弃这一行”而不是没反应。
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

/// 一个字符格有多宽：中日韩 1em（汉字与全角标点都是这个宽度），其余 0.5em。
///
/// 与 [`guide_offset`] 用的是同一个口径——默认位置按它算，拖动吸附也按它吸，
/// 两处不会各自漂移。比例字体没有统一的字格，这里的「字」是排版意义上的格。
pub(crate) fn guide_unit(char_based: bool) -> f32 {
    if char_based { fs::BODY } else { fs::BODY * 0.5 }
}

/// 列表表头：序号 / 正文 / 字数。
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

/// 没挂文稿时：一句话 + 一个真动作（选文件）。
fn empty_state(cx: &mut Context<OneAsrApp>, task_id: Option<String>) -> AnyElement {
    let ink = ink(cx);
    let has_task = task_id.is_some();
    let mut actions = div().flex().items_center().gap(px(space::S2));
    if let Some(id) = task_id {
        actions = actions.child(
            Button::new("tr-pick")
                .secondary()
                .icon(IconName::FileText)
                .label(t(L::TR_PICK))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.pick_transcript(&id, cx);
                })),
        );
    } else {
        actions = actions.child(
            Button::new("tr-go-queue")
                .secondary()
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
        // 与队列 / 统计空态同一套：整块地面降一档（raised），大号事实 + 一个真动作。
        // h_full：非队列屏外面还套了一层普通 div，光靠 flex_1 只会得到一条灰横幅。
        .bg(ink.hover)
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
    // 不写 `use super::*`：`gpui_kit::*` 会把 gpui 的 `#[test]` 宏带进来，
    // 盖掉 std 的 `#[test]`（报 recursion limit）。只取要测的三个纯函数。
    use super::{guide_offset, guide_unit, snapped_guide_offset};
    use crate::design::tokens::fs;

    /// 断骨：把 `guide_offset` 里的 em 乘错（例如中日韩也用半个字宽），
    /// 第一条断言变红。数字本身来自 core 的 `subtitle_line_budget`。
    #[test]
    fn guide_defaults_track_the_subtitle_length_budget() {
        // 中文 standard = 22 字，全角字宽 = 字号。
        assert_eq!(guide_offset(22.0, true), 22.0 * fs::BODY);
        assert_eq!(guide_offset(16.0, true), 16.0 * fs::BODY);
        // 法语 standard = 16 词 → 88 个显示字符，半个字宽一个。
        assert_eq!(guide_offset(88.0, false), 88.0 * fs::BODY * 0.5);
    }

    /// 默认位置与拖动吸附必须是同一套字格，否则「没拖过的线」不落在网格上。
    #[test]
    fn guide_unit_matches_the_default_offsets_step() {
        assert_eq!(guide_unit(true), fs::BODY, "中日韩 1em");
        assert_eq!(guide_unit(false), fs::BODY * 0.5, "拉丁 0.5em");
        // 一个字格的偏移就正好是一个步长。
        assert_eq!(guide_offset(1.0, true), guide_unit(true));
        assert_eq!(guide_offset(1.0, false), guide_unit(false));
        // 22 个汉字 = 22 步，616 这种拉丁默认值也在网格上。
        assert_eq!(guide_offset(22.0, true), 22.0 * guide_unit(true));
        assert_eq!(guide_offset(88.0, false), 88.0 * guide_unit(false));
    }

    /// 拖动只停在字符边界：半个字的位置会吸附到最近的字格上。
    /// 断骨：把 `round` 换成 `floor`，第二条断言变红（落在字中间）。
    #[test]
    fn dragging_snaps_to_whole_characters() {
        let unit = fs::BODY; // 中文全角 1em
        assert_eq!(snapped_guide_offset(308.0, unit), 308.0, "整格不动");
        assert_eq!(snapped_guide_offset(303.0, unit), 308.0, "差半个字吸到格上");
        assert_eq!(snapped_guide_offset(297.0, unit), 294.0, "往前吸一格");
        // 半角字母的步长也按同一个规则吸附。
        assert_eq!(snapped_guide_offset(104.0, 7.0), 105.0);
    }

    /// 吸附后的位置仍然不出正文列；量不出步长时退回字号夹取，不是 NaN。
    #[test]
    fn snapping_keeps_the_guide_inside_the_text_column() {
        let unit = fs::BODY;
        assert_eq!(snapped_guide_offset(-10_000.0, unit), unit * 3.0);
        assert_eq!(snapped_guide_offset(10_000.0, unit), unit * 160.0);
        assert_eq!(snapped_guide_offset(-10_000.0, 0.0), fs::BODY * 3.0);
    }
}

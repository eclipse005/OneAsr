//! 文稿屏：逐行预览 + 断句 / 美化 / 重新读取 / 移除。
//!
//! 这一屏只负责"打磨文稿"。识别/打轴属于队列那一屏，两屏共用同一份选中状态：
//! 队列行的「文稿 · N 行」点进来就是这里（见 `docs/design/screens.md` §0.1）。

use gpui_kit::assets::IconName;
use gpui_kit::base::ElementExt as _;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Disableable, Icon, Sizable, Size};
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
    let task = app.selected_task();
    let id = task.map(|t| t.id.clone()).unwrap_or_default();
    let script = task.and_then(|t| t.script());
    let has_script = script.is_some();
    let has_input = task.is_some_and(|t| t.transcript.is_some());
    let locked = task.is_some_and(|t| t.status.locks_transcript_actions());
    let can_edit = has_script && !locked;
    let can_save =
        can_edit && script.is_some_and(|t| t.dirty()) && script.is_some_and(|t| t.path.is_some());

    let save_id = id.clone();
    let smart_id = id.clone();
    let polish_id = id.clone();
    let reread_id = id.clone();
    let remove_id = id.clone();
    div()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .child(
            Button::new("tr-save")
                .primary()
                .icon(IconName::Save)
                .label(t(L::TR_SAVE))
                .tooltip(t(L::TR_SAVE_TIP))
                .disabled(!can_save)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.save_transcript(&save_id, cx);
                })),
        )
        .child(
            Button::new("tr-smart")
                .ghost()
                .icon(IconName::Scissors)
                .label(t(L::TR_SPLIT))
                .tooltip(t(L::TR_SPLIT_TIP))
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
                .tooltip(t(L::TR_POLISH_TIP))
                .disabled(!can_edit)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.polish(&polish_id, cx);
                })),
        )
        .child(
            Button::new("tr-reread")
                .ghost()
                .icon(IconName::RefreshCw)
                .accessibility_label(t(L::TR_RELOAD))
                .tooltip(t(L::TR_RELOAD_TIP))
                .disabled(!has_script)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.reread_transcript(&reread_id, cx);
                })),
        )
        .child(
            Button::new("tr-remove")
                .ghost()
                .icon(IconName::Trash)
                .accessibility_label(t(L::TR_REMOVE))
                .tooltip(t(L::TR_REMOVE_TIP))
                .disabled(!has_input)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.remove_transcript(&remove_id, cx);
                })),
        )
        .into_any_element()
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

/// 指针是否落在参考线的可拖点上（窗口坐标）。
pub(crate) fn hits_guide_band(pointer_x: f32, guide_x: f32) -> bool {
    (pointer_x - guide_x).abs() <= GUIDE_GRAB_PX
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
    // 容器在窗口里的左沿：上一帧 prepaint 量到的。首帧还是 0，那时没人会拖线，
    // 下一帧起就是真实值。
    let origin = app.transcript_guide_origin.get();
    let band = origin + TEXT_COLUMN_LEFT + guide_x;

    let mut list = div()
        .id("transcript-lines")
        .flex_1()
        .min_h_0()
        .w_full()
        .max_w(px(1100.0))
        .overflow_y_scrollbar()
        // 列表贴边：与顶条之间只留一条 1px 线，不再把整列框进一张卡片。
        .border_t_1()
        .border_color(ink.border)
        .bg(ink.surface)
        // 表头：时间码列只在“原 SRT 的行数还对得上”时出现（契约 #30），
        // 右边那列是每行真实字数。
        .child(header(&ink));

    for (ix, line) in staged.text().lines().enumerate() {
        let editing = app
            .transcript_edit
            .as_ref()
            .filter(|(task_id, at, _)| task_id == &task.id && *at == ix)
            .map(|(_, _, state)| state.clone());
        let mut row = div()
            .id(ElementId::Name(format!("line-{ix}").into()))
            .flex()
            .items_start()
            .gap(px(space::S4))
            .px(px(space::S4))
            .py(px(space::S2))
            .border_b_1()
            .border_color(ink.border)
            .child(
                div()
                    .w(px(32.0))
                    .flex_shrink_0()
                    .text_size(px(fs::META))
                    .text_color(ink.faint)
                    .child(format!("{}", ix + 1)),
            );
        if let Some(state) = editing {
            // 编辑态：输入框直接占正文列，序号与字数继续对位（字数在提交后刷新）。
            row = row
                .child(
                    div().flex_1().min_w_0().child(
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
                        .child(line.chars().count().to_string()),
                );
        } else {
            let task_id = task.id.clone();
            let key_task = task_id.clone();
            let guide_band = band;
            row = row
                .role(Role::Button)
                .aria_label(format!("{} · {}", line, t(L::TR_EDIT_TIP)))
                .accessibility_id(format!("line-{ix}"))
                .tab_index(0)
                .focus_visible(|style| style.bg(ink.accent_soft))
                .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
                    if ev.keystroke.key == "enter" || ev.keystroke.key == " " {
                        this.begin_edit_transcript_line(&key_task, ix, window, cx);
                    }
                }))
                .cursor_pointer()
                .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                    // 落在参考线上的点击是「拖线」，不该顺手打开这一行的编辑器。
                    if let ClickEvent::Mouse(mouse) = ev
                        && hits_guide_band(f32::from(mouse.down.position.x), guide_band)
                    {
                        return;
                    }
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
                        .child(line.chars().count().to_string()),
                );
        }
        list = list.child(row);
    }

    // 参考线：1px 竖线盖在正文列上，超长行越过它就看得出来。
    // 它只负责画：命中判定在容器的 `on_mouse_down` 里按距离算——
    // 滚动层的命中层压在它后面，自己挂 `on_mouse_down` 永远收不到事件（实测）。
    let drag = app.transcript_guide_drag.is_some();
    let guide = div()
        .absolute()
        .top_0()
        .bottom_0()
        .left(px(TEXT_COLUMN_LEFT + guide_x - 0.5))
        .w(px(1.0))
        .bg(if drag { ink.accent } else { ink.control });

    let origin_cell = app.transcript_guide_origin.clone();
    div()
        .flex()
        .flex_col()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .max_w(px(1100.0))
        // 记容器在窗口里的左沿：下一帧按它算参考线的可拖位置。
        .on_prepaint(move |bounds, _, _| origin_cell.set(f32::from(bounds.left())))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, ev: &MouseDownEvent, _window, cx| {
                if !hits_guide_band(f32::from(ev.position.x), band) {
                    return;
                }
                this.transcript_guide_drag = Some(crate::app::GuideDrag {
                    start_offset: guide_x,
                    start_x: f32::from(ev.position.x),
                    unit: guide_unit(budget.char_based),
                });
                cx.notify();
            }),
        )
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
            let snapped = snapped_guide_offset(drag.start_offset + (now - drag.start_x), drag.unit);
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
        .child(guide)
        .into_any_element()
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
        .bg(ink.raised)
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(space::S3))
                .child(
                    Icon::new(IconName::FileText)
                        .with_size(Size::Large)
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
    use super::{GUIDE_GRAB_PX, guide_offset, guide_unit, hits_guide_band, snapped_guide_offset};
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

    /// 只有贴近那 1px 线才算「拖线」；点行正文不该被当成拖动。
    #[test]
    fn only_a_band_around_the_line_starts_a_drag() {
        assert!(hits_guide_band(500.0, 500.0));
        assert!(hits_guide_band(505.5, 500.0));
        assert!(hits_guide_band(494.5, 500.0));
        assert!(!hits_guide_band(500.0 + GUIDE_GRAB_PX + 1.0, 500.0));
        assert!(!hits_guide_band(300.0, 500.0));
    }
}

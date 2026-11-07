//! 文稿屏：逐行预览 + 断句 / 美化 / 重新读取 / 移除。
//!
//! 这一屏只负责"打磨文稿"。识别/打轴属于队列那一屏，两屏共用同一份选中状态：
//! 队列行的「文稿 · N 行」点进来就是这里（见 `docs/design/screens.md` §0.1）。

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::{Icon, Sizable, Size};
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
    let Some(task) = app.selected_task() else {
        return div().into_any_element();
    };

    let transcript_name = task
        .script()
        .and_then(|t| t.path.as_ref())
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned());

    let mut lines = div().flex().flex_col().gap(px(2.0)).child(
        div()
            .text_size(px(fs::BODY))
            .font_weight(FontWeight(500.0))
            .text_color(ink.fg)
            .child(task.name.clone()),
    );

    // 第二行：文稿文件名（有就写，没有就写明"还没挂文稿"）+ 统计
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
    lines = lines.child(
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
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.select_prev_task(cx))),
        )
        .child(
            Button::new("tr-next")
                .ghost()
                .small()
                .icon(IconName::ChevronRight)
                .accessibility_label(t(L::TR_NEXT))
                .tooltip(t(L::TR_NEXT))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.select_next_task(cx))),
        )
        .child(div().flex_1().min_w_0().child(lines))
        .into_any_element()
}

/// 顶条右侧：挂上文稿之后才有意义的那组动作。
pub fn actions(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let Some(task) = app.selected_task() else {
        return div().into_any_element();
    };
    if task.script().is_none() {
        return div().into_any_element();
    }
    let smart_id = task.id.clone();
    let polish_id = task.id.clone();
    let reread_id = task.id.clone();
    let remove_id = task.id.clone();
    let save_id = task.id.clone();
    // 保存只在真的改了东西时出现（不在改动前就摆一个“已保存”）；
    // 排队 / 运行中不能写回，与编辑的锁定是同一条规则。
    let can_save = task.script().is_some_and(|t| t.dirty())
        && !task.status.locks_transcript_actions()
        && task.script().is_some_and(|t| t.path.is_some());

    let mut row = div().flex().items_center().gap(px(space::S2));
    if can_save {
        row = row.child(
            Button::new("tr-save")
                .secondary()
                .icon(IconName::Save)
                .label(t(L::TR_SAVE))
                .tooltip(t(L::TR_SAVE_TIP))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.save_transcript(&save_id, cx);
                })),
        );
    }
    row.child(
        Button::new("tr-smart")
            .secondary()
            .icon(IconName::Scissors)
            .label(t(L::TR_SPLIT))
            .tooltip(t(L::TR_SPLIT_TIP))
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
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.reread_transcript(&reread_id, cx);
            })),
    )
    .child(if task.transcript.is_some() {
        Button::new("tr-remove")
            .ghost()
            .icon(IconName::Trash)
            .accessibility_label(t(L::TR_REMOVE))
            .tooltip(t(L::TR_REMOVE_TIP))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.remove_transcript(&remove_id, cx);
            }))
            .into_any_element()
    } else {
        div().into_any_element()
    })
    .into_any_element()
}

// ── 正文 ────────────────────────────────────────────────────────

pub fn render(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let Some(task) = app.selected_task() else {
        return empty_state(cx, None);
    };
    let Some(staged) = task.script() else {
        return empty_state(cx, Some(task.id.clone()));
    };

    let mut list = div()
        .id("transcript-lines")
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_y_scroll()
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
            row = row
                .role(Role::Button)
                .aria_label(format!("{} · {}", line, t(L::TR_EDIT_TIP)))
                .accessibility_id(format!("line-{ix}"))
                .cursor_pointer()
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
                        .child(line.chars().count().to_string()),
                );
        }
        list = list.child(row);
    }

    list.into_any_element()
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
                .primary()
                .icon(IconName::FileText)
                .label(t(L::TR_PICK))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.pick_transcript(&id, cx);
                })),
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
        // 与队列空态同一套：直接落在画布上（不铺一块灰底），大号事实 + 一个真动作。
        // h_full：非队列屏外面还套了一层普通 div，光靠 flex_1 只会得到一条灰横幅。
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
                            t(L::TR_PICK_ROW)
                        }),
                )
                .child(
                    div()
                        .text_size(px(fs::BODY))
                        .text_color(ink.muted)
                        .child(t(L::TR_PAIR_HINT)),
                )
                .child(actions),
        )
        .into_any_element()
}

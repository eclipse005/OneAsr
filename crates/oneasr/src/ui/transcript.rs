//! 文稿屏：逐行预览 + 断句 / 美化 / 重新读取 / 移除。
//!
//! 视觉来自 `docs/design/screens.md` §4：序号列右对齐、正文行高 22、逐行虚拟滚动。
//! 控件全用 gpui-kit 原版（`Button` / `Tag`）。

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Icon, Sizable, Size};
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::design::tokens::{color, fs, radius, space};

pub fn render(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let Some(task) = app.selected_task() else {
        return empty_state(cx, None);
    };
    let Some(staged) = task.transcript.as_ref() else {
        return empty_state(cx, Some(task.id.clone()));
    };

    let id = task.id.clone();
    let lines: Vec<&str> = staged.text().lines().collect();
    let rate = task
        .duration_seconds()
        .and_then(|secs| staged.speech_rate(secs))
        .map(|r| {
            let unit = if r.spaced { "词/秒" } else { "字/秒" };
            format!("{:.1} {unit}", r.per_second)
        });

    // 摘要行：行数 · 字数 ·（有音频时长时）语速
    let mut summary = format!("{} 行 · {} 字", staged.line_count(), staged.char_count());
    if let Some(rate) = rate {
        summary.push_str(&format!(" · 语速 {rate}"));
    }
    if staged.dropped_timecodes {
        summary.push_str(" · 原时间轴已丢弃");
    }
    if staged.path.is_none() {
        summary.push_str(" · 来自粘贴");
    }

    // 上一条 / 下一条：文稿屏不锁定在某一行，同批任务可以直接翻，
    // 不用回队列再点一次（这是两屏之间最容易丢的一条路径）。
    let mut nav = div().flex().items_center().gap(px(space::S1));
    nav = nav
        .child(
            Button::new("tr-back")
                .ghost()
                .small()
                .icon(IconName::ArrowLeft)
                .label("队列")
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.go_to_queue(cx))),
        )
        .child(
            Button::new("tr-prev")
                .ghost()
                .small()
                .icon(IconName::ChevronLeft)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.select_prev_task(cx))),
        )
        .child(
            Button::new("tr-next")
                .ghost()
                .small()
                .icon(IconName::ChevronRight)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.select_next_task(cx))),
        );

    let mut toolbar = div().flex().items_center().gap(px(space::S2));
    let smart_id = id.clone();
    let polish_id = id.clone();
    let reread_id = id.clone();
    let remove_id = id.clone();
    toolbar = toolbar
        .child(
            Button::new("tr-smart")
                .secondary()
                .icon(IconName::Scissors)
                .label("智能断句")
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.smart_break(&smart_id, cx);
                })),
        )
        .child(
            Button::new("tr-polish")
                .ghost()
                .icon(IconName::WandSparkles)
                .label("美化")
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.polish(&polish_id, cx);
                })),
        )
        .child(
            Button::new("tr-reread")
                .ghost()
                .icon(IconName::RefreshCw)
                .label("重新读取")
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.reread_transcript(&reread_id, cx);
                })),
        )
        .child(
            Button::new("tr-remove")
                .ghost()
                .icon(IconName::Trash)
                .label("移除")
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.remove_transcript(&remove_id, cx);
                })),
        );

    let mut list = div()
        .id("transcript-lines")
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_y_scroll()
        .rounded(px(radius::CARD))
        .border_1()
        .border_color(color::BORDER)
        .bg(color::SURFACE);

    for (ix, line) in lines.iter().enumerate() {
        list = list.child(
            div()
                .id(ElementId::Name(format!("line-{ix}").into()))
                .role(Role::Paragraph)
                .aria_label((*line).to_owned())
                .accessibility_id(format!("line-{ix}"))
                .flex()
                .items_start()
                .gap(px(space::S4))
                .px(px(space::S4))
                .py(px(space::S2))
                .border_b_1()
                .border_color(color::RULE)
                .child(
                    div()
                        .w(px(32.0))
                        .flex_shrink_0()
                        .text_size(px(fs::META))
                        .text_color(color::FAINT)
                        .child(format!("{}", ix + 1)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(fs::BODY))
                        .text_color(color::TEXT)
                        .child((*line).to_owned()),
                ),
        );
    }

    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(space::S3))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(space::S4))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(space::S1))
                        .child(
                            div()
                                .text_size(px(fs::CELL))
                                .font_weight(FontWeight(500.0))
                                .text_color(color::TEXT)
                                .child(task.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(fs::META))
                                .text_color(color::FAINT)
                                .child(summary),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::S4))
                        .child(nav)
                        .child(toolbar),
                ),
        )
        .child(list)
        .into_any_element()
}

/// 没挂文稿时：一句话 + 两个真动作（选文件 / 提示拖入）。
fn empty_state(cx: &mut Context<OneAsrApp>, task_id: Option<String>) -> AnyElement {
    let mut actions = div().flex().items_center().gap(px(space::S2));
    let has_task = task_id.is_some();
    if let Some(id) = task_id {
        actions = actions.child(
            Button::new("tr-pick")
                .primary()
                .icon(IconName::FileText)
                .label("选择文稿")
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.pick_transcript(&id, cx);
                })),
        );
    }

    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .w(px(560.0))
                .py(px(space::S8))
                .px(px(space::S6))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(space::S3))
                .rounded(px(radius::CARD))
                .border_1()
                .border_dashed()
                .border_color(color::CONTROL)
                .child(
                    Icon::new(IconName::FileText)
                        .with_size(Size::Large)
                        .text_color(color::FAINT),
                )
                .child(
                    div()
                        .text_size(px(fs::BODY))
                        .text_color(color::MUTED)
                        .child(if has_task {
                            "这一行还没有挂文稿"
                        } else {
                            "先在队列里选一行"
                        }),
                )
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(color::FAINT)
                        .child("同名 .txt / .srt 会自动配对；文件名相同即可"),
                )
                .child(actions),
        )
        .into_any_element()
}

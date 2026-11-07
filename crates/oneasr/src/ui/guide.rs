//! 指南屏：回答"我还缺什么才能开始转写"。
//!
//! 三步全部给**真实状态**（不是勾选清单）：模型在不在、输出格式有没有、跑过没有。
//! 每一步都配一个当场能做的动作，用户不需要先去别的屏找入口。

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Icon, Sizable, Size};
use gpui_kit::*;

use crate::app::{DirTarget, DownloadTarget, OneAsrApp};
use crate::design::ink;
use crate::design::tokens::{fs, space};
use crate::i18n::{self, L, t};

pub fn render(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let (asr, aligner) = app.engine_status();
    let formats = [
        app.settings.output_srt,
        app.settings.output_txt,
        app.settings.output_ass,
    ]
    .into_iter()
    .filter(|v| *v)
    .count();
    let done = app.stats.tasks_ok;
    let models_ready = asr.ready && (aligner.ready || aligner.skipped.is_some());
    let all_ready = models_ready && formats > 0;

    // 一条列表 + 行间 1px 分隔线，不再给每一步各套一张描边卡片。
    let mut steps = div()
        .flex()
        .flex_col()
        .border_t_1()
        .border_color(ink.border);

    // ① 模型：两步动作都保留，全部就绪后降为次要动作（不再像"还缺这一步"）。
    let pick_model = Button::new("guide-pick-model")
        .icon(IconName::FolderOpen)
        .label(t(L::GUIDE_PICK_MODEL))
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.pick_dir(DirTarget::Asr, cx)));
    let settings_btn = Button::new("guide-open-settings")
        .ghost()
        .icon(IconName::Settings)
        .label(t(L::GUIDE_GO_SETTINGS))
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.open_settings_models(cx)));
    let download_btn = Button::new("guide-download")
        .icon(IconName::Download)
        .label(t(L::GUIDE_DOWNLOAD))
        .on_click(
            cx.listener(|this, _: &ClickEvent, _, cx| this.download_model(DownloadTarget::Asr, cx)),
        );
    let mut model_actions = div()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .child(if all_ready {
            pick_model.ghost()
        } else {
            pick_model.secondary()
        });
    // 模型不在位时把“下载”直接给出来，不用先去设置屏找（契约 #78）。
    if !asr.ready {
        model_actions = model_actions.child(download_btn.secondary());
    } else {
        model_actions = model_actions.child(download_btn.ghost());
    }
    model_actions = model_actions.child(settings_btn);
    steps = steps.child(step(
        "1",
        models_ready,
        t(L::GUIDE_STEP_MODEL),
        if models_ready {
            i18n::guide_models_ready(&asr.label, &aligner.label)
        } else {
            let missing = if !asr.ready { &asr } else { &aligner };
            missing
                .reason
                .clone()
                .unwrap_or_else(|| i18n::guide_model_missing(&missing.label))
        },
        model_actions,
        &ink,
    ));

    // ② 输出格式
    let output_btn = Button::new("guide-output")
        .icon(IconName::FileText)
        .label(t(L::GUIDE_GO_OUTPUT))
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.open_settings_output(cx)));
    steps = steps.child(step(
        "2",
        formats > 0,
        t(L::GUIDE_STEP_OUTPUT),
        if formats > 0 {
            i18n::guide_formats(formats)
        } else {
            t(L::GUIDE_NO_FORMAT).to_owned()
        },
        if all_ready {
            output_btn.ghost()
        } else {
            output_btn.secondary()
        },
        &ink,
    ));

    // ③ 转第一个文件：没就绪时它是唯一的主操作；已经就绪就把主操作让给顶部「去队列」。
    let add_btn = Button::new("guide-add")
        .icon(IconName::Plus)
        .label(t(L::GUIDE_ADD_FILE))
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.pick_files(cx)));
    steps = steps.child(step(
        "3",
        done > 0,
        t(L::GUIDE_STEP_FILE),
        if done > 0 {
            i18n::guide_done(done)
        } else {
            t(L::GUIDE_DRAG_HINT).to_owned()
        },
        if all_ready {
            add_btn.ghost()
        } else {
            add_btn.primary()
        },
        &ink,
    ));

    let mut head = div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .child(
                    Icon::new(if all_ready {
                        IconName::CircleCheck
                    } else {
                        IconName::TriangleAlert
                    })
                    .with_size(Size::Size(px(18.0)))
                    .text_color(if all_ready {
                        ink.success
                    } else {
                        ink.warn
                    }),
                )
                .child(
                    div()
                        .text_size(px(fs::BODY))
                        .text_color(ink.fg)
                        .child(if all_ready {
                            t(L::GUIDE_ALL_READY)
                        } else {
                            t(L::GUIDE_STEPS_LEFT)
                        }),
                ),
        );
    if all_ready {
        head = head.child(
            Button::new("guide-go-queue")
                .primary()
                .icon(IconName::ListChecks)
                .label(t(L::GUIDE_GO_QUEUE))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.finish_welcome(cx))),
        );
    } else if !app.settings.welcome_done {
        head = head.child(
            Button::new("guide-skip")
                .ghost()
                .label(t(L::GUIDE_SKIP))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.finish_welcome(cx))),
        );
    }

    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(space::S5))
        .child(head)
        .child(steps)
        .into_any_element()
}

fn step(
    index: &'static str,
    ok: bool,
    title: &'static str,
    detail: String,
    action: impl IntoElement,
    ink: &crate::design::Ink,
) -> Div {
    div()
        .w_full()
        .h(px(72.0))
        .flex()
        .items_center()
        .gap(px(space::S3))
        .border_b_1()
        .border_color(ink.border)
        // 完成与否只由序号与说明文字承担：顶部那句状态已经说了一遍，
        // 每行再放一个绿勾就把同一件事说了四次。
        .child(
            div()
                .w(px(24.0))
                .flex_shrink_0()
                .text_size(px(fs::BODY))
                .font_weight(FontWeight(500.0))
                .text_color(if ok { ink.success } else { ink.muted })
                .child(index),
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
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(if ok { ink.muted } else { ink.warn })
                        .child(detail),
                ),
        )
        // 固定动作列宽：第一行两个按钮、二三条一个，右沿仍然对齐。
        .child(
            div()
                .w(px(320.0))
                .flex_shrink_0()
                .flex()
                .justify_end()
                .child(action),
        )
}

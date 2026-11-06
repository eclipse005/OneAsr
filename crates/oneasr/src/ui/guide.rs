//! 指南屏：回答"我还缺什么才能开始转写"。
//!
//! 三步全部给**真实状态**（不是勾选清单）：模型在不在、输出格式有没有、跑过没有。
//! 每一步都配一个当场能做的动作，用户不需要先去别的屏找入口。

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Icon, Sizable, Size};
use gpui_kit::*;

use crate::app::{DirTarget, OneAsrApp};
use crate::design::ink;
use crate::design::tokens::{fs, radius, space};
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

    let mut steps = div().flex().flex_col().gap(px(space::S3));

    // ① 模型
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
        div()
            .flex()
            .items_center()
            .gap(px(space::S2))
            .child(
                Button::new("guide-pick-model")
                    .secondary()
                    .icon(IconName::FolderOpen)
                    .label(t(L::GUIDE_PICK_MODEL))
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.pick_dir(DirTarget::Asr, cx)
                        }),
                    ),
            )
            .child(
                Button::new("guide-open-settings")
                    .ghost()
                    .icon(IconName::Settings)
                    .label(t(L::GUIDE_GO_SETTINGS))
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.open_settings_models(cx)),
                    ),
            ),
        &ink,
    ));

    // ② 输出格式
    steps = steps.child(step(
        "2",
        formats > 0,
        t(L::GUIDE_STEP_OUTPUT),
        if formats > 0 {
            i18n::guide_formats(formats)
        } else {
            t(L::GUIDE_NO_FORMAT).to_owned()
        },
        Button::new("guide-output")
            .secondary()
            .icon(IconName::FileText)
            .label(t(L::GUIDE_GO_OUTPUT))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.open_settings_output(cx))),
        &ink,
    ));

    // ③ 转第一个文件
    steps = steps.child(step(
        "3",
        done > 0,
        t(L::GUIDE_STEP_FILE),
        if done > 0 {
            i18n::guide_done(done)
        } else {
            t(L::GUIDE_DRAG_HINT).to_owned()
        },
        Button::new("guide-add")
            .primary()
            .icon(IconName::Plus)
            .label(t(L::GUIDE_ADD_FILE))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.pick_files(cx))),
        &ink,
    ));

    let all_ready = models_ready && formats > 0;

    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(space::S5))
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
        )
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
        .p(px(space::S4))
        .flex()
        .items_center()
        .gap(px(space::S3))
        .rounded(px(radius::CARD))
        .border_1()
        .border_color(ink.border)
        .bg(ink.surface)
        .child(
            div()
                .size(px(24.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(if ok { ink.success } else { ink.raised })
                .child(if ok {
                    Icon::new(IconName::Check)
                        .with_size(Size::Size(px(14.0)))
                        .text_color(ink.surface)
                        .into_any_element()
                } else {
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .child(index)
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
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(if ok { ink.muted } else { ink.warn })
                        .child(detail),
                ),
        )
        .child(action)
}

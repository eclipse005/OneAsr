use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::design::tokens::{fs, radius, space};
use crate::design::{Ink, ink};
use crate::i18n::{L, t};
use crate::ui::guide::{ModelCard, library_ids, model_card};
use oneasr_core::i18n::{UiLang, ui_lang};

const NAME_COL: f32 = 180.0;

// 精度列宽 = 星块(64) + 间距 + 分数 + 注记（如「欧洲语言」），
// 速度列无注记故更窄。表头标签与星块同从列左边缘起排（星行已
// 无前导标签列），表头与内容同一左基线。
const ACC_COL: f32 = 180.0;

const SPEED_COL: f32 = 128.0;

pub(super) fn models(
    _app: &OneAsrApp,
    _window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let lang = ui_lang();

    let mut table = div()
        .w_full()
        .flex()
        .flex_col()
        .border_t_1()
        .border_color(ink.border)
        .child(header(&ink));

    for id in library_ids() {
        if let Some(card) = model_card(id) {
            table = table.child(row(card, lang, &ink));
        }
    }

    div()
        .flex_1()
        .min_h_0()
        .w_full()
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
                        .text_size(px(fs::SECTION))
                        .font_weight(FontWeight(600.0))
                        .text_color(ink.fg)
                        .child(t(L::MODEL_STAGE_TITLE)),
                )
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .child(t(L::MODEL_STAGE_HINT)),
                ),
        )
        .child(table)
        .into_any_element()
}

fn header(ink: &Ink) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(space::S4))
        .py(px(space::S2))
        .border_b_1()
        .border_color(ink.border)
        .child(head_cell(NAME_COL, t(L::MODEL_COL_NAME), ink))
        .child(head_cell_flex(t(L::MODEL_COL_TRAIT), ink))
        .child(head_cell_flex(t(L::MODEL_LANGS), ink))
        .child(head_cell(ACC_COL, t(L::MODELS_SCORE_ACCURACY), ink))
        .child(head_cell(SPEED_COL, t(L::MODELS_SCORE_SPEED), ink))
        .child(head_cell(84.0, t(L::MODEL_SIZE), ink))
        .child(head_cell(92.0, t(L::MODEL_USAGE), ink))
        .child(head_cell(100.0, t(L::MODEL_WHEN), ink))
}

fn row(card: &'static ModelCard, lang: UiLang, ink: &Ink) -> Div {
    div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(space::S4))
        .py(px(space::S3))
        .border_b_1()
        .border_color(ink.border)
        .child(
            div()
                .w(px(NAME_COL))
                .flex_shrink_0()
                .flex()
                .flex_col()
                .gap(px(1.0))
                .child(
                    div()
                        .text_size(px(fs::BODY))
                        .font_weight(FontWeight(600.0))
                        .text_color(ink.fg)
                        .child(card.id.label(lang)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::S2))
                        .child(
                            div()
                                .text_size(px(fs::META))
                                .text_color(ink.muted)
                                .child(t(card.type_label)),
                        )
                        .when_some(card.variant.map(t), |this, tag| {
                            this.child(
                                div()
                                    .px(px(5.0))
                                    .rounded(px(radius::PILL))
                                    .bg(ink.accent_soft)
                                    .text_size(px(fs::META))
                                    .text_color(ink.accent)
                                    .child(tag),
                            )
                        }),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(120.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(fs::BODY))
                        .text_color(ink.fg)
                        .child(t(card.summary)),
                )
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .child(t(card.fit)),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(120.0))
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .child(t(card.langs)),
        )
        .child(
            div()
                .w(px(ACC_COL))
                .flex_shrink_0()
                .child(crate::ui::scores::accuracy_block(card.id, ink)),
        )
        .child(
            div()
                .w(px(SPEED_COL))
                .flex_shrink_0()
                .child(crate::ui::scores::speed_block(card.id, ink)),
        )
        .child(value_cell(84.0, model_size(card.id), ink))
        .child(value_cell(92.0, t(card.usage), ink))
        .child(value_cell(100.0, t(card.when), ink))
}

fn head_cell_flex(label: &'static str, ink: &Ink) -> Div {
    div()
        .flex_1()
        .min_w(px(120.0))
        .text_size(px(fs::META))
        .text_color(ink.faint)
        .child(label)
}

fn head_cell(width: f32, label: &'static str, ink: &Ink) -> Div {
    div()
        .w(px(width))
        .flex_shrink_0()
        .text_size(px(fs::META))
        .text_color(ink.faint)
        .child(label)
}

fn value_cell(width: f32, value: impl IntoElement, ink: &Ink) -> Div {
    div()
        .w(px(width))
        .flex_shrink_0()
        .text_size(px(fs::BODY))
        .font_weight(FontWeight(500.0))
        .text_color(ink.fg)
        .child(value)
}

fn model_size(id: oneasr_core::ModelId) -> String {
    crate::i18n::format_size(oneasr_core::model::model_total_bytes(id))
}

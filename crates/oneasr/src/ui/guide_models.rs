//! 指南 → 模型库：一张表，一行一个模型。
//!
//! 这里回答的是「我要不要下它、它有多大、什么时候才需要」。每个模型一张
//! 大卡片、点一下翻面看规格，是把说明书做成了展示页：五行数据横向比较不了，
//! 还得逐张点开。现在改成与参数章同一套表格语言——列固定，扫一遍就够。

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::design::tokens::{fs, radius, space};
use crate::design::{Ink, ink};
use crate::i18n::{L, t};
use crate::ui::guide::{LIBRARY_ORDER, ModelCard, model_card};
use oneasr_core::i18n::{UiLang, ui_lang};

/// 模型名列宽（含 family 小字）。
const NAME_COL: f32 = 180.0;
/// 特点列宽：一句话说清它和别的有什么不同。
const TRAIT_COL: f32 = 210.0;
/// 语言列宽：转写模型选型的第一条依据。
const LANG_COL: f32 = 200.0;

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

    for id in LIBRARY_ORDER {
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
        .child(head_cell(TRAIT_COL, t(L::MODEL_COL_TRAIT), ink))
        .child(head_cell(LANG_COL, t(L::MODEL_LANGS), ink))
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
                        .when_some(card.quant.map(t), |this, tag| {
                            this.child(
                                div()
                                    .px(px(5.0))
                                    .rounded(px(radius::PILL))
                                    .bg(ink.accent_soft)
                                    .text_size(px(10.5))
                                    .text_color(ink.accent)
                                    .child(tag),
                            )
                        }),
                ),
        )
        .child(
            div()
                .w(px(TRAIT_COL))
                .flex_shrink_0()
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
                .w(px(LANG_COL))
                .flex_shrink_0()
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .child(t(card.langs)),
        )
        .child(value_cell(84.0, model_size(card.id), ink))
        .child(value_cell(92.0, t(card.usage), ink))
        .child(value_cell(100.0, t(card.when), ink))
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

/// 这张卡要下多少 —— 直接问 catalog 的文件清单，不手抄一份会过期的数字。
fn model_size(id: oneasr_core::ModelId) -> String {
    let bytes: u64 = oneasr_core::model::model_definition(id)
        .download_files
        .iter()
        .map(|file| file.expected_size)
        .sum();
    if bytes >= 1 << 30 {
        format!("{:.1} GB", bytes as f64 / (1u64 << 30) as f64)
    } else {
        format!("{} MB", bytes / (1 << 20))
    }
}

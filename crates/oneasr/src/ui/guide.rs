//! 指南页：只展示说明书。首启引导已由 `ui/setup.rs` 的 6 步 Setup 接管。
//! 这里保留模型卡数据，供模型说明书与 Setup 复用。

use gpui_kit::assets::IconName;
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::design::ink;
use crate::design::tokens::fs;
use crate::i18n::{L, t};
use crate::ui::btn;
use crate::ui::manual;
use oneasr_core::ModelId;
use oneasr_core::i18n::Str;

pub(super) struct ModelCard {
    pub(super) id: ModelId,
    pub(super) type_label: Str,

    pub(super) summary: Str,

    pub(super) langs: Str,

    pub(super) fit: Str,

    pub(super) usage: Str,

    pub(super) when: Str,

    pub(super) quant: Option<Str>,
}

const CARD_06B: ModelCard = ModelCard {
    id: ModelId::Qwen3Asr06B,
    type_label: L::MODEL_TYPE_ASR,
    summary: L::MODEL_06B_SUMMARY,
    langs: L::MODEL_LANGS_ASR,
    fit: L::MODEL_FIT_ASR_SMALL,
    usage: L::MODEL_USE_TRANSCRIBE,
    when: L::MODEL_WHEN_REQUIRED,
    quant: Some(L::MODEL_QUANT_INT8),
};

const CARD_17B: ModelCard = ModelCard {
    id: ModelId::Qwen3Asr17B,
    type_label: L::MODEL_TYPE_ASR,
    summary: L::MODEL_17B_SUMMARY,
    langs: L::MODEL_LANGS_ASR,
    fit: L::MODEL_FIT_ASR_LARGE,
    usage: L::MODEL_USE_TRANSCRIBE,
    when: L::MODEL_WHEN_REQUIRED,
    quant: Some(L::MODEL_QUANT_INT8),
};

const CARD_CTC: ModelCard = ModelCard {
    id: ModelId::OmniAsrCtc300M,
    type_label: L::MODEL_TYPE_ALIGN,
    summary: L::MODEL_CTC_SUMMARY,
    langs: L::MODEL_LANGS_CTC,
    fit: L::MODEL_FIT_CTC,
    usage: L::MODEL_USE_SCRIPT,
    when: L::MODEL_WHEN_SCRIPT,
    quant: None,
};

const CARD_QWEN_ALIGN: ModelCard = ModelCard {
    id: ModelId::QwenAlignUltra,
    type_label: L::MODEL_TYPE_ALIGN,
    summary: L::MODEL_QWEN_ALIGN_SUMMARY,
    langs: L::MODEL_LANGS_ALIGN,
    fit: L::MODEL_FIT_ALIGN,
    usage: L::MODEL_USE_ALIGN,
    when: L::MODEL_WHEN_SUBTITLE,
    quant: None,
};

const CARD_SENSEVOICE: ModelCard = ModelCard {
    id: ModelId::SenseVoiceSmall,
    type_label: L::MODEL_TYPE_ASR,
    summary: L::MODEL_SENSEVOICE_SUMMARY,
    langs: L::MODEL_LANGS_SV,
    fit: L::MODEL_FIT_SV,
    usage: L::MODEL_USE_HOTWORD,
    when: L::MODEL_WHEN_HOTWORD,
    quant: None,
};

/// Fluid Speech Pro：与 Qwen 并列的第二种 ASR 架构（`.nemo` 单文件权重，
/// 25 种欧洲语言，自带词级时间轴）。权重的许可证是 CC BY 4.0，署名写在
/// `fit` 那一行，卡片表格里会直接显示。
const CARD_FLUID: ModelCard = ModelCard {
    id: ModelId::FluidSpeechPro,
    type_label: L::MODEL_TYPE_ASR,
    summary: L::MODEL_FLUID_SUMMARY,
    langs: L::MODEL_LANGS_FLUID,
    fit: L::MODEL_FIT_FLUID,
    usage: L::MODEL_USE_TRANSCRIBE,
    when: L::MODEL_WHEN_REQUIRED,
    quant: None,
};

pub(super) fn model_card(id: ModelId) -> Option<&'static ModelCard> {
    Some(match id {
        ModelId::Qwen3Asr06B => &CARD_06B,
        ModelId::Qwen3Asr17B => &CARD_17B,
        ModelId::FluidSpeechPro => &CARD_FLUID,
        ModelId::OmniAsrCtc300M => &CARD_CTC,
        ModelId::QwenAlignUltra => &CARD_QWEN_ALIGN,
        ModelId::SenseVoiceSmall => &CARD_SENSEVOICE,

        ModelId::Qwen3Asr06BInt8 | ModelId::Qwen3Asr17BInt8 => return None,
    })
}

/// 悬停信息面板用：量化版借它 base 的文案（`model_card` 对量化版返回 None）。
pub(super) fn base_card(id: ModelId) -> &'static ModelCard {
    model_card(id.asr_base()).unwrap_or(&CARD_06B)
}

/// 模型清单：顺序跟着注册表走，量化版与它的 base 共卡、不单独占一行。
pub(super) fn library_ids() -> impl Iterator<Item = ModelId> {
    ModelId::all().filter(|id| model_card(*id).is_some())
}

// ---------------------------------------------------------------------------
// 指南页 = 说明书
// ---------------------------------------------------------------------------

pub fn context(_app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    div()
        .text_size(px(fs::META))
        .text_color(ink.muted)
        .child(t(L::M_DESC))
        .into_any_element()
}

pub fn actions(_app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    btn::secondary("guide-restart-setup")
        .icon(IconName::WandSparkles)
        .label(t(L::GUIDE_RESTART_SETUP))
        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.restart_setup(window, cx)))
        .into_any_element()
}

pub fn render(app: &OneAsrApp, window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
    manual::render(app, app.manual_tab, window, cx)
}

#[cfg(test)]
mod tests {
    use super::{library_ids, model_card};
    use oneasr_core::ModelId;

    #[test]
    fn library_has_one_base_card_per_model_and_no_int8_cards() {
        assert_eq!(library_ids().count(), 6, "清单只有一处：注册表");
        for id in library_ids() {
            assert!(model_card(id).is_some(), "{} 没有模型卡", id.as_str());
        }
        assert!(model_card(ModelId::Qwen3Asr06BInt8).is_none());
        assert!(model_card(ModelId::Qwen3Asr17BInt8).is_none());
    }

    #[test]
    fn library_order_is_complete_and_starts_with_06b() {
        for id in library_ids() {
            assert_eq!(
                library_ids().filter(|other| *other == id).count(),
                1,
                "{} 在模型库里出现了不止一次",
                id.as_str()
            );
        }
        assert_eq!(library_ids().next(), Some(ModelId::Qwen3Asr06B));
    }

    #[test]
    fn card_facts_are_filled_and_quant_is_a_label() {
        for id in library_ids() {
            let card = model_card(id).expect("card");
            for (field, value) in [
                ("usage", card.usage.zh),
                ("when", card.when.zh),
                ("summary", card.summary.zh),
            ] {
                assert!(!value.trim().is_empty(), "{} 的 {field} 为空", id.as_str());
            }
            let expect_quant = matches!(id, ModelId::Qwen3Asr06B | ModelId::Qwen3Asr17B);
            assert_eq!(
                card.quant.is_some(),
                expect_quant,
                "{} 的量化标签不对",
                id.as_str()
            );
        }
    }
}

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

    pub(super) variant: Option<Str>,
}

const CARD_06B: ModelCard = ModelCard {
    id: ModelId::Qwen3Asr06B,
    type_label: L::MODEL_TYPE_ASR,
    summary: L::MODEL_06B_SUMMARY,
    langs: L::MODEL_LANGS_ASR,
    fit: L::MODEL_FIT_ASR_SMALL,
    usage: L::MODEL_USE_TRANSCRIBE,
    when: L::MODEL_WHEN_REQUIRED,
    variant: Some(L::MODEL_QUANT_INT8),
};

const CARD_17B: ModelCard = ModelCard {
    id: ModelId::Qwen3Asr17B,
    type_label: L::MODEL_TYPE_ASR,
    summary: L::MODEL_17B_SUMMARY,
    langs: L::MODEL_LANGS_ASR,
    fit: L::MODEL_FIT_ASR_LARGE,
    usage: L::MODEL_USE_TRANSCRIBE,
    when: L::MODEL_WHEN_REQUIRED,
    variant: Some(L::MODEL_QUANT_INT8),
};

const CARD_CTC: ModelCard = ModelCard {
    id: ModelId::OmniAsrCtc300M,
    type_label: L::MODEL_TYPE_ALIGN,
    summary: L::MODEL_CTC_SUMMARY,
    langs: L::MODEL_LANGS_CTC,
    fit: L::MODEL_FIT_CTC,
    usage: L::MODEL_USE_SCRIPT,
    when: L::MODEL_WHEN_SCRIPT,
    variant: None,
};

const CARD_QWEN_ALIGN: ModelCard = ModelCard {
    id: ModelId::QwenAlignUltra,
    type_label: L::MODEL_TYPE_ALIGN,
    summary: L::MODEL_QWEN_ALIGN_SUMMARY,
    langs: L::MODEL_LANGS_ALIGN,
    fit: L::MODEL_FIT_ALIGN,
    usage: L::MODEL_USE_ALIGN,
    when: L::MODEL_WHEN_SUBTITLE,
    variant: None,
};

const CARD_SENSEVOICE: ModelCard = ModelCard {
    id: ModelId::SenseVoiceSmall,
    type_label: L::MODEL_TYPE_ASR,
    summary: L::MODEL_SENSEVOICE_SUMMARY,
    langs: L::MODEL_LANGS_SV,
    fit: L::MODEL_FIT_SV,
    usage: L::MODEL_USE_HOTWORD,
    when: L::MODEL_WHEN_HOTWORD,
    variant: None,
};

const CARD_FLUID: ModelCard = ModelCard {
    id: ModelId::FluidSpeechPro,
    type_label: L::MODEL_TYPE_ASR,
    summary: L::MODEL_FLUID_SUMMARY,
    langs: L::MODEL_LANGS_FLUID,
    fit: L::MODEL_FIT_FLUID,
    usage: L::MODEL_USE_TRANSCRIBE,
    when: L::MODEL_WHEN_REQUIRED,
    variant: None,
};

const CARD_COHERE_NANO: ModelCard = ModelCard {
    id: ModelId::CohereTranscribeNano,
    type_label: L::MODEL_TYPE_ASR,
    summary: L::MODEL_NANO_SUMMARY,
    langs: L::MODEL_LANGS_COHERE,
    fit: L::MODEL_FIT_COHERE,
    usage: L::MODEL_USE_TRANSCRIBE,
    when: L::MODEL_WHEN_REQUIRED,
    variant: None,
};

const CARD_COHERE_2B: ModelCard = ModelCard {
    id: ModelId::CohereTranscribe2B,
    type_label: L::MODEL_TYPE_ASR,
    summary: L::MODEL_COHERE_SUMMARY,
    langs: L::MODEL_LANGS_COHERE,
    fit: L::MODEL_FIT_COHERE,
    usage: L::MODEL_USE_TRANSCRIBE,
    when: L::MODEL_WHEN_REQUIRED,
    variant: Some(L::MODEL_QUANT_INT8),
};

pub(super) fn model_card(id: ModelId) -> Option<&'static ModelCard> {
    Some(match id {
        ModelId::Qwen3Asr06B => &CARD_06B,
        ModelId::Qwen3Asr17B => &CARD_17B,
        ModelId::FluidSpeechPro => &CARD_FLUID,
        ModelId::CohereTranscribeNano => &CARD_COHERE_NANO,
        ModelId::CohereTranscribe2B => &CARD_COHERE_2B,
        ModelId::OmniAsrCtc300M => &CARD_CTC,
        ModelId::QwenAlignUltra => &CARD_QWEN_ALIGN,
        ModelId::SenseVoiceSmall => &CARD_SENSEVOICE,

        ModelId::Qwen3Asr06BInt8 | ModelId::Qwen3Asr17BInt8 | ModelId::CohereTranscribe2BInt8 => {
            return None;
        }
    })
}

pub(super) fn base_card(id: ModelId) -> &'static ModelCard {
    model_card(id.asr_base()).unwrap_or(&CARD_06B)
}

pub(super) fn library_ids() -> impl Iterator<Item = ModelId> {
    ModelId::all().filter(|id| model_card(*id).is_some())
}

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
    fn library_has_one_base_card_per_model_and_no_spec_cards() {
        assert_eq!(library_ids().count(), 8, "清单只有一处：注册表");
        for id in library_ids() {
            assert!(model_card(id).is_some(), "{} 没有模型卡", id.as_str());
        }
        assert!(model_card(ModelId::Qwen3Asr06BInt8).is_none());
        assert!(model_card(ModelId::Qwen3Asr17BInt8).is_none());
        assert!(
            model_card(ModelId::CohereTranscribeNano).is_some(),
            "Nano 自成一卡，要出现在说明书里"
        );
        assert!(
            model_card(ModelId::CohereTranscribe2BInt8).is_none(),
            "量化版是 2.0 那张卡的规格，不单独成卡"
        );
    }

    #[test]
    fn library_order_is_complete_and_starts_with_nano() {
        for id in library_ids() {
            assert_eq!(
                library_ids().filter(|other| *other == id).count(),
                1,
                "{} 在模型库里出现了不止一次",
                id.as_str()
            );
        }
        assert_eq!(library_ids().next(), Some(ModelId::CohereTranscribeNano));
    }

    #[test]
    fn card_facts_are_filled_and_variant_is_a_label() {
        for id in library_ids() {
            let card = model_card(id).expect("card");
            for (field, value) in [
                ("usage", card.usage.zh),
                ("when", card.when.zh),
                ("summary", card.summary.zh),
            ] {
                assert!(!value.trim().is_empty(), "{} 的 {field} 为空", id.as_str());
            }
            let expect_variant = matches!(
                id,
                ModelId::Qwen3Asr06B | ModelId::Qwen3Asr17B | ModelId::CohereTranscribe2B
            );
            assert_eq!(
                card.variant.is_some(),
                expect_variant,
                "{} 的规格标签不对",
                id.as_str()
            );
        }
    }
}

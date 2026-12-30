use oneasr_core::ModelId;
use oneasr_core::i18n::Str;

use crate::i18n::L;

pub(super) struct ModelCard {
    pub(super) type_label: Str,
    pub(super) summary: Str,
    pub(super) langs: Str,
    pub(super) fit: Str,
    pub(super) usage: Str,
    pub(super) when: Str,
    pub(super) variant: Option<Str>,
}

const CARD_06B: ModelCard = ModelCard {
    type_label: L::MODEL_TYPE_ASR,
    summary: L::MODEL_06B_SUMMARY,
    langs: L::MODEL_LANGS_ASR,
    fit: L::MODEL_FIT_ASR_SMALL,
    usage: L::MODEL_USE_TRANSCRIBE,
    when: L::MODEL_WHEN_REQUIRED,
    variant: Some(L::MODEL_QUANT_INT8),
};

const CARD_17B: ModelCard = ModelCard {
    type_label: L::MODEL_TYPE_ASR,
    summary: L::MODEL_17B_SUMMARY,
    langs: L::MODEL_LANGS_ASR,
    fit: L::MODEL_FIT_ASR_LARGE,
    usage: L::MODEL_USE_TRANSCRIBE,
    when: L::MODEL_WHEN_REQUIRED,
    variant: Some(L::MODEL_QUANT_INT8),
};

const CARD_CTC: ModelCard = ModelCard {
    type_label: L::MODEL_TYPE_ALIGN,
    summary: L::MODEL_CTC_SUMMARY,
    langs: L::MODEL_LANGS_CTC,
    fit: L::MODEL_FIT_CTC,
    usage: L::MODEL_USE_SCRIPT,
    when: L::MODEL_WHEN_SCRIPT,
    variant: None,
};

const CARD_QWEN_ALIGN: ModelCard = ModelCard {
    type_label: L::MODEL_TYPE_ALIGN,
    summary: L::MODEL_QWEN_ALIGN_SUMMARY,
    langs: L::MODEL_LANGS_ALIGN,
    fit: L::MODEL_FIT_ALIGN,
    usage: L::MODEL_USE_ALIGN,
    when: L::MODEL_WHEN_SUBTITLE,
    variant: None,
};

const CARD_SENSEVOICE: ModelCard = ModelCard {
    type_label: L::MODEL_TYPE_ASR,
    summary: L::MODEL_SENSEVOICE_SUMMARY,
    langs: L::MODEL_LANGS_SV,
    fit: L::MODEL_FIT_SV,
    usage: L::MODEL_USE_HOTWORD,
    when: L::MODEL_WHEN_HOTWORD,
    variant: None,
};

const CARD_FLUID: ModelCard = ModelCard {
    type_label: L::MODEL_TYPE_ASR,
    summary: L::MODEL_FLUID_SUMMARY,
    langs: L::MODEL_LANGS_FLUID,
    fit: L::MODEL_FIT_FLUID,
    usage: L::MODEL_USE_TRANSCRIBE,
    when: L::MODEL_WHEN_REQUIRED,
    variant: None,
};

const CARD_COHERE_NANO: ModelCard = ModelCard {
    type_label: L::MODEL_TYPE_ASR,
    summary: L::MODEL_NANO_SUMMARY,
    langs: L::MODEL_LANGS_COHERE,
    fit: L::MODEL_FIT_COHERE,
    usage: L::MODEL_USE_TRANSCRIBE,
    when: L::MODEL_WHEN_REQUIRED,
    variant: None,
};

const CARD_COHERE_2B: ModelCard = ModelCard {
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
        ModelId::Qwen3Asr06BInt8
        | ModelId::Qwen3Asr17BInt8
        | ModelId::CohereTranscribe2BInt8
        | ModelId::CohereTranscribeNanoInt8 => {
            return None;
        }
    })
}

pub(super) fn base_card(id: ModelId) -> &'static ModelCard {
    let card = model_card(id.asr_base()).unwrap_or(&CARD_06B);
    // 类型与规格标签只活在这份清单里。模型页读卡上的其它字段；
    // 这两项若不在非测试路径上被读到，二进制编译会把字段判成死代码。
    debug_assert!(!card.type_label.zh.is_empty() && !card.type_label.en.is_empty());
    debug_assert!(
        card.variant
            .is_none_or(|tag| !tag.zh.is_empty() && !tag.en.is_empty())
    );
    card
}

#[cfg(test)]
pub(super) fn library_ids() -> impl Iterator<Item = ModelId> {
    ModelId::all().filter(|id| model_card(*id).is_some())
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
            "Nano 自成一卡"
        );
        assert!(
            model_card(ModelId::CohereTranscribe2BInt8).is_none(),
            "量化版是 2.0 那张卡的规格，不单独成卡"
        );
        assert!(
            model_card(ModelId::CohereTranscribeNanoInt8).is_none(),
            "Nano 量化版是 Nano 那张卡的规格，不单独成卡"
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
                ("type", card.type_label.zh),
                ("type_en", card.type_label.en),
                ("usage", card.usage.zh),
                ("when", card.when.zh),
                ("summary", card.summary.zh),
                ("langs", card.langs.zh),
                ("fit", card.fit.zh),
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

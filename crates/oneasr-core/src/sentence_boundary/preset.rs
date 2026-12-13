#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SubtitleLengthPreset {
    Short,
    #[default]
    Standard,
    Loose,
}

impl SubtitleLengthPreset {
    pub fn parse(value: &str) -> Self {
        match value.trim() {
            "short" => Self::Short,
            "loose" => Self::Loose,
            _ => Self::Standard,
        }
    }
}

pub fn subtitle_length_preset_from_id(value: &str) -> SubtitleLengthPreset {
    SubtitleLengthPreset::parse(value)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SubtitleLineBudget {
    pub limit: u32,

    pub char_based: bool,

    pub display_chars: f64,
}

pub fn subtitle_line_budget(preset_id: &str, language: &str) -> SubtitleLineBudget {
    let profile = super::profile::profile_for_lang(language);
    let preset = SubtitleLengthPreset::parse(preset_id);
    let limit = profile.source_limit(preset);
    let char_based = profile.is_char_based();
    SubtitleLineBudget {
        limit,
        char_based,
        display_chars: if char_based {
            f64::from(limit)
        } else {
            profile.source_char_limit(preset)
        },
    }
}

pub fn subtitle_line_budget_for_limit(limit: u32, language: &str) -> SubtitleLineBudget {
    let limit = limit.max(1);
    let char_based = super::profile::profile_for_lang(language).is_char_based();
    SubtitleLineBudget {
        limit,
        char_based,
        display_chars: f64::from(limit) * if char_based { 1. } else { 5.5 },
    }
}

#[cfg(test)]
mod budget_tests {
    use super::*;

    #[test]
    fn budget_mirrors_the_pipeline_presets() {
        assert_eq!(subtitle_line_budget("short", "zh").limit, 16);
        assert_eq!(subtitle_line_budget("standard", "zh").limit, 22);
        assert_eq!(subtitle_line_budget("loose", "zh").limit, 28);
        assert_eq!(subtitle_line_budget("standard", "ja").limit, 22);

        let en = subtitle_line_budget("standard", "en");
        assert_eq!(en.limit, 16);
        assert!(!en.char_based);
        assert_eq!(en.display_chars, 88.0, "16 词 × 5.5 字");

        assert_eq!(subtitle_line_budget("nope", "zh").limit, 22);
        assert_eq!(subtitle_line_budget("standard", "klingon").limit, 16);
    }
}

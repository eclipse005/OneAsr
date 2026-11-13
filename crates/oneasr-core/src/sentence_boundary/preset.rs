//! Subtitle length presets (limits live on each language profile).
//!
//! Lives in the segmentation layer: every consumer of `SubtitleLengthPreset`
//! is a boundary stage (`profile` / `subtitle_layout` / `watchability_merge`),
//! and the budgets it selects are defined on [`super::profile`]. `Settings`
//! only stores the id as a string, so this type stays off the crate's public
//! surface — see [`subtitle_length_preset_from_id`]. The one exception is
//! [`subtitle_line_budget`]: the transcript screen draws a guide line at the
//! same limit, and that number must not be copied into the shell.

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

/// 界面用的字幕行长度预算。
///
/// 数字本身就是管线切片时用的那一份（[`LanguageProfile::source_limit`] /
/// [`LanguageProfile::source_char_limit`]），壳不需要再抄一遍——两处各写一份
/// 迟早会分叉成「参考线说够长、字幕却被切断」。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SubtitleLineBudget {
    /// 片源侧单位上限：以字计数的语言（中日韩…）是「字」，其余是「词」。
    pub limit: u32,
    /// `true` = [`Self::limit`] 就是字符数，可以直接当字数列用。
    pub char_based: bool,
    /// 折算成显示字符数：以词计数的语言按每词 5.5 字（字幕排版口径）。
    pub display_chars: f64,
}

/// 按语言与预设给出字幕行长度预算；不认识的 id / 语言走与管线相同的默认。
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

#[cfg(test)]
mod budget_tests {
    use super::*;

    /// 断骨：把这里任何一个数字改错，界面参考钱就和实际切行预算对不上。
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

        // 不认识的预设 / 语言：与管线一致走 standard、拉丁默认档。
        assert_eq!(subtitle_line_budget("nope", "zh").limit, 22);
        assert_eq!(subtitle_line_budget("standard", "klingon").limit, 16);
    }
}

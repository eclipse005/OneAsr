pub mod encoder;
pub mod fast_rag;
pub mod partial_ratio;
pub mod phoneme;
pub mod phrases;
pub mod store;

pub use store::{
    DEFAULT_HOTWORD_GROUP_ID, DEFAULT_THRESHOLD, DEFAULT_TOP_K, GroupLookup, HotwordGroup,
    HotwordLoadReport, HotwordRun, HotwordStore, count_group_words, display_name,
};

use fast_rag::FastRag;
use phoneme::{Phoneme, get_phoneme_info};

pub fn parse_word_list(text: &str) -> Vec<String> {
    text.split([',', '，', '\n', '\r'])
        .map(str::trim)
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

pub fn count_words(text: &str) -> usize {
    text.split([',', '，', '\n', '\r'])
        .filter(|word| !word.trim().is_empty())
        .count()
}

pub struct HotwordIndex {
    rag: FastRag,
}

impl HotwordIndex {
    pub fn new(hotword_text: &str, threshold: f64) -> Self {
        let mut by_name: Vec<(String, Vec<Vec<Phoneme>>)> = Vec::new();
        for word in parse_word_list(hotword_text) {
            let seq = get_phoneme_info(&word, true);

            if !seq.is_empty() {
                by_name.push((word, vec![seq]));
            }
        }
        let mut rag = FastRag::new(threshold);
        rag.add_hotwords(
            by_name
                .iter()
                .map(|(name, seqs)| (name.as_str(), seqs.as_slice())),
        );
        Self { rag }
    }

    pub fn hotword_count(&self) -> usize {
        self.rag.hotword_count()
    }

    pub fn len(&self) -> usize {
        self.rag.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rag.is_empty()
    }

    pub fn recall(&self, text: &str, top_k: usize) -> Vec<(String, f64)> {
        if text.is_empty() || self.rag.is_empty() {
            return Vec::new();
        }
        let hits = self.rag.search(&get_phoneme_info(text, true), 0);
        let mut best: Vec<(String, f64)> = Vec::new();
        for (hotword, score, _end_pos) in hits {
            match best.iter_mut().find(|(word, _)| *word == hotword) {
                Some(slot) => slot.1 = slot.1.max(score),
                None => best.push((hotword, score)),
            }
        }
        best.sort_by(|a, b| b.1.total_cmp(&a.1));
        best.truncate(top_k);
        best
    }
}

pub fn context_line(words: &[String]) -> String {
    if words.is_empty() {
        return String::new();
    }
    format!("Vocabulary: {}.", words.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recall_finds_a_hotword_from_a_misheard_transcript() {
        let index = HotwordIndex::new("窦神归来\n柳宗元\n", 0.85);
        let hits = index.recall("今天讲逗神归来的故事", 20);
        assert_eq!(
            hits.first().map(|(word, _)| word.as_str()),
            Some("窦神归来"),
            "同音误写必须召回：{hits:?}"
        );
    }

    #[test]
    fn unrelated_text_recalls_nothing() {
        let index = HotwordIndex::new("窦神归来\n柳宗元\n", 0.85);
        assert!(index.recall("今天天气不错", 20).is_empty());
    }

    #[test]
    fn recall_is_deduped_and_descending() {
        let index = HotwordIndex::new("Cloud\nCloud\n", 0.55);
        let hits = index.recall("use cloud models here", 10);
        assert_eq!(hits.len(), 1, "同一个词重复写不该算两条：{hits:?}");
        assert_eq!(hits[0].0, "Cloud");

        let two = HotwordIndex::new("Cloud\nClaude\n", 0.55);
        let scores: Vec<f64> = two
            .recall("cloud claude", 10)
            .iter()
            .map(|(_, s)| *s)
            .collect();
        assert!(scores.len() >= 2, "样本要能召回两条才有意义：{scores:?}");
        assert!(
            scores.windows(2).all(|w| w[0] >= w[1]),
            "必须降序：{scores:?}"
        );
    }

    #[test]
    fn recall_honours_top_k() {
        let hot = "甲一\n甲二\n甲三\n甲四\n甲五\n";
        let index = HotwordIndex::new(hot, 0.3);
        assert_eq!(index.recall("甲一甲二甲三甲四甲五", 2).len(), 2);
    }

    #[test]
    fn empty_hotword_text_is_inert() {
        let index = HotwordIndex::new("", 0.85);
        assert!(index.is_empty());
        assert!(index.recall("随便什么", 10).is_empty());
    }

    #[test]
    fn words_that_phonemize_to_nothing_are_skipped() {
        let index = HotwordIndex::new("。。。\n\n  \n窦神归来\n", 0.85);
        assert_eq!(index.len(), 1, "只应留下能音素化的那条");
    }

    #[test]
    fn line_endings_are_handled() {
        assert_eq!(parse_word_list("甲\n乙\n"), ["甲", "乙"]);
        assert_eq!(parse_word_list("甲\r\n乙\r\n"), ["甲", "乙"]);
        assert_eq!(parse_word_list("甲\r乙\r"), ["甲", "乙"]);
        assert_eq!(parse_word_list("  甲  \n\n乙"), ["甲", "乙"]);
    }

    #[test]
    fn commas_and_newlines_split_alike() {
        assert_eq!(parse_word_list("甲,乙,丙"), ["甲", "乙", "丙"]);
        assert_eq!(parse_word_list("甲，乙，丙"), ["甲", "乙", "丙"]);
        assert_eq!(parse_word_list("甲, 乙，丙\n丁"), ["甲", "乙", "丙", "丁"]);

        assert_eq!(parse_word_list(",甲,,乙,"), ["甲", "乙"]);
        assert_eq!(parse_word_list("  ,  ,  "), Vec::<String>::new());
        assert_eq!(parse_word_list(""), Vec::<String>::new());
    }

    #[test]
    fn count_matches_parse() {
        for text in [
            "",
            "   ",
            "甲",
            "甲,乙",
            "甲，乙,丙\n丁",
            ",甲,,乙,",
            "甲\r\n乙\r\n",
        ] {
            assert_eq!(
                count_words(text),
                parse_word_list(text).len(),
                "text={text:?}"
            );
        }
    }

    #[test]
    fn context_line_format_and_empty_contract() {
        assert_eq!(
            context_line(&["窦神归来".to_string(), "API".to_string()]),
            "Vocabulary: 窦神归来, API."
        );
        assert_eq!(
            context_line(&[
                "Machine Translation".to_string(),
                "A+".to_string(),
                "GPU".to_string()
            ]),
            "Vocabulary: Machine Translation, A+, GPU."
        );
        assert_eq!(context_line(&[]), "", "空召回必须留空，不能造假词表");
    }
}

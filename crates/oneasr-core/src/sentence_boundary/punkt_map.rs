const POSITION_TOLERANCE: usize = 3;

pub(super) fn map_sentence_boundaries_to_word_indices<U: super::semantic::UnitText + ?Sized>(
    text: &str,
    sentences: &[&str],
    units: &U,
) -> Vec<usize> {
    if units.unit_count() == 0 || sentences.len() <= 1 {
        return Vec::new();
    }

    let word_end_positions = compute_word_end_positions(text, units);

    let sentence_end_positions = compute_sentence_end_positions(text, sentences);

    let mut result = Vec::with_capacity(sentence_end_positions.len());
    let mut word_idx = 0usize;

    for &sent_end in &sentence_end_positions {
        while word_idx < word_end_positions.len()
            && word_end_positions[word_idx] < sent_end.saturating_sub(POSITION_TOLERANCE)
        {
            word_idx += 1;
        }

        let mut best_idx: Option<usize> = None;
        let mut best_diff = usize::MAX;
        let mut probe = word_idx;
        while probe < word_end_positions.len() {
            let diff = word_end_positions[probe].abs_diff(sent_end);
            if diff <= POSITION_TOLERANCE && diff < best_diff {
                best_idx = Some(probe);
                best_diff = diff;
            }

            if word_end_positions[probe] > sent_end + POSITION_TOLERANCE {
                break;
            }
            probe += 1;
        }

        if let Some(idx) = best_idx {
            if result.last() != Some(&idx) {
                result.push(idx);
            }

            word_idx = idx + 1;
        }
    }

    if result.last() == Some(&(units.unit_count() - 1)) {
        result.pop();
    }

    result
}

fn compute_word_end_positions<U: super::semantic::UnitText + ?Sized>(
    text: &str,
    units: &U,
) -> Vec<usize> {
    let mut positions = Vec::with_capacity(units.unit_count());
    let mut search_from = 0usize;

    for i in 0..units.unit_count() {
        let trimmed = units.unit(i).unwrap_or_default().trim();
        if trimmed.is_empty() {
            positions.push(search_from);
            continue;
        }
        match text[search_from..].find(trimmed) {
            Some(rel_pos) => {
                let abs_start = search_from + rel_pos;
                let abs_end = abs_start + trimmed.len();
                positions.push(abs_end);
                search_from = abs_end;
            }
            None => {
                positions.push(search_from);
            }
        }
    }

    positions
}

fn compute_sentence_end_positions(text: &str, sentences: &[&str]) -> Vec<usize> {
    let mut positions = Vec::with_capacity(sentences.len());
    let mut search_from = 0usize;

    for sent in sentences.iter().take(sentences.len().saturating_sub(1)) {
        let trimmed = sent.trim();
        if trimmed.is_empty() {
            continue;
        }
        match text[search_from..].find(trimmed) {
            Some(rel_pos) => {
                let abs_start = search_from + rel_pos;
                let abs_end = abs_start + trimmed.len();
                positions.push(abs_end);
                search_from = abs_end;
            }
            None => {
                let abs_end = search_from + sent.len();
                positions.push(abs_end);
                search_from = abs_end;
            }
        }
    }

    positions
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_words(texts: &[&'static str]) -> Vec<&'static str> {
        texts.to_vec()
    }

    #[test]
    fn maps_simple_two_sentences() {
        let words = make_words(&["Hello", "world.", "Hi", "there."]);
        let text = "Hello world. Hi there.";
        let sentences: Vec<&str> = vec!["Hello world.", "Hi there."];

        let splits = map_sentence_boundaries_to_word_indices(text, &sentences, &words[..]);

        assert_eq!(splits, vec![1]);
    }

    #[test]
    fn maps_three_sentences() {
        let words = make_words(&["No.", "The", "answer", "is", "no.", "Next", "one."]);
        let text = "No. The answer is no. Next one.";
        let sentences: Vec<&str> = vec!["No.", "The answer is no.", "Next one."];

        let splits = map_sentence_boundaries_to_word_indices(text, &sentences, &words[..]);

        assert_eq!(splits, vec![0, 4]);
    }

    #[test]
    fn handles_single_sentence_no_split() {
        let words = make_words(&["Hello", "world."]);
        let text = "Hello world.";
        let sentences: Vec<&str> = vec!["Hello world."];

        let splits = map_sentence_boundaries_to_word_indices(text, &sentences, &words[..]);
        assert!(splits.is_empty());
    }

    #[test]
    fn handles_abbreviation_no_split() {
        let words = make_words(&["Mr.", "Smith", "went", "home."]);
        let text = "Mr. Smith went home.";
        let sentences: Vec<&str> = vec!["Mr. Smith went home."];

        let splits = map_sentence_boundaries_to_word_indices(text, &sentences, &words[..]);
        assert!(splits.is_empty());
    }
}

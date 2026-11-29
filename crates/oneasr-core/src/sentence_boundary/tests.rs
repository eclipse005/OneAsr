//! Sentence-boundary tests: the corpus of transcript shapes the pipeline has to
//! survive.

use super::WordTokenDto;
use super::{BoundaryDecisionKind, build_micro_chunks, build_source_sentences_from_words};
use crate::subtitle::text_rules::ends_with_terminal_punctuation;

/// Deterministic spans for the span-shape tests: semantic pre-split only, with
/// no DP layout. Test-only helper, deliberately kept out of the production
/// module so `mod.rs` holds nothing `#[cfg(test)]`-gated.
fn build_deterministic_sentence_spans(words: &[WordTokenDto]) -> Vec<(usize, usize)> {
    let split_points = super::semantic::build_deterministic_split_points(words);
    super::semantic::split_points_to_spans(words.len(), &split_points)
}

fn w(index: usize, text: &str) -> WordTokenDto {
    let start = index as f64 * 0.5;
    WordTokenDto {
        start,
        end: start + 0.3,
        word: text.to_string(),
    }
}

/// Mirrors the production `MIN_FRAGMENT_UNITS` floor (boundary_rules.rs).
const MIN_FRAGMENT_WORDS: usize = 3;

fn request(words: Vec<WordTokenDto>) -> super::SentenceBoundaryRequest {
    request_with_lang_and_preset(words, "en", "standard")
}

fn request_with_lang_and_preset(
    words: Vec<WordTokenDto>,
    source_lang: &str,
    subtitle_length_preset: &str,
) -> super::SentenceBoundaryRequest {
    request_with_lang_preset_and_layout(words, source_lang, subtitle_length_preset)
}

fn request_with_lang_preset_and_layout(
    words: Vec<WordTokenDto>,
    source_lang: &str,
    subtitle_length_preset: &str,
) -> super::SentenceBoundaryRequest {
    request_with_vad(words, source_lang, subtitle_length_preset, Vec::new())
}

fn request_with_vad(
    words: Vec<WordTokenDto>,
    source_lang: &str,
    subtitle_length_preset: &str,
    vad_speech_segments: Vec<(f64, f64)>,
) -> super::SentenceBoundaryRequest {
    super::SentenceBoundaryRequest {
        task_id: "task-1".to_string(),
        media_path: "demo.mp4".to_string(),
        source_lang: source_lang.to_string(),
        subtitle_length_preset: subtitle_length_preset.to_string(),
        words,
        vad_speech_segments,
    }
}

#[test]
fn deterministic_spans_split_on_terminal_punctuation() {
    let words = vec![
        w(0, "Hello"),
        w(1, "world."),
        w(2, "Next"),
        w(3, "sentence?"),
    ];

    let spans = build_deterministic_sentence_spans(&words);

    assert_eq!(spans, vec![(0, 1), (2, 3)]);
}

#[test]
fn overlong_terminal_sentence_stays_intact_until_terminal_punctuation() {
    let words = "All right, in this video, we're going to be talking about daily review habits and how they affect your focus and your planning mindset."
        .split_whitespace()
        .enumerate()
        .map(|(index, token)| w(index, token))
        .collect::<Vec<_>>();

    let spans = build_deterministic_sentence_spans(&words);

    assert_eq!(spans, vec![(0, words.len() - 1)]);
}

#[test]
fn soft_punctuation_does_not_create_extra_step2_split() {
    let words = (0..45)
        .map(|index| {
            let token = if index == 29 { "checkpoint," } else { "word" };
            w(index, token)
        })
        .collect::<Vec<_>>();

    let spans = build_deterministic_sentence_spans(&words);

    assert_eq!(spans, vec![(0, 44)]);
}

#[test]
fn duration_fallback_does_not_split_without_hard_pause() {
    let words = (0..30)
        .map(|index| WordTokenDto {
            start: index as f64,
            end: index as f64 + 0.2,
            word: format!("w{index}"),
        })
        .collect::<Vec<_>>();

    let spans = build_deterministic_sentence_spans(&words);

    assert_eq!(spans, vec![(0, 29)]);
}

#[test]
fn long_unpunctuated_runs_stay_intact_without_hard_pause() {
    let words = (0..45)
        .map(|index| w(index, &format!("w{index}")))
        .collect::<Vec<_>>();

    let spans = build_deterministic_sentence_spans(&words);

    assert_eq!(spans, vec![(0, 44)]);
}

#[test]
fn long_missing_punctuation_span_stays_intact_for_later_llm_layout() {
    let text = "It's something I've been trying to do every week just to get a good idea of how I'm performing against the reference list of literally reviewing every high quality example that I see because sometimes your execution slips, you might skip examples due to hesitation or maybe you choose weaker examples because you're not thinking straight.";
    let words = text
        .split_whitespace()
        .enumerate()
        .map(|(index, token)| w(index, token))
        .collect::<Vec<_>>();

    let spans = build_deterministic_sentence_spans(&words);
    let texts = spans
        .iter()
        .map(|(start, end)| {
            super::join_words(words[*start..=*end].iter().map(|word| word.word.as_str()))
        })
        .collect::<Vec<_>>();

    assert_eq!(texts, vec![text.to_string()]);
}

#[test]
fn terminal_punctuation_still_splits_long_runs() {
    let text = "This long sentence has no useful internal punctuation it keeps running through several separate ideas the recognizer only produced a final period";
    let mut words = text
        .split_whitespace()
        .enumerate()
        .map(|(index, token)| w(index, token))
        .collect::<Vec<_>>();
    words[6].word = "punctuation.".to_string();

    let spans = build_deterministic_sentence_spans(&words);

    assert_eq!(spans, vec![(0, 6), (7, words.len() - 1)]);
}

#[test]
fn broad_terminal_punctuation_splits_step2_sentences() {
    // Both marks are honoured: the fullwidth period through the period
    // fallback, the top-level interrobang because `Again` opens a new
    // sentence and nothing proves the `⁉` sits inside a quotation.
    let words = vec![w(0, "你好．"), w(1, "Next⁉"), w(2, "Again")];

    let spans = build_deterministic_sentence_spans(&words);

    assert_eq!(spans, vec![(0, 0), (1, 1), (2, 2)]);
}

#[test]
fn abbreviation_terminal_punctuation_does_not_split_step2_sentence() {
    let words = vec![w(0, "Mr."), w(1, "Smith"), w(2, "arrived.")];

    let spans = build_deterministic_sentence_spans(&words);

    assert_eq!(spans, vec![(0, 2)]);
}

#[test]
fn single_letter_enumeration_token_forces_step2_split() {
    // Reproduces the "step one B. So ..." regression: a single-letter dotted
    // token is NOT a name initial — it's a spoken enumeration end. The `.`
    // must force a split, and the following capitalized sentence becomes its
    // own span.
    let words = vec![
        w(0, "step"),
        w(1, "one"),
        w(2, "B."),
        w(3, "So"),
        w(4, "let's"),
        w(5, "go."),
    ];

    let spans = build_deterministic_sentence_spans(&words);

    assert_eq!(spans, vec![(0, 2), (3, 5)]);
}

#[test]
fn consecutive_single_letter_initials_chain_only_protects_internal_pairs() {
    // "J. K. Rowling" — the chain J.→K. is protected (both single-letter), so
    // no split between them. But K.→Rowling is NOT protected (Rowling is a
    // normal word), so K. is treated as an isolated terminal and splits.
    // This is the intended design: single-letter protection is pairwise, so
    // the *internal* bond of an initial chain holds, but a trailing isolated
    // initial still acts as a sentence end. Real ASR rarely emits initial
    // chains, so the common case ("step one B.") splits correctly.
    let words = vec![w(0, "J."), w(1, "K."), w(2, "Rowling")];

    let spans = build_deterministic_sentence_spans(&words);

    assert_eq!(spans, vec![(0, 1), (2, 2)]);
}

#[test]
fn short_unpunctuated_fragment_merges_into_next_punctuated_sentence() {
    let words = vec![w(0, "well"), w(1, "let's"), w(2, "start.")];

    let spans = build_deterministic_sentence_spans(&words);

    assert_eq!(spans, vec![(0, 2)]);
}

#[test]
fn hard_pause_does_not_split_short_sentence_without_punctuation() {
    // VAD detects a silence gap, but the sentence is short (2 words, well under
    // the length budget). After the DP rewrite, a sentence under budget is
    // NEVER split even with a VAD pause — preventing the Orderblock-style
    // mid-sentence fragmentation.
    let words = vec![
        WordTokenDto {
            start: 0.0,
            end: 0.2,
            word: "Okay".to_string(),
        },
        WordTokenDto {
            start: 2.4,
            end: 2.7,
            word: "next".to_string(),
        },
    ];

    // semantic.rs no longer hard-splits on VAD (only terminal punctuation).
    let split_points = super::semantic::build_deterministic_split_points(&words);
    assert!(
        split_points.is_empty(),
        "short sentence with VAD pause must not be hard-split"
    );
    let spans = super::split_points_to_spans(words.len(), &split_points);
    assert_eq!(spans, vec![(0, 1)]);
}

/// Force ranking: soft clause punct outranks ending on JA particles.
#[test]
fn japanese_force_prefers_clause_punct_over_particle_end() {
    // Short cap 16 (= Force ceiling). Interior 、 must win over packing onto は/を.
    let tokens = [
        "第二次世界大戦当時、",
        "ナチスドイツは",
        "大戦車自走砲とする",
        "改造で成功を",
        "収めました。",
    ];
    // Char-level-ish tokens with an early comma in a long fused span:
    let chars: Vec<String> =
        "第二次世界大戦当時、ナチスドイツは大戦車自走砲とする改造でそこそこの成功作業を収めました"
            .chars()
            .map(|c| c.to_string())
            .collect();
    let words = chars
        .iter()
        .enumerate()
        .map(|(i, t)| w(i, t))
        .collect::<Vec<_>>();

    let response =
        build_source_sentences_from_words(request_with_lang_and_preset(words, "ja", "short"))
            .expect("step2 should build japanese sentences");
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert!(
        texts.len() >= 2,
        "Force must split the overlong JA span: {texts:?}"
    );
    // Prefer cutting at 、 rather than ending a non-final cue on a particle.
    let non_final = &texts[..texts.len() - 1];
    assert!(
        non_final
            .iter()
            .any(|t| t.ends_with('、') || t.ends_with('，')),
        "Force should prefer clause punct; cues={texts:?}"
    );
    for t in non_final {
        let last = t.chars().last().unwrap_or_default();
        assert!(
            !matches!(
                last,
                'は' | 'が' | 'を' | 'に' | 'の' | 'と' | 'で' | 'も' | 'へ' | 'や'
            ),
            "Force must not end a cue on a JA particle when punct exists: {t:?}"
        );
    }
    let _ = tokens; // keep sample wording nearby for readers
}

#[test]
fn force_cuts_over_budget_without_punct_stay_under_ceiling() {
    // No clause punct: Force still hard-caps at the Short preset (not particle-ranked).
    let tokens = [
        "それ",
        "は",
        "とても",
        "面白い",
        "話で",
        "本当に",
        "感動した",
        "昨日から",
        "何度も",
        "繰り返し",
        "考えている",
    ];
    let words = tokens
        .iter()
        .enumerate()
        .map(|(i, t)| w(i, t))
        .collect::<Vec<_>>();
    let response =
        build_source_sentences_from_words(request_with_lang_and_preset(words, "ja", "short"))
            .expect("step2 should build japanese sentences");
    let joined = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect::<Vec<_>>()
        .join("");
    assert_eq!(
        joined,
        "それはとても面白い話で本当に感動した昨日から何度も繰り返し考えている"
    );
    assert!(
        response.translation_sentences.len() >= 2,
        "must Force-split: {:?}",
        response
            .translation_sentences
            .iter()
            .map(|s| &s.text)
            .collect::<Vec<_>>()
    );
    for s in &response.translation_sentences {
        // Watchability may re-glue within quality grace; stay near Short ceiling.
        assert!(
            s.text.chars().count() <= 22,
            "cue over Force/watchability band: {:?}",
            s.text
        );
    }
}

#[test]
fn chinese_force_prefers_comma_not_de_le_zhe_ending() {
    // Over Short (16) with an early comma: must cut at ， not after 的/了/着.
    let text = "如果没有他们的存在，地球的温度就可能降到零下十五摄氏度左右了";
    let words = text
        .chars()
        .enumerate()
        .map(|(i, c)| w(i, &c.to_string()))
        .collect::<Vec<_>>();
    let response =
        build_source_sentences_from_words(request_with_lang_and_preset(words, "zh", "short"))
            .expect("zh force");
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert!(texts.len() >= 2, "expected Force split: {texts:?}");
    let non_final = &texts[..texts.len() - 1];
    assert!(
        non_final
            .iter()
            .any(|t| t.ends_with('，') || t.ends_with(',')),
        "Force should cut at comma; cues={texts:?}"
    );
    for t in non_final {
        let last = t.chars().last().unwrap_or_default();
        assert!(
            !matches!(last, '的' | '了' | '着'),
            "Force must not end on 的/了/着 when comma exists: {t:?}"
        );
    }
}

/// の is a linker to the following head. Force-cut must not split
/// `新世代の | 選手たち` even when the span is over the short cap.
#[test]
fn japanese_open_genitive_stays_with_head_noun() {
    let tokens = [
        "とても",
        "可愛い",
        "新世代の",
        "選手たち",
        "が",
        "今日",
        "試合",
        "で",
        "活躍した",
    ];
    let words = tokens
        .iter()
        .enumerate()
        .map(|(i, t)| w(i, t))
        .collect::<Vec<_>>();
    let response =
        build_source_sentences_from_words(request_with_lang_and_preset(words, "ja", "short"))
            .expect("step2 should build japanese sentences");
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    let joined = texts.join("");
    assert_eq!(joined, "とても可愛い新世代の選手たちが今日試合で活躍した");
    for (i, text) in texts.iter().enumerate() {
        if text.ends_with('の') {
            let next = texts.get(i + 1).copied().unwrap_or("");
            assert!(
                next.is_empty()
                    || next.starts_with('は')
                    || next.starts_with('が')
                    || next.starts_with('を')
                    || next.starts_with('に')
                    || next.starts_with('で'),
                "open genitive split: {text:?} | {next:?}"
            );
        }
    }
    assert!(
        texts.iter().any(|t| t.contains("新世代の選手")),
        "head noun must stay with の, got {texts:?}"
    );
    for text in &texts {
        let trimmed = text.trim_start();
        assert!(
            !trimmed.starts_with('の')
                && !trimmed.starts_with('は')
                && !trimmed.starts_with('が')
                && !trimmed.starts_with('を'),
            "cue must not start with a bound particle: {text:?}"
        );
    }
}

#[test]
fn japanese_does_not_start_cue_with_no() {
    let tokens = [
        "とても",
        "可愛い",
        "Z世代",
        "の",
        "選手",
        "たちが",
        "番組",
        "徹底分析",
        "で挑む",
    ];
    let words = tokens
        .iter()
        .enumerate()
        .map(|(i, t)| w(i, t))
        .collect::<Vec<_>>();
    let response =
        build_source_sentences_from_words(request_with_lang_and_preset(words, "ja", "standard"))
            .expect("step2");
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    for text in &texts {
        assert!(
            !text.trim_start().starts_with('の'),
            "line-start の: {texts:?}"
        );
    }
    let joined = texts.join("");
    assert!(
        joined.contains("Z世代の"),
        "の should stay with the left or the NP, got {texts:?}"
    );
}

#[test]
fn japanese_katakana_name_run_does_not_split() {
    let tokens = [
        "世界一",
        "可愛い",
        "プリンセス",
        "キャニオン",
        "です",
        "皆さん",
        "こんにちは",
        "よろしくお願いします",
    ];
    let words = tokens
        .iter()
        .enumerate()
        .map(|(i, t)| w(i, t))
        .collect::<Vec<_>>();
    let response =
        build_source_sentences_from_words(request_with_lang_and_preset(words, "ja", "short"))
            .expect("step2");
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    let joined = texts.join("|");
    assert!(
        !joined.contains("プリンセス|") && texts.iter().any(|t| t.contains("プリンセスキャニオン")),
        "katakana run split: {texts:?}"
    );
}

#[test]
fn japanese_splits_after_desu_masu_instead_of_packing() {
    let tokens = [
        "私は",
        "毎日",
        "学校に",
        "行きます",
        "それから",
        "友達と",
        "一緒に",
        "昼ご飯を",
        "食べます",
        "本当に",
        "楽しいです",
    ];
    let words = tokens
        .iter()
        .enumerate()
        .map(|(i, t)| w(i, t))
        .collect::<Vec<_>>();
    let response =
        build_source_sentences_from_words(request_with_lang_and_preset(words, "ja", "standard"))
            .expect("step2");
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert!(
        texts.len() >= 2,
        "です/ます should split a spoken paragraph: {texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|t| t.ends_with("行きます") || t.ends_with("ます")),
        "a cue should end at ます: {texts:?}"
    );
    assert!(
        !texts.iter().any(|t| t.contains("行きますそれから")),
        "must not pack across ます: {texts:?}"
    );
}

#[test]
fn japanese_watchability_does_not_reglue_desu_into_next_clause() {
    // Short です cue (orphan-sized) must not be glued onto the next sentence.
    let words = vec![
        WordTokenDto {
            start: 0.0,
            end: 0.3,
            word: "私は".into(),
        },
        WordTokenDto {
            start: 0.3,
            end: 0.7,
            word: "学生です".into(),
        },
        WordTokenDto {
            start: 0.72,
            end: 1.1,
            word: "今日から".into(),
        },
        WordTokenDto {
            start: 1.1,
            end: 1.4,
            word: "新しい".into(),
        },
        WordTokenDto {
            start: 1.4,
            end: 1.8,
            word: "学校に".into(),
        },
        WordTokenDto {
            start: 1.8,
            end: 2.3,
            word: "通います".into(),
        },
    ];
    let response =
        build_source_sentences_from_words(request_with_lang_and_preset(words, "ja", "standard"))
            .expect("step2");
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert!(
        !texts.iter().any(|t| t.contains("学生です今日")),
        "です clause must stay split: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.ends_with("です")),
        "a cue should end at です: {texts:?}"
    );
}

#[test]
fn japanese_hou_ga_ii_stays_together() {
    let tokens = [
        "もっと",
        "早めた",
        "方が",
        "いい",
        "と",
        "思います",
        "それから",
        "みんなで",
        "準備を",
        "始めましょう",
    ];
    let words = tokens
        .iter()
        .enumerate()
        .map(|(i, t)| w(i, t))
        .collect::<Vec<_>>();
    let response =
        build_source_sentences_from_words(request_with_lang_and_preset(words, "ja", "standard"))
            .expect("step2");
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    let joined = texts.join("|");
    assert!(
        !joined.contains("方が|いい") && texts.iter().any(|t| t.contains("方がいい")),
        "方がいい must stay one predicate: {texts:?}"
    );
}

#[test]
fn japanese_splits_before_minasan_even_when_short() {
    let tokens = ["続々", "登場", "皆", "さん", "こんにちは"];
    let words = tokens
        .iter()
        .enumerate()
        .map(|(i, t)| w(i, t))
        .collect::<Vec<_>>();
    let response =
        build_source_sentences_from_words(request_with_lang_and_preset(words, "ja", "standard"))
            .expect("step2");
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert!(
        !texts.iter().any(|t| t.contains("登場皆さん")),
        "皆さん starts a new move even under the cap: {texts:?}"
    );
}

#[test]
fn japanese_does_not_pack_ano_after_masu() {
    let tokens = ["聞い", "た", "こと", "あり", "ます", "あの", "木原", "さん"];
    let words = tokens
        .iter()
        .enumerate()
        .map(|(i, t)| w(i, t))
        .collect::<Vec<_>>();
    let response =
        build_source_sentences_from_words(request_with_lang_and_preset(words, "ja", "standard"))
            .expect("step2");
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert!(
        !texts.iter().any(|t| t.contains("ますあの")),
        "ます must close before あの: {texts:?}"
    );
}

#[test]
fn japanese_splits_before_minasan_turn() {
    let tokens = [
        "今夜",
        "新キャラクター",
        "続々",
        "登場",
        "皆さん",
        "こんにちは",
        "よろしくお願いします",
    ];
    let words = tokens
        .iter()
        .enumerate()
        .map(|(i, t)| w(i, t))
        .collect::<Vec<_>>();
    let response =
        build_source_sentences_from_words(request_with_lang_and_preset(words, "ja", "standard"))
            .expect("step2");
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert!(
        !texts.iter().any(|t| t.contains("登場皆さん")),
        "must split before 皆さん: {texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|t| t.starts_with("皆さん") || t.starts_with("こんにちは")),
        "address/greeting should start a cue: {texts:?}"
    );
}

#[test]
fn japanese_node_stays_on_the_previous_line() {
    let tokens = [
        "今日は",
        "雨",
        "なので",
        "試合は",
        "中止になりました",
        "次は",
        "室内で",
        "練習します",
    ];
    let words = tokens
        .iter()
        .enumerate()
        .map(|(i, t)| w(i, t))
        .collect::<Vec<_>>();
    let response =
        build_source_sentences_from_words(request_with_lang_and_preset(words, "ja", "standard"))
            .expect("step2");
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    for text in &texts {
        assert!(
            !text.trim_start().starts_with("なので") && !text.trim_start().starts_with("ので"),
            "ので/なので must not start a cue: {texts:?}"
        );
    }
}

#[test]
fn japanese_time_glue_does_not_hide_hai_turn() {
    // 0ms between ぜひ and はい must not pack the new move onto the previous line.
    let tokens = [
        "今夜",
        "新情報",
        "盛り",
        "だくさん",
        "シンデレラ",
        "参戦",
        "ぜひ",
        "はい",
        "見て",
        "ほしい",
        "です",
        "可愛い",
        "選手が",
        "登場します",
    ];
    let words = tokens
        .iter()
        .enumerate()
        .map(|(i, t)| WordTokenDto {
            start: i as f64 * 0.08,
            end: i as f64 * 0.08,
            word: (*t).to_string(),
        })
        .collect::<Vec<_>>();
    let response =
        build_source_sentences_from_words(request_with_lang_and_preset(words, "ja", "standard"))
            .expect("step2");
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    let joined = texts.join("|");
    assert!(
        !joined.contains("盛り|だくさん") && texts.iter().any(|t| t.contains("盛りだくさん")),
        "盛りだくさん must stay one word: {texts:?}"
    );
    assert!(
        !texts.iter().any(|t| t.contains("ぜひはい")),
        "はい turn must split: {texts:?}"
    );
}

#[test]
fn japanese_suru_compound_and_minasan_stay_together() {
    let tokens = [
        "思い当たる",
        "人対",
        "する",
        "クイーンは",
        "続々",
        "登場",
        "皆",
        "さん",
        "こんにちは",
        "よろしくお願いします",
    ];
    let words = tokens
        .iter()
        .enumerate()
        .map(|(i, t)| w(i, t))
        .collect::<Vec<_>>();
    let response =
        build_source_sentences_from_words(request_with_lang_and_preset(words, "ja", "standard"))
            .expect("step2");
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    let joined = texts.join("|");
    assert!(
        !joined.contains("対|する") && texts.iter().any(|t| t.contains("対する")),
        "対する must stay one verb: {texts:?}"
    );
    assert!(
        !joined.contains("皆|さん") && texts.iter().any(|t| t.contains("皆さん")),
        "皆さん must stay one address: {texts:?}"
    );
}

#[test]
fn japanese_masu_ha_i_is_hai_not_particle() {
    let tokens = [
        "紹介",
        "したい",
        "と",
        "思っ",
        "て",
        "ます",
        "は",
        "いじゃあ",
        "ぜひ",
        "お願いします",
    ];
    let words = tokens
        .iter()
        .enumerate()
        .map(|(i, t)| w(i, t))
        .collect::<Vec<_>>();
    let response =
        build_source_sentences_from_words(request_with_lang_and_preset(words, "ja", "standard"))
            .expect("step2");
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert!(
        texts
            .iter()
            .any(|t| t.ends_with("ます") || t.ends_with("てます")),
        "ます should close the clause: {texts:?}"
    );
    assert!(
        !texts.iter().any(|t| t.contains("ますは")),
        "は of はい must not stick to ます: {texts:?}"
    );
}

#[test]
fn japanese_split_mashita_closes_the_clause() {
    let tokens = [
        "始まり",
        "まし",
        "た",
        "ラスト",
        "コール",
        "皆",
        "さん",
        "よろしく",
        "お願いします",
    ];
    let words = tokens
        .iter()
        .enumerate()
        .map(|(i, t)| w(i, t))
        .collect::<Vec<_>>();
    let response =
        build_source_sentences_from_words(request_with_lang_and_preset(words, "ja", "standard"))
            .expect("step2");
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert!(
        !texts.iter().any(|t| t.contains("ましたラスト")),
        "ました must close before ラストコール: {texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|t| t.contains("始まりました") || t.ends_with("た")),
        "始まりました should stay one copula: {texts:?}"
    );
}

#[test]
fn japanese_desu_ka_stays_together() {
    let tokens = [
        "今日は",
        "いい",
        "天気",
        "です",
        "か",
        "そう",
        "です",
        "ね",
        "これから",
        "出かけます",
    ];
    let words = tokens
        .iter()
        .enumerate()
        .map(|(i, t)| w(i, t))
        .collect::<Vec<_>>();
    let response =
        build_source_sentences_from_words(request_with_lang_and_preset(words, "ja", "standard"))
            .expect("step2");
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    let joined = texts.join("|");
    assert!(
        !joined.contains("です|か") && texts.iter().any(|t| t.contains("ですか")),
        "ですか is one question: {texts:?}"
    );
}

#[test]
fn japanese_te_kudasai_stays_together() {
    let tokens = [
        "ちょっと",
        "待って",
        "ください",
        "それから",
        "詳しく",
        "説明します",
    ];
    let words = tokens
        .iter()
        .enumerate()
        .map(|(i, t)| w(i, t))
        .collect::<Vec<_>>();
    let response =
        build_source_sentences_from_words(request_with_lang_and_preset(words, "ja", "standard"))
            .expect("step2");
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    let joined = texts.join("|");
    assert!(
        !joined.contains("待って|ください") && texts.iter().any(|t| t.contains("待ってください")),
        "てください is one request: {texts:?}"
    );
}

#[test]
fn asr_split_digits_are_glued_before_layout() {
    let words = ["自称", "1", "4歳", "です"]
        .iter()
        .enumerate()
        .map(|(i, t)| w(i, t))
        .collect::<Vec<_>>();
    let response =
        build_source_sentences_from_words(request_with_lang_and_preset(words, "ja", "standard"))
            .expect("step2");
    let joined = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect::<Vec<_>>()
        .join("");
    assert_eq!(joined, "自称14歳です");
    assert!(!joined.contains("1 4"));
}

/// VAD quality cut inside the grace band: 13 words (≤ 12+2) with a real
/// VAD pause → quality mode splits at the pause instead of keeping whole.
#[test]
fn vad_pause_is_a_quality_cut_in_grace_band() {
    let mut words: Vec<WordTokenDto> = (0..13)
        .map(|i| {
            let t = i as f64;
            let (start, end) = if i < 7 {
                (t, t + 0.4)
            } else {
                (t + 1.5, t + 1.9)
            };
            WordTokenDto {
                start,
                end,
                word: format!("w{i}"),
            }
        })
        .collect();
    // Give the DP a non-function-word token list and a VAD silence [6.4, 8.5].
    for wd in words.iter_mut() {
        wd.word = "word".to_string();
    }
    let response = build_source_sentences_from_words(request_with_vad(
        words,
        "en",
        "short",
        vec![(0.0, 6.4), (8.5, 14.4)],
    ))
    .expect("step2 should build sentences");

    assert_eq!(
        response.sentence_total, 2,
        "13-word grace span with a VAD pause should split at the pause"
    );
    assert_eq!(
        response.translation_sentences[0]
            .text
            .split_whitespace()
            .count(),
        7
    );
}

/// Grace band without any good cut keeps the whole (slightly over) line —
/// readability over length precision (ported EggTranslate behavior).
#[test]
fn grace_band_keeps_whole_line_without_good_cut() {
    // 13 words (≤ 12 + 2 grace), no punctuation/connectors/pauses → quality
    // mode has no good cut → the whole line stays intact.
    let tokens = [
        "alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta", "iota", "kappa",
        "lambda", "mu", "nu",
    ];
    let words = tokens
        .iter()
        .enumerate()
        .map(|(i, t)| w(i, t))
        .collect::<Vec<_>>();
    let response =
        build_source_sentences_from_words(request_with_lang_and_preset(words, "en", "short"))
            .expect("step2 should build sentences");

    assert_eq!(response.sentence_total, 1);
}

/// Force-mode cuts must never land right after a function word, even when the
/// length budget demands a split ("I want to go to the market | and buy...").
#[test]
fn force_cuts_never_dangle_function_words() {
    // 13 words within grace (14): quality mode; the connector "and" gives a
    // good cut before it; cutting after "to"/"the"/"market" must NOT occur.
    let tokens = [
        "I",
        "want",
        "to",
        "go",
        "to",
        "the",
        "market",
        "and",
        "buy",
        "some",
        "fresh",
        "vegetables",
        "today",
    ];
    let words = tokens
        .iter()
        .enumerate()
        .map(|(i, t)| w(i, t))
        .collect::<Vec<_>>();
    let response =
        build_source_sentences_from_words(request_with_lang_and_preset(words, "en", "short"))
            .expect("step2 should build sentences");

    assert_eq!(response.sentence_total, 2);
    assert_eq!(
        response.translation_sentences[0].text,
        "I want to go to the market"
    );
    assert_eq!(
        response.translation_sentences[1].text,
        "and buy some fresh vegetables today"
    );
    for s in &response.translation_sentences {
        let last = s.text.split_whitespace().last().unwrap_or("");
        assert!(
            ![
                "I", "want", "to", "go", "the", "and", "buy", "some", "fresh"
            ]
            .contains(&last),
            "cue ends with a function word: {:?}",
            s.text
        );
    }
}

#[test]
fn step2_builds_same_response_shape_without_llm_settings() {
    let words = vec![w(0, "Hello"), w(1, "world."), w(2, "Again.")];

    let response = build_source_sentences_from_words(request(words))
        .expect("step2 should not require llm settings");

    // 句末标点就是硬边界："Again." 再短也独立成句，不能为了防闪现把两句并回去。
    assert_eq!(response.sentence_total, 2);
    assert_eq!(response.translation_sentences[0].text, "Hello world.");
    assert_eq!(response.translation_sentences[1].text, "Again.");
    assert_eq!(response.boundary_total, 2);
    assert!(
        response
            .boundaries
            .iter()
            .any(|b| b.final_decision == BoundaryDecisionKind::HardSplit
                && b.reason_tag == "terminal_punctuation"),
        "句末硬边界必须在最终 decision 中保留: {:?}",
        response
            .boundaries
            .iter()
            .map(|b| (&b.reason_tag, b.final_decision))
            .collect::<Vec<_>>()
    );
}

#[test]
fn hard_pause_forces_micro_chunk_boundary() {
    let words = vec![
        WordTokenDto {
            start: 0.0,
            end: 0.2,
            word: "Hello".to_string(),
        },
        WordTokenDto {
            start: 2.4,
            end: 2.7,
            word: "world".to_string(),
        },
    ];

    // VAD detects two speech segments separated by silence [0.2, 2.4]; the
    // cut midpoint (1.3) falls inside that gap, so hard_split_after fires.
    let vad_index = super::vad_align::SpeechSegmentIndex::new(vec![(0.0, 0.2), (2.4, 2.7)]);
    let chunks = build_micro_chunks(&words, &vad_index);
    assert_eq!(chunks.len(), 2);
    assert!(chunks[0].hard_split_after);
    // gap_after_ms is the raw wall-clock gap between word.end (0.2s) and the
    // next word.start (2.4s) = 2200ms, independent of any threshold constant.
    assert_eq!(chunks[0].gap_after_ms, 2_200);
}

#[test]
fn punctuation_still_closes_atom_when_available() {
    assert!(ends_with_terminal_punctuation("you."));
    assert!(ends_with_terminal_punctuation("真的吗？"));
    assert!(!ends_with_terminal_punctuation("because"));
}

#[test]
fn standalone_ascii_punctuation_keeps_following_space() {
    let words = vec![w(0, "Alright"), w(1, ","), w(2, "welcome.")];

    let response =
        build_source_sentences_from_words(request(words)).expect("step2 should build sentence");

    assert_eq!(response.translation_sentences[0].text, "Alright, welcome.");
}

#[test]
fn local_subtitle_layout_splits_long_semantic_sentence_near_punctuation() {
    // Ported EggTranslate semantics: English lines carry a display-CHAR cap
    // (words × 5.5) in addition to the word cap. Long-word sentences therefore
    // split into tighter cues than the word count alone would allow.
    let text = "Today the local transcription pipeline keeps complete semantic sentences for accurate review, but it should split long subtitle lines near punctuation for comfortable offline viewing.";
    let words = text
        .split_whitespace()
        .enumerate()
        .map(|(index, token)| w(index, token))
        .collect::<Vec<_>>();

    let response =
        build_source_sentences_from_words(request_with_lang_and_preset(words, "en", "short"))
            .expect("step2 should build local subtitle layout");

    assert!(response.sentence_total >= 2, "expected multiple cues");
    let joined = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    assert_eq!(joined, text, "cues must join back to the original text");
    // Every cue fits BOTH hard limits: ≤ 12 words and ≤ 66 display chars.
    for s in &response.translation_sentences {
        let words_in_cue = s.text.split_whitespace().count();
        assert!(words_in_cue <= 12, "cue too many words: {}", s.text);
        assert!(s.text.chars().count() <= 66, "cue too wide: {:?}", s.text);
        assert!(words_in_cue > 2, "fragment cue: {:?}", s.text);
    }
    assert!(
        response
            .boundaries
            .iter()
            .any(|boundary| boundary.reason_tag == "subtitle_layout")
    );
}

#[test]
fn short_sentence_with_vad_pause_stays_intact() {
    // 4 words with a VAD silence gap in the middle, under the length budget.
    // Inside-budget VAD cuts require ≥4 units on each side, so a 2|2 split is
    // refused and the short cue stays intact.
    let words = vec![
        WordTokenDto {
            start: 0.0,
            end: 0.2,
            word: "Before".to_string(),
        },
        WordTokenDto {
            start: 0.3,
            end: 0.5,
            word: "pause".to_string(),
        },
        WordTokenDto {
            start: 2.8,
            end: 3.0,
            word: "after".to_string(),
        },
        WordTokenDto {
            start: 3.1,
            end: 3.3,
            word: "pause".to_string(),
        },
    ];

    let response = build_source_sentences_from_words(request_with_vad(
        words,
        "en",
        "short",
        // VAD detects a silence gap [0.5, 2.8] between "pause" and "after".
        vec![(0.0, 0.5), (2.8, 3.3)],
    ))
    .expect("step2 should build one sentence");

    // Under budget → one sentence, not fragmented by the VAD pause.
    assert_eq!(response.sentence_total, 1);
    assert_eq!(
        response.translation_sentences[0].text,
        "Before pause after pause"
    );
}

/// Under-budget span with a strong VAD silence and ≥4 units on each side
/// splits at the pause (speaking-rhythm default).
#[test]
fn strong_vad_inside_budget_cuts_when_both_sides_long_enough() {
    fn word(start: f64, end: f64, text: &str) -> WordTokenDto {
        WordTokenDto {
            start,
            end,
            word: text.to_string(),
        }
    }
    // 4 + 4 words, short preset limit 12 → within budget; silence in the middle.
    let left = ["These", "four", "solid", "words"];
    let right = ["continue", "after", "long", "silence"];
    let mut words = Vec::new();
    let mut t = 0.0;
    for w in left {
        words.push(word(t, t + 0.2, w));
        t += 0.25;
    }
    let silence_start = t;
    t += 0.8; // ≥ 0.55s VAD silence
    let silence_end = t;
    for w in right {
        words.push(word(t, t + 0.2, w));
        t += 0.25;
    }

    let response = build_source_sentences_from_words(request_with_vad(
        words,
        "en",
        "short",
        vec![(0.0, silence_start), (silence_end, t)],
    ))
    .expect("step2 should build with speaking-rhythm cuts");

    assert_eq!(
        response.sentence_total,
        2,
        "strong VAD silence under budget should split when both sides are long enough; got {:?}",
        response
            .translation_sentences
            .iter()
            .map(|s| s.text.as_str())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        response.translation_sentences[0].text,
        "These four solid words"
    );
    assert_eq!(
        response.translation_sentences[1].text,
        "continue after long silence"
    );
}

/// Ablation: VAD sustains segmentation when terminal punctuation is absent,
/// but ONLY for overlong spans that exceed the length budget. This proves VAD
/// adds value (overlong unpunctuated speech gets split at silence) without
/// fragmenting short sentences.
#[test]
fn vad_sustains_segmentation_when_punctuation_stripped() {
    fn word(start: f64, end: f64, text: &str) -> WordTokenDto {
        WordTokenDto {
            start,
            end,
            word: text.to_string(),
        }
    }

    // An overlong unpunctuated span (20 words, English "short" preset limit=12).
    // A silence gap sits in the middle (between word 9 and word 10).
    let words_stripped: Vec<WordTokenDto> = (0..20)
        .map(|i| {
            let t = i as f64;
            // gap after word 9: word 9 ends at 9.0, word 10 starts at 10.5
            let (start, end) = if i < 10 {
                (t, t + 0.4)
            } else {
                (t + 1.5, t + 1.9)
            };
            word(start, end, &format!("w{i}"))
        })
        .collect();

    let vad_segments = vec![
        (0.0, 9.4),   // words 0-9
        (10.5, 21.9), // words 10-19
    ];

    // semantic.rs: no terminal punctuation → no hard split (correct).
    let en_profile = super::profile::profile_for_lang("en");
    let splits_semantic =
        super::semantic::build_split_points_from_hard_boundaries(&words_stripped[..], &*en_profile);
    assert!(
        splits_semantic.is_empty(),
        "no punctuation → no semantic hard split"
    );

    // Build semantic spans (one span: 0..19, since no hard split).
    let semantic_spans = super::split_points_to_spans(words_stripped.len(), &splits_semantic);

    let en_profile = super::profile::profile_for_lang("en");
    let short_preset = super::preset::subtitle_length_preset_from_id("short");

    // DP with VAD: overlong span must be split, and the VAD silence gap
    // (cost 2.0) should be chosen over plain word boundaries (cost 6.0).
    let idx_vad = super::vad_align::SpeechSegmentIndex::new(vad_segments);
    let splits_vad = super::subtitle_layout::build_subtitle_layout_split_points(
        &words_stripped,
        &semantic_spans,
        &*en_profile,
        short_preset,
        &idx_vad,
    );
    assert!(
        splits_vad.iter().any(|(i, _)| *i == 9),
        "DP should split at the VAD silence (after word 9), got cuts: {:?}",
        splits_vad
    );

    // DP WITHOUT VAD: still splits (overlong), but at a plain word boundary
    // (cost 6.0) — proving VAD gives a *better* cut, not the only cut.
    let idx_empty = super::vad_align::SpeechSegmentIndex::new(Vec::new());
    let splits_no_vad = super::subtitle_layout::build_subtitle_layout_split_points(
        &words_stripped,
        &semantic_spans,
        &*en_profile,
        short_preset,
        &idx_empty,
    );
    assert!(
        !splits_no_vad.is_empty(),
        "overlong span must be split even without VAD"
    );
}

/// Regression: an overlong semantic span that *starts* with a short discourse
/// marker + comma (e.g. "Now, the first step ...") must NOT have that marker
/// isolated as its own subtitle line. Before the short-fragment absorption,
/// the DP preferred the cheap comma cut (cost 1.5) and produced a lone "Now,"
/// cue. After the fix the marker is absorbed into the following segment.
#[test]
fn dp_does_not_isolate_leading_discourse_marker() {
    // "Now," + an 18-word body well past the "short" preset limit (12 words).
    let body = [
        "the",
        "first",
        "step",
        "is",
        "basically",
        "determining",
        "your",
        "directional",
        "bias",
        "and",
        "your",
        "drawn",
        "liquidity",
        "on",
        "the",
        "daily",
        "time",
        "frame.",
    ];
    let mut words = vec![w(0, "Now,")];
    for (i, tok) in body.iter().enumerate() {
        words.push(w(i + 1, tok));
    }

    let response =
        build_source_sentences_from_words(request_with_lang_and_preset(words, "en", "short"))
            .expect("step2 should build sentences");

    // No cue may read exactly "Now," — it must have been absorbed.
    assert!(
        !response
            .translation_sentences
            .iter()
            .any(|s| s.text.trim() == "Now,"),
        "leading discourse marker was isolated as its own cue: {:?}",
        response
            .translation_sentences
            .iter()
            .map(|s| s.text.as_str())
            .collect::<Vec<_>>()
    );
    // And the first cue must still begin with "Now," (the marker survived, just
    // merged with the following body).
    assert!(
        response.translation_sentences[0].text.starts_with("Now,"),
        "marker text was lost during absorption: {:?}",
        response.translation_sentences[0].text
    );
}

/// Fullwidth comma on a discourse marker must take the same path as ASCII
/// "Now," — `，` is a comma, not soft punctuation, so grace-band DP will not
/// isolate it as a flash line.
#[test]
fn dp_does_not_isolate_fullwidth_discourse_marker() {
    let body = [
        "the",
        "first",
        "step",
        "is",
        "basically",
        "determining",
        "your",
        "directional",
        "bias",
        "and",
        "your",
        "drawn",
        "liquidity",
        "on",
        "the",
        "daily",
        "time",
        "frame.",
    ];
    let mut words = vec![w(0, "Now，")];
    for (i, tok) in body.iter().enumerate() {
        words.push(w(i + 1, tok));
    }

    let response =
        build_source_sentences_from_words(request_with_lang_and_preset(words, "en", "short"))
            .expect("step2 should build sentences");

    assert!(
        !response
            .translation_sentences
            .iter()
            .any(|s| s.text.trim() == "Now，"),
        "fullwidth discourse marker was isolated as its own cue: {:?}",
        response
            .translation_sentences
            .iter()
            .map(|s| s.text.as_str())
            .collect::<Vec<_>>()
    );
    assert!(
        response.translation_sentences[0].text.starts_with("Now，"),
        "fullwidth marker text was lost: {:?}",
        response.translation_sentences[0].text
    );
}

/// A trailing fragment (last DP segment below the floor) is absorbed into the
/// preceding segment by dropping its left cut, not orphaned.
#[test]
fn dp_absorbs_trailing_short_fragment() {
    // Body of ~14 words (over the short limit of 12) ending in a 1-word
    // trailing fragment that DP would otherwise leave dangling.
    let tokens = [
        "this",
        "is",
        "a",
        "long",
        "unpunctuated",
        "run",
        "of",
        "words",
        "that",
        "must",
        "be",
        "split",
        "into",
        "two",
        "parts",
        "now",
    ];
    let words = tokens
        .iter()
        .enumerate()
        .map(|(i, t)| w(i, t))
        .collect::<Vec<_>>();

    let response =
        build_source_sentences_from_words(request_with_lang_and_preset(words, "en", "short"))
            .expect("step2 should build sentences");

    // No cue may be a single short word ("now") left dangling at the end.
    let last = response
        .translation_sentences
        .last()
        .expect("at least one sentence");
    assert!(
        last.text.split_whitespace().count() > MIN_FRAGMENT_WORDS,
        "trailing single-word fragment was not absorbed: {:?}",
        last.text
    );
}

/// Smoke test: the pre-existing overlong-split behavior still produces two
/// reasonable cues (no regression from the absorption pass).
#[test]
fn overlong_split_survives_fragment_absorption() {
    let response = build_source_sentences_from_words(
        request_with_lang_and_preset(
            "Today the local transcription pipeline keeps complete semantic sentences for accurate review, but it should split long subtitle lines near punctuation for comfortable offline viewing."
                .split_whitespace()
                .enumerate()
                .map(|(i, t)| w(i, t))
                .collect::<Vec<_>>(),
            "en",
            "short",
        ))
    .expect("step2 should split overlong sentence");

    // Char-capped segmentation: every cue within word AND display-char limits,
    // none of which is a ≤2-word fragment.
    assert!(response.sentence_total >= 2);
    for s in &response.translation_sentences {
        let wc = s.text.split_whitespace().count();
        assert!(
            wc > MIN_FRAGMENT_WORDS,
            "a cue collapsed to a fragment after absorption: {:?}",
            s.text
        );
        assert!(wc <= 12, "cue over word cap: {:?}", s.text);
        assert!(
            s.text.chars().count() <= 66,
            "cue over char cap: {:?}",
            s.text
        );
    }
}

#[test]
fn ja_sentence_final_particle_na_stays_with_its_clause() {
    // 真实 ASR dump（LAST CALL #002）：句末助词 な / なあ 是 (だな / よな) 的
    // 感叹尾巴，ASR 常把它切成独立的零时长 token（「な。」）。它必须留在前
    // 一个从句里，既不能自成一行，也不能粘到下一句句首。
    let raw = [
        ("人気", 365.545, 365.945),
        ("な", 365.945, 366.105),
        ("ん", 366.105, 366.185),
        ("だ", 366.185, 366.345),
        ("な。", 366.345, 366.345),
        ("すごい", 366.345, 366.665),
        ("な。", 367.305, 367.465),
    ];
    let words: Vec<WordTokenDto> = raw
        .iter()
        .map(|(t, s, e)| WordTokenDto {
            start: *s,
            end: *e,
            word: (*t).to_string(),
        })
        .collect();

    let response =
        build_source_sentences_from_words(request_with_lang_and_preset(words, "ja", "standard"))
            .expect("pipeline should succeed");

    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert_eq!(texts, ["人気なんだな。", "すごいな。"], "texts: {texts:?}");
    assert!(
        !response
            .translation_sentences
            .iter()
            .any(|s| s.text.trim() == "な。"),
        "bare particle cue must not exist"
    );
}

#[test]
fn quoted_question_title_does_not_split_from_following_head_noun() {
    // `I post a "What Do You See?" post.` — the ? closes the title, not the
    // outer sentence. Both tokenizations (closer attached or separate) must
    // keep `post.` on the same span.
    let attached = vec![
        w(0, "I"),
        w(1, "post"),
        w(2, "a"),
        w(3, "\"What"),
        w(4, "Do"),
        w(5, "You"),
        w(6, "See?\""),
        w(7, "post."),
    ];
    assert_eq!(build_deterministic_sentence_spans(&attached), vec![(0, 7)]);

    let separate_closer = vec![
        w(0, "I"),
        w(1, "post"),
        w(2, "a"),
        w(3, "\""),
        w(4, "What"),
        w(5, "Do"),
        w(6, "You"),
        w(7, "See?"),
        w(8, "\""),
        w(9, "post."),
    ];
    assert_eq!(
        build_deterministic_sentence_spans(&separate_closer),
        vec![(0, 9)]
    );

    let curly = vec![
        w(0, "I"),
        w(1, "post"),
        w(2, "a"),
        w(3, "\u{201c}What"),
        w(4, "Do"),
        w(5, "You"),
        w(6, "See?\u{201d}"),
        w(7, "post."),
    ];
    assert_eq!(build_deterministic_sentence_spans(&curly), vec![(0, 7)]);
}

#[test]
fn quoted_question_still_splits_when_next_word_is_sentence_start() {
    let words = vec![
        w(0, "He"),
        w(1, "asked,"),
        w(2, "\"What"),
        w(3, "do"),
        w(4, "you"),
        w(5, "see?\""),
        w(6, "Then"),
        w(7, "he"),
        w(8, "left."),
    ];
    assert_eq!(
        build_deterministic_sentence_spans(&words),
        vec![(0, 5), (6, 8)]
    );
}

#[test]
fn lowercase_continuation_after_question_is_not_a_sentence_end() {
    // `Really? she asked.` — the lowercase continuation proves the `?` is not
    // a sentence end, so the two must stay in one span.
    let words = vec![w(0, "Really?"), w(1, "she"), w(2, "asked.")];
    assert_eq!(build_deterministic_sentence_spans(&words), vec![(0, 2)]);
}

// 手动回放工具，不是门禁：需要一份真实的 asr dump 才能跑。
//
// 标 #[ignore] 是有意的。之前这里兜底了一个写死的本机 %TEMP% 路径，
// 读不到就 early-return——在 CI 上等于一个断言都没跑却报 "ok"。
// 静默空测试比红测试更坏：它让人以为回放路径验过了。
// 现在它在 test 结果里显示为 ignored，要跑就显式带上环境变量：
//   VOXTRANS_REPLAY_ASR_JSON=<dump.json> cargo test -p oneasr-core -- --ignored
#[test]
#[ignore = "手动回放：需设置 VOXTRANS_REPLAY_ASR_JSON 指向一份 asr dump"]
fn replay_saved_asr_applies_digit_glue_and_blocks_open_genitive() {
    let Ok(path) = std::env::var("VOXTRANS_REPLAY_ASR_JSON") else {
        panic!("设置 VOXTRANS_REPLAY_ASR_JSON 指向一份 asr dump（运行时加 -- --ignored）");
    };
    let raw = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("读不了 {path}: {e}"));
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct AsrDump {
        source_lang: Option<String>,
        words: Vec<WordTokenDto>,
        vad_speech_segments: Vec<(f64, f64)>,
    }
    let dump: AsrDump = serde_json::from_str(&raw).expect("asr dump json");
    if dump.words.is_empty() {
        return;
    }
    let response = build_source_sentences_from_words(super::SentenceBoundaryRequest {
        task_id: "replay".to_string(),
        media_path: "replay.mp4".to_string(),
        source_lang: dump.source_lang.unwrap_or_else(|| "ja".to_string()),
        subtitle_length_preset: "standard".to_string(),
        words: dump.words,
        vad_speech_segments: dump.vad_speech_segments,
    })
    .expect("replay step2");
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    let joined = texts.join("\n");
    let counter_split: Vec<&str> = texts
        .iter()
        .copied()
        .filter(|t| has_split_digit_counter(t))
        .collect();
    assert!(
        counter_split.is_empty(),
        "split digits before counters must be glued; leftover={counter_split:?}"
    );
    assert!(
        joined.contains("10代") && !joined.contains("1 0代"),
        "leading 1 0代 must glue to 10代"
    );
    let mut open_genitive_splits = 0usize;
    let mut leftovers = Vec::<String>::new();
    for pair in texts.windows(2) {
        if pair[0].ends_with('の') {
            let next = pair[1];
            let head = next.chars().next().unwrap_or_default();
            let particle_start = matches!(
                head,
                'は' | 'が' | 'を' | 'に' | 'で' | 'と' | 'も' | 'へ' | 'や'
            );
            if !particle_start
                && (head.is_alphanumeric()
                    || ('ぁ'..='ん').contains(&head)
                    || ('ァ'..='ン').contains(&head)
                    || ('一'..='龯').contains(&head))
            {
                open_genitive_splits += 1;
                if leftovers.len() < 6 {
                    leftovers.push(format!("{} | {}", pair[0], pair[1]));
                }
            }
        }
    }
    // Last-resort kinsoku may still end a line on の (never start the next
    // one with it). Copula/turn splits create more force-mode spans, so a
    // small number of の|noun leftovers is expected.
    assert!(
        open_genitive_splits <= 20,
        "too many の|noun splits ({open_genitive_splits}): {leftovers:?}"
    );
    let line_start_no: Vec<&str> = texts
        .iter()
        .copied()
        .filter(|t| {
            let t = t.trim_start();
            t.starts_with('の') && !t.starts_with("ので") && !t.starts_with("のに")
        })
        .collect();
    assert!(
        line_start_no.len() <= 2,
        "cues must not start with bound の (merge when it fits): {line_start_no:?}"
    );
}

fn has_split_digit_counter(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    const COUNTERS: &[char] = &['歳', '代', '人', '日', '名', '年', '月'];
    chars.windows(4).any(|w| {
        w[0].is_ascii_digit() && w[1] == ' ' && w[2].is_ascii_digit() && COUNTERS.contains(&w[3])
    })
}

// ── 文稿分行：文稿的边界就是字幕的边界 ─────────────────────────────

/// 对齐器给出的 token 列表：不带空格的书写系统逐字，带空格的按词，标点零时长
/// 搭在前一单元上。这和两个对齐器实际交出来的东西是同一件事，所以这个夹具必须
/// 照实构造——把一整句中文做成一个 token，会让「一行 = 一条」看起来对、其实没测。
fn tokens_of(text: &str) -> Vec<WordTokenDto> {
    use super::is_no_space_script;
    let mut out: Vec<WordTokenDto> = Vec::new();
    let mut latin = String::new();
    let flush_latin = |out: &mut Vec<WordTokenDto>, latin: &mut String| {
        if !latin.is_empty() {
            out.push(w(out.len(), latin));
            latin.clear();
        }
    };
    for ch in text.chars() {
        if ch.is_whitespace() {
            flush_latin(&mut out, &mut latin);
        } else if is_no_space_script(ch) {
            flush_latin(&mut out, &mut latin);
            out.push(w(out.len(), &ch.to_string()));
        } else if ch.is_ascii_punctuation() {
            // 标点零时长搭在前一单元上。词还在缓冲里就跟着词走，否则会挂到上一个
            // 已经落地的词上——`here.` 会变成 `line.`，测试就在骗自己。
            if latin.is_empty() {
                if let Some(last) = out.last_mut() {
                    last.word.push(ch);
                    last.end = last.start;
                }
            } else {
                latin.push(ch);
            }
        } else {
            latin.push(ch);
        }
    }
    flush_latin(&mut out, &mut latin);
    out
}

fn transcript_request(words: Vec<WordTokenDto>, lang: &str) -> super::SentenceBoundaryRequest {
    super::SentenceBoundaryRequest {
        task_id: "t".into(),
        media_path: "clip.mp4".into(),
        source_lang: lang.into(),
        subtitle_length_preset: "standard".into(),
        words,
        // 文稿模式不跑排版 DP，VAD 只用来填 micro chunk 的间隔字段。
        vad_speech_segments: vec![(0.0, 600.0)],
    }
}

fn letters(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

fn words_of(out: &super::SourceSentences, s: &super::SourceSentence) -> Vec<String> {
    out.words[s.word_start..=s.word_end]
        .iter()
        .map(|w| w.word.clone())
        .collect()
}

#[test]
fn one_transcript_line_becomes_one_cue() {
    let text = "第一行在这里。\n第二行在那里。";
    let out =
        super::build_sentences_from_transcript(transcript_request(tokens_of(text), "zh"), text)
            .expect("sentences");
    let cues: Vec<&str> = out
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert_eq!(cues, ["第一行在这里。", "第二行在那里。"], "一行 = 一条");
}

#[test]
fn cue_text_keeps_every_character_the_user_typed() {
    // 一个字都不能少或多——这条是这个功能存在的理由。
    let text = "最近看到一些关于AI与语音识别的负面评价。\n尤其是原版Whisper，表现并不像可靠。";
    let out =
        super::build_sentences_from_transcript(transcript_request(tokens_of(text), "zh"), text)
            .expect("sentences");
    let shown: String = out
        .translation_sentences
        .iter()
        .flat_map(|s| s.text.chars())
        .collect();
    assert_eq!(letters(&shown), letters(text));
}

/// 文稿模式的核心承诺：字幕那一行就是文稿那一行，**逐字**相同——包括用户自己
/// 排的字距。对齐只往行上贴时间戳，不对文字做任何重拼。
///
/// 旧实现把每一条字幕用 `join_words` 从词拼回去，空格按书写系统猜（汉字之间不
/// 插），所以「月亮 代表 我的 心」到 SRT 里变成「月亮代表我的心」；这一组用例
/// 在旧代码上全红。
#[test]
fn a_transcript_line_is_itself_not_a_respelling_of_it() {
    for text in [
        "月亮 代表 我的 心",
        "我在  这里",          // 连续空格
        "月亮　代表　我的心",  // 全角空格
        "我用 AI 做 字幕辅助", // 汉字与拉丁混排
        "你好，Whisper在哪",   // 逗号后面不许多出一个空格
        "Hello world, 这是 karaoke",
    ] {
        let out =
            super::build_sentences_from_transcript(transcript_request(tokens_of(text), "zh"), text)
                .expect("sentences");
        assert_eq!(out.translation_sentences.len(), 1, "{text:?} 应是一条字幕");
        assert_eq!(
            out.translation_sentences[0].text, text,
            "字幕文字必须是文稿原文：{text:?}"
        );
    }
}

/// 多行一起验：条数、顺序、每条的原文全对得上。空行不是字幕（SRT 里一个空块
/// 就是文件写坏了），其余每一行恰好一条。
#[test]
fn every_transcript_line_comes_out_exactly_as_written() {
    let lines = [
        "第一行 有 空格。",
        "第二行没有。",
        "第三行  两个空格，还有 Whisper。",
        "第四行 只有一个词",
    ];
    let text = lines.join("\n\n");
    let out =
        super::build_sentences_from_transcript(transcript_request(tokens_of(&text), "zh"), &text)
            .expect("sentences");
    let shown: Vec<&str> = out
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert_eq!(shown, lines, "空行跳过，其余每行一条、逐字不变");
}

#[test]
fn every_token_lands_in_exactly_one_cue_in_order() {
    // 这条是整段的地基断言：词既不能重（同一个字出现两次）也不能漏（无声少字）。
    for text in [
        "第一行。\n第二行。\n第三行。",
        "用 Whisper 做对齐，\n第二行有 Cap V。",
        "没有空行的超长一行，但下面还有一行。",
    ] {
        let words = tokens_of(text);
        let out =
            super::build_sentences_from_transcript(transcript_request(words.clone(), "zh"), text)
                .expect("sentences");
        let covered: Vec<usize> = out
            .translation_sentences
            .iter()
            .flat_map(|s| s.word_start..=s.word_end)
            .collect();
        assert_eq!(
            covered,
            (0..words.len()).collect::<Vec<_>>(),
            "token 必须不重不漏：{text:?}"
        );
    }
}

#[test]
fn a_token_straddling_a_line_end_goes_to_the_earlier_line() {
    // 一个词跨过了行尾预算，就整个算给前一行：劈成两半会得到两个半截时间戳。
    // 「Whisper」有 7 个字符，前一行只剩 2 个字的预算 —— 整词跟过去，那一行变 9 字。
    let text = "甲甲Whisper在这里。\n乙乙乙。";
    let out =
        super::build_sentences_from_transcript(transcript_request(tokens_of(text), "zh"), text)
            .expect("sentences");
    let first = &out.translation_sentences[0];
    assert!(
        words_of(&out, first).iter().any(|w| w == "Whisper"),
        "跨界的那半个词必须跟着前一行走，实际 {:?}",
        words_of(&out, first)
    );
    assert_eq!(first.text, "甲甲Whisper在这里。", "文字不受影响");
}

#[test]
fn words_the_transcript_does_not_cover_are_not_dropped() {
    // 文稿被改短、或标点被规范化掉时，多出来的词并进最后一条——丢掉不会报错，
    // 只会让字幕无声少几个字。
    let words = tokens_of("第一行。第二行。第三行。");
    let out = super::build_sentences_from_transcript(
        transcript_request(words, "zh"),
        "第一行。\n第二行。",
    )
    .expect("sentences");
    let last = out.translation_sentences.last().unwrap();
    assert_eq!(last.word_end, out.words.len() - 1, "剩下的词并进最后一条");
}

#[test]
fn cue_times_come_from_the_characters_at_each_end() {
    // 契约的另一半：cue 的时间来自**首末字**，不是自己算的。
    //
    // 不能断言成「首末词的 start/end」：对齐器的 token 会把标点粘到前一个字上
    // （真实数据里 `道：“` 是一个 token），而文稿的行边界落在字符上。按整词取时间
    // 会在跨界时把一条字幕拖长整个 token（见
    // `a_straddled_multi_character_token_does_not_delay_the_next_cue`）。
    let text = "甲甲甲。
乙乙乙。";
    let words = tokens_of(text);
    let out = super::build_sentences_from_transcript(transcript_request(words.clone(), "zh"), text)
        .expect("sentences");
    assert_eq!(out.translation_sentences.len(), 2);
    // 这个夹具里 `。` 自成一个 token（有自己的时间），所以第一行的末字就是它：
    // 结束 = 该 token 的 end，起点是第一行首字的 token 起点。
    let first = &out.translation_sentences[0];
    assert_eq!(first.start_ms, 0);
    assert_eq!(first.end_ms, (words[3].end * 1000.0).round() as u64);
    let second = &out.translation_sentences[1];
    assert_eq!(second.start_ms, (words[4].start * 1000.0).round() as u64);
    assert_eq!(second.end_ms, (words[7].end * 1000.0).round() as u64);
}

#[test]
fn latin_transcript_lines_keep_their_word_spacing() {
    let text = "First line here.\nSecond line there.";
    let out =
        super::build_sentences_from_transcript(transcript_request(tokens_of(text), "en"), text)
            .expect("sentences");
    let cues: Vec<&str> = out
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert_eq!(cues, ["First line here.", "Second line there."]);
}

// ── 文稿分行的时间必须落在那一行首字真正被说出来的时刻 ──────────────

/// 对齐器风格的 token 夹具：CJK 逐字，标点零时长粘在前一个字上。
///
/// 与 [`tokens_of`] 的区别只在时间：这里把每个 token 的起止**显式写出来**，
/// 测试自己就能算「某个字真正被说出来」的时刻，不必依赖夹具的时间公式——
/// 用同一套公式算期望值的话，实现算错时测试也跟着错，等于没测。
fn timed_tokens(items: &[(&str, f64, f64)]) -> Vec<WordTokenDto> {
    items
        .iter()
        .map(|(text, start, end)| WordTokenDto {
            start: *start,
            end: *end,
            word: text.to_string(),
        })
        .collect()
}

/// 用户的报告：文稿每一句都按原文断句了，但「文本落后于声音」，越往后越明显。
///
/// 根因是「文稿的行」与「对齐器的 token」边界不重合。对齐器的 token 会把标点粘
/// 到前一个字上（真实数据里 `道：“` 是一个 token），而文稿的行常常正好切在这种
/// token 中间。旧实现按**整词**分配：跨界那个 token 整块判给前一行，下一行的
/// 首字就被推到它后面那个 token 的开头。一行推一点，攒到 12:40 附近已经晚了
/// 1–2.7 秒。
///
/// 夹具把那个形状缩到最小：一个 token 里有两个发声的字（`车？”“` 这种真实
/// 形状），文稿正好切在这两个字的中间。第一行只说到前一个字，就该在前一个字
/// 说完时结束；整词口径会把第一行拖到整个 token 的结束。
#[test]
fn a_cue_ends_when_its_last_spoken_character_is_said() {
    // token#1 `车？”“` 0.6–1.8 里有两个发声的字：`车` 0.6–1.2、`？` 零时长、
    // `”` 零时长。等等——`车？”“` 里只有 `车` 一个字母数字，所以整 token 都算
    // 给「车」。真正的多发声字形状是下面那条用例；这里用两字 token：
    // token#1 `车雪` 0.6–1.8：`车` 0.6–1.2、`雪` 1.2–1.8（均匀插值）。
    // 文稿把 `雪` 切到第二行——第一行只说到 `车`，就该在 1.2 s 结束。
    let words = timed_tokens(&[("橇", 0.0, 0.6), ("车雪", 0.6, 1.8), ("是", 1.8, 2.1)]);
    let text = "橇车
雪是";
    let out = super::build_sentences_from_transcript(transcript_request(words, "zh"), text)
        .expect("sentences");
    assert_eq!(out.translation_sentences.len(), 2, "一行 = 一条");
    assert_eq!(
        out.translation_sentences[0].end_ms, 1200,
        "第一行只说到「车」，就该在 1.2 s 结束；整词口径会拖到整个 token 的 1.8 s"
    );
    assert_eq!(
        out.translation_sentences[1].start_ms, 1200,
        "第二行从「雪」开始，不该等整个 token 说完"
    );
}

/// 同一个形状，但跨界 token 里有**两个**发声的字：这才是真实数据里的普遍情况
/// （`雪橇车？”“` 这类 token 把标点和字混在一起，前面还挂着别的字）。
/// 整词取时间会把第一行拖到整个 token 的结束，第二行于是被推迟。
#[test]
fn a_straddled_multi_character_token_does_not_delay_the_next_cue() {
    // token#1 `车？”“` 占 0.6–1.8，里面有发声的 `车`（0.6–1.2）；`？` `”` 零时长。
    // 文稿把 `”` 切到下一行，下一行真正发声的 `是` 在 token#2（1.8 起）。
    let words = timed_tokens(&[("橇", 0.0, 0.6), ("车？”“", 0.6, 1.8), ("是", 1.8, 2.1)]);
    let text = "橇车？\n”“是";
    let out = super::build_sentences_from_transcript(transcript_request(words, "zh"), text)
        .expect("sentences");
    assert_eq!(out.translation_sentences.len(), 2);
    // 第一行末字是「？」，零时长，跟着「车」一起结束 = 1.8（token 端点）。
    assert_eq!(out.translation_sentences[0].end_ms, 1800);
    assert_eq!(
        out.translation_sentences[1].start_ms, 1800,
        "第二行从真正发声的「是」开始"
    );
}

/// 行首标点的那个坑：第二行以标点开头，而标点粘在前一行末字上。
///
/// 旧实现取「该 token 的 start」。标点所在的 token 起点就是上一行那个字开始被
/// 说出来的时刻，于是这条字幕**提前**到上一行的字上——实测早 1–1.6 s。
#[test]
fn a_leading_punctuation_does_not_pull_the_cue_early() {
    // token#1 `车？”“` 0.6–1.8：发声的只有 `车`（0.6–1.8 全部归它，标点零时长）。
    // 文稿把 `”“` 切到第二行开头；第二行真正发声的首字是 `是`（token#2，1.8 起）。
    let words = timed_tokens(&[
        ("橇", 0.0, 0.6),
        ("车？”“", 0.6, 1.8),
        ("是", 1.8, 2.1),
        ("的", 2.1, 2.4),
    ]);
    let text = "橇车？
”“是的";
    let out = super::build_sentences_from_transcript(transcript_request(words, "zh"), text)
        .expect("sentences");
    assert_eq!(out.translation_sentences.len(), 2);
    assert_eq!(
        out.translation_sentences[1].start_ms, 1800,
        "第二行以标点开头，起点要落到真正发声的「是」上，不能回到「车」的 0.6 s"
    );
}

/// issue #25 的实际形状：中文访谈里「？」后的短回答已经是独立句界。
/// 即使回答只有 1–6 字，也不能被可读性合并粘回提问。
#[test]
fn chinese_short_answer_after_question_stays_a_separate_cue() {
    let words = vec![
        w(0, "你"),
        w(1, "们"),
        w(2, "凌"),
        w(3, "晨"),
        w(4, "三"),
        w(5, "点"),
        w(6, "一"),
        w(7, "起"),
        w(8, "吃"),
        w(9, "早"),
        w(10, "饭？"),
        w(11, "对。"),
    ];
    let response =
        build_source_sentences_from_words(request_with_lang_and_preset(words, "zh", "standard"))
            .expect("step2 should build sentences");

    assert_eq!(response.sentence_total, 2, "问句和短回答必须分开");
    assert_eq!(
        response.translation_sentences[0].text,
        "你们凌晨三点一起吃早饭？"
    );
    assert_eq!(response.translation_sentences[1].text, "对。");
    let hard = response
        .boundaries
        .iter()
        .find(|b| b.reason_tag == "terminal_punctuation")
        .expect("句末硬边界要保留原因");
    assert_eq!(hard.final_decision, BoundaryDecisionKind::HardSplit);
}

/// 反向同样成立：短问句也不能粘到后面长回答的开头。
#[test]
fn chinese_short_question_does_not_glue_to_long_answer() {
    let words = vec![
        w(0, "为"),
        w(1, "什"),
        w(2, "么？"),
        w(3, "因"),
        w(4, "为"),
        w(5, "凌"),
        w(6, "晨"),
        w(7, "三"),
        w(8, "点"),
        w(9, "一"),
        w(10, "定"),
        w(11, "要"),
        w(12, "出"),
        w(13, "现"),
        w(14, "。"),
    ];
    let response =
        build_source_sentences_from_words(request_with_lang_and_preset(words, "zh", "standard"))
            .expect("step2 should build sentences");
    assert_eq!(response.sentence_total, 2, "短问句应独立成句");
    assert_eq!(response.translation_sentences[0].text, "为什么？");
    assert_eq!(
        response.translation_sentences[1].text,
        "因为凌晨三点一定要出现。"
    );
    assert!(
        response
            .boundaries
            .iter()
            .any(|b| b.reason_tag == "terminal_punctuation"
                && b.final_decision == BoundaryDecisionKind::HardSplit),
        "短问句后的硬边界不能被合并: {:?}",
        response
            .boundaries
            .iter()
            .map(|b| &b.reason_tag)
            .collect::<Vec<_>>()
    );
}

use super::WordTokenDto;
use super::{BoundaryDecisionKind, build_micro_chunks, build_source_sentences_from_words};
use crate::subtitle::text_rules::ends_with_terminal_punctuation;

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
        vad_refine: false,
    }
}

#[test]
fn vad_refine_splits_at_long_word_gaps_only_when_on() {
    let words = vec![
        WordTokenDto {
            start: 0.0,
            end: 0.3,
            word: "I".into(),
        },
        WordTokenDto {
            start: 0.3,
            end: 0.6,
            word: "don't".into(),
        },
        WordTokenDto {
            start: 27.0,
            end: 27.3,
            word: "know".into(),
        },
        WordTokenDto {
            start: 27.3,
            end: 27.9,
            word: "this".into(),
        },
    ];
    // 纯函数：只有 >2s 的词间空白产出切点，且只在精修口径下使用。
    let points = super::vad_gap_split_points(&words);
    assert_eq!(points.len(), 1, "{points:?}");
    assert_eq!(points[0].0, 1, "切在 don't 之后");

    let mut req = request_with_lang_and_preset(words, "en", "standard");
    req.vad_refine = true;
    let on = build_source_sentences_from_words(req).expect("step2 with vad refine");
    let texts: Vec<&str> = on
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert_eq!(texts.len(), 2, "大停顿处必须断句: {texts:?}");
    assert!(
        on.translation_sentences[1].start_ms >= 27_000,
        "第二句应从 27s 后开始: {:?}",
        on.translation_sentences[1].start_ms
    );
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

    let split_points = super::semantic::build_deterministic_split_points(&words);
    assert!(
        split_points.is_empty(),
        "short sentence with VAD pause must not be hard-split"
    );
    let spans = super::split_points_to_spans(words.len(), &split_points);
    assert_eq!(spans, vec![(0, 1)]);
}

#[test]
fn japanese_force_prefers_clause_punct_over_particle_end() {
    let tokens = [
        "第二次世界大戦当時、",
        "ナチスドイツは",
        "大戦車自走砲とする",
        "改造で成功を",
        "収めました。",
    ];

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
    let _ = tokens;
}

#[test]
fn force_cuts_over_budget_without_punct_stay_under_ceiling() {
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
        assert!(
            s.text.chars().count() <= 22,
            "cue over Force/watchability band: {:?}",
            s.text
        );
    }
}

#[test]
fn chinese_force_prefers_comma_not_de_le_zhe_ending() {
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
    // 紧邻正例显式给时间（间隔 40 ms <= 80 ms）；通用辅助函数 w() 的 200 ms 间隔不再允许拼接。
    let words = vec![
        WordTokenDto {
            start: 0.0,
            end: 0.2,
            word: "自称".into(),
        },
        WordTokenDto {
            start: 0.24,
            end: 0.34,
            word: "1".into(),
        },
        WordTokenDto {
            start: 0.38,
            end: 0.6,
            word: "4歳".into(),
        },
        WordTokenDto {
            start: 0.64,
            end: 0.85,
            word: "です".into(),
        },
    ];
    let response =
        build_source_sentences_from_words(request_with_lang_and_preset(words, "ja", "standard"))
            .expect("step2");
    assert_eq!(
        response
            .words
            .iter()
            .map(|w| w.word.as_str())
            .collect::<Vec<_>>(),
        vec!["自称", "14歳", "です"]
    );
    let joined = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect::<Vec<_>>()
        .join("");
    assert_eq!(joined, "自称14歳です");
    assert!(!joined.contains("1 4"));
}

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

#[test]
fn grace_band_keeps_whole_line_without_good_cut() {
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

#[test]
fn force_cuts_never_dangle_function_words() {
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

    let vad_index = super::vad_align::SpeechSegmentIndex::new(vec![(0.0, 0.2), (2.4, 2.7)]);
    let chunks = build_micro_chunks(&words, &vad_index);
    assert_eq!(chunks.len(), 2);
    assert!(chunks[0].hard_split_after);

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
fn short_phrases_split_at_a_long_rhythm_pause() {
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
        vec![(0.0, 0.5), (2.8, 3.3)],
    ))
    .expect("step2 should build rhythm sentences");

    assert_eq!(response.sentence_total, 2);
    assert_eq!(response.translation_sentences[0].text, "Before pause");
    assert_eq!(response.translation_sentences[1].text, "after pause");
}

#[test]
fn strong_vad_inside_budget_cuts_when_both_sides_long_enough() {
    fn word(start: f64, end: f64, text: &str) -> WordTokenDto {
        WordTokenDto {
            start,
            end,
            word: text.to_string(),
        }
    }

    let left = ["These", "four", "solid", "words"];
    let right = ["continue", "after", "long", "silence"];
    let mut words = Vec::new();
    let mut t = 0.0;
    for w in left {
        words.push(word(t, t + 0.2, w));
        t += 0.25;
    }
    let silence_start = t;
    t += 0.8;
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

#[test]
fn vad_sustains_segmentation_when_punctuation_stripped() {
    fn word(start: f64, end: f64, text: &str) -> WordTokenDto {
        WordTokenDto {
            start,
            end,
            word: text.to_string(),
        }
    }

    let words_stripped: Vec<WordTokenDto> = (0..20)
        .map(|i| {
            let t = i as f64;

            let (start, end) = if i < 10 {
                (t, t + 0.4)
            } else {
                (t + 1.5, t + 1.9)
            };
            word(start, end, &format!("w{i}"))
        })
        .collect();

    let vad_segments = vec![(0.0, 9.4), (10.5, 21.9)];

    let en_profile = super::profile::profile_for_lang("en");
    let splits_semantic =
        super::semantic::build_split_points_from_hard_boundaries(&words_stripped[..], &*en_profile);
    assert!(
        splits_semantic.is_empty(),
        "no punctuation → no semantic hard split"
    );

    let semantic_spans = super::split_points_to_spans(words_stripped.len(), &splits_semantic);

    let en_profile = super::profile::profile_for_lang("en");
    let short_preset = super::preset::subtitle_length_preset_from_id("short");

    let rhythm = super::vad_align::RhythmConfig::from_gaps(&vad_segments, &words_stripped);
    let idx_vad = super::vad_align::SpeechSegmentIndex::new(vad_segments);
    let splits_vad = super::subtitle_layout::build_subtitle_layout_split_points(
        &words_stripped,
        &semantic_spans,
        &*en_profile,
        short_preset,
        &idx_vad,
        rhythm,
    );
    assert!(
        splits_vad.iter().any(|(i, _)| *i == 9),
        "DP should split at the VAD silence (after word 9), got cuts: {:?}",
        splits_vad
    );

    let idx_empty = super::vad_align::SpeechSegmentIndex::new(Vec::new());
    let splits_no_vad = super::subtitle_layout::build_subtitle_layout_split_points(
        &words_stripped,
        &semantic_spans,
        &*en_profile,
        short_preset,
        &idx_empty,
        rhythm,
    );
    assert!(
        !splits_no_vad.is_empty(),
        "overlong span must be split even without VAD"
    );
}

#[test]
fn dp_does_not_isolate_leading_discourse_marker() {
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

    assert!(
        response.translation_sentences[0].text.starts_with("Now,"),
        "marker text was lost during absorption: {:?}",
        response.translation_sentences[0].text
    );
}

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

#[test]
fn dp_absorbs_trailing_short_fragment() {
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
    let words = vec![w(0, "Really?"), w(1, "she"), w(2, "asked.")];
    assert_eq!(build_deterministic_sentence_spans(&words), vec![(0, 2)]);
}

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
        vad_refine: false,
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

        vad_speech_segments: vec![(0.0, 600.0)],
        vad_refine: false,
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

#[test]
fn a_transcript_line_is_itself_not_a_respelling_of_it() {
    for text in [
        "月亮 代表 我的 心",
        "我在  这里",
        "月亮　代表　我的心",
        "我用 AI 做 字幕辅助",
        "你好，Whisper在哪",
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
    let text = "甲甲甲。
乙乙乙。";
    let words = tokens_of(text);
    let out = super::build_sentences_from_transcript(transcript_request(words.clone(), "zh"), text)
        .expect("sentences");
    assert_eq!(out.translation_sentences.len(), 2);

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

#[test]
fn a_cue_ends_when_its_last_spoken_character_is_said() {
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

#[test]
fn a_straddled_multi_character_token_does_not_delay_the_next_cue() {
    let words = timed_tokens(&[("橇", 0.0, 0.6), ("车？”“", 0.6, 1.8), ("是", 1.8, 2.1)]);
    let text = "橇车？\n”“是";
    let out = super::build_sentences_from_transcript(transcript_request(words, "zh"), text)
        .expect("sentences");
    assert_eq!(out.translation_sentences.len(), 2);

    assert_eq!(out.translation_sentences[0].end_ms, 1800);
    assert_eq!(
        out.translation_sentences[1].start_ms, 1800,
        "第二行从真正发声的「是」开始"
    );
}

#[test]
fn a_leading_punctuation_does_not_pull_the_cue_early() {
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

fn timed_words(raw: &[(&str, f64, f64)], lang: &str, preset: &str) -> super::SourceSentences {
    let words = raw
        .iter()
        .map(|(text, start, end)| WordTokenDto {
            start: *start,
            end: *end,
            word: (*text).to_string(),
        })
        .collect::<Vec<_>>();
    build_source_sentences_from_words(request_with_lang_and_preset(words, lang, preset))
        .expect("step2 should build sentences")
}

#[test]
fn strong_rhythm_pause_splits_even_when_left_side_is_short() {
    let response = timed_words(
        &[
            ("田", 0.0, 0.2),
            ("宮", 0.2, 0.4),
            ("さ", 0.4, 0.6),
            ("ん", 0.6, 0.8),
            ("は", 0.8, 1.0),
            ("ノ", 18.0, 18.2),
            ("ー", 18.2, 18.4),
            ("コ", 18.4, 18.6),
            ("ー", 18.6, 18.8),
            ("ル", 18.8, 19.0),
            ("で", 19.0, 19.2),
            ("す。", 19.2, 19.4),
        ],
        "ja",
        "standard",
    );
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert_eq!(texts, vec!["田宮さんは", "ノーコールです。"]);
}

#[test]
fn long_duration_span_splits_at_rhythm_pauses_and_keeps_jieba_words() {
    let response = timed_words(
        &[
            ("这", 0.0, 1.0),
            ("里", 3.0, 4.0),
            ("介", 5.0, 6.0),
            ("绍", 10.0, 11.0),
            ("一", 13.0, 14.0),
            ("个", 15.0, 16.0),
            ("概", 17.0, 18.0),
            ("念，", 20.0, 21.0),
        ],
        "zh",
        "standard",
    );
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert_eq!(texts.concat(), "这里介绍一个概念，");
    assert!(response.sentence_total >= 2, "长段必须按节奏切: {texts:?}");
    for s in &response.translation_sentences {
        let dur = s.end_ms.saturating_sub(s.start_ms) as f64 / 1000.0;
        assert!(
            dur <= 6.5 + 1e-6,
            "cue over max duration: {dur:.2}s {:?}",
            s.text
        );
    }
    for pair in texts.windows(2) {
        assert!(
            !(pair[0].ends_with('这') || pair[0].ends_with('介') || pair[0].ends_with('概')),
            "must not cut inside jieba word: {pair:?}"
        );
    }
}

#[test]
fn trailing_opening_quote_moves_to_next_word_and_allows_rhythm_cut() {
    let response = timed_words(
        &[
            ("叫", 0.0, 0.5),
            ("作“", 2.0, 2.5),
            ("大", 10.0, 10.5),
            ("片", 10.55, 11.0),
            ("场”", 11.05, 11.5),
            ("模", 11.6, 12.0),
            ("式，", 12.1, 12.5),
        ],
        "zh",
        "standard",
    );
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert_eq!(texts, vec!["叫作", "“大片场”模式，"]);
}

#[test]
fn zero_gap_kanji_pair_is_not_split_when_forcing_over_budget() {
    let raw = [
        ("そ", 0.50, 0.66),
        ("し", 0.64, 0.80),
        ("て、", 0.78, 1.86),
        ("ス", 4.30, 4.42),
        ("タ", 4.40, 4.54),
        ("ー", 4.52, 4.68),
        ("キ", 4.66, 4.76),
        ("ャ", 4.74, 4.82),
        ("バ", 4.80, 4.92),
        ("嬢", 4.92, 5.06),
        ("に", 5.06, 5.26),
        ("最", 5.24, 5.54),
        ("も", 5.52, 5.82),
        ("重", 5.80, 6.00),
        ("要", 5.98, 6.18),
        ("な", 6.26, 6.58),
        ("接", 6.56, 6.98),
        ("客", 6.96, 7.30),
        ("ス", 7.28, 7.52),
        ("キ", 7.50, 7.62),
        ("ル", 7.60, 7.72),
        ("の", 7.70, 7.86),
        ("潜", 7.84, 8.06),
        ("在", 8.04, 8.30),
        ("力", 8.28, 8.52),
        ("を", 8.50, 8.70),
        ("見", 8.68, 8.82),
        ("極", 8.80, 8.98),
        ("め", 8.96, 9.14),
        ("る", 9.12, 9.48),
        ("最", 9.72, 9.92),
        ("終", 9.90, 10.26),
        ("試", 10.24, 10.52),
        ("練。", 10.50, 11.58),
    ];
    let response = timed_words(&raw, "ja", "standard");
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert_eq!(
        texts.concat(),
        "そして、スターキャバ嬢に最も重要な接客スキルの潜在力を見極める最終試練。"
    );
    assert!(
        response.sentence_total >= 2,
        "over budget must split: {texts:?}"
    );
    for pair in texts.windows(2) {
        assert!(
            !(pair[0].ends_with('接') && pair[1].starts_with('客')),
            "must not split 接客: {pair:?}"
        );
    }
}

#[test]
fn digit_and_cjk_unit_are_not_split_when_forcing_over_budget() {
    let raw = [
        ("先", 0.0, 0.1),
        ("に", 0.1, 0.2),
        ("湘", 0.2, 0.3),
        ("南", 0.3, 0.4),
        ("美", 0.4, 0.5),
        ("容", 0.5, 0.6),
        ("ク", 0.6, 0.7),
        ("リ", 0.7, 0.8),
        ("ニ", 0.8, 0.9),
        ("ッ", 0.9, 1.0),
        ("ク", 1.0, 1.1),
        ("の", 1.1, 1.2),
        ("完", 1.2, 1.3),
        ("全", 1.3, 1.4),
        ("協", 1.4, 1.5),
        ("力", 1.5, 1.6),
        ("で", 1.6, 2.1),
        ("1000", 2.1, 2.6),
        ("万", 2.6, 2.8),
        ("円", 2.8, 3.0),
        ("分", 3.0, 3.2),
        ("の", 3.2, 3.4),
        ("整", 3.4, 3.6),
        ("形", 3.6, 3.8),
        ("費", 3.8, 4.0),
        ("用", 4.0, 4.2),
        ("を", 4.2, 4.4),
        ("手", 4.4, 4.6),
        ("に", 4.6, 4.8),
        ("す", 4.8, 5.0),
        ("る", 5.0, 5.2),
        ("こ", 5.2, 5.4),
        ("と", 5.4, 5.6),
        ("が", 5.6, 5.8),
        ("で", 5.8, 6.0),
        ("き", 6.0, 6.2),
        ("る。", 6.2, 6.4),
    ];
    let response = timed_words(&raw, "ja", "short");
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert_eq!(
        texts.concat(),
        "先に湘南美容クリニックの完全協力で1000万円分の整形費用を手にすることができる。"
    );
    assert!(
        response.sentence_total >= 2,
        "over budget must split: {texts:?}"
    );
    for pair in texts.windows(2) {
        assert!(
            !(pair[0].ends_with("1000") && pair[1].starts_with('万')),
            "must not split 1000万: {pair:?}"
        );
    }
}

#[test]
fn fast_rhythm_short_soft_prefix_below_strong_pause_stays_attached() {
    // 构造 p90≈0.29s 的快节奏语境（8+ 个短 VAD 间隙）
    let mut vad = Vec::new();
    let mut t = 0.0;
    for _ in 0..10 {
        vad.push((t, t + 1.0));
        t += 1.29;
    }
    let words = vec![
        WordTokenDto {
            start: 0.0,
            end: 0.14,
            word: "啊，".into(),
        },
        WordTokenDto {
            start: 0.98,
            end: 1.14,
            word: "这".into(),
        },
        WordTokenDto {
            start: 1.12,
            end: 1.32,
            word: "个".into(),
        },
        WordTokenDto {
            start: 1.30,
            end: 1.50,
            word: "价".into(),
        },
        WordTokenDto {
            start: 1.48,
            end: 1.68,
            word: "格".into(),
        },
        WordTokenDto {
            start: 1.66,
            end: 1.86,
            word: "确".into(),
        },
        WordTokenDto {
            start: 1.84,
            end: 2.04,
            word: "实".into(),
        },
        WordTokenDto {
            start: 2.02,
            end: 2.22,
            word: "很".into(),
        },
        WordTokenDto {
            start: 2.20,
            end: 2.40,
            word: "高".into(),
        },
        WordTokenDto {
            start: 2.38,
            end: 2.60,
            word: "呀！".into(),
        },
    ];
    let response =
        build_source_sentences_from_words(request_with_vad(words, "zh", "standard", vad))
            .expect("step2 should build sentences");
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert_eq!(texts, vec!["啊，这个价格确实很高呀！"]);
}

#[test]
fn fast_rhythm_brief_hesitation_inside_continuous_speech_does_not_split() {
    let mut vad = Vec::new();
    let mut t = 0.0;
    for _ in 0..10 {
        vad.push((t, t + 0.8));
        t += 1.09;
    }
    vad.push((t, t + 6.0));
    let base = t;
    let words = vec![
        WordTokenDto {
            start: base + 0.0,
            end: base + 0.3,
            word: "我".into(),
        },
        WordTokenDto {
            start: base + 0.3,
            end: base + 0.6,
            word: "辞".into(),
        },
        WordTokenDto {
            start: base + 0.6,
            end: base + 0.9,
            word: "职".into(),
        },
        WordTokenDto {
            start: base + 0.9,
            end: base + 1.2,
            word: "应".into(),
        },
        WordTokenDto {
            start: base + 1.2,
            end: base + 1.5,
            word: "该".into(),
        },
        WordTokenDto {
            start: base + 1.5,
            end: base + 1.8,
            word: "是".into(),
        },
        WordTokenDto {
            start: base + 1.8,
            end: base + 2.1,
            word: "在".into(),
        },
        WordTokenDto {
            start: base + 2.1,
            end: base + 2.5,
            word: "二".into(),
        },
        // 0.48s 句内回忆卡顿（低于抬高后的 pause_break 下限 0.58s）
        WordTokenDto {
            start: base + 2.98,
            end: base + 3.2,
            word: "四".into(),
        },
        WordTokenDto {
            start: base + 3.2,
            end: base + 3.5,
            word: "年".into(),
        },
        WordTokenDto {
            start: base + 3.5,
            end: base + 3.8,
            word: "的".into(),
        },
        WordTokenDto {
            start: base + 3.8,
            end: base + 4.2,
            word: "四".into(),
        },
        WordTokenDto {
            start: base + 4.2,
            end: base + 4.6,
            word: "月".into(),
        },
        WordTokenDto {
            start: base + 4.6,
            end: base + 5.0,
            word: "份".into(),
        },
        WordTokenDto {
            start: base + 5.0,
            end: base + 5.2,
            word: "吧，".into(),
        },
        WordTokenDto {
            start: base + 5.2,
            end: base + 5.4,
            word: "好".into(),
        },
        WordTokenDto {
            start: base + 5.4,
            end: base + 5.6,
            word: "像。".into(),
        },
    ];
    let response =
        build_source_sentences_from_words(request_with_vad(words, "zh", "standard", vad))
            .expect("step2 should build sentences");
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert_eq!(texts, vec!["我辞职应该是在二四年的四月份吧，好像。"]);
}

#[test]
fn single_cjk_micro_tail_under_degenerate_vad_is_not_split_mid_word() {
    let words = vec![
        WordTokenDto {
            start: 0.0,
            end: 0.2,
            word: "め".into(),
        },
        WordTokenDto {
            start: 0.2,
            end: 0.4,
            word: "ちゃ".into(),
        },
        WordTokenDto {
            start: 0.9,
            end: 2.2,
            word: "乙".into(),
        },
        // 拖音对齐漂移导致 gap=1.69s 且单字尾词仅 0.07s，退化单段 VAD
        WordTokenDto {
            start: 3.89,
            end: 3.96,
            word: "女。".into(),
        },
    ];
    let response = build_source_sentences_from_words(request_with_vad(
        words,
        "ja",
        "standard",
        vec![(0.0, 10.0)],
    ))
    .expect("step2 should build sentences");
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert_eq!(texts, vec!["めちゃ乙女。"]);
}

#[test]
fn digit_and_cjk_unit_stay_together_inside_continuous_vad_speech() {
    let raw = [
        ("シ", 0.0, 0.4),
        ("ン", 0.4, 0.8),
        ("デ", 0.8, 1.2),
        ("レ", 1.2, 1.6),
        ("ラ", 1.6, 2.0),
        ("の", 2.0, 2.4),
        ("現", 2.4, 2.8),
        ("在", 2.8, 3.2),
        ("21", 3.2, 3.4),
        // 词间 gap=0.32s，但全程落在同一段连续 VAD 语音内
        ("歳", 3.72, 4.2),
        ("の", 4.2, 4.6),
        ("大", 4.6, 5.2),
        ("学", 5.2, 5.8),
        ("4", 5.8, 6.4),
        ("年", 6.4, 7.0),
        ("生。", 7.0, 8.2),
    ];
    let words: Vec<WordTokenDto> = raw
        .iter()
        .map(|(t, s, e)| WordTokenDto {
            start: *s,
            end: *e,
            word: (*t).to_string(),
        })
        .collect();
    let response = build_source_sentences_from_words(request_with_vad(
        words,
        "ja",
        "standard",
        // 故意给两段 VAD，让 21歳 与 4年 走 has_multi_segments() 声学间隙分支。
        vec![(0.0, 5.0), (5.3, 8.8)],
    ))
    .expect("step2 should build sentences");
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert!(
        texts.len() >= 2,
        "over max duration should split: {texts:?}"
    );
    for pair in texts.windows(2) {
        assert!(
            !(pair[0].ends_with("21") && pair[1].starts_with('歳')),
            "must not split 21歳 inside continuous VAD speech: {pair:?}"
        );
        assert!(
            !(pair[0].ends_with('4') && pair[1].starts_with('年')),
            "must not split 4年 inside continuous VAD speech: {pair:?}"
        );
    }
}

#[test]
fn discourse_marker_comma_does_not_strand_after_abbreviation_under_1_5s() {
    let raw = [
        ("We", 0.0, 0.2),
        ("have", 0.2, 0.4),
        ("C1", 0.4, 0.7),
        ("at", 0.7, 0.9),
        ("6", 0.9, 1.1),
        ("p.m.,", 1.1, 1.4),
        ("C2", 1.5, 1.8),
        ("1", 1.8, 2.0),
        ("a.m.,", 2.0, 2.3),
        ("C3", 2.7, 3.2),
        ("8", 3.2, 3.4),
        ("a.m.", 3.5, 3.8),
        // 前停顿 1.8s、后停顿 1.1s（< 1.5s），子段总时长 > 6.5s 触发二次 Force：
        // Now, 不能粘到上一句结尾，应作为后句起头。
        ("Now,", 5.6, 5.95),
        ("C1", 7.05, 7.5),
        ("was", 7.5, 7.8),
        ("a", 7.8, 8.0),
        ("strong", 8.0, 8.4),
        ("bearish", 8.4, 8.9),
        ("candle.", 8.9, 9.4),
    ];
    let words: Vec<WordTokenDto> = raw
        .iter()
        .map(|(t, s, e)| WordTokenDto {
            start: *s,
            end: *e,
            word: (*t).to_string(),
        })
        .collect();
    let response = build_source_sentences_from_words(request_with_vad(
        words,
        "en",
        "standard",
        vec![(0.0, 4.0), (5.5, 6.1), (7.0, 9.5)],
    ))
    .expect("step2 should build sentences");
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert!(
        !texts.iter().any(|t| t.ends_with("a.m. Now,")),
        "Now, must not strand at end of previous clause: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.starts_with("Now, C1")),
        "Now, should lead its own clause under 1.5s pause: {texts:?}"
    );
}

#[test]
fn discourse_marker_comma_splits_on_real_long_pause() {
    // 说话人说完 "Now," 停顿超过 1.5s 才继续：字幕跟随实际说话节奏独立显示，不跨长停顿合并。
    let raw = [
        ("Now,", 0.0, 0.4),
        ("what", 2.0, 2.2),
        ("is", 2.2, 2.3),
        ("the", 2.3, 2.4),
        ("next", 2.4, 2.6),
        ("step?", 2.6, 2.9),
    ];
    let words: Vec<WordTokenDto> = raw
        .iter()
        .map(|(t, s, e)| WordTokenDto {
            start: *s,
            end: *e,
            word: (*t).to_string(),
        })
        .collect();
    let response = build_source_sentences_from_words(request_with_vad(
        words,
        "en",
        "standard",
        vec![(0.0, 0.45), (1.95, 2.95)],
    ))
    .expect("step2 should build sentences");
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert_eq!(texts, vec!["Now,", "what is the next step?"]);
}

#[test]
fn single_char_terminal_exclamation_stays_hard_split() {
    let words = vec![
        WordTokenDto {
            start: 0.0,
            end: 0.14,
            word: "啊！".into(),
        },
        WordTokenDto {
            start: 0.50,
            end: 0.70,
            word: "这".into(),
        },
        WordTokenDto {
            start: 0.70,
            end: 0.90,
            word: "太".into(),
        },
        WordTokenDto {
            start: 0.90,
            end: 1.10,
            word: "好".into(),
        },
        WordTokenDto {
            start: 1.10,
            end: 1.30,
            word: "吃".into(),
        },
        WordTokenDto {
            start: 1.30,
            end: 1.50,
            word: "了。".into(),
        },
    ];
    let response =
        build_source_sentences_from_words(request_with_lang_and_preset(words, "zh", "standard"))
            .expect("step2 should build sentences");
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert_eq!(texts, vec!["啊！", "这太好吃了。"]);
}

#[test]
fn force_subspan_keeps_jieba_word_boundaries_intact() {
    let raw: Vec<(&str, f64, f64)> = [
        "那", "个", "系", "列", "很", "好", "看", "，", "他", "们", "今", "年", "讲", "了", "一",
        "个", "关", "于", "夏", "洛", "特", "烦", "恼", "曾", "经", "出", "品", "过", "的", "非",
        "常", "经", "典", "的", "喜", "剧", "。",
    ]
    .iter()
    .enumerate()
    .map(|(i, s)| (*s, i as f64 * 0.15, i as f64 * 0.15 + 0.15))
    .collect();
    let response = timed_words(&raw, "zh", "standard");
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert!(texts.len() >= 2, "over budget must split: {texts:?}");
    for pair in texts.windows(2) {
        assert!(
            !(pair[0].ends_with("烦") && pair[1].starts_with("恼"))
                && !(pair[0].ends_with("出") && pair[1].starts_with("品"))
                && !(pair[0].ends_with("品") && pair[1].starts_with("过"))
                && !(pair[0].ends_with("经") && pair[1].starts_with("典"))
                && !(pair[0].ends_with("喜") && pair[1].starts_with("剧"))
                && !(pair[0].ends_with("非") && pair[1].starts_with("常")),
            "Force subspan must not split inside jieba word: {pair:?}"
        );
    }
}

#[test]
fn vad_silence_overlap_handles_off_center_and_multi_gaps() {
    let idx = super::vad_align::SpeechSegmentIndex::new(vec![(0.0, 1.0), (1.2, 2.0), (2.5, 4.0)]);
    assert!(idx.has_multi_segments());
    // 偏心覆盖 [1.0, 1.2]（0.2s），中点落在 [0.2, 1.2] 内
    assert!((idx.silence_overlap_sec(0.2, 1.3) - 0.2).abs() < 1e-9);
    // 跨两段静音 [1.0, 1.2] (0.2) + [2.0, 2.5] (0.5) = 0.7
    assert!((idx.silence_overlap_sec(0.8, 2.8) - 0.7).abs() < 1e-9);
    // 左端点已经落在静音空隙内部（seg.1 < left_end_sec < next.0）：不能漏掉该空隙
    assert!((idx.silence_overlap_sec(2.1, 2.6) - 0.4).abs() < 1e-9);
    // 单段 VAD 判定为非多段
    let single = super::vad_align::SpeechSegmentIndex::new(vec![(0.0, 10.0)]);
    assert!(!single.has_multi_segments());
    assert_eq!(single.silence_overlap_sec(1.0, 5.0), 0.0);
    // 空 VAD、倒序/零长区间、与静音边刚好贴齐均返回 0。
    let empty = super::vad_align::SpeechSegmentIndex::new(vec![]);
    assert!(!empty.has_multi_segments());
    assert_eq!(empty.silence_overlap_sec(0.0, 5.0), 0.0);
    assert_eq!(idx.silence_overlap_sec(2.5, 2.0), 0.0);
    assert_eq!(idx.silence_overlap_sec(2.0, 2.0), 0.0);
    assert_eq!(idx.silence_overlap_sec(0.5, 1.0), 0.0);
    assert_eq!(idx.silence_overlap_sec(1.2, 1.5), 0.0);
}

#[test]
fn p0_e7_digits_across_terminal_punct_and_long_silence_stay_split() {
    // E7：1。 与 2。 相隔 3.5 s，精修开启时绝不能在归一化阶段并成一个 token。
    let words = vec![
        WordTokenDto {
            start: 0.0,
            end: 0.4,
            word: "1。".into(),
        },
        WordTokenDto {
            start: 3.9,
            end: 4.5,
            word: "2。".into(),
        },
    ];
    let mut req = request_with_vad(words, "zh", "standard", vec![(0.0, 0.45), (3.85, 4.55)]);
    req.vad_refine = true;
    let response = build_source_sentences_from_words(req).expect("step2 should build sentences");
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert_eq!(texts, vec!["1。", "2。"]);
}

#[test]
fn p0_e6_force_subspan_recomputes_when_containing_strong_candidate() {
    // E6：整句 > 6.5 s 触发 Force 预切；逗号子段仅 4.47 s（未超预算）但内含
    // 1.89 s 强停顿候选，必须重新进入 DP 拆开。
    let raw = [
        ("Okay,", 0.0, 0.27),
        ("so", 2.16, 2.52),
        ("we", 2.54, 2.68),
        ("have", 2.68, 3.17),
        ("bullish", 3.53, 3.79),
        ("POIs,", 3.79, 4.47),
        ("bullish", 4.72, 5.07),
        ("five", 5.08, 5.27),
        ("minute", 5.27, 5.56),
        ("FVG,", 5.65, 6.36),
        ("ready.", 6.40, 6.90),
    ];
    let words: Vec<WordTokenDto> = raw
        .iter()
        .map(|(t, s, e)| WordTokenDto {
            start: *s,
            end: *e,
            word: (*t).to_string(),
        })
        .collect();
    let response = build_source_sentences_from_words(request_with_vad(
        words,
        "en",
        "standard",
        vec![(0.0, 0.4), (2.1, 3.2), (3.5, 4.5), (4.7, 7.0)],
    ))
    .expect("step2 should build sentences");
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert_eq!(
        texts[0], "Okay,",
        "strong pause inside subspan must split: {texts:?}"
    );
    assert!(
        texts[1].starts_with("so we have bullish POIs,"),
        "clause after pause should start next cue: {texts:?}"
    );
}

#[test]
fn p0_r7_force_subspan_requires_strong_pause_on_same_eligible_boundary() {
    // R7 最小复现：整段 > 6.5 s，逗号前子段在预算内；只有同一边界同时满足
    // >= pause_strong (1150 ms) 且通过资格检查时才触发 Force 子段重算。
    let run_case = |delta_gap_sec: f64| -> Vec<String> {
        let raw_words = [
            "Alpha",
            "beta",
            "gamma",
            "delta",
            "echo",
            "foxtrot",
            "golf",
            "hotel,",
            "india",
            "kilo",
            "mike",
            "november.",
        ];
        let mut t = 0.0;
        let mut words = Vec::with_capacity(raw_words.len());
        for w in raw_words {
            let start = t;
            let end = start + 0.5;
            words.push(WordTokenDto {
                start,
                end,
                word: w.to_string(),
            });
            t = end
                + if w == "delta" {
                    delta_gap_sec
                } else if w == "hotel," {
                    0.2
                } else {
                    0.0
                };
        }
        let response = build_source_sentences_from_words(request_with_vad(
            words,
            "en",
            "standard",
            vec![(0.0, t + 1.0)],
        ))
        .expect("step2 should build sentences");
        response
            .translation_sentences
            .into_iter()
            .map(|s| s.text)
            .collect()
    };

    let below = run_case(1.149);
    assert_eq!(
        below.len(),
        2,
        "1149 ms ordinary pause must not trigger Force subspan: {below:?}"
    );
    let at_threshold = run_case(1.150);
    assert_eq!(
        at_threshold.len(),
        3,
        "1150 ms strong pause must trigger Force subspan: {at_threshold:?}"
    );
}

#[test]
fn p0_r9_strong_pause_threshold_is_offset_invariant_for_gap_and_vad() {
    // R9：同一段话整体偏移 0 s 或 30 s 时，纯词间隔与「850 ms 词间隔 + 目标长度 VAD 静音」
    // 在 1149 / 1150 / 1151 ms 处必须得到完全一致的 word_end。
    let raw_words = [
        "Alpha",
        "beta",
        "gamma",
        "delta",
        "echo",
        "foxtrot",
        "golf",
        "hotel,",
        "india",
        "kilo",
        "mike",
        "november.",
    ];
    for offset_ms in [0_i64, 30_000_i64] {
        for use_vad_silence in [false, true] {
            for (target_gap_ms, expected_ends) in [
                (1_149_i64, vec![7usize, 11]),
                (1_150_i64, vec![3usize, 7, 11]),
                (1_151_i64, vec![3usize, 7, 11]),
            ] {
                let mut t_ms = offset_ms;
                let mut words = Vec::with_capacity(raw_words.len());
                let mut delta_end_ms = 0_i64;
                for w in raw_words {
                    let start_ms = t_ms;
                    let end_ms = start_ms + 500;
                    words.push(WordTokenDto {
                        start: start_ms as f64 / 1000.0,
                        end: end_ms as f64 / 1000.0,
                        word: w.to_string(),
                    });
                    if w == "delta" {
                        delta_end_ms = end_ms;
                    }
                    t_ms = end_ms
                        + if w == "delta" {
                            if use_vad_silence { 850 } else { target_gap_ms }
                        } else if w == "hotel," {
                            200
                        } else {
                            0
                        };
                }
                let vad = if use_vad_silence {
                    // 词间 gap 固定 850 ms，中点在 delta_end_ms + 425；静音居中覆盖目标长度。
                    let mid_ms = delta_end_ms + 425;
                    let sil_start_ms = mid_ms - target_gap_ms / 2;
                    let sil_end_ms = sil_start_ms + target_gap_ms;
                    vec![
                        (offset_ms as f64 / 1000.0, sil_start_ms as f64 / 1000.0),
                        (sil_end_ms as f64 / 1000.0, (t_ms + 1_000) as f64 / 1000.0),
                    ]
                } else {
                    vec![(offset_ms as f64 / 1000.0, (t_ms + 1_000) as f64 / 1000.0)]
                };
                let response = build_source_sentences_from_words(request_with_vad(
                    words, "en", "standard", vad,
                ))
                .expect("step2 should build sentences");
                let ends: Vec<usize> = response
                    .translation_sentences
                    .iter()
                    .map(|s| s.word_end)
                    .collect();
                assert_eq!(
                    ends, expected_ends,
                    "offset_ms={offset_ms} use_vad_silence={use_vad_silence} target_gap_ms={target_gap_ms}"
                );
            }
        }
    }
}

#[test]
fn p0_r7_strong_pause_on_ineligible_boundary_does_not_combine_with_other_boundary() {
    // 若强停顿落在不可切边界（如开括号后），不能与另一处仅满足普通停顿的边界拼成放行条件。
    let raw_words = [
        "Alpha",
        "beta",
        "gamma",
        "delta",
        "echo",
        "(",
        "foxtrot",
        "golf",
        "hotel,",
        "india",
        "kilo",
        "mike",
        "november.",
    ];
    let mut t = 0.0;
    let mut words = Vec::with_capacity(raw_words.len());
    for w in raw_words {
        let start = t;
        let end = start + 0.45;
        words.push(WordTokenDto {
            start,
            end,
            word: w.to_string(),
        });
        t = end
            + match w {
                // delta -> echo 仅普通停顿 0.85 s（合格但 < pause_strong）
                "delta" => 0.85,
                // ( -> foxtrot 为强停顿 1.30 s（但开括号后不可切）
                "(" => 1.30,
                "hotel," => 0.20,
                _ => 0.0,
            };
    }
    let response = build_source_sentences_from_words(request_with_vad(
        words,
        "en",
        "standard",
        vec![(0.0, t + 1.0)],
    ))
    .expect("step2 should build sentences");
    let texts: Vec<&str> = response
        .translation_sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert_eq!(
        texts.len(),
        2,
        "ineligible strong pause must not combine with separate ordinary pause: {texts:?}"
    );
}

#[test]
fn p1_vad_refine_exact_matrix_fixes_4_001_minus_2_001_and_separates_legacy() {
    use super::{
        BoundaryDiagRow, LayoutOptions, SentenceBoundaryRequest, SplitReason,
        build_source_sentences_with_options,
    };

    let make_req = |left_end_ms: u64, gap_ms: u64, vad_refine: bool| {
        let left_end = (left_end_ms as f64) / 1000.0;
        let right_start = ((left_end_ms + gap_ms) as f64) / 1000.0;
        let words = vec![
            WordTokenDto {
                start: ((left_end_ms - 300) as f64) / 1000.0,
                end: left_end,
                word: "3".into(),
            },
            WordTokenDto {
                start: right_start,
                end: ((left_end_ms + gap_ms + 400) as f64) / 1000.0,
                word: ".14".into(),
            },
        ];
        SentenceBoundaryRequest {
            task_id: "t".into(),
            media_path: "m".into(),
            source_lang: "zh".into(),
            subtitle_length_preset: "standard".into(),
            words,
            vad_speech_segments: vec![(0.0, 5.0)],
            vad_refine,
        }
    };

    for vad_refine in [false, true] {
        for left_end_ms in [2000_u64, 2001] {
            for gap_ms in [1999_u64, 2000, 2001] {
                let mut legacy_diag: Vec<BoundaryDiagRow> = Vec::new();
                let legacy = build_source_sentences_with_options(
                    make_req(left_end_ms, gap_ms, vad_refine),
                    LayoutOptions::legacy_p0(),
                    None,
                    Some(&mut legacy_diag),
                )
                .expect("legacy");

                let mut p1_diag: Vec<BoundaryDiagRow> = Vec::new();
                let p1 = build_source_sentences_with_options(
                    make_req(left_end_ms, gap_ms, vad_refine),
                    LayoutOptions::p1(),
                    None,
                    Some(&mut p1_diag),
                )
                .expect("p1");

                let expect_p1_split = vad_refine && gap_ms > 2000;
                assert_eq!(
                    p1.translation_sentences.len(),
                    if expect_p1_split { 2 } else { 1 },
                    "p1 refine={vad_refine} left_end_ms={left_end_ms} gap={gap_ms}"
                );
                assert_eq!(
                    p1_diag[0].orig_hard_reason,
                    expect_p1_split.then_some(SplitReason::VadGap),
                    "p1 reason refine={vad_refine} left_end_ms={left_end_ms} gap={gap_ms}"
                );

                // 冻结 P0 在 (2001ms, 2000ms, refine=true) 下因 4.001 - 2.001 浮点抖动误切为 2 条。
                let is_legacy_float_bug = vad_refine && left_end_ms == 2001 && gap_ms == 2000;
                assert_eq!(
                    legacy.translation_sentences.len(),
                    if expect_p1_split || is_legacy_float_bug {
                        2
                    } else {
                        1
                    },
                    "legacy refine={vad_refine} left_end_ms={left_end_ms} gap={gap_ms}"
                );
                assert_eq!(
                    legacy_diag[0].orig_hard_reason,
                    (expect_p1_split || is_legacy_float_bug).then_some(SplitReason::VadGap),
                    "legacy reason refine={vad_refine} left_end_ms={left_end_ms} gap={gap_ms}"
                );
            }
        }
    }
}

#[test]
fn p1_narrow_numeric_protects_decimals_thousands_and_releases_percent_currency_list() {
    use super::{BoundaryDiagRow, LayoutOptions, SplitReason, build_source_sentences_with_options};

    let pair_req = |left: &str, right: &str, gap_sec: f64| {
        let words = vec![
            WordTokenDto {
                start: 0.0,
                end: 0.3,
                word: left.into(),
            },
            WordTokenDto {
                start: 0.3 + gap_sec,
                end: 0.7 + gap_sec,
                word: right.into(),
            },
        ];
        request_with_vad(words, "zh", "standard", vec![(0.0, 5.0)])
    };

    // 正例（紧邻 30 ms）：小数与严格三位千分位在 P1 下仍为 1 条且 base_cost = INFINITY。
    for (l, r) in [("3", ".14"), ("1", ",000"), ("1,", "000")] {
        let mut diag: Vec<BoundaryDiagRow> = Vec::new();
        let out = build_source_sentences_with_options(
            pair_req(l, r, 0.03),
            LayoutOptions::p1(),
            None,
            Some(&mut diag),
        )
        .expect("numeric valid");
        assert_eq!(out.translation_sentences.len(), 1, "{l}|{r}");
        assert!(diag[0].numeric_narrow, "{l}|{r}");
        assert_eq!(diag[0].base_cost, Some(f64::INFINITY), "{l}|{r}");
    }

    // 句末优先：3.|14 与 3.|.14 在中文下由句末硬切为 2 条。
    for (l, r) in [("3.", "14"), ("3.", ".14")] {
        let mut diag: Vec<BoundaryDiagRow> = Vec::new();
        let out = build_source_sentences_with_options(
            pair_req(l, r, 0.03),
            LayoutOptions::p1(),
            None,
            Some(&mut diag),
        )
        .expect("terminal priority");
        assert_eq!(out.translation_sentences.len(), 2, "{l}|{r}");
        assert_eq!(
            diag[0].orig_hard_reason,
            Some(SplitReason::TerminalPunctuation),
            "{l}|{r}"
        );
    }

    // 反例（2400 ms，精修关闭）：旧判据误锁为 INFINITY，P1 窄化后恢复为有限代价候选。
    for (l, r) in [
        ("1%", "2%"),
        ("10", "$20"),
        ("10,", "20"),
        ("1,", "0000"),
        ("1", ",0000"),
    ] {
        let mut legacy_diag: Vec<BoundaryDiagRow> = Vec::new();
        let _ = build_source_sentences_with_options(
            pair_req(l, r, 2.4),
            LayoutOptions::legacy_p0(),
            None,
            Some(&mut legacy_diag),
        )
        .expect("legacy");
        assert!(legacy_diag[0].numeric_legacy, "legacy should hit {l}|{r}");
        assert_eq!(
            legacy_diag[0].base_cost,
            Some(f64::INFINITY),
            "legacy locked {l}|{r}"
        );

        let mut p1_diag: Vec<BoundaryDiagRow> = Vec::new();
        let _ = build_source_sentences_with_options(
            pair_req(l, r, 2.4),
            LayoutOptions::p1(),
            None,
            Some(&mut p1_diag),
        )
        .expect("p1");
        assert!(!p1_diag[0].numeric_narrow, "p1 should release {l}|{r}");
        assert!(
            p1_diag[0].base_cost.is_some_and(f64::is_finite),
            "p1 base_cost must be finite for {l}|{r}: {:?}",
            p1_diag[0].base_cost
        );
    }
}

#[test]
fn p1_may_cut_two_way_reachability_on_xiaoyao_die_die() {
    use super::{BoundaryDiagRow, LayoutOptions, build_source_sentences_with_options};

    let make_req = || {
        request_with_vad(
            vec![
                WordTokenDto {
                    start: 954.920,
                    end: 955.080,
                    word: "爹".into(),
                },
                WordTokenDto {
                    start: 956.680,
                    end: 956.760,
                    word: "爹。".into(),
                },
            ],
            "zh",
            "standard",
            vec![(954.010, 954.790), (957.440, 958.640)],
        )
    };

    // 冻结 P0：jieba 词内无穷大代价封锁候选；同时旧质量门因强停顿置 true 而删除整段保留方案。
    // 因此若只把无穷大改成有限高代价而不拆质量门，就会被迫切开（R15 反例）。
    let mut p0_diag: Vec<BoundaryDiagRow> = Vec::new();
    let p0 = build_source_sentences_with_options(
        make_req(),
        LayoutOptions::legacy_p0(),
        None,
        Some(&mut p0_diag),
    )
    .expect("p0");
    assert_eq!(p0.translation_sentences.len(), 1);
    assert_eq!(p0_diag[0].base_cost, Some(f64::INFINITY));
    assert!(!p0_diag[0].local_candidate_ok);
    assert!(!p0_diag[0].dp_path_reachable);
    assert!(!p0_diag[0].whole_span_reachable);

    // P1 + 高代价软候选：双向都可达，不切（1 条）胜出。
    let high = std::collections::HashMap::from([(0usize, 1_000_000.0)]);
    let mut high_diag: Vec<BoundaryDiagRow> = Vec::new();
    let high_out = build_source_sentences_with_options(
        make_req(),
        LayoutOptions::p1(),
        Some(&high),
        Some(&mut high_diag),
    )
    .expect("p1 high");
    assert_eq!(high_out.translation_sentences.len(), 1);
    assert!(high_diag[0].local_candidate_ok);
    assert!(high_diag[0].dp_path_reachable);
    assert!(high_diag[0].whole_span_reachable);
    assert!(!high_diag[0].final_cut);

    // P1 + 低代价软候选：双向都可达，切开（2 条）胜出。
    let low = std::collections::HashMap::from([(0usize, 0.0)]);
    let mut low_diag: Vec<BoundaryDiagRow> = Vec::new();
    let low_out = build_source_sentences_with_options(
        make_req(),
        LayoutOptions::p1(),
        Some(&low),
        Some(&mut low_diag),
    )
    .expect("p1 low");
    assert_eq!(low_out.translation_sentences.len(), 2);
    assert!(low_diag[0].local_candidate_ok);
    assert!(low_diag[0].dp_path_reachable);
    assert!(low_diag[0].whole_span_reachable);
    assert!(low_diag[0].final_cut);
}

#[test]
fn p1_f1_ownership_prevents_double_counting_and_keeps_digit_overlap() {
    use super::{BoundaryDiagRow, LayoutOptions, build_source_sentences_with_options};

    // 单个 VAD 静音 [1.0, 2.0]：边界 0 ([1.0, 1.6]) 交叠 600ms，边界 1 ([1.6, 2.0]) 交叠 400ms。
    // F1 应唯一归属给边界 0，边界 1 的 peak_ms / full_ms 为 0；数字粘着仍通过独立实际交集查询。
    let words = vec![
        WordTokenDto {
            start: 0.5,
            end: 1.0,
            word: "21".into(),
        },
        WordTokenDto {
            start: 1.6,
            end: 1.6,
            word: "歳".into(),
        },
        WordTokenDto {
            start: 2.0,
            end: 2.5,
            word: "です。".into(),
        },
    ];
    let vad = vec![(0.0, 1.0), (2.0, 3.0)];
    let mut diag: Vec<BoundaryDiagRow> = Vec::new();
    let _ = build_source_sentences_with_options(
        request_with_vad(words, "ja", "standard", vad.clone()),
        LayoutOptions::p1(),
        None,
        Some(&mut diag),
    )
    .expect("p1");
    assert_eq!(diag[0].peak_ms, 600);
    assert_eq!(diag[0].full_ms, 1000);
    assert_eq!(diag[0].owned_silence_count, 1);
    assert_eq!(diag[1].peak_ms, 0);
    assert_eq!(diag[1].full_ms, 0);
    assert_eq!(diag[1].owned_silence_count, 0);

    // 实际交集查询保持独立：对边界 1 仍返回 0.4s，不被归属置零。
    let idx = super::vad_align::SpeechSegmentIndex::new(vad);
    assert!((idx.silence_overlap_sec(1.6, 2.0) - 0.4).abs() < 1e-9);
}

#[test]
fn p1_diag_is_strictly_read_only_and_leaves_output_unchanged() {
    use super::{BoundaryDiagRow, LayoutOptions, build_source_sentences_with_options};

    let make_req = || {
        request_with_vad(
            vec![
                WordTokenDto {
                    start: 0.0,
                    end: 0.4,
                    word: "Hello,".into(),
                },
                WordTokenDto {
                    start: 0.6,
                    end: 1.0,
                    word: "10".into(),
                },
                WordTokenDto {
                    start: 3.4,
                    end: 3.8,
                    word: "$20".into(),
                },
                WordTokenDto {
                    start: 3.8,
                    end: 4.2,
                    word: "today.".into(),
                },
            ],
            "en",
            "standard",
            vec![(0.0, 1.1), (3.3, 4.3)],
        )
    };

    for opts in [LayoutOptions::legacy_p0(), LayoutOptions::p1()] {
        let mut diag: Vec<BoundaryDiagRow> = Vec::new();
        let without = build_source_sentences_with_options(make_req(), opts, None, None)
            .expect("without diag");
        let with = build_source_sentences_with_options(make_req(), opts, None, Some(&mut diag))
            .expect("with diag");
        assert_eq!(diag.len(), 3);
        let a_txt: Vec<_> = without
            .translation_sentences
            .iter()
            .map(|s| (s.start_ms, s.end_ms, s.text.as_str()))
            .collect();
        let b_txt: Vec<_> = with
            .translation_sentences
            .iter()
            .map(|s| (s.start_ms, s.end_ms, s.text.as_str()))
            .collect();
        assert_eq!(a_txt, b_txt);
        assert_eq!(without.boundaries.len(), with.boundaries.len());
    }
}

#[test]
#[ignore]
fn p1_eval_cohere_corpus() {
    use super::{
        BoundaryDiagRow, LayoutOptions, SentenceBoundaryRequest, SplitReason,
        build_source_sentences_with_options,
    };
    use crate::timeline::Timeline;
    use std::fmt::Write as _;

    let seg_eval = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tmp")
        .join("seg_eval");
    let cohere_dir = seg_eval.join("cohere");
    let mut paths: Vec<std::path::PathBuf> = std::fs::read_dir(&cohere_dir)
        .expect("read cohere dir")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with(".timeline.json") && n != "zh_zatan.timeline.json")
        })
        .collect();
    paths.sort();
    assert_eq!(paths.len(), 30, "expected 30 cohere assets excl zh_zatan");

    let mut total_silences = 0usize;
    let mut total_ov = 0usize;
    let mut total_tol = 0usize;
    let mut total_orphan = 0usize;
    let mut peak_ge_1500 = 0usize;
    let mut peak_hard = 0usize;
    let mut peak_split_non_hard = 0usize;
    let mut peak_merged = 0usize;
    let mut peak_bound_non_hard_split = 0usize;
    let mut peak_bound_merged = 0usize;
    let mut gap_only_2000 = 0usize;
    let mut p0_vs_p1_diff_files = 0usize;
    let mut total_added_cuts = 0usize;
    let mut total_removed_cuts = 0usize;
    let mut cut_diff_tsv = String::from(
        "cid\tlang\tkind\tidx\tleft_end_ms\tright_start_ms\tleft_word\tright_word\tg_ms\tfull_ms\tpeak_ms\tp0_hard\tp1_hard\tp0_cost\tp1_cost\tp0_num_narrow\tp1_cut\n",
    );

    let mut tsv = String::from(
        "cid\tlang\tidx\tleft_end_ms\tright_start_ms\tleft_word\tright_word\tg_ms\tfull_ms\tpeak_ms\tsum_ms\towned\torig_hard\tnum_legacy\tnum_narrow\tbase_cost\tlocal_ok\tdp_ok\twhole_ok\tfinal_cut\teval_bound\n",
    );

    for path in &paths {
        let cid = path
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .trim_end_matches(".timeline.json");
        let raw = std::fs::read_to_string(path).expect("read timeline");
        let tl: Timeline = serde_json::from_str(&raw).expect("parse timeline");
        let req_for = || SentenceBoundaryRequest {
            task_id: cid.to_string(),
            media_path: tl.media.clone(),
            source_lang: tl.lang.clone(),
            subtitle_length_preset: tl.preset.clone(),
            words: tl
                .words
                .iter()
                .map(|w| WordTokenDto {
                    start: w.start,
                    end: w.end,
                    word: w.text.clone(),
                })
                .collect(),
            vad_speech_segments: tl.vad_speech_segments.clone(),
            vad_refine: tl.vad_refine,
        };

        let p0_no_diag =
            build_source_sentences_with_options(req_for(), LayoutOptions::legacy_p0(), None, None)
                .expect("p0 no diag");
        let mut p0_diag: Vec<BoundaryDiagRow> = Vec::new();
        let p0_with_diag = build_source_sentences_with_options(
            req_for(),
            LayoutOptions::legacy_p0(),
            None,
            Some(&mut p0_diag),
        )
        .expect("p0 diag");
        assert_eq!(
            p0_no_diag.translation_sentences.len(),
            p0_with_diag.translation_sentences.len(),
            "diag changed count on {cid}"
        );
        for (a, b) in p0_no_diag
            .translation_sentences
            .iter()
            .zip(&p0_with_diag.translation_sentences)
        {
            assert_eq!(
                (a.start_ms, a.end_ms, &a.text),
                (b.start_ms, b.end_ms, &b.text)
            );
        }

        let p1_no_diag =
            build_source_sentences_with_options(req_for(), LayoutOptions::p1(), None, None)
                .expect("p1 no diag");
        let mut p1_diag: Vec<BoundaryDiagRow> = Vec::new();
        let p1 = build_source_sentences_with_options(
            req_for(),
            LayoutOptions::p1(),
            None,
            Some(&mut p1_diag),
        )
        .expect("p1 diag");
        let p1_no_key: Vec<_> = p1_no_diag
            .translation_sentences
            .iter()
            .map(|s| (s.start_ms, s.end_ms, s.text.as_str()))
            .collect();
        let p1_key: Vec<_> = p1
            .translation_sentences
            .iter()
            .map(|s| (s.start_ms, s.end_ms, s.text.as_str()))
            .collect();
        assert_eq!(p1_no_key, p1_key, "p1 diag changed output on {cid}");
        assert_eq!(
            p0_diag.len(),
            p1_diag.len(),
            "aligned boundary count mismatch on {cid}"
        );

        let mut file_added = 0usize;
        let mut file_removed = 0usize;
        for (a, b) in p0_diag.iter().zip(&p1_diag) {
            if a.final_cut != b.final_cut {
                let kind = if b.final_cut {
                    file_added += 1;
                    total_added_cuts += 1;
                    "added"
                } else {
                    file_removed += 1;
                    total_removed_cuts += 1;
                    "removed"
                };
                let fmt_cost = |c: Option<f64>| {
                    c.map(|v| {
                        if v.is_infinite() {
                            "inf".to_string()
                        } else {
                            format!("{v:.3}")
                        }
                    })
                    .unwrap_or_default()
                };
                let _ = writeln!(
                    cut_diff_tsv,
                    "{cid}\t{}\t{kind}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                    tl.lang,
                    a.boundary_idx,
                    a.left_end_ms,
                    a.right_start_ms,
                    a.left_word.replace('\t', " "),
                    a.right_word.replace('\t', " "),
                    a.gap_ms,
                    b.full_ms,
                    b.peak_ms,
                    a.orig_hard_reason
                        .map(|h| format!("{h:?}"))
                        .unwrap_or_default(),
                    b.orig_hard_reason
                        .map(|h| format!("{h:?}"))
                        .unwrap_or_default(),
                    fmt_cost(a.base_cost),
                    fmt_cost(b.base_cost),
                    b.numeric_narrow,
                    b.final_cut,
                );
            }
        }
        let p0_key: Vec<_> = p0_no_diag
            .translation_sentences
            .iter()
            .map(|s| (s.start_ms, s.end_ms, s.text.as_str()))
            .collect();
        if p0_key != p1_key || file_added > 0 || file_removed > 0 {
            p0_vs_p1_diff_files += 1;
            println!(
                "DIFF {cid}: p0={} p1={} (delta={:+}, added={file_added}, removed={file_removed})",
                p0_key.len(),
                p1_key.len(),
                p1_key.len() as isize - p0_key.len() as isize
            );
        }

        let own = super::vad_align::SilenceOwnership::compute(
            &p0_with_diag.words,
            &tl.vad_speech_segments,
        );
        total_silences += own.silences_ms.len();
        total_ov += own.overlap_owned_count;
        total_tol += own.tol_only_count;
        total_orphan += own.orphan_count;

        // eval-only bound 信号（仅用于评测脚本复核 R18 的 178 vs 157，不进入产品规则）。
        let profile = super::profile::profile_for_lang(&tl.lang);
        let hard_ends: std::collections::HashSet<usize> = p0_diag
            .iter()
            .filter(|r| r.orig_hard_reason.is_some())
            .map(|r| r.boundary_idx)
            .collect();
        let mut hard_pts: Vec<(usize, SplitReason)> = hard_ends
            .iter()
            .map(|&i| (i, SplitReason::TerminalPunctuation))
            .collect();
        hard_pts.sort_by_key(|(i, _)| *i);
        let hard_spans =
            super::semantic::split_points_to_spans(p0_with_diag.words.len(), &hard_pts);
        let mut eval_bound = vec![false; p0_diag.len()];
        for (s, e) in hard_spans {
            if e <= s {
                continue;
            }
            let span_text: String = p0_with_diag.words[s..=e]
                .iter()
                .map(|w| w.word.as_str())
                .collect();
            let advisor = profile.word_boundary_advisor(&span_text);
            let mut off = 0usize;
            for idx in s..e {
                let lw = &p0_with_diag.words[idx].word;
                let rw = &p0_with_diag.words[idx + 1].word;
                off += lw.len();
                let is_b = if tl.lang == "zh" {
                    let core_end = super::boundary_rules::token_core_end_byte(lw);
                    let ok = match advisor.is_word_boundary(off) {
                        Some(true) => true,
                        Some(false) => {
                            if core_end > 0 {
                                let co = off.saturating_sub(lw.len().saturating_sub(core_end));
                                co != off && matches!(advisor.is_word_boundary(co), Some(true))
                            } else {
                                false
                            }
                        }
                        None => true,
                    };
                    !ok
                } else if tl.lang == "ja" {
                    super::boundary_rules::is_japanese_lexical_bind(lw, rw)
                } else {
                    false
                };
                eval_bound[idx] = is_b;
            }
        }

        for r in &p0_diag {
            let eb = eval_bound[r.boundary_idx];
            if r.peak_ms >= 1500 {
                peak_ge_1500 += 1;
                if r.orig_hard_reason.is_some() {
                    peak_hard += 1;
                } else if r.final_cut {
                    peak_split_non_hard += 1;
                    if eb {
                        peak_bound_non_hard_split += 1;
                    }
                } else {
                    peak_merged += 1;
                    if eb {
                        peak_bound_merged += 1;
                    }
                }
            } else if r.gap_ms >= 2000 {
                gap_only_2000 += 1;
            }
            if r.peak_ms >= 1500 || r.gap_ms >= 2000 || r.numeric_legacy != r.numeric_narrow {
                let bc = r
                    .base_cost
                    .map(|v| {
                        if v.is_infinite() {
                            "inf".to_string()
                        } else {
                            format!("{v:.3}")
                        }
                    })
                    .unwrap_or_default();
                let oh = r
                    .orig_hard_reason
                    .map(|h| format!("{h:?}"))
                    .unwrap_or_default();
                let _ = writeln!(
                    tsv,
                    "{cid}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{oh}\t{}\t{}\t{bc}\t{}\t{}\t{}\t{}\t{eb}",
                    tl.lang,
                    r.boundary_idx,
                    r.left_end_ms,
                    r.right_start_ms,
                    r.left_word.replace('\t', " "),
                    r.right_word.replace('\t', " "),
                    r.gap_ms,
                    r.full_ms,
                    r.peak_ms,
                    r.sum_ms,
                    r.owned_silence_count,
                    r.numeric_legacy,
                    r.numeric_narrow,
                    r.local_candidate_ok,
                    r.dp_path_reachable,
                    r.whole_span_reachable,
                    r.final_cut,
                );
            }
        }
    }

    let out_tsv = seg_eval.join("p1_f1_diag.tsv");
    std::fs::write(&out_tsv, tsv).expect("write diag tsv");
    let diff_tsv = seg_eval.join("p1_vs_p0_cut_diff.tsv");
    std::fs::write(&diff_tsv, cut_diff_tsv).expect("write cut diff tsv");

    println!("F1: silences={total_silences} ov={total_ov} tol={total_tol} orphan={total_orphan}");
    println!(
        "PEAK>=1500: total={peak_ge_1500} hard={peak_hard} split_non_hard={peak_split_non_hard} merged={peak_merged}"
    );
    println!(
        "R18_DIAG: peak_only_add={} ({peak_split_non_hard} split + {peak_merged} merged), minus_bound_add={} ({} split + {} merged), gap_only_2000={gap_only_2000}, p0_vs_p1_diff_files={p0_vs_p1_diff_files}, added_cuts={total_added_cuts}, removed_cuts={total_removed_cuts}",
        peak_split_non_hard + peak_merged,
        (peak_split_non_hard - peak_bound_non_hard_split) + (peak_merged - peak_bound_merged),
        peak_split_non_hard - peak_bound_non_hard_split,
        peak_merged - peak_bound_merged,
    );
    assert_eq!(total_silences, 14734);
    assert_eq!(total_ov, 14463);
    assert_eq!(total_tol, 109);
    assert_eq!(total_orphan, 162);
    assert_eq!(peak_ge_1500, 751);
    assert_eq!(peak_hard, 573);
    assert_eq!(peak_split_non_hard, 133);
    assert_eq!(peak_merged, 45);
    assert_eq!(gap_only_2000, 212);
}

#[test]
fn p1_r20_vad_union_consistent_for_index_rhythm_and_f1() {
    use super::{LayoutOptions, build_source_sentences_with_options, vad_align};

    // R20 #2：嵌套/乱序/重复/接触/无效段应清洗出统一并集，避免索引把嵌套段间隙误作静音。
    let messy = vec![
        (f64::NAN, 1.0),
        (5.0, 6.0),
        (1.0, 2.0),
        (0.0, 4.0),
        (0.0, 4.0), // 重复
        (3.0, 2.0), // 反向
        (4.0, 4.0), // 空段
    ];
    let clean = vec![(0.0, 4.0), (5.0, 6.0)];
    let union = vad_align::speech_segments_union_sec(&messy);
    assert_eq!(union, clean);
    let idx = vad_align::SpeechSegmentIndex::new(union);
    assert_eq!(idx.silence_overlap_sec(2.5, 3.5), 0.0);

    // 等价输入下 P1 的 micro_chunks、逐界 base_cost 和输出完全一致；正短静音 (2.0, 2.05) 不得被抹平。
    // 若 mod.rs 误把未清洗原段交给 SpeechSegmentIndex，nested 段 (1,2) 会把 [2.5,3.5] 误判为 1s 静音，
    // 导致 21|歳 的 base_cost 从 INFINITY 变成有限值且 hard_split_after 从 false 变成 true。
    let words = vec![
        WordTokenDto {
            start: 2.0,
            end: 2.5,
            word: "21".into(),
        },
        WordTokenDto {
            start: 3.5,
            end: 4.0,
            word: "歳".into(),
        },
        WordTokenDto {
            start: 4.0,
            end: 4.5,
            word: "です。".into(),
        },
    ];
    let mut diag_a = Vec::new();
    let a = build_source_sentences_with_options(
        request_with_vad(words.clone(), "ja", "standard", messy),
        LayoutOptions::p1(),
        None,
        Some(&mut diag_a),
    )
    .expect("messy");
    let mut diag_b = Vec::new();
    let b = build_source_sentences_with_options(
        request_with_vad(words, "ja", "standard", clean),
        LayoutOptions::p1(),
        None,
        Some(&mut diag_b),
    )
    .expect("clean");
    let key = |r: &super::SourceSentenceStep2| {
        r.translation_sentences
            .iter()
            .map(|s| (s.start_ms, s.end_ms, s.text.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(key(&a), key(&b));
    assert!(!a.micro_chunks[0].hard_split_after);
    assert!(!b.micro_chunks[0].hard_split_after);
    assert_eq!(diag_a[0].base_cost, Some(f64::INFINITY));
    assert_eq!(diag_b[0].base_cost, Some(f64::INFINITY));
    assert_eq!(
        vad_align::preprocess_vad_silences_ms(&[(0.0, 2.0), (2.05, 4.0)]),
        vec![(2000, 2050)]
    );
}

#[test]
fn p1_r20_force_subspan_enters_dp_for_legal_soft_may_cut() {
    use super::{BoundaryDiagRow, LayoutOptions, build_source_sentences_with_options};

    // R20 #3a：沿用 R7 英文 1149 ms 用例，仅在 delta|echo (idx=3) 注入软候选。
    let make_req = || {
        let raw_words = [
            "Alpha",
            "beta",
            "gamma",
            "delta",
            "echo",
            "foxtrot",
            "golf",
            "hotel,",
            "india",
            "kilo",
            "mike",
            "november.",
        ];
        let mut t = 0.0;
        let mut words = Vec::with_capacity(raw_words.len());
        for w in raw_words {
            let start = t;
            let end = start + 0.5;
            words.push(WordTokenDto {
                start,
                end,
                word: w.to_string(),
            });
            t = end
                + if w == "delta" {
                    1.149
                } else if w == "hotel," {
                    0.2
                } else {
                    0.0
                };
        }
        request_with_vad(words, "en", "standard", vec![(0.0, t + 1.0)])
    };

    let ctrl = build_source_sentences_with_options(make_req(), LayoutOptions::p1(), None, None)
        .expect("ctrl");
    assert_eq!(ctrl.translation_sentences.len(), 2);

    let high = std::collections::HashMap::from([(3usize, 1_000_000.0)]);
    let mut high_diag: Vec<BoundaryDiagRow> = Vec::new();
    let high_out = build_source_sentences_with_options(
        make_req(),
        LayoutOptions::p1(),
        Some(&high),
        Some(&mut high_diag),
    )
    .expect("high");
    assert_eq!(high_out.translation_sentences.len(), 2);
    assert!(high_diag[3].local_candidate_ok);
    assert!(high_diag[3].dp_path_reachable);
    assert!(high_diag[3].whole_span_reachable);
    assert!(!high_diag[3].final_cut);
    assert_eq!(
        high_out.translation_sentences[1].text,
        ctrl.translation_sentences[1].text
    );

    let low = std::collections::HashMap::from([(3usize, 0.0)]);
    let mut low_diag: Vec<BoundaryDiagRow> = Vec::new();
    let low_out = build_source_sentences_with_options(
        make_req(),
        LayoutOptions::p1(),
        Some(&low),
        Some(&mut low_diag),
    )
    .expect("low");
    assert_eq!(low_out.translation_sentences.len(), 3);
    assert!(low_diag[3].local_candidate_ok);
    assert!(low_diag[3].dp_path_reachable);
    assert!(low_diag[3].final_cut);
    assert_eq!(
        low_out.translation_sentences[2].text,
        ctrl.translation_sentences[1].text
    );
}

#[test]
fn p1_r20_soft_may_cut_rejects_non_finite_and_must_join_structure() {
    use super::{BoundaryDiagRow, LayoutOptions, build_source_sentences_with_options};

    // R20 #3b：结构约束 (3|.14) 即使注入 cost=0.0 也不得被软化放行。
    let num_req = || {
        request_with_vad(
            vec![
                WordTokenDto {
                    start: 0.0,
                    end: 0.3,
                    word: "3".into(),
                },
                WordTokenDto {
                    start: 0.33,
                    end: 0.73,
                    word: ".14".into(),
                },
            ],
            "zh",
            "standard",
            vec![(0.0, 5.0)],
        )
    };
    let inject_zero = std::collections::HashMap::from([(0usize, 0.0)]);
    let mut num_diag: Vec<BoundaryDiagRow> = Vec::new();
    let num_out = build_source_sentences_with_options(
        num_req(),
        LayoutOptions::p1(),
        Some(&inject_zero),
        Some(&mut num_diag),
    )
    .expect("num");
    assert_eq!(num_out.translation_sentences.len(), 1);
    assert_eq!(num_diag[0].base_cost, Some(f64::INFINITY));
    assert!(!num_diag[0].local_candidate_ok);
    assert!(!num_diag[0].dp_path_reachable);

    // 非有限代价 (NaN / +inf / -inf) 必须被拒绝。
    let die_req = || {
        request_with_vad(
            vec![
                WordTokenDto {
                    start: 954.920,
                    end: 955.080,
                    word: "爹".into(),
                },
                WordTokenDto {
                    start: 956.680,
                    end: 956.760,
                    word: "爹。".into(),
                },
            ],
            "zh",
            "standard",
            vec![(954.010, 954.790), (957.440, 958.640)],
        )
    };
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let m = std::collections::HashMap::from([(0usize, bad)]);
        let mut diag: Vec<BoundaryDiagRow> = Vec::new();
        let out = build_source_sentences_with_options(
            die_req(),
            LayoutOptions::p1(),
            Some(&m),
            Some(&mut diag),
        )
        .expect("bad cost");
        assert_eq!(out.translation_sentences.len(), 1, "bad={bad}");
        assert_eq!(diag[0].base_cost, Some(f64::INFINITY), "bad={bad}");
        assert!(!diag[0].local_candidate_ok, "bad={bad}");
        assert!(!diag[0].dp_path_reachable, "bad={bad}");
    }
}

#[test]
fn p1_r20_diag_distinguishes_local_ok_from_full_dp_path_reachability() {
    use super::{BoundaryDiagRow, LayoutOptions, build_source_sentences_with_options};

    // R20 #4a：英文 standard 的 char_limit 处于宽限区（total_chars <= char_limit + 12），
    // 使得进入 Quality 模式；逗号前两词总字符 > char_limit 且内部无质量切点，
    // 因此逗号界局部合格（local_candidate_ok=true）但无完整 DP 路径经过（dp_path_reachable=false）。
    let profile = super::profile::profile_for_lang("en");
    let char_limit = profile.source_char_limit(super::SubtitleLengthPreset::Standard) as usize;
    let half = char_limit / 2 + 1;
    let w0 = "a".repeat(half);
    let w1 = format!("{},", "b".repeat(half));
    assert!(w0.len() + 1 + w1.len() > char_limit);
    let words = vec![
        WordTokenDto {
            start: 0.0,
            end: 0.5,
            word: w0,
        },
        WordTokenDto {
            start: 0.5,
            end: 1.0,
            word: w1,
        },
        WordTokenDto {
            start: 1.1,
            end: 1.5,
            word: "ok.".into(),
        },
    ];
    let mut diag: Vec<BoundaryDiagRow> = Vec::new();
    let _ = build_source_sentences_with_options(
        request_with_vad(words, "en", "standard", vec![(0.0, 2.0)]),
        LayoutOptions::p1(),
        None,
        Some(&mut diag),
    )
    .expect("quality grace");
    assert!(diag[1].local_candidate_ok, "{:?}", diag[1]);
    assert!(
        !diag[1].dp_path_reachable,
        "prefix exceeds char_limit without interior cut, so no full DP path passes through idx=1: {:?}",
        diag[1]
    );
}

#[test]
fn p1_r22_neighbor_forbidden_boundary_does_not_delete_whole_span() {
    use super::{BoundaryDiagRow, LayoutOptions, build_source_sentences_with_options};

    let run = |words: Vec<WordTokenDto>, speech: Vec<(f64, f64)>, soft: Option<(usize, f64)>| {
        let map = soft.map(|(i, c)| std::collections::HashMap::from([(i, c)]));
        let mut diag: Vec<BoundaryDiagRow> = Vec::new();
        let out = build_source_sentences_with_options(
            request_with_vad(words, "zh", "standard", speech),
            LayoutOptions::p1(),
            map.as_ref(),
            Some(&mut diag),
        )
        .expect("r22");
        (out, diag)
    };

    // Case 1: 爹 | 爹 | 走。 (1600 ms, 950 ms), soft = {1: price}
    let case1_words = || {
        vec![
            WordTokenDto {
                start: 0.0,
                end: 0.2,
                word: "爹".into(),
            },
            WordTokenDto {
                start: 1.8,
                end: 2.0,
                word: "爹".into(),
            },
            WordTokenDto {
                start: 2.95,
                end: 3.15,
                word: "走。".into(),
            },
        ]
    };
    let case1_vad = || vec![(0.0, 0.2), (1.8, 2.0), (2.95, 3.15)];

    let (no_soft, no_soft_diag) = run(case1_words(), case1_vad(), None);
    assert_eq!(no_soft.translation_sentences.len(), 1);
    assert_eq!(no_soft_diag[0].base_cost, Some(f64::INFINITY));
    assert!(!no_soft_diag[0].dp_path_reachable);
    assert!(!no_soft_diag[0].whole_span_reachable);

    let (high, high_diag) = run(case1_words(), case1_vad(), Some((1, 1_000_000.0)));
    assert_eq!(
        high.translation_sentences.len(),
        1,
        "high cost must keep whole"
    );
    assert!(high_diag[1].whole_span_reachable);
    assert!(high_diag[1].dp_path_reachable);
    assert!(!high_diag[1].final_cut);

    let (low, low_diag) = run(case1_words(), case1_vad(), Some((1, -1_000_000.0)));
    assert_eq!(
        low.translation_sentences.len(),
        2,
        "low cost must split at idx=1"
    );
    assert!(low_diag[1].whole_span_reachable);
    assert!(low_diag[1].dp_path_reachable);
    assert!(low_diag[1].final_cut);

    // Case 2 (镜像): 好 | 爹 | 爹。 (950 ms, 1600 ms), soft = {0: price}
    let case2_words = || {
        vec![
            WordTokenDto {
                start: 0.0,
                end: 0.2,
                word: "好".into(),
            },
            WordTokenDto {
                start: 1.15,
                end: 1.35,
                word: "爹".into(),
            },
            WordTokenDto {
                start: 2.95,
                end: 3.15,
                word: "爹。".into(),
            },
        ]
    };
    let case2_vad = || vec![(0.0, 0.2), (1.15, 1.35), (2.95, 3.15)];

    let (m_high, m_high_diag) = run(case2_words(), case2_vad(), Some((0, 1_000_000.0)));
    assert_eq!(m_high.translation_sentences.len(), 1);
    assert!(m_high_diag[0].whole_span_reachable);
    assert!(m_high_diag[0].dp_path_reachable);
    assert!(!m_high_diag[0].final_cut);

    let (m_low, m_low_diag) = run(case2_words(), case2_vad(), Some((0, -1_000_000.0)));
    assert_eq!(m_low.translation_sentences.len(), 2);
    assert!(m_low_diag[0].whole_span_reachable);
    assert!(m_low_diag[0].dp_path_reachable);
    assert!(m_low_diag[0].final_cut);

    // Case 3 (正对照): 明天， | 大家 | 走。 (1600 ms, 950 ms), soft = {1: +1_000_000.0}
    // 逗号界代价有限 (1.5) 且路径可达，整段仍受限，高价软候选不得挤掉逗号。
    let case3_words = vec![
        WordTokenDto {
            start: 0.0,
            end: 0.2,
            word: "明天，".into(),
        },
        WordTokenDto {
            start: 1.8,
            end: 2.0,
            word: "大家".into(),
        },
        WordTokenDto {
            start: 2.95,
            end: 3.15,
            word: "走。".into(),
        },
    ];
    let (ctrl, ctrl_diag) = run(case3_words, case1_vad(), Some((1, 1_000_000.0)));
    assert_eq!(ctrl.translation_sentences.len(), 2);
    assert_eq!(ctrl.translation_sentences[0].text, "明天，");
    assert!(!ctrl_diag[0].whole_span_reachable);
    assert!(ctrl_diag[0].dp_path_reachable);
    assert!(ctrl_diag[0].final_cut);

    // Case 4 (分段隔离): 同一请求内另一句不含合法软候选，其 whole_span_reachable 仍按原规则计算。
    let mut iso_words = case1_words();
    iso_words.extend([
        WordTokenDto {
            start: 5.0,
            end: 5.2,
            word: "爹".into(),
        },
        WordTokenDto {
            start: 6.8,
            end: 7.0,
            word: "爹。".into(),
        },
    ]);
    let iso_vad = vec![(0.0, 0.2), (1.8, 2.0), (2.95, 3.15), (5.0, 5.2), (6.8, 7.0)];
    let (_, iso_diag) = run(iso_words, iso_vad, Some((1, 1_000_000.0)));
    assert!(iso_diag[1].whole_span_reachable, "first span has soft cut");
    assert!(
        !iso_diag[3].whole_span_reachable,
        "second span has no legal soft cut and must keep legacy forbid_whole behavior"
    );
}

#[test]
fn p2_f2_visible_cue_end_ms_handles_all_edge_cases() {
    use crate::timeline::visible_cue_end_ms;
    assert_eq!(visible_cue_end_ms(0, 80, Some(1500), 600), 600);
    assert_eq!(visible_cue_end_ms(0, 80, Some(300), 600), 300);
    // 重叠时间不得把 end_ms 往回缩（R1-R5 边界用例）。
    assert_eq!(visible_cue_end_ms(0, 500, Some(450), 600), 500);
    assert_eq!(visible_cue_end_ms(0, 700, Some(2000), 600), 700);
    assert_eq!(visible_cue_end_ms(0, 0, Some(1000), 600), 0);
    assert_eq!(visible_cue_end_ms(0, 80, None, 600), 80);
    assert_eq!(visible_cue_end_ms(0, 80, Some(1500), 0), 80);
}

#[test]
fn p2_visible_duration_removes_short_cue_double_penalty_before_blank() {
    use super::subtitle_layout::segment_rhythm_cost_for_test;

    let words = vec![
        WordTokenDto {
            start: 0.0,
            end: 0.08,
            word: "啊".into(),
        },
        WordTokenDto {
            start: 1.58,
            end: 1.66,
            word: "嗯".into(),
        },
    ];
    let raw_cost = segment_rhythm_cost_for_test(&words, 0, 0, 1.0, true, 0.0, 6.5, false);
    let vis_cost = segment_rhythm_cost_for_test(&words, 0, 0, 1.0, true, 0.0, 6.5, true);
    assert!(raw_cost > 10.0, "expected huge raw penalty: {raw_cost}");
    assert!(
        vis_cost < 0.5,
        "expected visible 600ms cue to shed double penalty: {vis_cost}"
    );
    // 尾条（无下一词）不借空白：在缺口模型下仍按 80 ms 计算，明显高于可借空白至 600 ms 的首条。
    let tail_vis = segment_rhythm_cost_for_test(&words, 1, 1, 1.0, true, 0.0, 6.5, true);
    let expected_80ms = 2.0 * (0.7 - 0.08) / 0.7;
    assert!(
        (tail_vis - expected_80ms).abs() < 1e-9,
        "tail must not borrow blank: {tail_vis} != {expected_80ms}"
    );
    assert!(tail_vis > vis_cost);

    // 原始跨度超 max_duration 仍受 DURATION_OVER 惩罚。
    let long_words = vec![WordTokenDto {
        start: 0.0,
        end: 7.5,
        word: "long".into(),
    }];
    let long_raw = segment_rhythm_cost_for_test(&long_words, 0, 0, 1.0, false, 0.0, 6.5, false);
    let long_vis = segment_rhythm_cost_for_test(&long_words, 0, 0, 1.0, false, 0.0, 6.5, true);
    assert!(long_vis >= 6.0 && (long_raw - long_vis).abs() < 1e-9);
}

#[test]
fn p2_q4a_render_min_cue_option_never_changes_cut_points() {
    use crate::timeline::{RenderOptions, Timeline, TimelineWord, render};
    let tl = Timeline {
        version: 1,
        media: "sample.wav".into(),
        lang: "zh".into(),
        preset: "standard".into(),
        vad_speech_segments: vec![(0.0, 0.2), (1.2, 2.0)],
        vad_refine: false,
        words: vec![
            TimelineWord {
                text: "好。".into(),
                start: 0.0,
                end: 0.12,
            },
            TimelineWord {
                text: "下一句。".into(),
                start: 1.2,
                end: 1.8,
            },
        ],
    };
    let mut base_cuts = None;
    for min_ms in [None, Some(0), Some(400), Some(600), Some(1200)] {
        let out = render(
            &tl,
            &RenderOptions {
                preset: None,
                script: crate::text_script::TextScript::Original,
                srt: true,
                vtt: false,
                ass: false,
                lrc: false,
                lrc_length_ms: None,
                json: false,
                beautify: false,
                transcript: None,
                min_cue_duration_ms: min_ms,
            },
        )
        .expect("render");
        let cuts: Vec<_> = out
            .sentences
            .translation_sentences
            .iter()
            .map(|s| (s.word_start, s.word_end, s.text.clone()))
            .collect();
        if let Some(ref b) = base_cuts {
            assert_eq!(&cuts, b, "min_ms={min_ms:?} changed cuts");
        } else {
            base_cuts = Some(cuts);
        }
        let expected_end = match min_ms {
            None | Some(0) => 120,
            Some(400) => 400,
            Some(600) => 600,
            Some(1200) => 1200,
            _ => unreachable!(),
        };
        assert_eq!(
            out.sentences.translation_sentences[0].end_ms, expected_end,
            "min_ms={min_ms:?}"
        );
    }
}

#[test]
fn p2_disable_quality_forbid_whole_preserves_budget_vad_split_and_allows_unsplit() {
    use super::{BoundaryDiagRow, LayoutOptions, build_source_sentences_with_options};

    // 1. 保留现有回归：预算内两侧各 4 个英文词 + 0.8s VAD 静音，P2 仍靠代价切开且整段可达。
    let left = ["These", "four", "solid", "words"];
    let right = ["continue", "after", "long", "silence"];
    let mut words = Vec::new();
    let mut t = 0.0;
    for w in left {
        words.push(WordTokenDto {
            start: t,
            end: t + 0.2,
            word: w.into(),
        });
        t += 0.25;
    }
    let sil_start = t;
    t += 0.8;
    let sil_end = t;
    for w in right {
        words.push(WordTokenDto {
            start: t,
            end: t + 0.2,
            word: w.into(),
        });
        t += 0.25;
    }
    let mut diag_p2 = Vec::<BoundaryDiagRow>::new();
    let p2 = build_source_sentences_with_options(
        request_with_vad(words, "en", "short", vec![(0.0, sil_start), (sil_end, t)]),
        LayoutOptions::p2(),
        None,
        Some(&mut diag_p2),
    )
    .expect("p2");
    assert_eq!(p2.sentence_total, 2);
    assert_eq!(p2.translation_sentences[0].text, "These four solid words");
    assert_eq!(
        p2.translation_sentences[1].text,
        "continue after long silence"
    );
    assert!(
        diag_p2[3].whole_span_reachable,
        "P2 must decide by cost rather than forbidding whole span"
    );

    // 2. 预算内 2+2 词（VAD 静音 1150 ms，含前词尾空白后总词间隔 1200 ms，内部惩罚 6.45 < 双短段 7.0）：
    // P1 因 quality_ok.any() 删除整段而强切 2 条；P2 保留整段候选，按代价胜出为 1 条。
    let mut q_words = Vec::new();
    let mut qt = 0.0;
    for w in ["Alpha", "beta"] {
        q_words.push(WordTokenDto {
            start: qt,
            end: qt + 0.3,
            word: w.into(),
        });
        qt += 0.35;
    }
    let q_sil_s = qt;
    qt += 1.15;
    let q_sil_e = qt;
    for w in ["gamma", "delta"] {
        q_words.push(WordTokenDto {
            start: qt,
            end: qt + 0.3,
            word: w.into(),
        });
        qt += 0.35;
    }
    let q_req = || {
        request_with_vad(
            q_words.clone(),
            "en",
            "short",
            vec![(0.0, q_sil_s), (q_sil_e, qt)],
        )
    };
    let mut q_p1_diag = Vec::<BoundaryDiagRow>::new();
    let q_p1 = build_source_sentences_with_options(
        q_req(),
        LayoutOptions::p1(),
        None,
        Some(&mut q_p1_diag),
    )
    .expect("q p1");
    let mut q_p2_diag = Vec::<BoundaryDiagRow>::new();
    let q_p2 = build_source_sentences_with_options(
        q_req(),
        LayoutOptions::p2(),
        None,
        Some(&mut q_p2_diag),
    )
    .expect("q p2");
    assert_eq!(q_p1.sentence_total, 2, "P1 quality gate forces split");
    assert!(!q_p1_diag[1].whole_span_reachable);
    assert_eq!(
        q_p2.sentence_total, 1,
        "P2 allows whole span to win by cost"
    );
    assert!(q_p2_diag[1].whole_span_reachable);
}

#[test]
#[ignore]
fn p2_eval_cohere_corpus() {
    use super::{
        BoundaryDiagRow, LayoutOptions, SentenceBoundaryRequest,
        build_source_sentences_with_options,
    };
    use crate::timeline::Timeline;

    let seg_eval = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tmp")
        .join("seg_eval");
    let mut paths: Vec<std::path::PathBuf> = std::fs::read_dir(seg_eval.join("cohere"))
        .expect("read cohere")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with(".timeline.json") && n != "zh_zatan.timeline.json")
        })
        .collect();
    paths.sort();

    let p2_vis_only = LayoutOptions {
        use_visible_duration: true,
        disable_quality_forbid_whole: false,
        ..LayoutOptions::p1()
    };
    let configs = [
        ("P1", LayoutOptions::p1()),
        ("P2_vis", p2_vis_only),
        (
            "P2_gate",
            LayoutOptions {
                use_visible_duration: false,
                disable_quality_forbid_whole: true,
                ..LayoutOptions::p1()
            },
        ),
        ("P2_full", LayoutOptions::p2()),
    ];
    for (name, opts) in configs {
        let (
            mut n,
            mut lt400,
            mut lt600,
            mut ext400,
            mut ext600,
            mut gt6500,
            mut gt8000,
            mut soft800,
        ) = (0, 0, 0, 0, 0, 0, 0, 0);
        let (mut diff_files, mut added, mut removed) = (0usize, 0usize, 0usize);
        for path in &paths {
            let cid = path
                .file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .trim_end_matches(".timeline.json");
            let tl: Timeline =
                serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
            let req = || SentenceBoundaryRequest {
                task_id: cid.into(),
                media_path: tl.media.clone(),
                source_lang: tl.lang.clone(),
                subtitle_length_preset: tl.preset.clone(),
                words: tl
                    .words
                    .iter()
                    .map(|w| WordTokenDto {
                        start: w.start,
                        end: w.end,
                        word: w.text.clone(),
                    })
                    .collect(),
                vad_speech_segments: tl.vad_speech_segments.clone(),
                vad_refine: tl.vad_refine,
            };
            let mut diag = Vec::<BoundaryDiagRow>::new();
            let mut out =
                build_source_sentences_with_options(req(), opts, None, Some(&mut diag)).unwrap();
            if name != "P1" {
                let mut base_diag = Vec::<BoundaryDiagRow>::new();
                let _ = build_source_sentences_with_options(
                    req(),
                    LayoutOptions::p1(),
                    None,
                    Some(&mut base_diag),
                )
                .unwrap();
                let (mut fa, mut fr) = (0, 0);
                for (b, c) in base_diag.iter().zip(&diag) {
                    if b.final_cut != c.final_cut {
                        if c.final_cut {
                            fa += 1;
                        } else {
                            fr += 1;
                        }
                    }
                }
                if fa > 0 || fr > 0 {
                    diff_files += 1;
                    added += fa;
                    removed += fr;
                }
            }
            for s in &out.translation_sentences {
                n += 1;
                let dur = s.end_ms.saturating_sub(s.start_ms);
                if dur < 400 {
                    lt400 += 1;
                }
                if dur < 600 {
                    lt600 += 1;
                }
                if dur > 6500 {
                    gt6500 += 1;
                }
                if dur > 8000 {
                    gt8000 += 1;
                }
                let t = s.text.trim_end();
                if dur < 800
                    && [",", "，", "、", ";", "；", ":", "："]
                        .iter()
                        .any(|p| t.ends_with(p))
                {
                    soft800 += 1;
                }
            }
            crate::timeline::apply_min_cue_duration(
                &mut out,
                crate::timeline::DEFAULT_MIN_CUE_DURATION_MS,
            );
            for s in &out.translation_sentences {
                let dur = s.end_ms.saturating_sub(s.start_ms);
                if dur < 400 {
                    ext400 += 1;
                }
                if dur < 600 {
                    ext600 += 1;
                }
            }
        }
        println!(
            "{name:8}: n={n} lt400={lt400} lt600={lt600} ext400={ext400} ext600={ext600} soft800={soft800} gt6500={gt6500} gt8000={gt8000} | vs_P1 files={diff_files} +{added}/-{removed}"
        );
    }

    // Qwen3 beibei check
    let bb: Timeline = serde_json::from_str(
        &std::fs::read_to_string(seg_eval.join("e2e").join("beibei.timeline.json")).unwrap(),
    )
    .unwrap();
    let bb_out = build_source_sentences_with_options(
        SentenceBoundaryRequest {
            task_id: "beibei".into(),
            media_path: bb.media.clone(),
            source_lang: bb.lang.clone(),
            subtitle_length_preset: bb.preset.clone(),
            words: bb
                .words
                .iter()
                .map(|w| WordTokenDto {
                    start: w.start,
                    end: w.end,
                    word: w.text.clone(),
                })
                .collect(),
            vad_speech_segments: bb.vad_speech_segments.clone(),
            vad_refine: bb.vad_refine,
        },
        LayoutOptions::p2(),
        None,
        None,
    )
    .unwrap();
    let wa = bb_out
        .translation_sentences
        .iter()
        .find(|s| s.text.contains("大董"))
        .map(|s| format!("[{}-{}] {}", s.start_ms, s.end_ms, s.text));
    println!("BEIBEI_P2: total={} wa={wa:?}", bb_out.sentence_total);
}

#[test]
fn p2_r26_shortfall_reading_cost_satisfies_universal_properties() {
    use super::subtitle_layout::segment_rhythm_cost_for_test;

    // R26 §5 与素材无关的公理化性质测试（不依赖任何音视频样本或 50 ms 除零补丁）：
    // 1. 固定 U，代价随可见时长 d >= 0 单调不增（含 0 -> 1 ms -> 50 -> 51 -> 8000 ms）；
    // 2. 固定 d >= 0，代价随阅读量 U > 0 单调不减；
    // 3. 有效零时长 (d = 0) 不免费，且严格不低于 d = 1 ms；
    // 4. 缺失/非有限时间戳单独跳过（返回 0.0）；
    // 5. 所有结果有限（无 NaN / inf）。
    let durs_ms = [
        0_u64, 1, 2, 40, 49, 50, 51, 52, 60, 100, 200, 250, 600, 700, 1000, 4000, 8000,
    ];
    let units_list = [0.25_f64, 1.0, 2.8, 5.6, 8.0, 16.0, 32.0];

    for char_based in [false, true] {
        // 性质 1、3、5：固定 U，对 d 单调不增，且 d=0 不免费。
        for &u in &units_list {
            let mut prev = f64::INFINITY;
            let mut zero_cost = 0.0;
            let mut one_ms_cost = 0.0;
            for &d in &durs_ms {
                let words = vec![WordTokenDto {
                    start: 1.0,
                    end: 1.0 + (d as f64) / 1000.0,
                    word: "x".into(),
                }];
                let c = segment_rhythm_cost_for_test(&words, 0, 0, u, char_based, 0.0, 100.0, true);
                assert!(
                    c.is_finite(),
                    "non-finite cost char={char_based} u={u} d={d}"
                );
                assert!(
                    c <= prev + 1e-9,
                    "cost increased with more visible time: char={char_based} u={u} d={d}ms {c} > {prev}"
                );
                if d == 0 {
                    zero_cost = c;
                } else if d == 1 {
                    one_ms_cost = c;
                }
                prev = c;
            }
            assert!(
                zero_cost >= 2.0 - 1e-9,
                "valid zero duration must not be free: char={char_based} u={u} zero={zero_cost}"
            );
            assert!(
                zero_cost > one_ms_cost,
                "valid zero duration must exceed 1ms cost: char={char_based} u={u} {zero_cost} <= {one_ms_cost}"
            );
        }

        // 性质 2：固定 d >= 0，对 U 单调不减。
        for &d in &durs_ms {
            let mut prev = -1.0_f64;
            for &u in &units_list {
                let words = vec![WordTokenDto {
                    start: 1.0,
                    end: 1.0 + (d as f64) / 1000.0,
                    word: "x".into(),
                }];
                let c = segment_rhythm_cost_for_test(&words, 0, 0, u, char_based, 0.0, 100.0, true);
                assert!(
                    c + 1e-9 >= prev,
                    "cost decreased with more units: char={char_based} d={d}ms u={u} {c} < {prev}"
                );
                prev = c;
            }
        }
    }

    // 性质 4：缺失/非有限时间单独处理，返回 0.0。
    let missing = vec![WordTokenDto {
        start: f64::NAN,
        end: f64::NAN,
        word: "x".into(),
    }];
    assert_eq!(
        segment_rhythm_cost_for_test(&missing, 0, 0, 4.0, true, 0.0, 6.5, true),
        0.0
    );
}

#[test]
fn p2_r26_dp_and_force_wire_visible_duration_and_respect_tail() {
    use super::{LayoutOptions, build_source_sentences_with_options};

    // 使用同一 P2 缺口公式，仅改变下一词留白（0 ms vs 800 ms）及是否存在尾条：
    // 1180 ms 停顿下，0 ms 留白与全文件尾条保持合并，800 ms 留白（借满 600 ms）切开。
    let make_case = |e_ms: u64, next_gap_ms: Option<u64>| {
        let e = e_ms as f64 / 1000.0;
        let s = (e_ms + 1180) as f64 / 1000.0;
        let mut words = vec![
            WordTokenDto {
                start: 0.0,
                end: 0.7,
                word: "Ready.".into(),
            },
            WordTokenDto {
                start: 1.0,
                end: 1.3,
                word: "Alpha".into(),
            },
            WordTokenDto {
                start: 1.3,
                end: 1.6,
                word: "beta".into(),
            },
            WordTokenDto {
                start: 1.6,
                end: e,
                word: "gamma".into(),
            },
            WordTokenDto {
                start: s,
                end: s + 0.08,
                word: "delta.".into(),
            },
        ];
        let mut speech = vec![(0.0, 0.7), (1.0, e), (s, s + 0.08)];
        if let Some(gap_ms) = next_gap_ms {
            let ns = s + 0.08 + (gap_ms as f64) / 1000.0;
            words.push(WordTokenDto {
                start: ns,
                end: ns + 0.7,
                word: "Next.".into(),
            });
            speech.push((ns, ns + 0.7));
        }
        request_with_vad(words, "en", "short", speech)
    };

    // 普通 DP (e=1900) 与 Force (e=6300, 跨度 6560 ms > 6500 ms)：
    // 同一公式下 0 ms 留白为 [0,4,5]，800 ms 留白为 [0,3,4,5]。
    for e_ms in [1900_u64, 6300] {
        let tight = build_source_sentences_with_options(
            make_case(e_ms, Some(0)),
            LayoutOptions::p2(),
            None,
            None,
        )
        .expect("tight");
        let blank = build_source_sentences_with_options(
            make_case(e_ms, Some(800)),
            LayoutOptions::p2(),
            None,
            None,
        )
        .expect("blank");
        let tight_ends: Vec<usize> = tight
            .translation_sentences
            .iter()
            .map(|s| s.word_end)
            .collect();
        let blank_ends: Vec<usize> = blank
            .translation_sentences
            .iter()
            .map(|s| s.word_end)
            .collect();
        assert_eq!(tight_ends, vec![0, 4, 5], "e_ms={e_ms} tight");
        assert_eq!(blank_ends, vec![0, 3, 4, 5], "e_ms={e_ms} blank");
    }

    // 去掉全文件末尾 Next. 后不借空白，输出 [0, 4]。
    let tail =
        build_source_sentences_with_options(make_case(1900, None), LayoutOptions::p2(), None, None)
            .expect("tail");
    let tail_ends: Vec<usize> = tail
        .translation_sentences
        .iter()
        .map(|s| s.word_end)
        .collect();
    assert_eq!(tail_ends, vec![0, 4]);

    // 对开启 F2 后的分句结果分别施加 None / 0 / 400 / 600 / 1200 ms：
    // 词索引与起点不变，delta. 时长依次为 80 / 80 / 400 / 600 / 880 ms。
    let base = build_source_sentences_with_options(
        make_case(1900, Some(800)),
        LayoutOptions::p2(),
        None,
        None,
    )
    .expect("base");
    let base_idx: Vec<_> = base
        .translation_sentences
        .iter()
        .map(|s| (s.word_start, s.word_end, s.start_ms))
        .collect();
    for (min_ms, expected_dur) in [
        (None, 80_u64),
        (Some(0), 80),
        (Some(400), 400),
        (Some(600), 600),
        (Some(1200), 880),
    ] {
        let mut cur = base.clone();
        if let Some(m) = min_ms {
            crate::timeline::apply_min_cue_duration(&mut cur, m);
        }
        let cur_idx: Vec<_> = cur
            .translation_sentences
            .iter()
            .map(|s| (s.word_start, s.word_end, s.start_ms))
            .collect();
        assert_eq!(cur_idx, base_idx, "min_ms={min_ms:?}");
        let delta = &cur.translation_sentences[2];
        assert_eq!(
            delta.end_ms.saturating_sub(delta.start_ms),
            expected_dur,
            "min_ms={min_ms:?}"
        );
    }
}

#[test]
fn p2_shortfall_accounts_for_reading_units_and_rate() {
    use super::subtitle_layout::segment_rhythm_cost_for_test;

    let words = [WordTokenDto {
        start: 0.0,
        end: 1.0,
        word: "x".into(),
    }];
    for (char_based, rate) in [(false, 4.0), (true, 8.0)] {
        let cost =
            |units| segment_rhythm_cost_for_test(&words, 0, 0, units, char_based, 0.0, 6.5, true);
        assert_eq!(cost(rate), 0.0, "char_based={char_based}");
        let deficit = cost(2.0 * rate);
        assert!(
            (deficit - 2.0 / 0.7).abs() < 1e-9,
            "char_based={char_based}, expected one second of missing reading time, got cost={deficit}"
        );
    }
}

#[test]
fn p3_no_double_counting_in_boundary_base_cost_and_f5_equivalence() {
    use super::{BoundaryDiagRow, LayoutOptions, build_source_sentences_with_options};

    // 1. P3 下 >80ms 词间停顿与有 VAD 静音的零间隙边界均应返回平直 WORD_COST (6.0)，不叠加停顿折减；
    //    无 VAD 静音的 40ms 紧邻边界保留粘着加罚 (>6.0)。
    let words = vec![
        WordTokenDto {
            start: 0.0,
            end: 0.3,
            word: "Alpha".into(),
        },
        WordTokenDto {
            start: 0.34,
            end: 0.64,
            word: "beta".into(),
        },
        WordTokenDto {
            start: 1.14,
            end: 1.44,
            word: "gamma".into(),
        },
        WordTokenDto {
            start: 1.44,
            end: 1.74,
            word: "delta".into(),
        },
    ];
    let vad = vec![(0.0, 0.7), (1.1, 1.38), (1.49, 1.8)];
    let req = request_with_vad(words, "en", "short", vad);
    let mut diag = Vec::<BoundaryDiagRow>::new();
    let _ = build_source_sentences_with_options(req, LayoutOptions::p3(), None, Some(&mut diag))
        .expect("p3");
    assert!(
        diag[0].base_cost.is_some_and(|c| c > 6.0 && c <= 8.5),
        "40ms glued boundary should stay > WORD_COST: {:?}",
        diag[0].base_cost
    );
    assert_eq!(
        diag[1].base_cost,
        Some(6.0),
        "500ms gap must not double-discount"
    );
    assert_eq!(
        diag[2].base_cost,
        Some(6.0),
        "0ms gap with VAD silence must stay flat WORD_COST"
    );

    // 2. F5 等价性：有正停顿奖励时，诊断路径代价 best_cost_with_cut 严格等于选中切点的最优总价，
    //    且绕开切点代价 >= 选中代价；当且仅当 bypass < with_cut 时不选中。
    let mut p_words = Vec::new();
    let mut p_vad = Vec::new();
    let mut t = 0.0;
    for (idx, w) in ["Alpha", "beta", "gamma", "delta", "echo", "foxtrot."]
        .iter()
        .enumerate()
    {
        p_words.push(WordTokenDto {
            start: t,
            end: t + 0.35,
            word: (*w).into(),
        });
        p_vad.push((t, t + 0.35));
        t += 0.35 + if idx == 2 { 1.8 } else { 0.25 };
    }
    let mut p_diag = Vec::<BoundaryDiagRow>::new();
    let _ = build_source_sentences_with_options(
        request_with_vad(p_words, "en", "short", p_vad),
        LayoutOptions::p3(),
        None,
        Some(&mut p_diag),
    )
    .expect("p3 equivalence");
    let b2 = &p_diag[2];
    assert!(b2.z_word.is_some() && b2.z_vad.is_some());
    assert!(b2.pause_reward.is_some_and(|r| r > 0.0));
    let wc = b2.best_cost_with_cut.expect("with_cut reachable");
    let woc = b2.best_cost_without_cut.expect("without_cut reachable");
    assert!(
        wc <= woc + 1e-9 && b2.dp_selected,
        "1.8s pause should win F5 comparison: with={wc} without={woc} selected={}",
        b2.dp_selected
    );
}

#[test]
fn p3_diag_records_bypass_cost_and_postprocess_revert() {
    use super::{BoundaryDiagRow, LayoutOptions, build_source_sentences_with_options};

    // 单音节词 + 逗号在中间产生合法候选，构造绕开某边界仍可走另一切点的场景，
    // 并验证不可达/被撤销字段语义一致（不混淆约束与权重）。
    let words = vec![
        WordTokenDto {
            start: 0.0,
            end: 0.35,
            word: "One".into(),
        },
        WordTokenDto {
            start: 0.35,
            end: 0.7,
            word: "two,".into(),
        },
        WordTokenDto {
            start: 0.7,
            end: 1.05,
            word: "three,".into(),
        },
        WordTokenDto {
            start: 1.05,
            end: 1.4,
            word: "four".into(),
        },
        WordTokenDto {
            start: 1.4,
            end: 1.75,
            word: "five".into(),
        },
        WordTokenDto {
            start: 1.75,
            end: 2.1,
            word: "six.".into(),
        },
    ];
    let vad = vec![(0.0, 2.1)];
    let mut diag = Vec::<BoundaryDiagRow>::new();
    let _ = build_source_sentences_with_options(
        request_with_vad(words, "en", "short", vad),
        LayoutOptions::p3(),
        None,
        Some(&mut diag),
    )
    .expect("p3 diag");
    for row in &diag {
        if row.dp_selected && !row.final_cut {
            assert!(row.reverted_by_postprocess);
        } else {
            assert!(!row.reverted_by_postprocess);
        }
        if let (Some(wc), Some(woc)) = (row.best_cost_with_cut, row.best_cost_without_cut) {
            assert!(wc.is_finite() && woc.is_finite());
        }
    }
    // 逗号边界 1 与 2 均具备绕开代价（并非整段不可达）。
    assert!(diag[1].best_cost_without_cut.is_some());
    assert!(diag[2].best_cost_without_cut.is_some());
}

#[test]
fn p3_local_rhythm_stays_stable_when_appending_slow_speech() {
    use super::{BoundaryDiagRow, LayoutOptions, build_source_sentences_with_options};

    let mut base_words = Vec::new();
    let mut base_vad = Vec::new();
    let mut t = 0.0;
    for s in 0..4 {
        for (wi, w) in ["Alpha", "beta", "gamma,", "delta", "echo", "foxtrot."]
            .iter()
            .enumerate()
        {
            base_words.push(WordTokenDto {
                start: t,
                end: t + 0.3,
                word: (*w).into(),
            });
            base_vad.push((t, t + 0.3));
            t += 0.3
                + if wi == 5 {
                    0.8
                } else if wi == 2 && s % 2 == 0 {
                    0.75
                } else {
                    0.18
                };
        }
    }
    let mut ext_words = base_words.clone();
    let mut ext_vad = base_vad.clone();
    t += 1.0;
    for _ in 0..20 {
        for w in ["Slow", "speaker", "pauses", "often."] {
            ext_words.push(WordTokenDto {
                start: t,
                end: t + 0.5,
                word: w.into(),
            });
            ext_vad.push((t, t + 0.5));
            t += 0.5 + 1.6;
        }
    }
    let mut d_base = Vec::<BoundaryDiagRow>::new();
    let mut d_ext = Vec::<BoundaryDiagRow>::new();
    let _ = build_source_sentences_with_options(
        request_with_vad(base_words, "en", "standard", base_vad),
        LayoutOptions::p3(),
        None,
        Some(&mut d_base),
    )
    .expect("base");
    let _ = build_source_sentences_with_options(
        request_with_vad(ext_words, "en", "standard", ext_vad),
        LayoutOptions::p3(),
        None,
        Some(&mut d_ext),
    )
    .expect("ext");
    for i in 0..d_base.len() {
        assert_eq!(d_base[i].orig_hard_reason, d_ext[i].orig_hard_reason);
        if d_base[i].orig_hard_reason.is_some() {
            assert!(d_ext[i].final_cut, "hard cut lost at {i}");
        }
    }
    let soft_changes = d_base
        .iter()
        .zip(&d_ext)
        .filter(|(a, b)| a.orig_hard_reason.is_none() && a.final_cut != b.final_cut)
        .count();
    assert_eq!(
        soft_changes, 0,
        "appending slow speech at tail must not perturb front cuts"
    );
}

#[test]
#[ignore]
fn p3_eval_cohere_corpus() {
    use super::{
        BoundaryDiagRow, LayoutOptions, SentenceBoundaryRequest,
        build_source_sentences_with_options,
    };
    use crate::timeline::Timeline;

    let seg_eval = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tmp")
        .join("seg_eval");
    let mut paths: Vec<std::path::PathBuf> = std::fs::read_dir(seg_eval.join("cohere"))
        .expect("read cohere")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with(".timeline.json") && n != "zh_zatan.timeline.json")
        })
        .collect();
    paths.sort();

    let configs = [
        ("P0", LayoutOptions::legacy_p0()),
        ("P2_full", LayoutOptions::p2()),
        ("P3", LayoutOptions::p3()),
    ];
    let mut by_lang: std::collections::BTreeMap<String, (usize, usize, usize, usize)> =
        std::collections::BTreeMap::new();
    for (name, opts) in configs {
        let (
            mut n,
            mut lt400,
            mut lt600,
            mut ext400,
            mut ext600,
            mut gt6500,
            mut gt8000,
            mut soft800,
        ) = (0, 0, 0, 0, 0, 0, 0, 0);
        let (mut hard_pen, mut reverted) = (0usize, 0usize);
        let (mut diff_files, mut added, mut removed) = (0usize, 0usize, 0usize);
        for path in &paths {
            let cid = path
                .file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .trim_end_matches(".timeline.json");
            let tl: Timeline =
                serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
            let req = || SentenceBoundaryRequest {
                task_id: cid.into(),
                media_path: tl.media.clone(),
                source_lang: tl.lang.clone(),
                subtitle_length_preset: tl.preset.clone(),
                words: tl
                    .words
                    .iter()
                    .map(|w| WordTokenDto {
                        start: w.start,
                        end: w.end,
                        word: w.text.clone(),
                    })
                    .collect(),
                vad_speech_segments: tl.vad_speech_segments.clone(),
                vad_refine: tl.vad_refine,
            };
            let mut diag = Vec::<BoundaryDiagRow>::new();
            let mut out =
                build_source_sentences_with_options(req(), opts, None, Some(&mut diag)).unwrap();
            for row in &diag {
                if row.orig_hard_reason.is_some() && !row.final_cut {
                    hard_pen += 1;
                }
                if row.reverted_by_postprocess {
                    reverted += 1;
                }
            }
            if name == "P3" {
                let mut p2_diag = Vec::<BoundaryDiagRow>::new();
                let _ = build_source_sentences_with_options(
                    req(),
                    LayoutOptions::p2(),
                    None,
                    Some(&mut p2_diag),
                )
                .unwrap();
                let (mut fa, mut fr) = (0, 0);
                for (b, c) in p2_diag.iter().zip(&diag) {
                    if b.final_cut != c.final_cut {
                        if c.final_cut {
                            fa += 1;
                        } else {
                            fr += 1;
                        }
                    }
                }
                let entry = by_lang.entry(tl.lang.clone()).or_default();
                entry.0 += 1;
                entry.1 += out.sentence_total;
                entry.2 += fa;
                entry.3 += fr;
                if fa > 0 || fr > 0 {
                    diff_files += 1;
                    added += fa;
                    removed += fr;
                }
                // R26 §4 观察点（仅供诊断观察，不据此改阈值或写规则）
                for (watch_id, target_ms) in [
                    ("en_crt_candle", 474_560_i64),
                    ("ja_lc008", 3_508_320_i64),
                    ("ja_host017", 264_870_i64),
                ] {
                    if cid == watch_id
                        && let Some(r) = diag
                            .iter()
                            .find(|r| (r.left_end_ms - target_ms).abs() <= 500 && r.gap_ms >= 1000)
                    {
                        println!(
                            "WATCH {cid} idx={} t={}ms gap={} full={} zw={:?} zv={:?} rew={:?} wc={:?} woc={:?} dp={} final={} rev={} reason={:?}",
                            r.boundary_idx,
                            r.left_end_ms,
                            r.gap_ms,
                            r.full_ms,
                            r.z_word,
                            r.z_vad,
                            r.pause_reward,
                            r.best_cost_with_cut,
                            r.best_cost_without_cut,
                            r.dp_selected,
                            r.final_cut,
                            r.reverted_by_postprocess,
                            r.unreach_reason
                        );
                    }
                }
            }
            for s in &out.translation_sentences {
                n += 1;
                let dur = s.end_ms.saturating_sub(s.start_ms);
                if dur < 400 {
                    lt400 += 1;
                }
                if dur < 600 {
                    lt600 += 1;
                }
                if dur > 6500 {
                    gt6500 += 1;
                }
                if dur > 8000 {
                    gt8000 += 1;
                }
                let t = s.text.trim_end();
                if dur < 800
                    && [",", "，", "、", ";", "；", ":", "："]
                        .iter()
                        .any(|p| t.ends_with(p))
                {
                    soft800 += 1;
                }
            }
            crate::timeline::apply_min_cue_duration(
                &mut out,
                crate::timeline::DEFAULT_MIN_CUE_DURATION_MS,
            );
            for s in &out.translation_sentences {
                let dur = s.end_ms.saturating_sub(s.start_ms);
                if dur < 400 {
                    ext400 += 1;
                }
                if dur < 600 {
                    ext600 += 1;
                }
            }
        }
        println!(
            "{name:8}: n={n} lt400={lt400} lt600={lt600} ext400={ext400} ext600={ext600} soft800={soft800} gt6500={gt6500} gt8000={gt8000} hard_pen={hard_pen} reverted={reverted} | vs_P2_full files={diff_files} +{added}/-{removed}"
        );
    }
    for (lang, (files, cues, add, rem)) in by_lang {
        println!("LANG {lang}: files={files} cues={cues} P3_vs_P2=+{add}/-{rem}");
    }

    // Qwen3 beibei 检查
    let bb: Timeline = serde_json::from_str(
        &std::fs::read_to_string(seg_eval.join("e2e").join("beibei.timeline.json")).unwrap(),
    )
    .unwrap();
    let bb_req = |extra_slow: bool| {
        let mut words: Vec<WordTokenDto> = bb
            .words
            .iter()
            .map(|w| WordTokenDto {
                start: w.start,
                end: w.end,
                word: w.text.clone(),
            })
            .collect();
        let mut vad = bb.vad_speech_segments.clone();
        if extra_slow {
            let mut t = words.last().map(|w| w.end + 5.0).unwrap_or(0.0);
            for _ in 0..40 {
                for w in ["慢", "速", "演", "讲。"] {
                    words.push(WordTokenDto {
                        start: t,
                        end: t + 0.5,
                        word: w.into(),
                    });
                    vad.push((t, t + 0.5));
                    t += 2.3;
                }
            }
        }
        SentenceBoundaryRequest {
            task_id: "beibei".into(),
            media_path: bb.media.clone(),
            source_lang: bb.lang.clone(),
            subtitle_length_preset: bb.preset.clone(),
            words,
            vad_speech_segments: vad,
            vad_refine: bb.vad_refine,
        }
    };
    let mut bb_d0 = Vec::<BoundaryDiagRow>::new();
    let bb_out = build_source_sentences_with_options(
        bb_req(false),
        LayoutOptions::p3(),
        None,
        Some(&mut bb_d0),
    )
    .unwrap();
    let mut bb_d1 = Vec::<BoundaryDiagRow>::new();
    let _ = build_source_sentences_with_options(
        bb_req(true),
        LayoutOptions::p3(),
        None,
        Some(&mut bb_d1),
    )
    .unwrap();
    let front_diff = bb_d0
        .iter()
        .zip(&bb_d1)
        .filter(|(a, b)| a.final_cut != b.final_cut)
        .count();
    let wa = bb_out
        .translation_sentences
        .iter()
        .find(|s| s.text.contains("大董"))
        .map(|s| format!("[{}-{}] {}", s.start_ms, s.end_ms, s.text));
    println!(
        "BEIBEI_P3: total={} wa={wa:?} tail_append_front_diff={front_diff}/{}",
        bb_out.sentence_total,
        bb_d0.len()
    );
}

#[test]
fn default_product_protects_long_owned_silence_without_splitting_short_vad_gap() {
    // 1. 无标点短词后接真实 >=1500ms 连续 VAD 静音（如综艺掌声/BGM 换人空档），即使 vad_refine=false 也必须分开。
    let words = vec![
        WordTokenDto {
            start: 0.0,
            end: 0.64,
            word: "すごい".into(),
        },
        WordTokenDto {
            start: 7.60,
            end: 8.10,
            word: "これは".into(),
        },
        WordTokenDto {
            start: 8.10,
            end: 8.80,
            word: "新作です".into(),
        },
    ];
    let vad = vec![(0.0, 0.70), (3.30, 3.60), (7.50, 9.00)];
    let out = build_source_sentences_from_words(request_with_vad(words, "ja", "standard", vad))
        .expect("long owned silence split");
    assert_eq!(out.sentence_total, 2);
    assert_eq!(out.translation_sentences[0].text, "すごい");
    assert_eq!(out.translation_sentences[1].text, "これは新作です");

    // 2. 词间 gap=840ms 但连续 VAD 静音仅 110ms（远低于 1500ms）时，不应被硬保护拆开。
    let soft_words = vec![
        WordTokenDto {
            start: 0.0,
            end: 0.14,
            word: "哇，".into(),
        },
        WordTokenDto {
            start: 0.98,
            end: 1.80,
            word: "北京烤鸭真香！".into(),
        },
    ];
    let soft_vad = vec![(0.0, 0.78), (0.89, 2.00)];
    let soft_out =
        build_source_sentences_from_words(request_with_vad(soft_words, "zh", "standard", soft_vad))
            .expect("short vad silence stays merged");
    assert_eq!(soft_out.sentence_total, 1);
}

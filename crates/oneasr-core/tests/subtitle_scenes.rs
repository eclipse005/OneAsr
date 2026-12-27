//! 从公开的导出入口检查每个场景的逐字行为与样式回读。
use oneasr_core::{
    subtitle::{finished::KaraokeSegment, styled::*},
    timeline::Cue,
};

#[test]
fn scenes_round_trip_with_and_without_word_timestamps() {
    let cue = Cue {
        index: 1,
        start_ms: 0,
        end_ms: 3000,
        text: "一起看星空".into(),
    };
    let cues = [cue];
    for preset in PRESETS {
        let style = (preset.style)();
        let timed = render_styled_ass_with_karaoke(&cues, &style, &|_| {
            Some(
                ["一起", "看星空"]
                    .map(|text| KaraokeSegment {
                        text: text.into(),
                        duration_ms: 1500,
                    })
                    .into(),
            )
        });
        let plain = render_styled_ass(&cues, &style);
        let highlight = matches!(preset.id, "vertical" | "talking" | "variety" | "karaoke");
        assert_eq!(
            timed.matches(r"\k150").count(),
            if highlight { 2 } else { 0 },
            "{}",
            preset.id
        );
        assert!(!plain.contains(r"\k"), "{}", preset.id);
        assert!(plain.contains(&cues[0].text));
        for ass in [plain, timed] {
            let decoded = parse_oneasr_style(&ass).unwrap();
            assert_eq!(decoded, style);
            assert_eq!(matched_preset_id(&decoded), Some(preset.id));
        }
    }
    assert_eq!(PRESETS.len(), 12);
}
#[test]
fn portrait_wrap_preserves_authored_lines_and_word_times() {
    use oneasr_core::subtitle::finished::parse_ass_karaoke;
    let parts = [
        "一起看星空和远方的山河，也看见万家灯火和日落时分的晚霞",
        "\nStars in the night sky",
    ];
    let cues = [Cue {
        index: 1,
        start_ms: 0,
        end_ms: 3000,
        text: parts.concat(),
    }];
    let segments = parts.map(|t| KaraokeSegment {
        text: t.into(),
        duration_ms: 1500,
    });
    let style = preset_by_id("vertical").unwrap();
    let render = |dims| {
        render_styled_ass_for_video(&cues, &style, &[], &|_| Some(segments.clone().into()), dims)
    };
    let portrait = render(Some((1080, 1920)));
    assert!(portrait.contains("PlayResX: 608"));
    assert!(portrait.contains(r"{OneAsrWrap}\N"));
    let parsed = parse_ass_karaoke(&portrait);
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].0.text, cues[0].text);
    assert_eq!(parsed[0].1, segments);
    assert_eq!(render(Some((1920, 1080))), render(None));
    let doc = preset_by_id("doc").unwrap();
    let bg = render_styled_ass_for_video(&cues, &doc, &[], &|_| None, Some((720, 1280)));
    assert!(bg.contains(r"{OneAsrWrap}\N"));
    assert!(bg.contains(r"\p1"));
    assert_eq!(
        oneasr_core::subtitle::finished::parse_ass(&bg)[0].text,
        cues[0].text
    );
}

#[test]
fn video_line_breaks_keep_punctuation_with_the_previous_word() {
    let style = AssStyle {
        font_size: 80.,
        margin_h: 54.,
        outline_width: 4.5,
        ..preset_by_id("talking").unwrap()
    };
    let text = "我们先来看看任务队列。";
    let breaks = video_line_breaks(text, &style, Some((720, 1280)));
    let visible = insert_breaks(text, &breaks);
    assert_eq!(visible.lines().count(), 2);
    let shorter = "我们先来看看。";
    let offsets = video_line_breaks(shorter, &style, Some((720, 1280)));
    assert_eq!(insert_breaks(shorter, &offsets), "我们先\n来看看。");
    assert!(!visible.contains("\n。"), "{visible}");
    assert_eq!(visible.replace('\n', ""), text);
}

#[test]
fn portrait_dialogue_breaks_at_question_and_stays_in_lower_third() {
    let dims = Some((1080, 1920));
    let text = "怎么说啊，舒心？就是怎么样啊，舒心？";
    let s = style_for_video(&preset_by_id("vertical").unwrap(), dims);
    let visible = insert_breaks(text, &video_line_breaks(text, &s, dims));
    assert_eq!(visible, "怎么说啊，舒心？\n就是怎么样啊，舒心？");
    assert!(s.margin_v + 2.4 * s.font_size <= 300.);
    assert!(video_line_breaks("限你十分钟内到我面前。", &s, dims).is_empty());
}

#[test]
fn scenes_resize_without_rewriting_user_settings() {
    let text = "怎么说啊，舒心？就是怎么样啊，舒心？";
    for p in PRESETS {
        let base = p.style();
        for (w, h) in [
            (1080, 1920),
            (720, 1280),
            (1080, 1350),
            (1080, 1080),
            (1440, 1080),
            (2520, 1080),
            (1920, 1080),
        ] {
            let dims = Some((w, h));
            let actual = style_for_video(&base, dims);
            if w < h {
                assert!(actual.font_size < base.font_size);
                let breaks = video_line_breaks(text, &actual, dims);
                assert!(breaks.len() <= 1, "{} {w}x{h} {breaks:?}", p.id);
                assert!(actual.margin_v + 2.4 * actual.font_size <= 310.);
            } else {
                assert_eq!(base, actual);
            }
            let cue = Cue {
                index: 1,
                start_ms: 0,
                end_ms: 1000,
                text: text.into(),
            };
            let ass = render_styled_ass_for_video(&[cue], &base, &[], &|_| None, dims);
            assert_eq!(parse_oneasr_style(&ass), Some(base.clone()));
            assert!(ass.contains(&format!(
                "PlayResX: {}",
                (1080. * w as f32 / h as f32).round() as u32
            )));
            let line = ass
                .lines()
                .find(|l| l.starts_with("Style: Default,"))
                .unwrap();
            assert_eq!(
                line.split(',').nth(2).unwrap().parse::<f32>().unwrap(),
                actual.font_size
            );
            if w < h {
                assert!(ass.contains(r"{OneAsrWrap}\N"));
            }
        }
    }
}

#[test]
fn long_captions_fit_widescreen_and_avoid_orphans() {
    let sentence =
        "今天我们要一起看看长句在不同视频画幅中的实际表现，看看怎么做才能让每一行字幕都清晰完整。";
    let en = "When the stars come out, the whole city seems to slow down.";
    for p in PRESETS {
        for dims in [Some((1920, 1080)), Some((1080, 1920)), Some((1080, 1080))] {
            let actual = style_for_video(&p.style(), dims);
            let visible = insert_breaks(sentence, &video_line_breaks(sentence, &actual, dims));
            assert!(visible.lines().count() > 1, "{} {visible}", p.id);
            assert!(
                visible.lines().all(|l| l.chars().count() >= 5),
                "{} {visible}",
                p.id
            );
            let wrapped = insert_breaks(en, &video_line_breaks(en, &actual, dims));
            assert!(
                wrapped.lines().all(|l| l.split_whitespace().count() > 1),
                "{} {wrapped}",
                p.id
            );
            assert_eq!(wrapped.replace('\n', ""), en);
        }
    }
}

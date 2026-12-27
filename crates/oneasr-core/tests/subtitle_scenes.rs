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
    let parts = ["一起看星空和远方的山河", "\nStars in the night sky"];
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
fn portrait_breaks_keep_punctuation_with_the_previous_word() {
    let style = preset_by_id("talking").unwrap();
    let text = "我们先来看看任务队列。";
    let breaks = portrait_breaks(text, &style, Some((720, 1280)));
    let visible = insert_breaks(text, &breaks);
    assert_eq!(visible.lines().count(), 2);
    let shorter = "我们先来看看。";
    let offsets = portrait_breaks(shorter, &style, Some((720, 1280)));
    assert_eq!(insert_breaks(shorter, &offsets), "我们先来看\n看。");
    assert!(!visible.contains("\n。"), "{visible}");
    assert_eq!(visible.replace('\n', ""), text);
}

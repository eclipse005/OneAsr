use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::component::hover_card::HoverCard;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::design::Ink;
use crate::design::tokens::{fs, space};
use crate::i18n::{L, score_tenths, t};
use oneasr_core::ModelId;
use oneasr_core::i18n::Str;

const STAR_FILL: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path fill="currentColor" d="M11.525 2.295a.53.53 0 0 1 .95 0l2.31 4.679a2.123 2.123 0 0 0 1.595 1.16l5.166.756a.53.53 0 0 1 .294.904l-3.736 3.638a2.123 2.123 0 0 0-.611 1.878l.882 5.14a.53.53 0 0 1-.771.56l-4.618-2.428a2.122 2.122 0 0 0-1.973 0L6.396 21.01a.53.53 0 0 1-.77-.56l.881-5.139a2.122 2.122 0 0 0-.611-1.879L2.16 9.795a.53.53 0 0 1 .294-.906l5.165-.755a2.122 2.122 0 0 0 1.597-1.16z"/></svg>"#;

const STAR: f32 = 12.0;
const MARKS: usize = 10;

pub(crate) struct Rated {
    pub accuracy: &'static [(Str, u8)],
    pub speed: u8,
    pub timing: bool,
}

pub(crate) fn rated(id: ModelId) -> Option<Rated> {
    Some(match id.asr_base() {
        ModelId::Qwen3Asr06B => Rated {
            accuracy: &[(L::MODELS_SCORE_ZH, 45), (L::MODELS_SCORE_EN, 45)],
            speed: 40,
            timing: false,
        },
        ModelId::Qwen3Asr17B => Rated {
            accuracy: &[(L::MODELS_SCORE_ZH, 50), (L::MODELS_SCORE_EN, 45)],
            speed: 35,
            timing: false,
        },
        ModelId::FluidSpeechPro => Rated {
            accuracy: &[(L::MODELS_SCORE_EU, 45)],
            speed: 50,
            timing: false,
        },
        ModelId::SenseVoiceSmall => Rated {
            accuracy: &[(L::MODELS_SCORE_ZH, 35), (L::MODELS_SCORE_EN, 30)],
            speed: 50,
            timing: false,
        },
        ModelId::QwenAlignUltra => Rated {
            accuracy: &[(L::MODELS_SCORE_TIMING, 45)],
            speed: 40,
            timing: true,
        },
        ModelId::OmniAsrCtc300M => Rated {
            accuracy: &[(L::MODELS_SCORE_TIMING, 35)],
            speed: 50,
            timing: true,
        },
        _ => return None,
    })
}

pub(crate) fn cells(tenths: u8) -> [u8; 5] {
    let tenths = tenths.min(50);
    let mut out = [0u8; 5];
    let full = usize::from(tenths / 10).min(5);
    for slot in out.iter_mut().take(full) {
        *slot = 2;
    }
    if tenths % 10 >= 5 && full < 5 {
        out[full] = 1;
    }
    out
}

pub(crate) fn tip(id: ModelId) -> String {
    let Some(score) = rated(id) else {
        return String::new();
    };
    let mut parts = Vec::new();
    for (ix, (label, tenths)) in score.accuracy.iter().enumerate() {
        if ix == 0 && score.timing {
            parts.push(format!(
                "{} {}",
                t(L::MODELS_SCORE_TIMING),
                score_tenths(*tenths)
            ));
        } else if ix == 0 {
            parts.push(format!(
                "{} {} {}",
                t(L::MODELS_SCORE_ACCURACY),
                t(*label),
                score_tenths(*tenths)
            ));
        } else {
            parts.push(format!("{} {}", t(*label), score_tenths(*tenths)));
        }
    }
    parts.push(format!(
        "{} {}",
        t(L::MODELS_SCORE_SPEED),
        score_tenths(score.speed)
    ));
    parts.join(" · ")
}

/// 0–5 分用 10 格，每一格正好 0.5，不画半格。
pub(crate) fn lit_marks(tenths: u8) -> usize {
    usize::from(tenths.min(50) / 5)
}

pub(crate) fn meter(id: ModelId, ink: &Ink, side_by_side: bool) -> impl IntoElement {
    let score = rated(id);
    let primary = score
        .as_ref()
        .and_then(|score| score.accuracy.first().map(|(_, value)| *value))
        .unwrap_or(0);
    let speed = score.as_ref().map(|score| score.speed).unwrap_or(0);
    let accuracy_label = if score.as_ref().is_some_and(|score| score.timing) {
        t(L::MODELS_SCORE_TIMING)
    } else {
        t(L::MODELS_SCORE_ACCURACY)
    };
    let text = tip(id);
    let info_ink = *ink;
    HoverCard::new(ElementId::Name(
        format!("models-score-{}", id.as_str()).into(),
    ))
    .open_delay(crate::design::motion::DELAY_HOVER_OPEN)
    .close_delay(crate::design::motion::DELAY_HOVER_CLOSE)
    .trigger(
        div()
            .w_full()
            .flex()
            .when(side_by_side, |this| this.flex_row().gap(px(space::S4)))
            .when(!side_by_side, |this| this.flex_col().gap(px(space::S1)))
            .child(ruler_row(accuracy_label, primary, ink, side_by_side))
            .child(ruler_row(
                t(L::MODELS_SCORE_SPEED),
                speed,
                ink,
                side_by_side,
            )),
    )
    .content(move |_, _, _| {
        div()
            .max_w(px(280.0))
            .px(px(space::S2))
            .py(px(space::S1))
            .text_size(px(fs::META))
            .text_color(info_ink.fg)
            .child(text.clone())
    })
}

pub(crate) fn star_block(id: ModelId, ink: &Ink) -> Div {
    let Some(score) = rated(id) else {
        return div();
    };
    let mut block = div().flex().flex_col().gap(px(space::S1));
    for (ix, (label, tenths)) in score.accuracy.iter().enumerate() {
        let name = if ix == 0 {
            if score.timing {
                t(L::MODELS_SCORE_TIMING)
            } else {
                t(L::MODELS_SCORE_ACCURACY)
            }
        } else {
            ""
        };
        let note = (!score.timing).then(|| t(*label));
        block = block.child(star_line(name, *tenths, note, ink));
    }
    block.child(star_line(t(L::MODELS_SCORE_SPEED), score.speed, None, ink))
}

fn ruler_row(label: &str, tenths: u8, ink: &Ink, share: bool) -> Div {
    let lit = lit_marks(tenths);
    div()
        .when(share, |this| this.flex_1().min_w_0())
        .when(!share, |this| this.w_full())
        .flex()
        .items_center()
        .gap(px(space::S2))
        .child(
            div()
                .w(px(72.0))
                .flex_shrink_0()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(label.to_owned()),
        )
        .child(div().flex_1())
        .child(
            div()
                .flex()
                .items_end()
                .gap(px(2.0))
                .children((0..MARKS).map(|i| {
                    div()
                        .w(px(2.0))
                        .h(px(10.0))
                        .rounded(px(1.0))
                        .bg(if i < lit { ink.fg } else { ink.border })
                })),
        )
        .child(
            div()
                .w(px(28.0))
                .flex_shrink_0()
                .flex()
                .justify_end()
                .text_size(px(fs::META))
                .text_color(ink.fg)
                .font_features(crate::design::tabular())
                .child(score_tenths(tenths)),
        )
}

fn star_line(label: &str, tenths: u8, note: Option<&str>, ink: &Ink) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .child(
            div()
                .w(px(72.0))
                .flex_shrink_0()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(label.to_owned()),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(1.0))
                .children(cells(tenths).into_iter().map(|fill| star(fill, ink))),
        )
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.fg)
                .font_features(crate::design::tabular())
                .child(score_tenths(tenths)),
        )
        .children(note.map(|text| {
            div()
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .child(text.to_owned())
        }))
}

fn star(fill: u8, ink: &Ink) -> Div {
    div()
        .relative()
        .size(px(STAR))
        .child(
            Icon::new(IconName::Star)
                .size(px(STAR))
                .text_color(ink.faint),
        )
        .when(fill > 0, |this| {
            this.child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .h_full()
                    .w(px(if fill == 2 { STAR } else { STAR / 2.0 }))
                    .overflow_hidden()
                    .child(
                        Icon::default()
                            .data(STAR_FILL)
                            .size(px(STAR))
                            .text_color(ink.fg),
                    ),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::{cells, lit_marks};

    #[test]
    fn each_mark_is_half_a_point_on_the_full_scale() {
        assert_eq!(lit_marks(0), 0);
        assert_eq!(lit_marks(35), 7);
        assert_eq!(lit_marks(40), 8);
        assert_eq!(lit_marks(45), 9);
        assert_eq!(lit_marks(50), 10);
        assert_eq!(lit_marks(60), 10);
    }

    #[test]
    fn half_steps_fill_the_left_of_the_next_mark() {
        assert_eq!(cells(40), [2, 2, 2, 2, 0]);
        assert_eq!(cells(45), [2, 2, 2, 2, 1]);
        assert_eq!(cells(50), [2, 2, 2, 2, 2]);
        assert_eq!(cells(35), [2, 2, 2, 1, 0]);
        assert_eq!(cells(30), [2, 2, 2, 0, 0]);
    }
}

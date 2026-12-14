use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::hover_card::HoverCard;
use gpui_kit::*;

use crate::design::tokens::{fs, radius, space};
use crate::design::{Ink, motion};
use crate::i18n::{L, t};

fn facts_line(facts: &str, total_ms: u64) -> String {
    if total_ms == 0 {
        return facts.to_owned();
    }
    format!(
        "{facts} · {}",
        crate::i18n::elapsed(&crate::i18n::process_ms(total_ms))
    )
}

fn busiest_stage(stages: &[(String, u64)]) -> Option<usize> {
    let mut best: Option<usize> = None;
    for (ix, (_, ms)) in stages.iter().enumerate() {
        match best {
            Some(b) if stages[b].1 >= *ms => {}
            _ => best = Some(ix),
        }
    }
    best
}

pub(crate) fn facts_with_timing(
    ink: &Ink,
    id: &str,
    facts: &str,
    stages: &[(String, u64)],
    total_ms: u64,
    media_sec: Option<f64>,
) -> AnyElement {
    let total = crate::i18n::process_ms(total_ms);
    let elapsed = crate::i18n::elapsed(&total);
    if stages.is_empty() {
        return div()
            .text_size(px(fs::META))
            .font_features(crate::design::tabular())
            .text_color(ink.faint)
            .child(facts_line(facts, total_ms))
            .into_any_element();
    }

    let speed =
        crate::app::task::realtime_factor_label(media_sec, total_ms, oneasr_core::i18n::ui_lang());
    let ink = *ink;
    let id = id.to_owned();
    let busiest_ix = busiest_stage(stages);
    let stages = stages.to_vec();
    let card = HoverCard::new(ElementId::Name(format!("timing-{id}").into()))
        .anchor(Anchor::TopLeft)
        .open_delay(motion::DELAY_HOVER_OPEN)
        .close_delay(motion::DELAY_HOVER_CLOSE)
        .trigger(
            div()
                .text_color(ink.muted)
                .underline()
                .text_decoration_1()
                .text_decoration_color(ink.faint)
                .hover(|style| style.text_color(ink.fg).text_decoration_color(ink.fg))
                .child(elapsed),
        )
        .content(move |_, window, cx| {
            let p = motion::enter_progress(
                ("timing-in", id.clone()),
                cx.theme().motion_tokens().duration_fast,
                window,
                cx,
            );
            div()
                .id(ElementId::Name(format!("timing-card-{id}").into()))
                .w(px(180.0))
                .flex()
                .flex_col()
                .gap(px(space::S2))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(space::S2))
                        .child(
                            div()
                                .text_size(px(fs::META))
                                .font_weight(FontWeight(600.0))
                                .text_color(ink.fg)
                                .child(t(L::TASK_TIMING)),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(space::S2))
                                .children(speed.clone().map(|speed| {
                                    div()
                                        .px(px(space::S2))
                                        .rounded(px(radius::CONTROL))
                                        .bg(ink.hover)
                                        .text_size(px(fs::META))
                                        .text_color(ink.muted)
                                        .child(speed)
                                }))
                                .child(
                                    div()
                                        .text_size(px(fs::META))
                                        .font_weight(FontWeight(600.0))
                                        .font_features(crate::design::tabular())
                                        .text_color(ink.accent)
                                        .child(total.clone()),
                                ),
                        ),
                )
                .child(div().flex().flex_col().gap(px(space::S1)).children(
                    stages.iter().enumerate().map(|(ix, (label, ms))| {
                        let busiest = Some(ix) == busiest_ix;
                        let weight = if busiest {
                            FontWeight(600.0)
                        } else {
                            FontWeight(400.0)
                        };
                        div()
                            .flex()
                            .items_baseline()
                            .justify_between()
                            .gap(px(space::S3))
                            .child(
                                div()
                                    .text_size(px(fs::META))
                                    .font_weight(weight)
                                    .text_color(if busiest { ink.fg } else { ink.muted })
                                    .child(label.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(fs::META))
                                    .font_weight(weight)
                                    .font_features(crate::design::tabular())
                                    .text_color(if busiest { ink.accent } else { ink.fg })
                                    .child(crate::i18n::process_ms(*ms)),
                            )
                    }),
                ))
                .opacity(p)
        });

    div()
        .flex()
        .items_center()
        .text_size(px(fs::META))
        .font_features(crate::design::tabular())
        .text_color(ink.faint)
        .child(format!("{facts} · "))
        .child(card)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{busiest_stage, facts_line};

    #[test]
    fn busiest_stage_picks_the_longest_first_on_ties() {
        let stages = vec![
            ("转码".to_owned(), 700),
            ("转写".to_owned(), 110_000),
            ("打轴".to_owned(), 84_000),
        ];
        assert_eq!(busiest_stage(&stages), Some(1));
        let tied = vec![("转码".to_owned(), 900), ("打轴".to_owned(), 900)];
        assert_eq!(busiest_stage(&tied), Some(0));
        assert_eq!(busiest_stage(&[]), None);
    }

    #[test]
    fn facts_line_skips_elapsed_until_it_is_known() {
        assert_eq!(facts_line("187.6 KB · 0:06", 0), "187.6 KB · 0:06");
        let done = facts_line("187.6 KB · 0:06", 18_000);
        assert!(done.starts_with("187.6 KB · 0:06 · "), "{done}");
        assert!(done.contains("18"), "{done}");
    }
}

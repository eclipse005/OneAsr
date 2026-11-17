//! 「用时」那一段 + 悬停展开的耗时明细卡。
//!
//! 队列行与历史行共用：两处的数据结构不同（任务是实时的 `TimingDetail`，
//! 历史是 `meta.json` 里存下的阶段数组），但**呈现必须一致**——同一个数字，
//! 在一屏能点开明细、在另一屏只能看，是两套规则。

use gpui_kit::component::hover_card::HoverCard;
use gpui_kit::*;

use crate::design::tokens::{fs, radius, space};
use crate::design::{Ink, motion};
use crate::i18n::{L, t};

/// `48.19 MB · 3:59 · 用时 18 s`；有阶段明细时整段可悬停展开。
///
/// `stages` 为空（没跑完 / 老记录没存）时就是一段普通文本，不包一层空浮层。
pub(crate) fn facts_with_timing(
    ink: &Ink,
    id: &str,
    facts: &str,
    stages: &[(String, u64)],
    total_ms: u64,
    media_sec: Option<f64>,
) -> AnyElement {
    if stages.is_empty() {
        return div()
            .text_size(px(fs::META))
            .font_features(crate::design::tabular())
            .text_color(ink.faint)
            .child(facts.to_owned())
            .into_any_element();
    }

    let total = oneasr_core::format_process_ms(total_ms);
    let speed =
        crate::app::task::realtime_factor_label(media_sec, total_ms, oneasr_core::i18n::ui_lang());
    let trigger = format!("{facts} · {}", crate::i18n::elapsed(&total));

    HoverCard::new(ElementId::Name(format!("timing-{id}").into()))
        // 贴着触发文字的**左下角**，向下展开：默认的 TopCenter 会往上顶，
        // 上方放不下时又翻到很远的地方（实测翻到窗口顶部）。
        .anchor(Anchor::TopLeft)
        // 600ms 太慢，像没反应。
        .open_delay(motion::DUR_MICRO)
        .trigger(
            div()
                .text_size(px(fs::META))
                .font_features(crate::design::tabular())
                .text_color(ink.faint)
                // 悬停时加深并加下划线：告诉用户这一段能点开。
                .hover(|style| style.text_color(ink.fg).underline())
                .child(trigger),
        )
        .child(
            div()
                .id(ElementId::Name(format!("timing-card-{id}").into()))
                .w(px(196.0))
                .flex()
                .flex_col()
                .gap(px(space::S2))
                .p(px(space::S3))
                .rounded(px(radius::CARD))
                .bg(ink.surface)
                .border_1()
                .border_color(ink.border)
                .child(
                    div()
                        .flex()
                        .items_baseline()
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
                                .text_size(px(fs::META))
                                .font_weight(FontWeight(600.0))
                                .font_features(crate::design::tabular())
                                .text_color(ink.accent)
                                .child(total),
                        ),
                )
                .children(speed.map(|speed| {
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .child(speed)
                }))
                .child(div().h(px(1.0)).w_full().bg(ink.border))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .children(stages.iter().map(|(label, ms)| {
                            div()
                                .flex()
                                .items_baseline()
                                .justify_between()
                                .gap(px(space::S3))
                                .child(
                                    div()
                                        .text_size(px(fs::META))
                                        .text_color(ink.muted)
                                        .child(label.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(fs::META))
                                        .font_features(crate::design::tabular())
                                        .text_color(ink.fg)
                                        .child(oneasr_core::format_process_ms(*ms)),
                                )
                        })),
                )
                // 展开的一瞬间淡入 120ms，不是硬切。
                .with_animation(
                    ElementId::Name(format!("timing-in-{id}").into()),
                    motion::enter(motion::DUR_MICRO),
                    |card, p| card.opacity(p),
                ),
        )
        .into_any_element()
}

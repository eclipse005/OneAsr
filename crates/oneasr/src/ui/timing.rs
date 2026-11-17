//! 「用时」那一段 + 悬停展开的耗时明细卡。
//!
//! 队列行与历史行共用：两处的数据结构不同（任务是实时的 `TimingDetail`，
//! 历史是 `meta.json` 里存下的阶段数组），但**呈现必须一致**——同一个数字，
//! 在一屏能点开明细、在另一屏只能看，是两套规则。

use gpui_kit::component::hover_card::HoverCard;
use gpui_kit::*;

use crate::design::tokens::{fs, space};
use crate::design::{Ink, motion};
use crate::i18n::{L, t};

/// 行尾那一句：`48.19 MB · 3:59`，跑完了才补 `· 用时 18 s`。
///
/// 总耗时还是 0 就说明这一趟还没结算——写「用时 0 ms」等于给用户看一个
/// 假数字（跑到一半的队列行就是这样）。
fn facts_line(facts: &str, total_ms: u64) -> String {
    if total_ms == 0 {
        return facts.to_owned();
    }
    format!(
        "{facts} · {}",
        crate::i18n::elapsed(&oneasr_core::format_process_ms(total_ms))
    )
}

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
    let total = oneasr_core::format_process_ms(total_ms);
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
    HoverCard::new(ElementId::Name(format!("timing-{id}").into()))
        // 贴着触发文字的**左下角**，向下展开：默认的 TopCenter 会往上顶，
        // 上方放不下时又翻到很远的地方（实测翻到窗口顶部）。
        .anchor(Anchor::TopLeft)
        // 600ms 太慢，像没反应。
        .open_delay(motion::DUR_MICRO)
        .trigger(
            div()
                .flex()
                .items_center()
                .text_size(px(fs::META))
                .font_features(crate::design::tabular())
                .text_color(ink.faint)
                .child(format!("{facts} · "))
                // 「用时」常驻一条细下划线：它和左边的体积/时长不是一个东西
                // ——那两段是事实，这一段能展开。只在悬停时才划线，用户根本
                // 不会把鼠标放上来。
                .child(
                    div()
                        .text_color(ink.muted)
                        .underline()
                        .text_decoration_1()
                        .text_decoration_color(ink.faint)
                        .hover(|style| style.text_color(ink.fg).text_decoration_color(ink.fg))
                        .child(elapsed),
                ),
        )
        .child(
            // 底色 / 描边 / 圆角 / 内边距都由浮层自己给（`appearance` 默认开）：
            // 这里再套一层就是「里面一层、外面一层」的两道框。
            div()
                .id(ElementId::Name(format!("timing-card-{id}").into()))
                .w(px(180.0))
                .flex()
                .flex_col()
                .gap(px(space::S2))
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

#[cfg(test)]
mod tests {
    use super::facts_line;

    /// 没结算（总耗时 0）的行只有事实，不能挂「用时 0 ms」。
    ///
    /// 断骨：把 `facts_line` 里的 `total_ms == 0` 守卫去掉，第一个断言变红。
    #[test]
    fn facts_line_skips_elapsed_until_it_is_known() {
        assert_eq!(facts_line("187.6 KB · 0:06", 0), "187.6 KB · 0:06");
        let done = facts_line("187.6 KB · 0:06", 18_000);
        assert!(done.starts_with("187.6 KB · 0:06 · "), "{done}");
        assert!(done.contains("18"), "{done}");
    }
}

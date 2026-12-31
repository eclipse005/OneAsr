use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::FluentBuilder as _;

use gpui_kit::component::hover_card::HoverCard;
use gpui_kit::component::{Icon, Sizable};
use gpui_kit::*;
use oneasr_core::stats::StatsSummary;

use crate::app::{OneAsrApp, StatsHover};
use crate::design::motion;
use crate::design::tokens::{fs, layout, radius, space};
use crate::design::{Ink, ink};
use crate::i18n::{self, L, t};
use crate::ui::btn;
use oneasr_core::i18n::UiLang;

pub fn render(app: &OneAsrApp, window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let stats = app.stats_summary();

    if stats.is_empty() {
        return empty_state(&ink, cx).into_any_element();
    }

    let width = layout::Width::from_px(f32::from(window.viewport_size().width));
    let compact = matches!(width, layout::Width::Compact);
    let heat_side = width.is_wide();
    let year = year_of(stats);
    let animate = mounted_entrance(
        app.stats_entrance(cx.background_executor().now(), entrance_span(cx)),
        window,
        cx,
    );

    let body = div()
        .id("stats-body")
        .test_support()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(if compact { space::S4 } else { space::S5 }))
        .child(reveal(
            hero(stats, &ink, compact),
            "hero",
            0,
            animate,
            window,
            cx,
        ))
        .child(reveal(
            kpi_row(stats, &ink, compact),
            "kpi",
            1,
            animate,
            window,
            cx,
        ))
        .child(reveal(
            year_card(stats, year, &ink, !heat_side, compact, animate, window, cx),
            "year",
            2,
            animate,
            window,
            cx,
        ))
        .child(reveal(
            trend_session_row(app, stats, &ink, compact, animate, window, cx),
            "trend",
            3,
            animate,
            window,
            cx,
        ))
        .child(reveal(
            distribution_row(
                stats,
                year,
                &ink,
                compact,
                animate,
                app.stats_hover(),
                window,
                cx,
            ),
            "dist",
            4,
            animate,
            window,
            cx,
        ));

    crate::ui::page_scroll("stats-scroll", &app.stats_scroll, width, body)
}

// 不再采样后 Sequence 会随帧释放。当前页面一旦落位，数据刷新也不重新入场。
fn mounted_entrance(animate: bool, window: &mut Window, cx: &mut App) -> bool {
    let playing = window.use_keyed_state("stats-playing", cx, |_, _| std::cell::Cell::new(true));
    let playing = playing.read(cx);
    if !animate {
        playing.set(false);
    }
    playing.get()
}

fn entrance_span(cx: &App) -> std::time::Duration {
    cx.theme().motion_tokens().duration_normal + motion::STAGGER_STATS * 4
}

fn empty_state(ink: &Ink, cx: &mut Context<OneAsrApp>) -> Div {
    // 空态不套白卡：页面已经告诉你「数据统计」，再套一层 surface 卡
    // 只是在空画布上再造一个框。居中放标题与提示，唯一操作提为主按钮。
    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .p(px(space::S4))
        .child(
            div()
                .min_w_0()
                .max_w(px(480.0))
                .child(crate::ui::empty_content(
                    ink,
                    "stats-empty-title",
                    IconName::ChartColumn,
                    t(L::STATS_YEAR_EMPTY),
                    t(L::STATS_YEAR_EMPTY_HINT),
                    btn::primary("stats-empty-queue")
                        .icon(IconName::ListChecks)
                        .label(t(L::GUIDE_GO_QUEUE))
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.go_screen(crate::ui::Screen::Queue, window, cx);
                        }))
                        .into_any_element(),
                )),
        )
}

fn reveal(
    el: Div,
    key: &'static str,
    ix: u32,
    animate: bool,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let delay = gpui_kit::base::motion::Stagger::new(
        motion::STAGGER_STATS,
        gpui_kit::base::motion::StaggerOrigin::First,
    )
    .delay(ix as usize, 5);
    let p = motion::enter_after_progress(
        ("stats-card", key),
        cx.theme().motion_tokens().duration_normal,
        delay,
        animate,
        window,
        cx,
    );
    el.opacity(p).into_any_element()
}

fn chart_progress(
    channel: &'static str,
    key: &'static str,
    animate: bool,
    window: &mut Window,
    cx: &mut App,
) -> f32 {
    motion::enter_after_progress(
        (channel, key),
        motion::DUR_LAYER,
        Duration::ZERO,
        animate,
        window,
        cx,
    )
}

#[cfg(test)]
mod motion_tests {
    use super::{entrance_span, motion};
    use gpui_kit::component::ActiveTheme as _;
    #[gpui_kit::test]
    fn motion_stats_entrance(cx: &mut gpui_kit::TestAppContext) {
        let probe = motion::motion_probe(cx, |mode, w, cx| {
            assert_eq!(entrance_span(cx).as_millis(), 260);
            let animate = if mode == 2 {
                true
            } else {
                super::mounted_entrance(mode != 1, w, cx)
            };
            motion::enter_after_progress(
                (
                    "stats-card",
                    match mode {
                        2 => "reduced",
                        1 => "revisit",
                        _ => "year",
                    },
                ),
                cx.theme().motion_tokens().duration_normal,
                motion::STAGGER_STATS,
                animate,
                w,
                cx,
            )
        });
        assert_eq!(probe(cx, 0, 0).0, 0.);
        let mid = probe(cx, 0, 90).0;
        assert!(mid > 0. && mid < 1.);
        assert_eq!(probe(cx, 0, 120).0, 1.);
        assert_eq!(probe(cx, 0, 0), (1., 0));
        assert_eq!(probe(cx, 1, 0), (1., 0));
        // 进场结束后重绘数帧，数据指纹改变也不能让当前页面重新进场。
        assert_eq!(probe(cx, 1, 0), (1., 0));
        assert_eq!(probe(cx, 0, 0), (1., 0));
        cx.update(|cx| cx.set_reduce_motion(true));
        assert_eq!(probe(cx, 2, 0), (1., 0));
    }
}

fn card(ink: &Ink) -> Div {
    card_in(ink, false)
}

fn card_in(ink: &Ink, compact: bool) -> Div {
    div()
        .flex()
        .flex_col()
        // 图表卡适当留白：内边距比控件区大一档，图与卡边不贴着长。
        .p(px(if compact { space::S4 } else { space::S5 }))
        .rounded(px(radius::CARD))
        .bg(ink.surface)
        .border_1()
        .border_color(ink.border)
}

fn card_title(icon: Option<IconName>, title: &str, hint: &'static str, ink: &Ink) -> Div {
    let mut row = div()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .min_w_0()
        .flex_1();
    if let Some(icon) = icon {
        row = row.child(Icon::new(icon).small().text_color(ink.muted));
    }
    row.child(
        div()
            .flex_shrink_0()
            .whitespace_nowrap()
            .text_size(px(fs::CARD_TITLE))
            .font_weight(FontWeight(600.0))
            .text_color(ink.fg)
            .child(title.to_owned()),
    )
    .child(
        div()
            .flex_1()
            .min_w_0()
            .truncate()
            .whitespace_nowrap()
            .text_size(px(fs::META))
            .text_color(ink.faint)
            .child(hint),
    )
}

fn card_header(
    icon: Option<IconName>,
    title: &str,
    hint: &'static str,
    readout: Option<&str>,
    ink: &Ink,
) -> Div {
    div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(space::S2))
        .child(card_title(icon, title, hint, ink))
        .child(chart_readout(readout, "", ink))
}

fn hero(stats: &StatsSummary, ink: &Ink, compact: bool) -> Div {
    let process_sec = stats.process_ms as f64 / 1000.0;
    let speed = stats
        .avg_speed()
        .map(|x| format!("{x:.1}×"))
        .unwrap_or_else(|| "—".into());
    let saved = stats
        .saved_sec()
        .map(human_secs)
        .unwrap_or_else(|| "—".into());

    let summary = div()
        .id("stats-hero-summary")
        .test_support()
        .flex()
        .flex_col()
        .min_w_0()
        .gap(px(space::S1))
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(t(L::STATS_HERO_LABEL)),
        )
        .child(
            div()
                .text_size(px(fs::FIGURE))
                .font_weight(FontWeight(600.0))
                .font_features(crate::design::tabular())
                .text_color(ink.fg)
                .child(human_secs(stats.media_sec)),
        )
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .child(i18n::stats_range(
                    stats.first_day.as_deref().unwrap_or("—"),
                    active_days(stats),
                )),
        );

    let facts = div()
        .id("stats-hero-facts")
        .test_support()
        .flex()
        .items_center()
        .flex_shrink_0()
        .gap(px(space::S4))
        .child(quick_fact(
            t(L::STATS_PROCESS_TIME),
            &human_secs(process_sec),
            ink,
            None,
        ))
        .child(vdivider(ink))
        .child(quick_fact(t(L::STATS_SAVED), &saved, ink, Some(ink.accent)))
        .child(vdivider(ink))
        .child(quick_fact(t(L::STATS_SPEED), &speed, ink, Some(ink.accent)));

    let content = div()
        .w_full()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(space::S5))
        .child(summary)
        .child(facts);

    card_in(ink, compact).w_full().child(content)
}

fn stat_cell(
    label: &'static str,
    value: &str,
    size: f32,
    weight: f32,
    tone: Option<Hsla>,
    ink: &Ink,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(space::S1))
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(label),
        )
        .child(
            div()
                .whitespace_nowrap()
                .text_size(px(size))
                .font_weight(FontWeight(weight))
                .font_features(crate::design::tabular())
                .text_color(tone.unwrap_or(ink.fg))
                .child(value.to_owned()),
        )
}

fn quick_fact(label: &'static str, value: &str, ink: &Ink, tone: Option<Hsla>) -> Div {
    stat_cell(label, value, fs::SECTION, 600.0, tone, ink)
}

fn vdivider(ink: &Ink) -> Div {
    div().w(px(1.0)).h(px(32.0)).bg(ink.border)
}

struct Metric {
    label: &'static str,
    value: String,
    tone: Option<Hsla>,
}

fn non_zero_tone(count: usize, color: Hsla) -> Option<Hsla> {
    (count > 0).then_some(color)
}

fn kpi_row(stats: &StatsSummary, ink: &Ink, compact: bool) -> Div {
    let rate = success_rate(stats);
    let fastest = stats
        .fastest_speed
        .map(|x| format!("{x:.1}×"))
        .unwrap_or_else(|| "—".into());
    let longest = stats
        .longest_media_sec
        .map(human_secs)
        .unwrap_or_else(|| "—".into());
    let daily = if active_days(stats) > 0 {
        human_secs(stats.media_sec / active_days(stats) as f64)
    } else {
        "—".to_owned()
    };

    let total = stats.tasks_total();
    let success_bar = div()
        .h(px(4.0))
        .w_full()
        .rounded(px(radius::PILL))
        .bg(ink.danger)
        .child(
            div()
                .h_full()
                .w(relative(if total > 0 {
                    stats.tasks_ok as f32 / total as f32
                } else {
                    0.0
                }))
                .rounded(px(radius::PILL))
                .bg(ink.success),
        );

    let tasks = metric_card(
        IconName::ListChecks,
        t(L::STATS_TASKS),
        vec![
            Metric {
                label: t(L::STATS_TASKS_TOTAL),
                value: stats.tasks_total().to_string(),
                tone: None,
            },
            Metric {
                label: t(L::STATS_OK),
                value: stats.tasks_ok.to_string(),
                tone: non_zero_tone(stats.tasks_ok, ink.success),
            },
            Metric {
                label: t(L::STATS_FAILED),
                value: stats.tasks_err.to_string(),
                tone: non_zero_tone(stats.tasks_err, ink.danger),
            },
            Metric {
                label: t(L::STATS_SUCCESS),
                value: rate,
                tone: non_zero_tone(stats.tasks_ok, ink.success),
            },
        ],
        ink,
        compact,
    );
    let tasks = if total > 0 {
        tasks.child(success_bar)
    } else {
        tasks
    };

    let output = metric_card(
        IconName::FileText,
        t(L::STATS_OUTPUT),
        vec![
            Metric {
                label: t(L::STATS_CUES),
                value: format_thousands(stats.cues as usize),
                tone: None,
            },
            Metric {
                label: t(L::STATS_TRANSCRIPT_TASKS),
                // 与同一「产出」组里的 `STATS_CUES` 同为计数指标，统一千分位量纲写法。
                value: format_thousands(stats.transcript_tasks),
                tone: None,
            },
            Metric {
                label: t(L::STATS_ACTIVE_DAYS),
                value: i18n::stats_days(active_days(stats)),
                tone: None,
            },
        ],
        ink,
        compact,
    );
    let efficiency = metric_card(
        IconName::Gauge,
        t(L::STATS_EFFICIENCY),
        vec![
            Metric {
                label: t(L::STATS_FASTEST),
                value: fastest,
                tone: None,
            },
            Metric {
                label: t(L::STATS_LONGEST),
                value: longest,
                tone: None,
            },
            Metric {
                label: t(L::STATS_DAILY_AVG),
                value: daily,
                tone: None,
            },
        ],
        ink,
        compact,
    );

    if compact {
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(space::S3))
            .child(tasks)
            .child(output)
            .child(efficiency)
    } else {
        div()
            .w_full()
            .flex()
            .items_stretch()
            .gap(px(space::S4))
            .child(tasks)
            .child(output)
            .child(efficiency)
    }
}

fn metric_card(
    icon: IconName,
    title: &'static str,
    metrics: Vec<Metric>,
    ink: &Ink,
    compact: bool,
) -> Div {
    let heading = div()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .child(Icon::new(icon).small().text_color(ink.muted))
        .child(
            div()
                .text_size(px(fs::BODY))
                .font_weight(FontWeight(600.0))
                .text_color(ink.fg)
                .child(title),
        );

    if compact {
        let mut row = div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_end()
            .gap(px(space::S3));
        for metric in &metrics {
            row = row.child(metric_cell(metric, ink));
        }
        return card_in(ink, true).w_full().gap(px(space::S2)).child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S4))
                .child(div().min_w(px(88.0)).child(heading))
                .child(row),
        );
    }

    let mut grid = div().flex().flex_col().gap(px(space::S3));
    for pair in metrics.chunks(2) {
        let mut row = div().flex().gap(px(space::S4));
        for metric in pair {
            row = row.child(metric_cell(metric, ink));
        }
        grid = grid.child(row);
    }

    card(ink)
        .flex_1()
        .min_w_0()
        .gap(px(space::S4))
        .child(heading)
        .child(grid)
}

fn metric_cell(metric: &Metric, ink: &Ink) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(space::S1))
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(metric.label),
        )
        .child(
            div()
                .text_size(px(fs::SECTION))
                .font_weight(FontWeight(600.0))
                .font_features(crate::design::tabular())
                .text_color(metric.tone.unwrap_or(ink.fg))
                .child(metric.value.clone()),
        )
}

fn format_thousands(value: usize) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (ix, ch) in digits.chars().enumerate() {
        if ix > 0 && (digits.len() - ix).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn success_rate(stats: &StatsSummary) -> String {
    if stats.tasks_total() > 0 {
        format!(
            "{:.0}%",
            stats.tasks_ok as f64 * 100.0 / stats.tasks_total() as f64
        )
    } else {
        "—".into()
    }
}

#[allow(clippy::too_many_arguments)]
fn year_card(
    stats: &StatsSummary,
    year: i32,
    ink: &Ink,
    stacked: bool,
    compact: bool,
    animate: bool,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let overview = year_overview(stats, year);
    let heat = year_heatmap(year, stats, ink, animate, window, cx);
    let legend = heat_legend(ink);

    let body = if stacked {
        div()
            .flex()
            .flex_col()
            .gap(px(space::S4))
            .child(heat)
            .child(year_summary_stacked(&overview, ink))
    } else {
        let summary = year_summary(&overview, ink);
        div()
            .flex()
            .items_stretch()
            .gap(px(space::S5))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .max_w(px(1200.0))
                    .flex_grow(2.0)
                    .child(heat),
            )
            .child(vdivider_full(ink))
            .child(summary)
    };

    card_in(ink, compact)
        .w_full()
        .gap(px(if compact { space::S3 } else { space::S4 }))
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(space::S3))
                .child(card_title(
                    Some(IconName::CalendarDays),
                    &i18n::stats_year(year),
                    t(L::STATS_HEATMAP_TITLE),
                    ink,
                ))
                .child(legend),
        )
        .child(body)
}

fn vdivider_full(ink: &Ink) -> Div {
    div().w(px(1.0)).flex_shrink_0().bg(ink.border)
}

fn heat_legend(ink: &Ink) -> Div {
    let mut legend = div()
        .flex()
        .items_center()
        .gap(px(space::S1))
        .text_size(px(fs::META))
        .text_color(ink.faint)
        .child(t(L::STATS_LESS));
    for minutes in [0.0, 15.0, 60.0, 180.0, 400.0] {
        legend = legend.child(div().size(px(10.0)).rounded(px(2.0)).bg(heat(minutes, ink)));
    }
    legend.child(t(L::STATS_MORE))
}

const LOW_DATA_ACTIVE_DAYS: usize = 14;

fn low_data_note(active: usize) -> Option<String> {
    (active < LOW_DATA_ACTIVE_DAYS).then(|| i18n::stats_low_data(active))
}

fn year_summary(overview: &YearOverview, ink: &Ink) -> Div {
    let total_text = human_secs(overview.total);
    let best = overview
        .best
        .as_ref()
        .map(|(day, secs)| i18n::stats_best_day(short_day(day), &human_secs(*secs)))
        .unwrap_or_else(|| "—".to_owned());

    let facts = div()
        .flex()
        .flex_col()
        .gap(px(space::S2))
        .child(fact_row(
            t(L::STATS_ACTIVE_DAYS),
            &i18n::stats_days(overview.active),
            ink,
        ))
        .child(fact_row(
            t(L::STATS_STREAK),
            &i18n::stats_days(overview.streak),
            ink,
        ))
        .child(fact_row(t(L::STATS_BEST_DAY), &best, ink));

    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(space::S3))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(space::S1))
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.faint)
                        .child(t(L::STATS_YEAR_TOTAL)),
                )
                .child(
                    div()
                        .id("stats-year-total")
                        .test_support()
                        .aria_label(total_text.clone())
                        .text_size(px(fs::SECTION))
                        .font_weight(FontWeight(600.0))
                        .font_features(crate::design::tabular())
                        .text_color(ink.fg)
                        .child(total_text),
                ),
        )
        .child(facts)
        .when_some(low_data_note(overview.active), |d, note| {
            d.child(
                div()
                    .text_size(px(fs::META))
                    .text_color(ink.faint)
                    .child(note),
            )
        })
}

fn year_summary_stacked(overview: &YearOverview, ink: &Ink) -> Div {
    let total_text = human_secs(overview.total);
    let best = overview
        .best
        .as_ref()
        .map(|(day, secs)| i18n::stats_best_day(short_day(day), &human_secs(*secs)))
        .unwrap_or_else(|| "—".to_owned());

    div()
        .w_full()
        .flex()
        .flex_wrap()
        .items_end()
        .gap(px(space::S4))
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .flex_col()
                .gap(px(space::S1))
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.faint)
                        .child(t(L::STATS_YEAR_TOTAL)),
                )
                .child(
                    div()
                        .id("stats-year-total")
                        .test_support()
                        .aria_label(total_text.clone())
                        .text_size(px(fs::SECTION))
                        .font_weight(FontWeight(600.0))
                        .font_features(crate::design::tabular())
                        .text_color(ink.fg)
                        .child(total_text),
                ),
        )
        .child(fact_cell(
            t(L::STATS_ACTIVE_DAYS),
            &i18n::stats_days(overview.active),
            ink,
        ))
        .child(fact_cell(
            t(L::STATS_STREAK),
            &i18n::stats_days(overview.streak),
            ink,
        ))
        .child(fact_cell(t(L::STATS_BEST_DAY), &best, ink))
        .when_some(low_data_note(overview.active), |d, note| {
            d.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(fs::META))
                    .text_color(ink.faint)
                    .child(note),
            )
        })
}

fn fact_cell(label: &'static str, value: &str, ink: &Ink) -> Div {
    stat_cell(label, value, fs::BODY, 500.0, None, ink)
}

fn fact_row(label: &'static str, value: &str, ink: &Ink) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(space::S3))
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(label),
        )
        .child(
            div()
                .text_size(px(fs::BODY))
                .font_weight(FontWeight(500.0))
                .font_features(crate::design::tabular())
                .text_color(ink.fg)
                .child(value.to_owned()),
        )
}

fn year_heatmap(
    year: i32,
    stats: &StatsSummary,
    ink: &Ink,
    animate: bool,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let grid = year_grid(year, stats);

    let mut month_row = div().w_full().pl(px(28.0)).flex().gap(px(2.0));
    let mut last_month = 0u32;
    for week in grid.iter() {
        let month = week
            .iter()
            .find_map(|(day, _, _)| day.as_deref())
            .and_then(|day| day.get(5..7))
            .and_then(|m| m.parse::<u32>().ok())
            .unwrap_or(last_month);
        let label = if month != last_month {
            last_month = month;
            i18n::stats_month_tick(month as usize).to_owned()
        } else {
            String::new()
        };
        month_row = month_row.child(
            div()
                .flex_1()
                .min_w_0()
                .whitespace_nowrap()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(label),
        );
    }

    let mut ticks = div()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .gap(px(2.0))
        .mr(px(space::S2));
    for ix in 0..7 {
        ticks = ticks.child(
            div()
                .flex_1()
                .w(px(20.0))
                .flex()
                .items_center()
                .text_size(px(10.0))
                .line_height(px(10.0))
                .text_color(ink.faint)
                .child(i18n::stats_week_tick(ix)),
        );
    }

    let mut cells = div().flex().w_full().gap(px(2.0));
    for (week_ix, week) in grid.iter().enumerate() {
        let mut col = div().flex_1().flex().flex_col().gap(px(2.0));
        for (day_ix, (day, minutes, tasks)) in week.iter().enumerate() {
            let cell_key = format!("{week_ix}-{day_ix}");
            let bg = if day.is_none() {
                ink.bg
            } else {
                heat(*minutes, ink)
            };
            let label = match (day, tasks) {
                (Some(day), n) if *n > 0 => i18n::stats_day(day, *n, &human_secs(minutes * 60.0)),
                (Some(day), _) => i18n::stats_day_empty(day),
                (None, _) => t(L::STATS_NOT_THIS_YEAR).to_owned(),
            };
            let fg = ink.fg;
            let day = day.clone().unwrap_or_else(|| cell_key.clone());
            col = col.child(
                HoverCard::new(ElementId::Name(format!("heat-hover-{cell_key}").into()))
                    .open_delay(motion::DELAY_HOVER_OPEN)
                    .close_delay(motion::DELAY_HOVER_CLOSE)
                    .trigger(
                        div()
                            .id(ElementId::Name(format!("heat-{cell_key}").into()))
                            .role(Role::Label)
                            .aria_label(label.clone())
                            .w_full()
                            .aspect_square()
                            .rounded(px(2.0))
                            .border_1()
                            .border_color(ink.bg)
                            .bg(bg)
                            .hover(|s| s.border_color(ink.accent)),
                    )
                    .content(move |_, window, cx| {
                        div()
                            .text_size(px(fs::META))
                            .text_color(fg)
                            .child(label.clone())
                            .opacity(motion::enter_progress(
                                ("stats-heat-in", day.clone()),
                                cx.theme().motion_tokens().duration_fast,
                                window,
                                cx,
                            ))
                    }),
            );
        }
        cells = cells.child(col);
    }

    let cells = cells.opacity(chart_progress(
        "stats-chart",
        "heatmap",
        animate,
        window,
        cx,
    ));

    div()
        .flex()
        .flex_col()
        .gap(px(space::S2))
        .child(month_row)
        .child(
            div()
                .flex()
                .w_full()
                .items_stretch()
                .child(ticks)
                .child(cells),
        )
}

struct YearOverview {
    active: usize,
    total: f64,
    best: Option<(String, f64)>,
    streak: usize,
}

fn year_overview(stats: &StatsSummary, year: i32) -> YearOverview {
    let prefix = format!("{year}-");
    let mut out = YearOverview {
        active: 0,
        total: 0.0,
        best: None,
        streak: 0,
    };
    let mut prev: Option<String> = None;
    let mut current = 0usize;
    for (day, secs) in &stats.per_day {
        if !day.starts_with(&prefix) {
            continue;
        }
        if *secs <= 0.0 {
            prev = None;
            current = 0;
            continue;
        }
        out.active += 1;
        out.total += secs;
        if out.best.as_ref().is_none_or(|(_, best)| secs > best) {
            out.best = Some((day.clone(), *secs));
        }
        let consecutive = prev
            .as_deref()
            .and_then(|p| oneasr_core::stats::shift_days(p, 1))
            .as_deref()
            == Some(day.as_str());
        current = if consecutive { current + 1 } else { 1 };
        out.streak = out.streak.max(current);
        prev = Some(day.clone());
    }
    out
}

fn trend_session_row(
    app: &OneAsrApp,
    stats: &StatsSummary,
    ink: &Ink,
    compact: bool,
    animate: bool,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let trend = trend_card(stats, ink, app.stats_hover(), animate, window, cx);
    let recent = recent_card(app, ink, cx);
    if compact {
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(space::S5))
            .child(trend)
            .child(recent)
    } else {
        div()
            .w_full()
            .flex()
            .items_stretch()
            .gap(px(space::S5))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex_grow(2.0)
                    .child(trend.h_full()),
            )
            .child(div().flex_1().min_w_0().child(recent.h_full()))
    }
}

fn trend_card(
    stats: &StatsSummary,
    ink: &Ink,
    hover: Option<&StatsHover>,
    animate: bool,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let days = trend_days(stats);
    let mut body = div().flex().flex_col().gap(px(space::S2));
    if days.is_empty() {
        body = body.child(
            div()
                .py(px(space::S5))
                .text_size(px(fs::BODY))
                .text_color(ink.muted)
                .child(t(L::STATS_NO_DATA)),
        );
    } else {
        let y_axis = div()
            .h(px(120.0))
            .w(px(52.0))
            .flex()
            .flex_col()
            .justify_between()
            .items_end()
            .whitespace_nowrap()
            .text_size(px(fs::META))
            .font_features(crate::design::tabular())
            .text_color(ink.faint)
            .child(i18n::duration_h(1))
            .child(i18n::duration_m(30))
            .child("0");

        let mut plot = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h(px(120.0))
            .flex()
            .items_end()
            .gap(px(2.0));
        for top in [0.0_f32, 59.5, 119.0] {
            plot = plot.child(
                div()
                    .absolute()
                    .left(px(0.0))
                    .right(px(0.0))
                    .top(px(top))
                    .h(px(1.0))
                    .bg(ink.border),
            );
        }

        // 柱子自己按高度长出来，外层不再叠一层同进度的透明度。
        let plot = plot.child(trend_bars(&days, ink, animate, window, cx));

        let labels = [0usize, 7, 14, 21, 29]
            .iter()
            .filter_map(|ix| days.get(*ix).map(|(day, _)| short_day(day).to_owned()))
            .collect::<Vec<_>>();
        let mut label_row = div()
            .flex()
            .justify_between()
            .pl(px(60.0))
            .h(px(20.0))
            .text_size(px(fs::META))
            .text_color(ink.faint);
        for label in labels {
            label_row = label_row.child(label);
        }

        body = body
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(space::S2))
                    .child(y_axis)
                    .child(plot),
            )
            .child(label_row);
    }

    card(ink)
        .flex_1()
        .min_w_0()
        .gap(px(space::S4))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(space::S3))
                .child(card_title(
                    Some(IconName::ChartColumn),
                    t(L::STATS_TREND),
                    t(L::STATS_TREND_DESC),
                    ink,
                ))
                .child(chart_readout(
                    hover_text(hover, "trend"),
                    t(L::STATS_TREND_FULL),
                    ink,
                )),
        )
        .child(body)
}

fn trend_bars(
    days: &[(String, f64)],
    ink: &Ink,
    animate: bool,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let grow = chart_progress("stats-bars", "trend", animate, window, cx);
    const FULL_SECS: f64 = 3600.0;
    const PLOT_H: f32 = 120.0;
    let mut bars = div()
        .relative()
        .w_full()
        .h(px(PLOT_H))
        .flex()
        .items_end()
        .gap(px(2.0));
    for (day, secs) in days.iter() {
        let height = if *secs > 0.0 {
            (((secs / FULL_SECS).clamp(0.0, 1.0) * 100.0) as f32 + 8.0).min(108.0)
        } else {
            2.0
        };

        let label = i18n::stats_point(short_day(day), &human_secs(*secs));
        let bar = div()
            .id(ElementId::Name(format!("trend-{day}").into()))
            .role(Role::Label)
            .aria_label(label.clone())
            .w_full()
            .h(px(height))
            .rounded(px(2.0))
            .bg(if *secs > 0.0 {
                ink.accent
            } else {
                ink.stats[0]
            });
        let bar = if *secs > 0.0 {
            bar.hover(|s| s.bg(ink.accent_fg))
        } else {
            bar
        };
        let bar = bar.when(*secs > 0.0, |bar| bar.h(px(2.0 + (height - 2.0) * grow)));

        let slot = div()
            .id(ElementId::Name(format!("trend-slot-{day}").into()))
            .test_support()
            .w_full()
            .h(px(PLOT_H))
            .flex()
            .items_end()
            .child(bar);

        let slot = if *secs > 0.0 {
            slot.on_hover(hover_bar(cx, "trend", day.clone(), label))
        } else {
            slot
        };
        bars = bars.child(slot);
    }
    bars
}

fn chart_readout(hover: Option<&str>, hint: &'static str, ink: &Ink) -> Div {
    div()
        .whitespace_nowrap()
        .text_size(px(fs::META))
        .font_features(crate::design::tabular())
        .text_color(if hover.is_some() { ink.fg } else { ink.faint })
        .child(hover.unwrap_or(hint).to_owned())
}

fn hover_text<'a>(hover: Option<&'a StatsHover>, chart: &str) -> Option<&'a str> {
    hover.filter(|h| h.chart == chart).map(|h| h.text.as_str())
}

fn hover_bar(
    cx: &mut Context<OneAsrApp>,
    chart: &'static str,
    key: String,
    text: String,
) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
    cx.listener(move |this, hovered: &bool, _window, cx| {
        this.set_stats_bar_hover(*hovered, chart, key.clone(), text.clone(), cx);
    })
}

fn trend_days(stats: &StatsSummary) -> Vec<(String, f64)> {
    let Some(last) = stats.per_day.keys().next_back().cloned() else {
        return Vec::new();
    };
    let mut cursor = last;
    let mut buf = Vec::new();
    for _ in 0..30 {
        buf.push(cursor.clone());
        let Some(prev) = oneasr_core::stats::shift_days(&cursor, -1) else {
            break;
        };
        cursor = prev;
    }
    buf.reverse();
    buf.into_iter()
        .map(|day| {
            let secs = stats.per_day.get(&day).copied().unwrap_or(0.0);
            (day, secs)
        })
        .collect()
}

fn recent_card(app: &OneAsrApp, ink: &Ink, cx: &mut Context<OneAsrApp>) -> Div {
    let recent = app.recent_tasks();
    let body = if recent.is_empty() {
        div()
            .flex_1()
            .min_h(px(120.0))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(space::S3))
            .child(
                div()
                    .text_size(px(fs::BODY))
                    .text_color(ink.muted)
                    .child(t(L::STATS_RECENT_EMPTY)),
            )
            .child(
                btn::secondary("stats-go-queue")
                    .icon(IconName::ListChecks)
                    .label(t(L::GUIDE_GO_QUEUE))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.go_screen(crate::ui::Screen::Queue, window, cx);
                    })),
            )
    } else {
        let mut list = div().flex().flex_col();
        for item in recent {
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::S3))
                    .py(px(space::S2))
                    .border_b_1()
                    .border_color(ink.border)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(fs::BODY))
                            .text_color(ink.fg)
                            .child(item.name.clone()),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .whitespace_nowrap()
                            .text_size(px(fs::META))
                            .text_color(if item.ok { ink.success } else { ink.danger })
                            .child(if item.ok {
                                t(L::TASK_DONE)
                            } else {
                                t(L::TASK_FAILED)
                            }),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .whitespace_nowrap()
                            .flex()
                            .justify_end()
                            .text_size(px(fs::META))
                            .font_features(crate::design::tabular())
                            .text_color(ink.muted)
                            .child(format!("{} {}", t(L::STATS_TOOK), human_secs(item.secs))),
                    ),
            );
        }
        list
    };

    card(ink)
        .flex_1()
        .min_w_0()
        .gap(px(space::S4))
        .child(card_title(
            Some(IconName::Clock),
            t(L::STATS_RECENT),
            t(L::STATS_RECENT_DESC),
            ink,
        ))
        .child(body)
}

#[allow(clippy::too_many_arguments)]
fn distribution_row(
    stats: &StatsSummary,
    year: i32,
    ink: &Ink,
    compact: bool,
    animate: bool,
    hover: Option<&StatsHover>,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let month = month_card(stats, year, ink, animate, hover, window, cx);
    let weekday = weekday_card(stats, ink, animate, hover, window, cx);
    let lang = lang_card(stats, ink);
    if compact {
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(space::S4))
            .child(month)
            .child(weekday)
            .child(lang)
    } else {
        div()
            .w_full()
            .flex()
            .items_stretch()
            .gap(px(space::S4))
            .child(month)
            .child(weekday)
            .child(lang)
    }
}

/// 一张柱状图的全部数据：键、轴标签、悬停标签、数值同住一个结构体，
/// 不再靠四个位置参数把它们数着对齐。
struct ChartSeries<'a> {
    keys: &'a [&'static str],
    labels: Vec<String>,
    hover_labels: Vec<String>,
    values: Vec<f64>,
}

struct BucketChartSpec<'a> {
    id: &'static str,
    title: &'static str,
    desc: &'static str,
    series: ChartSeries<'a>,
    hover: Option<&'a StatsHover>,
}

fn bucket_chart_card(
    spec: BucketChartSpec<'_>,
    ink: &Ink,
    animate: bool,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let BucketChartSpec {
        id,
        title,
        desc,
        series,
        hover,
    } = spec;
    let max = series
        .values
        .iter()
        .copied()
        .fold(0.0_f64, f64::max)
        .max(1.0);
    card(ink)
        .flex_1()
        .min_w_0()
        .gap(px(space::S4))
        .child(card_header(None, title, desc, hover_text(hover, id), ink))
        .child(column_chart(id, &series, max, ink, animate, window, cx))
}

fn month_card(
    stats: &StatsSummary,
    year: i32,
    ink: &Ink,
    animate: bool,
    hover: Option<&StatsHover>,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    const MONTH_KEYS: [&str; 12] = [
        "m1", "m2", "m3", "m4", "m5", "m6", "m7", "m8", "m9", "m10", "m11", "m12",
    ];
    bucket_chart_card(
        BucketChartSpec {
            id: "stats-month",
            title: t(L::STATS_BY_MONTH),
            desc: t(L::STATS_BY_MONTH_DESC),
            series: ChartSeries {
                keys: &MONTH_KEYS,
                labels: (1..=12).map(|m| m.to_string()).collect(),
                hover_labels: (1..=12).map(i18n::stats_month_tick).collect(),
                values: month_buckets(stats, year).to_vec(),
            },
            hover,
        },
        ink,
        animate,
        window,
        cx,
    )
}

fn weekday_card(
    stats: &StatsSummary,
    ink: &Ink,
    animate: bool,
    hover: Option<&StatsHover>,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    const WEEKDAY_KEYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
    let labels: Vec<String> = (0..7).map(i18n::stats_weekday).map(str::to_owned).collect();
    bucket_chart_card(
        BucketChartSpec {
            id: "stats-weekday",
            title: t(L::STATS_BY_WEEKDAY),
            desc: t(L::STATS_BY_WEEKDAY_DESC),
            series: ChartSeries {
                keys: &WEEKDAY_KEYS,
                labels: labels.clone(),
                hover_labels: labels,
                values: weekday_buckets(stats).to_vec(),
            },
            hover,
        },
        ink,
        animate,
        window,
        cx,
    )
}

fn column_chart(
    id: &'static str,
    series: &ChartSeries<'_>,
    max: f64,
    ink: &Ink,
    animate: bool,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let grow = chart_progress("stats-bars", id, animate, window, cx);
    let ChartSeries {
        keys,
        labels,
        hover_labels,
        values,
    } = series;
    let labels_for_row = hover_labels.clone();
    const PLOT_H: f32 = 72.0;
    let mut plot = div()
        .relative()
        .h(px(PLOT_H))
        .flex()
        .items_end()
        .gap(px(space::S1));
    for ((ix, key), secs) in keys.iter().enumerate().zip(values.iter()) {
        let height = if *secs > 0.0 {
            ((*secs / max).clamp(0.0, 1.0) * 64.0) as f32 + 6.0
        } else {
            2.0
        };

        let took = human_secs(*secs);

        let label = i18n::stats_point(
            labels_for_row.get(ix).map(String::as_str).unwrap_or(""),
            &took,
        );
        let bar = div()
            .id(ElementId::Name(format!("{id}-{key}").into()))
            .w_full()
            .h(px(height))
            .rounded(px(radius::PILL))
            .bg(if *secs > 0.0 {
                ink.accent
            } else {
                ink.stats[0]
            })
            .role(Role::Label)
            .aria_label(label.clone());
        let bar = if *secs > 0.0 {
            bar.hover(|s| s.bg(ink.accent_fg))
        } else {
            bar
        };
        let bar = bar.when(*secs > 0.0, |bar| bar.h(px(2.0 + (height - 2.0) * grow)));
        let slot = div()
            .id(ElementId::Name(format!("{id}-slot-{key}").into()))
            .test_support()
            .w_full()
            .h(px(PLOT_H))
            .flex()
            .items_end()
            .child(bar);
        let slot = if *secs > 0.0 {
            slot.on_hover(hover_bar(cx, id, (*key).to_owned(), label.clone()))
        } else {
            slot
        };
        plot = plot.child(slot);
    }

    let mut row = div()
        .flex()
        .gap(px(space::S1))
        .text_size(px(fs::META))
        .text_color(ink.faint);
    for label in labels.iter() {
        row = row.child(div().flex_1().min_w_0().text_center().child(label.clone()));
    }

    div()
        .flex()
        .flex_col()
        .gap(px(space::S2))
        .child(plot)
        .child(row)
}

fn lang_card(stats: &StatsSummary, ink: &Ink) -> Div {
    let total: usize = stats.langs.iter().map(|(_, n)| *n).sum();
    let body = if total == 0 {
        div()
            .py(px(space::S5))
            .text_size(px(fs::BODY))
            .text_color(ink.muted)
            .child(t(L::STATS_NO_DATA))
    } else {
        let mut bar = div()
            .w_full()
            .h(px(10.0))
            .flex()
            .overflow_hidden()
            .rounded(px(radius::PILL))
            .bg(ink.raised);
        let mut legend = div().flex().flex_col().gap(px(space::S2));
        for (ix, (lang, count)) in stats.langs.iter().enumerate() {
            let color = language_color(ix, ink);
            bar = bar.child(
                div()
                    .h_full()
                    .flex_grow(*count as f32 / total as f32)
                    .bg(color),
            );
            let name = oneasr_core::lang::source_language_by_id(lang)
                .map(|l| l.label)
                .unwrap_or(lang.as_str());
            legend = legend.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .child(div().size(px(8.0)).rounded(px(2.0)).bg(color))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(fs::BODY))
                            .text_color(ink.fg)
                            .child(name.to_owned()),
                    )
                    .child(
                        div()
                            .text_size(px(fs::META))
                            .text_color(ink.muted)
                            .child(count.to_string()),
                    ),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(px(space::S4))
            .child(bar)
            .child(legend)
    };

    card(ink)
        .flex_1()
        .min_w_0()
        .gap(px(space::S4))
        .child(card_title(
            None,
            t(L::STATS_LANGS),
            t(L::STATS_LANGS_DESC),
            ink,
        ))
        .child(body)
}

fn language_palette_slot(ix: usize) -> Option<usize> {
    match ix {
        0 => Some(4),
        1 => Some(3),
        2 => Some(2),
        3 => Some(1),
        _ => None,
    }
}

fn language_color(ix: usize, ink: &Ink) -> Hsla {
    // stats[0] 是热力图空格子的底色，极浅；第 5 种语言起用可读的次要前景色。
    language_palette_slot(ix).map_or(ink.muted, |slot| ink.stats[slot])
}

fn active_days(stats: &StatsSummary) -> usize {
    stats.per_day.values().filter(|secs| **secs > 0.0).count()
}

fn weekday_buckets(stats: &StatsSummary) -> [f64; 7] {
    let mut buckets = [0.0_f64; 7];
    for (day, secs) in &stats.per_day {
        let Some(monday) = oneasr_core::stats::monday_of(day) else {
            continue;
        };
        for (ix, bucket) in buckets.iter_mut().enumerate() {
            if oneasr_core::stats::shift_days(&monday, ix as i64).as_deref() == Some(day.as_str()) {
                *bucket += secs;
                break;
            }
        }
    }
    buckets
}

fn month_buckets(stats: &StatsSummary, year: i32) -> [f64; 12] {
    let prefix = format!("{year}-");
    let mut buckets = [0.0_f64; 12];
    for (day, secs) in &stats.per_day {
        if !day.starts_with(&prefix) {
            continue;
        }
        let Some(month) = day.get(5..7).and_then(|m| m.parse::<usize>().ok()) else {
            continue;
        };
        if (1..=12).contains(&month) {
            buckets[month - 1] += secs;
        }
    }
    buckets
}

fn year_grid(year: i32, stats: &StatsSummary) -> Vec<Vec<(Option<String>, f64, usize)>> {
    let first = format!("{year}-01-01");
    let last = format!("{year}-12-31");
    let Some(mut day) = oneasr_core::stats::monday_of(&first) else {
        return Vec::new();
    };
    let mut weeks: Vec<Vec<(Option<String>, f64, usize)>> = Vec::new();
    let mut week: Vec<(Option<String>, f64, usize)> = Vec::new();

    loop {
        let in_year = day.as_str() >= first.as_str() && day.as_str() <= last.as_str();
        let minutes = stats.per_day.get(&day).copied().unwrap_or(0.0) / 60.0;
        let tasks = stats.per_day_tasks.get(&day).copied().unwrap_or(0);
        week.push((in_year.then(|| day.clone()), minutes, tasks));

        if week.len() == 7 {
            weeks.push(std::mem::take(&mut week));
        }
        if day.as_str() >= last.as_str() {
            break;
        }
        let Some(next) = oneasr_core::stats::shift_days(&day, 1) else {
            break;
        };
        day = next;
    }
    if !week.is_empty() {
        while week.len() < 7 {
            week.push((None, 0.0, 0));
        }
        weeks.push(week);
    }
    weeks
}

fn heat(minutes: f64, ink: &Ink) -> Hsla {
    match minutes {
        m if m >= 180.0 => ink.stats[4],
        m if m >= 60.0 => ink.stats[3],
        m if m >= 15.0 => ink.stats[2],
        m if m > 0.0 => ink.stats[1],
        _ => ink.stats[0],
    }
}

fn year_of(stats: &StatsSummary) -> i32 {
    stats
        .per_day
        .keys()
        .next_back()
        .and_then(|day| day.get(..4))
        .and_then(|y| y.parse::<i32>().ok())
        .or_else(|| {
            crate::history::today()
                .get(..4)
                .and_then(|y| y.parse::<i32>().ok())
        })
        .unwrap_or(1970)
}

fn short_day(day: &str) -> &str {
    day.get(5..).unwrap_or(day)
}

pub(crate) fn human_secs(secs: f64) -> String {
    human_secs_in(oneasr_core::i18n::ui_lang(), secs)
}

pub(crate) fn human_secs_in(lang: UiLang, secs: f64) -> String {
    let total = secs.max(0.0).round() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    if h > 0 {
        if m == 0 {
            i18n::duration_h_in(lang, h)
        } else {
            i18n::duration_hm_in(lang, h, m)
        }
    } else if m > 0 {
        i18n::duration_m_in(lang, m)
    } else {
        i18n::duration_s_in(lang, total)
    }
}

#[cfg(test)]
mod tests {

    use super::{
        active_days, format_thousands, human_secs_in, language_palette_slot, low_data_note,
        month_buckets, short_day, weekday_buckets, year_of, year_overview,
    };
    use oneasr_core::i18n::UiLang;
    use oneasr_core::stats::StatsSummary;

    #[test]
    fn short_day_trims_year_and_survives_garbage() {
        assert_eq!(short_day("2026-11-07"), "11-07");
        assert_eq!(short_day("2026-11-07T08:00"), "11-07T08:00");

        assert_eq!(short_day("二〇二六-11-07"), "二〇二六-11-07");
    }

    #[test]
    fn weekday_buckets_only_count_each_day_once() {
        let mut stats = StatsSummary::default();
        stats.per_day.insert("2026-11-06".into(), 7.0);
        stats.per_day.insert("2026-11-07".into(), 3.0);
        let buckets = weekday_buckets(&stats);
        let total: f64 = buckets.iter().sum();
        assert!((total - 10.0).abs() < 1e-6, "总时长被重复计了：{total}");
        assert_eq!(active_days(&stats), 2);
    }

    #[test]
    fn active_days_ignores_zero_days() {
        let mut stats = StatsSummary::default();
        stats.per_day.insert("2026-11-06".into(), 7.0);
        stats.per_day.insert("2026-11-07".into(), 0.0);
        stats.per_day_err.insert("2026-11-08".into(), 1);
        assert_eq!(active_days(&stats), 1);
    }

    #[test]
    fn month_buckets_filter_by_year() {
        let mut stats = StatsSummary::default();
        stats.per_day.insert("2025-11-03".into(), 60.0);
        stats.per_day.insert("2026-01-05".into(), 30.0);
        stats.per_day.insert("2026-11-06".into(), 90.0);
        let buckets = month_buckets(&stats, 2026);
        assert_eq!(buckets[0], 30.0);
        assert_eq!(buckets[10], 90.0);
        assert_eq!(buckets.iter().sum::<f64>(), 120.0);
    }

    #[test]
    fn year_overview_counts_streak_and_best_day() {
        let mut stats = StatsSummary::default();
        stats.per_day.insert("2026-11-05".into(), 60.0);
        stats.per_day.insert("2026-11-06".into(), 180.0);
        stats.per_day.insert("2026-11-07".into(), 0.0);
        stats.per_day.insert("2026-11-09".into(), 30.0);
        stats.per_day.insert("2025-11-08".into(), 999.0);
        let overview = year_overview(&stats, 2026);
        assert_eq!(overview.active, 3);
        assert!((overview.total - 270.0).abs() < 1e-6);
        assert_eq!(
            overview.best.as_ref().map(|(d, _)| d.as_str()),
            Some("2026-11-06")
        );
        assert_eq!(overview.streak, 2);
    }

    #[test]
    fn format_thousands_inserts_commas_cleanly() {
        assert_eq!(format_thousands(0), "0");
        assert_eq!(format_thousands(999), "999");
        assert_eq!(format_thousands(1_000), "1,000");
        assert_eq!(format_thousands(8_838), "8,838");
        assert_eq!(format_thousands(123_456_789), "123,456,789");
    }

    #[test]
    fn human_secs_formats_exact_hours_without_zero_minutes() {
        assert_eq!(human_secs_in(UiLang::En, 3600.0), "1h");
        assert_eq!(human_secs_in(UiLang::Zh, 3600.0), "1 小时");
        assert_eq!(human_secs_in(UiLang::En, 7200.0), "2h");
        assert_eq!(human_secs_in(UiLang::En, 3660.0), "1h 1m");
        assert_eq!(human_secs_in(UiLang::En, 1200.0), "20m");
        assert_eq!(human_secs_in(UiLang::En, 45.0), "45s");
    }

    #[test]
    fn low_data_note_only_shows_for_sparse_years() {
        assert!(low_data_note(0).is_some());
        assert!(low_data_note(13).is_some());
        assert!(low_data_note(14).is_none(), "14 天以上不是低数据");
        assert!(low_data_note(200).is_none(), "200 活跃天不能还说只有几天");
    }

    #[test]
    fn year_of_uses_latest_record_or_current_year_without_lying() {
        let mut stats = StatsSummary::default();
        stats.per_day.insert("2025-03-01".into(), 10.0);
        stats.per_day.insert("2025-12-31".into(), 10.0);
        assert_eq!(year_of(&stats), 2025);
        let empty = StatsSummary::default();
        let today = crate::history::today();
        let expected: i32 = today[..4].parse().unwrap();
        assert_eq!(year_of(&empty), expected, "空数据回退当年，不能写死 2026");
    }

    #[test]
    fn extra_language_colors_never_use_the_empty_cell_color() {
        assert_eq!(language_palette_slot(0), Some(4));
        assert_eq!(language_palette_slot(3), Some(1));
        assert_eq!(language_palette_slot(4), None);
        assert_eq!(language_palette_slot(9), None);
    }

    #[test]
    fn zero_counts_have_no_status_color() {
        use super::non_zero_tone;

        let danger: gpui_kit::Hsla = crate::design::tokens::color::NEGATIVE.into();
        assert_eq!(non_zero_tone(0, danger), None);
        assert_eq!(non_zero_tone(1, danger), Some(danger));
    }
}

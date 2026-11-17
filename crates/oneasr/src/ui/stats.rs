//! 统计屏：回答"今年我一共转了多少、省了多少时间、什么时候最常用"。
//!
//! 数据只有一个来源：core 的账本（`stats::load` + `stats::summarize`）。这一屏
//! 不做第二种聚合，也不按当前最大值归一化热度——同一个颜色在任何时候都代表
//! 同一段时长（见 `docs/design/visual.md` §1.5）。
//!
//! 2026-11-11 改版：从"十二项指标铺两行的表格"改成仪表盘——一张 hero 卡、
//! 三张分组指标卡、年度热力图 + 当年摘要、30 天趋势 + 本次会话、三张分布卡。
//! 所有卡片都只用 surface + 1px border，不加阴影、不加彩色图标圆底。
//!
//! 动效按 `docs/design/motion.md` §3.1 与 gpui-kit 官方动画指南：
//! - 模块进场是一次性 `with_animation`（180ms + 最多 80ms 错开，总 ≤ 300ms）；
//! - 图表柱子与热力图在进场时生长/淡入，reduce-motion 直接给终态；
//! - 数字不做滚动计数；悬停只改颜色，不位移。

use gpui_kit::assets::IconName;

use gpui_kit::component::hover_card::HoverCard;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Icon, Sizable};
use gpui_kit::*;
use oneasr_core::stats::StatsSummary;

use crate::app::{OneAsrApp, StatsHover};
use crate::design::motion;
use crate::design::tokens::{fs, radius, space};
use crate::design::{Ink, ink};
use crate::i18n::{self, L, t};
use crate::ui::btn;

/// 顶条左侧：只说**数据范围**，不重复 KPI 里的数字。
pub fn context(app: &OneAsrApp, cx: &App) -> AnyElement {
    let ink = ink(cx);
    let s = &app.stats;
    let text = if s.is_empty() {
        t(L::STATS_EMPTY).to_owned()
    } else {
        i18n::stats_range(s.first_day.as_deref().unwrap_or("—"), active_days(s))
    };
    div()
        .text_size(px(fs::BODY))
        .text_color(ink.muted)
        .child(text)
        .into_any_element()
}

pub fn render(app: &OneAsrApp, window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let stats = &app.stats;

    if stats.is_empty() {
        return empty_state(&ink, cx).into_any_element();
    }

    let width = window.viewport_size().width;
    // 880–1100：三张卡并排会把每张压到 240 以下，改成单列。
    // 1180 默认窗口仍是三列（每张约 330），2×2 指标读得下。
    let compact = width < px(1100.0);
    // 年卡单独一档：并排时热力图只剩 2/3 宽，1500 以下 52 周会挤到 15px 以下。
    let heat_side = width >= px(1500.0);
    let year = year_of(stats);

    let body = div()
        .id("stats-body")
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_y_scrollbar()
        .flex()
        .flex_col()
        .gap(px(space::S5))
        .child(reveal(hero(stats, &ink, compact), "hero", 0))
        .child(reveal(kpi_row(stats, &ink, compact), "kpi", 1))
        .child(reveal(year_card(stats, year, &ink, !heat_side), "year", 2))
        .child(reveal(
            trend_session_row(app, stats, &ink, compact, cx),
            "trend",
            3,
        ))
        .child(reveal(
            distribution_row(stats, year, &ink, compact, app.stats_hover.as_ref(), cx),
            "dist",
            4,
        ));

    body.into_any_element()
}

fn empty_state(ink: &Ink, cx: &mut Context<OneAsrApp>) -> Div {
    div()
        .flex_1()
        .h_full()
        .min_h_0()
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(radius::CARD))
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(space::S2))
                .child(
                    div()
                        .text_size(px(fs::SECTION))
                        .font_weight(FontWeight(600.0))
                        .text_color(ink.fg)
                        .child(t(L::STATS_YEAR_EMPTY)),
                )
                .child(
                    div()
                        .text_size(px(fs::BODY))
                        .text_color(ink.muted)
                        .child(t(L::STATS_YEAR_EMPTY_HINT)),
                )
                .child(
                    btn::secondary("stats-empty-queue")
                        .icon(IconName::ListChecks)
                        .label(t(L::GUIDE_GO_QUEUE))
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.go_screen(crate::ui::Screen::Queue, window, cx);
                        })),
                ),
        )
}

// ── 进场：一次性、错开 20ms、reduce-motion 直接终态 ───────────────

/// 给一个模块套上进场。`ix` 只用来错开，最多 4 步（80ms）。
fn reveal(el: Div, key: &'static str, ix: u32) -> impl IntoElement {
    el.with_animation(
        ElementId::Name(format!("stats-enter-{key}").into()),
        motion::enter_after(motion::DUR_POPOVER, motion::STAGGER_STATS * ix),
        |this, p| this.opacity(p),
    )
}

fn card(ink: &Ink) -> Div {
    div()
        .flex()
        .flex_col()
        .p(px(space::S5))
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
            .text_size(px(fs::SECTION))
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

/// 标题行 + 右上角读数：三张图表共用的头。
///
/// 读数固定在右端而不是跟着柱子跑：柱子挨得近时（近 30 天每根只有十几像素）
/// 贴柱子上的读数会压到邻居。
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

// ── Hero：一屏里唯一的大数字 + 三项速览 ──────────────────────────

fn hero(stats: &StatsSummary, ink: &Ink, compact: bool) -> Div {
    let active = active_days(stats);
    let daily = if active > 0 {
        human_secs(stats.media_sec / active as f64)
    } else {
        "—".to_owned()
    };
    let rate = success_rate(stats);
    let speed = stats
        .avg_speed()
        .map(|x| format!("{x:.1}×"))
        .unwrap_or_else(|| "—".into());

    let summary = div()
        .flex()
        .flex_col()
        .gap(px(space::S2))
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(t(L::STATS_HERO_LABEL)),
        )
        .child(
            div()
                .text_size(px(fs::FIGURE))
                .font_weight(FontWeight(500.0))
                .font_features(crate::design::tabular())
                .text_color(ink.fg)
                .child(human_secs(stats.media_sec)),
        )
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .child(format!("{} · {}", t(L::STATS_DAILY_AVG), daily)),
        );

    let facts = div()
        .flex()
        .items_center()
        .gap(px(space::S5))
        .child(quick_fact(
            t(L::STATS_TASKS),
            &stats.tasks_total().to_string(),
            ink,
        ))
        .child(vdivider(ink))
        .child(quick_fact(t(L::STATS_SUCCESS), &rate, ink))
        .child(vdivider(ink))
        .child(quick_fact(t(L::STATS_SPEED), &speed, ink));

    let content = if compact {
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(space::S4))
            .child(summary)
            .child(facts)
    } else {
        div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(space::S5))
            .child(summary)
            .child(facts)
    };

    card(ink).w_full().child(content)
}

fn quick_fact(label: &'static str, value: &str, ink: &Ink) -> Div {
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
                .text_size(px(fs::SECTION))
                .font_weight(FontWeight(500.0))
                .font_features(crate::design::tabular())
                .text_color(ink.fg)
                .child(value.to_owned()),
        )
}

fn vdivider(ink: &Ink) -> Div {
    div().w(px(1.0)).h(px(32.0)).bg(ink.border)
}

// ── 三张分组指标卡：任务 / 产出 / 效率 ──────────────────────────

struct Metric {
    label: &'static str,
    value: String,
    tone: Option<Hsla>,
}

/// 只有非零计数才染色：0 个成功 / 0 个失败是事实，不是状态。
fn non_zero_tone(count: usize, color: Hsla) -> Option<Hsla> {
    (count > 0).then_some(color)
}

fn kpi_row(stats: &StatsSummary, ink: &Ink, compact: bool) -> Div {
    let rate = success_rate(stats);
    let speed = stats
        .avg_speed()
        .map(|x| format!("{x:.1}×"))
        .unwrap_or_else(|| "—".into());
    let fastest = stats
        .fastest_speed
        .map(|x| format!("{x:.1}×"))
        .unwrap_or_else(|| "—".into());
    let saved = stats
        .saved_sec()
        .map(human_secs)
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
                tone: Some(ink.success),
            },
        ],
        ink,
        compact,
    );
    let output = metric_card(
        IconName::FileText,
        t(L::STATS_OUTPUT),
        vec![
            Metric {
                label: t(L::STATS_PROCESS_TIME),
                value: human_secs(stats.process_ms as f64 / 1000.0),
                tone: None,
            },
            Metric {
                label: t(L::STATS_SAVED),
                value: saved,
                tone: Some(ink.accent),
            },
            Metric {
                label: t(L::STATS_CUES),
                value: stats.cues.to_string(),
                tone: None,
            },
            Metric {
                label: t(L::STATS_TRANSCRIPT_TASKS),
                value: stats.transcript_tasks.to_string(),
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
                label: t(L::STATS_SPEED),
                value: speed,
                tone: Some(ink.accent),
            },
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
            .gap(px(space::S4))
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

    // 窄窗口：标题在左、四项在一行——三段卡竖着堆时每张都占半屏高，
    // 一屏连两张都看不全，数字还散在整宽的两端。
    if compact {
        let mut row = div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_end()
            .gap(px(space::S4));
        for metric in &metrics {
            row = row.child(metric_cell(metric, ink));
        }
        return card(ink).w_full().gap(px(space::S4)).child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S5))
                .child(div().min_w(px(96.0)).child(heading))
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
                .font_weight(FontWeight(500.0))
                .font_features(crate::design::tabular())
                .text_color(metric.tone.unwrap_or(ink.fg))
                .child(metric.value.clone()),
        )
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

// ── 年度热力矩阵 + 当年摘要 ──────────────────────────────────────

fn year_card(stats: &StatsSummary, year: i32, ink: &Ink, stacked: bool) -> Div {
    let overview = year_overview(stats, year);
    let heat = year_heatmap(year, stats, ink);

    let body = if stacked {
        // 窄窗口把摘要放到热力图下面：并排时热力图只剩 2/3 宽，52 周挤成
        // 11px 的小方格，一眼看不出哪天有量。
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
            .items_start()
            .gap(px(space::S6))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .max_w(px(1200.0))
                    .flex_grow(2.0)
                    .child(heat),
            )
            .child(summary)
    };

    card(ink)
        .w_full()
        .gap(px(space::S4))
        .child(card_title(
            Some(IconName::CalendarDays),
            &i18n::stats_year(year),
            t(L::STATS_HEATMAP_TITLE),
            ink,
        ))
        .child(body)
}

fn year_summary(overview: &YearOverview, ink: &Ink) -> Div {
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
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(t(L::STATS_YEAR_TOTAL)),
        )
        .child(
            div()
                .text_size(px(fs::FIGURE))
                .font_weight(FontWeight(500.0))
                .font_features(crate::design::tabular())
                .text_color(ink.fg)
                .child(human_secs(overview.total)),
        )
        .child(facts)
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(i18n::stats_low_data(overview.active)),
        )
}

/// 窄窗口的年度摘要：热力图下面一条，标签在上、数字在下。
///
/// 宽版那套「标签靠左、数字靠右」在整卡宽度下会把数字甩到七八百像素之外，
/// 一眼对不上号。
fn year_summary_stacked(overview: &YearOverview, ink: &Ink) -> Div {
    let best = overview
        .best
        .as_ref()
        .map(|(day, secs)| i18n::stats_best_day(short_day(day), &human_secs(*secs)))
        .unwrap_or_else(|| "—".to_owned());

    div()
        .w_full()
        .flex()
        .items_end()
        .gap(px(space::S6))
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
                        .text_size(px(fs::FIGURE))
                        .font_weight(FontWeight(500.0))
                        .font_features(crate::design::tabular())
                        .text_color(ink.fg)
                        .child(human_secs(overview.total)),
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
        .child(
            div()
                .flex_1()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(i18n::stats_low_data(overview.active)),
        )
}

fn fact_cell(label: &'static str, value: &str, ink: &Ink) -> Div {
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
                .text_size(px(fs::BODY))
                .font_weight(FontWeight(500.0))
                .font_features(crate::design::tabular())
                .text_color(ink.fg)
                .child(value.to_owned()),
        )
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

fn year_heatmap(year: i32, stats: &StatsSummary, ink: &Ink) -> Div {
    let grid = year_grid(year, stats);

    // 月份刻度按“该月第一周”落位，而不是 12 个等距标签：
    // 等距标签在非 1 月起始的年份会和格子错开一格以上。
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

    let mut ticks = div().flex().flex_col().justify_between().mr(px(space::S2));
    for ix in 0..7 {
        ticks = ticks.child(
            div()
                .w(px(20.0))
                .flex()
                .items_center()
                .text_size(px(fs::META))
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
                heat(*minutes)
            };
            let label = match (day, tasks) {
                (Some(day), n) if *n > 0 => i18n::stats_day(day, *n, &human_secs(minutes * 60.0)),
                (Some(day), _) => i18n::stats_day_empty(day),
                (None, _) => t(L::STATS_NOT_THIS_YEAR).to_owned(),
            };
            col = col.child(
                HoverCard::new(ElementId::Name(format!("heat-hover-{cell_key}").into()))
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
                    .child(
                        div()
                            .text_size(px(fs::META))
                            .text_color(ink.fg)
                            .child(label.clone()),
                    ),
            );
        }
        cells = cells.child(col);
    }
    // 一次性淡入：热力格有 365 个，不逐格错开，避免一次排太多帧。
    let cells = cells.with_animation(
        ElementId::Name("stats-heatmap".into()),
        motion::enter(motion::DUR_LAYER),
        |this, p| this.opacity(p),
    );

    let mut legend = div()
        .flex()
        .items_center()
        .gap(px(space::S1))
        .text_size(px(fs::META))
        .text_color(ink.faint)
        .child(t(L::STATS_LESS));
    for minutes in [0.0, 15.0, 60.0, 180.0, 400.0] {
        legend = legend.child(div().size(px(10.0)).rounded(px(2.0)).bg(heat(minutes)));
    }
    legend = legend.child(t(L::STATS_MORE));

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
        .child(div().pt(px(space::S2)).flex().items_center().child(legend))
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

// ── 近 30 天趋势 + 本次会话 ─────────────────────────────────────

fn trend_session_row(
    app: &OneAsrApp,
    stats: &StatsSummary,
    ink: &Ink,
    compact: bool,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let trend = trend_card(stats, ink, app.stats_hover.as_ref(), cx);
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
            // 两张卡都撑满这一行：右边「本次会话」内容少，不撑高就会在下方留出
            // 一个缺口，下一行的起点也跟着参差。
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
        // 柱子高度一次成型，只对整张图做一次淡入；逐帧改高度会触发布局重排，
        // 而且 reduce-motion 下没有任何额外收益。
        let plot = plot.child(trend_bars(&days, ink, cx).with_animation(
            ElementId::Name("stats-trend-bars".into()),
            motion::enter(motion::DUR_LAYER),
            |this, p| this.opacity(p),
        ));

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

fn trend_bars(days: &[(String, f64)], ink: &Ink, cx: &mut Context<OneAsrApp>) -> Div {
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
        // 这里没有单独的 per_day_tasks，柱子的无障碍名只报时长与日期。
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
                crate::design::tokens::color::STATS_0.into()
            });
        let bar = if *secs > 0.0 {
            bar.hover(|s| s.bg(ink.accent_fg))
        } else {
            bar
        };
        // 槽位占满绘图区高度：柱子可能只有 2px 高，不这样鼠标根本放不上去。
        let slot = div()
            .id(ElementId::Name(format!("trend-slot-{day}").into()))
            .w_full()
            .h(px(PLOT_H))
            .flex()
            .items_end()
            .child(bar);
        // 空格子不挂悬停：读数只会是「0 秒」，纯噪音。
        let slot = if *secs > 0.0 {
            slot.on_hover(hover_bar(cx, "trend", label))
        } else {
            slot
        };
        bars = bars.child(slot);
    }
    bars
}

/// 卡片右上角的读数：没在悬停时显示 `hint`，悬停时换成那一根柱子的值。
///
/// 位置固定在标题行右端：三张图共用一处，读数不会跟相邻的柱子打架。
fn chart_readout(hover: Option<&str>, hint: &'static str, ink: &Ink) -> Div {
    div()
        .whitespace_nowrap()
        .text_size(px(fs::META))
        .font_features(crate::design::tabular())
        .text_color(if hover.is_some() { ink.fg } else { ink.faint })
        .child(hover.unwrap_or(hint).to_owned())
}

/// 这张图要显示的读数：别的图上的悬停不显示。
fn hover_text<'a>(hover: Option<&'a StatsHover>, chart: &str) -> Option<&'a str> {
    hover.filter(|h| h.chart == chart).map(|h| h.text.as_str())
}

/// 柱子悬停 → 把「哪张图、读什么」写进 `stats_hover`。
fn hover_bar(
    cx: &mut Context<OneAsrApp>,
    chart: &'static str,
    text: String,
) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
    cx.listener(move |this, hovered: &bool, _window, cx| {
        if *hovered {
            this.stats_hover = Some(StatsHover {
                chart,
                text: text.clone(),
            });
        } else if this
            .stats_hover
            .as_ref()
            .is_some_and(|h| h.chart == chart && h.text == text)
        {
            this.stats_hover = None;
        } else {
            return;
        }
        cx.notify();
    })
}

fn trend_days(stats: &StatsSummary) -> Vec<(String, f64)> {
    // 窗口跟着账本走：最后一条记录所在日往前 29 天，不用系统时间造空格子。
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
    let body = if app.recent.is_empty() {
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
                    .label(t(L::GUIDE_GO_QUEUE))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.go_screen(crate::ui::Screen::Queue, window, cx);
                    })),
            )
    } else {
        let mut list = div().flex().flex_col();
        for item in &app.recent {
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
                            .text_size(px(fs::BODY))
                            .text_color(ink.fg)
                            .child(item.name.clone()),
                    )
                    .child(
                        div()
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
                            .w(px(72.0))
                            .flex()
                            .justify_end()
                            .text_size(px(fs::META))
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

// ── 三列分布：按月 / 按星期 / 按语言 ────────────────────────────

fn distribution_row(
    stats: &StatsSummary,
    year: i32,
    ink: &Ink,
    compact: bool,
    hover: Option<&StatsHover>,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let month = month_card(stats, year, ink, hover, cx);
    let weekday = weekday_card(stats, ink, hover, cx);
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

fn month_card(
    stats: &StatsSummary,
    year: i32,
    ink: &Ink,
    hover: Option<&StatsHover>,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let values = month_buckets(stats, year);
    let max = values.iter().copied().fold(0.0_f64, f64::max).max(1.0);
    let labels = (1..=12).map(|m| m.to_string()).collect::<Vec<_>>();

    card(ink)
        .flex_1()
        .min_w_0()
        .gap(px(space::S4))
        .child(card_header(
            None,
            t(L::STATS_BY_MONTH),
            t(L::STATS_BY_MONTH_DESC),
            hover_text(hover, "stats-month"),
            ink,
        ))
        .child(column_chart(
            "stats-month",
            labels,
            (1..=12).map(i18n::stats_month_tick).collect(),
            values.to_vec(),
            max,
            ink,
            cx,
        ))
}

fn weekday_card(
    stats: &StatsSummary,
    ink: &Ink,
    hover: Option<&StatsHover>,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let values = weekday_buckets(stats);
    let max = values.iter().copied().fold(0.0_f64, f64::max).max(1.0);
    let labels: Vec<String> = (0..7).map(i18n::stats_weekday).map(str::to_owned).collect();
    card(ink)
        .flex_1()
        .min_w_0()
        .gap(px(space::S4))
        .child(card_header(
            None,
            t(L::STATS_BY_WEEKDAY),
            t(L::STATS_BY_WEEKDAY_DESC),
            hover_text(hover, "stats-weekday"),
            ink,
        ))
        .child(column_chart(
            "stats-weekday",
            labels.clone(),
            labels,
            values.to_vec(),
            max,
            ink,
            cx,
        ))
}

fn column_chart(
    id: &'static str,
    labels: Vec<String>,
    hover_labels: Vec<String>,
    values: Vec<f64>,
    max: f64,
    ink: &Ink,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let labels_for_row = hover_labels.clone();
    const PLOT_H: f32 = 72.0;
    let mut plot = div()
        .relative()
        .h(px(PLOT_H))
        .flex()
        .items_end()
        .gap(px(space::S1));
    for (ix, secs) in values.iter().enumerate() {
        let height = if *secs > 0.0 {
            ((*secs / max).clamp(0.0, 1.0) * 64.0) as f32 + 6.0
        } else {
            2.0
        };
        // 读数只报时长：是哪个桶，坐标轴上已经写着（1..12 / 周一..周日）。
        let took = human_secs(*secs);
        // 无障碍名仍带桶名：读屏时听不到坐标轴。
        let label = i18n::stats_point(
            labels_for_row.get(ix).map(String::as_str).unwrap_or(""),
            &took,
        );
        let bar = div()
            .id(ElementId::Name(format!("{id}-{ix}").into()))
            .w_full()
            .h(px(height))
            .rounded(px(radius::PILL))
            .bg(if *secs > 0.0 {
                ink.accent
            } else {
                crate::design::tokens::color::STATS_0.into()
            })
            .role(Role::Label)
            .aria_label(label.clone());
        let bar = if *secs > 0.0 {
            bar.hover(|s| s.bg(ink.accent_fg))
        } else {
            bar
        };
        let slot = div()
            .id(ElementId::Name(format!("{id}-slot-{ix}").into()))
            .w_full()
            .h(px(PLOT_H))
            .flex()
            .items_end()
            .child(bar);
        let slot = if *secs > 0.0 {
            slot.on_hover(hover_bar(cx, id, took))
        } else {
            slot
        };
        plot = plot.child(slot);
    }
    let plot = plot.with_animation(
        ElementId::Name(format!("{id}-bars").into()),
        motion::enter(motion::DUR_LAYER),
        |this, p| this.opacity(p),
    );

    let mut row = div()
        .flex()
        .gap(px(space::S1))
        .text_size(px(fs::META))
        .text_color(ink.faint);
    for label in labels {
        row = row.child(div().flex_1().min_w_0().text_center().child(label));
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
            let color = language_color(ix);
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

fn language_color(ix: usize) -> Hsla {
    use crate::design::tokens::color;
    match ix {
        0 => color::STATS_4.into(),
        1 => color::STATS_3.into(),
        2 => color::STATS_2.into(),
        3 => color::STATS_1.into(),
        _ => color::ACCENT_TRACK.into(),
    }
}

// ── 纯函数 ──────────────────────────────────────────────────────

/// 有媒体时长的天数（失败但没有产出的那天不算"活跃"，per_day 里本来就是 0）。
fn active_days(stats: &StatsSummary) -> usize {
    stats.per_day.values().filter(|secs| **secs > 0.0).count()
}

/// 一周七天的处理时长（0 = 周一）。用 core 的日历函数，不在 UI 里再写一份日期规则。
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

/// 某一年的 12 个月处理时长（0 = 1 月）。跨年账本按年份过滤，别让 2025-11
/// 和 2026-11 挤进同一个“11 月”柱子。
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

/// 今年的年度格子：外层按周，内层周一到周日。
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

/// 热力四档 + 空档。阈值是绝对的：15 分钟 / 1 小时 / 3 小时。
/// 用主题强调色（青绿）派生，而不是黑白灰——数据填充是品牌色该出现的地方。
fn heat(minutes: f64) -> Hsla {
    use crate::design::tokens::color;
    match minutes {
        m if m >= 180.0 => color::STATS_4.into(),
        m if m >= 60.0 => color::STATS_3.into(),
        m if m >= 15.0 => color::STATS_2.into(),
        // 有记录但不足 15 分钟也要给颜色，否则"有记录"和"没记录"看起来一样。
        m if m > 0.0 => color::STATS_1.into(),
        // 窗口内零记录必须能看出是一个格子（visual.md §1.5）。
        _ => color::STATS_0.into(),
    }
}

/// 年度窗口的年份：账本里最近的一天所属的年。
fn year_of(stats: &StatsSummary) -> i32 {
    stats
        .per_day
        .keys()
        .next_back()
        .and_then(|day| day.get(..4))
        .and_then(|y| y.parse::<i32>().ok())
        .unwrap_or(2026)
}

/// `2026-11-07` → `11-07`：年份在卡片标题上，读数只报月-日。
///
/// 非 ASCII 的日键在 5 字节处不是字符边界时 `get` 返回 None，原样退回而不是
/// panic（历史里的日期键来自文件名，什么都可能有）。
fn short_day(day: &str) -> &str {
    day.get(5..).unwrap_or(day)
}

fn human_secs(secs: f64) -> String {
    let total = secs.max(0.0).round() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    if h > 0 {
        i18n::duration_hm(h, m)
    } else if m > 0 {
        i18n::duration_m(m)
    } else {
        i18n::duration_s(total)
    }
}

#[cfg(test)]
mod tests {
    // 显式导入：glob 会把 gpui 的一堆泛型/宏带进测试模块，#[test] 展开会撞递归上限。
    use super::{active_days, month_buckets, short_day, weekday_buckets, year_overview};
    use oneasr_core::stats::StatsSummary;

    /// 柱子读数只报月-日；畸形 / 非 ASCII 日键原样返回，不能 panic。
    #[test]
    fn short_day_trims_year_and_survives_garbage() {
        assert_eq!(short_day("2026-11-07"), "11-07");
        assert_eq!(short_day("2026-11-07T08:00"), "11-07T08:00");
        // 5 字节不是字符边界时 get 返回 None，退回原串。
        assert_eq!(short_day("二〇二六-11-07"), "二〇二六-11-07");
    }

    /// 星期桶不能把同一天算进两天，也不能把 0 秒的那天算成"活跃"。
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

    /// 失败 / 零时长的那天不算活跃：热力图不给它上色，日均也不能把它算进分母。
    #[test]
    fn active_days_ignores_zero_days() {
        let mut stats = StatsSummary::default();
        stats.per_day.insert("2026-11-06".into(), 7.0);
        stats.per_day.insert("2026-11-07".into(), 0.0);
        stats.per_day_err.insert("2026-11-08".into(), 1);
        assert_eq!(active_days(&stats), 1);
    }

    /// 12 个月柱按年份过滤：2025 年和 2026 年的同一个月不能相加。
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

    /// 当年摘要：活跃天数、总时长、最忙一天、最长连续都要对。
    /// 断骨验证：把 11-07 的 0 改成 10 秒，最长连续应变成 3。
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

    /// 0 个失败不该用危险色；1 个失败才该点亮。
    /// 断骨：把 `non_zero_tone` 改成恒 `Some`，第一条断言变红。
    #[test]
    fn zero_counts_have_no_status_color() {
        use super::non_zero_tone;

        let danger: gpui_kit::Hsla = crate::design::tokens::color::NEGATIVE.into();
        assert_eq!(non_zero_tone(0, danger), None);
        assert_eq!(non_zero_tone(1, danger), Some(danger));
    }
}

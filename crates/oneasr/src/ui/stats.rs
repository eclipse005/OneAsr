//! 统计屏：回答"今年我一共转了多少、省了多少时间、什么时候最常用"。
//!
//! 数据只有一个来源：core 的账本（`stats::load` + `stats::summarize`）。这一屏
//! 不做第二种聚合，也不按当前最大值归一化热度——同一个颜色在任何时候都代表
//! 同一段时长（见 `docs/design/visual.md` §1.4）。
//!
//! 2.0.1：把原来六格 KPI 扩到十二项真实指标，补按星期分布与本次会话，
//! 并去掉"每个块一个圆角托盘"——统一成标题 + 1px 分隔线的列表语言。

use std::collections::BTreeMap;

use gpui_kit::component::Sizable;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::hover_card::HoverCard;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::*;
use oneasr_core::stats::StatsSummary;

use crate::app::OneAsrApp;
use crate::design::ink;
use crate::design::tokens::{fs, space};
use crate::i18n::{self, L, t};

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

pub fn render(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let stats = &app.stats;

    if stats.is_empty() {
        return div()
            .flex_1()
            .h_full()
            .min_h_0()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(ink.raised)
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
                    ),
            )
            .into_any_element();
    }

    div()
        .id("stats-body")
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_y_scrollbar()
        .flex()
        .flex_col()
        .gap(px(space::S5))
        .child(hero(stats, &ink))
        .child(kpi_grid(stats, &ink))
        .child(year_section(stats, &ink, app.stats_year_open, cx))
        .child(trend_recent_row(app, stats, &ink))
        .child(distribution_row(stats, &ink))
        .into_any_element()
}

// ── Hero：一屏里唯一的大数字 ────────────────────────────────────

fn hero(stats: &StatsSummary, ink: &crate::design::Ink) -> Div {
    let active = active_days(stats);
    let daily = if active > 0 {
        human_secs(stats.media_sec / active as f64)
    } else {
        "—".to_owned()
    };
    div()
        .w_full()
        .pb(px(space::S4))
        .border_b_1()
        .border_color(ink.border)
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
            div().flex().items_baseline().gap(px(space::S3)).child(
                div()
                    .text_size(px(fs::FIGURE))
                    .font_weight(FontWeight(500.0))
                    .text_color(ink.fg)
                    .child(human_secs(stats.media_sec)),
            ),
        )
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(format!("{} · {}", t(L::STATS_DAILY_AVG), daily)),
        )
}

// ── 十二项指标：1px 网格，不是十二张卡 ───────────────────────────

fn kpi_grid(stats: &StatsSummary, ink: &crate::design::Ink) -> Div {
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
    let rate = if stats.tasks_total() > 0 {
        format!(
            "{:.0}%",
            stats.tasks_ok as f64 * 100.0 / stats.tasks_total() as f64
        )
    } else {
        "—".into()
    };

    let items: Vec<(&'static str, String)> = vec![
        (
            t(L::STATS_PROCESS_TIME),
            human_secs(stats.process_ms as f64 / 1000.0),
        ),
        (t(L::STATS_TASKS), stats.tasks_total().to_string()),
        (t(L::STATS_OK), stats.tasks_ok.to_string()),
        (t(L::STATS_FAILED), stats.tasks_err.to_string()),
        (t(L::STATS_SUCCESS), rate),
        (t(L::STATS_SPEED), speed),
        (t(L::STATS_SAVED), saved),
        (t(L::STATS_CUES), stats.cues.to_string()),
        (
            t(L::STATS_TRANSCRIPT_TASKS),
            stats.transcript_tasks.to_string(),
        ),
        (t(L::STATS_LONGEST), longest),
        (t(L::STATS_FASTEST), fastest),
    ];

    let mut grid = div().w_full().flex().flex_col().gap(px(space::S5));
    for chunk in items.chunks(6) {
        let mut row = div().w_full().flex().gap(px(space::S4));
        for (label, value) in chunk.iter() {
            row = row.child(kpi_cell(label, value, ink));
        }
        grid = grid.child(row);
    }
    grid
}

fn vdivider(ink: &crate::design::Ink) -> Div {
    div().w(px(1.0)).self_stretch().bg(ink.border)
}

fn kpi_cell(label: &'static str, value: &str, ink: &crate::design::Ink) -> Div {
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
                .child(label),
        )
        .child(
            div()
                .text_size(px(fs::SECTION))
                .font_weight(FontWeight(500.0))
                .text_color(ink.fg)
                .child(value.to_owned()),
        )
}

// ── 年度热力矩阵：月份 / 星期刻度 + 绝对色阶 ─────────────────────

fn year_section(
    stats: &StatsSummary,
    ink: &crate::design::Ink,
    open: bool,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let year = year_of(stats);
    let active = active_days(stats);
    // 低数据时先不铺 365 个空格子：一块灰毯只会让人以为界面坏了。
    if active < 7 && !open {
        return section(
            &i18n::stats_year(year),
            t(L::STATS_HEATMAP_TITLE),
            div()
                .pt(px(space::S3))
                .border_t_1()
                .border_color(ink.border)
                .flex()
                .items_center()
                .gap(px(space::S3))
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .child(i18n::stats_low_data(active)),
                )
                .child(
                    Button::new("stats-show-year")
                        .ghost()
                        .small()
                        .label(t(L::STATS_SHOW_YEAR))
                        .on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_stats_year(cx)),
                        ),
                ),
            ink,
        );
    }
    let grid = year_grid(year, stats);

    // 格子按可用宽度均分（53 列占满整行，右侧不再空一大块），
    // 月份刻度也铺满同一宽度。
    let mut month_row = div().w_full().pl(px(28.0)).flex().justify_between();
    for month in 1..=12 {
        month_row = month_row.child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(i18n::stats_month_tick(month)),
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
                    // 契约 #69：悬停某天给出当天明细（不是只有无障碍名）。
                    // 触碰反馈：格子放大占满列宽，悬停时底色提亮一档。
                    .trigger(
                        div()
                            .id(ElementId::Name(format!("heat-{cell_key}").into()))
                            .role(Role::Label)
                            .aria_label(label.clone())
                            .w_full()
                            .aspect_square()
                            .rounded(px(2.0))
                            // 悬停不改数据色：一只 accent 细环就够“被碰到”了，
                            // 把空格子填成深青会被误读成“这天任务很多”。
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

    section(
        &i18n::stats_year(year),
        t(L::STATS_HEATMAP_TITLE),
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
            .child(
                div()
                    .pt(px(space::S2))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(legend)
                    .child(if active < 7 {
                        Button::new("stats-hide-year")
                            .ghost()
                            .small()
                            .label(t(L::STATS_HIDE_YEAR))
                            .on_click(
                                cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.toggle_stats_year(cx)
                                }),
                            )
                            .into_any_element()
                    } else {
                        div().into_any_element()
                    }),
            ),
        ink,
    )
}

// ── 近 30 天趋势：绝对量级，不按窗口最大值归一 ──────────────────

fn trend_section(stats: &StatsSummary, ink: &crate::design::Ink) -> Div {
    // 窗口跟着账本走：最后一条记录所在日往前 29 天，不用系统时间造空格子。
    let mut days: Vec<(String, f64)> = Vec::new();
    if let Some(last) = stats.per_day.keys().next_back().cloned() {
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
        for day in buf {
            let secs = stats.per_day.get(&day).copied().unwrap_or(0.0);
            days.push((day, secs));
        }
    }

    // 1 小时 = 满格。和年度热力图同一条规矩：同一根柱子的高度在任何时候
    // 都代表同一段时长，学得会、也不会被某一天的峰值带偏。
    const FULL_SECS: f64 = 3600.0;
    let mut bars = div().w_full().h(px(96.0)).flex().items_end().gap(px(2.0));
    for (day, secs) in &days {
        // 有记录的日子至少给 8px：数据少时（例如只有一条 7 秒录音）也得看得见
        // "哪天跑过"，否则绝对量级会把柱子压成一条看不见的线。
        let height = if *secs > 0.0 {
            (((secs / FULL_SECS).clamp(0.0, 1.0) * 84.0) as f32 + 8.0).min(96.0)
        } else {
            2.0
        };
        let label = i18n::stats_day(
            day,
            stats.per_day_tasks.get(day).copied().unwrap_or(0),
            &human_secs(*secs),
        );
        // 柱子直接作为 flex 子项：包一层 HoverCard 会把宽度量成 0，
        // 整张趋势图变成空白。明细靠 aria label，热力格那边已有悬停卡。
        bars = bars.child(
            div()
                .id(ElementId::Name(format!("trend-{day}").into()))
                .role(Role::Label)
                .aria_label(label)
                .flex_1()
                .h(px(height))
                .rounded(px(2.0))
                .bg(if *secs > 0.0 {
                    ink.accent
                } else {
                    crate::design::tokens::color::STATS_0.into()
                }),
        );
    }

    section(
        t(L::STATS_TREND),
        t(L::STATS_TREND_DESC),
        div()
            .flex()
            .flex_col()
            .gap(px(space::S2))
            .child(bars)
            .child(
                div()
                    .flex()
                    .justify_between()
                    .text_size(px(fs::META))
                    .text_color(ink.faint)
                    .child(days.first().map(|(d, _)| d.clone()).unwrap_or_default())
                    .child(t(L::STATS_TREND_FULL))
                    .child(days.last().map(|(d, _)| d.clone()).unwrap_or_default()),
            ),
        ink,
    )
}

// ── 三列分布：按月 / 按星期 / 按语言 ────────────────────────────

/// 近 30 天趋势（2/3）+ 本次会话（1/3）：稀疏数据下趋势不必独占整行，
/// 右边这一列正好回答“刚刚跑的是什么”。
fn trend_recent_row(app: &OneAsrApp, stats: &StatsSummary, ink: &crate::design::Ink) -> Div {
    div()
        .w_full()
        .flex()
        .items_stretch()
        .gap(px(space::S6))
        .child(div().flex_1().min_w_0().child(trend_section(stats, ink)))
        .child(
            div()
                .w(px(300.0))
                .flex_shrink_0()
                .child(recent_section(app, ink)),
        )
}

fn distribution_row(stats: &StatsSummary, ink: &crate::design::Ink) -> Div {
    div()
        .w_full()
        .flex()
        .items_stretch()
        .child(section(
            t(L::STATS_BY_MONTH),
            t(L::STATS_BY_MONTH_DESC),
            month_list(stats, ink),
            ink,
        ))
        .child(vdivider(ink))
        .child(section(
            t(L::STATS_BY_WEEKDAY),
            t(L::STATS_BY_WEEKDAY_DESC),
            weekday_list(stats, ink),
            ink,
        ))
        .child(vdivider(ink))
        .child(section(
            t(L::STATS_LANGS),
            t(L::STATS_LANGS_DESC),
            lang_list(stats, ink),
            ink,
        ))
}

fn month_list(stats: &StatsSummary, ink: &crate::design::Ink) -> Div {
    let mut months: BTreeMap<String, f64> = BTreeMap::new();
    for (day, secs) in &stats.per_day {
        if let Some(month) = day.get(..7) {
            *months.entry(month.to_owned()).or_default() += secs;
        }
    }
    let rows: Vec<(String, f64)> = months.into_iter().collect();
    let max = rows.iter().map(|(_, s)| *s).fold(0.0_f64, f64::max);

    let mut list = div().flex().flex_col().gap(px(space::S2));
    for (month, secs) in &rows {
        let pct = if max > 0.0 { (*secs / max) as f32 } else { 0.0 };
        let label = month.get(5..).unwrap_or(month).to_owned();
        list = list.child(bar_row(
            &i18n::stats_month(&label),
            pct,
            &human_secs(*secs),
            ink,
        ));
    }
    list
}

fn weekday_list(stats: &StatsSummary, ink: &crate::design::Ink) -> Div {
    let buckets = weekday_buckets(stats);
    let max = buckets.iter().copied().fold(0.0_f64, f64::max);
    let mut list = div().flex().flex_col().gap(px(space::S2));
    for (ix, secs) in buckets.iter().enumerate() {
        let pct = if max > 0.0 { (*secs / max) as f32 } else { 0.0 };
        list = list.child(bar_row(
            i18n::stats_weekday(ix),
            pct,
            &human_secs(*secs),
            ink,
        ));
    }
    list
}

fn lang_list(stats: &StatsSummary, ink: &crate::design::Ink) -> Div {
    let max = stats
        .langs
        .iter()
        .map(|(_, n)| *n)
        .max()
        .unwrap_or(0)
        .max(1);
    let mut list = div().flex().flex_col().gap(px(space::S2));
    for (lang, count) in &stats.langs {
        let name = oneasr_core::lang::source_language_by_id(lang)
            .map(|l| l.label)
            .unwrap_or(lang.as_str());
        list = list.child(bar_row(
            name,
            *count as f32 / max as f32,
            &count.to_string(),
            ink,
        ));
    }
    list
}

fn bar_row(label: &str, pct: f32, value: &str, ink: &crate::design::Ink) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .child(
            div()
                .w(px(48.0))
                .flex_shrink_0()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                // 「11 月」这类两字标签不许折成两行。
                .whitespace_nowrap()
                .child(label.to_owned()),
        )
        .child(bar(pct, ink))
        .child(
            div()
                .w(px(64.0))
                .flex_shrink_0()
                .flex()
                .justify_end()
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .child(value.to_owned()),
        )
}

// ── 本次会话 ──────────────────────────────────────────────────

fn recent_section(app: &OneAsrApp, ink: &crate::design::Ink) -> Div {
    let mut list = div().flex().flex_col();
    if app.recent.is_empty() {
        list = list.child(
            div()
                .py(px(space::S2))
                .text_size(px(fs::BODY))
                .text_color(ink.muted)
                .child(t(L::STATS_RECENT_EMPTY)),
        );
    } else {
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
    }
    section(t(L::STATS_RECENT), t(L::STATS_RECENT_DESC), list, ink)
}

/// 统一的"一节"：标题 + 副标题 + 1px 分隔线 + 内容，不套圆角卡片。
fn section(
    title: &str,
    hint: &'static str,
    body: impl IntoElement,
    ink: &crate::design::Ink,
) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(space::S3))
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(space::S2))
                .pb(px(space::S2))
                .border_b_1()
                .border_color(ink.border)
                .child(
                    div()
                        .text_size(px(fs::SECTION))
                        .font_weight(FontWeight(500.0))
                        .text_color(ink.fg)
                        .child(title.to_owned()),
                )
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.faint)
                        .child(hint),
                ),
        )
        .child(body)
}

// ── 纯函数 ──────────────────────────────────────────────────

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
        // 窗口内零记录必须能看出是一个格子（visual.md §1.4）。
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

/// 一条按比例的横条：左边填充、右边轨道，宽度用 flex_grow 分配。
///
/// 不用 `relative(pct)`：在 flex 容器里它的解析基准可能是尚未确定的宽度，
/// 实测填充只画出几个像素。填充用强调色，与热力图同族。
fn bar(pct: f32, ink: &crate::design::Ink) -> Div {
    let pct = pct.clamp(0.0, 1.0);
    div()
        .flex_1()
        .min_w_0()
        .h(px(6.0))
        .flex()
        .overflow_hidden()
        .rounded(px(3.0))
        .bg(ink.raised)
        .child(div().h_full().flex_grow(pct).bg(ink.accent))
        .child(div().h_full().flex_grow(1.0 - pct))
}

#[cfg(test)]
mod tests {
    // 显式导入：glob 会把 gpui 的一堆泛型/宏带进测试模块，#[test] 展开会撞递归上限。
    use super::{active_days, weekday_buckets};
    use oneasr_core::stats::StatsSummary;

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
}

//! 统计屏：回答了"今年我一共转了多少、省了多少时间"。
//!
//! 数据只有一个来源：core 的账本（`stats::load` + `stats::summarize`）。这一屏
//! 不做第二种聚合，也不按当前最大值归一化热度——同一个颜色在任何时候都代表
//! 同一段时长（见 `docs/design/visual.md` §1.4）。

use std::collections::BTreeMap;

use gpui_kit::*;
use oneasr_core::stats::StatsSummary;

use crate::app::OneAsrApp;
use crate::design::ink;
use crate::design::tokens::{fs, radius, space};
use crate::i18n::{self, L, t};

/// 顶条左侧：一句话说法（总时长 + 任务数）。
pub fn context(app: &OneAsrApp, cx: &App) -> AnyElement {
    let ink = ink(cx);
    let s = &app.stats;
    let text = if s.is_empty() {
        t(L::STATS_EMPTY).to_owned()
    } else {
        i18n::stats_head(
            &human_secs(s.media_sec),
            s.tasks_total(),
            s.tasks_ok,
            s.tasks_err,
        )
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
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(space::S2))
                    .text_size(px(fs::BODY))
                    .text_color(ink.muted)
                    .child(t(L::STATS_YEAR_EMPTY))
                    .child(
                        div()
                            .text_size(px(fs::META))
                            .text_color(ink.faint)
                            .child(t(L::STATS_YEAR_EMPTY_HINT)),
                    ),
            )
            .into_any_element();
    }

    let year = year_of(stats);

    div()
        .id("stats-body")
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(space::S4))
        .child(kpi_strip(stats, &ink))
        .child(year_card(stats, year, &ink))
        .child(
            div()
                .flex()
                .items_start()
                .gap(px(space::S4))
                .child(month_card(stats, &ink))
                .child(lang_card(stats, &ink)),
        )
        .into_any_element()
}

// ── KPI 条：一个容器 + 1px 竖线分隔，不是一个数字一张卡 ──────────────

fn kpi_strip(stats: &StatsSummary, ink: &crate::design::Ink) -> Div {
    let speed = stats
        .avg_speed()
        .map(|x| format!("{x:.1}×"))
        .unwrap_or_else(|| "—".into());
    let saved = stats
        .saved_sec()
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

    div()
        .w_full()
        .flex()
        .rounded(px(radius::CARD))
        .border_1()
        .border_color(ink.border)
        .bg(ink.surface)
        .child(kpi_cell(
            t(L::STATS_TOTAL_TIME),
            &human_secs(stats.media_sec),
            true,
            ink,
        ))
        .child(kpi_divider(ink))
        .child(kpi_cell(
            t(L::STATS_TASKS),
            &stats.tasks_total().to_string(),
            false,
            ink,
        ))
        .child(kpi_divider(ink))
        .child(kpi_cell(t(L::STATS_SUCCESS), &rate, false, ink))
        .child(kpi_divider(ink))
        .child(kpi_cell(t(L::STATS_SPEED), &speed, false, ink))
        .child(kpi_divider(ink))
        .child(kpi_cell(t(L::STATS_SAVED), &saved, false, ink))
        .child(kpi_divider(ink))
        .child(kpi_cell(
            t(L::STATS_CUES),
            &stats.cues.to_string(),
            false,
            ink,
        ))
}

fn kpi_divider(ink: &crate::design::Ink) -> Div {
    div().w(px(1.0)).self_stretch().bg(ink.border)
}

fn kpi_cell(label: &'static str, value: &str, lead: bool, ink: &crate::design::Ink) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .px(px(space::S4))
        .py(px(space::S3))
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
                .text_size(px(if lead { fs::FIGURE } else { fs::SECTION }))
                .font_weight(FontWeight(500.0))
                .text_color(ink.fg)
                .child(value.to_owned()),
        )
}

// ── 年度格子 ────────────────────────────────────────────────

fn year_card(stats: &StatsSummary, year: i32, ink: &crate::design::Ink) -> Div {
    let grid = year_grid(year, stats);

    let mut cells = div().flex().items_start().gap(px(2.0));
    for week in grid {
        let mut col = div().flex().flex_col().gap(px(2.0));
        for (day, minutes, tasks) in week {
            let bg = heat(minutes, ink);
            let label = match (day, tasks) {
                (Some(day), n) if n > 0 => i18n::stats_day(&day, n, &human_secs(minutes * 60.0)),
                (Some(day), _) => i18n::stats_day_empty(&day),
                (None, _) => t(L::STATS_NOT_THIS_YEAR).to_owned(),
            };
            col = col.child(
                div()
                    .id(ElementId::Name(format!("heat-{label}").into()))
                    .role(Role::Label)
                    .aria_label(label)
                    .size(px(12.0))
                    .rounded(px(2.0))
                    .bg(bg),
            );
        }
        cells = cells.child(col);
    }

    div()
        .w_full()
        .p(px(space::S4))
        .rounded(px(radius::CARD))
        .border_1()
        .border_color(ink.border)
        .bg(ink.surface)
        .flex()
        .flex_col()
        .gap(px(space::S3))
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(space::S2))
                .child(
                    div()
                        .text_size(px(fs::SECTION))
                        .font_weight(FontWeight(600.0))
                        .text_color(ink.fg)
                        .child(i18n::stats_year(year)),
                )
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.faint)
                        .child(t(L::STATS_HEATMAP_TITLE)),
                ),
        )
        .child(cells)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S1))
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(t(L::STATS_LESS))
                .child(
                    div().flex().items_center().gap(px(2.0)).children(
                        [0.0, 15.0, 60.0, 180.0, 400.0]
                            .into_iter()
                            .map(|m| div().size(px(10.0)).rounded(px(2.0)).bg(heat(m, ink))),
                    ),
                )
                .child(t(L::STATS_MORE)),
        )
}

// ── 按月 / 按语言 ───────────────────────────────────────────

fn month_card(stats: &StatsSummary, ink: &crate::design::Ink) -> Div {
    // 按月聚合（成功任务的媒体时长）。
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
        list = list.child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .child(
                    div()
                        .w(px(28.0))
                        .text_size(px(fs::META))
                        .text_color(ink.faint)
                        .child(i18n::stats_month(&label)),
                )
                .child(bar(pct, ink))
                .child(
                    div()
                        .w(px(64.0))
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .child(human_secs(*secs)),
                ),
        );
    }

    card(t(L::STATS_BY_MONTH), t(L::STATS_BY_MONTH_DESC), list, ink)
}

fn lang_card(stats: &StatsSummary, ink: &crate::design::Ink) -> Div {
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
        list = list.child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .child(
                    div()
                        .w(px(64.0))
                        .text_size(px(fs::META))
                        .text_color(ink.faint)
                        .child(name.to_owned()),
                )
                .child(bar(*count as f32 / max as f32, ink))
                .child(
                    div()
                        .w(px(40.0))
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .child(count.to_string()),
                ),
        );
    }

    card(t(L::STATS_LANGS), t(L::STATS_LANGS_DESC), list, ink)
}

fn card(
    title: &'static str,
    hint: &'static str,
    body: impl IntoElement,
    ink: &crate::design::Ink,
) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .p(px(space::S4))
        .rounded(px(radius::CARD))
        .border_1()
        .border_color(ink.border)
        .bg(ink.surface)
        .flex()
        .flex_col()
        .gap(px(space::S3))
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(space::S2))
                .child(
                    div()
                        .text_size(px(fs::SECTION))
                        .font_weight(FontWeight(600.0))
                        .text_color(ink.fg)
                        .child(title),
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
fn heat(minutes: f64, ink: &crate::design::Ink) -> Hsla {
    let base = ink.fg;
    match minutes {
        m if m >= 180.0 => base,
        m if m >= 60.0 => base.opacity(0.72),
        m if m >= 15.0 => base.opacity(0.5),
        // 有记录但不足 15 分钟也要给颜色，否则"有记录"和"没记录"看起来一样。
        m if m > 0.0 => base.opacity(0.3),
        _ => ink.raised,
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
/// 实测填充只画出几个像素。
fn bar(pct: f32, ink: &crate::design::Ink) -> Div {
    let pct = pct.clamp(0.0, 1.0);
    div()
        .flex_1()
        .min_w_0()
        .h(px(8.0))
        .flex()
        .overflow_hidden()
        .rounded(px(4.0))
        .bg(ink.raised)
        .child(div().h_full().flex_grow(pct).bg(ink.fg))
        .child(div().h_full().flex_grow(1.0 - pct))
}

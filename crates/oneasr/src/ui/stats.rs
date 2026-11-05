//! 统计屏：回答了"今年我一共转了多少"。
//!
//! 数据只有一个来源：core 的账本（`stats::load` + `stats::summarize`）。这一屏
//! 不做第二种聚合，也不按当前最大值归一化热度——同一个颜色在任何时候都代表
//! 同一段时长（见 `docs/design/visual.md` §1.4）。

use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::design::ink;
use crate::design::tokens::{fs, radius, space};

/// 顶条左侧：一句话说法（总时长 + 任务数）。
pub fn context(app: &OneAsrApp, cx: &App) -> AnyElement {
    let ink = ink(cx);
    let s = &app.stats;
    let text = if s.is_empty() {
        "还没有记录".to_owned()
    } else {
        format!(
            "{} · {} 个任务（{} 成功 / {} 失败）",
            human_secs(s.media_sec),
            s.tasks_total(),
            s.tasks_ok,
            s.tasks_err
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
                    .child("今年还没有任务")
                    .child(
                        div()
                            .text_size(px(fs::META))
                            .text_color(ink.faint)
                            .child("跑完第一个任务后，这里会出现年度热力图"),
                    ),
            )
            .into_any_element();
    }

    // 年度热力格子：一天一格，列 = 周，行 = 周一到周日。
    let year = year_of(stats);
    let grid = year_grid(year, stats);

    let mut cells = div().flex().items_start().gap(px(2.0));
    for week in grid {
        let mut col = div().flex().flex_col().gap(px(2.0));
        for (day, minutes, tasks) in week {
            let bg = heat(minutes, &ink);
            let label = match (day, tasks) {
                (Some(day), n) if n > 0 => {
                    format!("{day} · {n} 个任务 · {}", human_secs(minutes * 60.0))
                }
                (Some(day), _) => format!("{day} · 无任务"),
                (None, _) => "不在今年".to_owned(),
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

    let legend = div()
        .flex()
        .items_center()
        .gap(px(space::S1))
        .text_size(px(fs::META))
        .text_color(ink.faint)
        .child("少")
        .child(
            div().flex().items_center().gap(px(2.0)).children(
                [
                    heat(0.0, &ink),
                    heat(15.0, &ink),
                    heat(60.0, &ink),
                    heat(180.0, &ink),
                    heat(400.0, &ink),
                ]
                .into_iter()
                .map(|bg| div().size(px(10.0)).rounded(px(2.0)).bg(bg)),
            ),
        )
        .child("多");

    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(space::S4))
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(space::S2))
                .child(
                    div()
                        .text_size(px(fs::FIGURE))
                        .font_weight(FontWeight(500.0))
                        .text_color(ink.fg)
                        .child(human_secs(stats.media_sec)),
                )
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.faint)
                        .child(format!("{year} 年 · 累计处理时长")),
                ),
        )
        .child(
            div()
                .id("stats-grid")
                .w_full()
                .p(px(space::S4))
                .rounded(px(radius::CARD))
                .border_1()
                .border_color(ink.border)
                .bg(ink.surface)
                .flex()
                .flex_col()
                .gap(px(space::S3))
                .child(cells)
                .child(legend),
        )
        .into_any_element()
}

/// 今年的年度格子：外层按周，内层周一到周日。
fn year_grid(
    year: i32,
    stats: &oneasr_core::stats::StatsSummary,
) -> Vec<Vec<(Option<String>, f64, usize)>> {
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
///
/// 档位用强调色的不同不透明度叠出来：换主题时格子会跟着变，而不是钉死一组灰绿。
fn heat(minutes: f64, ink: &crate::design::Ink) -> Hsla {
    let base = ink.accent;
    match minutes {
        m if m >= 180.0 => base,
        m if m >= 60.0 => base.opacity(0.72),
        m if m >= 15.0 => base.opacity(0.5),
        // 有记录但不足 15 分钟（例如只跑了一个 7 秒的样片）：也要给出颜色，
        // 否则"今天有记录"和"今天没记录"在界面上一样——那是数据说谎。
        m if m > 0.0 => base.opacity(0.3),
        _ => ink.raised,
    }
}

/// 年度窗口的年份：账本里最近的一天所属的年。
///
/// 不用系统时钟：账本里的日期已经是本地日历日，取最近记录的年最贴近用户在看的
/// 那份历史（跨年时也不会出现"12 月的记录落在今年格里"）。
fn year_of(stats: &oneasr_core::stats::StatsSummary) -> i32 {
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
        format!("{h} 小时 {m} 分")
    } else if m > 0 {
        format!("{m} 分")
    } else {
        format!("{total} 秒")
    }
}

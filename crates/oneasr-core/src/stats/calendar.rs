fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn parse_ymd(day: &str) -> Option<(i64, i64, i64)> {
    let mut it = day.split('-');
    let y = it.next()?.parse().ok()?;
    let m = it.next()?.parse().ok()?;
    let d = it.next()?.parse().ok()?;
    if it.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    Some((y, m, d))
}

fn format_ymd(y: i64, m: i64, d: i64) -> String {
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn monday_of(day: &str) -> Option<String> {
    let (y, m, d) = parse_ymd(day)?;
    let days = days_from_civil(y, m, d);

    let dow_mon0 = (days + 3).rem_euclid(7);
    let (y2, m2, d2) = civil_from_days(days - dow_mon0);
    Some(format_ymd(y2, m2, d2))
}

pub fn shift_days(day: &str, delta: i64) -> Option<String> {
    let (y, m, d) = parse_ymd(day)?;
    let (y2, m2, d2) = civil_from_days(days_from_civil(y, m, d) + delta);
    Some(format_ymd(y2, m2, d2))
}

pub fn month_of(day: &str) -> Option<u32> {
    parse_ymd(day).map(|(_, m, _)| m as u32)
}

pub fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
            if leap { 29 } else { 28 }
        }
        _ => 0,
    }
}

pub fn days_between(from: &str, to: &str) -> Option<i64> {
    let (fy, fm, fd) = parse_ymd(from)?;
    let (ty, tm, td) = parse_ymd(to)?;
    Some(days_from_civil(ty, tm, td) - days_from_civil(fy, fm, fd))
}

use crate::i18n::UiLang;

pub fn format_day(lang: UiLang, day: &str) -> String {
    match parse_ymd(day) {
        Some((_, m, d)) => match lang {
            UiLang::Zh => format!("{m} 月 {d} 日"),
            UiLang::En => format!("{} {d}", EN_MONTH_ABBR[m as usize - 1]),
        },
        None => day.to_string(),
    }
}

const EN_MONTH_ABBR: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

pub fn format_span_secs(lang: UiLang, secs: f64) -> String {
    if !secs.is_finite() || secs <= 0.0 {
        return match lang {
            UiLang::Zh => "0 分".into(),
            UiLang::En => "0 min".into(),
        };
    }

    let total_sec = secs.round() as u64;
    if total_sec < 60 {
        return match lang {
            UiLang::Zh => format!("{} 秒", total_sec.max(1)),
            UiLang::En => format!("{} s", total_sec.max(1)),
        };
    }
    let total_min = (total_sec + 30) / 60;
    let h = total_min / 60;
    let m = total_min % 60;
    match (lang, h, m) {
        (UiLang::Zh, 0, m) => format!("{m} 分"),
        (UiLang::Zh, h, 0) => format!("{h} 小时"),
        (UiLang::Zh, h, m) => format!("{h} 小时 {m} 分"),
        (UiLang::En, 0, m) => format!("{m} min"),
        (UiLang::En, h, 0) => format!("{h} hr"),
        (UiLang::En, h, m) => format!("{h} hr {m} min"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_calendar_matches_known_weekdays() {
        let dow = |y, m, d| (days_from_civil(y, m, d) + 3).rem_euclid(7);
        assert_eq!(dow(1970, 1, 1), 3, "1970-01-01 was a Thursday");
        assert_eq!(dow(2000, 1, 1), 5, "2000-01-01 was a Saturday");
        assert_eq!(dow(2026, 9, 13), 6, "2026-09-13 is a Sunday");
        assert_eq!(dow(2026, 7, 1), 2, "2026-07-01 is a Wednesday");
        assert_eq!(dow(2026, 8, 1), 5, "2026-08-01 is a Saturday");
    }

    #[test]
    fn civil_conversion_round_trips() {
        for day in ["1970-01-01", "2024-02-29", "2026-09-13", "2100-12-31"] {
            let (y, m, d) = parse_ymd(day).unwrap();
            let back = civil_from_days(days_from_civil(y, m, d));
            assert_eq!(back, (y, m, d), "round trip failed for {day}");
        }
    }

    #[test]
    fn monday_of_uses_monday_as_week_start() {
        assert_eq!(monday_of("2026-09-13").unwrap(), "2026-09-07");
        assert_eq!(monday_of("2026-09-07").unwrap(), "2026-09-07");
        assert_eq!(monday_of("2026-09-08").unwrap(), "2026-09-07");

        assert_eq!(monday_of("2026-08-01").unwrap(), "2026-07-27");
    }

    #[test]
    fn shift_days_crosses_month_and_year() {
        assert_eq!(shift_days("2026-09-13", -7).unwrap(), "2026-09-06");
        assert_eq!(shift_days("2026-01-01", -1).unwrap(), "2025-12-31");
        assert_eq!(shift_days("2024-02-28", 1).unwrap(), "2024-02-29");
        assert_eq!(shift_days("2026-09-13", 0).unwrap(), "2026-09-13");
    }

    #[test]
    fn days_between_is_signed_and_grid_cell_math_holds() {
        assert_eq!(days_between("2026-09-07", "2026-09-13"), Some(6));
        assert_eq!(days_between("2026-09-13", "2026-09-07"), Some(-6));
        assert_eq!(days_between("2026-09-13", "2026-09-13"), Some(0));
        assert_eq!(days_between("bad", "2026-09-13"), None);

        let week = monday_of("2026-09-13").unwrap();
        assert_eq!(week, "2026-09-07");
        let off = days_between(&week, "2026-09-13").unwrap();
        assert_eq!(
            (off / 7, off % 7),
            (0, 6),
            "Sunday is row 6 of its own week"
        );
        let off2 = days_between(&week, "2026-09-21").unwrap();
        assert_eq!((off2 / 7, off2 % 7), (2, 0));
    }

    #[test]
    fn malformed_days_are_rejected_not_guessed() {
        for bad in ["", "2026", "2026-09", "2026-09-13-1", "x-y-z", "2026-13-01"] {
            assert!(parse_ymd(bad).is_none(), "{bad:?} should not parse");
        }
        assert!(monday_of("nope").is_none());
        assert!(shift_days("nope", 1).is_none());
    }

    #[test]
    fn days_in_month_handles_ordinary_leap_and_century_years() {
        assert_eq!(days_in_month(2026, 2), 28);
        assert_eq!(days_in_month(2024, 2), 29, "divisible by 4");
        assert_eq!(days_in_month(2000, 2), 29, "divisible by 400");
        assert_eq!(days_in_month(1900, 2), 28, "divisible by 100 but not 400");
        assert_eq!(days_in_month(2026, 4), 30);
        assert_eq!(days_in_month(2026, 12), 31);
        assert_eq!(days_in_month(2026, 13), 0, "month 13 does not exist");
    }

    #[test]
    fn day_labels_read_in_both_languages() {
        use crate::i18n::UiLang;
        assert_eq!(format_day(UiLang::Zh, "2026-09-04"), "9 月 4 日");
        assert_eq!(format_day(UiLang::Zh, "2026-12-31"), "12 月 31 日");
        assert_eq!(format_day(UiLang::En, "2026-09-04"), "Sep 4");
        assert_eq!(format_day(UiLang::En, "2026-12-31"), "Dec 31");
        assert_eq!(format_day(UiLang::Zh, "nope"), "nope");
    }

    #[test]
    fn spans_read_naturally_in_both_languages() {
        use crate::i18n::UiLang;
        assert_eq!(format_span_secs(UiLang::Zh, 45.0), "45 秒");
        assert_eq!(format_span_secs(UiLang::Zh, 600.0), "10 分");
        assert_eq!(format_span_secs(UiLang::Zh, 3600.0), "1 小时");
        assert_eq!(format_span_secs(UiLang::Zh, 1200.0), "20 分");
        assert_eq!(
            format_span_secs(UiLang::Zh, 7200.0 + 1500.0),
            "2 小时 25 分"
        );
        assert_eq!(format_span_secs(UiLang::Zh, 0.0), "0 分");
        assert_eq!(format_span_secs(UiLang::Zh, f64::NAN), "0 分");
        assert_eq!(format_span_secs(UiLang::En, 45.0), "45 s");
        assert_eq!(format_span_secs(UiLang::En, 600.0), "10 min");
        assert_eq!(format_span_secs(UiLang::En, 3600.0), "1 hr");
        assert_eq!(format_span_secs(UiLang::En, 7200.0 + 1500.0), "2 hr 25 min");
        assert_eq!(format_span_secs(UiLang::En, 0.0), "0 min");
        assert_eq!(format_span_secs(UiLang::En, f64::NAN), "0 min");
    }
}

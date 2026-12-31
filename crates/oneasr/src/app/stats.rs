use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::app::queue::QueueState;

#[derive(Debug, Clone)]
pub(crate) struct RecentTask {
    pub(crate) name: String,
    pub(crate) ok: bool,
    pub(crate) secs: f64,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct StatsHover {
    pub(crate) chart: &'static str,
    /// 具体是哪一根柱子（日期 / 月份 / 星期），不是展示文字：
    /// 两根时长相同的柱子文字一样，不能靠文字认。
    pub(crate) key: String,
    pub(crate) text: String,
}

pub(crate) struct StatsState {
    pub(crate) summary: oneasr_core::stats::StatsSummary,
    pub(crate) hover: Option<StatsHover>,
    pub(crate) recent: Vec<RecentTask>,
    fingerprint: u64,
    entrance: EntranceMemo,
}

#[derive(Default)]
pub(crate) struct EntranceMemo(std::cell::Cell<Option<(u64, std::time::Instant)>>);

impl EntranceMemo {
    pub(crate) fn should_play(
        &self,
        fingerprint: u64,
        now: std::time::Instant,
        span: std::time::Duration,
    ) -> bool {
        match self.0.get() {
            Some((seen, at)) if seen == fingerprint => now.saturating_duration_since(at) < span,
            _ => {
                self.0.set(Some((fingerprint, now)));
                true
            }
        }
    }
}

fn stats_fingerprint(s: &oneasr_core::stats::StatsSummary) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    s.tasks_ok.hash(&mut hasher);
    s.tasks_err.hash(&mut hasher);
    s.media_sec.to_bits().hash(&mut hasher);
    s.process_ms.hash(&mut hasher);
    s.langs.hash(&mut hasher);
    s.transcript_tasks.hash(&mut hasher);
    for (day, minutes) in &s.per_day {
        day.hash(&mut hasher);
        minutes.to_bits().hash(&mut hasher);
    }
    s.per_day_tasks.hash(&mut hasher);
    s.per_day_err.hash(&mut hasher);
    s.longest_media_sec.map(f64::to_bits).hash(&mut hasher);
    s.fastest_speed.map(f64::to_bits).hash(&mut hasher);
    s.cues.hash(&mut hasher);
    s.first_day.hash(&mut hasher);
    hasher.finish()
}

impl StatsState {
    pub(crate) fn load() -> Self {
        let summary = oneasr_core::stats::summarize(&oneasr_core::stats::load(
            &oneasr_core::paths::data_dir(),
        ));
        Self {
            fingerprint: stats_fingerprint(&summary),
            summary,
            hover: None,
            recent: Vec::new(),
            entrance: EntranceMemo::default(),
        }
    }

    pub(crate) fn reload(&mut self) {
        self.summary = oneasr_core::stats::summarize(&oneasr_core::stats::load(
            &oneasr_core::paths::data_dir(),
        ));
        self.fingerprint = stats_fingerprint(&self.summary);
        self.hover = None;
    }

    pub(crate) fn clear_hover(&mut self) -> bool {
        self.hover.take().is_some()
    }

    pub(crate) fn record(
        &mut self,
        queue: &QueueState,
        id: &str,
        run_ms: u64,
        ok: bool,
        output: Option<&std::path::Path>,
    ) {
        let Some(task) = queue.find_task(id) else {
            return;
        };
        let cues = output
            .and_then(|p| {
                let text = std::fs::read_to_string(p).ok()?;
                let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
                Some(deliverable_count(&text, ext))
            })
            .unwrap_or(0);
        let name = task.name.clone();
        let record = oneasr_core::stats::StatsRecord {
            v: oneasr_core::stats::LEDGER_VERSION,
            day: crate::history::local_today(),
            media_sec: task.duration_seconds(),
            process_ms: run_ms,
            lang: task.language.clone(),
            transcript: task.transcript.is_some(),
            ok,
            cues,
        };
        if let Err(err) = oneasr_core::stats::append(&oneasr_core::paths::data_dir(), &record) {
            crate::crashlog::log_warn(format!("stats append failed: {err}"));
        }

        self.recent.insert(
            0,
            RecentTask {
                name,
                ok,
                secs: record.process_ms as f64 / 1000.0,
            },
        );
        self.recent.truncate(6);
    }

    pub(crate) fn update_hover(
        &mut self,
        hovered: bool,
        chart: &'static str,
        key: String,
        text: String,
    ) -> bool {
        if hovered {
            let next = Some(StatsHover { chart, key, text });
            if self.hover == next {
                return false;
            }
            self.hover = next;
            true
        } else if self
            .hover
            .as_ref()
            .is_some_and(|h| h.chart == chart && h.key == key)
        {
            self.hover = None;
            true
        } else {
            false
        }
    }
}

pub(crate) fn deliverable_count(text: &str, ext: &str) -> u32 {
    match ext.to_ascii_lowercase().as_str() {
        "srt" | "vtt" => text.lines().filter(|l| l.contains("-->")).count() as u32,
        "ass" | "ssa" => text
            .lines()
            .filter(|l| l.trim_start().starts_with("Dialogue:"))
            .count() as u32,
        "lrc" => oneasr_core::subtitle::lrc::parse_lrc(text).len() as u32,
        _ => text.lines().filter(|l| !l.trim().is_empty()).count() as u32,
    }
}

impl OneAsrApp {
    pub(crate) fn stats_summary(&self) -> &oneasr_core::stats::StatsSummary {
        &self.stats.summary
    }

    pub(crate) fn stats_entrance(
        &self,
        now: std::time::Instant,
        span: std::time::Duration,
    ) -> bool {
        self.stats
            .entrance
            .should_play(self.stats.fingerprint, now, span)
    }

    pub(crate) fn stats_hover(&self) -> Option<&StatsHover> {
        self.stats.hover.as_ref()
    }

    pub(crate) fn recent_tasks(&self) -> &[RecentTask] {
        &self.stats.recent
    }

    pub(crate) fn set_stats_bar_hover(
        &mut self,
        hovered: bool,
        chart: &'static str,
        key: String,
        text: String,
        cx: &mut Context<Self>,
    ) {
        if self.stats.update_hover(hovered, chart, key, text) {
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{EntranceMemo, StatsHover, StatsState, deliverable_count, stats_fingerprint};
    use oneasr_core::stats::StatsSummary;
    use std::time::{Duration, Instant};

    #[test]
    fn the_stats_fingerprint_follows_the_numbers_on_the_page() {
        let base = StatsSummary::default();
        let fp = stats_fingerprint(&base);
        assert_eq!(
            fp,
            stats_fingerprint(&base.clone()),
            "同一份数据指纹必须稳定"
        );

        let mut more = base.clone();
        more.tasks_ok = 1;
        more.media_sec = 61.5;
        more.per_day.insert("2026-10-15".into(), 61.5);
        assert_ne!(fp, stats_fingerprint(&more), "数字变了指纹必须跟着变");

        let mut hours = more.clone();
        hours.process_ms = more.process_ms + 1_000;
        assert_ne!(
            stats_fingerprint(&more),
            stats_fingerprint(&hours),
            "处理耗时也画在页面上"
        );
    }

    #[test]
    fn the_entrance_plays_once_per_fingerprint() {
        let memo = EntranceMemo::default();
        let span = Duration::from_millis(260);
        let start = Instant::now();

        assert!(memo.should_play(7, start, span), "第一次看到这份数据要播");
        assert!(
            memo.should_play(7, start + span / 2, span),
            "进场途中必须保持完整时长：掉回 1 ms 会让淡入一帧跳到终值"
        );
        assert!(
            !memo.should_play(7, start + span, span),
            "切走再回来（同一份数据）不能再播"
        );
        assert!(memo.should_play(8, start + span, span), "数据变了要播");
        assert!(!memo.should_play(8, start + span * 2, span));
    }

    #[test]
    fn the_stats_state_loads_a_fingerprint_for_its_summary() {
        let state = StatsState::load();
        assert_eq!(
            state.fingerprint,
            stats_fingerprint(&state.summary),
            "load() 必须给当前 summary 算指纹，否则第一次进场会被跳掉"
        );
    }

    #[test]
    fn deliverable_count_counts_cues_not_lines() {
        let srt =
            "1\n00:00:00,020 --> 00:00:01,040\n嗯。\n\n2\n00:00:01,200 --> 00:00:02,500\n好的。\n";
        assert_eq!(deliverable_count(srt, "srt"), 2);
        assert_eq!(deliverable_count(srt, "SRT"), 2, "扩展名大小写");
        let vtt = "WEBVTT\n\n00:00.020 --> 00:01.040\n嗯。\n";
        assert_eq!(deliverable_count(vtt, "vtt"), 1);
        let ass = "[Events]\nFormat: Layer, Start, End, Style, Text\nDialogue: 0,0:00:00.02,0:00:01.04,Default,,0,0,0,,嗯。\nDialogue: 0,0:00:01.20,0:00:02.50,Default,,0,0,0,,好的。\n";
        assert_eq!(deliverable_count(ass, "ass"), 2);
        let lrc = "[by:OneAsr]\n[length:00:10]\n[00:01.00]第一句\n[00:03.50]\n[00:05.00]第二句\n";
        assert_eq!(deliverable_count(lrc, "lrc"), 2);

        assert_eq!(deliverable_count("一\n二\n\n三\n", "txt"), 3);
    }

    #[test]
    fn hover_is_keyed_by_bar_not_formatted_text() {
        let mut state = StatsState {
            summary: StatsSummary::default(),
            hover: None,
            recent: Vec::new(),
            fingerprint: 0,
            entrance: Default::default(),
        };
        assert!(state.update_hover(true, "stats-month", "m1".into(), "10m".into()));
        assert!(
            state.update_hover(true, "stats-month", "m2".into(), "10m".into()),
            "两根时长相同的柱子文字一样，但换了柱子读数要跟过去"
        );
        assert!(
            !state.update_hover(false, "stats-month", "m1".into(), "10m".into()),
            "旧柱子的离场事件不能把新柱子的读数清掉"
        );
        assert_eq!(
            state.hover.as_ref().map(|h| h.key.as_str()),
            Some("m2"),
            "当前读数必须还指向 m2"
        );
        assert!(state.update_hover(false, "stats-month", "m2".into(), "10m".into()));
        assert!(state.hover.is_none());
    }

    #[test]
    fn reload_and_clear_hover_drop_a_stale_readout() {
        let mut state = StatsState {
            summary: StatsSummary::default(),
            hover: Some(StatsHover {
                chart: "trend",
                key: "2026-11-05".into(),
                text: "旧读数".into(),
            }),
            recent: Vec::new(),
            fingerprint: 0,
            entrance: Default::default(),
        };
        state.reload();
        assert!(state.hover.is_none(), "后台重载后不能留着旧读数");
        state.hover = Some(StatsHover {
            chart: "trend",
            key: "2026-11-05".into(),
            text: "旧读数".into(),
        });
        assert!(state.clear_hover());
        assert!(state.hover.is_none());
        assert!(!state.clear_hover());
    }
}

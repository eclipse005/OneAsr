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
    pub(crate) text: String,
}

pub(crate) struct StatsState {
    pub(crate) summary: oneasr_core::stats::StatsSummary,
    pub(crate) hover: Option<StatsHover>,
    pub(crate) recent: Vec<RecentTask>,
}

impl StatsState {
    pub(crate) fn load() -> Self {
        Self {
            summary: oneasr_core::stats::summarize(&oneasr_core::stats::load(
                &oneasr_core::paths::data_dir(),
            )),
            hover: None,
            recent: Vec::new(),
        }
    }

    pub(crate) fn reload(&mut self) {
        self.summary = oneasr_core::stats::summarize(&oneasr_core::stats::load(
            &oneasr_core::paths::data_dir(),
        ));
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
        text: String,
    ) -> bool {
        if hovered {
            let next = Some(StatsHover { chart, text });
            if self.hover == next {
                return false;
            }
            self.hover = next;
            true
        } else if self
            .hover
            .as_ref()
            .is_some_and(|h| h.chart == chart && h.text == text)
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
        _ => text.lines().filter(|l| !l.trim().is_empty()).count() as u32,
    }
}

impl OneAsrApp {
    pub(crate) fn stats_summary(&self) -> &oneasr_core::stats::StatsSummary {
        &self.stats.summary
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
        text: String,
        cx: &mut Context<Self>,
    ) {
        if self.stats.update_hover(hovered, chart, text) {
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::deliverable_count;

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

        assert_eq!(deliverable_count("一\n二\n\n三\n", "txt"), 3);
    }
}

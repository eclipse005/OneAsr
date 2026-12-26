use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

mod calendar;
mod ledger;

pub use calendar::{
    days_between, days_in_month, format_day, format_span_secs, monday_of, shift_days,
};
pub use ledger::{LEDGER_FILE, LEDGER_VERSION, append, ledger_path, load, summarize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatsRecord {
    #[serde(default)]
    pub v: u32,

    pub day: String,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_sec: Option<f64>,

    pub process_ms: u64,

    pub lang: String,

    #[serde(default)]
    pub transcript: bool,
    pub ok: bool,

    #[serde(default)]
    pub cues: u32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct StatsSummary {
    pub tasks_ok: usize,
    pub tasks_err: usize,

    pub media_sec: f64,

    pub process_ms: u64,

    pub langs: Vec<(String, usize)>,

    pub transcript_tasks: usize,

    pub per_day: BTreeMap<String, f64>,

    pub per_day_tasks: BTreeMap<String, usize>,

    pub per_day_err: BTreeMap<String, usize>,

    pub longest_media_sec: Option<f64>,

    pub fastest_speed: Option<f64>,

    pub cues: u64,

    pub first_day: Option<String>,
}

impl StatsSummary {
    pub fn tasks_total(&self) -> usize {
        self.tasks_ok + self.tasks_err
    }

    pub fn saved_sec(&self) -> Option<f64> {
        (self.media_sec > 0.0).then(|| (self.media_sec - self.process_ms as f64 / 1000.0).max(0.0))
    }

    pub fn avg_speed(&self) -> Option<f64> {
        let secs = self.process_ms as f64 / 1000.0;
        if self.media_sec > 0.0 && secs > 0.0 {
            Some(self.media_sec / secs)
        } else {
            None
        }
    }

    pub fn is_empty(&self) -> bool {
        self.tasks_total() == 0
    }
}

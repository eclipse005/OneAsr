use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use oneasr_core::i18n::UiLang;
use oneasr_core::normalize_source_language;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskStatus {
    Pending,

    Queued,

    Processing,

    Done,

    Error,
}

impl TaskStatus {
    pub fn locks_row_actions(self) -> bool {
        matches!(self, Self::Processing)
    }

    pub fn locks_transcript_actions(self) -> bool {
        matches!(self, Self::Queued | Self::Processing)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DurationState {
    Probing,

    Known(f64),

    Unknown,
}

impl DurationState {
    pub fn label(self) -> String {
        match self {
            Self::Probing => "…".into(),
            Self::Known(s) if s.is_finite() && s >= 0.0 => format_duration(s),
            Self::Known(_) | Self::Unknown => "—".into(),
        }
    }
}

/// 这一趟任务实际使用的模型组合。启动时定下，之后切默认模型不再改变它；
/// 报错后用别的模型重跑，会在下一次启动时被覆盖。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskModels {
    pub asr: oneasr_core::ModelId,
    pub aligner: oneasr_core::ModelId,
    pub native_timestamps: bool,
}

impl TaskModels {
    pub fn from_settings(settings: &oneasr_core::settings::Settings) -> Self {
        Self {
            asr: settings.selected_asr_id(),
            aligner: settings.selected_aligner_id(),
            native_timestamps: settings.uses_native_timestamps(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Task {
    pub id: String,
    pub path: PathBuf,
    pub name: String,
    pub size_bytes: u64,
    pub duration: DurationState,

    pub format: String,

    pub language: String,

    pub hotword_group: Option<String>,
    pub status: TaskStatus,

    /// 状态最近一次变化的时刻。队列行据此只给「刚刚变了」的那一行播一次反馈。
    /// 不持久化（`Task` 不进 `index.json`，写盘走 `QueueRecord`），重启后是 None。
    ///
    /// 为什么要时间戳而不是「元素第一次挂载」：队列是虚拟列表，行滚出视口就
    /// 卸载，滚回来重新挂载时 `with_animation` 会从 0 重播——那会在跟完成毫无
    /// 关系的时刻闪一下。
    pub status_changed_at: Option<Instant>,

    /// 加进队列的时刻，语义同 `status_changed_at`：新行只在高亮还是新鲜的这段
    /// 时间里淡入一次，之后（包括从 `index.json` 恢复出来的旧行）都不再闪。
    pub added_at: Option<Instant>,

    pub interrupted: bool,

    pub resume_hint: Option<String>,
    pub error: Option<String>,

    pub queue_seq: Option<u64>,

    pub output_file: Option<PathBuf>,

    pub timing: Option<TimingDetail>,

    /// 启动那一刻的模型组合；从未跑过的任务为 `None`。
    pub models: Option<TaskModels>,

    pub transcript: Option<StagedTranscript>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TimingDetail {
    pub stages: Vec<(String, u64)>,

    pub total_ms: u64,
}

/// 一趟任务用了多久。
///
/// 以管线自己记的总时长为准——任务卡片上显示的就是它；只有那个数没送到
/// （进程被杀、事件没来得及发）才退回外面量的墙钟，那里面多算了进程启动和
/// 事件回传。历史、统计、批量汇总都走这一个入口，免得同一个任务出现两个用时。
pub fn elapsed_ms(timing: Option<&TimingDetail>, fallback_ms: u64) -> u64 {
    timing
        .map(|t| t.total_ms)
        .filter(|ms| *ms > 0)
        .unwrap_or(fallback_ms)
}

impl TimingDetail {
    pub fn push_stage(&mut self, label: impl Into<String>, ms: u64) {
        self.stages.push((label.into(), ms));
    }

    #[cfg(test)]
    pub fn total_label(&self) -> String {
        oneasr_core::format_process_ms(self.total_ms)
    }

    #[cfg(test)]
    pub fn stage_rows(&self) -> Vec<String> {
        self.stages
            .iter()
            .map(|(label, ms)| format!("{label} {}", oneasr_core::format_process_ms(*ms)))
            .collect()
    }
}

pub(crate) fn realtime_factor_label(
    media_sec: Option<f64>,
    process_ms: u64,
    lang: UiLang,
) -> Option<String> {
    let media = media_sec.filter(|s| s.is_finite() && *s > 0.0)?;
    let wall = process_ms as f64 / 1000.0;
    if wall <= 0.0 {
        return None;
    }
    let factor = media / wall;
    let number = if factor >= 100.0 {
        format!("{factor:.0}")
    } else {
        format!("{factor:.1}")
    };
    Some(match lang {
        UiLang::Zh => format!("{number} 倍速"),
        UiLang::En => format!("{number}×"),
    })
}

#[derive(Debug, Clone)]
pub struct StagedTranscript {
    text: String,

    stats: oneasr_core::transcript::TextStats,

    pub path: Option<PathBuf>,

    original: String,

    saved_text: String,
}

impl StagedTranscript {
    pub fn from_core(t: &oneasr_core::transcript::Transcript, path: Option<PathBuf>) -> Self {
        let text = t.text.clone();
        let stats = oneasr_core::transcript::text_stats(&text);
        let original = t.original.clone();
        Self {
            text: text.clone(),
            stats,
            path,
            original,
            saved_text: text,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn dirty(&self) -> bool {
        self.text != self.saved_text
    }

    pub fn set_text(&mut self, text: String) {
        self.stats = oneasr_core::transcript::text_stats(&text);
        self.text = text;
    }

    pub fn set_line(&mut self, index: usize, value: String) {
        let mut lines: Vec<String> = self.text.lines().map(str::to_owned).collect();
        let Some(slot) = lines.get_mut(index) else {
            return;
        };
        *slot = value;
        self.set_text(lines.join("\n"));
    }

    pub fn save(&mut self) -> Result<(), String> {
        let Some(path) = self.path.clone() else {
            return Err(crate::i18n::t(crate::i18n::L::TR_SAVE_NO_PATH).to_owned());
        };
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        let payload = match ext.as_str() {
            "txt" => self.text.clone(),
            "srt" => rewrite_srt(&self.original, &self.text)?,
            _ => return Err(crate::i18n::t(crate::i18n::L::TR_SAVE_NO_PATH).to_owned()),
        };
        oneasr_core::media::write_atomic(&path, payload.as_bytes())
            .map_err(|e| crate::i18n::transcript_save_failed(&e.to_string()))?;

        self.original = payload;
        self.saved_text = self.text.clone();
        Ok(())
    }

    pub fn char_count(&self) -> usize {
        self.stats.chars
    }

    pub fn line_count(&self) -> usize {
        self.stats.lines
    }

    pub fn is_spaced(&self) -> bool {
        self.stats.spaced
    }

    pub fn speech_rate(&self, audio_seconds: f64) -> Option<oneasr_core::transcript::SpeechRate> {
        self.stats.rate(audio_seconds)
    }
}

pub fn rewrite_srt(original: &str, text: &str) -> Result<String, String> {
    let original = original.trim_start_matches('\u{feff}');
    let norm = original.replace("\r\n", "\n").replace('\r', "\n");
    let cues: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let blocks: Vec<&str> = norm
        .split("\n\n")
        .map(str::trim)
        .filter(|b| !b.is_empty())
        .collect();
    if blocks.len() != cues.len() {
        return Err(crate::i18n::transcript_cue_mismatch(
            cues.len(),
            blocks.len(),
        ));
    }
    let mut out = String::new();
    for (block, cue) in blocks.iter().zip(cues) {
        let mut prefix: Vec<&str> = Vec::new();
        let mut has_timing = false;
        for line in block.lines() {
            prefix.push(line.trim_end());
            if line.contains("-->") {
                has_timing = true;
                break;
            }
        }
        if !has_timing {
            return Err(crate::i18n::t(crate::i18n::L::TR_BAD_SRT).to_owned());
        }
        for line in prefix {
            out.push_str(line);
            out.push('\n');
        }
        out.push_str(cue);
        out.push_str("\n\n");
    }
    Ok(out)
}

impl Task {
    /// 用户挂上去的文稿——唯一的文稿。
    ///
    /// 管线走转写还是打轴、门禁查哪个模型、文稿屏显示什么，全看这一个字段。
    /// 跑出来的成品只落在磁盘上，不进这个字段：内存里留一份副本会让状态和文件不同步。
    pub fn script(&self) -> Option<&StagedTranscript> {
        self.transcript.as_ref()
    }

    pub fn has_script(&self) -> bool {
        self.transcript.is_some()
    }

    pub fn script_mut(&mut self) -> Option<&mut StagedTranscript> {
        self.transcript.as_mut()
    }

    pub fn duration_seconds(&self) -> Option<f64> {
        match self.duration {
            DurationState::Known(s) if s.is_finite() && s > 0.0 => Some(s),
            _ => None,
        }
    }

    pub fn from_path(path: impl Into<PathBuf>, language: impl Into<String>) -> Self {
        let path = path.into();
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        let size_bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let format = path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_else(|| "—".into());
        Self {
            id: new_id(),
            path,
            name,
            size_bytes,
            duration: DurationState::Probing,
            format,
            language: normalize_source_language(&language.into()),
            hotword_group: None,
            status: TaskStatus::Pending,
            status_changed_at: None,
            added_at: None,
            interrupted: false,
            resume_hint: None,
            error: None,
            queue_seq: None,
            output_file: None,
            timing: None,
            models: None,
            transcript: None,
        }
    }

    pub fn size_label(&self) -> String {
        format_bytes(self.size_bytes)
    }

    /// 改状态的唯一入口：顺手记下这一刻，界面才有「刚刚变了」可依据。
    /// 状态没变就不动时间戳，重复通知不会把高亮一直续命。
    pub fn set_status(&mut self, status: TaskStatus) {
        if self.status == status {
            return;
        }
        self.status = status;
        self.status_changed_at = Some(Instant::now());
    }
}

#[cfg(test)]
mod snapshot_tests {
    use super::TaskModels;
    use oneasr_core::ModelId;
    use oneasr_core::settings::Settings;

    #[test]
    fn a_task_snapshot_does_not_follow_later_model_switches() {
        let mut settings = Settings {
            backend: "cpu".into(),
            ..Settings::default()
        };
        settings.select_asr_model(ModelId::Qwen3Asr06B);
        let snapshot = TaskModels::from_settings(&settings);

        settings.select_asr_model(ModelId::FluidSpeechPro);
        settings.select_aligner_model(ModelId::OmniAsrCtc300M);

        assert_eq!(snapshot.asr, ModelId::Qwen3Asr06B);
        assert_eq!(
            snapshot.aligner,
            ModelId::default_aligner(),
            "切默认对齐模型不该改写已经启动的任务"
        );
    }
}

static NEXT_TASK_ID: AtomicU64 = AtomicU64::new(1);

fn new_id() -> String {
    let n = NEXT_TASK_ID.fetch_add(1, Ordering::Relaxed);
    format!("t{n}")
}

/// 从 `index.json` 恢复历史行时把自增计数器推到最大已用编号之上，
/// 防止重启后新增行拿到与已恢复行相同的 `tN` 造成 ID 冲突（TLA+ `InvNoIdCollision`）。
pub(crate) fn bump_task_id_counter(restored_id: &str) {
    if let Some(n) = restored_id
        .strip_prefix('t')
        .and_then(|s| s.parse::<u64>().ok())
    {
        NEXT_TASK_ID.fetch_max(n.saturating_add(1), Ordering::Relaxed);
    }
}

pub(crate) fn format_bytes(n: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let x = n as f64;
    if x >= GB {
        format!("{:.2} GB", x / GB)
    } else if x >= MB {
        format!("{:.2} MB", x / MB)
    } else if x >= KB {
        format!("{:.1} KB", x / KB)
    } else {
        format!("{n} B")
    }
}

pub(crate) fn format_duration(sec: f64) -> String {
    let s = sec.max(0.0).round() as u64;
    let h = s / 3600;
    let m = (s % 3600) / 60;
    let r = s % 60;
    if h > 0 {
        format!("{h}:{m:02}:{r:02}")
    } else {
        format!("{m}:{r:02}")
    }
}

pub(crate) fn is_media_path(path: &Path) -> bool {
    oneasr_core::media::media_kind(path) != oneasr_core::media::MediaKind::Other
}

pub fn accept_input_path(path: &Path) -> bool {
    if !is_media_path(path) {
        return false;
    }
    if path.is_file() {
        return true;
    }
    std::fs::metadata(path)
        .map(|m| m.is_file())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pipeline_total_is_the_one_number_for_a_run() {
        let mut timing = TimingDetail::default();
        // 管线还没发 total（进程被杀/事件没送到）：退回外面量的墙钟
        assert_eq!(elapsed_ms(Some(&timing), 77_000), 77_000);
        assert_eq!(elapsed_ms(None, 77_000), 77_000);

        // 有 total 就以它为准：历史、统计、卡片必须是同一个数
        timing.total_ms = 75_000;
        assert_eq!(elapsed_ms(Some(&timing), 77_000), 75_000);
    }
    use std::path::Path;

    #[test]
    fn saving_an_srt_writes_the_edited_lines_with_the_original_timings() {
        let dir = std::env::temp_dir().join(format!("oneasr-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("a.srt");
        std::fs::write(
            &path,
            "1\n00:00:00,020 --> 00:00:01,040\n嗯。\n\n2\n00:00:01,200 --> 00:00:02,500\n好的。\n",
        )
        .expect("write fixture");

        let parsed = oneasr_core::transcript::read_transcript(&path).expect("read fixture");
        let mut staged = StagedTranscript::from_core(&parsed, Some(path.clone()));
        staged.set_line(0, "第一句改过了".into());
        staged.save().expect("save back");
        let written = std::fs::read_to_string(&path).expect("read back");
        let _ = std::fs::remove_dir_all(&dir);

        assert!(
            written.contains("00:00:00,020 --> 00:00:01,040"),
            "{written}"
        );
        assert!(
            written.contains("00:00:01,200 --> 00:00:02,500"),
            "{written}"
        );
        assert!(written.contains("第一句改过了"), "{written}");
        assert!(written.contains("好的。"), "{written}");
    }

    #[test]
    fn rewriting_an_srt_keeps_timings_and_refuses_a_moved_line_count() {
        let original = "1\r\n00:00:00,020 --> 00:00:01,040\r\n嗯。\r\n\r\n2\r\n00:00:01,200 --> 00:00:02,500\r\n好的。\r\n";
        let out = rewrite_srt(original, "第一句\n第二句").expect("两条对两条，应该能写回");
        assert!(out.contains("00:00:00,020 --> 00:00:01,040"));
        assert!(out.contains("00:00:01,200 --> 00:00:02,500"));
        assert!(out.contains("第一句") && out.contains("第二句"));
        assert!(!out.contains("嗯。") && !out.contains("好的。"));
        assert!(out.starts_with("1\n"), "序号被丢了：{out}");

        let err = rewrite_srt(original, "只剩一句").expect_err("行数不匹配时必须拒绝");
        assert!(
            err.contains('1') && err.contains('2'),
            "错误里要给出两边的行数：{err}"
        );
    }

    #[test]
    fn set_line_refreshes_the_cached_counts() {
        let core = oneasr_core::transcript::Transcript {
            text: "第一句\n第二句".into(),
            kind: oneasr_core::transcript::TranscriptKind::Plain,
            original: "第一句\n第二句".into(),
            encoding: None,
        };
        let mut staged = StagedTranscript::from_core(&core, Some(PathBuf::from("a.txt")));
        assert!(!staged.dirty());
        let before = staged.char_count();
        staged.set_line(1, "第二句改长了很多".into());
        assert!(staged.dirty(), "改了正文却没标记未保存");
        assert!(staged.char_count() > before, "字数缓存没重算");
        assert!(staged.text().contains("第二句改长了很多"));
    }

    #[test]
    fn timing_detail_keeps_stage_order_and_formats_total() {
        let mut t = TimingDetail::default();
        t.push_stage("转写", 12_300);
        t.push_stage("打轴", 900);
        t.total_ms = 14_000;
        assert_eq!(t.stage_rows(), vec!["转写 12 s", "打轴 900 ms"]);
        assert_eq!(t.total_label(), "14 s");
    }

    #[test]
    fn realtime_factor_needs_usable_numbers() {
        assert_eq!(realtime_factor_label(None, 37_000, UiLang::Zh), None);
        assert_eq!(realtime_factor_label(Some(0.0), 37_000, UiLang::Zh), None);
        assert_eq!(
            realtime_factor_label(Some(f64::NAN), 37_000, UiLang::Zh),
            None
        );
        assert_eq!(realtime_factor_label(Some(239.0), 0, UiLang::Zh), None);
    }

    #[test]
    fn realtime_factor_is_media_over_the_same_wall_clock() {
        assert_eq!(
            realtime_factor_label(Some(239.0), 37_000, UiLang::Zh).as_deref(),
            Some("6.5 倍速")
        );
        assert_eq!(
            realtime_factor_label(Some(239.0), 37_000, UiLang::En).as_deref(),
            Some("6.5×")
        );

        assert_eq!(
            realtime_factor_label(Some(10_000.0), 10_000, UiLang::En).as_deref(),
            Some("1000×")
        );
    }

    #[test]
    fn rejects_srt_and_non_media() {
        assert!(!is_media_path(Path::new("a.srt")));
        assert!(!is_media_path(Path::new("notes.txt")));
        assert!(!accept_input_path(Path::new("a.srt")));
        assert!(is_media_path(Path::new("clip.WAV")));
        assert!(is_media_path(Path::new("v.mp4")));
    }

    #[test]
    fn is_media_path_accepts_the_whole_core_table() {
        for ext in ["flv", "ts", "3gp"] {
            let name = format!("x.{ext}");
            assert!(is_media_path(Path::new(&name)), "{name} 该被当成媒体");
        }
        assert!(!is_media_path(Path::new("x.txt")));

        for ext in oneasr_core::media::supported_exts() {
            let name = format!("x.{ext}");
            assert!(is_media_path(Path::new(&name)), "{name}");
        }
    }

    #[test]
    fn duration_labels() {
        assert_eq!(DurationState::Probing.label(), "…");
        assert_eq!(DurationState::Unknown.label(), "—");
        assert_eq!(DurationState::Known(90.0).label(), "1:30");
    }

    #[test]
    fn transcript_actions_lock_once_task_is_queued() {
        assert!(!TaskStatus::Pending.locks_transcript_actions());
        assert!(TaskStatus::Queued.locks_transcript_actions());
        assert!(TaskStatus::Processing.locks_transcript_actions());
        assert!(!TaskStatus::Done.locks_transcript_actions());
        assert!(!TaskStatus::Error.locks_transcript_actions());
    }

    #[test]
    fn task_ids_are_unique() {
        let a = Task::from_path("a.wav", "zh");
        let b = Task::from_path("b.wav", "en");
        let c = Task::from_path("c.wav", "ja");
        assert_ne!(a.id, b.id);
        assert_ne!(b.id, c.id);
        assert_ne!(a.id, c.id);
        assert_eq!(a.language, "zh");
        assert_eq!(b.language, "en");
    }
}

#[cfg(test)]
mod transcript_tests {
    use super::*;
    use oneasr_core::transcript::{TranscriptKind, parse_transcript};

    fn staged(text: &str) -> StagedTranscript {
        let t = parse_transcript(TranscriptKind::Plain, text).expect("transcript");
        StagedTranscript::from_core(&t, None)
    }

    #[test]
    fn counts_match_what_the_card_shows() {
        let st = staged("第一行。\n第二行。");
        assert_eq!(st.char_count(), 8, "第一行。第二行。");
        assert_eq!(st.line_count(), 2);
    }

    #[test]
    fn set_text_refreshes_the_cached_counts() {
        let mut st = staged("第一行。\n第二行。");
        assert_eq!((st.line_count(), st.char_count()), (2, 8));

        st.set_text("第一行。\n第二行。\n第三行。\n".to_string());
        assert_eq!(st.line_count(), 3, "末尾换行不算新行");
        assert_eq!(st.char_count(), 12);
        assert_eq!(st.text(), "第一行。\n第二行。\n第三行。\n");

        st.set_text("one two three".to_string());
        assert_eq!(st.line_count(), 1);
        assert_eq!(st.char_count(), 11, "空格不算文字量");
        let rate = st.speech_rate(2.0).expect("rate");
        assert!((rate.per_second - 1.5).abs() < 1e-9, "3 词 / 2 秒");
        assert!(rate.spaced, "拉丁书写系统按词计");
    }

    #[test]
    fn cached_rate_matches_the_core_function() {
        for text in [
            "你好世界，这是一段中文。",
            "hello there world",
            "混合 mixed 文本 text",
        ] {
            for secs in [0.5_f64, 12.0, 3600.0] {
                let st = staged(text);
                assert_eq!(
                    st.speech_rate(secs),
                    oneasr_core::transcript::speech_rate(text, secs),
                    "text={text:?} secs={secs}"
                );
            }
        }
    }

    #[test]
    fn an_unknown_length_gives_no_rate_rather_than_a_zero_one() {
        assert_eq!(staged("第一行。").speech_rate(0.0), None);
        let r = staged("字字字字")
            .speech_rate(2.0)
            .expect("4 chars over 2 s");
        assert!((r.per_second - 2.0).abs() < 1e-9, "{r:?}");
        assert!(!r.spaced, "中文按字算");
    }

    #[test]
    fn an_english_transcript_reports_words_not_letters() {
        let st = staged("hello there my friend how are you doing tonight");
        let r = st.speech_rate(4.0).expect("9 words over 4 s");
        assert!(r.spaced, "latin must be counted per word");
        assert!((r.per_second - 9.0 / 4.0).abs() < 1e-9, "{r:?}");
        assert!(r.plausible(), "2.25 words/s is normal English");
    }
}

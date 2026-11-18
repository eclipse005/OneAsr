//! Batch task model for the list rows.
//!
//! Lives in the GUI crate: `Task` / `TaskStatus` / `DurationState` describe the
//! batch list, and nothing in `oneasr-core` consumes them. `TaskTiming` stays
//! in core (it is produced by the pipeline).

// 队列行只用到 Task 的一部分字段；其余（热词组、输出文件、耗时、文稿暂存）
// 随运行控制与文稿屏在后续切片接入，先不报 dead_code。
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use oneasr_core::i18n::UiLang;
use oneasr_core::normalize_source_language;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskStatus {
    /// 待处理（未加入运行队列）
    Pending,
    /// 已点开始，等待轮到（同一时间只跑一个）
    Queued,
    /// 处理中
    Processing,
    /// 完成
    Done,
    /// 错误
    Error,
}

impl TaskStatus {
    /// Only the active ASR job locks start/delete.
    pub fn locks_row_actions(self) -> bool {
        matches!(self, Self::Processing)
    }

    /// 文稿在进入队列后已成为本次运行输入，运行中也不可修改。
    pub fn locks_transcript_actions(self) -> bool {
        matches!(self, Self::Queued | Self::Processing)
    }
}

/// Duration probe lifecycle for list display.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DurationState {
    /// Background probe in flight.
    Probing,
    /// Known length in seconds.
    Known(f64),
    /// Probe finished but duration unavailable.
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

#[derive(Debug, Clone)]
pub struct Task {
    pub id: String,
    pub path: PathBuf,
    pub name: String,
    pub size_bytes: u64,
    pub duration: DurationState,
    /// Extension / container, e.g. `wav`, `mp4`.
    pub format: String,
    /// Source language short id (`zh`, `en`, …). Per-task; defaults from settings.
    pub language: String,
    /// 本任务绑定的热词组 id（`None` = 不用热词）。按稳定 id 绑定，所以组改名
    /// 不会掉绑定；默认值来自 settings 的 `hotword_default_group`，可逐行覆盖。
    pub hotword_group: Option<String>,
    pub status: TaskStatus,
    /// 上次退出时这条正在跑：状态位显示「中断」，按钮显示「继续」。
    pub interrupted: bool,
    /// 中断行的续跑点（`转写 2/28`）；`None` = 没有可显示的进度。
    pub resume_hint: Option<String>,
    /// 已经发了取消、正在等检查点：状态位显示「停止中」。
    pub stopping: bool,
    pub error: Option<String>,
    /// FIFO order when [`TaskStatus::Queued`] (lower runs first).
    pub queue_seq: Option<u64>,
    /// Primary deliverable written by a finished run (`.srt`, or `.txt` when
    /// SRT output is switched off) — what the row's “打开” action reveals.
    pub output_file: Option<PathBuf>,
    /// Per-stage processing wall time (set when a run finishes or fails mid-way).
    pub timing: Option<TimingDetail>,
    /// 这条任务挂着的文稿（用户提供的输入）。挂了就意味着「这次不识别」——所以它
    /// 不是任务的模式开关，是任务的**另一个输入**。行上那个芯片就是它的全部呈现。
    pub transcript: Option<StagedTranscript>,
    /// 转写产物读回来的结果（只给文稿屏预览/编辑用，**不作为下次运行的输入**）。
    ///
    /// 与 `transcript` 分开：结果不是用户给的文稿，不能改变“这一行有没有文稿匹配”
    /// 的语义，也不能在重跑时被当成对齐输入。
    pub output_transcript: Option<StagedTranscript>,
}

/// 一次运行的耗时明细：每阶段 + 总耗时（来自 CLI 的 `timing` / `total` 事件）。
///
/// 不用 core 的 `TaskTiming`：事件里带的是 `label` + `ms`，而 `AsrStage` 没有
/// 从 `key` 反查的公开入口；为了展示在壳里再抄一份阶段表不划算（两张表一定会分叉）。
/// 事件自带 label，界面语言由 CLI 进程决定——与现有 progress 阶段标签同一口径。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TimingDetail {
    /// `(阶段名, 毫秒)`，按 CLI 发出的顺序。
    pub stages: Vec<(String, u64)>,
    /// 任务开始到结束的墙钟时间。
    pub total_ms: u64,
}

impl TimingDetail {
    pub fn push_stage(&mut self, label: impl Into<String>, ms: u64) {
        self.stages.push((label.into(), ms));
    }

    /// `1:05` / `12.3 s`（core 的格式化规则，壳不重写）。
    pub fn total_label(&self) -> String {
        oneasr_core::format_process_ms(self.total_ms)
    }

    /// 明细卡里的每一行：`转写 12 s`。
    pub fn stage_rows(&self) -> Vec<String> {
        self.stages
            .iter()
            .map(|(label, ms)| format!("{label} {}", oneasr_core::format_process_ms(*ms)))
            .collect()
    }
}

/// `6.5 倍速` / `6.5×` for the timing card header — media seconds ÷ wall-clock.
///
/// 端到端倍速：模型加载也算在分母里，所以和旁边的「总用时」同一个口径。
/// 未知素材时长、没见过时钟、非有限值都给 `None`，宁可隐藏也不打印 `∞` / `NaN`。
/// 超过 100× 小数位是噪音，取整。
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

/// 一份挂在任务上的文稿。
///
/// `text` 是从文件解析出来的一份暂存：智能断句 / 美化 / 行内编辑都会改它，
/// **保存**才写回文件。写回是显式动作（见 [`Self::save`]）：`.txt` 直写；
/// `.srt` 保留原序号与时间码，只换每条字幕的正文。
///
/// 这里**没有**「文稿第几版 / 字幕是哪一版打出来的」这类计数：这不是文稿编辑器，
/// 没有多轮改写要记账，进度由状态胶囊的 `打轴 8/8` 说完就够了。
#[derive(Debug, Clone)]
pub struct StagedTranscript {
    /// 规范化后的纯文本，**一行 = 一条字幕**。
    ///
    /// 私有是有意的：改写只能走 [`Self::set_text`] / [`Self::set_line`]。任务列表
    /// 每帧重绘一次、每行都要重问一次行数/字数/语速，这三个数由 `stats` 一次性算好
    /// 缓存着；留一个公开字段就等于留了一条「改了正文、缓存不重算」的路，而那条路
    /// 不报错，只是让整列任务一直显示旧的字数。
    text: String,
    /// 由 `text` 派生的缓存，见 [`Self::set_text`]。
    stats: oneasr_core::transcript::TextStats,
    /// 原始文件路径。文稿来自粘贴时为 `None`。
    pub path: Option<PathBuf>,
    /// 读进来的原始内容（一字未动）。`.srt` 回写时靠它保留序号与时间码。
    original: String,
    /// 最近一次读取 / 保存时的正文。与 `text` 不同 = 有未保存的修改。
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

    /// 正文。只读——要改走 [`Self::set_text`] / [`Self::set_line`]，那条路会顺带
    /// 重算缓存。
    pub fn text(&self) -> &str {
        &self.text
    }

    /// 有未保存的修改（智能断句 / 美化 / 行内编辑都会点亮它）。
    pub fn dirty(&self) -> bool {
        self.text != self.saved_text
    }

    /// 换掉整份文稿，并把行数/字数/语速重算一遍（断句 / 美化走这条）。
    pub fn set_text(&mut self, text: String) {
        self.stats = oneasr_core::transcript::text_stats(&text);
        self.text = text;
    }

    /// 改第 `index` 行（行内编辑提交时走这条）。行不存在就什么都不做。
    /// 断骨：不调 `set_text` 直接改 `self.text`，字数缓存就不会重算。
    pub fn set_line(&mut self, index: usize, value: String) {
        let mut lines: Vec<String> = self.text.lines().map(str::to_owned).collect();
        let Some(slot) = lines.get_mut(index) else {
            return;
        };
        *slot = value;
        self.set_text(lines.join("\n"));
    }

    /// 把当前正文写回源文件（`.txt` 直写；`.srt` 保留原时间轴，只换 cue 正文）。
    /// 不写临时副本、不静默失败：写不进去就把原因返回给状态栏。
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
        // `.srt` 回写后的内容就是新的原文：下次保存沿用这一版时间轴。
        self.original = payload;
        self.saved_text = self.text.clone();
        Ok(())
    }

    /// 文字量（不含空白）——卡片上的字数与密度校验共用。
    pub fn char_count(&self) -> usize {
        self.stats.chars
    }

    pub fn line_count(&self) -> usize {
        self.stats.lines
    }

    /// 语速：按文稿自己的书写系统计数（字/秒 或 词/秒）。
    ///
    /// 留着这个数是因为它守的是一种**不会报错**的错：文稿挂错文件时，强制对齐
    /// 照样给出一条看着正常、实则慢慢漂移的时间轴。判断在 core 里（那里能单测）。
    pub fn speech_rate(&self, audio_seconds: f64) -> Option<oneasr_core::transcript::SpeechRate> {
        self.stats.rate(audio_seconds)
    }
}

/// 把编辑后的正文写回一份 SRT：序号与时间码原样保留，每个 cue 的正文换成
/// 当前文本的对应行。
///
/// 行数对不上时**不猜**：智能断句会改变行数，那一版没有现成的时间轴可落，
/// 宁可返回错误让用户重新读取，也不把字幕写成“时间码一对应不上”的假对齐。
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
    /// 文稿屏显示哪一份：挂着的输入优先，其次才是转写结果。
    pub fn script(&self) -> Option<&StagedTranscript> {
        self.transcript.as_ref().or(self.output_transcript.as_ref())
    }

    /// 同上，可写版本：编辑/保存作用于「当前显示的那一份」。
    pub fn script_mut(&mut self) -> Option<&mut StagedTranscript> {
        if self.transcript.is_some() {
            self.transcript.as_mut()
        } else {
            self.output_transcript.as_mut()
        }
    }

    /// 已知时长（秒）。探针还没回来时是 None。
    pub fn duration_seconds(&self) -> Option<f64> {
        match self.duration {
            DurationState::Known(s) if s.is_finite() && s > 0.0 => Some(s),
            _ => None,
        }
    }

    /// Build a task; `language` is normalized to a catalog short id (e.g. `zh`).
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
            interrupted: false,
            resume_hint: None,
            stopping: false,
            error: None,
            queue_seq: None,
            output_file: None,
            timing: None,
            transcript: None,
            output_transcript: None,
        }
    }

    /// Set source language (normalized to a known catalog id).
    pub fn set_language(&mut self, language: impl AsRef<str>) {
        self.language = normalize_source_language(language.as_ref());
    }

    /// 绑定 / 解绑热词组（`None` = 不用热词）。
    pub fn set_hotword_group(&mut self, id: Option<String>) {
        self.hotword_group = id;
    }

    pub fn size_label(&self) -> String {
        format_bytes(self.size_bytes)
    }

    pub fn set_duration(&mut self, sec: Option<f64>) {
        self.duration = match sec {
            Some(s) if s.is_finite() && s >= 0.0 => DurationState::Known(s),
            _ => DurationState::Unknown,
        };
    }
}

fn new_id() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    format!("t{n}")
}

/// Monotonic queue sequence for FIFO start order.
pub fn next_queue_seq() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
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

/// 拖进来 / 粘贴进来的路径算不算媒体：问 core 那张唯一的表
/// （[`oneasr_core::media::media_kind`]），界面层不再列第二份扩展名。
pub(crate) fn is_media_path(path: &Path) -> bool {
    oneasr_core::media::media_kind(path) != oneasr_core::media::MediaKind::Other
}

/// Accept existing **media** files only (rejects `.srt` and other non-media).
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
    use std::path::Path;

    /// 保存 `.srt` 要把改过的正文写回文件，同时保留原时间码（契约 #34）。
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

    /// 断骨：把 `rewrite_srt` 改成直写 `text`，第一段的时间码断言变红。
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

    /// 行内编辑换掉一行后，字数缓存必须跟着正文走（不是旧的缓存）。
    /// 断骨：`set_line` 里不调 `set_text`（直接改 text），第二个断言变红。
    #[test]
    fn set_line_refreshes_the_cached_counts() {
        let core = oneasr_core::transcript::Transcript {
            text: "第一句\n第二句".into(),
            kind: oneasr_core::transcript::TranscriptKind::Plain,
            original: "第一句\n第二句".into(),
            encoding: None, // 测试里自己造的文字，没有字节层
        };
        let mut staged = StagedTranscript::from_core(&core, Some(PathBuf::from("a.txt")));
        assert!(!staged.dirty());
        let before = staged.char_count();
        staged.set_line(1, "第二句改长了很多".into());
        assert!(staged.dirty(), "改了正文却没标记未保存");
        assert!(staged.char_count() > before, "字数缓存没重算");
        assert!(staged.text().contains("第二句改长了很多"));
    }

    /// 耗时明细按到达顺序保留每阶段，总耗时用 core 的格式化规则。
    /// 断骨：把 `push_stage` 改成 `insert(0, ...)`，行序断言变红。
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
        // 100× 以上不保留小数：位数会撑破卡片，且这个量级的小数没有意义。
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

    /// 老短表漏掉的 .flv / .ts / .3gp 也是媒体：拖拽准入直接问 core，
    /// 「拖得进来、对话框却选不到」的那条缝不再由界面层两张表的状态决定。
    ///
    /// 断骨锚点：把 `is_media_path` 改回写死的 14 项短表（缺
    /// flv/ts/mpeg/mpg/wmv/3gp），下面三条断言立刻变红。
    #[test]
    fn is_media_path_accepts_the_whole_core_table() {
        for ext in ["flv", "ts", "3gp"] {
            let name = format!("x.{ext}");
            assert!(is_media_path(Path::new(&name)), "{name} 该被当成媒体");
        }
        assert!(!is_media_path(Path::new("x.txt")));
        // 逐条走一遍 core 的表：界面层不许比 core 少一个扩展名。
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

    /// `set_text` 必须把缓存一起换掉。
    ///
    /// 这三个数是**缓存**而不是每次现算的（任务列表每帧每行都要问一次），所以唯一
    /// 的失效点就是 `set_text`。漏了它，正文已经是断过句的、卡片上的行数字数却还是
    /// 旧的——不报错，只是永远对不上。这条测试就是钉住那个时刻。
    #[test]
    fn set_text_refreshes_the_cached_counts() {
        let mut st = staged("第一行。\n第二行。");
        assert_eq!((st.line_count(), st.char_count()), (2, 8));

        st.set_text("第一行。\n第二行。\n第三行。\n".to_string());
        assert_eq!(st.line_count(), 3, "末尾换行不算新行");
        assert_eq!(st.char_count(), 12);
        assert_eq!(st.text(), "第一行。\n第二行。\n第三行。\n");

        // 换成以拉丁为主：语速的计数单位随之从「字」变成「词」。
        st.set_text("one two three".to_string());
        assert_eq!(st.line_count(), 1);
        assert_eq!(st.char_count(), 11, "空格不算文字量");
        let rate = st.speech_rate(2.0).expect("rate");
        assert!((rate.per_second - 1.5).abs() < 1e-9, "3 词 / 2 秒");
        assert!(rate.spaced, "拉丁书写系统按词计");
    }

    /// 缓存出来的语速与 core 现算的逐项一致。
    ///
    /// `StagedTranscript` 现在只是 core `text_stats` 的一层壳，两条路径必须给出同
    /// 一个答案——否则界面上「文稿太密/太稀」的提示会跟密度校验里的数打架。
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
        // 0.0 字/秒 会被读成「文稿是空的」；没有时长就是**没有分母**，不显示。
        assert_eq!(staged("第一行。").speech_rate(0.0), None);
        let r = staged("字字字字")
            .speech_rate(2.0)
            .expect("4 chars over 2 s");
        assert!((r.per_second - 2.0).abs() < 1e-9, "{r:?}");
        assert!(!r.spaced, "中文按字算");
    }

    /// 英文文稿按词数——这就是那次误报的根：按字母数算，正常语速会掉进中文的
    /// 上限之外，卡片于是红着脸说「可能与音频不匹配」。
    #[test]
    fn an_english_transcript_reports_words_not_letters() {
        let st = staged("hello there my friend how are you doing tonight");
        let r = st.speech_rate(4.0).expect("9 words over 4 s");
        assert!(r.spaced, "latin must be counted per word");
        assert!((r.per_second - 9.0 / 4.0).abs() < 1e-9, "{r:?}");
        assert!(r.plausible(), "2.25 words/s is normal English");
    }
}

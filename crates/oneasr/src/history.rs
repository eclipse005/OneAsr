//! 转写历史：成功任务的一份本地副本。
//!
//! 为什么复制产物而不是只记路径：源文件或输出目录可能被移动、删除；历史导出的
//! 承诺是“以前跑过的东西还能再拿到”，所以副本放在 `{程序目录}/history/<条目>/`，
//! 不依赖原路径仍然存在。
//!
//! 只记成功任务（用户明确要求）：失败的任务没有产物，留在历史里也没有可导出的东西。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

const META_FILE: &str = "meta.json";
const FORMATS: [&str; 3] = ["srt", "txt", "ass"];

/// 一条历史记录（一个目录一份）。
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryEntry {
    pub id: String,
    pub created_at: String,
    pub day: String,
    pub name: String,
    pub stem: String,
    pub source: PathBuf,
    pub language: String,
    pub media_sec: f64,
    pub process_sec: f64,
    pub formats: Vec<String>,
    pub dir: PathBuf,
    pub has_timeline: bool,
    /// 当次输出的设置快照：手动导出用同一套 render 重新生成，不再复用旧文件。
    pub preset: String,
    pub script: String,
    pub beautify: bool,
    /// 这条是文稿对齐：历史目录里有 `transcript.txt`，重新渲染时作为断行来源。
    pub has_transcript: bool,
    /// 任务类型：`true` = 文稿对齐，`false` = 识别转写。
    pub alignment: bool,
    /// 这次用的识别档位（`Qwen3-ASR-0.6B-hf` 等）；老记录为空。
    pub asr_model: String,
    /// 这次用的对齐器（`omniASR-CTC-300M-v2-hf` 等）；老记录为空。
    pub aligner_model: String,
    /// 源文件字节数（老记录没有，这里为 0）。
    pub size_bytes: u64,
    /// 当次各阶段耗时 `(阶段名, 毫秒)`；老记录为空（不显示明细卡）。
    pub stages: Vec<(String, u64)>,
}

impl HistoryEntry {
    /// 这条记录能导出的格式（存储时实际复制到的格式）。
    pub fn formats(&self) -> BTreeSet<String> {
        self.formats.iter().cloned().collect()
    }
}

/// 按天分组，天按新到旧。返回 `(day, 当天的条目)`，条目保持传入顺序。
pub fn group_by_day<'a>(entries: &[&'a HistoryEntry]) -> Vec<(String, Vec<&'a HistoryEntry>)> {
    let mut groups: Vec<(String, Vec<&'a HistoryEntry>)> = Vec::new();
    for entry in entries {
        match groups.last_mut() {
            Some((day, list)) if *day == entry.day => list.push(entry),
            _ => groups.push((entry.day.clone(), vec![entry])),
        }
    }
    groups
}

/// 今天的日期（`YYYY-MM-DD`），给「今天 / 昨天」的判断用。
pub fn today() -> String {
    local_today()
}

/// `{程序目录}/history`。
pub fn root_dir() -> PathBuf {
    // `tasks/history`：和断点（tasks/work）、队列（tasks/index.json）同一棵树。
    oneasr_core::task::history_root(&oneasr_core::paths::data_dir())
}

/// 扫描历史目录；坏掉的 `meta.json` 跳过，不让一条坏记录拖垮整屏。
pub fn load_all(root: &Path) -> Vec<HistoryEntry> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut out: Vec<HistoryEntry> = entries
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| {
            let dir = e.path();
            let text = std::fs::read_to_string(dir.join(META_FILE)).ok()?;
            let value = serde_json::from_str::<Value>(&text).ok()?;
            entry_from_meta(&value, &dir)
        })
        .collect();
    out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    out
}

fn entry_from_meta(value: &Value, dir: &Path) -> Option<HistoryEntry> {
    let id = dir.file_name()?.to_string_lossy().into_owned();
    Some(HistoryEntry {
        id,
        created_at: value.get("created_at")?.as_str()?.to_owned(),
        day: value.get("day")?.as_str()?.to_owned(),
        name: value.get("name")?.as_str()?.to_owned(),
        stem: value.get("stem")?.as_str()?.to_owned(),
        source: PathBuf::from(value.get("source")?.as_str()?),
        language: value.get("language")?.as_str()?.to_owned(),
        media_sec: value
            .get("media_sec")
            .and_then(Value::as_f64)
            .unwrap_or(0.0),
        process_sec: value
            .get("process_sec")
            .and_then(Value::as_f64)
            .unwrap_or(0.0),
        formats: value
            .get("formats")?
            .as_array()?
            .iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect(),
        dir: dir.to_path_buf(),
        has_timeline: value
            .get("has_timeline")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        preset: value
            .get("preset")
            .and_then(Value::as_str)
            .unwrap_or("standard")
            .to_owned(),
        script: value
            .get("script")
            .and_then(Value::as_str)
            .unwrap_or("original")
            .to_owned(),
        beautify: value
            .get("beautify")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        has_transcript: value
            .get("has_transcript")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        alignment: value
            .get("alignment")
            .and_then(Value::as_bool)
            .unwrap_or_else(|| {
                value
                    .get("has_transcript")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            }),
        asr_model: value
            .get("asr_model")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        aligner_model: value
            .get("aligner_model")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        size_bytes: value.get("size_bytes").and_then(Value::as_u64).unwrap_or(0),
        stages: value
            .get("stages")
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .filter_map(|row| {
                        let pair = row.as_array()?;
                        let label = pair.first()?.as_str()?.to_owned();
                        let ms = pair.get(1)?.as_u64()?;
                        Some((label, ms))
                    })
                    .collect()
            })
            .unwrap_or_default(),
    })
}

/// 跑完一条成功任务后留一份历史。返回新条目（写失败只影响历史，不影响转写本身）。
pub fn record_success(
    task: &crate::app::task::Task,
    output: &Path,
    process_sec: f64,
    settings: &oneasr_core::Settings,
    root: &Path,
) -> Result<HistoryEntry, String> {
    let (day, clock) = local_now();
    let stem = task
        .path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| task.name.clone());
    let base = format!(
        "{}-{}",
        day.replace('-', "") + "-" + &clock.replace(':', ""),
        safe_stem(&stem)
    );
    let dir = unique_dir(root, &base);
    std::fs::create_dir_all(&dir).map_err(|e| format!("history dir: {e}"))?;

    // 产物按扩展名复制：CLI 把启用的格式写在主产物旁边，这里只拿真实存在的。
    let mut formats = Vec::new();
    for ext in FORMATS {
        let src = output.with_extension(ext);
        if src.is_file() {
            let target = dir.join(format!("{stem}.{ext}"));
            std::fs::copy(&src, &target).map_err(|e| format!("history copy: {e}"))?;
            formats.push(ext.to_owned());
        }
    }
    if formats.is_empty() {
        let _ = std::fs::remove_dir_all(&dir);
        return Err("history: no deliverable found next to the output".into());
    }

    let timeline = output.with_extension("timeline.json");
    let has_timeline = timeline.is_file();
    if has_timeline {
        std::fs::copy(&timeline, dir.join(format!("{stem}.timeline.json")))
            .map_err(|e| format!("history timeline: {e}"))?;
    }
    // 文稿对齐的原文：重新渲染时只有它能还原上次的断行。
    let input_text = task.transcript.as_ref().map(|s| s.text().to_owned());
    let has_transcript = input_text.is_some();
    if let Some(text) = &input_text {
        std::fs::write(dir.join("transcript.txt"), text)
            .map_err(|e| format!("history transcript: {e}"))?;
    }

    // 绝对路径，但不要 Windows 的扩展路径前缀（`canonicalize` 会带，显示很难看）。
    let source = std::path::absolute(&task.path).unwrap_or_else(|_| task.path.clone());
    let meta = json!({
        "v": 2,
        "created_at": format!("{day} {clock}"),
        "day": day,
        "name": task.name,
        "stem": stem,
        "source": source.display().to_string(),
        "language": task.language,
        "media_sec": task.duration_seconds().unwrap_or(0.0),
        "process_sec": process_sec,
        "formats": formats,
        "has_timeline": has_timeline,
        "preset": settings.subtitle_length_preset,
        "script": settings.text_script,
        "beautify": settings.subtitle_beautify,
        "has_transcript": has_transcript,
        "alignment": task.transcript.is_some(),
        "asr_model": settings.selected_asr_id().as_str(),
        "aligner_model": settings.selected_aligner_id().as_str(),
        "size_bytes": task.size_bytes,
        // 阶段耗时：与队列行同一份数据，历史里也要能展开看。
        "stages": task
            .timing
            .as_ref()
            .map(|t| t.stages.clone())
            .unwrap_or_default(),
    });
    std::fs::write(
        dir.join(META_FILE),
        serde_json::to_vec_pretty(&meta).unwrap(),
    )
    .map_err(|e| format!("history meta: {e}"))?;
    Ok(HistoryEntry {
        id: dir
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or(base),
        created_at: format!("{day} {clock}"),
        day,
        name: task.name.clone(),
        stem,
        source,
        language: task.language.clone(),
        media_sec: task.duration_seconds().unwrap_or(0.0),
        process_sec,
        formats,
        dir,
        has_timeline,
        preset: settings.subtitle_length_preset.clone(),
        script: settings.text_script.clone(),
        beautify: settings.subtitle_beautify,
        has_transcript,
        alignment: task.transcript.is_some(),
        asr_model: settings.selected_asr_id().as_str().to_owned(),
        aligner_model: settings.selected_aligner_id().as_str().to_owned(),
        size_bytes: task.size_bytes,
        stages: task
            .timing
            .as_ref()
            .map(|t| t.stages.clone())
            .unwrap_or_default(),
    })
}

/// 删除一条历史：界面删条目时连目录一起删（用户明确要求）。
pub fn delete(entry: &HistoryEntry) -> Result<(), String> {
    std::fs::remove_dir_all(&entry.dir).map_err(|e| format!("history delete: {e}"))
}

/// 选中的记录能导出哪些格式（并集）。
///
/// 有 timeline 的记录可以重新渲染出全部三种格式，不再受当时输出选项限制；
/// 没有 timeline 的旧记录才退回“存了什么给什么”。
pub fn available_formats(entries: &[&HistoryEntry]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for entry in entries {
        if entry.has_timeline {
            out.insert("srt".to_owned());
            out.insert("txt".to_owned());
            out.insert("ass".to_owned());
        } else {
            out.extend(entry.formats());
            if entry.formats.iter().any(|f| f == "srt" || f == "ass") {
                out.insert("txt".to_owned());
            }
        }
    }
    out
}

/// 导出结果：写成功几个、跳过几个（跳过的格式该条记录没有）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ExportReport {
    pub written: usize,
    pub skipped: usize,
}

/// 把选中的历史导出到 `dest`。
///
/// **统一一套逻辑**：有 timeline 就从 timeline 重新 render 请求的格式，和正常
/// 转写收尾用的是同一个 `oneasr_core::render`；不再“有旧文件就复制旧文件、
/// 没有就拿旧 SRT 当稿子”。只有没有 timeline 的旧记录才退回复制存量文件。
pub fn export(
    entries: &[HistoryEntry],
    formats: &BTreeSet<String>,
    dest: &Path,
) -> Result<ExportReport, String> {
    std::fs::create_dir_all(dest).map_err(|e| format!("export dir: {e}"))?;
    let mut report = ExportReport::default();
    for entry in entries {
        if entry.has_timeline {
            match render_formats(entry, formats) {
                Ok(outputs) => {
                    for (ext, text) in outputs {
                        let target = unique_target(dest, &entry.stem, &ext);
                        std::fs::write(&target, text).map_err(|e| format!("export write: {e}"))?;
                        report.written += 1;
                    }
                }
                Err(_) => report.skipped += formats.len(),
            }
            continue;
        }
        // 旧的、没有时间轴的记录：存量格式照旧复制，缺 TXT 从字幕提取。
        for format in formats {
            let source = entry.dir.join(format!("{}.{}", entry.stem, format));
            if source.is_file() {
                let target = unique_target(dest, &entry.stem, format);
                std::fs::copy(&source, &target).map_err(|e| format!("export copy: {e}"))?;
                report.written += 1;
                continue;
            }
            if format == "txt"
                && let Some(text) = derived_text(entry)
            {
                let target = unique_target(dest, &entry.stem, format);
                std::fs::write(&target, text).map_err(|e| format!("export write: {e}"))?;
                report.written += 1;
                continue;
            }
            report.skipped += 1;
        }
    }
    Ok(report)
}

/// 从历史里的 timeline 重新渲染一次（与正常转写收尾同一个 `render`）。
fn render_formats(
    entry: &HistoryEntry,
    formats: &BTreeSet<String>,
) -> Result<Vec<(String, String)>, String> {
    let timeline_path = entry.dir.join(format!("{}.timeline.json", entry.stem));
    let timeline = oneasr_core::read_timeline(&timeline_path)?;
    let transcript = if entry.has_transcript {
        Some(
            std::fs::read_to_string(entry.dir.join("transcript.txt"))
                .map_err(|e| format!("history transcript: {e}"))?,
        )
    } else {
        None
    };
    let want_srt = formats.contains("srt");
    let want_ass = formats.contains("ass");
    let rendered = oneasr_core::render(
        &timeline,
        &oneasr_core::RenderOptions {
            // 设置快照优先；没有快照的旧记录用 timeline 自己的 preset。
            preset: (!entry.preset.is_empty()).then(|| entry.preset.clone()),
            script: oneasr_core::TextScript::from_id(&entry.script),
            transcript,
            srt: want_srt,
            ass: want_ass,
            beautify: entry.beautify,
        },
    )?;
    let mut out = Vec::new();
    if let Some(srt) = rendered.srt {
        out.push(("srt".to_owned(), srt));
    }
    if let Some(ass) = rendered.ass {
        out.push(("ass".to_owned(), ass));
    }
    if formats.contains("txt") {
        let parts = rendered
            .sentences
            .translation_sentences
            .iter()
            .map(|sentence| sentence.text.as_str());
        out.push(("txt".to_owned(), oneasr_core::txt::body_from_parts(parts)));
    }
    Ok(out)
}

/// 从已存的 SRT / ASS 派生纯文本：格式缺失时也能导出 TXT。
fn derived_text(entry: &HistoryEntry) -> Option<String> {
    let srt = entry.dir.join(format!("{}.srt", entry.stem));
    if let Ok(raw) = std::fs::read_to_string(&srt) {
        return Some(text_from_srt(&raw));
    }
    let ass = entry.dir.join(format!("{}.ass", entry.stem));
    if let Ok(raw) = std::fs::read_to_string(&ass) {
        return Some(text_from_ass(&raw));
    }
    None
}

/// SRT → 每行一条字幕文本（去掉序号与时间码）。
pub fn text_from_srt(raw: &str) -> String {
    let normalized = raw
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let mut cues = Vec::new();
    for block in normalized.split("\n\n") {
        let lines: Vec<&str> = block
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect();
        if lines.is_empty() {
            continue;
        }
        let mut ix = 0;
        if lines[0].chars().all(|c| c.is_ascii_digit()) {
            ix = 1;
        }
        if lines.get(ix).is_some_and(|line| line.contains("-->")) {
            ix += 1;
        }
        let text = lines[ix..].join(" ");
        if !text.is_empty() {
            cues.push(text);
        }
    }
    cues.join("\n")
}

/// ASS → 每行一条字幕文本（`Dialogue:` 的第 10 个字段，去掉样式标签）。
pub fn text_from_ass(raw: &str) -> String {
    let mut cues = Vec::new();
    for line in raw.replace("\r\n", "\n").lines() {
        let Some(rest) = line.trim_start().strip_prefix("Dialogue:") else {
            continue;
        };
        let fields: Vec<&str> = rest.splitn(10, ',').collect();
        let Some(text) = fields.get(9) else {
            continue;
        };
        let text = text
            .replace("\\N", "\n")
            .replace("\\n", "\n")
            .replace("\\h", " ");
        cues.push(strip_ass_tags(&text));
    }
    cues.join("\n")
}

fn strip_ass_tags(text: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for ch in text.chars() {
        match ch {
            '{' => in_tag = true,
            '}' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.trim().to_owned()
}

/// 导出目标重名时加序号：`名称.txt` → `名称 (2).txt`，绝不覆盖。
fn unique_target(dest: &Path, stem: &str, ext: &str) -> PathBuf {
    let mut candidate = dest.join(format!("{stem}.{ext}"));
    let mut n = 2usize;
    while candidate.exists() {
        candidate = dest.join(format!("{stem} ({n}).{ext}"));
        n += 1;
    }
    candidate
}

fn unique_dir(root: &Path, base: &str) -> PathBuf {
    let mut candidate = root.join(base);
    let mut n = 2usize;
    while candidate.exists() {
        candidate = root.join(format!("{base}-{n}"));
        n += 1;
    }
    candidate
}

fn safe_stem(name: &str) -> String {
    let stem: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let stem = stem.trim_matches('-').to_owned();
    if stem.is_empty() {
        "history".into()
    } else {
        stem
    }
}

#[cfg(windows)]
fn local_now() -> (String, String) {
    use windows::Win32::Foundation::SYSTEMTIME;
    use windows::Win32::System::SystemInformation::GetLocalTime;
    // SAFETY: same contract as crashlog's `stamp` — fills a fresh POD from the OS clock.
    let st: SYSTEMTIME = unsafe { GetLocalTime() };
    (
        format!("{:04}-{:02}-{:02}", st.wYear, st.wMonth, st.wDay),
        format!("{:02}:{:02}:{:02}", st.wHour, st.wMinute, st.wSecond),
    )
}

#[cfg(windows)]
fn local_today() -> String {
    local_now().0
}

#[cfg(not(windows))]
fn local_today() -> String {
    local_now().0
}

#[cfg(not(windows))]
fn local_now() -> (String, String) {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let day = oneasr_core::stats::shift_days("1970-01-01", (secs / 86_400) as i64)
        .unwrap_or_else(|| "1970-01-01".into());
    let rem = secs % 86_400;
    (
        day,
        format!("{:02}:{:02}:{:02}", rem / 3600, (rem % 3600) / 60, rem % 60),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("oneasr-history-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    fn task(name: &str) -> crate::app::task::Task {
        crate::app::task::Task::from_path(name, "zh")
    }

    fn settings() -> oneasr_core::Settings {
        oneasr_core::Settings::default()
    }

    /// 一条最小但合法的 timeline：两个字，1.2 秒。
    fn timeline() -> oneasr_core::Timeline {
        oneasr_core::Timeline {
            version: oneasr_core::Timeline::VERSION,
            media: "sample.wav".into(),
            lang: "zh".into(),
            preset: "standard".into(),
            vad_speech_segments: vec![(0.0, 1.2)],
            words: vec![
                oneasr_core::TimelineWord {
                    text: "你好".into(),
                    start: 0.0,
                    end: 0.6,
                },
                oneasr_core::TimelineWord {
                    text: "世界".into(),
                    start: 0.6,
                    end: 1.2,
                },
            ],
        }
    }

    fn write_timeline(dir: &Path) {
        std::fs::write(
            dir.join("sample.timeline.json"),
            serde_json::to_vec(&timeline()).unwrap(),
        )
        .unwrap();
    }

    /// SRT / ASS 派生纯文本：去序号、时间码与样式标签，一条字幕一行。
    #[test]
    fn text_is_extracted_from_srt_and_ass() {
        let srt = "1\n00:00:00,020 --> 00:00:01,040\n嗯。\n\n2\n00:00:01,200 --> 00:00:02,500\n第二句。\n";
        assert_eq!(text_from_srt(srt), "嗯。\n第二句。");
        let ass = "[Events]\nFormat: Layer, Start, End, Style, Text\n\
                   Dialogue: 0,0:00:00.02,0:00:01.04,Default,,0,0,0,,{\\i1}嗯。\n\
                   Dialogue: 0,0:00:01.20,0:00:02.50,Default,,0,0,0,,第二句。\n";
        assert_eq!(text_from_ass(ass), "嗯。\n第二句。");
    }

    /// 产出一份历史副本，并能在重新扫描时读回来；删除时连目录一起删。
    #[test]
    fn a_successful_run_leaves_a_loadable_copy_that_delete_removes() {
        let root = temp_dir("record");
        let source_dir = root.join("src");
        std::fs::create_dir_all(&source_dir).unwrap();
        let output = source_dir.join("sample.srt");
        std::fs::write(&output, "1\n00:00:00,020 --> 00:00:01,040\n嗯。\n").unwrap();
        std::fs::write(source_dir.join("sample.txt"), "嗯。\n").unwrap();
        std::fs::write(source_dir.join("sample.timeline.json"), "{\"words\":[]}").unwrap();

        let entry = record_success(&task("sample.wav"), &output, 1.5, &settings(), &root).unwrap();
        assert!(entry.dir.join("sample.srt").is_file());
        assert!(entry.dir.join("sample.txt").is_file());
        assert!(entry.dir.join("sample.timeline.json").is_file());
        assert_eq!(entry.formats, vec!["srt", "txt"]);

        let loaded = load_all(&root);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].name, "sample.wav");
        assert_eq!(loaded[0].formats, vec!["srt", "txt"]);
        assert!(loaded[0].has_timeline);

        delete(&entry).unwrap();
        assert!(load_all(&root).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 导出统一走 timeline 重新 render：SRT / TXT / ASS 都是现生成的，不复制旧文件。
    #[test]
    fn export_regenerates_formats_from_the_timeline() {
        let root = temp_dir("export");
        let source_dir = root.join("src");
        std::fs::create_dir_all(&source_dir).unwrap();
        let output = source_dir.join("sample.srt");
        std::fs::write(&output, "1\n00:00:00,000 --> 00:00:01,200\n你好世界\n").unwrap();
        write_timeline(&source_dir);
        let entry = record_success(&task("sample.wav"), &output, 1.0, &settings(), &root).unwrap();

        let available = available_formats(&[&entry]);
        assert!(available.contains("srt"));
        assert!(available.contains("txt"));
        assert!(available.contains("ass"), "有 timeline 就能渲染 ASS");

        let dest = root.join("dest");
        let formats = BTreeSet::from(["srt".to_string(), "txt".to_string()]);
        let report = export(std::slice::from_ref(&entry), &formats, &dest).unwrap();
        assert_eq!(report.written, 2);
        assert_eq!(report.skipped, 0);
        let srt = std::fs::read_to_string(dest.join("sample.srt")).unwrap();
        assert_eq!(
            text_from_srt(&srt),
            "你好世界",
            "SRT 应重新生成而不是复制旧文件"
        );
        assert_eq!(
            std::fs::read_to_string(dest.join("sample.txt"))
                .unwrap()
                .trim_end(),
            "你好世界"
        );

        // 再导一次：同名不能覆盖，自动加序号。
        let report = export(&[entry], &formats, &dest).unwrap();
        assert_eq!(report.written, 2);
        assert!(dest.join("sample (2).srt").is_file());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 文稿对齐的历史：原文要存下来，重新渲染 SRT 时按它的断行出 cue。
    /// 断骨：不给 `render_formats` 传 transcript，输出会变成重新断句的一整条。
    #[test]
    fn aligned_history_regenerates_with_the_original_line_breaks() {
        let root = temp_dir("aligned");
        let source_dir = root.join("src");
        std::fs::create_dir_all(&source_dir).unwrap();
        let output = source_dir.join("sample.srt");
        std::fs::write(
            &output,
            "1
00:00:00,000 --> 00:00:01,200
你好
世界
",
        )
        .unwrap();
        write_timeline(&source_dir);

        let core = oneasr_core::transcript::Transcript {
            text: "你好
世界"
                .into(),
            kind: oneasr_core::transcript::TranscriptKind::Plain,
            original: "你好
世界"
                .into(),
            encoding: None, // 测试里自己造的文字，没有字节层
        };
        let mut task = task("sample.wav");
        task.transcript = Some(crate::app::task::StagedTranscript::from_core(&core, None));
        let entry = record_success(&task, &output, 1.0, &settings(), &root).unwrap();
        assert!(entry.has_transcript);
        assert_eq!(
            std::fs::read_to_string(entry.dir.join("transcript.txt")).unwrap(),
            "你好
世界"
        );

        let formats = BTreeSet::from(["srt".to_string()]);
        export(std::slice::from_ref(&entry), &formats, &root.join("dest")).unwrap();
        let srt = std::fs::read_to_string(root.join("dest/sample.srt")).unwrap();
        assert_eq!(
            text_from_srt(&srt),
            "你好
世界"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 有 timeline 就能把 ASS 现渲染出来：导出面板列出来，文件也要真的非空。
    /// 断骨：把 `derived_subtitle` 的 ass 分支删掉，导出会变成 skipped。
    #[test]
    fn ass_is_derived_from_the_stored_timeline() {
        let root = temp_dir("ass");
        let source_dir = root.join("src");
        std::fs::create_dir_all(&source_dir).unwrap();
        let output = source_dir.join("sample.srt");
        std::fs::write(
            &output,
            "1
00:00:00,000 --> 00:00:01,200
你好世界
",
        )
        .unwrap();
        write_timeline(&source_dir);
        let entry = record_success(&task("sample.wav"), &output, 1.0, &settings(), &root).unwrap();
        assert!(available_formats(&[&entry]).contains("ass"));

        let formats = BTreeSet::from(["ass".to_string()]);
        let dest = root.join("dest");
        let report = export(std::slice::from_ref(&entry), &formats, &dest).unwrap();
        assert_eq!(report.written, 1, "ASS 应该从 timeline 现渲染");
        let ass = std::fs::read_to_string(dest.join("sample.ass")).unwrap();
        assert!(ass.contains("[Events]"), "{ass}");
        assert!(ass.contains("Dialogue:"), "{ass}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 请求一个这条记录没有的格式：跳过并计数，不伪造时间轴。
    #[test]
    fn export_skips_formats_the_entry_does_not_have() {
        let root = temp_dir("skip");
        let source_dir = root.join("src");
        std::fs::create_dir_all(&source_dir).unwrap();
        let output = source_dir.join("sample.txt");
        std::fs::write(&output, "嗯。\n").unwrap();
        let entry = record_success(&task("sample.wav"), &output, 1.0, &settings(), &root).unwrap();
        let formats = BTreeSet::from(["srt".to_string()]);
        let report = export(&[entry], &formats, &root.join("dest")).unwrap();
        assert_eq!(report.written, 0);
        assert_eq!(report.skipped, 1);
        let _ = std::fs::remove_dir_all(&root);
    }
}

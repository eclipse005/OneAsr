use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Value, json};

const META_FILE: &str = "meta.json";

/// 一次任务实际时间轴来源的不可变快照（启动时按 `PipelinePlan` 生成）。
///
/// 不从当前设置反推：用户在跑完后改了默认模型或格式，历史里仍是那一跑的事实。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TimelineSourceSnapshot {
    /// 无需时间轴（例如仅输出 TXT）。
    None,
    /// 内置时间轴（转写模型自带时间戳）。
    Native,
    /// 外置时间轴模型（文稿任务固定为 CTC）。
    External {
        #[serde(serialize_with = "ser_aligner_id", deserialize_with = "de_aligner_id")]
        model: oneasr_core::ModelId,
    },
}

fn ser_aligner_id<S: Serializer>(id: &oneasr_core::ModelId, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(id.as_str())
}

fn de_aligner_id<'de, D: Deserializer<'de>>(d: D) -> Result<oneasr_core::ModelId, D::Error> {
    let raw = String::deserialize(d)?;
    oneasr_core::ModelId::try_parse_aligner(&raw)
        .ok_or_else(|| serde::de::Error::custom(format!("unknown aligner id: {raw}")))
}

/// 启动时冻结、随任务收尾一并交给历史落盘的快照（设置 + 时间轴来源）。
#[derive(Debug, Clone)]
pub(crate) struct RunHistorySnapshot {
    pub settings: oneasr_core::Settings,
    pub timeline_source: TimelineSourceSnapshot,
}

/// meta.json 中可缺席、可追加的时间轴来源字段：
/// 旧记录缺字段读作 `None`，写新记录时才落盘；绝不回写迁移旧文件。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryTimelineMeta {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline_source: Option<TimelineSourceSnapshot>,
}

pub fn timeline_source_for_plan(plan: &oneasr_core::PipelinePlan) -> TimelineSourceSnapshot {
    if !plan.wants_timed_output() {
        return TimelineSourceSnapshot::None;
    }
    match plan.timing() {
        oneasr_core::TimingSource::Native => TimelineSourceSnapshot::Native,
        oneasr_core::TimingSource::Aligner(id) => TimelineSourceSnapshot::External { model: id },
    }
}

pub fn timeline_source_from_meta(value: &Value) -> Option<TimelineSourceSnapshot> {
    serde_json::from_value::<HistoryTimelineMeta>(value.clone())
        .ok()
        .and_then(|m| m.timeline_source)
}

/// 读取某条历史落盘的时间轴来源；旧记录没有该字段时返回 `None`（只读不改盘）。
pub fn load_timeline_source(entry: &HistoryEntry) -> Option<TimelineSourceSnapshot> {
    let text = std::fs::read_to_string(entry.dir.join(META_FILE)).ok()?;
    let value = serde_json::from_str::<Value>(&text).ok()?;
    timeline_source_from_meta(&value)
}
const FORMATS: [&str; 5] = ["srt", "vtt", "txt", "ass", "lrc"];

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

    pub preset: String,
    pub script: String,
    pub beautify: bool,

    pub has_transcript: bool,

    pub alignment: bool,

    pub asr_model: String,

    pub aligner_model: String,

    pub size_bytes: u64,

    pub stages: Vec<(String, u64)>,
}

impl HistoryEntry {
    pub fn formats(&self) -> BTreeSet<String> {
        self.formats.iter().cloned().collect()
    }
}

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

pub fn today() -> String {
    local_today()
}

pub fn root_dir() -> PathBuf {
    oneasr_core::task::history_root(&oneasr_core::paths::data_dir())
}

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

pub fn record_success(
    task: &crate::app::task::Task,
    output: &Path,
    timeline_cache: Option<&Path>,
    process_sec: f64,
    settings: &oneasr_core::Settings,
    root: &Path,
    timeline_source: TimelineSourceSnapshot,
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

    let mut formats = Vec::new();
    for ext in FORMATS {
        // 只收这一跑请求的格式：输出旁同名的旧文件（源目录里留着的 txt 等）
        // 不是本次产出，扫进来会让历史条目混入别次运行的东西。
        let wanted = match ext {
            "srt" => settings.output_srt,
            "vtt" => settings.output_vtt,
            "txt" => settings.output_txt,
            "ass" => settings.output_ass,
            "lrc" => settings.output_lrc,
            _ => false,
        };
        if !wanted {
            continue;
        }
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

    // 时间轴只认本次任务传入的缓存：输出旁的 timeline.json 可能是旧跑残留，
    // 拿它充数会让条目里的字幕与时间轴不是一跑的产物。
    let timeline = timeline_cache.filter(|path| path.is_file());
    let has_timeline = timeline.is_some();
    if let Some(timeline) = timeline {
        std::fs::copy(timeline, dir.join(format!("{stem}.timeline.json")))
            .map_err(|e| format!("history timeline: {e}"))?;
    }

    let recorded_aligner = match timeline_source {
        TimelineSourceSnapshot::External { model } => model.as_str(),
        TimelineSourceSnapshot::None | TimelineSourceSnapshot::Native => "",
    };
    let input_text = task.transcript.as_ref().map(|s| s.text().to_owned());
    let has_transcript = input_text.is_some();
    if let Some(text) = &input_text {
        std::fs::write(dir.join("transcript.txt"), text)
            .map_err(|e| format!("history transcript: {e}"))?;
    }

    let source = std::path::absolute(&task.path).unwrap_or_else(|_| task.path.clone());
    let mut meta = json!({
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
        "aligner_model": recorded_aligner,
        "size_bytes": task.size_bytes,

        "stages": task
            .timing
            .as_ref()
            .map(|t| t.stages.clone())
            .unwrap_or_default(),
    });
    let extra = serde_json::to_value(HistoryTimelineMeta {
        timeline_source: Some(timeline_source),
    })
    .map_err(|e| format!("history timeline source: {e}"))?;
    if let (Some(obj), Value::Object(extra_obj)) = (meta.as_object_mut(), extra) {
        obj.extend(extra_obj);
    }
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
        aligner_model: recorded_aligner.to_owned(),
        size_bytes: task.size_bytes,
        stages: task
            .timing
            .as_ref()
            .map(|t| t.stages.clone())
            .unwrap_or_default(),
    })
}

pub fn delete(entry: &HistoryEntry) -> Result<(), String> {
    match std::fs::remove_dir_all(&entry.dir) {
        Ok(()) => Ok(()),
        // 目录本来就不在了（被外部清掉、旧记录等）：这一条已经不在磁盘上，
        // 视作删除成功，行才能从列表里清掉，不会变成删不掉的幽灵行。
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("history delete: {e}")),
    }
}

pub fn available_formats(entries: &[&HistoryEntry]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for entry in entries {
        if entry.has_timeline {
            out.insert("json".to_owned());
            out.insert("srt".to_owned());
            out.insert("vtt".to_owned());
            out.insert("txt".to_owned());
            out.insert("ass".to_owned());
            out.insert("lrc".to_owned());
        } else {
            out.extend(entry.formats());
            if entry
                .formats
                .iter()
                .any(|f| f == "srt" || f == "vtt" || f == "ass" || f == "lrc")
            {
                out.insert("txt".to_owned());
            }
        }
    }
    out
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExportReport {
    pub written: usize,
    pub skipped: usize,
    pub errors: Vec<String>,
}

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
                Err(err) => {
                    report.skipped += formats.len();
                    report.errors.push(err);
                }
            }
            continue;
        }

        for format in formats {
            if format == "json" {
                let source = entry.dir.join(format!("{}.timeline.json", entry.stem));
                if source.is_file() {
                    let target = unique_target(dest, &entry.stem, "json");
                    std::fs::copy(&source, &target).map_err(|e| format!("export copy: {e}"))?;
                    report.written += 1;
                } else {
                    report.skipped += 1;
                }
                continue;
            }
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
    let lrc_length_ms = (entry.media_sec.is_finite() && entry.media_sec > 0.0)
        .then(|| (entry.media_sec * 1000.0).round() as u64);
    let rendered = oneasr_core::render(
        &timeline,
        &oneasr_core::RenderOptions {
            preset: (!entry.preset.is_empty()).then(|| entry.preset.clone()),
            script: oneasr_core::TextScript::from_id(&entry.script),
            transcript,
            srt: want_srt,
            vtt: formats.contains("vtt"),
            ass: want_ass,
            lrc: formats.contains("lrc"),
            lrc_length_ms,
            json: formats.contains("json"),
            min_cue_duration_ms: Some(oneasr_core::timeline::DEFAULT_MIN_CUE_DURATION_MS),
            beautify: entry.beautify,
        },
    )?;
    let mut out = Vec::new();
    if let Some(srt) = rendered.srt {
        out.push(("srt".to_owned(), srt));
    }
    if let Some(vtt) = rendered.vtt {
        out.push(("vtt".to_owned(), vtt));
    }
    if let Some(ass) = rendered.ass {
        out.push(("ass".to_owned(), ass));
    }
    if let Some(lrc) = rendered.lrc
        && !lrc.trim().is_empty()
    {
        out.push(("lrc".to_owned(), lrc));
    }
    if let Some(json) = rendered.json {
        out.push(("json".to_owned(), json));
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

fn derived_text(entry: &HistoryEntry) -> Option<String> {
    ["srt", "vtt", "ass", "lrc"].into_iter().find_map(|ext| {
        let raw = std::fs::read(entry.dir.join(format!("{}.{ext}", entry.stem))).ok()?;
        Some(subtitle_text(&raw, ext))
    })
}

#[derive(Debug)]
pub struct HistoryPreview {
    pub lines: Vec<String>,
    pub truncated: bool,
    pub format: String,
}

pub fn can_open_in_editor(entry: &HistoryEntry) -> bool {
    if entry.has_timeline {
        return true;
    }
    ["srt", "vtt", "ass", "lrc"]
        .iter()
        .any(|ext| entry.dir.join(format!("{}.{ext}", entry.stem)).is_file())
}

fn subtitle_text(bytes: &[u8], ext: &str) -> String {
    let raw = oneasr_core::text_decode::decode(bytes)
        .map(|d| d.text)
        .unwrap_or_else(|_| String::from_utf8_lossy(bytes).into_owned());
    match ext {
        "srt" => text_from_srt(&raw),
        "ass" => text_from_ass(&raw),
        "lrc" => oneasr_core::subtitle::lrc::text_from_lrc(&raw),
        "vtt" => raw
            .replace("\r\n", "\n")
            .split("\n\n")
            .filter_map(|block| {
                let mut lines = block.lines();
                lines.find(|line| line.contains("-->"))?;
                Some(lines.map(str::trim).collect::<Vec<_>>().join(" "))
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ => raw,
    }
}

pub fn load_preview(entry: &HistoryEntry, max_lines: usize) -> Option<HistoryPreview> {
    use std::io::Read;
    const LIMIT: u64 = 16 * 1024;
    for ext in ["srt", "vtt", "ass", "lrc", "txt"] {
        let Ok(file) = std::fs::File::open(entry.dir.join(format!("{}.{ext}", entry.stem))) else {
            continue;
        };
        let clipped = file.metadata().ok()?.len() > LIMIT;
        let mut bytes = Vec::new();
        file.take(LIMIT).read_to_end(&mut bytes).ok()?;
        let text = subtitle_text(&bytes, ext);
        let mut cues = text.lines().map(str::trim).filter(|s| !s.is_empty());
        let lines = cues.by_ref().take(max_lines).map(str::to_owned).collect();
        return Some(HistoryPreview {
            lines,
            truncated: clipped || cues.next().is_some(),
            format: ext.to_uppercase(),
        });
    }
    None
}

pub fn read_plain_text(entry: &HistoryEntry) -> Option<String> {
    ["txt", "srt", "vtt", "ass", "lrc"]
        .into_iter()
        .find_map(|ext| {
            let bytes = std::fs::read(entry.dir.join(format!("{}.{ext}", entry.stem))).ok()?;
            Some(subtitle_text(&bytes, ext)).filter(|s| !s.trim().is_empty())
        })
}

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

    let st: SYSTEMTIME = unsafe { GetLocalTime() };
    (
        format!("{:04}-{:02}-{:02}", st.wYear, st.wMonth, st.wDay),
        format!("{:02}:{:02}:{:02}", st.wHour, st.wMinute, st.wSecond),
    )
}

pub(crate) fn local_today() -> String {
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

    const TEST_SOURCE: super::TimelineSourceSnapshot = super::TimelineSourceSnapshot::External {
        model: oneasr_core::ModelId::QwenAlignUltra,
    };

    fn task(name: &str) -> crate::app::task::Task {
        crate::app::task::Task::from_path(name, "zh")
    }

    fn settings() -> oneasr_core::Settings {
        oneasr_core::Settings::default()
    }

    fn timeline() -> oneasr_core::Timeline {
        oneasr_core::Timeline {
            version: oneasr_core::Timeline::VERSION,
            media: "sample.wav".into(),
            lang: "zh".into(),
            preset: "standard".into(),
            vad_speech_segments: vec![(0.0, 1.2)],
            vad_refine: false,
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

    #[test]
    fn preview_and_copy_follow_subtitle_formats() {
        let dir = temp_dir("preview");
        let mut e=entry_from_meta(&json!({"created_at":"","day":"","name":"run","source":"","stem":"run","language":"en","formats":[]}),&dir).unwrap();
        assert!(!can_open_in_editor(&e));
        for (ext, raw) in [
            ("txt", "one\n\ntwo"),
            ("ass", "Dialogue: 0,1,2,3,4,5,6,7,8,{\\b1}one\\Ntwo"),
            (
                "vtt",
                "WEBVTT\n\ncue-a\n00:00.000 --> 00:01.000\none\n\n00:01.000 --> 00:02.000\ntwo",
            ),
            (
                "srt",
                "1\n00:00:00,000 --> 00:00:01,000\none\n\n2\n00:00:01,000 --> 00:00:02,000\ntwo",
            ),
        ] {
            std::fs::write(dir.join(format!("run.{ext}")), raw).unwrap();
            let p = load_preview(&e, 1).unwrap();
            assert_eq!(p.format, ext.to_uppercase());
            assert_eq!(p.lines, ["one"]);
            assert!(p.truncated);
            assert!(!load_preview(&e, 2).unwrap().truncated);
            assert_eq!(can_open_in_editor(&e), ext != "txt");
            assert_eq!(
                read_plain_text(&e).unwrap().replace("\n\n", "\n"),
                "one\ntwo"
            );
            std::fs::remove_file(dir.join(format!("run.{ext}"))).unwrap();
        }
        std::fs::write(dir.join("run.txt"), "x".repeat(20000)).unwrap();
        let p = load_preview(&e, 5).unwrap();
        assert!(p.truncated);
        assert_eq!(p.lines[0].len(), 16384);
        assert_eq!(read_plain_text(&e).unwrap().len(), 20000);
        std::fs::write(dir.join("run.txt"), [0xff, 0x61, 0x80]).unwrap();
        assert!(load_preview(&e, 5).is_some());
        std::fs::write(
            dir.join("run.srt"),
            "1\n00:00:00,000 --> 00:00:01,000\npreview",
        )
        .unwrap();
        std::fs::write(dir.join("run.txt"), "copy").unwrap();
        assert_eq!(load_preview(&e, 5).unwrap().lines, ["preview"]);
        assert_eq!(read_plain_text(&e).as_deref(), Some("copy"));
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(load_preview(&e, 5).is_none());
        assert!(read_plain_text(&e).is_none());
        e.formats.push("vtt".into());
        assert!(
            !can_open_in_editor(&e),
            "磁盘上文件已不在，光格式清单写着 vtt 不算可编辑"
        );
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("run.vtt"),
            "WEBVTT\n\n00:00.000 --> 00:01.000\nrestored",
        )
        .unwrap();
        assert!(can_open_in_editor(&e), "文件回到磁盘后应恢复可编辑");
        e.formats.clear();
        e.has_timeline = true;
        assert!(can_open_in_editor(&e));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn lrc_only_entry_is_editable_previewable_and_exports_txt() {
        let root = temp_dir("lrc-history");
        let dir = root.join("entry");
        std::fs::create_dir_all(&dir).unwrap();
        let lrc = "[by:OneAsr]\n[length:00:10]\n[00:01.00]你好世界\n[00:05.50]第二句\n";
        std::fs::write(dir.join("song.lrc"), lrc).unwrap();
        let entry = entry_from_meta(
            &json!({
                "created_at": "2026-12-31 12:00:00",
                "day": "2026-12-31",
                "name": "song.mp3",
                "source": "",
                "stem": "song",
                "language": "zh",
                "formats": ["lrc"],
                "has_timeline": false
            }),
            &dir,
        )
        .unwrap();
        assert!(
            can_open_in_editor(&entry),
            "仅 LRC 的历史记录应可在编辑器打开"
        );
        assert!(
            available_formats(&[&entry]).contains("txt"),
            "仅 LRC 的历史记录也应支持导出 TXT"
        );
        let preview = load_preview(&entry, 5).expect("load lrc preview");
        assert_eq!(preview.format, "LRC");
        assert_eq!(preview.lines, vec!["你好世界", "第二句"]);
        assert_eq!(read_plain_text(&entry).as_deref(), Some("你好世界\n第二句"));

        let dest = root.join("dest");
        let formats = BTreeSet::from(["lrc".to_string(), "txt".to_string()]);
        let report = export(&[entry], &formats, &dest).expect("export lrc and txt");
        assert_eq!(report.written, 2);
        assert_eq!(report.skipped, 0);
        assert_eq!(std::fs::read_to_string(dest.join("song.lrc")).unwrap(), lrc);
        assert_eq!(
            std::fs::read_to_string(dest.join("song.txt")).unwrap(),
            "你好世界\n第二句"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn timeline_history_export_writes_lrc_length_and_skips_empty_lrc() {
        let root = temp_dir("lrc-timeline-export");
        let dir = root.join("entry");
        std::fs::create_dir_all(&dir).unwrap();
        write_timeline(&dir);
        let entry = entry_from_meta(
            &json!({
                "created_at": "2026-12-31 12:00:00",
                "day": "2026-12-31",
                "name": "sample.mp3",
                "source": "",
                "stem": "sample",
                "language": "zh",
                "media_sec": 95.6,
                "formats": ["lrc"],
                "has_timeline": true
            }),
            &dir,
        )
        .unwrap();
        let dest = root.join("dest");
        let report = export(&[entry], &BTreeSet::from(["lrc".to_string()]), &dest)
            .expect("export timeline lrc");
        assert_eq!(report.written, 1);
        assert_eq!(report.errors, Vec::<String>::new());
        let lrc = std::fs::read_to_string(dest.join("sample.lrc")).unwrap();
        assert!(lrc.starts_with("[by:OneAsr]\n[length:01:36]\n"), "{lrc}");

        // 仅含被美化剔除的尾随顿号时，render 返回 Ok 且 lrc 为空串；历史导出不得写出 0 字节 .lrc。
        let empty_dir = root.join("empty-entry");
        std::fs::create_dir_all(&empty_dir).unwrap();
        let mut empty_tl = timeline();
        empty_tl.words = vec![oneasr_core::TimelineWord {
            text: "、".into(),
            start: 0.0,
            end: 0.5,
        }];
        std::fs::write(
            empty_dir.join("sample.timeline.json"),
            serde_json::to_vec(&empty_tl).unwrap(),
        )
        .unwrap();
        let empty_entry = entry_from_meta(
            &json!({
                "created_at": "2026-12-31 12:00:00",
                "day": "2026-12-31",
                "name": "sample.mp3",
                "source": "",
                "stem": "sample",
                "language": "zh",
                "media_sec": 10.0,
                "beautify": true,
                "formats": [],
                "has_timeline": true
            }),
            &empty_dir,
        )
        .unwrap();
        let empty_dest = root.join("empty-dest");
        let empty_report = export(
            &[empty_entry],
            &BTreeSet::from(["lrc".to_string()]),
            &empty_dest,
        )
        .expect("empty timeline export");
        assert_eq!(empty_report.errors, Vec::<String>::new());
        assert_eq!(empty_report.written, 0, "空 LRC 不能落盘计数");
        assert!(!empty_dest.join("sample.lrc").exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn vtt_only_entry_exports_txt_without_skipping() {
        let root = temp_dir("vtt-txt");
        let dir = root.join("entry");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("run.vtt"),
            "WEBVTT\n\n00:00:00.000 --> 00:00:01.000\n你好世界\n",
        )
        .unwrap();
        let entry = entry_from_meta(
            &json!({
                "created_at": "2026-11-25 12:00:00",
                "day": "2026-11-25",
                "name": "run.mp4",
                "source": "",
                "stem": "run",
                "language": "zh",
                "formats": ["vtt"],
                "has_timeline": false
            }),
            &dir,
        )
        .unwrap();
        assert!(
            available_formats(&[&entry]).contains("txt"),
            "只有 VTT 的记录也承诺能导出 TXT"
        );
        let dest = root.join("dest");
        let formats = BTreeSet::from(["txt".to_string()]);
        let report = export(std::slice::from_ref(&entry), &formats, &dest).unwrap();
        assert_eq!(report.written, 1);
        assert_eq!(report.skipped, 0);
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert_eq!(
            std::fs::read_to_string(dest.join("run.txt"))
                .unwrap()
                .trim_end(),
            "你好世界"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn delete_treats_a_missing_directory_as_already_removed() {
        let root = temp_dir("missing-delete");
        let entry = entry_from_meta(
            &json!({
                "created_at": "2026-11-25 12:00:00",
                "day": "2026-11-25",
                "name": "gone.mp4",
                "source": "",
                "stem": "gone",
                "language": "zh",
                "formats": ["srt"]
            }),
            &root.join("missing-dir"),
        )
        .unwrap();
        assert!(delete(&entry).is_ok(), "目录已不存在时应视作已删除");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn timeline_render_failures_keep_their_reason() {
        let root = temp_dir("render-fail");
        let dir = root.join("entry");
        std::fs::create_dir_all(&dir).unwrap();
        let entry = entry_from_meta(
            &json!({
                "created_at": "2026-11-25 12:00:00",
                "day": "2026-11-25",
                "name": "broken.mp4",
                "source": "",
                "stem": "broken",
                "language": "zh",
                "formats": ["srt"],
                "has_timeline": true
            }),
            &dir,
        )
        .unwrap();
        let formats = BTreeSet::from(["srt".to_string()]);
        let report = export(&[entry], &formats, &root.join("dest")).unwrap();
        assert_eq!(report.written, 0);
        assert_eq!(report.skipped, 1);
        assert!(!report.errors.is_empty(), "失败原因必须留下来");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn text_is_extracted_from_srt_and_ass() {
        let srt = "1\n00:00:00,020 --> 00:00:01,040\n嗯。\n\n2\n00:00:01,200 --> 00:00:02,500\n第二句。\n";
        assert_eq!(text_from_srt(srt), "嗯。\n第二句。");
        let ass = "[Events]\nFormat: Layer, Start, End, Style, Text\n\
                   Dialogue: 0,0:00:00.02,0:00:01.04,Default,,0,0,0,,{\\i1}嗯。\n\
                   Dialogue: 0,0:00:01.20,0:00:02.50,Default,,0,0,0,,第二句。\n";
        assert_eq!(text_from_ass(ass), "嗯。\n第二句。");
    }

    #[test]
    fn plan_snapshot_covers_txt_json_native_external_and_transcript_ctc() {
        use oneasr_core::ModelId;
        use oneasr_core::settings::AsrTiming;

        // 仅 TXT：无需时间轴（即使模型自带内置时间轴）。
        let mut s = oneasr_core::Settings {
            output_srt: false,
            output_vtt: false,
            output_ass: false,
            output_json: false,
            output_txt: true,
            ..oneasr_core::Settings::default()
        };
        s.select_asr_model(ModelId::CohereTranscribe2B);
        s.set_asr_timing(ModelId::CohereTranscribe2B, AsrTiming::Builtin);
        let p = oneasr_core::PipelinePlan::for_transcribe(&s, &Default::default());
        assert_eq!(
            super::timeline_source_for_plan(&p),
            super::TimelineSourceSnapshot::None
        );

        // JSON-only + 内置时间轴：wants_timed=true 且来源 Native。
        s.output_txt = false;
        s.output_json = true;
        let p = oneasr_core::PipelinePlan::for_transcribe(&s, &Default::default());
        assert!(p.wants_timed_output());
        assert_eq!(
            super::timeline_source_for_plan(&p),
            super::TimelineSourceSnapshot::Native
        );

        // SRT + 外置 Ultra。
        s.output_json = false;
        s.output_srt = true;
        s.set_asr_timing(
            ModelId::CohereTranscribe2B,
            AsrTiming::Aligner(ModelId::QwenAlignUltra),
        );
        let p = oneasr_core::PipelinePlan::for_transcribe(&s, &Default::default());
        assert_eq!(
            super::timeline_source_for_plan(&p),
            super::TimelineSourceSnapshot::External {
                model: ModelId::QwenAlignUltra
            }
        );

        // 文稿任务：即使全局时间轴选 Ultra，计划固定 CTC。
        s.set_asr_timing(
            ModelId::CohereTranscribe2B,
            AsrTiming::Aligner(ModelId::QwenAlignUltra),
        );
        let tp = oneasr_core::PipelinePlan::for_transcript_with(&s);
        assert_eq!(
            super::timeline_source_for_plan(&tp),
            super::TimelineSourceSnapshot::External {
                model: ModelId::OmniAsrCtc300M
            }
        );
    }

    #[test]
    fn record_success_transcript_records_fixed_ctc_not_global_ultra() {
        use oneasr_core::ModelId;
        let root = temp_dir("transcript-ctc-source");
        let src = root.join("src");
        std::fs::create_dir_all(&src).unwrap();
        let out = src.join("script.srt");
        std::fs::write(&out, "1\n00:00:00,000 --> 00:00:01,000\n文稿\n").unwrap();
        let mut st = oneasr_core::Settings {
            output_srt: true,
            output_txt: false,
            ..oneasr_core::Settings::default()
        };
        st.select_aligner_model(ModelId::QwenAlignUltra);
        st.set_asr_timing(
            st.selected_asr_id(),
            oneasr_core::settings::AsrTiming::Aligner(ModelId::QwenAlignUltra),
        );
        let mut stask = task("script.wav");
        stask.transcript = Some(crate::app::task::StagedTranscript::from_core(
            &oneasr_core::transcript::Transcript {
                text: "文稿".into(),
                kind: oneasr_core::transcript::TranscriptKind::Plain,
                original: "文稿".into(),
                encoding: None,
            },
            None,
        ));
        let snap =
            super::timeline_source_for_plan(&oneasr_core::PipelinePlan::for_transcript_with(&st));
        assert_eq!(
            snap,
            super::TimelineSourceSnapshot::External {
                model: ModelId::OmniAsrCtc300M
            }
        );
        let entry = record_success(&stask, &out, None, 1.0, &st, &root, snap).unwrap();
        assert_eq!(super::load_timeline_source(&entry), Some(snap));
        let loaded = load_all(&root)
            .into_iter()
            .find(|e| e.id == entry.id)
            .expect("reload transcript entry");
        assert_eq!(
            super::load_timeline_source(&loaded),
            Some(super::TimelineSourceSnapshot::External {
                model: ModelId::OmniAsrCtc300M
            }),
            "文稿任务历史必须记 CTC，即使全局时间轴选了 Ultra"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn record_success_persists_snapshot_and_legacy_meta_is_read_only() {
        use oneasr_core::ModelId;
        let root = temp_dir("timeline-source-record");
        let src = root.join("src");
        std::fs::create_dir_all(&src).unwrap();

        let cases = [
            ("txt-only.wav", "txt", super::TimelineSourceSnapshot::None),
            (
                "native-srt.wav",
                "srt",
                super::TimelineSourceSnapshot::Native,
            ),
            (
                "ext-ultra.wav",
                "srt",
                super::TimelineSourceSnapshot::External {
                    model: ModelId::QwenAlignUltra,
                },
            ),
            (
                "ext-ctc.wav",
                "srt",
                super::TimelineSourceSnapshot::External {
                    model: ModelId::OmniAsrCtc300M,
                },
            ),
        ];
        for (name, ext, expected) in cases {
            let out = src.join(format!("{}.{}", name.replace(".wav", ""), ext));
            std::fs::write(&out, "1\n00:00:00,000 --> 00:00:01,000\n字\n").unwrap();
            if ext == "txt" {
                std::fs::write(&out, "纯文本\n").unwrap();
            }
            let s = oneasr_core::Settings {
                output_srt: ext == "srt",
                output_txt: ext == "txt",
                ..oneasr_core::Settings::default()
            };
            let mut task = task(name);
            task.duration = crate::app::task::DurationState::Known(1.0);
            let entry = record_success(&task, &out, None, 1.0, &s, &root, expected).unwrap();
            let loaded = load_all(&root)
                .into_iter()
                .find(|e| e.id == entry.id)
                .expect("重新加载该条历史");
            assert_eq!(super::load_timeline_source(&loaded), Some(expected));
            let raw: Value =
                serde_json::from_str(&std::fs::read_to_string(entry.dir.join(META_FILE)).unwrap())
                    .unwrap();
            assert_eq!(super::timeline_source_from_meta(&raw), Some(expected));
            match expected {
                super::TimelineSourceSnapshot::External { model } => {
                    assert_eq!(
                        raw["timeline_source"]["model"].as_str(),
                        Some(model.as_str()),
                        "外置模型在 meta 里按稳定 ModelId 记录"
                    );
                }
                _ => assert!(raw["timeline_source"].get("model").is_none()),
            }
        }

        // 文稿任务：全局配 Ultra，快照传实际计划的 CTC。
        let out = src.join("script.srt");
        std::fs::write(&out, "1\n00:00:00,000 --> 00:00:01,000\n文稿\n").unwrap();
        let mut st = oneasr_core::Settings::default();
        st.select_aligner_model(ModelId::QwenAlignUltra);
        let mut stask = task("script.wav");
        stask.transcript = Some(crate::app::task::StagedTranscript::from_core(
            &oneasr_core::transcript::Transcript {
                text: "文稿".into(),
                kind: oneasr_core::transcript::TranscriptKind::Plain,
                original: "文稿".into(),
                encoding: None,
            },
            None,
        ));
        let plan = oneasr_core::PipelinePlan::for_transcript_with(&st);
        let snap = super::timeline_source_for_plan(&plan);
        assert_eq!(
            snap,
            super::TimelineSourceSnapshot::External {
                model: ModelId::OmniAsrCtc300M
            }
        );
        let entry = record_success(&stask, &out, None, 1.0, &st, &root, snap).unwrap();
        assert_eq!(super::load_timeline_source(&entry), Some(snap));

        // 旧记录：手造不含 timeline_source 的 meta.json；读取不臆测、不改写原文件。
        let legacy_dir = root.join("20260101-000000-legacy");
        std::fs::create_dir_all(&legacy_dir).unwrap();
        let legacy_raw = serde_json::to_vec_pretty(&json!({
            "created_at": "2026-01-01 00:00:00",
            "day": "2026-01-01",
            "name": "legacy.wav",
            "stem": "legacy",
            "source": "/media/legacy.wav",
            "language": "zh",
            "formats": ["srt"],
            "aligner_model": "Qwen3-ForcedAligner-Ultra"
        }))
        .unwrap();
        std::fs::write(legacy_dir.join(META_FILE), &legacy_raw).unwrap();
        let loaded = load_all(&root);
        let legacy = loaded
            .iter()
            .find(|e| e.id == "20260101-000000-legacy")
            .unwrap();
        assert_eq!(super::load_timeline_source(legacy), None);
        assert_eq!(
            std::fs::read(legacy_dir.join(META_FILE)).unwrap(),
            legacy_raw,
            "兼容读取绝不回写迁移旧 meta.json"
        );
        assert_eq!(super::timeline_source_from_meta(&json!({})), None);
        let empty_meta = super::HistoryTimelineMeta::default();
        let ser = serde_json::to_value(&empty_meta).unwrap();
        assert!(
            ser.get("timeline_source").is_none(),
            "None 字段序列化时跳过"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn record_success_does_not_sweep_files_this_run_did_not_ask_for() {
        // 输出旁存在同名旧文件（比如源目录里上次留下的 txt、时间轴）不等于本次产出：
        // 没请求 txt 就不进历史；时间轴只认本次传入的缓存，不扫输出旁的旧文件。
        // 每个任务条目只装它自己这一跑的东西。
        let root = temp_dir("no-sweep");
        let source_dir = root.join("src");
        std::fs::create_dir_all(&source_dir).unwrap();
        let output = source_dir.join("sample.srt");
        std::fs::write(&output, "1\n00:00:00,000 --> 00:00:01,200\n你好世界\n").unwrap();
        std::fs::write(source_dir.join("sample.txt"), "上次留下的旧 txt\n").unwrap();
        write_timeline(&source_dir);
        // settings() 默认 output_txt=false：这一跑只要了 srt。
        let entry = record_success(
            &task("sample.wav"),
            &output,
            None,
            1.0,
            &settings(),
            &root,
            TEST_SOURCE,
        )
        .unwrap();
        assert_eq!(entry.formats, vec!["srt".to_string()]);
        assert!(
            !entry.dir.join("sample.txt").exists(),
            "没请求的 txt 不许扫进历史"
        );
        assert!(!entry.has_timeline, "没传缓存就不许拿输出旁的旧时间轴充数");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_successful_run_leaves_a_loadable_copy_that_delete_removes() {
        let root = temp_dir("record");
        let source_dir = root.join("src");
        std::fs::create_dir_all(&source_dir).unwrap();
        let output = source_dir.join("sample.srt");
        std::fs::write(&output, "1\n00:00:00,020 --> 00:00:01,040\n嗯。\n").unwrap();
        std::fs::write(source_dir.join("sample.txt"), "嗯。\n").unwrap();
        std::fs::write(source_dir.join("sample.timeline.json"), "{\"words\":[]}").unwrap();

        let mut s = settings();
        s.output_txt = true;
        let entry = record_success(
            &task("sample.wav"),
            &output,
            Some(&source_dir.join("sample.timeline.json")),
            1.5,
            &s,
            &root,
            TEST_SOURCE,
        )
        .unwrap();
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

    #[test]
    fn vtt_export_has_webvtt_header_and_dot_timestamps() {
        let root = temp_dir("export-vtt");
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
        let entry = record_success(
            &task("sample.wav"),
            &output,
            Some(&source_dir.join("sample.timeline.json")),
            1.0,
            &settings(),
            &root,
            TEST_SOURCE,
        )
        .unwrap();

        assert!(available_formats(&[&entry]).contains("vtt"));
        let dest = root.join("dest");
        let formats = BTreeSet::from(["vtt".to_string()]);
        let report = export(std::slice::from_ref(&entry), &formats, &dest).unwrap();
        assert_eq!(report.written, 1);
        let raw = std::fs::read_to_string(dest.join("sample.vtt")).unwrap();
        assert!(
            raw.starts_with(
                "WEBVTT

"
            ),
            "{raw}"
        );
        assert!(raw.contains("00:00:00.000 --> 00:00:01.200"), "{raw}");
        assert!(!raw.contains("00:00:00,000"), "VTT 用点号: {raw}");
    }

    #[test]
    fn json_export_renders_sentences_from_the_timeline() {
        let root = temp_dir("export-json");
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
        let entry = record_success(
            &task("sample.wav"),
            &output,
            Some(&source_dir.join("sample.timeline.json")),
            1.0,
            &settings(),
            &root,
            TEST_SOURCE,
        )
        .unwrap();

        assert!(available_formats(&[&entry]).contains("json"));
        let dest = root.join("dest");
        let formats = BTreeSet::from(["json".to_string()]);
        let report = export(std::slice::from_ref(&entry), &formats, &dest).unwrap();
        assert_eq!(report.written, 1);
        let exported = dest.join("sample.json");
        let raw = std::fs::read_to_string(&exported).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert!(
            parsed["segments"]
                .as_array()
                .is_some_and(|rows| !rows.is_empty()),
            "导出的 JSON 必须带切好的句子: {raw}"
        );
        assert!(
            parsed["segments"][0]["words"].as_array().is_some(),
            "词级时间挂在每句下面"
        );
        assert!(parsed["text"].is_string(), "整段文本在顶层");
    }

    #[test]
    fn export_regenerates_formats_from_the_timeline() {
        let root = temp_dir("export");
        let source_dir = root.join("src");
        std::fs::create_dir_all(&source_dir).unwrap();
        let output = source_dir.join("sample.srt");
        std::fs::write(&output, "1\n00:00:00,000 --> 00:00:01,200\n你好世界\n").unwrap();
        write_timeline(&source_dir);
        let entry = record_success(
            &task("sample.wav"),
            &output,
            Some(&source_dir.join("sample.timeline.json")),
            1.0,
            &settings(),
            &root,
            TEST_SOURCE,
        )
        .unwrap();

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

        let report = export(&[entry], &formats, &dest).unwrap();
        assert_eq!(report.written, 2);
        assert!(dest.join("sample (2).srt").is_file());
        let _ = std::fs::remove_dir_all(&root);
    }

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
            encoding: None,
        };
        let mut task = task("sample.wav");
        task.page = crate::app::task::TaskPageKind::Script;
        task.transcript = Some(crate::app::task::StagedTranscript::from_core(&core, None));
        let entry = record_success(
            &task,
            &output,
            Some(&source_dir.join("sample.timeline.json")),
            1.0,
            &settings(),
            &root,
            TEST_SOURCE,
        )
        .unwrap();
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
        let entry = record_success(
            &task("sample.wav"),
            &output,
            Some(&source_dir.join("sample.timeline.json")),
            1.0,
            &settings(),
            &root,
            TEST_SOURCE,
        )
        .unwrap();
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

    #[test]
    fn export_skips_formats_the_entry_does_not_have() {
        let root = temp_dir("skip");
        let source_dir = root.join("src");
        std::fs::create_dir_all(&source_dir).unwrap();
        let output = source_dir.join("sample.txt");
        std::fs::write(&output, "嗯。\n").unwrap();
        let mut s = settings();
        s.output_txt = true;
        let entry = record_success(
            &task("sample.wav"),
            &output,
            None,
            1.0,
            &s,
            &root,
            TEST_SOURCE,
        )
        .unwrap();
        let formats = BTreeSet::from(["srt".to_string()]);
        let report = export(&[entry], &formats, &root.join("dest")).unwrap();
        assert_eq!(report.written, 0);
        assert_eq!(report.skipped, 1);
        let _ = std::fs::remove_dir_all(&root);
    }
}

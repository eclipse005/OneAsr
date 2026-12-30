use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::asr::AsrError;
use crate::paths::media_stem;
use crate::settings::Settings;

pub const TASKS_DIR: &str = "tasks";

pub const INDEX_FILE: &str = "index.json";

pub const WORK_DIR: &str = "work";

pub const HISTORY_DIR: &str = "history";

pub const EXPORT_DIR: &str = "export";

const MANIFEST: &str = "manifest.json";
const JOURNAL: &str = "journal.jsonl";
const WAV: &str = "input_16k.wav";
const PLAN: &str = "plan.json";
const CHUNKS_DIR: &str = "chunks";
const ALIGNS_DIR: &str = "aligns";
const TIMINGS: &str = "timings.json";
const TIMINGS_LOCK: &str = "timings.lock";

pub fn tasks_root(data_root: &Path) -> PathBuf {
    data_root.join(TASKS_DIR)
}

pub fn index_path(data_root: &Path) -> PathBuf {
    tasks_root(data_root).join(INDEX_FILE)
}

pub fn work_root(data_root: &Path) -> PathBuf {
    tasks_root(data_root).join(WORK_DIR)
}

pub fn history_root(data_root: &Path) -> PathBuf {
    tasks_root(data_root).join(HISTORY_DIR)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskKind {
    Transcribe,

    Transcript,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageName {
    Chunk,

    Align,
}

impl StageName {
    fn dir(self) -> &'static str {
        match self {
            Self::Chunk => CHUNKS_DIR,
            Self::Align => ALIGNS_DIR,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct StageKey {
    pub stage: StageName,
    pub index: usize,
}

impl StageKey {
    pub fn chunk(index: usize) -> Self {
        Self {
            stage: StageName::Chunk,
            index,
        }
    }

    pub fn align(index: usize) -> Self {
        Self {
            stage: StageName::Align,
            index,
        }
    }

    fn relative(&self) -> String {
        format!("{}/{:04}.json", self.stage.dir(), self.index)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Producer {
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub backend: String,
    #[serde(default)]
    pub ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct JournalEntry {
    pub stage: StageName,
    pub index: usize,

    pub artifact: String,
    pub bytes: u64,

    pub digest: String,
    #[serde(default)]
    pub producer: Producer,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Manifest {
    v: u32,
    kind: TaskKind,
    source: String,
    size: u64,
    mtime: u64,
    #[serde(default)]
    duration_secs: Option<f64>,
    chunk_sec: u32,
    language: String,
    asr_model: String,
    aligner_model: String,

    #[serde(default, alias = "fluid_clean_mode")]
    clean_mode: bool,

    #[serde(default)]
    uses_native_timestamps: bool,
}

pub fn work_dir_name(source: &Path) -> String {
    let identity = source_identity(source);
    format!("{}-{}", media_stem(source), identity.hash)
}

#[derive(Debug)]
pub struct WorkStore {
    dir: PathBuf,
    manifest: Manifest,
    committed: BTreeMap<StageKey, JournalEntry>,
    /// 本实例尚未刷盘的耗时增量：按增量合并回磁盘，避免并发 WorkStore 互相覆盖总数。
    timings_delta: Timings,
}

impl Drop for WorkStore {
    fn drop(&mut self) {
        self.flush_timings();
    }
}

fn build_manifest(
    data_root: &Path,
    source: &Path,
    kind: TaskKind,
    settings: &Settings,
) -> (PathBuf, Manifest) {
    let identity = source_identity(source);
    // 文稿任务的对齐器钉死 CTC，与「打轴用哪个」无关；转写任务记生效的那个。
    let aligner = match kind {
        TaskKind::Transcript => Some(crate::plan::TRANSCRIPT_ALIGNER),
        TaskKind::Transcribe => settings.effective_aligner(),
    };
    let manifest = Manifest {
        v: 1,
        kind,
        source: identity.source.clone(),
        size: identity.size,
        mtime: identity.mtime,
        duration_secs: None,
        chunk_sec: settings.chunk_target_seconds_of(settings.selected_asr_id()),
        language: settings.language.clone(),
        asr_model: settings.selected_asr_id().as_str().to_owned(),
        aligner_model: aligner.map(|id| id.as_str().to_owned()).unwrap_or_default(),
        clean_mode: settings.clean_mode_of(settings.selected_asr_id())
            && settings.asr_supports_clean_mode(),
        uses_native_timestamps: kind == TaskKind::Transcribe && settings.uses_native_timestamps(),
    };
    let dir = work_root(data_root).join(format!("{}-{}", media_stem(source), identity.hash));
    (dir, manifest)
}

impl WorkStore {
    pub fn open(
        data_root: &Path,
        source: &Path,
        kind: TaskKind,
        settings: &Settings,
    ) -> Result<Self, AsrError> {
        let (dir, manifest) = build_manifest(data_root, source, kind, settings);
        fs::create_dir_all(&dir)?;

        let mut store = Self {
            dir,
            manifest,
            committed: BTreeMap::new(),
            timings_delta: Timings::default(),
        };
        if let Some(existing) = store.read_manifest() {
            if existing.same_inputs(&store.manifest) {
                store.manifest.duration_secs = existing.duration_secs;
            } else {
                crate::diagnostics::trace_log(format!(
                    "task: inputs changed, discarding {}",
                    store.dir.display()
                ));
                store.wipe();
                fs::create_dir_all(&store.dir)?;
            }
        } else if store.has_stale_artifacts() {
            crate::diagnostics::trace_log(format!(
                "task: manifest missing/corrupt, discarding stale {}",
                store.dir.display()
            ));
            store.wipe();
            fs::create_dir_all(&store.dir)?;
        }
        store.write_manifest();
        store.committed = store.read_and_repair_journal();
        Ok(store)
    }

    pub fn inspect(
        data_root: &Path,
        source: &Path,
        kind: TaskKind,
        settings: &Settings,
    ) -> Option<Self> {
        let (dir, mut manifest) = build_manifest(data_root, source, kind, settings);
        if !dir.is_dir() {
            return None;
        }
        let mut store = Self {
            dir,
            manifest: manifest.clone(),
            committed: BTreeMap::new(),
            timings_delta: Timings::default(),
        };
        let existing = store.read_manifest()?;
        if !existing.same_inputs(&manifest) {
            return None;
        }
        manifest.duration_secs = existing.duration_secs;
        store.manifest = manifest;
        store.committed = store.read_journal();
        Some(store)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn source(&self) -> &str {
        &self.manifest.source
    }

    pub fn kind(&self) -> TaskKind {
        self.manifest.kind
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.dir.join(rel)
    }

    fn read_manifest(&self) -> Option<Manifest> {
        let text = fs::read_to_string(self.path(MANIFEST)).ok()?;
        serde_json::from_str(&text).ok()
    }

    fn write_manifest(&self) {
        let Ok(text) = serde_json::to_vec_pretty(&self.manifest) else {
            return;
        };
        let _ = crate::media::write_atomic(&self.path(MANIFEST), &text);
    }

    fn wipe(&mut self) {
        self.timings_delta = Timings::default();
        let _ = fs::remove_dir_all(&self.dir);
    }

    pub fn finish(&mut self) {
        if keep_scratch() {
            self.flush_timings();
            return;
        }
        self.wipe();
    }

    pub fn wav(&self) -> PathBuf {
        self.path(WAV)
    }

    fn has_stale_artifacts(&self) -> bool {
        self.path(JOURNAL).exists()
            || self.path(PLAN).exists()
            || self.path(WAV).exists()
            || self.path("chunks").exists()
            || self.path("aligns").exists()
    }

    pub fn completed_wav(&self) -> Option<(PathBuf, f64)> {
        let wav = self.wav();
        if !wav.is_file() {
            return None;
        }
        let duration = crate::media::wav_duration_sec(&wav)?;
        if !duration.is_finite() || duration <= 0.0 {
            return None;
        }
        Some((wav, duration))
    }

    pub fn set_duration(&mut self, duration_secs: f64) {
        if self.manifest.duration_secs == Some(duration_secs) {
            return;
        }
        self.manifest.duration_secs = Some(duration_secs);
        self.write_manifest();
    }

    pub fn load_plan(&self) -> Option<PlanRecord> {
        let text = fs::read_to_string(self.path(PLAN)).ok()?;
        let plan: PlanRecord = serde_json::from_str(&text).ok()?;

        let duration_ok = self
            .manifest
            .duration_secs
            .is_none_or(|known| known == plan.duration_secs);
        if !duration_ok || plan.chunk_sec != self.manifest.chunk_sec {
            return None;
        }
        Some(plan)
    }

    pub fn save_plan(&self, plan: &PlanRecord) {
        let Ok(text) = serde_json::to_vec_pretty(plan) else {
            return;
        };
        let _ = crate::media::write_atomic(&self.path(PLAN), &text);
    }

    pub fn is_committed(&self, key: StageKey) -> bool {
        self.artifact(key).is_some()
    }

    pub fn artifact(&self, key: StageKey) -> Option<PathBuf> {
        self.verify_artifact_bytes(key).map(|(path, _)| path)
    }

    pub fn read_verified_bytes(&self, key: StageKey) -> Option<Vec<u8>> {
        self.verify_artifact_bytes(key).map(|(_, data)| data)
    }

    fn verify_artifact_bytes(&self, key: StageKey) -> Option<(PathBuf, Vec<u8>)> {
        let entry = self.committed.get(&key)?;
        let path = self.path(&entry.artifact);
        let bytes = fs::metadata(&path).ok()?.len();
        if bytes != entry.bytes {
            return None;
        }
        let data = fs::read(&path).ok()?;
        if data.len() as u64 != entry.bytes || digest(&data) != entry.digest {
            return None;
        }
        Some((path, data))
    }

    pub fn read_committed<T: for<'de> Deserialize<'de>>(&self, key: StageKey) -> Option<T> {
        let data = self.read_verified_bytes(key)?;
        serde_json::from_slice(&data).ok()
    }

    pub fn commit_bytes<T: Serialize>(
        &mut self,
        key: StageKey,
        record: &T,
        producer: &Producer,
    ) -> bool {
        let Ok(bytes) = serde_json::to_vec(record) else {
            return false;
        };
        let rel = key.relative();
        let path = self.path(&rel);
        if crate::media::write_atomic(&path, &bytes).is_err() {
            return false;
        }
        let entry = JournalEntry {
            stage: key.stage,
            index: key.index,
            artifact: rel,
            bytes: bytes.len() as u64,
            digest: digest(&bytes),
            producer: producer.clone(),
        };
        if !append_jsonl(&self.path(JOURNAL), &entry) {
            return false;
        }
        self.committed.insert(key, entry);
        true
    }

    pub fn committed_count(&self, stage: StageName) -> usize {
        let mut count = 0;
        while self.is_committed(StageKey {
            stage,
            index: count,
        }) {
            count += 1;
        }
        count
    }

    /// 持久化失效指定阶段 `>= from_index` 的已提交记录与产物文件。
    /// 重算前面任一分块时调用，防止新旧分块展开错位后静默复用旧对齐结果。
    /// 删除路径只由受信任的 `StageKey::relative()` 推导，不采信日志里的 `artifact` 字符串。
    pub fn clear_stage_from(
        &mut self,
        stage: StageName,
        from_index: usize,
    ) -> Result<(), AsrError> {
        let stale: Vec<StageKey> = self
            .committed
            .keys()
            .copied()
            .filter(|key| key.stage == stage && key.index >= from_index)
            .collect();
        if stale.is_empty() {
            return Ok(());
        }
        let mut kept = self.committed.clone();
        for key in &stale {
            kept.remove(key);
        }
        let mut text = String::new();
        for entry in kept.values() {
            let line = serde_json::to_string(entry)
                .map_err(|error| AsrError::Other(format!("serialize journal: {error}")))?;
            text.push_str(&line);
            text.push('\n');
        }
        if let Err(error) = crate::media::write_atomic(&self.path(JOURNAL), text.as_bytes()) {
            crate::diagnostics::trace_log(format!(
                "task: invalidate {stage:?}>={from_index} journal write failed: {error}"
            ));
            return Err(error.into());
        }
        self.committed = kept;
        for key in stale {
            let _ = fs::remove_file(self.path(&key.relative()));
        }
        Ok(())
    }

    fn has_timings_delta(&self) -> bool {
        !self.timings_delta.stages.is_empty() || self.timings_delta.attempts_ms > 0
    }

    fn read_timings_from_disk(&self) -> Timings {
        fs::read_to_string(self.path(TIMINGS))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    fn merge_timings(mut base: Timings, delta: &Timings) -> Timings {
        for (k, &v) in &delta.stages {
            *base.stages.entry(k.clone()).or_insert(0) += v;
        }
        base.attempts_ms = base.attempts_ms.saturating_add(delta.attempts_ms);
        base
    }

    pub fn add_stage_ms(&mut self, stage: &str, ms: u64) {
        if ms == 0 {
            return;
        }
        *self
            .timings_delta
            .stages
            .entry(stage.to_owned())
            .or_insert(0) += ms;
    }

    pub fn add_attempt_ms(&mut self, ms: u64) {
        if ms == 0 {
            return;
        }
        self.timings_delta.attempts_ms = self.timings_delta.attempts_ms.saturating_add(ms);
    }

    pub fn timings(&self) -> Timings {
        let base = self.read_timings_from_disk();
        if self.has_timings_delta() {
            Self::merge_timings(base, &self.timings_delta)
        } else {
            base
        }
    }

    pub fn flush_timings(&mut self) {
        if !self.has_timings_delta() || !self.dir.is_dir() {
            return;
        }
        let lock_file = match OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(self.path(TIMINGS_LOCK))
        {
            Ok(file) => file,
            Err(error) => {
                crate::diagnostics::trace_log(format!("task: timings lock open failed: {error}"));
                return;
            }
        };
        if let Err(error) = lock_file.lock() {
            crate::diagnostics::trace_log(format!("task: timings lock failed: {error}"));
            return;
        }
        let merged = Self::merge_timings(self.read_timings_from_disk(), &self.timings_delta);
        match serde_json::to_vec_pretty(&merged) {
            Ok(bytes) => match crate::media::write_atomic(&self.path(TIMINGS), &bytes) {
                Ok(()) => self.timings_delta = Timings::default(),
                Err(error) => {
                    crate::diagnostics::trace_log(format!("task: timings flush failed: {error}"))
                }
            },
            Err(error) => {
                crate::diagnostics::trace_log(format!("task: timings serialize failed: {error}"))
            }
        }
        drop(lock_file);
    }

    pub fn progress(&self) -> Option<Progress> {
        let plan = self.load_plan();
        let chunks = plan.as_ref().map(|p| p.chunks.len()).unwrap_or(0);
        let mut transcribed = 0usize;
        let mut segments = 0usize;
        while let Some(data) = self.read_verified_bytes(StageKey::chunk(transcribed)) {
            transcribed += 1;
            if let Ok(record) = serde_json::from_slice::<ChunkRecord>(&data) {
                segments += record.segments.len();
            }
        }
        let aligned = self.committed_count(StageName::Align);
        let has_wav = self.completed_wav().is_some();
        if chunks == 0 && transcribed == 0 && !has_wav {
            return None;
        }
        Some(Progress {
            chunks,
            transcribed,
            segments,
            aligned,
            has_wav,
        })
    }

    fn read_journal(&self) -> BTreeMap<StageKey, JournalEntry> {
        self.parse_journal().0
    }

    fn read_and_repair_journal(&self) -> BTreeMap<StageKey, JournalEntry> {
        let (entries, needs_repair) = self.parse_journal();
        if needs_repair {
            let mut clean = String::new();
            for entry in entries.values() {
                if let Ok(line) = serde_json::to_string(entry) {
                    clean.push_str(&line);
                    clean.push('\n');
                }
            }
            let _ = crate::media::write_atomic(&self.path(JOURNAL), clean.as_bytes());
        }
        entries
    }

    fn parse_journal(&self) -> (BTreeMap<StageKey, JournalEntry>, bool) {
        let Ok(raw) = fs::read_to_string(self.path(JOURNAL)) else {
            return (BTreeMap::new(), false);
        };
        let mut out = BTreeMap::new();
        let mut needs_repair = !raw.is_empty() && !raw.ends_with('\n');
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Ok(entry) = serde_json::from_str::<JournalEntry>(trimmed) else {
                needs_repair = true;
                break;
            };
            out.insert(
                StageKey {
                    stage: entry.stage,
                    index: entry.index,
                },
                entry,
            );
        }
        (out, needs_repair)
    }
}

impl Manifest {
    fn same_inputs(&self, other: &Self) -> bool {
        self.v == other.v
            && self.kind == other.kind
            && self.source == other.source
            && self.size == other.size
            && self.mtime == other.mtime
            && self.chunk_sec == other.chunk_sec
            && self.language == other.language
            && self.asr_model == other.asr_model
            && self.clean_mode == other.clean_mode
            && self.uses_native_timestamps == other.uses_native_timestamps
            && (self.uses_native_timestamps || self.aligner_model == other.aligner_model)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Timings {
    #[serde(default)]
    pub stages: BTreeMap<String, u64>,

    #[serde(default)]
    pub attempts_ms: u64,
}

impl Timings {
    pub fn stage(&self, key: &str) -> u64 {
        self.stages.get(key).copied().unwrap_or(0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub chunks: usize,

    pub transcribed: usize,

    pub segments: usize,

    pub aligned: usize,

    pub has_wav: bool,
}

impl Progress {
    pub fn is_empty(&self) -> bool {
        self.transcribed == 0 && self.aligned == 0 && !self.has_wav
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChunkRecord {
    pub i: usize,
    #[serde(default)]
    pub segments: Vec<ChunkSegment>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChunkSegment {
    pub start: f64,
    pub end: f64,
    pub text: String,
    pub lang: String,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<Vec<AlignToken>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlignRecord {
    pub i: usize,
    pub tokens: Vec<AlignToken>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub whole_span_fallback: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlignToken {
    pub t: String,
    pub s: f64,
    pub e: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanRecord {
    pub duration_secs: f64,
    pub chunk_sec: u32,
    pub chunks: Vec<(f32, f32)>,
    pub speech_segments: Vec<(f64, f64)>,
    pub multi_chunk: bool,
    /// 建计划时用的 VAD 精修开关；续跑沿用它，不看当前设置，避免半程两种流程。
    #[serde(default)]
    pub vad_refine: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QueuePageKind {
    Auto,
    Script,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueueRecord {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_kind: Option<QueuePageKind>,
    pub id: String,
    pub path: String,
    pub name: String,
    #[serde(default)]
    pub size_bytes: u64,
    #[serde(default)]
    pub duration_secs: Option<f64>,
    #[serde(default = "default_language")]
    pub language: String,
    #[serde(default)]
    pub hotword_group: Option<String>,
    #[serde(default)]
    pub transcript: Option<String>,
    #[serde(default)]
    pub output_file: Option<String>,

    #[serde(default = "default_status")]
    pub status: String,
    #[serde(default)]
    pub queue_seq: Option<u64>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asr_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aligner_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_timestamps: Option<bool>,
}

fn default_language() -> String {
    "zh".to_owned()
}

fn default_status() -> String {
    "pending".to_owned()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RestoredStatus {
    pub interrupted: bool,
}

impl QueueRecord {
    pub fn restored(&self) -> RestoredStatus {
        RestoredStatus {
            interrupted: self.status == "running",
        }
    }
}

pub fn load_index(data_root: &Path) -> Vec<QueueRecord> {
    let path = index_path(data_root);
    let Ok(text) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    let value: serde_json::Value = match serde_json::from_str(&text) {
        Ok(value) => value,
        Err(error) => {
            crate::diagnostics::trace_log(format!("queue index unreadable: {error}"));
            // 回退空队列之前先留样本：下一次 save 会覆盖原档，没有这份副本就无从恢复。
            crate::media::quarantine_corrupt(&path, text.as_bytes());
            return Vec::new();
        }
    };
    value
        .get("tasks")
        .and_then(|tasks| serde_json::from_value::<Vec<QueueRecord>>(tasks.clone()).ok())
        .unwrap_or_default()
}

pub fn save_index(data_root: &Path, records: &[QueueRecord]) {
    let path = index_path(data_root);
    if let Some(parent) = path.parent()
        && fs::create_dir_all(parent).is_err()
    {
        return;
    }
    let Ok(bytes) = serde_json::to_vec_pretty(&serde_json::json!({
        "v": 1,
        "tasks": records,
    })) else {
        return;
    };
    if let Err(error) = crate::media::write_atomic(&path, &bytes) {
        crate::diagnostics::trace_log(format!("queue index write failed: {error}"));
    }
}

pub fn finalize_history(
    store: &mut WorkStore,
    data_root: &Path,
    stamp: &str,
    manifest: &serde_json::Value,
    exports: &[PathBuf],
) -> std::io::Result<PathBuf> {
    let identity = source_identity(Path::new(store.source()));
    let dir = history_root(data_root).join(format!(
        "{stamp}-{}-{}",
        media_stem(Path::new(store.source())),
        identity.hash
    ));
    let export_dir = dir.join(EXPORT_DIR);
    fs::create_dir_all(&export_dir)?;
    for file in exports {
        if let Some(name) = file.file_name() {
            let target = export_dir.join(name);
            if let Err(error) = fs::copy(file, &target) {
                crate::diagnostics::trace_log(format!(
                    "history: copy {} failed: {error}",
                    file.display()
                ));
                return Err(error);
            }
        }
    }
    // manifest 必须最后写：拷贝中途退出只留一个没有 manifest 的目录，
    // 历史列表看不见它（半成品不可见），work 也还在可重试。
    let manifest_bytes = serde_json::to_vec_pretty(manifest)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    crate::media::write_atomic(&dir.join(MANIFEST), &manifest_bytes)?;
    store.finish();
    Ok(dir)
}

#[derive(Debug, Default)]
pub struct GcReport {
    pub removed: Vec<PathBuf>,
}

pub fn gc_work(data_root: &Path, keep: &[String], max_age: Duration, now: SystemTime) -> GcReport {
    let mut report = GcReport::default();
    let root = work_root(data_root);
    let Ok(entries) = fs::read_dir(&root) else {
        return report;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        if keep.contains(&name) {
            continue;
        }
        let age = fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|at| now.duration_since(at).ok())
            .unwrap_or_default();
        if age < max_age {
            continue;
        }
        if fs::remove_dir_all(&path).is_ok() {
            report.removed.push(path);
        }
    }
    report
}

struct Identity {
    source: String,
    size: u64,
    mtime: u64,
    hash: String,
}

fn source_identity(source: &Path) -> Identity {
    let absolute = std::path::absolute(source).unwrap_or_else(|_| source.to_path_buf());
    let meta = fs::metadata(&absolute).ok();
    let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
    let mtime = meta
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut hasher = Sha256::new();
    hasher.update(absolute.to_string_lossy().as_bytes());
    hasher.update(b"|");
    hasher.update(size.to_le_bytes());
    hasher.update(b"|");
    hasher.update(mtime.to_le_bytes());
    let hash: String = hasher
        .finalize()
        .iter()
        .take(6)
        .map(|b| format!("{b:02x}"))
        .collect();
    Identity {
        source: absolute.to_string_lossy().into_owned(),
        size,
        mtime,
        hash,
    }
}

pub(crate) fn keep_scratch() -> bool {
    matches!(
        std::env::var_os("ONEASR_KEEP_SCRATCH"),
        Some(v) if !v.is_empty() && v != "0"
    )
}

fn digest(bytes: &[u8]) -> String {
    let hash = Sha256::digest(bytes);
    hash.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

fn append_jsonl<T: Serialize>(path: &Path, record: &T) -> bool {
    let Ok(mut line) = serde_json::to_string(record) else {
        return false;
    };
    line.push('\n');
    let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) else {
        return false;
    };
    // sync_all：账本行必须在 commit_bytes 返回前落盘，否则断电丢行后
    // 产物与账本不一致只能靠重算兜底（贵且靠运气）。
    file.write_all(line.as_bytes()).is_ok() && file.sync_all().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "oneasr-task-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn source_file(dir: &Path) -> PathBuf {
        let path = dir.join("input.wav");
        fs::write(&path, b"test-source").unwrap();
        path
    }

    fn chunk(i: usize) -> ChunkRecord {
        ChunkRecord {
            i,
            segments: vec![ChunkSegment {
                start: i as f64,
                end: i as f64 + 1.0,
                text: format!("块 {i}"),
                lang: "zh".into(),
                words: None,
            }],
        }
    }

    fn align(i: usize) -> AlignRecord {
        AlignRecord {
            i,
            tokens: vec![AlignToken {
                t: format!("词 {i}"),
                s: i as f64,
                e: i as f64 + 1.0,
            }],
            whole_span_fallback: false,
        }
    }

    #[test]
    fn committed_units_survive_a_reopen() {
        let root = temp_dir("reopen");
        let source = source_file(&root);
        let mut store =
            WorkStore::open(&root, &source, TaskKind::Transcribe, &Settings::default()).unwrap();
        let producer = Producer::default();
        assert!(store.commit_bytes(StageKey::chunk(0), &chunk(0), &producer));
        assert!(store.commit_bytes(StageKey::chunk(1), &chunk(1), &producer));

        let reopened =
            WorkStore::open(&root, &source, TaskKind::Transcribe, &Settings::default()).unwrap();
        assert_eq!(reopened.committed_count(StageName::Chunk), 2);
        let record: ChunkRecord = reopened.read_committed(StageKey::chunk(1)).unwrap();
        assert_eq!(record.segments[0].text, "块 1");

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn truncated_artifact_is_not_reused() {
        let root = temp_dir("truncated");
        let source = source_file(&root);
        let mut store =
            WorkStore::open(&root, &source, TaskKind::Transcribe, &Settings::default()).unwrap();
        store.commit_bytes(StageKey::chunk(0), &chunk(0), &Producer::default());
        let path = store.artifact(StageKey::chunk(0)).unwrap();
        fs::write(&path, b"{\"i\":0").unwrap();
        assert!(store.artifact(StageKey::chunk(0)).is_none());
        assert_eq!(store.committed_count(StageName::Chunk), 0);

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn language_invalidates_the_work_store() {
        let root = temp_dir("fingerprint");
        let source = source_file(&root);
        let mut first = Settings::default();
        let mut store = WorkStore::open(&root, &source, TaskKind::Transcribe, &first).unwrap();
        store.commit_bytes(StageKey::chunk(0), &chunk(0), &Producer::default());

        first.language = "en".into();
        let wiped = WorkStore::open(&root, &source, TaskKind::Transcribe, &first).unwrap();
        assert_eq!(wiped.committed_count(StageName::Chunk), 0, "换语言必须作废");

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn asr_model_clean_mode_and_timestamps_invalidate_the_work_store() {
        let root = temp_dir("fingerprint_asr");
        let base_qwen = Settings {
            asr_model: crate::model::QWEN3_ASR_06B.into(),
            ..Settings::default()
        };
        let base_fluid = Settings {
            asr_model: crate::model::FLUID_SPEECH_PRO.into(),
            ..Settings::default()
        };

        type MutateCase<'a> = (&'static str, &'a Settings, fn(&mut Settings));
        let cases: [MutateCase<'_>; 3] = [
            ("asr_model", &base_qwen, |s| {
                s.asr_model = "Qwen3-ASR-1.7B-hf".into();
            }),
            ("clean_mode", &base_fluid, |s| s.clean_mode = true),
            ("uses_native_timestamps", &base_qwen, |s| {
                s.asr_model = crate::model::FLUID_SPEECH_PRO.into();
            }),
        ];

        for (label, base, mutate) in cases {
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).unwrap();
            let source = source_file(&root);
            let mut store = WorkStore::open(&root, &source, TaskKind::Transcribe, base).unwrap();
            store.commit_bytes(StageKey::chunk(0), &chunk(0), &Producer::default());
            assert_eq!(store.committed_count(StageName::Chunk), 1);

            let mut changed = base.clone();
            mutate(&mut changed);
            let reopened = WorkStore::open(&root, &source, TaskKind::Transcribe, &changed).unwrap();
            assert_eq!(
                reopened.committed_count(StageName::Chunk),
                0,
                "改动 {label} 必须作废断点"
            );
        }

        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let source = source_file(&root);
        let mut store = WorkStore::open(&root, &source, TaskKind::Transcribe, &base_qwen).unwrap();
        store.commit_bytes(StageKey::chunk(0), &chunk(0), &Producer::default());
        let mut qwen_clean = base_qwen.clone();
        qwen_clean.clean_mode = true;
        let kept = WorkStore::open(&root, &source, TaskKind::Transcribe, &qwen_clean).unwrap();
        assert_eq!(
            kept.committed_count(StageName::Chunk),
            1,
            "Qwen 不用清洗开关，改它不该作废断点"
        );

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn toggling_native_timestamps_invalidates_the_work_store() {
        let root = temp_dir("fingerprint_native_ts");
        let source = source_file(&root);
        let mut native = Settings {
            asr_model: crate::model::FLUID_SPEECH_PRO.into(),
            ..Settings::default()
        };

        let mut store = WorkStore::open(&root, &source, TaskKind::Transcribe, &native).unwrap();
        store.commit_bytes(StageKey::chunk(0), &chunk(0), &Producer::default());

        native.set_asr_timing(
            crate::model::ModelId::FluidSpeechPro,
            crate::settings::AsrTiming::Aligner(crate::model::ModelId::OmniAsrCtc300M),
        );
        let wiped = WorkStore::open(&root, &source, TaskKind::Transcribe, &native).unwrap();
        assert_eq!(
            wiped.committed_count(StageName::Chunk),
            0,
            "换时间轴来源必须作废"
        );

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn aligner_change_is_ignored_when_the_asr_owns_the_timeline() {
        let root = temp_dir("fingerprint_aligner_ignored");
        let source = source_file(&root);
        let mut native = Settings {
            asr_model: crate::model::FLUID_SPEECH_PRO.into(),
            ..Settings::default()
        };
        assert!(native.uses_native_timestamps());

        let mut store = WorkStore::open(&root, &source, TaskKind::Transcribe, &native).unwrap();
        store.commit_bytes(StageKey::chunk(0), &chunk(0), &Producer::default());

        // 原生时间轴下根本没有生效的对齐器，改全局对齐器字段不该作废。
        native.aligner_model = crate::model::OMNI_ASR_CTC_300M.into();
        let kept = WorkStore::open(&root, &source, TaskKind::Transcribe, &native).unwrap();
        assert_eq!(
            kept.committed_count(StageName::Chunk),
            1,
            "原生时间轴下换对齐模型不该作废"
        );

        native.set_asr_timing(
            crate::model::ModelId::FluidSpeechPro,
            crate::settings::AsrTiming::Aligner(crate::model::ModelId::OmniAsrCtc300M),
        );
        let mut relabel = WorkStore::open(&root, &source, TaskKind::Transcribe, &native).unwrap();
        relabel.commit_bytes(StageKey::chunk(0), &chunk(0), &Producer::default());
        native.set_asr_timing(
            crate::model::ModelId::FluidSpeechPro,
            crate::settings::AsrTiming::Aligner(crate::model::ModelId::QwenAlignUltra),
        );
        let wiped = WorkStore::open(&root, &source, TaskKind::Transcribe, &native).unwrap();
        assert_eq!(
            wiped.committed_count(StageName::Chunk),
            0,
            "外挂对齐时换对齐模型必须作废"
        );

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_transcript_task_fingerprints_ctc_no_matter_which_timeline_aligner_is_picked() {
        let root = temp_dir("fingerprint_transcript");
        let source = source_file(&root);
        // 打轴选的是 Qwen Ultra；文稿任务跑的是 CTC。
        let mut settings = Settings::default();
        settings.set_asr_timing(
            crate::model::ModelId::Qwen3Asr06B,
            crate::settings::AsrTiming::Aligner(crate::model::ModelId::QwenAlignUltra),
        );

        let mut store = WorkStore::open(&root, &source, TaskKind::Transcript, &settings).unwrap();
        store.commit_bytes(StageKey::align(0), &align(0), &Producer::default());
        assert_eq!(store.committed_count(StageName::Align), 1);

        // 换一个打轴对齐器：文稿任务的指纹不该变，断点照旧能续。
        settings.set_asr_timing(
            crate::model::ModelId::Qwen3Asr06B,
            crate::settings::AsrTiming::Aligner(crate::model::ModelId::OmniAsrCtc300M),
        );
        let kept = WorkStore::open(&root, &source, TaskKind::Transcript, &settings).unwrap();
        assert_eq!(
            kept.committed_count(StageName::Align),
            1,
            "文稿任务的时间轴来源是钉死的 CTC，换打轴对齐器不该作废它的断点"
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn inspect_is_read_only_and_never_wipes_mismatched_work_dir() {
        let root = temp_dir("inspect_read_only");
        let source = source_file(&root);
        let native = Settings {
            asr_model: crate::model::FLUID_SPEECH_PRO.into(),
            language: "en".into(),
            ..Settings::default()
        };

        assert!(
            WorkStore::inspect(&root, &source, TaskKind::Transcribe, &native).is_none(),
            "没有断点目录时 inspect 必须返回 None"
        );
        assert!(
            !work_root(&root).exists(),
            "inspect 绝不能为不存在的断点创建 work 目录"
        );

        let mut store = WorkStore::open(&root, &source, TaskKind::Transcribe, &native).unwrap();
        store.commit_bytes(StageKey::chunk(0), &chunk(0), &Producer::default());
        let sentinel = store.dir().join("chunk_5.wav");
        fs::write(&sentinel, b"active-chunk").unwrap();

        let mut mismatched = native.clone();
        mismatched.set_asr_timing(
            crate::model::ModelId::FluidSpeechPro,
            crate::settings::AsrTiming::Aligner(crate::model::ModelId::OmniAsrCtc300M),
        );
        assert!(
            WorkStore::inspect(&root, &source, TaskKind::Transcribe, &mismatched).is_none(),
            "指纹不一致时 inspect 必须返回 None"
        );
        assert!(
            sentinel.is_file(),
            "inspect 绝不能清空不匹配的断点目录或里面的临时 chunk wav"
        );

        let intact = WorkStore::inspect(&root, &source, TaskKind::Transcribe, &native)
            .expect("匹配设置应读回完好断点");
        assert_eq!(intact.committed_count(StageName::Chunk), 1);

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn touched_source_gets_its_own_work_dir() {
        let root = temp_dir("touch");
        let source = source_file(&root);
        let a = WorkStore::open(&root, &source, TaskKind::Transcribe, &Settings::default())
            .unwrap()
            .dir()
            .to_path_buf();
        fs::write(&source, b"test-source-changed").unwrap();
        let b = WorkStore::open(&root, &source, TaskKind::Transcribe, &Settings::default())
            .unwrap()
            .dir()
            .to_path_buf();
        assert_ne!(a, b);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn plan_is_rejected_when_duration_or_chunking_differs() {
        let root = temp_dir("plan");
        let source = source_file(&root);
        let mut store =
            WorkStore::open(&root, &source, TaskKind::Transcribe, &Settings::default()).unwrap();
        store.set_duration(10.0);
        store.save_plan(&PlanRecord {
            duration_secs: 10.0,
            chunk_sec: store.manifest.chunk_sec,
            chunks: vec![(0.0, 10.0)],
            speech_segments: vec![(0.0, 10.0)],
            multi_chunk: false,
            vad_refine: false,
        });
        assert!(store.load_plan().is_some());

        let mut stale = store.load_plan().unwrap();
        stale.duration_secs = 11.0;
        store.save_plan(&stale);
        assert!(store.load_plan().is_none());

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn finalize_moves_exports_into_history_and_drops_work() {
        let root = temp_dir("history");
        let source = source_file(&root);
        let mut store =
            WorkStore::open(&root, &source, TaskKind::Transcribe, &Settings::default()).unwrap();
        store.commit_bytes(
            StageKey::chunk(0),
            &chunk(0),
            &Producer {
                model: "Qwen3-ASR-0.6B-hf".into(),
                backend: "gpu".into(),
                ms: 1200,
            },
        );
        let output = root.join("out.srt");
        fs::write(&output, b"1\n00:00:00,000 --> 00:00:01,000\nhi\n").unwrap();

        let dir = finalize_history(
            &mut store,
            &root,
            "20261118-120000",
            &serde_json::json!({"name": "demo"}),
            std::slice::from_ref(&output),
        )
        .unwrap();
        assert!(dir.join(MANIFEST).is_file());
        assert!(dir.join(EXPORT_DIR).join("out.srt").is_file());
        assert!(!store.dir().exists(), "成功收尾必须删掉断点目录");

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn finalize_copy_failure_leaves_no_visible_manifest() {
        let root = temp_dir("history_partial");
        let source = source_file(&root);
        let mut store =
            WorkStore::open(&root, &source, TaskKind::Transcribe, &Settings::default()).unwrap();
        let missing = root.join("missing.srt");
        let identity = source_identity(&source);
        let dir = history_root(&root).join(format!(
            "20261118-130000-{}-{}",
            media_stem(&source),
            identity.hash
        ));

        let err = finalize_history(
            &mut store,
            &root,
            "20261118-130000",
            &serde_json::json!({"name": "demo"}),
            std::slice::from_ref(&missing),
        );
        assert!(err.is_err(), "缺源文件必须失败");
        assert!(
            !dir.join(MANIFEST).exists(),
            "拷贝失败不许留下可见的 manifest（半成品历史条目）"
        );
        assert!(store.dir().exists(), "失败必须保留 work 供重试");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn gc_keeps_referenced_and_fresh_work_dirs() {
        let root = temp_dir("gc");
        let a = root.join("input.wav");
        fs::write(&a, b"a").unwrap();
        let b = root.join("other.wav");
        fs::write(&b, b"b").unwrap();

        let kept = WorkStore::open(&root, &a, TaskKind::Transcribe, &Settings::default()).unwrap();
        let stale = WorkStore::open(&root, &b, TaskKind::Transcribe, &Settings::default()).unwrap();
        let stale_name = stale
            .dir()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let keep = vec![
            kept.dir()
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
        ];

        let later = SystemTime::now() + Duration::from_secs(30 * 24 * 3600);
        let report = gc_work(&root, &keep, Duration::from_secs(7 * 24 * 3600), later);
        assert!(report.removed.iter().any(|p| p.ends_with(&stale_name)));
        assert!(kept.dir().exists(), "队列里还有的任务不能被 GC");

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn reopen_keeps_the_recorded_duration() {
        let root = temp_dir("duration");
        let source = source_file(&root);
        let mut store =
            WorkStore::open(&root, &source, TaskKind::Transcribe, &Settings::default()).unwrap();
        store.set_duration(12.0);
        store.save_plan(&PlanRecord {
            duration_secs: 12.0,
            chunk_sec: store.manifest.chunk_sec,
            chunks: vec![(0.0, 12.0)],
            speech_segments: vec![(0.0, 12.0)],
            multi_chunk: false,
            vad_refine: false,
        });

        let reopened =
            WorkStore::open(&root, &source, TaskKind::Transcribe, &Settings::default()).unwrap();
        assert_eq!(reopened.manifest.duration_secs, Some(12.0), "时长要继承");
        assert!(reopened.load_plan().is_some(), "规划必须仍然有效");

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn corrupt_index_bytes_are_quarantined_on_load() {
        let root = temp_dir("index_corrupt");
        fs::create_dir_all(root.join(TASKS_DIR)).unwrap();
        fs::write(index_path(&root), b"{oops").unwrap();

        assert!(load_index(&root).is_empty(), "既有语义：坏档读回空队列");
        let backup = index_path(&root).with_file_name("index.json.corrupt");
        assert_eq!(
            fs::read(&backup).unwrap(),
            b"{oops",
            "损坏字节必须留一份样本，下次 save 才会覆盖原档"
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn queue_page_kind_wire_format() {
        let mut record: QueueRecord =
            serde_json::from_str(r#"{"id":"a","path":"a.wav","name":"a.wav"}"#).unwrap();
        assert_eq!(record.page_kind, None);
        assert!(
            serde_json::to_value(&record)
                .unwrap()
                .get("page_kind")
                .is_none()
        );
        for (page, name) in [
            (QueuePageKind::Script, "script"),
            (QueuePageKind::Auto, "auto"),
        ] {
            record.page_kind = Some(page);
            let json = serde_json::to_value(&record).unwrap();
            assert_eq!(json["page_kind"], name);
            assert_eq!(serde_json::from_value::<QueueRecord>(json).unwrap(), record);
        }
    }

    #[test]
    fn queue_index_restores_running_as_interrupted() {
        let root = temp_dir("index");
        let records = vec![
            QueueRecord {
                page_kind: None,
                id: "a".into(),
                path: "C:/a.mp4".into(),
                name: "a.mp4".into(),
                size_bytes: 1,
                duration_secs: Some(3.0),
                language: "zh".into(),
                hotword_group: None,
                transcript: None,
                output_file: None,
                status: "running".into(),
                queue_seq: None,
                asr_model: Some("Qwen3-ASR-0.6B-hf".into()),
                aligner_model: Some("Qwen3-ForcedAligner-Ultra".into()),
                native_timestamps: Some(false),
            },
            QueueRecord {
                page_kind: None,
                id: "b".into(),
                path: "C:/b.mp4".into(),
                name: "b.mp4".into(),
                size_bytes: 2,
                duration_secs: None,
                language: "en".into(),
                hotword_group: Some("g".into()),
                transcript: Some("C:/b.txt".into()),
                output_file: None,
                status: "queued".into(),
                queue_seq: Some(3),
                asr_model: None,
                aligner_model: None,
                native_timestamps: None,
            },
        ];
        save_index(&root, &records);
        let loaded = load_index(&root);
        assert_eq!(loaded, records);
        assert!(loaded[0].restored().interrupted, "running 必须识别成中断");
        assert!(!loaded[1].restored().interrupted, "queued 不是中断");

        std::fs::write(index_path(&root), b"{oops").unwrap();
        assert!(load_index(&root).is_empty());

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn progress_reports_the_resume_point() {
        let root = temp_dir("progress");
        let source = source_file(&root);
        let mut store =
            WorkStore::open(&root, &source, TaskKind::Transcribe, &Settings::default()).unwrap();
        assert!(store.progress().is_none(), "什么都没做时没有进度");

        store.set_duration(300.0);
        store.save_plan(&PlanRecord {
            duration_secs: 300.0,
            chunk_sec: store.manifest.chunk_sec,
            chunks: vec![
                (0.0, 60.0),
                (60.0, 120.0),
                (120.0, 180.0),
                (180.0, 240.0),
                (240.0, 300.0),
            ],
            speech_segments: vec![(0.0, 300.0)],
            multi_chunk: true,
            vad_refine: false,
        });
        for i in 0..2 {
            store.commit_bytes(StageKey::chunk(i), &chunk(i), &Producer::default());
        }
        store.commit_bytes(
            StageKey::align(0),
            &AlignRecord {
                i: 0,
                tokens: vec![AlignToken {
                    t: "词".into(),
                    s: 0.0,
                    e: 1.0,
                }],
                whole_span_fallback: false,
            },
            &Producer::default(),
        );

        let progress = store.progress().expect("有断点就有进度");
        assert_eq!(progress.chunks, 5);
        assert_eq!(progress.transcribed, 2);
        assert_eq!(progress.segments, 2);
        assert_eq!(progress.aligned, 1);
        assert!(!progress.is_empty());

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn journal_tolerates_a_truncated_last_line() {
        let root = temp_dir("journal");
        let source = source_file(&root);
        let mut store =
            WorkStore::open(&root, &source, TaskKind::Transcribe, &Settings::default()).unwrap();
        store.commit_bytes(StageKey::chunk(0), &chunk(0), &Producer::default());
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(store.dir().join(JOURNAL))
            .unwrap();
        file.write_all("{\"stage\":\"chunk\",\"index\":1".as_bytes())
            .unwrap();
        drop(file);

        let reopened =
            WorkStore::open(&root, &source, TaskKind::Transcribe, &Settings::default()).unwrap();
        assert_eq!(reopened.committed_count(StageName::Chunk), 1);

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn journal_repairs_truncated_tail_so_subsequent_commits_survive_reopen() {
        let root = temp_dir("journal-repair");
        let source = source_file(&root);
        let mut store =
            WorkStore::open(&root, &source, TaskKind::Transcribe, &Settings::default()).unwrap();
        store.commit_bytes(StageKey::chunk(0), &chunk(0), &Producer::default());
        {
            let mut file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(store.dir().join(JOURNAL))
                .unwrap();
            file.write_all(b"{\"stage\":\"chunk\",\"index\":1").unwrap();
        }

        let mut run2 =
            WorkStore::open(&root, &source, TaskKind::Transcribe, &Settings::default()).unwrap();
        assert_eq!(run2.committed_count(StageName::Chunk), 1);
        assert!(run2.commit_bytes(StageKey::chunk(1), &chunk(1), &Producer::default()));

        let run3 =
            WorkStore::open(&root, &source, TaskKind::Transcribe, &Settings::default()).unwrap();
        assert_eq!(
            run3.committed_count(StageName::Chunk),
            2,
            "修剪损坏尾行后再次提交的块在下次重开时必须完整保留"
        );

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn corrupt_manifest_wipes_stale_artifacts_on_open() {
        let root = temp_dir("corrupt-manifest");
        let source = source_file(&root);
        let mut store =
            WorkStore::open(&root, &source, TaskKind::Transcribe, &Settings::default()).unwrap();
        store.commit_bytes(StageKey::chunk(0), &chunk(0), &Producer::default());
        fs::write(store.dir().join(MANIFEST), b"{not valid json").unwrap();

        let reopened =
            WorkStore::open(&root, &source, TaskKind::Transcribe, &Settings::default()).unwrap();
        assert_eq!(
            reopened.committed_count(StageName::Chunk),
            0,
            "manifest 损坏时必须清空旧断点而不是静默复用"
        );

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn read_verified_bytes_and_progress_handle_corruption_truncation_and_malformed_json() {
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let root = temp_dir("verified-bytes");
        let _cleanup = Cleanup(root.clone());
        let source = source_file(&root);
        let mut store =
            WorkStore::open(&root, &source, TaskKind::Transcribe, &Settings::default()).unwrap();
        let c0 = chunk(0);
        let c1 = chunk(1);
        assert!(store.commit_bytes(StageKey::chunk(0), &c0, &Producer::default()));
        assert!(store.commit_bytes(StageKey::chunk(1), &c1, &Producer::default()));

        let raw0 = store
            .read_verified_bytes(StageKey::chunk(0))
            .expect("valid bytes");
        assert_eq!(serde_json::from_slice::<ChunkRecord>(&raw0).unwrap(), c0);
        let p = store.progress().expect("progress");
        assert_eq!(
            (p.transcribed, p.segments),
            (2, c0.segments.len() + c1.segments.len())
        );

        // 等长篡改 1 字节：长度不变但摘要必须拦截。
        let path1 = store.artifact(StageKey::chunk(1)).unwrap();
        let mut tampered = fs::read(&path1).unwrap();
        tampered[0] ^= 0x01;
        fs::write(&path1, &tampered).unwrap();
        assert!(store.read_verified_bytes(StageKey::chunk(1)).is_none());
        assert!(
            store
                .read_committed::<ChunkRecord>(StageKey::chunk(1))
                .is_none()
        );
        let p_tampered = store.progress().expect("progress stops at corrupted chunk");
        assert_eq!(
            (p_tampered.transcribed, p_tampered.segments),
            (1, c0.segments.len())
        );

        // 截断文件：同样必须返回 None。
        fs::write(&path1, &tampered[..tampered.len() / 2]).unwrap();
        assert!(store.read_verified_bytes(StageKey::chunk(1)).is_none());

        // 合法摘要但非 ChunkRecord JSON：read_verified_bytes 仍通过，progress 计入 transcribed 但不计段数。
        assert!(store.commit_bytes(
            StageKey::chunk(2),
            &"not-a-chunk-record",
            &Producer::default()
        ));
        let mut store2 =
            WorkStore::open(&root, &source, TaskKind::Transcribe, &Settings::default()).unwrap();
        let bad_json = serde_json::json!({"unexpected": true});
        assert!(store2.commit_bytes(StageKey::chunk(1), &bad_json, &Producer::default()));
        assert!(store2.read_verified_bytes(StageKey::chunk(1)).is_some());
        assert!(
            store2
                .read_committed::<ChunkRecord>(StageKey::chunk(1))
                .is_none()
        );
        let p_malformed = store2
            .progress()
            .expect("progress preserves verified count");
        assert_eq!(
            (p_malformed.transcribed, p_malformed.segments),
            (3, c0.segments.len())
        );
    }

    #[test]
    fn timings_are_cached_in_memory_and_flushed_on_drop_not_after_finish() {
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let root = temp_dir("timings-lazy");
        let _cleanup = Cleanup(root.clone());
        let source = source_file(&root);
        let work_dir = {
            let mut store =
                WorkStore::open(&root, &source, TaskKind::Transcribe, &Settings::default())
                    .unwrap();
            let dir = store.dir().to_path_buf();
            store.add_stage_ms("aligning", 120);
            store.add_stage_ms("aligning", 80);
            store.add_attempt_ms(55);
            assert!(
                !dir.join(TIMINGS).exists(),
                "add_stage_ms 不应每次都写盘 fsync timings.json"
            );
            let mem = store.timings();
            assert_eq!(mem.stage("aligning"), 200);
            assert_eq!(mem.attempts_ms, 55);
            dir
        };
        assert!(
            work_dir.join(TIMINGS).is_file(),
            "Drop 时必须把脏 timings 刷盘"
        );
        let mut reopened =
            WorkStore::open(&root, &source, TaskKind::Transcribe, &Settings::default()).unwrap();
        assert_eq!(reopened.timings().stage("aligning"), 200);
        assert_eq!(reopened.timings().attempts_ms, 55);

        // 并发双实例按增量合并，不互相覆盖总数。
        let mut other =
            WorkStore::open(&root, &source, TaskKind::Transcribe, &Settings::default()).unwrap();
        reopened.add_stage_ms("aligning", 30);
        other.add_stage_ms("aligning", 40);
        other.add_attempt_ms(10);
        reopened.flush_timings();
        other.flush_timings();
        assert_eq!(other.timings().stage("aligning"), 270);
        assert_eq!(other.timings().attempts_ms, 65);

        reopened.add_stage_ms("exporting", 10);
        reopened.wipe();
        drop(reopened);
        assert!(
            !work_dir.exists(),
            "wipe 删除 work 目录后 Drop 不得再把 timings.json 写回来"
        );
    }

    #[test]
    fn concurrent_flush_timings_preserves_all_deltas() {
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let root = temp_dir("timings-concurrent");
        let _cleanup = Cleanup(root.clone());
        let source = source_file(&root);
        let _seed =
            WorkStore::open(&root, &source, TaskKind::Transcribe, &Settings::default()).unwrap();

        let threads = 4usize;
        let rounds = 25usize;
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(threads));
        let mut handles = Vec::with_capacity(threads);
        for _ in 0..threads {
            let root = root.clone();
            let source = source.clone();
            let barrier = std::sync::Arc::clone(&barrier);
            handles.push(std::thread::spawn(move || {
                let mut store =
                    WorkStore::open(&root, &source, TaskKind::Transcribe, &Settings::default())
                        .unwrap();
                for _ in 0..rounds {
                    store.add_stage_ms("aligning", 1);
                    store.add_attempt_ms(1);
                    barrier.wait();
                    store.flush_timings();
                }
            }));
        }
        for handle in handles {
            handle.join().unwrap();
        }
        let check =
            WorkStore::open(&root, &source, TaskKind::Transcribe, &Settings::default()).unwrap();
        let expected = (threads * rounds) as u64;
        assert_eq!(check.timings().stage("aligning"), expected);
        assert_eq!(check.timings().attempts_ms, expected);
    }

    #[test]
    fn clear_stage_from_ignores_untrusted_artifact_and_propagates_write_error() {
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let root = temp_dir("clear-stage-safe");
        let _cleanup = Cleanup(root.clone());
        let source = source_file(&root);
        let outside = root.join("outside.txt");
        fs::write(&outside, b"keep").unwrap();

        let mut store =
            WorkStore::open(&root, &source, TaskKind::Transcribe, &Settings::default()).unwrap();
        let dir = store.dir().to_path_buf();
        let dummy = serde_json::json!({"ok": true});
        assert!(store.commit_bytes(StageKey::align(0), &dummy, &Producer::default()));
        let expected_artifact = dir.join(StageKey::align(0).relative());
        assert!(expected_artifact.is_file());

        // 篡改 journal 中的 artifact 路径，指向 work 目录外的文件。
        let traversal = Path::new("..").join("..").join("..").join("outside.txt");
        let journal_path = dir.join(JOURNAL);
        let raw = fs::read_to_string(&journal_path).unwrap();
        let mut entry: JournalEntry = serde_json::from_str(raw.trim()).unwrap();
        entry.artifact = traversal.to_string_lossy().into_owned();
        fs::write(
            &journal_path,
            format!("{}\n", serde_json::to_string(&entry).unwrap()),
        )
        .unwrap();

        let mut reopened =
            WorkStore::open(&root, &source, TaskKind::Transcribe, &Settings::default()).unwrap();
        reopened.clear_stage_from(StageName::Align, 0).unwrap();
        assert!(
            outside.is_file(),
            "clear_stage_from 不得依据日志 artifact 字段删除 work 目录外文件"
        );
        assert!(
            !expected_artifact.exists(),
            "clear_stage_from 仍应按 StageKey::relative() 清理真实对齐产物"
        );

        // 将 journal.jsonl 替换为目录以触发写盘失败：必须返回 Err 且保留内存提交态与文件。
        assert!(reopened.commit_bytes(StageKey::align(1), &dummy, &Producer::default()));
        let kept_artifact = dir.join(StageKey::align(1).relative());
        fs::remove_file(&journal_path).unwrap();
        fs::create_dir(&journal_path).unwrap();
        assert!(reopened.clear_stage_from(StageName::Align, 0).is_err());
        assert!(
            reopened.committed.contains_key(&StageKey::align(1)),
            "journal 写盘失败时不得清空内存中的已提交记录"
        );
        assert!(
            kept_artifact.is_file(),
            "journal 写盘失败时不得提前删除对齐产物"
        );
    }
}

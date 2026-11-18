//! 任务系统：断点（`tasks/work/`）、历史（`tasks/history/`）、队列（`tasks/index.json`）。
//!
//! 目录布局（都在 `data_root` 下，与 `models/` 同级）：
//!
//! ```text
//! tasks/
//! ├── index.json                     ← 队列的真相（活跃任务）
//! ├── work/<stem>-<hash8>/           ← 断点续跑：按源文件身份定目录
//! │   ├── manifest.json              ← 任务身份 + 指纹
//! │   ├── journal.jsonl              ← 完成账本（哪块/哪段已提交）
//! │   ├── input_16k.wav
//! │   ├── plan.json
//! │   ├── chunks/0000.json …
//! │   └── aligns/0000.json …
//! └── history/<stamp>-<stem>-<hash8>/
//!     ├── manifest.json              ← 历史记录（原 meta.json 的超集）
//!     └── export/                    ← 交付副本（SRT/TXT/ASS/timeline）
//! ```
//!
//! 两条硬规矩：
//!
//! 1. **产物可信与否只看账本**：文件在、账本没记录 = 重算（防半写）。
//! 2. **指纹只收"改变结果的输入"**：模型/设备不进指纹（谁处理的不关心），
//!    语言、热词上下文、输出设置进。
//!
//! `work/` 不是"当前任务的临时目录"，而是**未完成任务的产物池**：失败、取消、
//! 退出都会留着，下次同一个源文件进来直接续；成功收尾时整个目录删除。

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::asr::AsrError;
use crate::paths::media_stem;
use crate::settings::Settings;

/// `tasks/` 目录名。
pub const TASKS_DIR: &str = "tasks";
/// 队列文件（`tasks/index.json`）。
pub const INDEX_FILE: &str = "index.json";
/// 断点池（`tasks/work/`）。
pub const WORK_DIR: &str = "work";
/// 历史（`tasks/history/`）。
pub const HISTORY_DIR: &str = "history";
/// 历史里的交付副本子目录。
pub const EXPORT_DIR: &str = "export";

const MANIFEST: &str = "manifest.json";
const JOURNAL: &str = "journal.jsonl";
const WAV: &str = "input_16k.wav";
const PLAN: &str = "plan.json";
const CHUNKS_DIR: &str = "chunks";
const ALIGNS_DIR: &str = "aligns";
const TIMINGS: &str = "timings.json";

/// `{data_root}/tasks`。
pub fn tasks_root(data_root: &Path) -> PathBuf {
    data_root.join(TASKS_DIR)
}

/// `{data_root}/tasks/index.json`。
pub fn index_path(data_root: &Path) -> PathBuf {
    tasks_root(data_root).join(INDEX_FILE)
}

/// `{data_root}/tasks/work`。
pub fn work_root(data_root: &Path) -> PathBuf {
    tasks_root(data_root).join(WORK_DIR)
}

/// `{data_root}/tasks/history`。
pub fn history_root(data_root: &Path) -> PathBuf {
    tasks_root(data_root).join(HISTORY_DIR)
}

/// 这条任务是哪一种管线。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskKind {
    /// 普通转写（识别 → 打轴）。
    Transcribe,
    /// 挂了文稿：只打轴。
    Transcript,
}

/// 账本里记哪一类工作单元。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageName {
    /// 第 i 块转录。
    Chunk,
    /// 第 i 段对齐。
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

/// 一个完成单元的键：`(阶段, 序号)`。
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

    /// 产物相对路径：`chunks/0007.json` / `aligns/0003.json`。
    fn relative(&self) -> String {
        format!("{}/{:04}.json", self.stage.dir(), self.index)
    }
}

/// 谁产出了这一块：**不进指纹**，只用来追溯（换模型/换设备不影响复用）。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Producer {
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub backend: String,
    #[serde(default)]
    pub ms: u64,
}

/// 账本的一行。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct JournalEntry {
    pub stage: StageName,
    pub index: usize,
    /// 相对 work 目录的产物路径。
    pub artifact: String,
    pub bytes: u64,
    /// sha256 前 16 位，用来发现半截写。
    pub digest: String,
    #[serde(default)]
    pub producer: Producer,
}

/// 什么情况下这份断点还有效。
///
/// 全部字段都只描述**输入**；`duration_secs` 在转码后才有，先写 `None`。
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
}

/// 某个源文件对应的 work 目录名（`<stem>-<hash8>`）。
///
/// 界面在启动 GC 时要算出"哪些断点是队列里还活着的"，用的是同一个函数，
/// 不能各写一份哈希。
pub fn work_dir_name(source: &Path) -> String {
    let identity = source_identity(source);
    format!("{}-{}", media_stem(source), identity.hash)
}

/// 一条任务的断点目录。`open` 之后目录一定存在、manifest 一定对应当前设置。
#[derive(Debug)]
pub struct WorkStore {
    dir: PathBuf,
    manifest: Manifest,
    committed: BTreeMap<StageKey, JournalEntry>,
}

impl WorkStore {
    /// 打开（或新建）断点目录；指纹不匹配就把旧目录清掉重来。
    ///
    /// **注意**：manifest 里的 `asr_model` / `aligner_model` 只用于诊断展示，
    /// 不参与作废判断——换模型不该让已完成的块失效（`open` 只比较输入指纹）。
    pub fn open(
        data_root: &Path,
        source: &Path,
        kind: TaskKind,
        settings: &Settings,
    ) -> Result<Self, AsrError> {
        let identity = source_identity(source);
        let manifest = Manifest {
            v: 1,
            kind,
            source: identity.source.clone(),
            size: identity.size,
            mtime: identity.mtime,
            duration_secs: None,
            chunk_sec: settings.chunk_target_seconds_clamped(),
            language: settings.language.clone(),
            asr_model: settings.selected_asr_id().as_str().to_owned(),
            aligner_model: settings.selected_aligner_id().as_str().to_owned(),
        };
        let dir = work_root(data_root).join(format!("{}-{}", media_stem(source), identity.hash));
        fs::create_dir_all(&dir)?;

        let mut store = Self {
            dir,
            manifest,
            committed: BTreeMap::new(),
        };
        if let Some(existing) = store.read_manifest() {
            if existing.same_inputs(&store.manifest) {
                // 转码时长不在初始化参数里，必须从旧 manifest 继承——否则每次
                // 打开都把 `duration_secs` 抹成 null，`plan.json` 会被判成过期，
                // 续跑等于白续（2026-11-18 实测）。
                store.manifest.duration_secs = existing.duration_secs;
            } else {
                crate::diagnostics::trace_log(format!(
                    "task: inputs changed, discarding {}",
                    store.dir.display()
                ));
                store.wipe();
                fs::create_dir_all(&store.dir)?;
            }
        }
        store.write_manifest();
        store.committed = store.read_journal();
        Ok(store)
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
        let _ = write_atomic(&self.path(MANIFEST), &text);
    }

    fn wipe(&self) {
        let _ = fs::remove_dir_all(&self.dir);
    }

    /// 收尾（成功）：删掉整个断点目录（交付副本已经搬进 `history/`）。
    pub fn finish(&self) {
        if keep_scratch() {
            return;
        }
        self.wipe();
    }

    // ---- 转码 ----

    pub fn wav(&self) -> PathBuf {
        self.path(WAV)
    }

    /// 已完成的转码产物（存在且有可读时长）。
    pub fn completed_wav(&self) -> Option<(PathBuf, f64)> {
        let wav = self.wav();
        if !wav.is_file() {
            return None;
        }
        let duration = crate::media::wav_duration_sec(&wav)?;
        Some((wav, duration))
    }

    /// 记下转码时长（`plan.json` 的有效性靠它比较）。
    pub fn set_duration(&mut self, duration_secs: f64) {
        if self.manifest.duration_secs == Some(duration_secs) {
            return;
        }
        self.manifest.duration_secs = Some(duration_secs);
        self.write_manifest();
    }

    // ---- 分段规划 ----

    pub fn load_plan(&self) -> Option<PlanRecord> {
        let text = fs::read_to_string(self.path(PLAN)).ok()?;
        let plan: PlanRecord = serde_json::from_str(&text).ok()?;
        // 时长没记下来（老断点 / 上次被旧版本抹掉）不该让规划作废：只要分段时长
        // 一致，plan 里的块边界就仍然可用。时长一记为已知，就必须严格对上。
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
        let _ = write_atomic(&self.path(PLAN), &text);
    }

    // ---- 账本：完成单元 ----

    /// 这一块/这一段是否已经提交且产物完好。
    pub fn is_committed(&self, key: StageKey) -> bool {
        self.artifact(key).is_some()
    }

    /// 已提交的产物路径；文件丢失或大小/摘要不符都当作**没做过**。
    pub fn artifact(&self, key: StageKey) -> Option<PathBuf> {
        let entry = self.committed.get(&key)?;
        let path = self.path(&entry.artifact);
        let bytes = fs::metadata(&path).ok()?.len();
        if bytes != entry.bytes {
            return None;
        }
        let data = fs::read(&path).ok()?;
        if digest(&data) != entry.digest {
            return None;
        }
        Some(path)
    }

    /// 读已提交单元的 JSON 内容（解析失败也算没做过）。
    pub fn read_committed<T: for<'de> Deserialize<'de>>(&self, key: StageKey) -> Option<T> {
        let path = self.artifact(key)?;
        let text = fs::read_to_string(path).ok()?;
        serde_json::from_str(&text).ok()
    }

    /// 提交一个完成单元：先原子写产物，再记账本。
    ///
    /// 顺序不能反：账本是"可信"的唯一来源，先记账再写文件会留下
    /// 「账上说有、文件没有」的悬空记录。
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
        if let Some(parent) = path.parent()
            && fs::create_dir_all(parent).is_err()
        {
            return false;
        }
        if write_atomic(&path, &bytes).is_err() {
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

    /// 已连续完成的单元数（从 0 起，遇到缺口就停）。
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

    /// 每个已提交单元的产出者（历史 manifest 里做追溯）。
    pub fn producers(&self) -> Vec<(StageName, usize, Producer)> {
        self.committed
            .iter()
            .map(|(key, entry)| (key.stage, key.index, entry.producer.clone()))
            .collect()
    }

    /// 累计某个阶段的耗时（跨 attempt）。写盘很小，按块调用也没问题。
    pub fn add_stage_ms(&mut self, stage: &str, ms: u64) {
        if ms == 0 {
            return;
        }
        let mut timings = self.timings();
        *timings.stages.entry(stage.to_owned()).or_insert(0) += ms;
        self.save_timings(&timings);
    }

    /// 一次 attempt 收尾时累计整条任务的墙钟。
    pub fn add_attempt_ms(&mut self, ms: u64) {
        if ms == 0 {
            return;
        }
        let mut timings = self.timings();
        timings.attempts_ms = timings.attempts_ms.saturating_add(ms);
        self.save_timings(&timings);
    }

    pub fn timings(&self) -> Timings {
        fs::read_to_string(self.path(TIMINGS))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    fn save_timings(&self, timings: &Timings) {
        let Ok(bytes) = serde_json::to_vec_pretty(timings) else {
            return;
        };
        let _ = write_atomic(&self.path(TIMINGS), &bytes);
    }

    /// 这条断点"跑到哪了"——给界面在续跑前显示 `转写 2/5`，不用真的开跑。
    ///
    /// 计划还没落盘（转码完但没规划）时只报转码与块数 0；什么都没做就返回 `None`。
    pub fn progress(&self) -> Option<Progress> {
        let plan = self.load_plan();
        let chunks = plan.as_ref().map(|p| p.chunks.len()).unwrap_or(0);
        let transcribed = self.committed_count(StageName::Chunk);
        let segments = (0..transcribed)
            .filter_map(|i| self.read_committed::<ChunkRecord>(StageKey::chunk(i)))
            .map(|record| record.segments.len())
            .sum();
        let aligned = self.committed_count(StageName::Align);
        if chunks == 0 && transcribed == 0 && self.completed_wav().is_none() {
            return None;
        }
        Some(Progress {
            chunks,
            transcribed,
            segments,
            aligned,
            has_wav: self.completed_wav().is_some(),
        })
    }

    fn read_journal(&self) -> BTreeMap<StageKey, JournalEntry> {
        let Ok(file) = fs::File::open(self.path(JOURNAL)) else {
            return BTreeMap::new();
        };
        let mut out = BTreeMap::new();
        for line in BufReader::new(file).lines().map_while(Result::ok) {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            // 崩溃留下的半行：丢掉这一行之后不再相信任何后续内容。
            let Ok(entry) = serde_json::from_str::<JournalEntry>(trimmed) else {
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
        out
    }
}

impl Manifest {
    /// 只比较**输入**：模型/设备变了不算另一份任务。
    fn same_inputs(&self, other: &Self) -> bool {
        self.v == other.v
            && self.kind == other.kind
            && self.source == other.source
            && self.size == other.size
            && self.mtime == other.mtime
            && self.chunk_sec == other.chunk_sec
            && self.language == other.language
    }
}

/// 各阶段累计耗时（跨中断累加）。
///
/// 阶段名用 `AsrStage::key()` 的稳定英文名；值是该阶段**所有 attempt 加起来**
/// 的毫秒。转录/对齐每完成一块/一段就 +1 次，所以崩在第 7 块也不会丢掉前 6 块
/// 的耗时。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Timings {
    #[serde(default)]
    pub stages: BTreeMap<String, u64>,
    /// 整条任务的墙钟累计（每次 attempt 结束时加）。
    #[serde(default)]
    pub attempts_ms: u64,
}

impl Timings {
    pub fn stage(&self, key: &str) -> u64 {
        self.stages.get(key).copied().unwrap_or(0)
    }
}

/// 断点跑到哪了（界面在续跑前显示用）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    /// 计划里的块数（还没规划时为 0）。
    pub chunks: usize,
    /// 已完成的块数。
    pub transcribed: usize,
    /// 已完成的块一共产出多少段（对齐的分母）。
    pub segments: usize,
    /// 已完成的对齐段数。
    pub aligned: usize,
    /// 转码产物在不在。
    pub has_wav: bool,
}

impl Progress {
    /// 还没有任何可续的东西。
    pub fn is_empty(&self) -> bool {
        self.transcribed == 0 && self.aligned == 0 && !self.has_wav
    }
}

/// 一块音频的转写结果。
///
/// 一块**可能产出多段**：解码退化时会把这 60 秒对半切开重解（见
/// `recover_by_splitting`），于是同一个块号下会有 2–4 段。所以账本的单位是
/// **块**，产物里装的是这一块的若干段——续跑才不会因为"块里切过几刀"错位。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChunkRecord {
    pub i: usize,
    #[serde(default)]
    pub segments: Vec<ChunkSegment>,
}

/// 块里的一段（正常情况一块一段）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChunkSegment {
    pub start: f64,
    pub end: f64,
    pub text: String,
    pub lang: String,
}

/// 一段已完成的对齐。短键是为了长音频下的文件大小。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlignRecord {
    pub i: usize,
    pub tokens: Vec<AlignToken>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlignToken {
    pub t: String,
    pub s: f64,
    pub e: f64,
}

/// 分段规划产物：VAD 切出来的块与语音区间。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanRecord {
    pub duration_secs: f64,
    pub chunk_sec: u32,
    pub chunks: Vec<(f32, f32)>,
    pub speech_segments: Vec<(f64, f64)>,
    pub multi_chunk: bool,
}

// ── 队列持久化（tasks/index.json）───────────────────────────────

/// 队列里一行（落盘形态）。
///
/// 只存**任务身份与用户设置**，不存运行期状态：`status` 只有
/// `pending` / `queued` / `running` 三种会落盘，读回来一律归一到
/// 「待处理」，被中断的那一行单独标记。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueueRecord {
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
    /// `pending` / `queued` / `running`。
    #[serde(default = "default_status")]
    pub status: String,
    #[serde(default)]
    pub queue_seq: Option<u64>,
}

fn default_language() -> String {
    "zh".to_owned()
}

fn default_status() -> String {
    "pending".to_owned()
}

/// 读回来的状态：是否被中断（上次在跑），以及归一到「待处理」后的状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RestoredStatus {
    /// 上次退出时它正在跑 → 行要显示「中断」，按钮显示「继续」。
    pub interrupted: bool,
}

impl QueueRecord {
    /// 恢复语义：`running` 是中断，`queued` 退回待处理，`pending` 不动。
    ///
    /// 为什么 `running` 一定是中断：单实例串行，程序在跑的时候写下的
    /// `running` 只可能是上一次没善终留下的。
    pub fn restored(&self) -> RestoredStatus {
        RestoredStatus {
            interrupted: self.status == "running",
        }
    }
}

/// `{data_root}/tasks/index.json` 里读出来的队列；文件坏了当空队列。
pub fn load_index(data_root: &Path) -> Vec<QueueRecord> {
    let path = index_path(data_root);
    let Ok(text) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let value: serde_json::Value = match serde_json::from_str(&text) {
        Ok(value) => value,
        Err(error) => {
            crate::diagnostics::trace_log(format!("queue index unreadable: {error}"));
            return Vec::new();
        }
    };
    value
        .get("tasks")
        .and_then(|tasks| serde_json::from_value::<Vec<QueueRecord>>(tasks.clone()).ok())
        .unwrap_or_default()
}

/// 原子写队列；失败只写日志（下一次结构性变化会重写一遍）。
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
    if let Err(error) = write_atomic(&path, &bytes) {
        crate::diagnostics::trace_log(format!("queue index write failed: {error}"));
    }
}

// ── 历史落盘 ─────────────────────────────────────────────────────

/// 把一次成功的运行落到 `tasks/history/`：
///
/// 1. 建 `history/<stamp>-<stem>-<hash8>/`
/// 2. 写 `manifest.json`（任务身份 + 指纹摘要 + 产出者摘要，调用方补展示字段）
/// 3. 把交付文件复制进 `export/`
/// 4. 删除断点目录
///
/// 任何一步失败都不删断点——宁可多留一份，也不让用户丢了产物。
pub fn finalize_history(
    store: &WorkStore,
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
    let manifest_bytes = serde_json::to_vec_pretty(manifest)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    write_atomic(&dir.join(MANIFEST), &manifest_bytes)?;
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
    store.finish();
    Ok(dir)
}

// ── 垃圾回收 ─────────────────────────────────────────────────────

/// 回收报告：删了哪些目录。
#[derive(Debug, Default)]
pub struct GcReport {
    pub removed: Vec<PathBuf>,
}

/// 回收断点：**不在 `keep` 里**且超过 `max_age` 才删。
///
/// `keep` 是 `index.json` 里所有活跃任务的 work 目录名——队列里还有的任务，
/// 哪怕很老也不能动。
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

// ── 身份与工具 ───────────────────────────────────────────────────

struct Identity {
    source: String,
    size: u64,
    mtime: u64,
    hash: String,
}

/// 源文件身份：绝对路径 + 大小 + mtime。路径进散列，两个同名文件不串目录。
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

fn keep_scratch() -> bool {
    matches!(
        std::env::var_os("ONEASR_KEEP_SCRATCH"),
        Some(v) if !v.is_empty() && v != "0"
    )
}

fn digest(bytes: &[u8]) -> String {
    let hash = Sha256::digest(bytes);
    hash.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// 原子写：同目录临时文件 + rename，崩溃时不会留下半个文件。
fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    {
        let mut file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&tmp)?;
        file.write_all(bytes)?;
        file.flush()?;
    }
    fs::rename(&tmp, path)
}

/// 追加一行并刷盘；失败只影响这一条，不影响已经提交的历史。
fn append_jsonl<T: Serialize>(path: &Path, record: &T) -> bool {
    let Ok(mut line) = serde_json::to_string(record) else {
        return false;
    };
    line.push('\n');
    let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) else {
        return false;
    };
    file.write_all(line.as_bytes()).is_ok() && file.flush().is_ok()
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
            }],
        }
    }

    /// 提交过的单元能读回来，且数量按"从 0 起连续"计。
    #[test]
    fn committed_units_survive_a_reopen() {
        let root = temp_dir("reopen");
        let source = source_file(&root);
        let mut store =
            WorkStore::open(&root, &source, TaskKind::Transcribe, &Settings::default()).unwrap();
        let producer = Producer::default();
        assert!(store.commit_bytes(StageKey::chunk(0), &chunk(0), &producer));
        assert!(store.commit_bytes(StageKey::chunk(1), &chunk(1), &producer));

        // 重新打开 = 进程重启。
        let reopened =
            WorkStore::open(&root, &source, TaskKind::Transcribe, &Settings::default()).unwrap();
        assert_eq!(reopened.committed_count(StageName::Chunk), 2);
        let record: ChunkRecord = reopened.read_committed(StageKey::chunk(1)).unwrap();
        assert_eq!(record.segments[0].text, "块 1");

        fs::remove_dir_all(&root).unwrap();
    }

    /// 产物被截断 → 账本还在也不能复用（防半写）。
    ///
    /// 断骨：把 `artifact` 里的 size/digest 校验删掉，第二个断言会拿到 Some。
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

    /// 换语言 → 断点作废；换模型 → 复用（模型不进指纹）。
    ///
    /// 断骨：把 `same_inputs` 里的 `language` 比较删掉，第三个断言会看到旧块。
    #[test]
    fn language_invalidates_but_model_change_does_not() {
        let root = temp_dir("fingerprint");
        let source = source_file(&root);
        let mut first = Settings::default();
        let mut store = WorkStore::open(&root, &source, TaskKind::Transcribe, &first).unwrap();
        store.commit_bytes(StageKey::chunk(0), &chunk(0), &Producer::default());

        // 换模型：仍是同一份断点。
        first.asr_model = "Qwen3-ASR-1.7B-hf".into();
        let same = WorkStore::open(&root, &source, TaskKind::Transcribe, &first).unwrap();
        assert_eq!(same.committed_count(StageName::Chunk), 1, "换模型不该作废");

        // 换语言：输入变了，作废。
        first.language = "en".into();
        let wiped = WorkStore::open(&root, &source, TaskKind::Transcribe, &first).unwrap();
        assert_eq!(wiped.committed_count(StageName::Chunk), 0, "换语言必须作废");

        fs::remove_dir_all(&root).unwrap();
    }

    /// 源文件改动（大小/mtime 变）落进另一个断点目录。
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

    /// 规划绑在时长与分段时长上。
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
        });
        assert!(store.load_plan().is_some());

        let mut stale = store.load_plan().unwrap();
        stale.duration_secs = 11.0;
        store.save_plan(&stale);
        assert!(store.load_plan().is_none());

        fs::remove_dir_all(&root).unwrap();
    }

    /// 成功收尾：交付文件进 `history/<stamp>/export/`，断点目录消失。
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
            &store,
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

    /// GC 只删"不在队列里、且够老"的断点。
    ///
    /// 断骨：把 `keep` 判断删掉，第一条断言会看到被引用的目录也没了。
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

        // 用"未来的现在"制造 30 天年龄：不依赖目录 mtime 是否可写（Windows 不行）。
        let later = SystemTime::now() + Duration::from_secs(30 * 24 * 3600);
        let report = gc_work(&root, &keep, Duration::from_secs(7 * 24 * 3600), later);
        assert!(report.removed.iter().any(|p| p.ends_with(&stale_name)));
        assert!(kept.dir().exists(), "队列里还有的任务不能被 GC");

        fs::remove_dir_all(&root).unwrap();
    }

    /// 重开不能把转码时长抹掉（否则 plan 被判过期，续跑白续）。
    ///
    /// 断骨：把 `open` 里继承 `duration_secs` 的那行删掉，第二个断言变红。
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
        });

        let reopened =
            WorkStore::open(&root, &source, TaskKind::Transcribe, &Settings::default()).unwrap();
        assert_eq!(reopened.manifest.duration_secs, Some(12.0), "时长要继承");
        assert!(reopened.load_plan().is_some(), "规划必须仍然有效");

        fs::remove_dir_all(&root).unwrap();
    }

    /// 队列落盘/读回：running 是中断、queued 退回待处理。
    ///
    /// 断骨：把 `restored` 里的 `== "running"` 改成 `== "queued"`，
    /// 第一条断言会看到 interrupted=false。
    #[test]
    fn queue_index_restores_running_as_interrupted() {
        let root = temp_dir("index");
        let records = vec![
            QueueRecord {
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
            },
            QueueRecord {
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
            },
        ];
        save_index(&root, &records);
        let loaded = load_index(&root);
        assert_eq!(loaded, records);
        assert!(loaded[0].restored().interrupted, "running 必须识别成中断");
        assert!(!loaded[1].restored().interrupted, "queued 不是中断");

        // 坏文件当空队列，不 panic。
        std::fs::write(index_path(&root), b"{oops").unwrap();
        assert!(load_index(&root).is_empty());

        fs::remove_dir_all(&root).unwrap();
    }

    /// 续跑前的进度可以读出来（`转写 2/5`），不用真的开跑。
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

    /// 半截账本行不影响前面的记录。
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
}

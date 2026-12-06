use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use gpui_kit::*;
use oneasr_core::HotwordStore;
use oneasr_core::settings::Settings;

use crate::app::effects::AppEffects;
use crate::app::queue::QueueState;
use crate::app::session::{EventDecision, JobSession};
use crate::app::task::{Task, TaskStatus};
use crate::app::worker::{RunEvent, WorkerHandle, WorkerMsg};
use crate::app::{Msg, Notice, OneAsrApp, blocked_notice};
use crate::i18n::L;

/// 一条任务的结构化进度：文字仍走 `stage_text`，这里只多留算比例与剩余时间需要的数据。
#[derive(Debug, Clone)]
pub(crate) struct RunProgress {
    label: String,
    stage: &'static str,
    chunk: Option<(usize, usize)>,
    /// 当前阶段的起点。**只有阶段键真的变了才更新**：同一阶段里每块都重置它，
    /// 剩余时间就永远按「这一块刚开始」算（已用时间恒为 0）。
    stage_started: Instant,
    /// 最近一次阶段内进度被**观测到**的时刻（chunk 变了，或阶段换了）。
    ///
    /// 剩余时间只按这一段已用的时间外推，不读渲染时钟：进度在两次观测之间
    /// 不动，拿「现在」去减起点会让余量随等待时间一起涨，一次卡住的分块就能
    /// 把一分钟的活儿说成半小时。
    stage_seen: Instant,
}

/// 阶段内至少走完这么多才给剩余时间估计：第一块里通常还压着加载模型这类
/// 一次性开销，拿它外推会把整趟估成好几倍。
const MIN_STAGE_WITHIN: f32 = 0.15;

impl RunProgress {
    fn new(
        label: String,
        stage: &'static str,
        chunk: Option<(usize, usize)>,
        now: Instant,
    ) -> Self {
        Self {
            label,
            stage,
            chunk,
            stage_started: now,
            stage_seen: now,
        }
    }

    /// 吃进一条新的阶段事件：阶段键没变就原地更新，阶段起点保持不动；
    /// 阶段键变了才重算起点（同一阶段里的 chunk 推进不算「重新开始」）。
    fn advance(
        &mut self,
        label: String,
        stage: &'static str,
        chunk: Option<(usize, usize)>,
        now: Instant,
    ) {
        if self.stage != stage {
            self.stage = stage;
            self.stage_started = now;
            self.stage_seen = now;
        } else if chunk != self.chunk {
            self.stage_seen = now;
        }
        self.label = label;
        self.chunk = chunk;
    }

    /// 分块阶段内已走完的比例。只在「多块推进」时可信：`1/1` 是唯一那一块
    /// 已经做完，没有速度可外推；没有 chunk 的阶段（解码 / 加载 / 写出）也不给。
    fn chunk_ratio(&self) -> Option<f32> {
        match self.chunk {
            Some((done, total)) if total > 1 && done > 0 => {
                Some((done.min(total) as f32 / total as f32).clamp(0.0, 1.0))
            }
            _ => None,
        }
    }

    /// 剩余时间：只从**当前阶段**自己的速度外推。
    ///
    /// 为什么不用整趟比例：`fraction` 是加权值，前面的解码 / 加载阶段可能又慢又
    /// 几乎不涨比例（`converting` 只占 1%），拿整趟已用时间去除它，一分钟的活儿
    /// 能被说成半小时。这里只看当前阶段：阶段内走完 `within` 用了多久，剩下的就
    /// 按同一速度外推；阶段之后的收尾按剩余权重补一小份，换阶段时余量不会先跌后涨。
    fn remaining(&self) -> Option<Duration> {
        let (base, span) = stage_band(self.stage)?;
        let within = self.chunk_ratio()?;
        if within < MIN_STAGE_WITHIN {
            return None;
        }
        let used = self
            .stage_seen
            .saturating_duration_since(self.stage_started);
        let stage_left = used.mul_f64(((1.0 - within) / within) as f64);
        let tail = ((100.0 - base - span) / span).max(0.0);
        Some(stage_left.mul_f64(1.0 + tail as f64))
    }

    pub(crate) fn text(&self) -> String {
        crate::app::worker::stage_text(&self.label, self.chunk)
    }
}

/// 每个阶段在总进度里的权重（百分点，起点、跨度）。
///
/// 解码（含规划 / 热词 / 加载识别模型）共 5%，转写 70%，时间轴（含加载模型）20%，
/// 写出 5%。权重来自固定表，不从语言标签猜；没有 chunk 的阶段只占住起点。
const STAGE_WEIGHTS: &[(&str, f32, f32)] = &[
    ("converting", 0.0, 1.0),
    ("planning", 1.0, 1.0),
    ("rough_transcribing", 2.0, 1.0),
    ("loading_asr", 3.0, 2.0),
    ("transcribing", 5.0, 70.0),
    ("loading_aligner", 75.0, 2.0),
    ("aligning", 77.0, 18.0),
    ("exporting", 95.0, 5.0),
];

fn stage_band(stage: &str) -> Option<(f32, f32)> {
    STAGE_WEIGHTS
        .iter()
        .find(|(key, _, _)| *key == stage)
        .map(|(_, base, span)| (*base, *span))
}

/// 阶段键与 chunk → 这一帧的比例（0..=1）。未知阶段没有可靠信息，返回 None。
fn fraction_for(stage: &str, chunk: Option<(usize, usize)>) -> Option<f32> {
    let (base, span) = stage_band(stage)?;
    let within = match chunk {
        Some((done, total)) if total > 0 => (done.min(total) as f32 / total as f32).clamp(0.0, 1.0),
        _ => 0.0,
    };
    Some(((base + span * within) / 100.0).clamp(0.0, 1.0))
}

/// 单调推进的整体比例：未知阶段不提供新信息，保留上一次的值。
fn progress_fraction(
    current: Option<f32>,
    stage: &str,
    chunk: Option<(usize, usize)>,
) -> Option<f32> {
    let Some(next) = fraction_for(stage, chunk) else {
        return current;
    };
    Some(current.unwrap_or(0.0).max(next))
}

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct BatchState {
    pub(super) ok: usize,
    pub(super) err: usize,
    pub(super) media_sec: f64,
    pub(super) process_sec: f64,
}

fn batch_saved_sec(media_sec: f64, process_sec: f64) -> f64 {
    (media_sec - process_sec).max(0.0)
}

pub(super) fn settings_for_row(
    settings: &Settings,
    hotwords: &HotwordStore,
    task: &Task,
    lang: oneasr_core::i18n::UiLang,
) -> Settings {
    let mut row = settings.clone();

    row.language = task.language.clone();
    row.hotword_run = hotwords.resolve_run_for_model(
        settings.selected_asr_id(),
        task.hotword_group.as_deref(),
        &task.language,
        lang,
    );
    // 挂文稿的任务一律走 CTC：指南、`start_blocker_for` 和 CLI 的 `align` 子命令
    // 都是这个口径，不能门禁查 CTC、真跑却用设置里选的那个。
    if task.has_script() {
        row.select_aligner_model(oneasr_core::ModelId::OmniAsrCtc300M);
    }
    row
}

pub(crate) enum RunCompletion {
    Done {
        id: String,
        output: Option<PathBuf>,
        timeline: Option<PathBuf>,
        run_ms: u64,
        elapsed_sec: f64,
    },
    Failed {
        id: String,
        run_ms: u64,
    },
}

impl Default for RunnerState {
    fn default() -> Self {
        Self {
            worker: None,
            session: JobSession::new(),
            resident: (false, false),
            halt_release: false,
            running_id: None,
            progress: None,
            fraction: None,
            batch: None,
            run_started: None,
        }
    }
}

pub(crate) struct RunnerState {
    worker: Option<WorkerHandle>,
    session: JobSession,
    resident: (bool, bool),
    /// 「全部停止」也要把显存还回去，但得等正在跑的那条真正收尾——不能边跑边抽。
    halt_release: bool,
    running_id: Option<String>,
    progress: Option<RunProgress>,
    /// 这一趟已经确认的最高比例，只升不降。
    fraction: Option<f32>,
    batch: Option<BatchState>,
    run_started: Option<Instant>,
}

impl Drop for RunnerState {
    fn drop(&mut self) {
        self.session.request_cancel();
        if let Some(worker) = self.worker.take() {
            worker.shutdown(Duration::from_millis(500));
        }
    }
}

impl RunnerState {
    pub(crate) fn resume_hint_for(task: &Task, settings: &Settings) -> Option<String> {
        Self::resume_hint_in(&oneasr_core::paths::data_dir(), task, settings)
    }

    fn resume_hint_in(
        data_root: &std::path::Path,
        task: &Task,
        settings: &Settings,
    ) -> Option<String> {
        let kind = if task.has_script() {
            oneasr_core::task::TaskKind::Transcript
        } else {
            oneasr_core::task::TaskKind::Transcribe
        };
        // 按这一行真正开跑时的有效配置去匹配断点（行语言、挂文稿强制 CTC），
        // 且走只读 `inspect`，绝不能在启动读提示时创建或清空任何工作目录。
        let mut row = settings.clone();
        row.language = task.language.clone();
        if task.has_script() {
            row.select_aligner_model(oneasr_core::ModelId::OmniAsrCtc300M);
        }
        let store = oneasr_core::task::WorkStore::inspect(data_root, &task.path, kind, &row)?;
        let progress = store.progress()?;
        if progress.aligned > 0 && progress.segments > 0 {
            return Some(crate::i18n::resume_hint(
                oneasr_core::AsrStage::Aligning,
                progress.aligned,
                progress.segments,
            ));
        }
        if progress.transcribed > 0 && progress.chunks > 0 {
            return Some(crate::i18n::resume_hint(
                oneasr_core::AsrStage::Transcribing,
                progress.transcribed,
                progress.chunks,
            ));
        }
        if progress.has_wav {
            return Some(crate::i18n::t(L::TASK_RESUME_CONVERTED).to_owned());
        }
        None
    }

    pub(crate) fn in_flight(&self) -> bool {
        self.running_id.is_some()
    }

    pub(crate) fn running_id(&self) -> Option<&str> {
        self.running_id.as_deref()
    }

    pub(crate) fn resident(&self) -> (bool, bool) {
        self.resident
    }

    pub(crate) fn progress(&self) -> Option<String> {
        self.progress.as_ref().map(RunProgress::text)
    }

    pub(crate) fn fraction(&self) -> Option<f32> {
        self.fraction
    }

    /// 剩余时间按当前阶段自己的速度外推（见 `RunProgress::remaining`）。
    pub(crate) fn remaining(&self) -> Option<Duration> {
        self.progress.as_ref()?.remaining()
    }

    /// 本轮队列任务的整体进度 `(current, total)`（1-based：`1/10`、`2/10`…）。
    ///
    /// 底栏展示的是列表级批处理进度，而不是单条任务内部的阶段名（阶段名留在任务行里）：
    /// - `completed` = 本轮已结束的条数（成功 + 失败）
    /// - `current` = 正在跑的这一条（`completed + 1`）
    /// - `total` = 本轮总数（`current + 排队中的条数`），中途追加或取消排队行时即时联动。
    pub(crate) fn batch_progress(&self, queue: &QueueState) -> Option<(usize, usize)> {
        if !self.in_flight() {
            return None;
        }
        let completed = self.batch.map(|b| b.ok + b.err).unwrap_or(0);
        let queued = queue
            .tasks()
            .iter()
            .filter(|t| t.status == TaskStatus::Queued)
            .count();
        let current = completed + 1;
        Some((current, current + queued))
    }

    pub(crate) fn clear_batch(&mut self) {
        self.batch = None;
    }

    pub(crate) fn sync_settings(&self, settings: &Settings) {
        if let Some(worker) = self.worker.as_ref() {
            worker.sync_settings(settings);
        }
    }

    /// 这一趟的用时，跟任务卡片、历史用的是同一个数。
    pub(crate) fn run_ms(&self, queue: &QueueState, id: &str) -> u64 {
        let timing = queue.find_task(id).and_then(|t| t.timing.as_ref());
        let fallback = self
            .run_started
            .map(|t| t.elapsed().as_millis() as u64)
            .unwrap_or(0);
        crate::app::task::elapsed_ms(timing, fallback)
    }

    pub(crate) fn halt_run(&mut self, queue: &mut QueueState) {
        if self.session.is_idle() {
            if let Some(worker) = self.worker.as_ref() {
                worker.release();
            }
            self.resident = (false, false);
        } else {
            self.session.request_cancel();
            self.halt_release = true;
            self.progress = Some(RunProgress::new(
                crate::i18n::t(L::TASK_STOPPING).to_owned(),
                "unknown",
                None,
                Instant::now(),
            ));
        }
        queue.reset_queued_to_pending();
        self.batch = None;
    }

    pub(crate) fn start_blocker(settings: &Settings) -> Option<String> {
        settings.can_start().err()
    }

    pub(crate) fn start_blocker_for(
        settings: &Settings,
        hotwords: &HotwordStore,
        task: &Task,
    ) -> Option<String> {
        let row = settings_for_row(settings, hotwords, task, oneasr_core::i18n::ui_lang());
        if task.has_script() {
            row.can_start_transcript().err()
        } else {
            row.can_start().err()
        }
    }

    pub(crate) fn start_all(
        &mut self,
        queue: &mut QueueState,
        settings: &Settings,
        hotwords: &HotwordStore,
        tx: &Sender<Msg>,
    ) -> AppEffects {
        if let Some(reason) = Self::start_blocker(settings) {
            return AppEffects::notice(Notice::warn(reason));
        }
        let has_pending = queue
            .tasks()
            .iter()
            .any(|t| t.status == TaskStatus::Pending);
        if !has_pending {
            return AppEffects::notice(Notice::info(crate::i18n::t(L::NO_PENDING)));
        }

        self.batch.get_or_insert(BatchState::default());
        queue.assign_positions(true);
        let mut effects = AppEffects::notify().with_save_queue();
        if !self.in_flight()
            && let Some(first) = queue.next_queued_id()
        {
            effects.merge(self.spawn_task(queue, &first, settings, hotwords, tx));
        }
        effects
    }

    pub(crate) fn start_task(
        &mut self,
        queue: &mut QueueState,
        id: &str,
        settings: &Settings,
        hotwords: &HotwordStore,
        tx: &Sender<Msg>,
    ) -> AppEffects {
        let Some(row) = queue.find_task(id).cloned() else {
            return AppEffects::default();
        };
        // 已经在运行或排队的行不得再次入队，否则会把 Processing 覆盖成 Queued
        // （TLA+ `QueueRunnerSession::InvRunningTaskStaysProcessing`）。
        if matches!(row.status, TaskStatus::Processing | TaskStatus::Queued)
            || self.running_id.as_deref() == Some(id)
        {
            return AppEffects::default();
        }
        let needs_save = row.transcript.as_ref().is_some_and(|s| s.dirty());
        if needs_save
            && let Some(Err(err)) = queue
                .find_task_mut(id)
                .and_then(|t| t.transcript.as_mut())
                .map(|s| s.save())
        {
            return AppEffects::notice(Notice::error(crate::i18n::script_save_blocked(&err)));
        }
        if let Some(reason) = Self::start_blocker_for(settings, hotwords, &row) {
            return AppEffects::notice(blocked_notice(reason));
        }

        self.batch.get_or_insert(BatchState::default());

        if self.in_flight() {
            queue.enqueue(id);
            return AppEffects::notify().with_save_queue();
        }
        self.spawn_task(queue, id, settings, hotwords, tx)
    }

    fn spawn_task(
        &mut self,
        queue: &mut QueueState,
        id: &str,
        settings: &Settings,
        hotwords: &HotwordStore,
        tx: &Sender<Msg>,
    ) -> AppEffects {
        let Some(task) = queue.find_task(id).cloned() else {
            return AppEffects::default();
        };
        if self.worker.is_none() {
            match WorkerHandle::spawn(tx.clone()) {
                Ok(worker) => self.worker = Some(worker),
                Err(err) => {
                    if let Some(t) = queue.find_task_mut(id) {
                        t.set_status(TaskStatus::Error);
                        t.error = Some(err.to_string());
                    }
                    return AppEffects::notice(Notice::error(crate::i18n::start_failed(
                        &err.to_string(),
                    )));
                }
            }
        }
        let row = settings_for_row(settings, hotwords, &task, oneasr_core::i18n::ui_lang());
        // 这一趟用哪套模型，就在这一刻定下来：之后再切默认模型，任务详情仍显示
        // 它实际用过的组合；报错后换模型重跑，则由下一次启动覆盖。
        let models = crate::app::task::TaskModels::from_settings(&row);
        if let Some(t) = queue.find_task_mut(id) {
            t.models = Some(models);
        }
        let Some(started) = self.session.try_start(task.id.clone()) else {
            return AppEffects::default();
        };
        let job =
            crate::app::worker::JobSpec::from_task(started.job_id, &task, &row, started.cancel);
        if let Some(worker) = self.worker.as_ref() {
            worker.run(job);
        }
        self.running_id = Some(id.to_owned());
        self.run_started = Some(Instant::now());
        self.progress = Some(RunProgress::new(
            crate::i18n::t(L::TASK_PREPARING).to_owned(),
            "unknown",
            None,
            Instant::now(),
        ));
        self.fraction = None;
        if let Some(t) = queue.find_task_mut(id) {
            t.set_status(TaskStatus::Processing);
            t.interrupted = false;
            t.resume_hint = None;
            t.error = None;
            t.timing = None;
            t.queue_seq = None;
        }
        AppEffects::notify().with_save_queue()
    }

    fn release_after_task(&mut self, settings: &Settings) {
        if settings.resident_models {
            return;
        }
        if let Some(worker) = self.worker.as_ref() {
            worker.release();
        }
        self.resident = (false, false);
    }

    pub(crate) fn stop_all(&mut self, queue: &mut QueueState) -> AppEffects {
        self.halt_run(queue);
        AppEffects::notice(Notice::info(crate::i18n::t(L::TASK_CANCELLED))).with_save_queue()
    }

    pub(crate) fn stop_task(&mut self, queue: &mut QueueState, id: &str) -> AppEffects {
        let status = queue.find_task(id).map(|t| t.status);
        let mut effects = AppEffects::notify().with_save_queue();
        if self.running_id.as_deref() == Some(id) || status == Some(TaskStatus::Processing) {
            if self.session.request_cancel() {
                self.progress = Some(RunProgress::new(
                    crate::i18n::t(L::TASK_STOPPING).to_owned(),
                    "unknown",
                    None,
                    Instant::now(),
                ));
            }
        } else if status == Some(TaskStatus::Queued) {
            if let Some(t) = queue.find_task_mut(id) {
                t.set_status(TaskStatus::Pending);
                t.queue_seq = None;
            }
            effects.notice = Some(Notice::info(crate::i18n::t(L::TASK_CANCELLED)));
        }
        effects
    }

    pub(crate) fn on_worker_msg(
        &mut self,
        msg: WorkerMsg,
        queue: &mut QueueState,
        settings: &Settings,
        hotwords: &HotwordStore,
        tx: &Sender<Msg>,
    ) -> (Option<RunCompletion>, AppEffects) {
        match msg {
            WorkerMsg::Resident { asr, aligner } => {
                self.resident = (asr, aligner);
                (None, AppEffects::notify())
            }
            WorkerMsg::Exited => {
                let was_running = self.running_id.clone();
                self.worker = None;
                self.session.reset();
                self.halt_release = false;
                self.resident = (false, false);
                let mut effects = AppEffects::notify();
                if let Some(id) = was_running {
                    if let Some(t) = queue.find_task_mut(&id) {
                        t.set_status(TaskStatus::Error);
                        t.error = Some(crate::i18n::t(L::SERVE_DIED).to_owned());
                    }
                    effects.notice = Some(Notice::error(crate::i18n::t(L::SERVE_DIED)));
                    effects.merge(self.finish_child(queue, settings, hotwords, tx));
                }
                (None, effects)
            }
            WorkerMsg::Job { job_id, event } => match self.session.on_job_event(job_id, &event) {
                EventDecision::Ignore => (None, AppEffects::default()),
                EventDecision::Progress { task_id } | EventDecision::Finished { task_id } => {
                    self.apply_run(task_id, event, queue, settings, hotwords, tx)
                }
            },
        }
    }

    fn apply_run(
        &mut self,
        id: String,
        event: RunEvent,
        queue: &mut QueueState,
        settings: &Settings,
        hotwords: &HotwordStore,
        tx: &Sender<Msg>,
    ) -> (Option<RunCompletion>, AppEffects) {
        match event {
            RunEvent::Stage {
                stage,
                label,
                chunk,
            } => {
                self.note_stage(stage, label, chunk);
                (None, AppEffects::notify())
            }
            RunEvent::Notice { text } => {
                self.note_notice(&text);
                (None, AppEffects::notice(Notice::info(text)))
            }
            RunEvent::Timing { label, ms } => {
                if let Some(t) = queue.find_task_mut(&id) {
                    t.timing
                        .get_or_insert_with(Default::default)
                        .push_stage(label, ms);
                }
                (None, AppEffects::notify())
            }
            RunEvent::Total { ms } => {
                if let Some(t) = queue.find_task_mut(&id) {
                    t.timing.get_or_insert_with(Default::default).total_ms = ms;
                }
                (None, AppEffects::notify())
            }
            RunEvent::Done { output, timeline } => {
                // 如果该行在收尾前已被用户移除或被撤销重排，不再发绿色完成提示、不记入批次，
                // 并立即清理孤立的内部时间轴缓存文件（TLA+ `QueueRunnerSession` 6-步反例）。
                let still_running = queue
                    .find_task(&id)
                    .is_some_and(|t| t.status == TaskStatus::Processing);
                if !still_running {
                    if let Some(cache) = timeline.as_deref() {
                        let _ = std::fs::remove_file(cache);
                    }
                    let finish_fx = self.finish_child(queue, settings, hotwords, tx);
                    return (None, finish_fx);
                }
                let media_sec = queue
                    .find_task(&id)
                    .and_then(|t| t.duration_seconds())
                    .unwrap_or(0.0);
                let run_ms = self.run_ms(queue, &id);
                let elapsed = run_ms as f64 / 1000.0;
                if let Some(t) = queue.find_task_mut(&id) {
                    t.set_status(TaskStatus::Done);
                    t.output_file = output.clone();
                }

                if let Some(batch) = self.batch.as_mut() {
                    batch.ok += 1;
                    batch.media_sec += media_sec;
                    batch.process_sec += elapsed;
                }

                let mut effects = AppEffects::notice(Notice::ok(crate::i18n::t(L::TASK_DONE)))
                    .with_beep(crate::sfx::Sfx::Reminder);
                let finish_fx = self.finish_child(queue, settings, hotwords, tx);
                effects.merge(finish_fx);
                (
                    Some(RunCompletion::Done {
                        id,
                        output,
                        timeline,
                        run_ms,
                        elapsed_sec: elapsed,
                    }),
                    effects,
                )
            }
            RunEvent::Failed { message, cancelled } => {
                if cancelled {
                    // 仅当任务仍是 Processing 时退回 Pending，绝不覆盖用户删除→撤销→重新入队的 Queued 状态。
                    if let Some(t) = queue.find_task_mut(&id)
                        && t.status == TaskStatus::Processing
                    {
                        t.set_status(TaskStatus::Pending);
                        t.queue_seq = None;
                        t.error = None;
                    }
                    let mut effects =
                        AppEffects::notice(Notice::info(crate::i18n::t(L::TASK_CANCELLED)));
                    let finish_fx = self.finish_child(queue, settings, hotwords, tx);
                    effects.merge(finish_fx);
                    return (None, effects);
                }
                if let Some(t) = queue.find_task_mut(&id)
                    && t.status == TaskStatus::Processing
                {
                    t.set_status(TaskStatus::Error);
                    t.error = Some(message.clone());
                }
                let run_ms = self.run_ms(queue, &id);
                let elapsed = run_ms as f64 / 1000.0;
                if let Some(batch) = self.batch.as_mut() {
                    batch.err += 1;
                    batch.process_sec += elapsed;
                }
                let mut effects =
                    AppEffects::notice(Notice::error(message)).with_beep(crate::sfx::Sfx::Reminder);
                let finish_fx = self.finish_child(queue, settings, hotwords, tx);
                effects.merge(finish_fx);
                (Some(RunCompletion::Failed { id, run_ms }), effects)
            }
        }
    }

    /// 一条阶段事件：同一阶段里只换文案与 chunk，阶段起点保持不动，
    /// 比例按权重单调推进。
    fn note_stage(&mut self, stage: &'static str, label: String, chunk: Option<(usize, usize)>) {
        let now = Instant::now();
        match self.progress.as_mut() {
            Some(progress) => progress.advance(label, stage, chunk, now),
            None => self.progress = Some(RunProgress::new(label, stage, chunk, now)),
        }
        self.fraction = progress_fraction(self.fraction, stage, chunk);
    }

    /// 一条整体提示（例如显卡出错后改用 CPU 重跑）：只换文案。
    ///
    /// 提示说的是「这一趟整体怎么了」，不是某一块的进度：留着上一阶段的 chunk
    /// 会拼出「GPU 加速失败，已改用 CPU 5/20」这种假消息。阶段起点不动，
    /// 剩余时间的计时继续接着走。
    fn note_notice(&mut self, text: &str) {
        let mut progress = self
            .progress
            .take()
            .unwrap_or_else(|| RunProgress::new(text.to_owned(), "unknown", None, Instant::now()));
        progress.label = text.to_owned();
        progress.chunk = None;
        self.progress = Some(progress);
    }

    fn finish_child(
        &mut self,
        queue: &mut QueueState,
        settings: &Settings,
        hotwords: &HotwordStore,
        tx: &Sender<Msg>,
    ) -> AppEffects {
        self.running_id = None;
        self.progress = None;
        self.fraction = None;
        let next = queue.next_queued_id();
        // 如果马上还有新排队的任务要跑，不要白白卸载再重装常驻显存。
        if std::mem::take(&mut self.halt_release) && next.is_none() {
            if let Some(worker) = self.worker.as_ref() {
                worker.release();
            }
            self.resident = (false, false);
        }

        self.release_after_task(settings);
        let mut effects = AppEffects::notify().with_save_queue();
        if let Some(next) = next {
            effects.merge(self.spawn_task(queue, &next, settings, hotwords, tx));
        } else if let Some(batch) = self.batch.take()
            && batch.ok + batch.err > 0
        {
            // 全部失败（ok == 0）时保留调用方设好的红色错误提示，绝不用绿色汇总覆盖
            // （TLA+ `QueueRunnerSession::InvFailureNeverShowsGreenOk`）。
            if batch.ok > 0 {
                let saved = batch_saved_sec(batch.media_sec, batch.process_sec);
                let summary = crate::i18n::batch_summary(
                    &crate::i18n::duration_s(saved.round() as u64),
                    batch.ok + batch.err,
                    batch.ok,
                    batch.err,
                );
                effects.notice = Some(if batch.err > 0 {
                    Notice::warn(summary)
                } else {
                    Notice::ok(summary)
                });
            }
        }
        effects
    }
}

impl OneAsrApp {
    pub(crate) fn resident(&self) -> (bool, bool) {
        self.runner.resident()
    }

    pub(crate) fn progress(&self) -> Option<String> {
        self.runner.progress()
    }

    pub(crate) fn progress_fraction(&self) -> Option<f32> {
        self.runner.fraction()
    }

    pub(crate) fn remaining_estimate(&self) -> Option<Duration> {
        self.runner.remaining()
    }

    /// 当前显示的（已平滑的）进度比例，供进度条与批次汇总共用。
    pub(crate) fn displayed_fraction(&self, cx: &App) -> Option<f32> {
        let tween = self.progress_tween.as_ref()?;
        Some(tween.value(cx.background_executor().now()).clamp(0.0, 1.0))
    }

    pub(crate) fn batch_progress(&self) -> Option<(usize, usize)> {
        self.runner.batch_progress(&self.queue)
    }

    pub(crate) fn running_task_id(&self) -> Option<&str> {
        self.runner.running_id()
    }

    pub(crate) fn start_all(&mut self, cx: &mut Context<Self>) {
        // 开始排队前先把正在行内编辑的文稿提交收口，避免被锁住后编辑器悬空
        // （TLA+ `QueueRunnerSession::InvNoDanglingTranscriptEdit`）。
        self.commit_transcript_line(cx);
        let effects = self.runner.start_all(
            &mut self.queue,
            self.settings.current(),
            self.hotwords.store(),
            &self.tx,
        );
        self.apply_effects(effects, cx);
    }

    pub(crate) fn run_first(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.queue.tasks().first().map(|t| t.id.clone()) {
            self.start_task(&id, cx);
        }
    }

    pub(crate) fn start_blocker(&self) -> Option<String> {
        RunnerState::start_blocker(self.settings.current())
    }

    pub(crate) fn start_blocker_for(&self, task: &Task) -> Option<String> {
        RunnerState::start_blocker_for(self.settings.current(), self.hotwords.store(), task)
    }

    pub(crate) fn start_task(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.is_editing_task(id) {
            self.commit_transcript_line(cx);
        }
        let effects = self.runner.start_task(
            &mut self.queue,
            id,
            self.settings.current(),
            self.hotwords.store(),
            &self.tx,
        );
        self.apply_effects(effects, cx);
    }

    pub(crate) fn stop_all(&mut self, cx: &mut Context<Self>) {
        let effects = self.runner.stop_all(&mut self.queue);
        self.apply_effects(effects, cx);
    }

    pub(crate) fn stop_task(&mut self, id: &str, cx: &mut Context<Self>) {
        let effects = self.runner.stop_task(&mut self.queue, id);
        self.apply_effects(effects, cx);
    }

    pub(super) fn apply_worker(&mut self, msg: WorkerMsg, cx: &mut Context<Self>) {
        let (completion, effects) = self.runner.on_worker_msg(
            msg,
            &mut self.queue,
            self.settings.current(),
            self.hotwords.store(),
            &self.tx,
        );
        match completion {
            Some(RunCompletion::Done {
                id,
                output,
                timeline,
                run_ms,
                elapsed_sec,
            }) => {
                self.stats
                    .record(&self.queue, &id, run_ms, true, output.as_deref());
                self.record_history(&id, output.as_deref(), timeline.as_deref(), elapsed_sec, cx);
                self.stats.reload();
            }
            Some(RunCompletion::Failed { id, run_ms }) => {
                self.stats.record(&self.queue, &id, run_ms, false, None);
                self.stats.reload();
            }
            None => {}
        }
        self.apply_effects(effects, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{RunnerState, settings_for_row};
    use crate::app::NoticeKind;
    use crate::app::queue::QueueState;
    use crate::app::session::{EventDecision, JobSession};
    use crate::app::task::{Task, TaskStatus};
    use crate::app::worker::RunEvent;
    use oneasr_core::HotwordStore;
    use oneasr_core::settings::Settings;
    use std::path::PathBuf;
    use std::time::Duration;

    fn task(name: &str) -> Task {
        let mut task = Task::from_path(PathBuf::from(name), "zh");
        task.id = name.to_owned();
        task
    }

    #[test]
    fn a_row_with_a_script_pins_the_ctc_aligner() {
        use oneasr_core::HotwordStore;
        use oneasr_core::i18n::UiLang;
        use oneasr_core::settings::Settings;
        use oneasr_core::transcript::{Transcript, TranscriptKind};

        let store = HotwordStore::default();
        let mut row = task("a.wav");
        let plain = settings_for_row(&Settings::default(), &store, &row, UiLang::Zh);
        assert_eq!(
            plain.selected_aligner_id(),
            oneasr_core::ModelId::default_aligner(),
            "没挂文稿时不该改用户选的时间轴模型"
        );

        row.transcript = Some(crate::app::task::StagedTranscript::from_core(
            &Transcript {
                text: "x".into(),
                kind: TranscriptKind::Plain,
                original: "x".into(),
                encoding: None,
            },
            Some(PathBuf::from("a.txt")),
        ));
        let with_script = settings_for_row(&Settings::default(), &store, &row, UiLang::Zh);
        assert_eq!(
            with_script.selected_aligner_id(),
            oneasr_core::ModelId::OmniAsrCtc300M,
            "挂了文稿必须走 CTC，否则门禁查的和真跑的不是一个模型"
        );
    }

    #[test]
    fn row_gate_feeds_the_bound_hotword_group_to_core() {
        use oneasr_core::HotwordStore;
        use oneasr_core::hotword::HotwordGroup;
        use oneasr_core::i18n::UiLang;
        use oneasr_core::settings::Settings;

        let store = HotwordStore {
            groups: vec![HotwordGroup {
                id: "g1".into(),
                name: "组".into(),
                words: String::new(),
                language: String::new(),
            }],
            ..Default::default()
        };
        let mut row = task("a.wav");
        row.language = "zh".into();
        row.hotword_group = Some("g1".into());

        let s = settings_for_row(&Settings::default(), &store, &row, UiLang::Zh);
        assert!(s.hotword_run.is_some(), "行绑定没进到门禁输入里");
        assert!(s.hotword_blocks_start(), "空词组的绑定必须挡开始");

        row.language = "ja".into();
        let s = settings_for_row(&Settings::default(), &store, &row, UiLang::Zh);
        assert!(!s.hotword_blocks_start(), "日文行不该被热词挡");
    }

    #[test]
    fn stage_fraction_uses_stable_keys_and_is_monotonic() {
        let mut fraction = None;
        let sequence = [
            ("converting", Some((1, 2)), 0.005),
            ("planning", None, 0.01),
            ("transcribing", Some((1, 4)), 0.225),
            ("transcribing", Some((3, 4)), 0.575),
            // 阶段内 chunk 回退时也要守住已展示过的最高值。
            ("transcribing", Some((1, 4)), 0.575),
            ("aligning", Some((1, 2)), 0.86),
            ("exporting", None, 0.95),
        ];
        let mut previous = -1.0;
        for (stage, chunk, expected) in sequence {
            let next = super::progress_fraction(fraction, stage, chunk);
            assert!(next.is_some(), "已知阶段必须给出比例：{stage}");
            let value = next.unwrap();
            assert!(
                value >= previous,
                "比例不能回退：{stage} {previous} → {value}"
            );
            assert!(
                (value - expected).abs() < 1e-4,
                "{stage} 期望 {expected}，实际 {value}"
            );
            previous = value;
            fraction = next;
        }
        assert_eq!(fraction, Some(0.95));
    }

    #[test]
    fn unknown_stage_keeps_the_last_known_fraction() {
        let known = super::progress_fraction(None, "transcribing", Some((1, 2)));
        assert_eq!(known, Some(0.4));
        assert_eq!(
            super::progress_fraction(known, "brand_new_stage", Some((9, 10))),
            known,
            "未知阶段不该覆盖已知比例"
        );
        assert_eq!(
            super::progress_fraction(None, "brand_new_stage", Some((9, 10))),
            None,
            "还没任何已知阶段时，未知阶段不能凭空造出比例"
        );
    }

    #[test]
    fn stage_text_keeps_the_existing_display_format() {
        let progress = super::RunProgress::new(
            "转写".into(),
            "transcribing",
            Some((2, 5)),
            std::time::Instant::now(),
        );
        assert_eq!(progress.text(), "转写 2/5");
    }

    #[test]
    fn a_notice_drops_the_stale_chunk_from_the_progress_line() {
        let mut runner = RunnerState::default();
        let mut queue = QueueState::default();
        let settings = Settings::default();
        let hotwords = HotwordStore::default();
        let (tx, _rx) = std::sync::mpsc::channel();
        let id = "a.wav".to_owned();

        runner.apply_run(
            id.clone(),
            RunEvent::Stage {
                stage: "transcribing",
                label: "转写".into(),
                chunk: Some((5, 20)),
            },
            &mut queue,
            &settings,
            &hotwords,
            &tx,
        );
        assert_eq!(runner.progress().as_deref(), Some("转写 5/20"));

        runner.apply_run(
            id,
            RunEvent::Notice {
                text: "GPU 加速失败，已改用 CPU".into(),
            },
            &mut queue,
            &settings,
            &hotwords,
            &tx,
        );
        let line = runner.progress().expect("提示之后仍要有进度文案");
        assert_eq!(line, "GPU 加速失败，已改用 CPU");
        assert!(
            !line.contains("5/20"),
            "整体提示不能带着上一阶段的分块读数：{line}"
        );
    }

    #[test]
    fn the_stage_timer_only_resets_when_the_stage_changes() {
        let start = std::time::Instant::now();
        let mut progress =
            super::RunProgress::new("转写".into(), "transcribing", Some((1, 10)), start);
        // 同一阶段里推进一块：阶段起点必须保持，否则剩余时间永远按「刚开一块」算。
        progress.advance(
            "转写".into(),
            "transcribing",
            Some((2, 10)),
            start + Duration::from_secs(60),
        );
        assert_eq!(
            progress.stage_started, start,
            "同一阶段内 chunk 推进不能重置阶段起点"
        );

        progress.advance(
            "对齐".into(),
            "aligning",
            Some((1, 10)),
            start + Duration::from_secs(90),
        );
        assert_eq!(
            progress.stage_started,
            start + Duration::from_secs(90),
            "真的换阶段才重算起点"
        );
    }

    #[test]
    fn a_slow_convert_does_not_inflate_the_transcription_estimate() {
        let start = std::time::Instant::now();
        // 解码又慢又几乎不涨比例：它只占 1% 权重，却花了 5 分钟。
        // 转写阶段自己：2/10 用了 60 秒。
        let progress = super::RunProgress {
            stage_started: start + Duration::from_secs(300),
            stage_seen: start + Duration::from_secs(360),
            ..super::RunProgress::new("转写".into(), "transcribing", Some((2, 10)), start)
        };

        let remaining = progress.remaining().expect("2/10 已经能给出估计");
        // 阶段内 20% 用了 60 秒 → 本阶段剩 240 秒，按权重补上后面的收尾≈1.36 倍。
        assert!(
            (Duration::from_secs(300)..Duration::from_secs(360)).contains(&remaining),
            "按阶段外推应落在 5–6 分钟，实际 {remaining:?}"
        );
        assert!(
            remaining < Duration::from_secs(15 * 60),
            "前面耗时 5 分钟的解码不能把转写估成 30 分钟：{remaining:?}"
        );
    }

    #[test]
    fn remaining_time_needs_multi_chunk_progress_in_the_current_stage() {
        let start = std::time::Instant::now();
        let at = |stage: &'static str, chunk: Option<(usize, usize)>, used_secs: u64| {
            super::RunProgress {
                stage_started: start,
                stage_seen: start + Duration::from_secs(used_secs),
                ..super::RunProgress::new(stage.to_owned(), stage, chunk, start)
            }
        };

        assert!(
            at("transcribing", Some((1, 10)), 30).remaining().is_none(),
            "10% 还没到门槛：第一块里常含着加载开销，不能拿它外推"
        );
        assert!(
            at("converting", None, 300).remaining().is_none(),
            "没有分块的阶段不给估计"
        );
        assert!(
            at("transcribing", Some((1, 1)), 60).remaining().is_none(),
            "1/1 没有速度可外推"
        );
        assert!(
            at("unknown", Some((2, 10)), 60).remaining().is_none(),
            "未知阶段没有权重表"
        );

        let aligning = at("aligning", Some((5, 20)), 120)
            .remaining()
            .expect("对齐 25% 应给出估计");
        // 本阶段剩 120 × 0.75 / 0.25 = 360 秒，加上写出阶段。
        assert!(
            aligning >= Duration::from_secs(360),
            "对齐阶段剩余不能少于本阶段投影：{aligning:?}"
        );
    }

    #[test]
    fn stale_job_events_are_dropped_by_the_session() {
        let mut session = JobSession::new();
        let first = session.try_start("t1").expect("start");
        session.on_job_event(
            first.job_id,
            &RunEvent::Failed {
                message: "x".into(),
                cancelled: true,
            },
        );
        let second = session.try_start("t2").expect("start");
        assert_eq!(
            session.on_job_event(
                first.job_id,
                &RunEvent::Stage {
                    stage: oneasr_core::AsrStage::Transcribing.key(),
                    label: "x".into(),
                    chunk: None,
                }
            ),
            EventDecision::Ignore,
            "旧任务的事件不能推进新任务"
        );
        assert_eq!(second.job_id, first.job_id + 1);
    }

    #[test]
    fn stop_task_on_queued_row_returns_it_to_pending() {
        let mut runner = RunnerState::default();
        let mut queue = QueueState::default();
        let mut row = task("q1.wav");
        row.status = TaskStatus::Queued;
        row.queue_seq = Some(2);
        queue.tasks.push(row);

        let fx = runner.stop_task(&mut queue, "q1.wav");
        assert_eq!(queue.tasks()[0].status, TaskStatus::Pending);
        assert_eq!(queue.tasks()[0].queue_seq, None);
        assert!(fx.save_queue);
        assert_eq!(fx.notice.as_ref().map(|n| n.kind), Some(NoticeKind::Info));
    }

    #[test]
    fn halt_run_cancels_active_session_and_resets_queued_rows() {
        let mut runner = RunnerState::default();
        let mut queue = QueueState::default();
        let mut active = task("a.wav");
        active.status = TaskStatus::Processing;
        let mut queued = task("b.wav");
        queued.status = TaskStatus::Queued;
        queued.queue_seq = Some(1);
        queue.tasks.push(active);
        queue.tasks.push(queued);

        let _started = runner.session.try_start("a.wav").expect("start");
        runner.running_id = Some("a.wav".into());

        runner.halt_run(&mut queue);
        assert!(runner.halt_release);
        assert!(runner.progress().is_some());
        assert_eq!(queue.tasks()[1].status, TaskStatus::Pending);
        assert_eq!(queue.tasks()[1].queue_seq, None);
    }

    #[test]
    fn stop_task_cancels_active_session_even_after_row_removed() {
        let mut runner = RunnerState::default();
        let mut queue = QueueState::default();
        let mut active = task("a.wav");
        active.status = TaskStatus::Processing;
        queue.tasks.push(active);

        let started = runner.session.try_start("a.wav").expect("start");
        runner.running_id = Some("a.wav".into());

        // 模拟 remove_task 先从队列删掉运行中的行，再执行 AppCommand::StopTask。
        let fx = queue.remove_task("a.wav", std::time::Instant::now());
        assert!(queue.tasks().is_empty());
        assert!(matches!(
            fx.commands.as_slice(),
            [crate::app::effects::AppCommand::StopTask(id)] if id == "a.wav"
        ));

        runner.stop_task(&mut queue, "a.wav");
        assert!(
            started.cancel.is_cancelled(),
            "删掉运行中的行后必须真正取消正在执行的 worker 会话"
        );
        assert!(runner.progress().is_some());
    }

    #[test]
    fn resume_hint_uses_row_settings_and_never_wipes_on_mismatch() {
        use oneasr_core::settings::Settings;
        use oneasr_core::task::{
            ChunkRecord, ChunkSegment, PlanRecord, Producer, StageKey, TaskKind, WorkStore,
        };

        struct TempDir(PathBuf);
        impl Drop for TempDir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }

        let root = TempDir(std::env::temp_dir().join(format!(
            "oneasr-resume-hint-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        )));
        let _ = std::fs::remove_dir_all(&root.0);
        std::fs::create_dir_all(&root.0).unwrap();
        let source = root.0.join("sample.mp4");
        std::fs::write(&source, b"media").unwrap();

        let mut row_settings = Settings {
            language: "en".into(),
            ..Settings::default()
        };
        row_settings.select_asr_model(oneasr_core::ModelId::FluidSpeechPro);
        let mut store = WorkStore::open(&root.0, &source, TaskKind::Transcribe, &row_settings)
            .expect("open work");
        store.save_plan(&PlanRecord {
            duration_secs: 120.0,
            chunk_sec: row_settings.chunk_target_seconds_clamped(),
            chunks: vec![(0.0, 60.0), (60.0, 120.0)],
            speech_segments: vec![(0.0, 120.0)],
            multi_chunk: true,
        });
        assert!(store.commit_bytes(
            StageKey::chunk(0),
            &ChunkRecord {
                i: 0,
                segments: vec![ChunkSegment {
                    start: 0.0,
                    end: 60.0,
                    text: "hello".into(),
                    lang: "en".into(),
                    words: None,
                }],
            },
            &Producer::default(),
        ));
        let sentinel = store.dir().join("chunk_1.wav");
        std::fs::write(&sentinel, b"in-flight").unwrap();

        let row_task = Task::from_path(source.clone(), "en");

        // 全局语言是 zh、而这一行本身是 en：读取恢复提示必须命中这一行的断点，
        // 不能拿全局语言去比并把断点清掉。
        let mut global_zh = row_settings.clone();
        global_zh.language = "zh".into();
        let hint = RunnerState::resume_hint_in(&root.0, &row_task, &global_zh);
        assert!(
            hint.is_some(),
            "按行语言读恢复提示必须命中已有进度，不该被全局语言误杀"
        );
        assert!(sentinel.is_file(), "读恢复提示绝不能删掉工作目录里的文件");

        // 即使当前模型与断点不一致，只读提示也只能返回 None，绝不能清空断点目录。
        let mut different_model = row_settings.clone();
        different_model.select_asr_model(oneasr_core::ModelId::Qwen3Asr06B);
        assert!(
            RunnerState::resume_hint_in(&root.0, &row_task, &different_model).is_none(),
            "模型不一致时不应显示旧断点提示"
        );
        assert!(
            sentinel.is_file(),
            "模型不一致时读恢复提示绝不能清空既有工作目录"
        );
    }

    #[test]
    fn batch_progress_tracks_queue_position_across_completions_and_failures() {
        let mut runner = RunnerState::default();
        let mut queue = QueueState::default();
        assert_eq!(runner.batch_progress(&queue), None, "空闲时不显示进度");

        // 10 条任务排进本轮：1 条运行中 + 9 条排队。
        for i in 0..10 {
            let mut row = task(&format!("t{i}.wav"));
            row.status = if i == 0 {
                TaskStatus::Processing
            } else {
                TaskStatus::Queued
            };
            queue.tasks.push(row);
        }
        runner.running_id = Some("t0.wav".into());
        runner.batch = Some(super::BatchState::default());
        assert_eq!(runner.batch_progress(&queue), Some((1, 10)));

        // 第 1 条成功、第 2 条开始跑（还剩 8 条排队）→ 2/10。
        queue.tasks[0].status = TaskStatus::Done;
        queue.tasks[1].status = TaskStatus::Processing;
        runner.running_id = Some("t1.wav".into());
        runner.batch.as_mut().unwrap().ok = 1;
        assert_eq!(runner.batch_progress(&queue), Some((2, 10)));

        // 第 2 条失败、第 3 条开始跑（还剩 7 条排队）→ 3/10（失败也算已处理，总数保持 10）。
        queue.tasks[1].status = TaskStatus::Error;
        queue.tasks[2].status = TaskStatus::Processing;
        runner.running_id = Some("t2.wav".into());
        runner.batch.as_mut().unwrap().err = 1;
        assert_eq!(runner.batch_progress(&queue), Some((3, 10)));

        // 中途取消一条排队行：总数随之减 1，变成 3/9。
        queue.tasks[9].status = TaskStatus::Pending;
        assert_eq!(runner.batch_progress(&queue), Some((3, 9)));
    }

    /// 单条任务（或整批全败）失败时必须保留红色 Error 提示，绝不能被绿色批次汇总覆盖
    /// （TLA+ `QueueRunnerSession::InvFailureNeverShowsGreenOk`）。
    #[test]
    fn solo_task_failure_keeps_error_notice_instead_of_green_batch_ok() {
        let mut runner = RunnerState::default();
        let mut queue = QueueState::default();
        let mut row = task("fail.wav");
        row.status = TaskStatus::Processing;
        queue.tasks.push(row);

        let started = runner.session.try_start("fail.wav").expect("start");
        runner.running_id = Some("fail.wav".into());
        runner.batch = Some(super::BatchState::default());

        let (tx, _rx) = std::sync::mpsc::channel();
        let (completion, fx) = runner.on_worker_msg(
            crate::app::worker::WorkerMsg::Job {
                job_id: started.job_id,
                event: RunEvent::Failed {
                    message: "decoder boom".into(),
                    cancelled: false,
                },
            },
            &mut queue,
            &Settings::default(),
            &HotwordStore::default(),
            &tx,
        );
        assert!(matches!(
            completion,
            Some(super::RunCompletion::Failed { .. })
        ));
        assert_eq!(
            fx.notice.as_ref().map(|n| n.kind),
            Some(NoticeKind::Error),
            "失败通知绝不能被绿色 Ok 汇总覆盖"
        );
    }

    /// 对已经在运行或排队的行再次调用 `start_task` 必须是无操作，不能把 `Processing` 覆写成 `Queued`
    /// （TLA+ `QueueRunnerSession::InvRunningTaskStaysProcessing`）。
    #[test]
    fn start_task_ignores_already_processing_or_queued_rows() {
        let mut runner = RunnerState::default();
        let mut queue = QueueState::default();
        let mut row = task("run.wav");
        row.status = TaskStatus::Processing;
        queue.tasks.push(row);
        runner.running_id = Some("run.wav".into());

        let (tx, _rx) = std::sync::mpsc::channel();
        let _ = runner.start_task(
            &mut queue,
            "run.wav",
            &Settings::default(),
            &HotwordStore::default(),
            &tx,
        );
        assert_eq!(
            queue.find_task("run.wav").map(|t| t.status),
            Some(TaskStatus::Processing),
            "正在跑的任务再次点开始绝不能降级成 Queued"
        );
    }

    /// 已被用户删除的行若在取消生效前发来 `Done`，既不能发绿色完成通知，也要清理孤立时间轴文件
    /// （TLC 在 `QueueRunnerSession` 第 6 步发现的反例）。
    #[test]
    fn done_for_removed_task_skips_ok_notice_and_cleans_orphan_timeline() {
        let mut runner = RunnerState::default();
        let mut queue = QueueState::default();
        let started = runner.session.try_start("gone.wav").expect("start");
        runner.running_id = Some("gone.wav".into());
        runner.batch = Some(super::BatchState::default());

        let timeline =
            std::env::temp_dir().join(format!("oneasr-orphan-{}.json", std::process::id()));
        std::fs::write(&timeline, b"{}").unwrap();

        let (tx, _rx) = std::sync::mpsc::channel();
        let (completion, fx) = runner.on_worker_msg(
            crate::app::worker::WorkerMsg::Job {
                job_id: started.job_id,
                event: RunEvent::Done {
                    output: None,
                    timeline: Some(timeline.clone()),
                },
            },
            &mut queue,
            &Settings::default(),
            &HotwordStore::default(),
            &tx,
        );
        assert!(completion.is_none());
        assert_ne!(
            fx.notice.as_ref().map(|n| n.kind),
            Some(NoticeKind::Ok),
            "已删除任务的迟到 Done 不能发绿色完成通知"
        );
        assert!(!timeline.exists(), "已删除任务的孤立时间轴缓存必须被清理");
    }
}

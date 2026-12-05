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

/// 一条任务的结构化进度：文字仍走 `stage_text`，这里只多留算比例需要的数据。
#[derive(Debug, Clone)]
pub(crate) struct RunProgress {
    label: String,
    stage: &'static str,
    chunk: Option<(usize, usize)>,
    /// 当前阶段的起点，供阶段间单调性检查。
    stage_started: Instant,
    /// 这一趟第一条进度事件的时刻，供剩余时间估算使用。
    run_started: Instant,
}

impl RunProgress {
    /// 阶段与整趟的起点都记在进度里；剩余时间只从起点和比例算，
    /// 不读全局时钟，便于单测。
    fn remaining(&self, fraction: f32, now: Instant) -> Option<Duration> {
        if !(0.15..1.0).contains(&fraction) || self.stage == "unknown" {
            return None;
        }
        let started = self.run_started.min(self.stage_started);
        let elapsed = now.saturating_duration_since(started);
        Some(elapsed.mul_f64(((1.0 - fraction) / fraction) as f64))
    }

    fn new(
        label: String,
        stage: &'static str,
        chunk: Option<(usize, usize)>,
        run_started: Instant,
    ) -> Self {
        Self {
            label,
            stage,
            chunk,
            stage_started: Instant::now(),
            run_started,
        }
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

    pub(crate) fn resident(&self) -> (bool, bool) {
        self.resident
    }

    pub(crate) fn progress(&self) -> Option<String> {
        self.progress.as_ref().map(RunProgress::text)
    }

    pub(crate) fn fraction(&self) -> Option<f32> {
        self.fraction
    }

    /// 剩余时间按整趟已用时间算，和任务卡片/历史的口径一致。
    pub(crate) fn remaining(&self) -> Option<Duration> {
        let fraction = self.fraction?;
        if !(0.15..1.0).contains(&fraction) {
            return None;
        }
        let progress = self.progress.as_ref()?;
        progress.remaining(fraction, Instant::now())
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
                self.run_started.unwrap_or_else(Instant::now),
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

        if self.in_flight() || queue.has_queued() {
            queue.enqueue(id);
            return AppEffects::notify();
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
            self.run_started.unwrap_or_else(Instant::now),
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
                    self.run_started.unwrap_or_else(Instant::now),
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
                let next = RunProgress::new(
                    label,
                    stage,
                    chunk,
                    self.run_started.unwrap_or_else(Instant::now),
                );
                self.fraction = progress_fraction(self.fraction, stage, chunk);
                self.progress = Some(next);
                (None, AppEffects::notify())
            }
            RunEvent::Notice { text } => {
                let mut progress = self.progress.take().unwrap_or(RunProgress::new(
                    text.clone(),
                    "unknown",
                    None,
                    self.run_started.unwrap_or_else(Instant::now),
                ));
                progress.label = text.clone();
                self.progress = Some(progress);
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
                    if let Some(t) = queue.find_task_mut(&id) {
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
                if let Some(t) = queue.find_task_mut(&id) {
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
        if std::mem::take(&mut self.halt_release) {
            if let Some(worker) = self.worker.as_ref() {
                worker.release();
            }
            self.resident = (false, false);
        }
        let next = queue.next_queued_id();

        self.release_after_task(settings);
        let mut effects = AppEffects::notify().with_save_queue();
        if let Some(next) = next {
            effects.merge(self.spawn_task(queue, &next, settings, hotwords, tx));
        } else if let Some(batch) = self.batch.take()
            && batch.ok + batch.err > 0
        {
            let saved = batch_saved_sec(batch.media_sec, batch.process_sec);
            effects.notice = Some(Notice::ok(crate::i18n::batch_summary(
                &crate::i18n::duration_s(saved.round() as u64),
                batch.ok + batch.err,
                batch.ok,
                batch.err,
            )));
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

    pub(crate) fn start_all(&mut self, cx: &mut Context<Self>) {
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
    use std::path::PathBuf;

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
        let now = std::time::Instant::now();
        let elapsed = std::time::Duration::from_secs(10);
        let progress = super::RunProgress {
            stage_started: now - elapsed,
            run_started: now - elapsed,
            ..progress
        };
        let remaining = progress.remaining(0.25, now).expect("25% 应给出估计");
        assert_eq!(remaining, elapsed * 3);
        assert!(progress.remaining(0.14, now).is_none());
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
}

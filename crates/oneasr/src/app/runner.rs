use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;
use oneasr_core::HotwordStore;
use oneasr_core::settings::Settings;

use crate::app::effects::AppEffects;
use crate::app::queue::QueueState;
use crate::app::session::{EventDecision, JobSession};
use crate::app::task::{Task, TaskPageKind, TaskStatus};
use crate::app::worker::{RunEvent, WorkerHandle, WorkerMsg};
use crate::app::{Msg, Notice, OneAsrApp, blocked_notice};
use crate::i18n::L;

#[derive(Debug, Clone)]
pub(crate) struct RunProgress {
    label: String,
    stage: &'static str,
    chunk: Option<(usize, usize)>,
    audio: Option<(f64, f64)>,
    stage_started: Instant,
    stage_seen: Instant,
    /// 本阶段进度样本：(时刻, 阶段内比例)。速率只从样本算，
    /// 单个样本（续跑首报）没有任何速度证据，不给估计。
    samples: Vec<(Instant, f32)>,
}

const MIN_STAGE_WITHIN: f32 = 0.15;

impl RunProgress {
    fn new(
        label: String,
        stage: &'static str,
        chunk: Option<(usize, usize)>,
        now: Instant,
    ) -> Self {
        let mut progress = Self {
            label,
            stage,
            chunk,
            audio: None,
            stage_started: now,
            stage_seen: now,
            samples: Vec::new(),
        };
        progress.push_sample(now);
        progress
    }

    fn push_sample(&mut self, now: Instant) {
        let Some(within) = self.stage_ratio() else {
            return;
        };
        if self
            .samples
            .last()
            .is_some_and(|&(at, w)| at == now && w == within)
        {
            return;
        }
        self.samples.push((now, within));
        // 只留最近一段的样本：速率看近期速度，不被阶段早期的慢块拖住。
        const MAX_SAMPLES: usize = 16;
        if self.samples.len() > MAX_SAMPLES {
            self.samples.remove(0);
        }
    }

    fn advance(
        &mut self,
        label: String,
        stage: &'static str,
        chunk: Option<(usize, usize)>,
        audio: Option<(f64, f64)>,
        now: Instant,
    ) {
        if self.stage != stage {
            self.stage = stage;
            self.stage_started = now;
            self.stage_seen = now;
            self.samples.clear();
        } else {
            if chunk != self.chunk {
                self.stage_seen = now;
            }
            if let (Some((prev_done, _)), Some((next_done, _))) = (self.audio, audio)
                && next_done + 1e-6 < prev_done
            {
                // 压制回退 CPU 会从 0 秒重新编码：清掉旧速率样本避免算出负/虚高 ETA。
                self.samples.clear();
            }
        }
        self.label = label;
        self.chunk = chunk;
        self.audio = audio;
        self.push_sample(now);
    }

    fn chunk_ratio(&self) -> Option<f32> {
        match self.chunk {
            Some((done, total)) if total > 1 && done > 0 => {
                Some((done.min(total) as f32 / total as f32).clamp(0.0, 1.0))
            }
            _ => None,
        }
    }

    /// 阶段内比例：有音频秒数口径时优先用它（真实媒体进度），
    /// 没有时退回 chunk 计数比。
    fn stage_ratio(&self) -> Option<f32> {
        if let Some((done, total)) = self.audio
            && total > 0.0
        {
            return Some((done / total).clamp(0.0, 1.0) as f32);
        }
        self.chunk_ratio()
    }

    fn remaining(&self, plan: &[StageBand]) -> Option<Duration> {
        let band = stage_band(plan, self.stage)?;
        let within = self.stage_ratio()?;
        if within < MIN_STAGE_WITHIN {
            return None;
        }
        if within >= 1.0 {
            return Some(Duration::ZERO);
        }
        // 速率只从本阶段的完成样本量：两个以上样本、时间与完成量都在前进
        // 才有速度可言。续跑首报（单个样本）天然无估计，不会把「还没量到
        // 速度」误读成「马上做完」。
        let (first_at, first_within) = self.samples.first()?;
        let (last_at, last_within) = self.samples.last()?;
        if self.samples.len() < 2 {
            return None;
        }
        let elapsed = last_at.saturating_duration_since(*first_at);
        let done_delta = (last_within - first_within) as f64;
        if elapsed.is_zero() || done_delta <= 0.0 {
            return None;
        }
        let rate = done_delta / elapsed.as_secs_f64();
        let stage_left = Duration::from_secs_f64(((1.0 - within as f64) / rate).max(0.0));
        let tail = ((100.0 - band.base - band.span) / band.span).max(0.0);
        Some(stage_left.mul_f64(1.0 + tail as f64))
    }

    pub(crate) fn text(&self) -> String {
        if self.stage == "burning"
            && let Some((done, total)) = self.audio
            && total.is_finite()
            && total > 0.0
        {
            let pct = ((done / total).clamp(0.0, 0.99) * 100.0).floor() as u32;
            return format!("{} · {pct}%", self.label);
        }
        crate::app::worker::stage_text(&self.label, self.chunk)
    }
}

const STAGE_WEIGHTS: &[(&str, f32, f32)] = &[
    ("converting", 0.0, 1.0),
    ("planning", 1.0, 1.0),
    ("rough_transcribing", 2.0, 1.0),
    ("loading_asr", 3.0, 2.0),
    ("transcribing", 5.0, 70.0),
    ("loading_aligner", 75.0, 2.0),
    ("aligning", 77.0, 18.0),
    ("exporting", 95.0, 5.0),
    ("burning", 100.0, 5.0),
];

/// 本次任务实际会跑的阶段在进度条上占的区间（归一化后首尾相接、总和 100）。
#[derive(Debug, Clone, Copy)]
pub(crate) struct StageBand {
    stage: &'static str,
    base: f32,
    span: f32,
}

/// 按本任务计划生成权重表（STAGE_WEIGHTS 是全量计划的原始权重）：
/// 热词粗转只在有热词运行时出现；原生时间戳的模型跑不到对齐阶段——
/// 不给它们预留区间，否则转写走完只到 75%，导出一来瞬跳 95%。
#[cfg(test)]
fn plan_bands(settings: &Settings) -> Vec<StageBand> {
    plan_bands_for(settings, true, false)
}

fn plan_bands_for(settings: &Settings, is_video: bool, is_transcript: bool) -> Vec<StageBand> {
    let native = settings.uses_native_timestamps();
    let plan_wants_burn = is_video
        && if is_transcript {
            oneasr_core::PipelinePlan::for_transcript_with(settings)
                .stages()
                .contains(&oneasr_core::AsrStage::Burning)
        } else {
            oneasr_core::PipelinePlan::for_transcribe(settings, &Default::default())
                .stages()
                .contains(&oneasr_core::AsrStage::Burning)
        };
    let planned: Vec<(&str, f32)> = STAGE_WEIGHTS
        .iter()
        .filter_map(|(stage, _base, span)| {
            let include = match *stage {
                "rough_transcribing" => settings.hotword_run.is_some(),
                "loading_aligner" | "aligning" => !native,
                "burning" => plan_wants_burn,
                _ => true,
            };
            include.then_some((*stage, *span))
        })
        .collect();
    let total: f32 = planned.iter().map(|(_, span)| *span).sum();
    if total <= 0.0 {
        return Vec::new();
    }
    let mut acc = 0.0f32;
    planned
        .into_iter()
        .map(|(stage, span)| {
            let scaled = span / total * 100.0;
            let band = StageBand {
                stage,
                base: acc,
                span: scaled,
            };
            acc += scaled;
            band
        })
        .collect()
}

fn stage_band<'a>(plan: &'a [StageBand], stage: &str) -> Option<&'a StageBand> {
    plan.iter().find(|band| band.stage == stage)
}

fn fraction_for(plan: &[StageBand], stage: &str, within: Option<f32>) -> Option<f32> {
    let band = stage_band(plan, stage)?;
    let within = within.unwrap_or(0.0).clamp(0.0, 1.0);
    Some(((band.base + band.span * within) / 100.0).clamp(0.0, 1.0))
}

fn progress_fraction(
    plan: &[StageBand],
    current: Option<f32>,
    stage: &str,
    within: Option<f32>,
) -> Option<f32> {
    let Some(next) = fraction_for(plan, stage, within) else {
        return current;
    };
    Some(current.unwrap_or(0.0).max(next))
}

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct BatchState {
    pub(super) ok: usize,
    pub(super) err: usize,
    pub(super) warned: usize,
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
            plan: Vec::new(),
            batch: None,
            run_started: None,
            last_run_warning: None,
            last_batch_warning: None,
        }
    }
}

pub(crate) struct RunnerState {
    worker: Option<WorkerHandle>,
    session: JobSession,
    resident: (bool, bool),
    halt_release: bool,
    running_id: Option<String>,
    progress: Option<RunProgress>,
    fraction: Option<f32>,
    plan: Vec<StageBand>,
    batch: Option<BatchState>,
    run_started: Option<Instant>,
    last_run_warning: Option<String>,
    last_batch_warning: Option<String>,
}

impl Drop for RunnerState {
    fn drop(&mut self) {
        self.session.request_cancel();
        if let Some(worker) = self.worker.take() {
            // 常驻模型卸显存经常超过 500ms。到点就丢线程的话，进程退出会把还在
            // GPU 里的工作线程掐掉，Windows 报 0xc0000409。这里等到卸完或 15 秒。
            worker.shutdown(Duration::from_secs(15));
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
        let mut row = settings.clone();
        row.language = task.language.clone();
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

    #[cfg(test)]
    pub(super) fn set_test_progress(&mut self, id: &str, fraction: Option<f32>) {
        self.running_id = Some(id.to_owned());
        self.fraction = fraction;
    }

    /// 把会话拨到 Running，用来证明某条路径有没有发出 `StopTask`：
    /// `stop_task` 只有在会话已 Running 时才会把它改成 Cancelling。
    #[cfg(test)]
    pub(super) fn arm_session_for_test(&mut self, id: &str) -> bool {
        self.running_id = Some(id.to_owned());
        self.session.try_start(id).is_some()
    }

    #[cfg(test)]
    pub(super) fn session_state_for_test(&self) -> crate::app::session::JobState {
        self.session.state().clone()
    }

    pub(crate) fn fraction(&self) -> Option<f32> {
        self.fraction
    }

    pub(crate) fn remaining(&self) -> Option<Duration> {
        self.progress.as_ref()?.remaining(&self.plan)
    }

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
        if task.needs_script() {
            return Some(crate::i18n::t(L::WHY_NO_SCRIPT).to_owned());
        }
        let row = settings_for_row(settings, hotwords, task, oneasr_core::i18n::ui_lang());
        if task.has_script() {
            row.can_start_transcript().err()
        } else {
            row.can_start().err()
        }
    }

    /// 按页批量开始：只把本页待处理的任务排进共享队列（调度仍是同一条
    /// 队列、同一批序），另一页的待处理任务原地不动。
    pub(crate) fn start_all_for(
        &mut self,
        queue: &mut QueueState,
        settings: &Settings,
        hotwords: &HotwordStore,
        tx: &Sender<Msg>,
        page: Option<TaskPageKind>,
    ) -> AppEffects {
        let candidates: Vec<Task> = queue
            .tasks()
            .iter()
            .filter(|t| {
                t.status == TaskStatus::Pending
                    && !t.needs_script()
                    && page.is_none_or(|want| t.page_kind() == want)
            })
            .cloned()
            .collect();
        if candidates.is_empty() {
            if page == Some(TaskPageKind::Script)
                && queue
                    .tasks()
                    .iter()
                    .any(|t| t.status == TaskStatus::Pending && t.needs_script())
            {
                return AppEffects::notice(Notice::warn(crate::i18n::t(L::WHY_NO_SCRIPT)));
            }
            return AppEffects::notice(Notice::info(crate::i18n::t(L::NO_PENDING)));
        }
        // 每一行都要过自己的门禁：自动页也一样，不能只看全局设置而漏掉
        // 某一行不支持的语言或空热词组。
        for task in &candidates {
            if let Some(reason) = Self::start_blocker_for(settings, hotwords, task) {
                return AppEffects::notice(blocked_notice(reason));
            }
        }
        // 文稿页全部开始与单行开始同一口径：先把可回写的脏文稿保存好，
        // 只读格式或 SRT 拆行不匹配留在内存里交给 worker。
        if page == Some(TaskPageKind::Script) {
            let ids: Vec<String> = candidates.iter().map(|t| t.id.clone()).collect();
            if let Err(err) = queue.save_ready_scripts(&ids) {
                return AppEffects::notice(Notice::error(crate::i18n::script_save_blocked(&err)));
            }
        }

        self.batch.get_or_insert(BatchState::default());
        match page {
            None => queue.assign_positions(true),
            Some(want) => {
                let pending_ids: Vec<String> = queue
                    .tasks()
                    .iter()
                    .filter(|t| {
                        t.status == TaskStatus::Pending
                            && !t.needs_script()
                            && t.page_kind() == want
                    })
                    .map(|t| t.id.clone())
                    .collect();
                for id in &pending_ids {
                    queue.enqueue(id);
                }
            }
        }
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
        if matches!(row.status, TaskStatus::Processing | TaskStatus::Queued)
            || self.running_id.as_deref() == Some(id)
        {
            return AppEffects::default();
        }
        // 只保存可回写的文稿；VTT/ASS 与 SRT 拆行不匹配只把内存正文交给
        // worker，保留脏标记和源文件时间戳。
        if let Err(err) = queue.save_ready_scripts(std::slice::from_ref(&row.id)) {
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

    /// 批量启动选中的多条任务（按列表顺序排队，跳过已在运行/排队或未挂文稿的行）。
    pub(crate) fn start_tasks(
        &mut self,
        queue: &mut QueueState,
        ids: &[String],
        settings: &Settings,
        hotwords: &HotwordStore,
        tx: &Sender<Msg>,
    ) -> AppEffects {
        let eligible: Vec<Task> = ids
            .iter()
            .filter_map(|id| queue.find_task(id).cloned())
            .filter(|t| {
                !matches!(t.status, TaskStatus::Processing | TaskStatus::Queued)
                    && self.running_id.as_deref() != Some(t.id.as_str())
                    && !t.needs_script()
            })
            .collect();
        if eligible.is_empty() {
            if ids
                .iter()
                .filter_map(|id| queue.find_task(id))
                .any(Task::needs_script)
            {
                return AppEffects::notice(Notice::warn(crate::i18n::t(L::WHY_NO_SCRIPT)));
            }
            return AppEffects::notice(Notice::info(crate::i18n::t(L::NO_PENDING)));
        }
        for row in &eligible {
            if let Some(reason) = Self::start_blocker_for(settings, hotwords, row) {
                return AppEffects::notice(blocked_notice(reason));
            }
        }
        let ids: Vec<String> = eligible.iter().map(|row| row.id.clone()).collect();
        if let Err(err) = queue.save_ready_scripts(&ids) {
            return AppEffects::notice(Notice::error(crate::i18n::script_save_blocked(&err)));
        }
        self.batch.get_or_insert(BatchState::default());
        for row in &eligible {
            queue.enqueue(&row.id);
        }
        let mut effects = AppEffects::notify().with_save_queue();
        if !self.in_flight()
            && let Some(next) = queue.next_queued_id()
        {
            effects.merge(self.spawn_task(queue, &next, settings, hotwords, tx));
        }
        effects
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
        self.last_run_warning = None;
        self.progress = Some(RunProgress::new(
            crate::i18n::t(L::TASK_PREPARING).to_owned(),
            "unknown",
            None,
            Instant::now(),
        ));
        self.fraction = None;
        let is_video =
            oneasr_core::media::media_kind(&task.path) == oneasr_core::media::MediaKind::Video;
        self.plan = plan_bands_for(&row, is_video, task.has_script());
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

    /// 按页停全部：只取消本页的运行行并把本页排队行打回待处理，另一页正在
    /// 跑的行、它的排队顺序与批进度都不动——调度仍是同一条共享队列，它跑
    /// 完后自然取到下一条排队任务。
    pub(crate) fn stop_all_for(
        &mut self,
        queue: &mut QueueState,
        page: Option<TaskPageKind>,
    ) -> AppEffects {
        let running_on_page = self
            .running_id
            .as_ref()
            .and_then(|id| queue.find_task(id))
            .is_some_and(|t| page.is_none_or(|want| t.page_kind() == want));
        if running_on_page {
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
        }
        queue.reset_queued_to_pending_for(page);
        if running_on_page && queue.next_queued_id().is_none() {
            self.batch = None;
        }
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

    /// 批量停止选中的多条任务（正在运行则请求取消，排队中打回待处理）。
    pub(crate) fn stop_tasks(&mut self, queue: &mut QueueState, ids: &[String]) -> AppEffects {
        let mut stopped_any = false;
        let mut stopped_running = false;
        for id in ids {
            let status = queue.find_task(id).map(|t| t.status);
            if self.running_id.as_deref() == Some(id.as_str())
                || status == Some(TaskStatus::Processing)
            {
                stopped_any = true;
                stopped_running = true;
                if self.session.request_cancel() {
                    self.progress = Some(RunProgress::new(
                        crate::i18n::t(L::TASK_STOPPING).to_owned(),
                        "unknown",
                        None,
                        Instant::now(),
                    ));
                }
            } else if status == Some(TaskStatus::Queued) {
                stopped_any = true;
                if let Some(t) = queue.find_task_mut(id) {
                    t.set_status(TaskStatus::Pending);
                    t.queue_seq = None;
                }
            }
        }
        if !stopped_any {
            return AppEffects::default();
        }
        if stopped_running && queue.next_queued_id().is_none() {
            self.batch = None;
        }
        AppEffects::notice(Notice::info(crate::i18n::t(L::TASK_CANCELLED))).with_save_queue()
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
                audio,
            } => {
                self.note_stage(stage, label, chunk, audio);
                (None, AppEffects::notify())
            }
            RunEvent::Status { text } => {
                self.note_status(&text);
                (None, AppEffects::notify())
            }
            RunEvent::Notice { text } => {
                self.note_notice(&text);
                // 仅保留导出/压制收尾阶段的告警作任务完成提示；
                // 转写/加载期间的瞬时提示（如回退 CPU 重跑）在完成后不应再冒充告警。
                if self
                    .progress
                    .as_ref()
                    .is_some_and(|p| matches!(p.stage, "exporting" | "burning"))
                {
                    self.last_run_warning = Some(text.clone());
                }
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

                let warning = self.last_run_warning.take();
                if let Some(w) = &warning {
                    self.last_batch_warning = Some(w.clone());
                }
                if let Some(batch) = self.batch.as_mut() {
                    batch.ok += 1;
                    if warning.is_some() {
                        batch.warned += 1;
                    }
                    batch.media_sec += media_sec;
                    batch.process_sec += elapsed;
                }

                let notice = match warning {
                    Some(msg) => Notice::warn(msg),
                    None => Notice::ok(crate::i18n::t(L::TASK_DONE)),
                };
                let mut effects = AppEffects::notice(notice).with_beep(crate::sfx::Sfx::Reminder);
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

    fn note_stage(
        &mut self,
        stage: &'static str,
        label: String,
        chunk: Option<(usize, usize)>,
        audio: Option<(f64, f64)>,
    ) {
        let now = Instant::now();
        match self.progress.as_mut() {
            Some(progress) => progress.advance(label, stage, chunk, audio, now),
            None => {
                let mut progress = RunProgress::new(label, stage, chunk, now);
                progress.audio = audio;
                progress.push_sample(now);
                self.progress = Some(progress);
            }
        }
        let within = self.progress.as_ref().and_then(|p| p.stage_ratio());
        self.fraction = progress_fraction(&self.plan, self.fraction, stage, within);
    }

    fn note_status(&mut self, text: &str) {
        let mut progress = self
            .progress
            .take()
            .unwrap_or_else(|| RunProgress::new(text.to_owned(), "unknown", None, Instant::now()));
        progress.label = text.to_owned();
        progress.chunk = None;
        progress.audio = None;
        progress.samples.clear();
        self.progress = Some(progress);
    }

    fn note_notice(&mut self, text: &str) {
        let mut progress = self
            .progress
            .take()
            .unwrap_or_else(|| RunProgress::new(text.to_owned(), "unknown", None, Instant::now()));
        progress.label = text.to_owned();
        progress.chunk = None;
        progress.audio = None;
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
        self.plan.clear();
        let next = queue.next_queued_id();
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
            && batch.ok > 0
        {
            let batch_warning = self.last_batch_warning.take();
            if batch.ok + batch.err == 1 && batch.warned > 0 {
                // 单任务带告警收尾时保留具体告警原文，不被“1 成功 / 0 失败”覆盖。
            } else {
                let saved = batch_saved_sec(batch.media_sec, batch.process_sec);
                let summary = crate::i18n::batch_summary(
                    &crate::i18n::duration_s(saved.round() as u64),
                    batch.ok + batch.err,
                    batch.ok,
                    batch.err,
                );
                let mut notice = if batch.err > 0 || batch.warned > 0 {
                    Notice::warn(summary)
                } else {
                    Notice::ok(summary)
                };
                if batch.warned > 0
                    && let Some(detail) = batch_warning
                {
                    notice = notice.with_detail(detail);
                }
                effects.notice = Some(notice);
            }
        } else {
            self.last_batch_warning = None;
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

    pub(crate) fn displayed_fraction(&self, window: &mut Window, cx: &mut App) -> Option<f32> {
        // 官方 transition 采样：打断从当前值续算、反向按剩余距离缩短，
        // 静止零帧。channel 按任务分键，新任务首帧直接落在目标上。
        let target = self.progress_fraction()?;
        let task_key = self.running_task_id().unwrap_or("none");
        // 仅自绘行条在这里补间，详情与状态栏由 Progress 内部按同一主题曲线补间。
        let motion = cx.theme().motion_tokens();
        let value = gpui_kit::base::motion::transition(
            format!("progress-fraction-{task_key}"),
            target,
            gpui_kit::base::motion::Transition::new(motion.duration_normal)
                .easing(motion.easing_move.clone()),
            window,
            cx,
        );
        Some(value.clamp(0.0, 1.0))
    }

    pub(crate) fn batch_progress(&self) -> Option<(usize, usize)> {
        self.runner.batch_progress(&self.queue)
    }

    pub(crate) fn running_task_id(&self) -> Option<&str> {
        self.runner.running_id()
    }

    pub(crate) fn start_all(&mut self, cx: &mut Context<Self>) {
        self.sync_from_transcript_editor(cx);
        // 批量开始按当前页收口：在文稿页按「全部开始」只排文稿任务。
        let page = match self.screen {
            crate::ui::Screen::Transcript => Some(TaskPageKind::Script),
            crate::ui::Screen::Queue => Some(TaskPageKind::Auto),
            _ => None,
        };
        let effects = self.runner.start_all_for(
            &mut self.queue,
            self.settings.current(),
            self.hotwords.store(),
            &self.tx,
            page,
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
        self.sync_from_transcript_editor(cx);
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
        // 按页停：当前页的「全部停止」只停本页的运行/排队行，无关页在跑的行
        // 不受影响；在无关页按开始仍能把本页行排进同一条共享队列。
        let page = match self.screen {
            crate::ui::Screen::Transcript => Some(TaskPageKind::Script),
            crate::ui::Screen::Queue => Some(TaskPageKind::Auto),
            _ => None,
        };
        let effects = self.runner.stop_all_for(&mut self.queue, page);
        self.apply_effects(effects, cx);
    }

    pub(crate) fn stop_task(&mut self, id: &str, cx: &mut Context<Self>) {
        let effects = self.runner.stop_task(&mut self.queue, id);
        self.apply_effects(effects, cx);
    }

    pub(crate) fn start_selected_on_page(&mut self, page: TaskPageKind, cx: &mut Context<Self>) {
        if page == TaskPageKind::Script {
            self.sync_from_transcript_editor(cx);
        }
        let ids = self.queue.selected_ids(page);
        let effects = self.runner.start_tasks(
            &mut self.queue,
            &ids,
            self.settings.current(),
            self.hotwords.store(),
            &self.tx,
        );
        self.apply_effects(effects, cx);
    }

    pub(crate) fn stop_selected_on_page(&mut self, page: TaskPageKind, cx: &mut Context<Self>) {
        let ids = self.queue.selected_ids(page);
        let effects = self.runner.stop_tasks(&mut self.queue, &ids);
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

    fn alignment_settings(root: &std::path::Path) -> Settings {
        let mut settings = Settings {
            output_srt: true,
            ..Settings::default()
        };
        let id = oneasr_core::ModelId::OmniAsrCtc300M;
        settings.set_model_dir(
            id,
            oneasr_core::model::testing::install_catalog_dir(id, root),
        );
        settings
    }

    #[test]
    fn page_batch_skips_unpaired_and_warns_when_none_ready() {
        use super::{L, TaskPageKind::Script};
        let dir = crate::app::task::TaskTestDir::new();
        let settings = alignment_settings(&dir.0);
        let store = HotwordStore::default();
        let (tx, _rx) = std::sync::mpsc::channel();
        let mut runner = RunnerState::default();
        runner.running_id = Some("active".into());
        let mut queue = QueueState::default();
        let mut empty = task("empty.wav");
        empty.page = Script;
        let why = crate::i18n::t(L::WHY_NO_SCRIPT);
        assert_eq!(
            RunnerState::start_blocker_for(&settings, &store, &empty).as_deref(),
            Some(why)
        );
        queue.tasks.push(empty);
        let notice = runner
            .start_all_for(&mut queue, &settings, &store, &tx, Some(Script))
            .notice
            .unwrap();
        assert_eq!(notice.kind, NoticeKind::Warn);
        assert_eq!(notice.text, why);
        let path = dir.0.join("ready.txt");
        std::fs::write(&path, "ready").unwrap();
        queue.tasks.push(task("ready.wav"));
        queue.attach_transcript("ready.wav", path);
        runner.start_all_for(&mut queue, &settings, &store, &tx, Some(Script));
        assert_eq!(queue.tasks[0].status, TaskStatus::Pending);
        assert_eq!(queue.tasks[1].status, TaskStatus::Queued);
        queue.assign_positions(true);
        assert_eq!(queue.tasks[0].status, TaskStatus::Pending);
    }

    #[test]
    fn page_srt_split_queues_without_overwriting_source() {
        let dir = crate::app::task::TaskTestDir::new();
        let settings = alignment_settings(&dir.0);
        let path = dir.0.join("clip.SRT");
        let original = "1\r\n00:00:00,000 --> 00:00:01,000\r\none two\r\n\r\n";
        std::fs::write(&path, original).unwrap();
        let mut queue = QueueState::default();
        queue.tasks.push(task("clip.wav"));
        queue.attach_transcript("clip.wav", path.clone());
        let staged = queue.tasks[0].script_mut().unwrap();
        assert!(!staged.is_srt_line_count_mismatch());
        staged.set_text("one\n  \ntwo".into());
        assert!(staged.is_srt_line_count_mismatch());
        assert!(staged.save().is_err());
        staged.path = Some(dir.0.join("clip.txt"));
        assert!(!staged.is_srt_line_count_mismatch());
        staged.path = Some(path.clone());
        let mut runner = RunnerState::default();
        runner.running_id = Some("active".into());
        let (tx, _rx) = std::sync::mpsc::channel();
        runner.start_task(
            &mut queue,
            "clip.wav",
            &settings,
            &HotwordStore::default(),
            &tx,
        );
        assert_eq!(queue.tasks[0].status, TaskStatus::Queued);
        let staged = queue.tasks[0].script().unwrap();
        assert!(staged.dirty());
        assert_eq!(staged.text(), "one\n  \ntwo");
        assert_eq!(std::fs::read_to_string(path).unwrap(), original);
    }

    #[test]
    fn a_row_with_a_script_leaves_the_timeline_aligner_alone() {
        use oneasr_core::HotwordStore;
        use oneasr_core::i18n::UiLang;
        use oneasr_core::settings::Settings;
        use oneasr_core::transcript::{Transcript, TranscriptKind};

        let store = HotwordStore::default();
        let mut row = task("a.wav");
        let plain = settings_for_row(&Settings::default(), &store, &row, UiLang::Zh);
        assert_eq!(
            plain.timeline_aligner(),
            oneasr_core::ModelId::default_aligner(),
            "没挂文稿时不该改用户选的时间轴模型"
        );

        row.page = crate::app::task::TaskPageKind::Script;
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
            with_script.timeline_aligner(),
            plain.timeline_aligner(),
            "挂了文稿也不该改时间轴模型——文稿路径固定 CTC 是管线自己的事"
        );
        assert_eq!(
            oneasr_core::PipelinePlan::for_transcript().timing(),
            oneasr_core::TimingSource::Aligner(oneasr_core::ModelId::OmniAsrCtc300M),
            "文稿对齐必须走 CTC"
        );
    }

    /// 阶段权重以「需要外挂对齐器」的模型为样本：显式选卡，不押默认 ASR
    /// （默认已是自带时间轴的 Cohere Nano，阶段计划里没有对齐阶段）。
    fn qwen_settings() -> oneasr_core::settings::Settings {
        oneasr_core::settings::Settings {
            asr_model: oneasr_core::QWEN3_ASR_06B.into(),
            ..oneasr_core::settings::Settings::default()
        }
    }

    #[test]
    fn row_gate_feeds_the_bound_hotword_group_to_core() {
        use oneasr_core::HotwordStore;
        use oneasr_core::hotword::HotwordGroup;
        use oneasr_core::i18n::UiLang;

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

        let s = settings_for_row(&qwen_settings(), &store, &row, UiLang::Zh);
        assert!(s.hotword_run.is_some(), "行绑定没进到门禁输入里");
        assert!(s.hotword_blocks_start(), "空词组的绑定必须挡开始");

        row.language = "ja".into();
        let s = settings_for_row(&qwen_settings(), &store, &row, UiLang::Zh);
        assert!(!s.hotword_blocks_start(), "日文行不该被热词挡");
    }

    #[test]
    fn stage_fraction_uses_stable_keys_and_is_monotonic() {
        // Qwen 样本（外挂对齐器、无热词粗转）：原始权重和 99，计划内归一化到 100。
        let plan = super::plan_bands(&qwen_settings());
        let mut fraction = None;
        let sequence = [
            ("converting", Some((1, 2)), 0.0051),
            ("planning", None, 0.0101),
            ("transcribing", Some((1, 4)), 0.2172),
            ("transcribing", Some((3, 4)), 0.5707),
            ("transcribing", Some((1, 4)), 0.5707),
            ("aligning", Some((1, 2)), 0.8586),
            ("exporting", None, 0.9495),
        ];
        let mut previous = -1.0;
        for (stage, chunk, expected) in sequence {
            let within = chunk.map(|(done, total)| done as f32 / total as f32);
            let next = super::progress_fraction(&plan, fraction, stage, within);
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
        assert!(
            (fraction.unwrap() - 0.9495).abs() < 1e-4,
            "导出开始时应停在导出段起点：{fraction:?}"
        );
    }

    #[test]
    fn unknown_stage_keeps_the_last_known_fraction() {
        let plan = super::plan_bands(&qwen_settings());
        let known = super::progress_fraction(&plan, None, "transcribing", Some(0.5));
        assert!(
            (known.unwrap() - 0.3939).abs() < 1e-4,
            "转写中点应按归一化权重算：{known:?}"
        );
        assert_eq!(
            super::progress_fraction(&plan, known, "brand_new_stage", Some(0.9)),
            known,
            "未知阶段不该覆盖已知比例"
        );
        assert_eq!(
            super::progress_fraction(&plan, None, "brand_new_stage", Some(0.9)),
            None,
            "还没任何已知阶段时，未知阶段不能凭空造出比例"
        );
    }

    #[test]
    fn native_timestamp_plan_has_no_aligner_gap() {
        // 原生时间戳的计划不含对齐阶段，转写走完直接接上导出（不再瞬跳 20%）。
        let mut s = Settings::default();
        s.select_asr_model(oneasr_core::ModelId::CohereTranscribe2B);
        let plan = super::plan_bands(&s);
        assert!(
            plan.iter()
                .all(|b| b.stage != "aligning" && b.stage != "loading_aligner"),
            "原生时间戳计划不应含对齐阶段：{plan:?}"
        );
        let end = super::fraction_for(&plan, "transcribing", Some(1.0)).expect("转写阶段");
        let start = super::fraction_for(&plan, "exporting", Some(0.0)).expect("导出阶段");
        assert!(
            (end - start).abs() < 1e-4,
            "转写终点应与导出起点相接：{end} vs {start}"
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
                audio: None,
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
        progress.advance(
            "转写".into(),
            "transcribing",
            Some((2, 10)),
            None,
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
            None,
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
        // 解码花了 300s 才进转写；转写内两个样本给出本阶段速率
        //（60s 完成 10%），剩余按该速率外推，不背解码的 5 分钟。
        let mut progress = super::RunProgress::new(
            "转写".into(),
            "transcribing",
            Some((1, 10)),
            start + Duration::from_secs(300),
        );
        progress.advance(
            "转写".into(),
            "transcribing",
            Some((2, 10)),
            None,
            start + Duration::from_secs(360),
        );

        let remaining = progress
            .remaining(&super::plan_bands(&qwen_settings()))
            .expect("2/10 已经能给出估计");
        assert!(
            (Duration::from_secs(600)..Duration::from_secs(720)).contains(&remaining),
            "按本阶段速率外推应落在 10–12 分钟，实际 {remaining:?}"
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

        let plan = super::plan_bands(&qwen_settings());
        assert!(
            at("transcribing", Some((1, 10)), 30)
                .remaining(&plan)
                .is_none(),
            "10% 还没到门槛：第一块里常含着加载开销，不能拿它外推"
        );
        assert!(
            at("transcribing", Some((5, 10)), 0)
                .remaining(&plan)
                .is_none(),
            "阶段刚起步（已用 0 秒）外推必得 0：续跑首报不能说成马上做完"
        );
        let resumed = super::RunProgress {
            audio: Some((400.0, 1000.0)),
            ..at("transcribing", Some((2, 10)), 0)
        };
        assert!(
            resumed.remaining(&plan).is_none(),
            "续跑首报已有 40% 音频秒数也不能给估计：本阶段还没开始计时"
        );
        assert!(
            at("converting", None, 300).remaining(&plan).is_none(),
            "没有分块的阶段不给估计"
        );
        assert!(
            at("transcribing", Some((1, 1)), 60)
                .remaining(&plan)
                .is_none(),
            "1/1 没有速度可外推"
        );
        assert!(
            at("unknown", Some((2, 10)), 60).remaining(&plan).is_none(),
            "未知阶段没有权重表"
        );

        let mut aligning_progress =
            super::RunProgress::new("对齐".into(), "aligning", Some((1, 20)), start);
        aligning_progress.advance(
            "对齐".into(),
            "aligning",
            Some((5, 20)),
            None,
            start + Duration::from_secs(120),
        );
        let aligning = aligning_progress
            .remaining(&plan)
            .expect("对齐 25% 应给出估计");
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
                    audio: None,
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
    fn cross_page_stop_all_only_stops_current_page() {
        use crate::app::task::{StagedTranscript, TaskPageKind};
        use oneasr_core::transcript::{Transcript, TranscriptKind};

        fn scripted(name: &str) -> Task {
            let mut row = task(name);
            row.page = crate::app::task::TaskPageKind::Script;
            row.transcript = Some(StagedTranscript::from_core(
                &Transcript {
                    text: "台词".into(),
                    kind: TranscriptKind::Plain,
                    original: "台词".into(),
                    encoding: None,
                },
                None,
            ));
            row
        }

        let mut runner = RunnerState::default();
        let mut queue = QueueState::default();
        let mut auto_queued = task("a.wav");
        auto_queued.status = TaskStatus::Queued;
        auto_queued.queue_seq = Some(1);
        let mut script_running = scripted("s.wav");
        script_running.status = TaskStatus::Processing;
        let mut script_queued = scripted("t.wav");
        script_queued.status = TaskStatus::Queued;
        script_queued.queue_seq = Some(2);
        queue.tasks = vec![auto_queued, script_running, script_queued];

        let started = runner.session.try_start("s.wav").expect("start");
        runner.running_id = Some("s.wav".into());

        // 停在自动页：文稿页正在跑的行不能被误停，自动排队行回待处理。
        let _ = runner.stop_all_for(&mut queue, Some(TaskPageKind::Auto));
        assert!(
            !started.cancel.is_cancelled(),
            "停自动页不该取消文稿页正在跑的行"
        );
        assert!(!runner.halt_release);
        assert_eq!(
            queue.find_task("a.wav").map(|t| (t.status, t.queue_seq)),
            Some((TaskStatus::Pending, None)),
            "本页排队行回待处理"
        );
        assert_eq!(
            queue.find_task("t.wav").map(|t| (t.status, t.queue_seq)),
            Some((TaskStatus::Queued, Some(2))),
            "另一页排队顺序不动"
        );
        assert_eq!(
            queue.find_task("s.wav").map(|t| t.status),
            Some(TaskStatus::Processing)
        );

        // 切到文稿页停：这才取消正在跑的行，另一页已回待处理的行不被回滚。
        let _ = runner.stop_all_for(&mut queue, Some(TaskPageKind::Script));
        assert!(started.cancel.is_cancelled(), "停本页必须真正取消运行行");
        assert!(runner.halt_release);
        assert_eq!(
            queue.find_task("t.wav").map(|t| (t.status, t.queue_seq)),
            Some((TaskStatus::Pending, None))
        );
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
            chunk_sec: row_settings.chunk_target_seconds_of(row_settings.selected_asr_id()),
            chunks: vec![(0.0, 60.0), (60.0, 120.0)],
            speech_segments: vec![(0.0, 120.0)],
            multi_chunk: true,
            vad_refine: false,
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

        let mut global_zh = row_settings.clone();
        global_zh.language = "zh".into();
        let hint = RunnerState::resume_hint_in(&root.0, &row_task, &global_zh);
        assert!(
            hint.is_some(),
            "按行语言读恢复提示必须命中已有进度，不该被全局语言误杀"
        );
        assert!(sentinel.is_file(), "读恢复提示绝不能删掉工作目录里的文件");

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

        queue.tasks[0].status = TaskStatus::Done;
        queue.tasks[1].status = TaskStatus::Processing;
        runner.running_id = Some("t1.wav".into());
        runner.batch.as_mut().unwrap().ok = 1;
        assert_eq!(runner.batch_progress(&queue), Some((2, 10)));

        queue.tasks[1].status = TaskStatus::Error;
        queue.tasks[2].status = TaskStatus::Processing;
        runner.running_id = Some("t2.wav".into());
        runner.batch.as_mut().unwrap().err = 1;
        assert_eq!(runner.batch_progress(&queue), Some((3, 10)));

        queue.tasks[9].status = TaskStatus::Pending;
        assert_eq!(runner.batch_progress(&queue), Some((3, 9)));
    }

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

    #[test]
    fn done_preserves_run_warning_and_marks_batch_warned() {
        let mut runner = RunnerState::default();
        let mut queue = QueueState::default();
        let mut row = Task::from_path("video.mp4", "zh");
        row.status = TaskStatus::Processing;
        let id = row.id.clone();
        queue.tasks.push(row);

        let started = runner.session.try_start(&id).expect("start");
        runner.running_id = Some(id);
        runner.batch = Some(super::BatchState::default());

        let (tx, _rx) = std::sync::mpsc::channel();
        // 1. 转写期间的瞬时告警（如回退 CPU）不应覆盖最终完成提示。
        let (_, _) = runner.on_worker_msg(
            crate::app::worker::WorkerMsg::Job {
                job_id: started.job_id,
                event: RunEvent::Stage {
                    stage: "transcribing",
                    label: "转写".into(),
                    chunk: None,
                    audio: None,
                },
            },
            &mut queue,
            &Settings::default(),
            &HotwordStore::default(),
            &tx,
        );
        let (_, _) = runner.on_worker_msg(
            crate::app::worker::WorkerMsg::Job {
                job_id: started.job_id,
                event: RunEvent::Notice {
                    text: "transient cpu fallback".into(),
                },
            },
            &mut queue,
            &Settings::default(),
            &HotwordStore::default(),
            &tx,
        );
        assert!(runner.last_run_warning.is_none());

        // 2. 压制阶段的持久告警必须在 Done 后保留原文。
        let (_, _) = runner.on_worker_msg(
            crate::app::worker::WorkerMsg::Job {
                job_id: started.job_id,
                event: RunEvent::Stage {
                    stage: "burning",
                    label: "压制字幕".into(),
                    chunk: None,
                    audio: None,
                },
            },
            &mut queue,
            &Settings::default(),
            &HotwordStore::default(),
            &tx,
        );
        let (_, _) = runner.on_worker_msg(
            crate::app::worker::WorkerMsg::Job {
                job_id: started.job_id,
                event: RunEvent::Notice {
                    text: "burn warning".into(),
                },
            },
            &mut queue,
            &Settings::default(),
            &HotwordStore::default(),
            &tx,
        );
        let (_, fx) = runner.on_worker_msg(
            crate::app::worker::WorkerMsg::Job {
                job_id: started.job_id,
                event: RunEvent::Done {
                    output: Some(PathBuf::from("video.srt")),
                    timeline: None,
                },
            },
            &mut queue,
            &Settings::default(),
            &HotwordStore::default(),
            &tx,
        );
        let notice = fx.notice.expect("done must preserve warning notice");
        assert_eq!(notice.kind, crate::app::NoticeKind::Warn);
        assert!(notice.text.contains("burn warning"), "{:?}", notice.text);

        // TXT+JSON 视频同样带时间轴，进度区间必须包含 burning；音频或纯 TXT 不包含。
        let mut txt_json = Settings {
            output_srt: false,
            output_vtt: false,
            output_ass: false,
            output_txt: true,
            output_json: true,
            output_burn_mp4: true,
            ..Settings::default()
        };
        assert!(
            super::plan_bands_for(&txt_json, true, false)
                .iter()
                .any(|b| b.stage == "burning")
        );
        assert!(
            !super::plan_bands_for(&txt_json, false, false)
                .iter()
                .any(|b| b.stage == "burning")
        );
        txt_json.output_json = false;
        assert!(
            !super::plan_bands_for(&txt_json, true, false)
                .iter()
                .any(|b| b.stage == "burning")
        );
    }

    #[test]
    fn burning_status_is_transient_and_audio_regression_resets_eta_samples() {
        let mut runner = RunnerState::default();
        let mut queue = QueueState::default();
        let mut row = Task::from_path("video.mp4", "zh");
        row.status = TaskStatus::Processing;
        let id = row.id.clone();
        queue.tasks.push(row);

        let started = runner.session.try_start(&id).expect("start");
        runner.running_id = Some(id);
        runner.plan = super::plan_bands_for(
            &Settings {
                output_burn_mp4: true,
                ..Settings::default()
            },
            true,
            false,
        );
        let (tx, _rx) = std::sync::mpsc::channel();

        let _ = runner.on_worker_msg(
            crate::app::worker::WorkerMsg::Job {
                job_id: started.job_id,
                event: RunEvent::Stage {
                    stage: "burning",
                    label: "导出字幕视频".into(),
                    chunk: None,
                    audio: Some((50.0, 100.0)),
                },
            },
            &mut queue,
            &Settings::default(),
            &HotwordStore::default(),
            &tx,
        );
        assert_eq!(runner.progress().as_deref(), Some("导出字幕视频 · 50%"));
        let mid_fraction = runner.fraction().expect("burning fraction");
        assert_eq!(runner.progress.as_ref().unwrap().samples.len(), 1);

        let (_, status_fx) = runner.on_worker_msg(
            crate::app::worker::WorkerMsg::Job {
                job_id: started.job_id,
                event: RunEvent::Status {
                    text: "硬件加速暂不可用，正在改用 CPU 重新导出".into(),
                },
            },
            &mut queue,
            &Settings::default(),
            &HotwordStore::default(),
            &tx,
        );
        assert!(
            status_fx.notice.is_none(),
            "瞬时状态不能弹 toast 或冒充告警"
        );
        assert!(runner.last_run_warning.is_none());
        assert_eq!(
            runner.progress().as_deref(),
            Some("硬件加速暂不可用，正在改用 CPU 重新导出")
        );
        assert!(runner.progress.as_ref().unwrap().samples.is_empty());
        assert_eq!(runner.fraction(), Some(mid_fraction));

        // 模拟同一阶段直接发生音频秒数回退（不经过 Status），也必须清空样本但保持总进度单调。
        runner.note_stage("burning", "导出字幕视频".into(), None, Some((60.0, 100.0)));
        assert_eq!(runner.progress.as_ref().unwrap().samples.len(), 1);
        runner.note_stage("burning", "导出字幕视频".into(), None, Some((70.0, 100.0)));
        assert_eq!(runner.progress.as_ref().unwrap().samples.len(), 2);
        let high_fraction = runner.fraction().expect("high fraction");
        runner.note_stage("burning", "导出字幕视频".into(), None, Some((2.0, 100.0)));
        assert_eq!(
            runner.progress.as_ref().unwrap().samples.len(),
            1,
            "回退后旧样本必须清掉，只保留新起点的 1 个样本"
        );
        assert_eq!(runner.remaining(), None);
        assert_eq!(runner.fraction(), Some(high_fraction));
        assert_eq!(runner.progress().as_deref(), Some("导出字幕视频 · 2%"));
    }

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

    #[test]
    fn start_tasks_and_stop_tasks_act_only_on_selected_rows() {
        let mut runner = RunnerState::default();
        let mut queue = QueueState::default();
        let mut a = task("a.wav");
        let b = task("b.wav");
        let c = task("c.wav");
        let d = task("d.wav");
        a.status = TaskStatus::Processing;
        queue.tasks = vec![a, b, c, d];
        let _ = runner.session.try_start("a.wav");
        runner.running_id = Some("a.wav".into());

        let (tx, _rx) = std::sync::mpsc::channel();
        let dir = crate::app::task::TaskTestDir::new();
        let mut settings = qwen_settings();
        settings.output_srt = true;
        let asr_id = oneasr_core::ModelId::Qwen3Asr06B;
        let align_id = settings.timeline_aligner();
        settings.set_model_dir(
            asr_id,
            oneasr_core::model::testing::install_catalog_dir(asr_id, &dir.0),
        );
        settings.set_model_dir(
            align_id,
            oneasr_core::model::testing::install_catalog_dir(align_id, &dir.0),
        );

        let fx = runner.start_tasks(
            &mut queue,
            &["b.wav".into(), "d.wav".into()],
            &settings,
            &HotwordStore::default(),
            &tx,
        );
        assert!(fx.save_queue);
        assert_eq!(queue.find_task("b.wav").unwrap().status, TaskStatus::Queued);
        assert_eq!(
            queue.find_task("c.wav").unwrap().status,
            TaskStatus::Pending
        );
        assert_eq!(queue.find_task("d.wav").unwrap().status, TaskStatus::Queued);

        let _ = runner.stop_tasks(&mut queue, &["d.wav".into()]);
        assert_eq!(queue.find_task("b.wav").unwrap().status, TaskStatus::Queued);
        assert_eq!(
            queue.find_task("d.wav").unwrap().status,
            TaskStatus::Pending
        );
    }

    fn script_task(
        dir: &std::path::Path,
        name: &str,
        script_name: &str,
        original: &str,
    ) -> (Task, PathBuf) {
        let media = dir.join(name);
        let script_path = dir.join(script_name);
        std::fs::write(&media, b"stub").unwrap();
        std::fs::write(&script_path, original).unwrap();
        let mut row = task(name);
        row.path = media;
        row.page = crate::app::task::TaskPageKind::Script;
        let parsed = oneasr_core::transcript::read_transcript(&script_path).unwrap();
        let mut staged = crate::app::task::StagedTranscript::from_core_with_language(
            &parsed,
            Some(script_path.clone()),
            "zh",
        );
        staged.set_text("edited".into());
        row.transcript = Some(staged);
        (row, script_path)
    }

    #[test]
    fn readonly_dirty_scripts_start_and_save_on_quit_without_error() {
        let dir = crate::app::task::TaskTestDir::new();
        let settings = alignment_settings(&dir.0);
        let store = HotwordStore::default();
        let (tx, _rx) = std::sync::mpsc::channel();
        let mut runner = RunnerState::default();
        runner.running_id = Some("active".into());
        let mut queue = QueueState::default();
        let (vtt, vtt_path) = script_task(
            &dir.0,
            "v.wav",
            "v.vtt",
            "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nold\n",
        );
        let (ass, ass_path) = script_task(
            &dir.0,
            "a.wav",
            "a.ass",
            "[Events]\nDialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,old",
        );
        queue.tasks = vec![vtt, ass];

        let fx = runner.start_task(&mut queue, "v.wav", &settings, &store, &tx);
        assert!(fx.notice.is_none(), "只读文稿开始不应被回写错误挡住");
        assert_eq!(queue.find_task("v.wav").unwrap().status, TaskStatus::Queued);
        assert_eq!(
            queue.find_task("v.wav").unwrap().script().unwrap().text(),
            "edited"
        );

        let fx = runner.start_tasks(&mut queue, &["a.wav".into()], &settings, &store, &tx);
        assert!(fx.notice.is_none(), "批量开始只读文稿也不应报回写错误");
        assert_eq!(queue.find_task("a.wav").unwrap().status, TaskStatus::Queued);

        let (saved, errors) = queue.save_dirty_scripts();
        assert_eq!(saved, 0);
        assert!(errors.is_empty(), "{errors:?}");
        assert!(std::fs::read_to_string(vtt_path).unwrap().contains("old"));
        assert!(std::fs::read_to_string(ass_path).unwrap().contains("old"));
    }

    #[test]
    fn start_all_for_validates_each_row_and_saves_transcript_script() {
        let dir = crate::app::task::TaskTestDir::new();
        let settings = alignment_settings(&dir.0);
        let store = HotwordStore::default();
        let (tx, _rx) = std::sync::mpsc::channel();

        // Auto 页：第一行就绪、第二行语言不受支持，必须整批拒绝且不排入第一行。
        let dir2 = crate::app::task::TaskTestDir::new();
        let mut settings_auto = qwen_settings();
        settings_auto.output_srt = true;
        let asr_id = oneasr_core::ModelId::Qwen3Asr06B;
        let align_id = settings_auto.timeline_aligner();
        settings_auto.set_model_dir(
            asr_id,
            oneasr_core::model::testing::install_catalog_dir(asr_id, &dir2.0),
        );
        settings_auto.set_model_dir(
            align_id,
            oneasr_core::model::testing::install_catalog_dir(align_id, &dir2.0),
        );
        let mut good = task("good.wav");
        good.language = "zh".into();
        let mut bad = task("bad.wav");
        bad.language = "uk".into();
        let mut queue = QueueState::default();
        queue.tasks = vec![good, bad];
        let mut runner = RunnerState::default();
        runner.running_id = Some("active".into());
        let fx = runner.start_all_for(
            &mut queue,
            &settings_auto,
            &store,
            &tx,
            Some(crate::app::task::TaskPageKind::Auto),
        );
        let notice = fx.notice.expect("第二行被挡住时要报原因");
        assert_eq!(notice.kind, NoticeKind::Warn);
        assert!(
            notice.message(oneasr_core::i18n::UiLang::En).contains("uk"),
            "提示要点名挡住的那一行原因：{}",
            notice.message(oneasr_core::i18n::UiLang::En)
        );
        assert_eq!(
            queue.find_task("good.wav").unwrap().status,
            TaskStatus::Pending
        );
        assert_eq!(
            queue.find_task("bad.wav").unwrap().status,
            TaskStatus::Pending
        );

        // Transcript 页：全部开始前要保存可回写的脏文稿。
        let (row, path) = script_task(&dir.0, "ready.wav", "ready.txt", "original");
        let mut queue = QueueState::default();
        queue.tasks = vec![row];
        let fx = runner.start_all_for(
            &mut queue,
            &settings,
            &store,
            &tx,
            Some(crate::app::task::TaskPageKind::Script),
        );
        assert!(fx.notice.is_none());
        assert_eq!(
            queue.find_task("ready.wav").unwrap().status,
            TaskStatus::Queued
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "edited");
        assert!(
            !queue
                .find_task("ready.wav")
                .unwrap()
                .script()
                .unwrap()
                .dirty()
        );
    }

    #[test]
    fn start_tasks_prevalidates_all_saves_before_writing_any() {
        let dir = crate::app::task::TaskTestDir::new();
        let settings = alignment_settings(&dir.0);
        let store = HotwordStore::default();
        let (tx, _rx) = std::sync::mpsc::channel();
        let (first, first_path) = script_task(&dir.0, "first.wav", "first.txt", "original first");
        assert_eq!(first.script().unwrap().text(), "edited");
        let blocked_dir = dir.0.join("target-is-a-directory.txt");
        std::fs::create_dir_all(&blocked_dir).unwrap();
        let mut second = task("second.wav");
        second.page = crate::app::task::TaskPageKind::Script;
        let parsed = oneasr_core::transcript::read_transcript(&first_path).unwrap();
        let mut second_staged = crate::app::task::StagedTranscript::from_core_with_language(
            &parsed,
            Some(blocked_dir),
            "zh",
        );
        second_staged.set_text("edited second".into());
        second.transcript = Some(second_staged);
        let mut queue = QueueState::default();
        queue.tasks = vec![first, second];
        let mut runner = RunnerState::default();
        runner.running_id = Some("active".into());
        let fx = runner.start_tasks(
            &mut queue,
            &["first.wav".into(), "second.wav".into()],
            &settings,
            &store,
            &tx,
        );
        let notice = fx.notice.expect("第二份保存预校验失败必须挡住整批");
        assert_eq!(notice.kind, NoticeKind::Error);
        assert_eq!(
            std::fs::read_to_string(&first_path).unwrap(),
            "original first",
            "预校验失败时第一份也不能先写下去"
        );
        assert!(
            queue
                .find_task("first.wav")
                .unwrap()
                .script()
                .unwrap()
                .dirty()
        );
        assert_eq!(
            queue.find_task("first.wav").unwrap().status,
            TaskStatus::Pending
        );
        assert_eq!(
            queue.find_task("second.wav").unwrap().status,
            TaskStatus::Pending
        );
    }
}

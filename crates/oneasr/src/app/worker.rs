use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use oneasr_core::asr::{
    AsrError, CancelToken, ProcessExportOptions, StageClock, StageUpdate, TaskTiming,
    TranscriptInput,
};
use oneasr_core::engine::EngineProvider;
use oneasr_core::engine::local::{LocalEngineProvider, ResidentFingerprint, ResidentProvider};
use oneasr_core::settings::Settings;
use oneasr_core::task::{TaskKind, WorkStore};

use crate::app::Msg;
use crate::app::task::Task;

/// 队列空多久把显存还回去。以前由界面侧计时，现在归 worker 自己管：
/// 计时器和「有没有任务」在同一根线程上，天然没有「第 60 秒刚好撞上新任务」的竞态。
pub const RESIDENT_IDLE: Duration = Duration::from_secs(60);

#[derive(Debug, Clone)]
pub enum JobKind {
    Transcribe {
        input: PathBuf,
    },
    Align {
        audio: PathBuf,
        text: String,
        text_path: Option<PathBuf>,
    },
}

#[derive(Debug, Clone)]
pub struct JobSpec {
    pub job_id: u64,
    pub settings: Settings,
    pub kind: JobKind,
    pub cancel: CancelToken,
}

impl JobSpec {
    pub fn from_task(job_id: u64, task: &Task, settings: &Settings, cancel: CancelToken) -> Self {
        // 只认用户挂上去的文稿：`view_script()` 会回落到上一趟的成品，
        // 拿它当输入就会把「再跑一次」变成「拿自己的字幕去打轴」。
        let kind = match task.script() {
            Some(script) => JobKind::Align {
                audio: task.path.clone(),
                text: script.text().to_owned(),
                text_path: script.path.clone(),
            },
            None => JobKind::Transcribe {
                input: task.path.clone(),
            },
        };
        Self {
            job_id,
            settings: settings.clone(),
            kind,
            cancel,
        }
    }

    fn source(&self) -> &Path {
        match &self.kind {
            JobKind::Transcribe { input } => input,
            JobKind::Align { audio, .. } => audio,
        }
    }

    fn task_kind(&self) -> TaskKind {
        match self.kind {
            JobKind::Transcribe { .. } => TaskKind::Transcribe,
            JobKind::Align { .. } => TaskKind::Transcript,
        }
    }
}

#[derive(Debug, Clone)]
pub enum RunEvent {
    Stage {
        /// 与界面语言无关的阶段键，来自 `AsrStage::key()`；进度条按它算权重。
        stage: &'static str,
        label: String,
        chunk: Option<(usize, usize)>,
    },
    Timing {
        label: String,
        ms: u64,
    },
    Total {
        ms: u64,
    },
    Done {
        output: Option<PathBuf>,
        /// 内部时间轴缓存：历史会把它收进历史目录，用户输出目录不写。
        timeline: Option<PathBuf>,
    },
    Failed {
        message: String,
        cancelled: bool,
    },
    /// 不影响任务成败的一条状态提示（例如显卡出错后改用 CPU 重跑）。
    Notice {
        text: String,
    },
}

#[derive(Debug, Clone)]
pub enum WorkerMsg {
    Job {
        job_id: u64,
        event: RunEvent,
    },
    Resident {
        asr: bool,
        aligner: bool,
    },
    /// 引擎线程没了。以前是 `ServeExited`，现在只有线程意外死掉才会来。
    Exited,
}

pub fn stage_text(label: &str, chunk: Option<(usize, usize)>) -> String {
    match chunk {
        Some((current, total)) if total > 1 => format!("{label} {current}/{total}"),
        _ => label.to_owned(),
    }
}

enum WorkerCmd {
    Run(Box<JobSpec>),
    Release,
    SyncSettings(Box<Settings>),
    Shutdown,
}

/// 引擎执行器。
///
/// 故意不要求 `Send`：`ResidentProvider` 是 `Rc` + `RefCell`，它从创建到释放
/// 全程只活在 `oneasr-worker` 那根线程的栈里，永远不跨线程。
pub(crate) trait JobExecutor {
    fn run_job(&mut self, job: JobSpec, emit: &mut (dyn FnMut(RunEvent) + Send));
    fn release(&mut self);
    fn sync_settings(&mut self, settings: &Settings);
    fn is_resident(&self) -> bool;
}

struct CoreExecutor {
    tx: Sender<Msg>,
    /// 「常驻模型」开启时的 provider：模型留在显存里跨任务复用，并上报驻留状态。
    resident: Option<(ResidentFingerprint, Rc<ResidentProvider>)>,
    /// 「常驻模型」关闭时的 provider：不持有模型，装载的引擎在各自阶段结束时就释放。
    transient: Option<(ResidentFingerprint, Rc<LocalEngineProvider>)>,
}

impl CoreExecutor {
    fn new(tx: Sender<Msg>) -> Self {
        Self {
            tx,
            resident: None,
            transient: None,
        }
    }

    fn provider_for(&mut self, settings: &Settings) -> Result<Rc<dyn EngineProvider>, String> {
        let fingerprint = ResidentFingerprint::of(settings);
        if settings.resident_models {
            if let Some((current, provider)) = &self.resident
                && *current == fingerprint
                && self.transient.is_none()
            {
                return Ok(provider.clone());
            }
            self.release();
            let provider =
                Rc::new(ResidentProvider::new(settings).map_err(|e| e.message().to_string())?);
            let tx = self.tx.clone();
            provider.set_on_change(Rc::new(move |asr, aligner| {
                let _ = tx.send(Msg::Worker(WorkerMsg::Resident { asr, aligner }));
            }));
            self.resident = Some((fingerprint, provider.clone()));
            Ok(provider)
        } else {
            if let Some((current, provider)) = &self.transient
                && *current == fingerprint
                && self.resident.is_none()
            {
                return Ok(provider.clone());
            }
            self.release();
            let provider = Rc::new(
                LocalEngineProvider::from_settings(settings)
                    .map_err(|e| e.message().to_string())?,
            );
            self.transient = Some((fingerprint, provider.clone()));
            Ok(provider)
        }
    }
}

impl JobExecutor for CoreExecutor {
    fn run_job(&mut self, job: JobSpec, emit: &mut (dyn FnMut(RunEvent) + Send)) {
        let data_root = match oneasr_core::paths::data_root() {
            Ok(root) => root.path.clone(),
            Err(e) => {
                emit(RunEvent::Failed {
                    message: e.message().to_string(),
                    cancelled: false,
                });
                return;
            }
        };
        // 用户勾了 JSON 才在输出目录写 timeline；内部缓存始终写一份给历史用。
        let timeline_cache = data_root
            .join("tasks")
            .join(".timeline")
            .join(format!("{}.json", job.job_id));
        let export = ProcessExportOptions {
            words_json: None,
            timeline_json: false,
            timeline_cache: Some(timeline_cache.clone()),
        };
        let source = job.source().to_path_buf();
        let media_name = file_name(&source);
        let settings = &job.settings;
        let mut clock = StageClock::new();
        // 上一趟的 trace 尾巴不能漏进这一份任务日志。
        let _ = oneasr_core::take_trace();
        let mut journal = begin_task_journal(&job);
        let result = run_with_cpu_fallback(settings, emit, |settings, emit| {
            let provider = self
                .provider_for(settings)
                .map_err(oneasr_core::AsrError::Other)?;
            let mut last: Option<(oneasr_core::AsrStage, Option<(usize, usize)>)> = None;
            let mut sink = |update: StageUpdate| {
                clock.note(&update);
                let mark = update.chunk;
                let changed = match last {
                    Some((stage, previous)) => {
                        stage != update.stage || (mark.is_some() && mark != previous)
                    }
                    None => true,
                };
                if changed {
                    last = Some((update.stage, mark));
                    emit(RunEvent::Stage {
                        stage: update.stage.key(),
                        label: update.stage.label(oneasr_core::i18n::ui_lang()).to_owned(),
                        chunk: mark,
                    });
                }
            };

            match &job.kind {
                JobKind::Transcribe { input } => {
                    oneasr_core::asr::process_media_file_with_provider_cancel(
                        input,
                        &media_name,
                        settings,
                        &data_root,
                        &*provider,
                        &mut sink,
                        export.clone(),
                        &job.cancel,
                    )
                }
                JobKind::Align {
                    audio,
                    text,
                    text_path,
                } => {
                    let transcript = TranscriptInput {
                        text: text.clone(),
                        path: text_path.clone(),
                    };
                    oneasr_core::asr::process_media_file_with_transcript_cancel(
                        audio,
                        &media_name,
                        &transcript,
                        settings,
                        &data_root,
                        &*provider,
                        &mut sink,
                        export.clone(),
                        &job.cancel,
                    )
                }
            }
        });
        // 管线自己的记录（分块计划、每块 span）：发布版 GUI 没有 stderr，
        // 「完成了但内容缺失」时这是唯一能看的现场。
        record_pipeline_trace(&mut journal);

        let work = WorkStore::inspect(&data_root, &source, job.task_kind(), settings);
        let timing = work
            .as_ref()
            .map(oneasr_core::accumulated_timing)
            .unwrap_or_else(|| clock.finish());

        match result {
            Ok(primary) => {
                if let Some(w) = work.as_ref() {
                    w.finish();
                }
                for event in timing_events(&timing) {
                    emit(event);
                }
                if let Some(journal) = journal.take() {
                    journal.complete();
                }
                emit(RunEvent::Done {
                    output: Some(primary),
                    timeline: Some(timeline_cache),
                });
            }
            Err(e) => {
                if let Some(w) = work.as_ref()
                    && w.progress().is_none()
                {
                    w.finish();
                }
                for event in timing_events(&timing) {
                    emit(event);
                }
                if let Some(journal) = journal.take()
                    && let Err(error) =
                        journal.promote_failure(&failure_summary(job.job_id, &e, &timing))
                {
                    crate::crashlog::log_warn(format!("task journal promotion failed: {error}"));
                }
                emit(RunEvent::Failed {
                    message: e.to_string(),
                    cancelled: matches!(e, AsrError::Cancelled),
                });
            }
        }

        if !job.settings.resident_models {
            self.release();
        }
    }

    fn release(&mut self) {
        if let Some((_, provider)) = self.resident.take() {
            provider.release();
            drop(provider);
            let _ = self.tx.send(Msg::Worker(WorkerMsg::Resident {
                asr: false,
                aligner: false,
            }));
        }
        self.transient = None;
    }

    fn sync_settings(&mut self, settings: &Settings) {
        let fingerprint = ResidentFingerprint::of(settings);
        let stale = match (&self.resident, &self.transient) {
            (Some((current, _)), None) => !settings.resident_models || *current != fingerprint,
            (None, Some((current, _))) => settings.resident_models || *current != fingerprint,
            (None, None) => false,
            // 两个缓存不该同时存在；出现就重建，回到单一状态。
            _ => true,
        };
        if stale {
            self.release();
        }
    }

    fn is_resident(&self) -> bool {
        self.resident
            .as_ref()
            .map(|(_, provider)| {
                let (asr, aligner) = provider.resident();
                asr || aligner
            })
            .unwrap_or(false)
    }
}

/// 显卡出错（设备丢失或显存不足，返回错误或引擎线程 panic）时整趟改用 CPU 重跑一次。
///
/// 以前这条路只有 CLI 走：GUI 把 provider 自己传进来，于是绕开了 core 的重试，
/// GPU 真的掉设备时任务直接判失败——而 GUI 才是用户实际在用的那个前端。
/// 重跑之前必须说一声，否则用户只会看到任务忽然变慢一倍。
///
/// 只在 `backend = auto` 时才会真的重跑，判定在 `oneasr_core::retry_on_cpu` 里。
fn run_with_cpu_fallback<T>(
    settings: &Settings,
    emit: &mut (dyn FnMut(RunEvent) + Send),
    mut run: impl FnMut(&Settings, &mut (dyn FnMut(RunEvent) + Send)) -> Result<T, AsrError>,
) -> Result<T, AsrError> {
    let mut attempt = 0u32;
    oneasr_core::retry_on_cpu(settings, |settings| {
        attempt += 1;
        if attempt > 1 {
            emit(RunEvent::Notice {
                text: oneasr_core::i18n::gpu_failed_retry_cpu(),
            });
        }
        run(settings, &mut *emit)
    })
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// 任务日志的短上下文：出了事先看这几行（来源文件、模型、后端）。
///
/// 不放媒体目录与模型目录：这份日志会被用户贴进公开 issue。
fn begin_task_journal(job: &JobSpec) -> Option<crate::crashlog::TaskJournal> {
    let settings = &job.settings;
    let kind = match job.kind {
        JobKind::Transcribe { .. } => "transcribe",
        JobKind::Align { .. } => "align",
    };
    let context = format!(
        "  file: {}\n  kind: {kind}\n  asr_model: {}\n  aligner: {}\n  backend: {}\n  language: {}\n  chunk_target: {}s",
        file_name(job.source()),
        settings.selected_asr_id().as_str(),
        settings.selected_aligner_id().as_str(),
        settings.backend,
        settings.language,
        settings.chunk_target_seconds_clamped(),
    );
    match crate::crashlog::TaskJournal::begin(&job.job_id.to_string(), &context) {
        Ok(journal) => Some(journal),
        Err(error) => {
            crate::crashlog::log_warn(format!(
                "task journal unavailable: {}\n  error: {error}",
                job.job_id
            ));
            None
        }
    }
}

/// 把管线自己记下的行写进任务日志。
fn record_pipeline_trace(journal: &mut Option<crate::crashlog::TaskJournal>) {
    let lines = oneasr_core::take_trace();
    if lines.is_empty() {
        return;
    }
    let Some(journal) = journal.as_mut() else {
        return;
    };
    let mut block = String::from("pipeline trace:");
    for line in lines {
        block.push_str("\n  ");
        block.push_str(&line);
    }
    if let Err(error) = journal.record(&block) {
        crate::crashlog::log_warn(format!("task journal write failed: {error}"));
    }
}

/// 失败时并入错误日志的摘要：阶段耗时加最后一条错误。
fn failure_summary(job_id: u64, error: &AsrError, timing: &TaskTiming) -> String {
    let stages = timing
        .stages
        .iter()
        .map(|stage| format!("{:?}={}ms", stage.stage, stage.elapsed_ms))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "task failed: {job_id}\n  total_ms: {}\n  stages: {}\n  error: {error}",
        timing.total_ms,
        if stages.is_empty() {
            "<no stage reported>"
        } else {
            stages.as_str()
        }
    )
}

fn timing_events(timing: &TaskTiming) -> Vec<RunEvent> {
    let mut events: Vec<RunEvent> = timing
        .stages
        .iter()
        .map(|s| RunEvent::Timing {
            label: s.stage.label(oneasr_core::i18n::ui_lang()).to_owned(),
            ms: s.elapsed_ms,
        })
        .collect();
    events.push(RunEvent::Total {
        ms: timing.total_ms,
    });
    events
}

/// macOS 上常驻线程要自己兜 autorelease pool：Metal 每帧产生的对象只有池子弹栈才回收，
/// 短命 CLI 进程无所谓，常驻 GUI 里连跑几十个文件会静默涨到 OOM。CI 查不出来。
#[cfg(target_os = "macos")]
fn with_autorelease_pool<R>(f: impl FnOnce() -> R) -> R {
    unsafe extern "C" {
        fn objc_autoreleasePoolPush() -> *mut std::ffi::c_void;
        fn objc_autoreleasePoolPop(pool: *mut std::ffi::c_void);
    }

    struct Pool(*mut std::ffi::c_void);

    impl Drop for Pool {
        fn drop(&mut self) {
            unsafe { objc_autoreleasePoolPop(self.0) };
        }
    }

    let _pool = Pool(unsafe { objc_autoreleasePoolPush() });
    f()
}

#[cfg(not(target_os = "macos"))]
fn with_autorelease_pool<R>(f: impl FnOnce() -> R) -> R {
    f()
}

pub struct WorkerHandle {
    cmd_tx: Option<Sender<WorkerCmd>>,
    join: Option<JoinHandle<()>>,
}

impl WorkerHandle {
    pub fn spawn(tx: Sender<Msg>) -> std::io::Result<Self> {
        let executor_tx = tx.clone();
        Self::spawn_with(tx, RESIDENT_IDLE, move || CoreExecutor::new(executor_tx))
    }

    fn spawn_with<E, F>(tx: Sender<Msg>, idle: Duration, make: F) -> std::io::Result<Self>
    where
        E: JobExecutor + 'static,
        F: FnOnce() -> E + Send + 'static,
    {
        let (cmd_tx, cmd_rx) = mpsc::channel::<WorkerCmd>();
        let join = thread::Builder::new()
            .name("oneasr-worker".into())
            .spawn(move || {
                // 先建哨兵：`make()` 自己 panic 时也得告诉界面，否则队列会永远停在「进行中」。
                let _guard = ExitGuard(tx.clone());
                let mut executor = make();
                worker_loop(&cmd_rx, &tx, idle, &mut executor);
            })?;
        Ok(Self {
            cmd_tx: Some(cmd_tx),
            join: Some(join),
        })
    }

    pub fn run(&self, job: JobSpec) {
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(WorkerCmd::Run(Box::new(job)));
        }
    }

    pub fn release(&self) {
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(WorkerCmd::Release);
        }
    }

    pub fn sync_settings(&self, settings: &Settings) {
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(WorkerCmd::SyncSettings(Box::new(settings.clone())));
        }
    }

    pub fn shutdown(mut self, timeout: Duration) {
        if let Some(tx) = self.cmd_tx.take() {
            let _ = tx.send(WorkerCmd::Shutdown);
        }
        if let Some(handle) = self.join.take() {
            let deadline = Instant::now() + timeout;
            while !handle.is_finished() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(15));
            }
            if handle.is_finished() {
                let _ = handle.join();
            }
        }
    }
}

/// 线程无论正常退出还是 panic 展开，都要告诉界面一声，否则界面会永远停在「进行中」。
struct ExitGuard(Sender<Msg>);

impl Drop for ExitGuard {
    fn drop(&mut self) {
        let _ = self.0.send(Msg::Worker(WorkerMsg::Exited));
    }
}

fn worker_loop(
    cmd_rx: &mpsc::Receiver<WorkerCmd>,
    gui_tx: &Sender<Msg>,
    idle: Duration,
    executor: &mut dyn JobExecutor,
) {
    loop {
        let cmd = if executor.is_resident() {
            match cmd_rx.recv_timeout(idle) {
                Ok(cmd) => cmd,
                Err(RecvTimeoutError::Timeout) => {
                    with_autorelease_pool(|| executor.release());
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match cmd_rx.recv() {
                Ok(cmd) => cmd,
                Err(_) => break,
            }
        };

        match cmd {
            WorkerCmd::Run(job) => {
                let job = *job;
                let job_id = job.job_id;
                let tx = gui_tx.clone();
                let mut terminal = false;
                let outcome = catch_unwind(AssertUnwindSafe(|| {
                    let mut emit = |event: RunEvent| {
                        if matches!(event, RunEvent::Done { .. } | RunEvent::Failed { .. }) {
                            terminal = true;
                        }
                        let _ = tx.send(Msg::Worker(WorkerMsg::Job { job_id, event }));
                    };
                    with_autorelease_pool(|| executor.run_job(job, &mut emit));
                }));
                if let Err(payload) = outcome {
                    if !terminal {
                        let message = oneasr_core::engine::panic_message(&*payload);
                        let _ = gui_tx.send(Msg::Worker(WorkerMsg::Job {
                            job_id,
                            event: RunEvent::Failed {
                                message,
                                cancelled: false,
                            },
                        }));
                    }
                    with_autorelease_pool(|| executor.release());
                }
            }
            WorkerCmd::Release => with_autorelease_pool(|| executor.release()),
            WorkerCmd::SyncSettings(settings) => {
                with_autorelease_pool(|| executor.sync_settings(&settings))
            }
            WorkerCmd::Shutdown => {
                with_autorelease_pool(|| executor.release());
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::mpsc::{self, Sender};
    use std::time::{Duration, Instant};

    use oneasr_core::asr::CancelToken;
    use oneasr_core::settings::Settings;

    use super::{
        CoreExecutor, JobExecutor, JobKind, JobSpec, RunEvent, WorkerHandle, WorkerMsg,
        run_with_cpu_fallback,
    };
    use crate::app::Msg;
    use crate::app::task::Task;

    struct FakeExecutor {
        released: Arc<AtomicUsize>,
        resident: Arc<AtomicBool>,
        work: Duration,
        panic_first: bool,
        jobs: RefCell<Vec<JobKind>>,
    }

    impl JobExecutor for FakeExecutor {
        fn run_job(&mut self, job: JobSpec, emit: &mut (dyn FnMut(RunEvent) + Send)) {
            self.jobs.borrow_mut().push(job.kind.clone());
            let deadline = Instant::now() + self.work;
            while Instant::now() < deadline {
                if job.cancel.is_cancelled() {
                    emit(RunEvent::Failed {
                        message: "cancelled".into(),
                        cancelled: true,
                    });
                    return;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            if self.panic_first {
                self.panic_first = false;
                panic!("boom");
            }
            self.resident.store(true, Ordering::SeqCst);
            emit(RunEvent::Done {
                output: None,
                timeline: None,
            });
        }

        fn release(&mut self) {
            self.released.fetch_add(1, Ordering::SeqCst);
            self.resident.store(false, Ordering::SeqCst);
        }

        fn sync_settings(&mut self, _settings: &Settings) {}

        fn is_resident(&self) -> bool {
            self.resident.load(Ordering::SeqCst)
        }
    }

    fn executor(
        released: Arc<AtomicUsize>,
        resident: Arc<AtomicBool>,
        work_ms: u64,
    ) -> FakeExecutor {
        FakeExecutor {
            released,
            resident,
            work: Duration::from_millis(work_ms),
            panic_first: false,
            jobs: RefCell::new(Vec::new()),
        }
    }

    fn handle(tx: Sender<Msg>, idle_ms: u64, exec: FakeExecutor) -> WorkerHandle {
        WorkerHandle::spawn_with(tx, Duration::from_millis(idle_ms), move || exec).expect("spawn")
    }

    fn job(id: u64) -> JobSpec {
        JobSpec {
            job_id: id,
            settings: Settings::default(),
            kind: JobKind::Transcribe {
                input: std::path::PathBuf::from("a.wav"),
            },
            cancel: CancelToken::new(),
        }
    }

    fn terminal(rx: &mpsc::Receiver<Msg>) -> Option<(u64, bool)> {
        while let Ok(msg) = rx.recv_timeout(Duration::from_secs(5)) {
            let Msg::Worker(WorkerMsg::Job { job_id, event }) = msg else {
                continue;
            };
            match event {
                RunEvent::Done { .. } => return Some((job_id, false)),
                RunEvent::Failed { cancelled, .. } => return Some((job_id, cancelled)),
                RunEvent::Stage { .. } | RunEvent::Timing { .. } | RunEvent::Total { .. } => {}
                RunEvent::Notice { .. } => {}
            }
        }
        None
    }

    #[test]
    fn an_auto_backend_reruns_on_cpu_with_a_notice() {
        let settings = Settings {
            backend: "auto".into(),
            ..Settings::default()
        };
        let mut events: Vec<RunEvent> = Vec::new();
        let mut emit = |event: RunEvent| events.push(event);
        let mut backends: Vec<String> = Vec::new();
        let outcome = run_with_cpu_fallback(&settings, &mut emit, |attempted, _emit| {
            backends.push(attempted.backend.clone());
            if backends.len() == 1 {
                return Err(oneasr_core::AsrError::Other("Parent device is lost".into()));
            }
            Ok(())
        });
        drop(emit);

        assert!(outcome.is_ok(), "{outcome:?}");
        assert_eq!(
            backends,
            ["auto".to_string(), "cpu".to_string()],
            "丢设备要整趟改用 CPU 重跑"
        );
        assert!(
            matches!(events.as_slice(), [RunEvent::Notice { .. }]),
            "重跑前要给用户一条提示，实际事件：{events:?}"
        );
    }

    #[test]
    fn an_ordinary_failure_is_not_retried_and_says_nothing() {
        let settings = Settings {
            backend: "gpu".into(),
            ..Settings::default()
        };
        let mut events: Vec<RunEvent> = Vec::new();
        let mut emit = |event: RunEvent| events.push(event);
        let mut calls = 0usize;
        let outcome: Result<(), _> = run_with_cpu_fallback(&settings, &mut emit, |_, _| {
            calls += 1;
            Err(oneasr_core::AsrError::Other("model file missing".into()))
        });
        drop(emit);

        assert!(outcome.is_err());
        assert_eq!(calls, 1, "普通失败不该重跑");
        assert!(events.is_empty(), "不该报「改用 CPU」，实际：{events:?}");
    }

    #[test]
    fn an_explicit_gpu_backend_is_not_rerun_on_cpu() {
        // 显式选了 GPU 就是要 GPU。悄悄改成 CPU 会把一次明确的配置失败
        // 变成一条跑了半小时才发现的慢任务。
        let settings = Settings {
            backend: "gpu".into(),
            ..Settings::default()
        };
        let mut events: Vec<RunEvent> = Vec::new();
        let mut emit = |event: RunEvent| events.push(event);
        let mut calls = 0usize;
        let outcome: Result<(), _> = run_with_cpu_fallback(&settings, &mut emit, |_, _| {
            calls += 1;
            Err(oneasr_core::AsrError::Other("Parent device is lost".into()))
        });
        drop(emit);

        assert!(outcome.is_err(), "显式 GPU 要如实报错");
        assert_eq!(calls, 1, "显式 GPU 不该重跑");
        assert!(events.is_empty(), "也不该报「改用 CPU」，实际：{events:?}");
    }

    /// 关掉「常驻模型」时，执行器不能留下会跨任务复用的 provider：
    /// 否则任务中途装载的引擎会被当成就绪状态上报，底栏出现并不存在的「驻留」。
    #[test]
    fn resident_switch_off_keeps_no_cached_provider() {
        let (tx, _rx) = mpsc::channel();
        let mut exec = CoreExecutor::new(tx);
        let settings = Settings {
            backend: "cpu".into(),
            resident_models: false,
            ..Settings::default()
        };

        let _provider = exec.provider_for(&settings).expect("build provider");
        assert!(
            exec.resident.is_none(),
            "常驻关闭时不该建常驻缓存，实际仍留有 ResidentProvider"
        );
        assert!(
            exec.transient.is_some(),
            "常驻关闭时应使用不缓存的 provider"
        );
        assert!(!exec.is_resident(), "常驻关闭时任何时刻都不算驻留");

        exec.release();
        assert!(!exec.is_resident());
        assert!(exec.transient.is_none(), "释放后不留缓存");
    }

    #[test]
    fn idle_timeout_releases_models_only_after_the_job_returns() {
        let (tx, rx) = mpsc::channel();
        let released = Arc::new(AtomicUsize::new(0));
        let resident = Arc::new(AtomicBool::new(false));
        let worker = handle(tx, 400, executor(released.clone(), resident, 120));

        worker.run(job(1));
        let first = terminal(&rx).expect("done");
        assert_eq!(first.0, 1);
        assert_eq!(
            released.load(Ordering::SeqCst),
            0,
            "任务刚结束、还没到空闲时限，不许释放"
        );

        std::thread::sleep(Duration::from_millis(700));
        assert!(
            released.load(Ordering::SeqCst) >= 1,
            "空闲超过时限必须把显存还回去，实际 {}",
            released.load(Ordering::SeqCst)
        );
        worker.shutdown(Duration::from_secs(2));
    }

    #[test]
    fn cancel_stops_the_job_without_blocking_the_caller() {
        let (tx, rx) = mpsc::channel();
        let released = Arc::new(AtomicUsize::new(0));
        let resident = Arc::new(AtomicBool::new(false));
        let worker = handle(tx, 5_000, executor(released, resident, 10_000));

        let started = Instant::now();
        let spec = job(7);
        let cancel = spec.cancel.clone();
        worker.run(spec.clone());
        cancel.cancel();
        assert!(
            started.elapsed() < Duration::from_millis(200),
            "点取消不许阻塞界面线程"
        );

        let (id, cancelled) = terminal(&rx).expect("cancelled");
        assert_eq!(id, 7);
        assert!(cancelled, "取消要回 cancelled=true，别当成失败");
        worker.shutdown(Duration::from_secs(2));
    }

    #[test]
    fn a_panicking_job_does_not_kill_the_worker() {
        let (tx, rx) = mpsc::channel();
        let released = Arc::new(AtomicUsize::new(0));
        let resident = Arc::new(AtomicBool::new(false));
        let mut exec = executor(released, resident, 1);
        exec.panic_first = true;
        let worker = handle(tx, 5_000, exec);

        worker.run(job(1));
        let (id, cancelled) = terminal(&rx).expect("failed");
        assert_eq!(id, 1);
        assert!(!cancelled);

        worker.run(job(2));
        let (id, _) = terminal(&rx).expect("second job runs");
        assert_eq!(id, 2, "第一条任务 panic 之后第二根还得能跑");
        worker.shutdown(Duration::from_secs(2));
    }

    #[test]
    fn stage_text_reports_chunk_only_when_it_has_more_than_one() {
        assert_eq!(super::stage_text("x", None), "x");
        assert_eq!(super::stage_text("x", Some((1, 1))), "x");
        assert_eq!(super::stage_text("x", Some((2, 3))), "x 2/3");
    }

    #[test]
    fn a_finished_row_is_transcribed_again_not_aligned() {
        use crate::app::task::TaskStatus;

        let mut done = Task::from_path(std::path::PathBuf::from("a.wav"), "zh");
        done.id = "a".into();
        done.status = TaskStatus::Done;
        done.output_file = Some(std::path::PathBuf::from("a.srt"));

        let spec = JobSpec::from_task(1, &done, &Settings::default(), CancelToken::new());
        assert!(
            matches!(spec.kind, JobKind::Transcribe { .. }),
            "跑完的行再点开始必须是重新转写：成品只是磁盘上的文件，不是文稿"
        );
    }

    #[test]
    fn a_panicking_factory_still_reports_the_worker_as_exited() {
        let (tx, rx) = mpsc::channel();
        let worker =
            WorkerHandle::spawn_with::<FakeExecutor, _>(tx, Duration::from_millis(50), || {
                panic!("engine ctor blew up")
            })
            .expect("spawn");

        let mut exited = false;
        for _ in 0..20 {
            match rx.recv_timeout(Duration::from_millis(500)) {
                Ok(Msg::Worker(WorkerMsg::Exited)) => {
                    exited = true;
                    break;
                }
                Ok(_) => continue,
                Err(_) => break,
            }
        }
        assert!(
            exited,
            "引擎线程构造失败也必须告诉界面，否则队列永远卡在「进行中」"
        );
        worker.shutdown(Duration::from_secs(1));
    }

    #[test]
    fn shutdown_while_a_job_runs_does_not_hang_the_ui() {
        let (tx, rx) = mpsc::channel();
        let released = Arc::new(AtomicUsize::new(0));
        let resident = Arc::new(AtomicBool::new(false));
        let worker = handle(tx, 5_000, executor(released, resident, 4_000));

        worker.run(job(1));
        std::thread::sleep(Duration::from_millis(80));
        let started = Instant::now();
        worker.shutdown(Duration::from_millis(200));
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "退出时不许等任务跑完，实际 {:?}",
            started.elapsed()
        );
        drop(rx);
    }

    #[test]
    fn job_spec_follows_the_presence_of_a_script() {
        let settings = Settings::default();
        let mut media = Task::from_path(std::path::PathBuf::from("a.wav"), "zh");
        media.id = "a".into();
        let spec = JobSpec::from_task(1, &media, &settings, CancelToken::new());
        assert!(matches!(spec.kind, JobKind::Transcribe { .. }));

        let mut with_script = Task::from_path(std::path::PathBuf::from("a.wav"), "zh");
        with_script.id = "b".into();
        with_script.transcript = Some(crate::app::task::StagedTranscript::from_core(
            &oneasr_core::transcript::Transcript {
                text: "第一行".into(),
                kind: oneasr_core::transcript::TranscriptKind::Plain,
                original: "第一行".into(),
                encoding: None,
            },
            Some(std::path::PathBuf::from("a.txt")),
        ));
        let spec = JobSpec::from_task(2, &with_script, &settings, CancelToken::new());
        match spec.kind {
            JobKind::Align {
                text, text_path, ..
            } => {
                assert_eq!(text, "第一行");
                assert_eq!(text_path, Some(std::path::PathBuf::from("a.txt")));
            }
            JobKind::Transcribe { .. } => panic!("挂了文稿应走打轴"),
        }
    }
}

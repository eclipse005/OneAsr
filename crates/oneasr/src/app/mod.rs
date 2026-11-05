//! 应用状态：队列、设置、当前屏幕。
//!
//! 这一层只有**数据与动作**，不认识任何视觉（颜色/间距/组件都在 `ui/`）。
//! 所有跨线程回来的结果都走一条 [`Msg`] 通道，由 [`OneAsrApp::start_pump`] 每 100ms
//! 排空一次——同一条通道后面接 ASR worker 的进度消息。

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};

use gpui_kit::*;
use oneasr_core::settings::Settings;

use crate::app::task::{Task, TaskStatus, accept_input_path};

pub mod runner;
pub mod task;

/// 状态栏一条消息的性质。颜色与图标都由它决定，界面层不再自己猜。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NoticeKind {
    /// 普通事实（加入了几个任务、已取消）。
    Info,
    /// 成功（转写完成、设置已保存）。
    Ok,
    /// 需要人处理但不阻断（模型未就绪、可以重试）。
    Warn,
    /// 失败（任务报错、进程异常退出）。
    Error,
}

#[derive(Debug, Clone)]
pub(crate) struct Notice {
    pub(crate) kind: NoticeKind,
    pub(crate) text: String,
}

impl Notice {
    pub(crate) fn info(text: impl Into<String>) -> Self {
        Self {
            kind: NoticeKind::Info,
            text: text.into(),
        }
    }
    pub(crate) fn ok(text: impl Into<String>) -> Self {
        Self {
            kind: NoticeKind::Ok,
            text: text.into(),
        }
    }
    pub(crate) fn warn(text: impl Into<String>) -> Self {
        Self {
            kind: NoticeKind::Warn,
            text: text.into(),
        }
    }
    pub(crate) fn error(text: impl Into<String>) -> Self {
        Self {
            kind: NoticeKind::Error,
            text: text.into(),
        }
    }
}

/// 后台线程回到 UI 的消息。
pub enum Msg {
    /// 用户选完文件（对话框在后台线程里跑）。
    Picked(Vec<PathBuf>),
    /// 时长探针回来了。
    Duration { id: String, secs: Option<f64> },
    /// 转写进程的事件。
    Run {
        id: String,
        event: crate::app::runner::RunEvent,
    },
}

pub(crate) struct OneAsrApp {
    pub(crate) focus: FocusHandle,
    pub(crate) screen: crate::ui::Screen,
    pub(crate) tasks: Vec<Task>,
    pub(crate) settings: Settings,
    /// 右栏跟随的行。
    pub(crate) selected: Option<String>,
    /// 文件对话框正在开着（防重复点）。
    pub(crate) picking: bool,
    /// 状态栏一句话（成功/失败的即时反馈）。
    pub(crate) notice: Option<Notice>,
    /// 正在跑的转写进程（同一时刻只有一个）。
    child: Option<std::process::Child>,
    /// 当前进度：百分比 + 阶段标签。
    pub(crate) progress: Option<(u32, String)>,
    /// 上一个 Done/Failed 之后是否已经推进过队列（防 Exited 重复推进）。
    advanced: bool,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
}

impl OneAsrApp {
    pub(crate) fn new(cx: &mut Context<Self>, initial: Vec<PathBuf>) -> Self {
        let settings = Settings::load();
        // 界面语言先于任何窗口内容生效。
        oneasr_core::i18n::set_ui_lang(settings.resolved_ui_language());
        let (tx, rx) = mpsc::channel();

        let mut app = Self {
            focus: cx.focus_handle(),
            screen: crate::ui::Screen::Queue,
            tasks: Vec::new(),
            settings,
            selected: None,
            picking: false,
            notice: None,
            child: None,
            progress: None,
            advanced: false,
            tx,
            rx,
        };
        // 启动即把能不能开跑的结论说出来：禁用按钮不该让人猜原因。
        if let Err(reason) = app.settings.can_start() {
            app.notice = Some(Notice::warn(reason));
        }
        app.start_pump(cx);
        if !initial.is_empty() {
            app.add_paths(initial, cx);
        }
        app
    }

    /// 每 100ms 排空一次后台消息。
    fn start_pump(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(100))
                    .await;
                let Ok(messages) = this.update(cx, |this, _| this.drain()) else {
                    break;
                };
                for msg in messages {
                    let _ = this.update(cx, |this, cx| this.apply(msg, cx));
                }
            }
        })
        .detach();
    }

    fn drain(&mut self) -> Vec<Msg> {
        let mut out = Vec::new();
        while let Ok(msg) = self.rx.try_recv() {
            out.push(msg);
        }
        out
    }

    fn apply(&mut self, msg: Msg, cx: &mut Context<Self>) {
        match msg {
            Msg::Picked(paths) => {
                self.picking = false;
                self.add_paths(paths, cx);
            }
            Msg::Run { id, event } => self.apply_run(id, event, cx),
            Msg::Duration { id, secs } => {
                if let Some(task) = self.tasks.iter_mut().find(|t| t.id == id) {
                    task.duration = match secs {
                        Some(s) => crate::app::task::DurationState::Known(s),
                        None => crate::app::task::DurationState::Unknown,
                    };
                }
                cx.notify();
            }
        }
    }

    /// 打开文件对话框（后台线程，rfd 会阻塞）。
    pub(crate) fn pick_files(&mut self, cx: &mut Context<Self>) {
        if self.picking {
            return;
        }
        self.picking = true;
        let tx = self.tx.clone();
        let exts = oneasr_core::media::supported_exts();
        let tx_task = cx.background_executor().spawn(async move {
            let picked = rfd::FileDialog::new()
                .add_filter("Audio / Video", &exts)
                .pick_files();
            let _ = tx.send(Msg::Picked(picked.unwrap_or_default()));
        });
        #[allow(clippy::let_underscore_future)]
        let _ = tx_task;
        cx.notify();
    }

    /// 把一批路径并进队列：媒体成行、文稿与同名媒体配对。
    pub(crate) fn add_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let mut added = 0usize;
        for path in paths {
            if !accept_input_path(&path) {
                continue;
            }
            if self.tasks.iter().any(|t| t.path == path) {
                continue;
            }
            let task = Task::from_path(
                path,
                self.settings.language.clone(),
                self.settings.vocal_separation,
            );
            let id = task.id.clone();
            let probe_path = task.path.clone();
            let tx = self.tx.clone();
            oneasr_core::probe_duration_async(probe_path, move |secs| {
                let _ = tx.send(Msg::Duration { id, secs });
            });
            self.tasks.push(task);
            added += 1;
        }
        if added > 0 {
            self.selected = self.tasks.last().map(|t| t.id.clone());
            self.notice = Some(Notice::info(format!("已加入 {added} 个任务")));
        }
        cx.notify();
    }

    pub(crate) fn remove_task(&mut self, id: &str, cx: &mut Context<Self>) {
        self.tasks.retain(|t| t.id != id);
        if self.selected.as_deref() == Some(id) {
            self.selected = self.tasks.first().map(|t| t.id.clone());
        }
        cx.notify();
    }

    pub(crate) fn clear_all(&mut self, cx: &mut Context<Self>) {
        self.tasks.clear();
        self.selected = None;
        cx.notify();
    }

    pub(crate) fn select(&mut self, id: &str, cx: &mut Context<Self>) {
        self.selected = Some(id.to_owned());
        cx.notify();
    }

    /// 队列副行用的一句话事实。
    pub(crate) fn queue_summary(&self) -> String {
        if self.tasks.is_empty() {
            return "还没有任务".into();
        }
        let pending = self
            .tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Pending)
            .count();
        let running = self
            .tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Processing)
            .count();
        let done = self
            .tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Done)
            .count();
        format!(
            "{} 个任务 · {} 待处理 · {} 进行中 · {} 完成",
            self.tasks.len(),
            pending,
            running,
            done
        )
    }
}

impl OneAsrApp {
    /// 全部开始：按入队顺序把待处理的行排上去（当前空闲就立刻起第一条）。
    pub(crate) fn start_all(&mut self, cx: &mut Context<Self>) {
        if let Some(reason) = self.start_blocker() {
            self.notice = Some(Notice::warn(reason));
            cx.notify();
            return;
        }
        let ids: Vec<String> = self
            .tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Pending)
            .map(|t| t.id.clone())
            .collect();
        if ids.is_empty() {
            self.notice = Some(Notice::info("没有待处理的任务"));
            cx.notify();
            return;
        }
        for id in ids {
            self.start_task(&id, cx);
        }
    }

    /// 改某一行的语言（每行独立，之后新任务仍用设置里的默认值）。
    pub(crate) fn set_language(&mut self, id: &str, lang: &str, cx: &mut Context<Self>) {
        if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
            t.language = lang.to_owned();
        }
        cx.notify();
    }

    /// 改某一行的人声分离开关。
    pub(crate) fn set_vocal_separation(&mut self, id: &str, on: bool, cx: &mut Context<Self>) {
        if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
            t.vocal_separation = on;
        }
        cx.notify();
    }

    /// 启动即跑第一条（--run）。
    pub(crate) fn run_first(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.tasks.first().map(|t| t.id.clone()) {
            self.start_task(&id, cx);
        }
    }

    /// 这一行现在能不能点"开始"——门禁只有 core 一处判据。
    pub(crate) fn start_blocker(&self) -> Option<String> {
        self.settings.can_start().err()
    }

    /// 开始一行：空闲就直接起进程，已经有任务在跑就排队。
    pub(crate) fn start_task(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(reason) = self.start_blocker() {
            self.notice = Some(Notice::warn(reason));
            cx.notify();
            return;
        }
        if self.child.is_some() {
            let seq = self
                .tasks
                .iter()
                .filter_map(|t| t.queue_seq)
                .max()
                .unwrap_or(0)
                + 1;
            if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
                t.status = TaskStatus::Queued;
                t.queue_seq = Some(seq);
            }
            cx.notify();
            return;
        }
        self.spawn_task(id, cx);
    }

    fn spawn_task(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(index) = self.tasks.iter().position(|t| t.id == id) else {
            return;
        };
        let task = self.tasks[index].clone();
        let app_root = oneasr_core::resolve_app_root_dir();
        let Some(cli) = crate::app::runner::cli_path(&app_root) else {
            self.notice = Some(Notice::error(
                "找不到 oneasr-cli（先 cargo build -p oneasr-core --bin oneasr-cli）",
            ));
            cx.notify();
            return;
        };
        match crate::app::runner::spawn(&cli, &self.settings, &task, &app_root, self.tx.clone()) {
            Ok(child) => {
                self.child = Some(child);
                self.advanced = false;
                self.progress = Some((0, "准备中".into()));
                self.tasks[index].status = TaskStatus::Processing;
                self.tasks[index].error = None;
                self.tasks[index].queue_seq = None;
                self.selected = Some(id.to_owned());
            }
            Err(err) => {
                self.tasks[index].status = TaskStatus::Error;
                self.tasks[index].error = Some(err.to_string());
                self.notice = Some(Notice::error(format!("启动失败：{err}")));
            }
        }
        cx.notify();
    }

    /// 停掉当前这一行：杀进程，行回到待处理。
    pub(crate) fn stop_task(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        // 停一行 = 停整轮：当前行与排队行都回到待处理（同一时刻只有一条在跑）。
        for t in &mut self.tasks {
            if t.id == id || t.status == TaskStatus::Queued {
                t.status = TaskStatus::Pending;
                t.queue_seq = None;
            }
        }
        self.progress = None;
        self.notice = Some(Notice::info("已取消"));
        self.advanced = true;
        cx.notify();
    }

    fn apply_run(
        &mut self,
        id: String,
        event: crate::app::runner::RunEvent,
        cx: &mut Context<Self>,
    ) {
        use crate::app::runner::RunEvent;
        match event {
            RunEvent::Stage { pct, label } => {
                self.progress = Some((pct, label));
            }
            RunEvent::Done { output } => {
                if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
                    t.status = TaskStatus::Done;
                    t.output_file = output;
                }
                self.notice = Some(Notice::ok("完成"));
                self.finish_child(cx);
            }
            RunEvent::Failed { message } => {
                if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
                    t.status = TaskStatus::Error;
                    t.error = Some(message.clone());
                }
                self.notice = Some(Notice::error(message));
                self.finish_child(cx);
            }
            RunEvent::Exited => {
                // 没有 done / error 就退出 = 进程异常结束。
                if let Some(t) = self
                    .tasks
                    .iter_mut()
                    .find(|t| t.id == id && t.status == TaskStatus::Processing)
                {
                    t.status = TaskStatus::Error;
                    t.error = Some("转写进程意外退出".into());
                    self.notice = Some(Notice::error("转写进程意外退出"));
                }
                self.finish_child(cx);
            }
        }
        cx.notify();
    }

    /// 收尾：清进程、清进度，然后启动队列里的下一个。
    fn finish_child(&mut self, cx: &mut Context<Self>) {
        if let Some(mut child) = self.child.take() {
            let _ = child.wait();
        }
        self.progress = None;
        let next = self
            .tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Queued)
            .min_by_key(|t| t.queue_seq.unwrap_or(u64::MAX))
            .map(|t| t.id.clone());
        if let Some(next) = next {
            self.spawn_task(&next, cx);
        }
    }
}

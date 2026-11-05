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

pub mod task;

/// 后台线程回到 UI 的消息。
pub enum Msg {
    /// 用户选完文件（对话框在后台线程里跑）。
    Picked(Vec<PathBuf>),
    /// 时长探针回来了。
    Duration { id: String, secs: Option<f64> },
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
    pub(crate) notice: Option<String>,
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
            tx,
            rx,
        };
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
            self.notice = Some(format!("已加入 {added} 个任务"));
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

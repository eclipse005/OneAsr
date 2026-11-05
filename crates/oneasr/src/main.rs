//! OneAsr — 纯 Rust 桌面壳（GPUI Kit）。
//!
//! 本文件只做进程启动：运行时上限、崩溃日志、系统信息、开窗。窗口状态与渲染在 [`ui`]。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// 崩溃日志的完整入口（任务日志、字体诊断）随队列与设置一起接入。
#[allow(dead_code)]
mod crashlog;
mod design;
// 内存/显存探针只在崩溃日志的会话上下文里用；切片 2 起随任务日志一起接。
#[allow(dead_code)]
mod sysinfo;
mod ui;

use gpui_kit::*;

use crate::design::tokens::size as sz;
use crate::ui::OneAsrApp;

fn main() {
    // 先把 rayon 的线程数压下来，模型加载时给 UI 线程留一个核。
    oneasr_core::init_runtime();
    crashlog::install_panic_hook();
    crashlog::log_session_start();
    crashlog::set_session_context("system", sysinfo::system_report());
    crashlog::recover_interrupted_task_journals();

    application().run(|cx: &mut App| {
        gpui_kit::init(cx);

        let bounds = Bounds::centered(None, size(px(sz::WINDOW_W), px(sz::WINDOW_H)), cx);

        // Linux 用客户端装饰：自绘标题栏就是真正的顶条。
        #[cfg(target_os = "linux")]
        let window_decorations = Some(WindowDecorations::Client);
        #[cfg(not(target_os = "linux"))]
        let window_decorations = None;

        // 让 Wayland / X11 的窗口管理器能用 oneasr.desktop 匹配应用图标。
        #[cfg(target_os = "linux")]
        let app_id = Some("oneasr".to_owned());
        #[cfg(not(target_os = "linux"))]
        let app_id = None;

        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("OneAsr".into()),
                appears_transparent: true,
                ..Default::default()
            }),
            window_decorations,
            app_id,
            show: true,
            focus: true,
            window_min_size: Some(size(px(sz::WINDOW_MIN_W), px(sz::WINDOW_MIN_H))),
            ..Default::default()
        };

        gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| {
                let app = OneAsrApp::new(cx);
                app.focus.focus(window, cx);
                app
            })
        })
        .expect("open window");

        cx.activate(true);
    });
}

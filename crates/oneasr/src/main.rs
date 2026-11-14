//! OneAsr — 纯 Rust 桌面壳（GPUI Kit）。
//!
//! 本文件只做进程启动：运行时上限、崩溃日志、系统信息、开窗。窗口状态与渲染在 [`ui`]。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// 崩溃日志的完整入口（任务日志、字体诊断）随队列与设置一起接入。
mod app;
#[allow(dead_code)]
mod crashlog;
mod design;
mod history;
mod i18n;
mod sfx;
mod shell;
mod tray;
// 内存/显存探针只在崩溃日志的会话上下文里用；切片 2 起随任务日志一起接。
#[allow(dead_code)]
mod sysinfo;
mod ui;

use gpui_kit::component::TitleBar;
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::design::tokens::size as sz;

actions!(
    oneasr,
    [
        DismissOverlays,
        SelectPrevRow,
        SelectNextRow,
        StartSelectedRow,
        DeleteSelectedRow,
        AddMedia,
        StartAllRows,
        SaveDirty,
        UndoLast,
    ]
);

fn main() {
    // 先把 rayon 的线程数压下来，模型加载时给 UI 线程留一个核。
    oneasr_core::init_runtime();
    crashlog::install_panic_hook();
    crashlog::log_session_start();
    crashlog::set_session_context("system", sysinfo::system_report());
    crashlog::recover_interrupted_task_journals();

    // 原版组件的图标（含标题栏的窗口按钮）来自 gpui-kit 内置的 SVG 资源集。
    application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(|cx: &mut App| {
            gpui_kit::init(cx);
            cx.bind_keys([
                KeyBinding::new("up", SelectPrevRow, Some("Queue")),
                KeyBinding::new("down", SelectNextRow, Some("Queue")),
                KeyBinding::new("enter", StartSelectedRow, Some("Queue")),
                KeyBinding::new("delete", DeleteSelectedRow, Some("Queue")),
                KeyBinding::new("ctrl-o", AddMedia, Some("Queue")),
                KeyBinding::new("ctrl-shift-a", StartAllRows, Some("Queue")),
                // 保存全部未保存：设置/热词/文稿三个屏都吃这一条。
                KeyBinding::new("ctrl-s", SaveDirty, None),
                // 队列的破坏性动作（清空/删行/移文稿）都能反悔；输入框里的 Ctrl+Z 归组件。
                KeyBinding::new("ctrl-z", UndoLast, None),
            ]);
            ui::init(cx);

            // --run：带文件启动时立即开跑第一条（"打开方式"与真机验证都走它）。
            let mut background = false;
            let mut auto_run = false;
            let mut screen: Option<ui::Screen> = None;
            let mut take_screen = false;
            let mut initial: Vec<std::path::PathBuf> = Vec::new();
            for arg in std::env::args_os().skip(1) {
                // --background：不激活窗口（后台点验 / 自动化用）。
                if arg == "--background" {
                    background = true;
                    continue;
                }
                if arg == "--run" {
                    auto_run = true;
                    continue;
                }
                // --screen <name>：启动直接落到某一屏（截图 / 排查用）。
                if arg == "--screen" {
                    take_screen = true;
                    continue;
                }
                if take_screen {
                    screen = Some(match arg.to_string_lossy().as_ref() {
                        "transcript" => ui::Screen::Transcript,
                        "hotwords" => ui::Screen::Hotwords,
                        "stats" => ui::Screen::Stats,
                        "history" => ui::Screen::History,
                        "settings" => ui::Screen::Settings,
                        "guide" => ui::Screen::Guide,
                        _ => ui::Screen::Queue,
                    });
                    take_screen = false;
                    continue;
                }
                let path = std::path::PathBuf::from(&arg);
                if path.exists() {
                    initial.push(path);
                }
            }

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
                    ..TitleBar::title_bar_options()
                }),
                window_decorations,
                app_id,
                show: true,
                focus: !background,
                window_min_size: Some(size(px(sz::WINDOW_MIN_W), px(sz::WINDOW_MIN_H))),
                ..TitleBar::window_options()
            };

            // 窗口里的第一层必须是 `Root`：对话框、浮层、通知、焦点陷阱与 tooltip
            // 都由它统一挂载；把应用 view 直接交给窗口会绕过这些设施。
            let app_weak: std::rc::Rc<std::cell::RefCell<Option<gpui_kit::WeakEntity<OneAsrApp>>>> =
                std::rc::Rc::new(std::cell::RefCell::new(None));
            let app_weak_slot = std::rc::Rc::clone(&app_weak);
            let (handle, _view) = gpui_kit::open_window(options, cx, move |window, cx| {
                let app = cx.new(|cx| {
                    let mut app = OneAsrApp::new(cx, initial);
                    if let Some(screen) = screen {
                        app.screen = screen;
                    }
                    if app.screen == ui::Screen::Hotwords {
                        // 直接落到热词屏（`--screen hotwords`）时也要有常驻输入框。
                        app.ensure_hotword_input(window, cx);
                    }
                    if app.screen == ui::Screen::History {
                        app.ensure_history_search(window, cx);
                    }
                    if auto_run {
                        app.run_first(cx);
                    }
                    app.focus.focus(window, cx);
                    if app.screen == ui::Screen::Queue {
                        app.queue_focus.focus(window, cx);
                    }
                    app
                });
                *app_weak_slot.borrow_mut() = Some(app.downgrade());
                cx.new(|cx| gpui_kit::component::Root::new(app, window, cx))
            })
            .expect("open window");

            // 关窗行为：设置里勾了"关窗到托盘"就收进托盘（Windows 真隐藏），否则直接退出。
            // 托盘那边点"显示窗口"用这个句柄把窗口叫回来。
            let weak = app_weak
                .borrow()
                .clone()
                .expect("app entity exists after open_window");
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, cx| {
                    window.on_window_should_close(cx, move |window, cx| {
                        // read_with 直接返回值（不是 Result），取不到实体时按"不收托盘"处理。
                        let to_tray = weak
                            .upgrade()
                            .map(|app| app.read_with(cx, |app, _| app.settings.close_to_tray))
                            .unwrap_or(false);
                        match crate::shell::close_action(to_tray) {
                            crate::shell::CloseAction::ToTray => {
                                crate::shell::hide_window(window);
                                false
                            }
                            crate::shell::CloseAction::Quit => {
                                // 有未保存改动或还有任务在跑：先让用户回答，别把
                                // 内存里的编辑和半个任务一起丢掉（走查 P1-4）。
                                let Some(app) = weak.upgrade() else {
                                    cx.quit();
                                    return true;
                                };
                                let guard = app.read_with(cx, |app, _| app.close_guard());
                                if let Some(confirm) = guard {
                                    app.update(cx, |app, cx| {
                                        app.confirm = Some(confirm);
                                        cx.notify();
                                    });
                                    false
                                } else {
                                    cx.quit();
                                    true
                                }
                            }
                        }
                    });
                });
            });
            crate::tray::install();
            crate::tray::set_window_handle(handle);

            // 只有前台启动才激活；--background 时窗口存在但不抢焦点。
            if !background {
                cx.activate(true);
            }
        });
}

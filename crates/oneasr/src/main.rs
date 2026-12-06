#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod crashlog;
mod design;
mod feedback;
mod history;
mod i18n;
mod sfx;
mod shell;
mod tray;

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
    oneasr_core::init_runtime();
    crashlog::install_panic_hook();
    crashlog::log_session_start();
    // 上一次进程如果在任务中途被杀，留下的 `.pending` 只能在这里并入错误日志。
    crashlog::recover_interrupted_task_journals();
    crashlog::set_session_context("system", sysinfo::system_report());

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
                KeyBinding::new("ctrl-s", SaveDirty, None),
                KeyBinding::new("ctrl-z", UndoLast, None),
            ]);
            ui::init(cx);

            let mut background = false;
            let mut auto_run = false;
            let mut screen: Option<ui::Screen> = None;
            let mut force_setup = false;
            let mut take_screen = false;
            let mut initial: Vec<std::path::PathBuf> = Vec::new();
            for arg in std::env::args_os().skip(1) {
                if arg == "--background" {
                    background = true;
                    continue;
                }
                if arg == "--run" {
                    auto_run = true;
                    continue;
                }

                if arg == "--screen" {
                    take_screen = true;
                    continue;
                }
                if take_screen {
                    screen = Some(match arg.to_string_lossy().as_ref() {
                        "transcript" | "subtitle" => ui::Screen::Transcript,
                        "hotwords" => ui::Screen::Hotwords,
                        "stats" => ui::Screen::Stats,
                        "history" => ui::Screen::History,
                        "models" => ui::Screen::Models,
                        "settings" => ui::Screen::Settings,
                        "guide" => ui::Screen::Guide,
                        "setup" => {
                            force_setup = true;
                            ui::Screen::Queue
                        }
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

            #[cfg(target_os = "linux")]
            let window_decorations = Some(WindowDecorations::Client);
            #[cfg(not(target_os = "linux"))]
            let window_decorations = None;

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

            let app_weak: std::rc::Rc<std::cell::RefCell<Option<gpui_kit::WeakEntity<OneAsrApp>>>> =
                std::rc::Rc::new(std::cell::RefCell::new(None));
            let app_weak_slot = std::rc::Rc::clone(&app_weak);
            let (handle, _view) = gpui_kit::open_window(options, cx, move |window, cx| {
                let app = cx.new(|cx| {
                    let mut app = OneAsrApp::new(cx, initial);
                    app.init_cli_overrides(force_setup, screen);
                    if app.screen == ui::Screen::Hotwords {
                        app.ensure_hotword_input(window, cx);
                    }
                    if app.screen == ui::Screen::History {
                        app.ensure_history_search(window, cx);
                    }
                    if auto_run {
                        app.run_first(cx);
                    }
                    app.focus.focus(window, cx);
                    if !app.in_setup() && app.screen == ui::Screen::Queue {
                        app.queue_focus.focus(window, cx);
                    }
                    app
                });
                *app_weak_slot.borrow_mut() = Some(app.downgrade());
                cx.new(|cx| gpui_kit::component::Root::new(app, window, cx))
            })
            .expect("open window");

            let weak = app_weak
                .borrow()
                .clone()
                .expect("app entity exists after open_window");
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, cx| {
                    window.on_window_should_close(cx, move |window, cx| {
                        let to_tray = weak
                            .upgrade()
                            .map(|app| app.read_with(cx, |app, _| app.settings().close_to_tray))
                            .unwrap_or(false)
                            && crate::tray::is_installed();
                        match crate::shell::close_action(to_tray) {
                            crate::shell::CloseAction::ToTray => {
                                crate::shell::hide_window(window);
                                false
                            }
                            crate::shell::CloseAction::Quit => {
                                let Some(app) = weak.upgrade() else {
                                    crate::tray::shutdown();
                                    cx.quit();
                                    return true;
                                };
                                let guard = app.read_with(cx, |app, _| app.close_guard());
                                if let Some(confirm) = guard {
                                    let weak_app = app.downgrade();
                                    crate::app::open_confirm_dialog(window, cx, weak_app, confirm);
                                    false
                                } else {
                                    app.update(cx, |app, _| app.cancel_downloads_on_quit());
                                    crate::tray::shutdown();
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

            if !background {
                cx.activate(true);
            }
        });
}

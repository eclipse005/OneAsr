#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod crashlog;
mod design;
mod feedback;
mod history;
mod i18n;
mod keymap;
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
        TranscriptCycleField,
        TranscriptFind,
        TranscriptReplace,
        DismissOverlays,
        SelectPrevRow,
        SelectNextRow,
        ExtendPrevRow,
        ExtendNextRow,
        SelectAllRows,
        StartSelectedRow,
        DeleteSelectedRow,
        AddMedia,
        StartAllRows,
        SaveDirty,
        UndoLast,
        RedoLast,
    ]
);

pub(crate) fn bind_app_keys(cx: &mut App) {
    for key in ["tab", "shift-tab"] {
        cx.bind_keys([KeyBinding::new(
            key,
            TranscriptCycleField,
            Some("TranscriptReplaceFields > Input"),
        )]);
    }
    let (find, replace) = if cfg!(target_os = "macos") {
        ("cmd-f", "cmd-shift-f")
    } else {
        ("ctrl-f", "ctrl-h")
    };
    for context in [
        "TranscriptDoc",
        "TranscriptDoc && Input",
        "TranscriptDoc > Input",
        "Transcript",
    ] {
        cx.bind_keys([
            KeyBinding::new(find, TranscriptFind, Some(context)),
            KeyBinding::new(replace, TranscriptReplace, Some(context)),
        ]);
    }
    let mac = cfg!(target_os = "macos");
    let select_all = if mac { "cmd-a" } else { "ctrl-a" };
    let (open_media, start_all, save, undo, redo) = if mac {
        ("cmd-o", "cmd-shift-a", "cmd-s", "cmd-z", "cmd-shift-z")
    } else {
        ("ctrl-o", "ctrl-shift-a", "ctrl-s", "ctrl-z", "ctrl-shift-z")
    };
    let mut bindings = vec![
        KeyBinding::new("up", SelectPrevRow, Some("Queue")),
        KeyBinding::new("down", SelectNextRow, Some("Queue")),
        KeyBinding::new("shift-up", ExtendPrevRow, Some("Queue")),
        KeyBinding::new("shift-down", ExtendNextRow, Some("Queue")),
        KeyBinding::new(select_all, SelectAllRows, Some("Queue")),
        KeyBinding::new("enter", StartSelectedRow, Some("Queue")),
        KeyBinding::new("delete", DeleteSelectedRow, Some("Queue")),
        KeyBinding::new(open_media, AddMedia, Some("Queue")),
        KeyBinding::new(start_all, StartAllRows, Some("Queue")),
        KeyBinding::new(save, SaveDirty, None),
        KeyBinding::new(undo, UndoLast, None),
        KeyBinding::new(redo, RedoLast, None),
        // 同一按键后注册的绑定优先，输入框里的撤销不能被全局队列撤销抢走。
        KeyBinding::new(undo, gpui_kit::component::input::Undo, Some("Input")),
        KeyBinding::new(redo, gpui_kit::component::input::Redo, Some("Input")),
        // 文稿页左侧配对列表与队列同一套键盘契约（上下文随页走）。
        KeyBinding::new("up", SelectPrevRow, Some("Transcript")),
        KeyBinding::new("down", SelectNextRow, Some("Transcript")),
        KeyBinding::new("shift-up", ExtendPrevRow, Some("Transcript")),
        KeyBinding::new("shift-down", ExtendNextRow, Some("Transcript")),
        KeyBinding::new(select_all, SelectAllRows, Some("Transcript")),
        KeyBinding::new("enter", StartSelectedRow, Some("Transcript")),
        KeyBinding::new("delete", DeleteSelectedRow, Some("Transcript")),
        KeyBinding::new(open_media, AddMedia, Some("Transcript")),
        KeyBinding::new(start_all, StartAllRows, Some("Transcript")),
        KeyBinding::new("up", SelectPrevRow, Some("SubtitleEdit")),
        KeyBinding::new("down", SelectNextRow, Some("SubtitleEdit")),
        KeyBinding::new("shift-up", ExtendPrevRow, Some("SubtitleEdit")),
        KeyBinding::new("shift-down", ExtendNextRow, Some("SubtitleEdit")),
        KeyBinding::new(select_all, SelectAllRows, Some("SubtitleEdit")),
        KeyBinding::new(find, TranscriptFind, Some("SubtitleEdit")),
        KeyBinding::new(replace, TranscriptReplace, Some("SubtitleEdit")),
        KeyBinding::new(select_all, SelectAllRows, Some("History")),
        KeyBinding::new("up", SelectPrevRow, Some("History")),
        KeyBinding::new("down", SelectNextRow, Some("History")),
        KeyBinding::new("shift-up", ExtendPrevRow, Some("History")),
        KeyBinding::new("shift-down", ExtendNextRow, Some("History")),
        KeyBinding::new("delete", DeleteSelectedRow, Some("History")),
    ];
    if mac {
        // macOS 笔记本键盘上只有退格键，没有独立的 Delete：
        // 列表删除用退格也得能触发。
        bindings.extend([
            KeyBinding::new("backspace", DeleteSelectedRow, Some("Queue")),
            KeyBinding::new("backspace", DeleteSelectedRow, Some("Transcript")),
            KeyBinding::new("backspace", DeleteSelectedRow, Some("History")),
        ]);
    }
    cx.bind_keys(bindings);
}

fn main() {
    oneasr_core::init_runtime();
    crashlog::install_panic_hook();
    crashlog::log_session_start();
    crashlog::recover_interrupted_task_journals();
    crashlog::set_session_context("system", sysinfo::system_report());

    application()
        .with_assets(gpui_kit::assets::AllAssets)
        // 退出只有一个动作：关窗口。窗口一关，进程跟着退出——原生窗口的销毁因此
        // 发生在进程还活着的时候，而不是拖到退出那一刻（那时弹层宿主的线程局部量
        // 正在析构，回调进自己会让进程 abort，0xc0000409）。
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(|cx: &mut App| {
            gpui_kit::init(cx);
            // 窗口出来之前先把 fonts/ 登记进文字系统，预览第一帧就能用内置字体。
            // 应用实体创建时还会再扫一遍；同一路径进程内只 add_fonts 一次。
            let _ = crate::app::subtitle_style::load_subtitle_fonts_into_text_system(
                oneasr_core::media::resolve_app_root().as_deref(),
                &oneasr_core::data_dir(),
                cx.text_system().as_ref(),
            );
            bind_app_keys(cx);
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
                        "transcript" | "match" | "script" | "subtitle" => ui::Screen::Transcript,
                        "subtitle-edit" | "editor" => ui::Screen::SubtitleEdit,
                        "queue" | "auto" => ui::Screen::Queue,
                        "hotwords" => ui::Screen::Hotwords,
                        "stats" => ui::Screen::Stats,
                        "history" => ui::Screen::History,
                        "models" => ui::Screen::Models,
                        "settings" => ui::Screen::Settings,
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

            // gpui-kit 0.13 / gpui-fast 0.1.22: open_window returns a Task and
            // wraps the builder result in base::Root itself — return OneAsrApp,
            // not another Root. Register on_window_should_close inside the
            // builder (no cx.defer): Linux/X11 set_bounds holds `callbacks`
            // while flushing effects, so a deferred registration re-borrows
            // and panics.
            let open = gpui_kit::open_window(options, cx, move |window, cx| {
                let app = cx.new(|cx| {
                    let mut app = OneAsrApp::new(cx, initial.clone());
                    app.init_cli_overrides(force_setup, screen);
                    app.apply_initial_paths(initial.clone(), window, cx);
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
                    // 与 go_screen 同一顺序：先建搜索框，再把焦点交给列表。
                    if !app.in_setup() && app.screen == ui::Screen::History {
                        let focus = app.history_view().read(cx).focus().clone();
                        focus.focus(window, cx);
                    }
                    app
                });
                let weak = app.downgrade();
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
                            // 这里只让平台把窗口关掉，进程退出交给「最后一个窗口关闭」。
                            // 直接 quit 会把原生窗口的销毁拖到进程退出那一刻：弹层宿主
                            // （线程局部量）届时在析构里回调进自己，进程直接 abort
                            // （0xc0000409）。
                            let Some(app) = weak.upgrade() else {
                                crate::tray::shutdown();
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
                                true
                            }
                        }
                    }
                });
                app
            });
            cx.spawn(async move |cx| {
                let (handle, _view) = open.await.expect("open window");
                cx.update(|cx| {
                    crate::tray::install();
                    crate::tray::set_window_handle(handle);
                    if !background {
                        cx.activate(true);
                    }
                });
            })
            .detach();
        });
}

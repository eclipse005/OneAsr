use std::sync::OnceLock;

use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{TrayIcon, TrayIconBuilder};

use crate::i18n::{L, t};

pub enum TrayCommand {
    Show,
    Quit,
}

struct TrayHandles {
    _icon: TrayIcon,
    show_id: String,
    quit_id: String,
}

thread_local! {
    static TRAY: std::cell::RefCell<Option<TrayHandles>> = const { std::cell::RefCell::new(None) };

    static LAST_TOOLTIP: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

pub fn install() {
    if TRAY.with(|t| t.borrow().is_some()) {
        return;
    }

    let menu = Menu::new();
    let show = MenuItem::new(t(L::TRAY_SHOW), true, None);
    let quit = MenuItem::new(t(L::TRAY_QUIT), true, None);
    let _ = menu.append(&show);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&quit);

    let mut builder = TrayIconBuilder::new()
        .with_tooltip("OneAsr")
        .with_menu(Box::new(menu));
    if let Some(icon) = load_icon() {
        builder = builder.with_icon(icon);
    }

    match builder.build() {
        Ok(icon) => {
            let handles = TrayHandles {
                _icon: icon,
                show_id: show.id().0.clone(),
                quit_id: quit.id().0.clone(),
            };
            TRAY.with(|t| *t.borrow_mut() = Some(handles));
        }
        Err(err) => crate::crashlog::log_warn(format!("tray init failed: {err}")),
    }
}

pub fn is_installed() -> bool {
    TRAY.with(|t| t.borrow().is_some())
}

pub fn set_tooltip(text: &str) {
    TRAY.with(|t| {
        let borrow = t.borrow();
        let Some(handles) = borrow.as_ref() else {
            return;
        };
        let changed = LAST_TOOLTIP.with_borrow_mut(|last| {
            if last.as_deref() == Some(text) {
                false
            } else {
                *last = Some(text.to_owned());
                true
            }
        });
        if changed && let Err(error) = handles._icon.set_tooltip(Some(text.to_owned())) {
            crate::crashlog::log_warn(format!("tray tooltip update failed: {error}"));
        }
    });
}

pub fn poll() -> Option<TrayCommand> {
    TRAY.with(|t| {
        let borrow = t.borrow();
        let handles = borrow.as_ref()?;
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            let id = &event.id.0;
            if id == &handles.show_id {
                return Some(TrayCommand::Show);
            }
            if id == &handles.quit_id {
                return Some(TrayCommand::Quit);
            }
        }
        None
    })
}

fn load_icon() -> Option<tray_icon::Icon> {
    let bytes = include_bytes!("../../../assets/icons/app-icon-32.png");
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes.as_slice()));
    let mut reader = decoder.read_info().ok()?;
    let size = reader.output_buffer_size()?;
    let mut buf = vec![0; size];
    let info = reader.next_frame(&mut buf).ok()?;
    let rgba = buf[..info.buffer_size()].to_vec();
    tray_icon::Icon::from_rgba(rgba, info.width, info.height).ok()
}

static WINDOW: OnceLock<gpui_kit::AnyWindowHandle> = OnceLock::new();

pub fn set_window_handle(handle: gpui_kit::AnyWindowHandle) {
    let _ = WINDOW.set(handle);
}

pub fn window_handle() -> Option<gpui_kit::AnyWindowHandle> {
    WINDOW.get().copied()
}

pub fn show_window(cx: &mut gpui_kit::App) {
    let Some(handle) = WINDOW.get() else {
        return;
    };
    let _ = handle.update(cx, |_, window, _| {
        crate::shell::restore_window(window);
    });
}

pub fn shutdown() {
    TRAY.with(|t| {
        if let Some(handles) = t.borrow().as_ref() {
            let _ = handles._icon.set_visible(false);
        }
    });
}

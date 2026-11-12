//! 系统托盘：显示窗口 / 退出。
//!
//! 平台原语来自 `tray-icon`（Windows/macOS 用系统 API，Linux 走 ksni/SNI），
//! 菜单来自 `muda`。两者都是**独立的事件源**：菜单点击不经过 gpui，
//! 所以这里把事件收进一条自己的通道，由界面那一侧的 100ms 泵去取。

use std::sync::OnceLock;

use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{TrayIcon, TrayIconBuilder};

use crate::i18n::{L, t};

/// 托盘菜单能发出的命令。
pub enum TrayCommand {
    Show,
    Quit,
}

struct TrayHandles {
    /// 必须一直活着：drop 掉托盘图标就消失了。
    _icon: TrayIcon,
    show_id: String,
    quit_id: String,
}

// TrayIcon 内含 Rc，是 !Send/!Sync：托盘在本进程里也只从 UI 线程碰它，
// 所以放在线程本地而不是全局静态里。
thread_local! {
    static TRAY: std::cell::RefCell<Option<TrayHandles>> = const { std::cell::RefCell::new(None) };
    /// 上次设置的 tooltip：任务进行中阶段词会频繁变化，内容没变就不动托盘。
    static LAST_TOOLTIP: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// 建托盘。失败只记日志——没有托盘也必须能正常用应用。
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

/// 托盘 tooltip：显示当前阶段（`OneAsr · 转写 2/5`）。内容没变就跳过。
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

/// 取一条托盘命令（没有就是 None）。由界面每 100ms 调一次。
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

/// 把内嵌的 png 解成托盘图标需要的 RGBA。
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

/// 记住主窗口句柄：托盘点"显示窗口"要把它叫回来。
pub fn set_window_handle(handle: gpui_kit::AnyWindowHandle) {
    let _ = WINDOW.set(handle);
}

/// 把窗口从托盘（Windows 隐藏 / 其它平台最小化）叫回前台。
pub fn show_window(cx: &mut gpui_kit::App) {
    let Some(handle) = WINDOW.get() else {
        return;
    };
    let _ = handle.update(cx, |_, window, _| {
        crate::shell::restore_window(window);
    });
}

/// 退出前收掉托盘图标（Windows 上不摘会留一个幽灵图标）。
pub fn shutdown() {
    TRAY.with(|t| {
        if let Some(handles) = t.borrow().as_ref() {
            let _ = handles._icon.set_visible(false);
        }
    });
}

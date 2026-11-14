//! OS shell helpers (Windows-first). Never block the UI thread on completion.

use oneasr_core::i18n::{UiLang, ui_lang};

use std::path::{Path, PathBuf};
use std::process::Command;

fn parent_dir(file: &Path) -> Option<PathBuf> {
    file.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.to_path_buf())
}

/// Open the folder containing `file` and select it when possible (Windows).
pub fn open_containing_folder(file: &Path) -> Result<(), String> {
    if !file.exists() {
        if let Some(parent) = parent_dir(file) {
            return open_folder(&parent);
        }
        return Err(file_not_found(&file.display().to_string()));
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let path = file.canonicalize().unwrap_or_else(|_| file.to_path_buf());
        let arg = format!("/select,\"{}\"", path.display());
        Command::new("explorer")
            .raw_arg(arg)
            .spawn()
            .map_err(|e| explorer_failed(&e))?;
        Ok(())
    }

    #[cfg(not(windows))]
    {
        if let Some(parent) = parent_dir(file) {
            return open_folder(&parent);
        }
        Err(resolve_output_failed())
    }
}

/// Open a file with the OS default application (the output subtitle, for example).
///
/// 与 [`open_containing_folder`] 分开：那一个是在资源管理器里定位，用户要的是
/// “打开产物本身”时不该只弹出文件夹。
pub fn open_path(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err(file_not_found(&path.display().to_string()));
    }

    #[cfg(windows)]
    {
        // explorer.exe 带文件路径会用默认关联程序打开它（CreateProcess 不能直接
        // 执行 .srt / .txt，所以不能用 `Command::new(path)`）。
        Command::new("explorer")
            .arg(path.as_os_str())
            .spawn()
            .map_err(|e| open_failed(&e))?;
        Ok(())
    }

    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(path.as_os_str())
            .spawn()
            .map_err(|e| open_failed(&e))?;
        Ok(())
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Command::new("xdg-open")
            .arg(path.as_os_str())
            .spawn()
            .map_err(|e| open_failed(&e))?;
        Ok(())
    }
}

fn open_failed(e: &std::io::Error) -> String {
    match ui_lang() {
        UiLang::Zh => format!("无法打开文件: {e}"),
        UiLang::En => format!("Failed to open the file: {e}"),
    }
}

fn open_folder(dir: &Path) -> Result<(), String> {
    if !dir.exists() {
        return Err(folder_not_found(&dir.display().to_string()));
    }
    #[cfg(windows)]
    {
        Command::new("explorer")
            .arg(dir.as_os_str())
            .spawn()
            .map_err(|e| open_folder_failed(&e))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        Command::new("xdg-open")
            .arg(dir.as_os_str())
            .spawn()
            .map_err(|e| open_folder_failed(&e))?;
        Ok(())
    }
}

fn file_not_found(path: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("文件不存在: {path}"),
        UiLang::En => format!("File not found: {path}"),
    }
}

// 唯一调用点在 `open_containing_folder` 的 `#[cfg(windows)]` 分支里。
// 定义也必须带同样的门控：否则在 Linux / macOS 上编译时这个函数无人调用，
// `cargo clippy -- -D warnings` 会以 dead-code 报错（CI 首次实跑就抓到了这个）。
#[cfg(windows)]
fn explorer_failed(e: &std::io::Error) -> String {
    match ui_lang() {
        UiLang::Zh => format!("无法打开资源管理器: {e}"),
        UiLang::En => format!("Failed to launch Explorer: {e}"),
    }
}

#[cfg(not(windows))]
fn resolve_output_failed() -> String {
    match ui_lang() {
        UiLang::Zh => "无法解析输出目录".into(),
        UiLang::En => "Cannot resolve the output folder".into(),
    }
}

/// Open a folder in the OS file manager (model folders, output folders).
///
/// 不存在时返回可读错误，不静默失败：设置屏里那行路径可能是旧设备的残留。
pub fn open_dir(dir: &Path) -> Result<(), String> {
    open_folder(dir)
}

/// 在默认浏览器里打开一个网址（更新检查的 release 页）。
///
/// 与 [`open_path`] 分开：那个走「用关联程序打开文件」，而网址要交给默认浏览器；
/// Windows 上 `explorer.exe` 会把 `https://…` 转给浏览器，不会弹控制台窗口
/// （`cmd /c start` 会闪一下，所以不用它）。
pub fn open_url(url: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        Command::new("explorer")
            .arg(url)
            .spawn()
            .map_err(|e| open_failed(&e))?;
        Ok(())
    }

    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(url)
            .spawn()
            .map_err(|e| open_failed(&e))?;
        Ok(())
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map_err(|e| open_failed(&e))?;
        Ok(())
    }
}

fn folder_not_found(path: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("文件夹不存在: {path}"),
        UiLang::En => format!("Folder not found: {path}"),
    }
}

fn open_folder_failed(e: &std::io::Error) -> String {
    match ui_lang() {
        UiLang::Zh => format!("无法打开文件夹: {e}"),
        UiLang::En => format!("Failed to open folder: {e}"),
    }
}

// ---- 关窗到托盘 ----

/// 关窗动作：抽成纯函数，CI（Linux）也能单测，不依赖窗口与平台。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CloseAction {
    /// 收进托盘：进程与任务继续，窗口从桌面撤下。
    ToTray,
    /// 直接退出。
    Quit,
}

pub(crate) fn close_action(close_to_tray: bool) -> CloseAction {
    if close_to_tray {
        CloseAction::ToTray
    } else {
        CloseAction::Quit
    }
}

/// Windows 真隐藏：从原版 `Window: HasWindowHandle` 取 HWND，交给 Win32 `SW_HIDE`。
/// 不 fork gpui-kit、不改 vendor；拿不到句柄时退回最小化并记日志，不静默吞掉。
#[cfg(windows)]
pub fn hide_window(window: &gpui_kit::Window) {
    let Some(hwnd) = win32_hwnd(window) else {
        crate::crashlog::log_warn("hide_window: no Win32 handle; minimized instead");
        window.minimize_window();
        return;
    };
    use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, ShowWindowAsync};
    let _ = unsafe { ShowWindowAsync(hwnd, SW_HIDE) };
}

/// 托盘「显示窗口」：隐藏的先 `SW_SHOW`，最小化的先 `SW_RESTORE`，再激活。
#[cfg(windows)]
pub fn restore_window(window: &gpui_kit::Window) {
    use windows::Win32::UI::WindowsAndMessaging::{
        IsIconic, IsWindowVisible, SW_RESTORE, SW_SHOW, ShowWindowAsync,
    };
    let Some(hwnd) = win32_hwnd(window) else {
        window.activate_window();
        return;
    };
    if !unsafe { IsWindowVisible(hwnd) }.as_bool() {
        let _ = unsafe { ShowWindowAsync(hwnd, SW_SHOW) };
    } else if unsafe { IsIconic(hwnd) }.as_bool() {
        let _ = unsafe { ShowWindowAsync(hwnd, SW_RESTORE) };
    }
    window.activate_window();
}

#[cfg(windows)]
fn win32_hwnd(window: &gpui_kit::Window) -> Option<windows::Win32::Foundation::HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::HWND;
    // `Window` 自己有个同名 `window_handle() -> AnyWindowHandle`，必须显式走 trait。
    let handle = HasWindowHandle::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(win32) => Some(HWND(win32.hwnd.get() as *mut core::ffi::c_void)),
        _ => None,
    }
}

/// 其它平台按用户 2026-11-12 的决定保持原行为（最小化 / 激活），不追三端一致。
#[cfg(not(windows))]
pub fn hide_window(window: &gpui_kit::Window) {
    window.minimize_window();
}

#[cfg(not(windows))]
pub fn restore_window(window: &gpui_kit::Window) {
    window.activate_window();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 断骨：把 `close_action` 里的判断反转，这条测试必须变红。
    #[test]
    fn close_to_tray_keeps_running_instead_of_quitting() {
        assert_eq!(close_action(true), CloseAction::ToTray);
        assert_eq!(close_action(false), CloseAction::Quit);
    }
}

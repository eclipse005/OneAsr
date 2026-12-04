//! 读系统「减少动态效果」偏好。
//!
//! 三平台各一条路，**任何一步失败都返回 `None`**（未知），由调用方按"动效开着"
//! 处理：读不到系统偏好时，把动效关掉是更糟的猜测方向——大多数用户没关过动效。
//!
//! 三态设置（`Settings::motion`）在这里之上：`system` 用这个值，`on` / `off` 直接
//! 覆盖它。所以参数化的是"系统让不让动"，不是"要不要动"。

use std::sync::OnceLock;

/// 系统当前允许动效吗？`None` = 读不到（未知）。
///
/// 进程内只探一次：Linux 那条要起 `gsettings` 子进程，而保存设置、
/// 重设为默认值都会走到这个函数。
pub fn system_animations_enabled() -> Option<bool> {
    static CACHED: OnceLock<Option<bool>> = OnceLock::new();
    *CACHED.get_or_init(probe)
}

fn probe() -> Option<bool> {
    #[cfg(windows)]
    {
        windows_probe()
    }
    #[cfg(target_os = "macos")]
    {
        macos_probe()
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        linux_probe()
    }
    #[cfg(not(any(windows, unix)))]
    {
        None
    }
}

/// `SPI_GETCLIENTAREAANIMATION` 是"设置 → 辅助功能 → 视觉效果 → 动画效果"的开关，
/// 也是右键"显示设置"里那个动画总闸。它只会返回 0/1，失败给错误码。
#[cfg(windows)]
fn windows_probe() -> Option<bool> {
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    };

    let mut animations: i32 = 1;
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(std::ptr::addr_of_mut!(animations) as *mut std::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .ok()?;
    }
    Some(animations != 0)
}

/// `NSWorkspace.accessibilityDisplayShouldReduceMotion` 是系统"减弱动态效果"开关。
/// 走 objc2-app-kit（本来就在依赖树里，gpui 与 rfd 都用它），只多引一个 feature。
#[cfg(target_os = "macos")]
fn macos_probe() -> Option<bool> {
    use objc2_app_kit::NSWorkspace;

    let workspace = NSWorkspace::sharedWorkspace();
    Some(!workspace.accessibilityDisplayShouldReduceMotion())
}

/// GNOME / GTK 的动画总闸。`gsettings` 不在、不是 GNOME、key 不存在都算未知。
#[cfg(all(unix, not(target_os = "macos")))]
fn linux_probe() -> Option<bool> {
    let output = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "enable-animations"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    match String::from_utf8_lossy(&output.stdout).trim() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

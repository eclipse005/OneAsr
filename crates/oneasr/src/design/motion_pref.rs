//! 读系统「减少动态效果」偏好。
//!
//! 三平台各一条路，**任何一步失败都返回 `None`**（未知），由调用方按"动效开着"
//! 处理：读不到系统偏好时，把动效关掉是更糟的猜测方向——大多数用户没关过动效。
//!
//! 三态设置（`Settings::motion`）在这里之上：`system` 用这个值，`on` / `off` 直接
//! 覆盖它。所以参数化的是"系统让不让动"，不是"要不要动"。
//!
//! **读它不能阻塞界面线程**：Windows / macOS 的探针是进程内的系统调用，第一次读
//! 就当场取值；Linux 那条要起 `gsettings` 子进程（几十毫秒起步），所以那里只读
//! 缓存，没采到就返回 `None`，由 `claim_background_probe` +
//! `probe_in_background` 在后台补一次。

use std::sync::OnceLock;

/// 采样结果。`OnceLock` 里没有值 = 还没采到（Linux 等后台任务）；有值但里面是
/// `None` = 采过了，这台机器上读不到（不是 GNOME、没有 `gsettings`…）。
static CACHE: OnceLock<Option<bool>> = OnceLock::new();

/// Linux 的后台采样已经有人认领了吗？保证 `gsettings` 只起一次。
#[cfg(all(unix, not(target_os = "macos")))]
static PROBE_CLAIMED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 系统当前允许动效吗？`None` = 未知（还没采到，或这台机器上读不到）。
///
/// 不阻塞：保存设置、重设为默认值都会走到这里，而 Linux 的探针是子进程。
/// 没采到时先返回 `None`（调用方按"动效开着"处理），答案由后台任务补上。
pub fn system_animations_enabled() -> Option<bool> {
    cached_or_sample()
}

/// Windows / macOS：第一次读就当场采（进程内系统调用），之后只读缓存。
#[cfg(not(all(unix, not(target_os = "macos"))))]
fn cached_or_sample() -> Option<bool> {
    *CACHE.get_or_init(probe_now)
}

/// Linux：只读缓存。没采到就是 `None`，子进程留给后台任务。
#[cfg(all(unix, not(target_os = "macos")))]
fn cached_or_sample() -> Option<bool> {
    CACHE.get().copied().flatten()
}

/// 这次要不要去后台采一次？只放行一次，且只有 Linux 需要：Windows / macOS 是
/// 进程内查询，`system_animations_enabled` 当场就把缓存填好了。
pub fn claim_background_probe() -> bool {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        CACHE.get().is_none() && !PROBE_CLAIMED.swap(true, std::sync::atomic::Ordering::AcqRel)
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    {
        false
    }
}

/// 后台采一次系统偏好并写进缓存，返回采到的值。
///
/// Linux 上它会起 `gsettings` 子进程，**必须由调用方放到 `background_executor`
/// 上跑**。答案只认第一次：缓存已经有人写过就保持原样（进程内只探一次）。
pub fn probe_in_background() -> Option<bool> {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let value = linux_probe();
        let _ = CACHE.set(value);
        value
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    {
        // 这些平台是进程内查询，不会有后台任务调到这里；保留同一个入口，
        // 调用方（`app/mod.rs`）就不必按平台分叉。
        system_animations_enabled()
    }
}

/// 进程内的系统查询。Windows / macOS 用它；Linux 是子进程，不走这里。
#[cfg(not(all(unix, not(target_os = "macos"))))]
fn probe_now() -> Option<bool> {
    #[cfg(windows)]
    {
        windows_probe()
    }
    #[cfg(target_os = "macos")]
    {
        macos_probe()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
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
/// 走 objc2-app-kit（本来就在依赖树里，gpui 与 rfd 都用它），只多引 feature。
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

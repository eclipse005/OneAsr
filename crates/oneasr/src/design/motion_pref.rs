use std::sync::OnceLock;

static CACHE: OnceLock<Option<bool>> = OnceLock::new();

#[cfg(all(unix, not(target_os = "macos")))]
static PROBE_CLAIMED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn system_animations_enabled() -> Option<bool> {
    cached_or_sample()
}

#[cfg(not(all(unix, not(target_os = "macos"))))]
fn cached_or_sample() -> Option<bool> {
    *CACHE.get_or_init(probe_now)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn cached_or_sample() -> Option<bool> {
    CACHE.get().copied().flatten()
}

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

pub fn probe_in_background() -> Option<bool> {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let value = linux_probe();
        let _ = CACHE.set(value);
        value
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    {
        system_animations_enabled()
    }
}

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

#[cfg(target_os = "macos")]
fn macos_probe() -> Option<bool> {
    use objc2_app_kit::NSWorkspace;

    let workspace = NSWorkspace::sharedWorkspace();
    Some(!workspace.accessibilityDisplayShouldReduceMotion())
}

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

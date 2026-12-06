use oneasr_core::i18n::{UiLang, ui_lang};

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

fn parent_dir(file: &Path) -> Option<PathBuf> {
    file.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.to_path_buf())
}

pub fn open_containing_folder(file: &Path) -> Result<(), String> {
    if !file.exists() {
        return match parent_dir(file) {
            Some(parent) => open_dir(&parent),
            None => Err(file_not_found(&file.display().to_string())),
        };
    }
    let target = file.canonicalize().unwrap_or_else(|_| file.to_path_buf());
    launch(reveal_plan(host(), &target), open_folder_failed)
}

pub fn open_path(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err(file_not_found(&path.display().to_string()));
    }
    launch(open_target_plan(host(), path.as_os_str()), open_failed)
}

pub fn open_dir(dir: &Path) -> Result<(), String> {
    if !dir.exists() {
        return Err(folder_not_found(&dir.display().to_string()));
    }
    launch(open_dir_plan(host(), dir), open_folder_failed)
}

pub fn open_url(url: &str) -> Result<(), String> {
    match url_open_plan(host(), url) {
        UrlPlan::Shell(target) => shell_execute(&target),
        UrlPlan::Command(plan) => launch(plan, open_failed),
    }
}

/// URL 的打开方式。
///
/// Windows 不能走 `explorer "<url>"` 这条命令行：explorer.exe 解析参数时按
/// MAX_PATH（259）截断，而 issue URL 是 percent-encoded 的长串（预算 1800），
/// 截断点常落在 `%XX` 的 `%` 后面，GitHub 收到畸形查询串直接回 400。
/// 其余平台把 URL 作为**独立的进程参数**交给 `open` / `xdg-open`，不经 shell
/// 解释，`&` `=` `?` 与 `%XX` 都原样到达。
#[derive(Clone, Debug, PartialEq, Eq)]
enum UrlPlan {
    /// 交给 Shell（Windows 上是 `ShellExecuteW`），URL 不经过命令行。
    Shell(String),
    /// 依次尝试的命令行，每个元素是一整个 argv。
    Command(Vec<Vec<OsString>>),
}

fn url_open_plan(platform: Platform, url: &str) -> UrlPlan {
    match platform {
        Platform::Windows => UrlPlan::Shell(url.to_owned()),
        Platform::MacOs | Platform::Linux => {
            UrlPlan::Command(open_target_plan(platform, OsStr::new(url)))
        }
    }
}

/// Windows：把 URL 原样交给 Shell。`ShellExecuteW` 直接收宽字符指针，
/// 不经过 `CreateProcess` 的命令行解析（gpui 平台后端的 `open_target` 也是这一个
/// 调用）；`INTERNET_MAX_URL_LENGTH`（2083）也在 [`crate::feedback`] 的
/// `URL_BUDGET`（1800）之上。
#[cfg(windows)]
fn shell_execute(url: &str) -> Result<(), String> {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{HSTRING, w};

    let opened = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(url),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    // 返回值 <= 32 才是错误码，成功时是大于 32 的 HINSTANCE。
    if opened.0 as isize <= 32 {
        Err(open_failed(&std::io::Error::last_os_error()))
    } else {
        Ok(())
    }
}

/// 非 Windows 不会走到这里（[`url_open_plan`] 只在 Windows 上给 `Shell`）。
/// 保留一个真实实现而不是 `unreachable!()`：万一被走到，按平台惯例打开比崩掉有用。
#[cfg(not(windows))]
fn shell_execute(url: &str) -> Result<(), String> {
    launch(open_target_plan(host(), OsStr::new(url)), open_failed)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Platform {
    Windows,
    MacOs,
    Linux,
}

// cfg! 是编译期常量，三个变体都真的被构造过，`-D warnings` 下不会报 dead_code。
fn host() -> Platform {
    if cfg!(windows) {
        Platform::Windows
    } else if cfg!(target_os = "macos") {
        Platform::MacOs
    } else {
        Platform::Linux
    }
}

fn reveal_plan(platform: Platform, file: &Path) -> Vec<Vec<OsString>> {
    match platform {
        Platform::Windows => vec![command(
            "explorer",
            [format!("/select,\"{}\"", file.display()).into()],
        )],
        // `open -R` 选中文件本身；Finder 不认就退回打开所在目录。
        Platform::MacOs => {
            let mut plan = vec![command(
                "/usr/bin/open",
                ["-R".into(), file.as_os_str().to_owned()],
            )];
            if let Some(parent) = parent_dir(file) {
                plan.push(command("/usr/bin/open", [parent.into_os_string()]));
            }
            plan
        }
        // Linux 没有可移植的「选中」，打开目录即可。
        Platform::Linux => match parent_dir(file) {
            Some(parent) => open_dir_plan(Platform::Linux, &parent),
            None => Vec::new(),
        },
    }
}

fn open_dir_plan(platform: Platform, dir: &Path) -> Vec<Vec<OsString>> {
    let dir = dir.as_os_str().to_owned();
    match platform {
        Platform::Windows => vec![command(
            "explorer",
            [format!("\"{}\"", dir.to_string_lossy()).into()],
        )],
        Platform::MacOs => vec![command("/usr/bin/open", [dir])],
        Platform::Linux => vec![
            command("xdg-open", [dir.clone()]),
            command("gio", [OsString::from("open"), dir]),
        ],
    }
}

fn open_target_plan(platform: Platform, target: &OsStr) -> Vec<Vec<OsString>> {
    let target = target.to_owned();
    match platform {
        Platform::Windows => vec![command(
            "explorer",
            [format!("\"{}\"", target.to_string_lossy()).into()],
        )],
        Platform::MacOs => vec![command("/usr/bin/open", [target])],
        Platform::Linux => vec![
            command("xdg-open", [target.clone()]),
            command("gio", [OsString::from("open"), target]),
        ],
    }
}

fn command(program: &str, args: impl IntoIterator<Item = OsString>) -> Vec<OsString> {
    std::iter::once(OsString::from(program))
        .chain(args)
        .collect()
}

fn launch(mut plan: Vec<Vec<OsString>>, fail: fn(&std::io::Error) -> String) -> Result<(), String> {
    if plan.is_empty() {
        return Err(resolve_output_failed());
    }
    let first = plan.remove(0);
    match spawn(&first) {
        Ok(child) => {
            watch(child, first, plan, fail);
            Ok(())
        }
        // 只有「没这个命令」值得换下一个候选。
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if plan.is_empty() {
                Err(fail(&e))
            } else {
                launch(plan, fail)
            }
        }
        Err(e) => Err(fail(&e)),
    }
}

fn spawn(argv: &[OsString]) -> std::io::Result<Child> {
    let mut command = Command::new(&argv[0]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let line = describe(&argv[1..]);
        if !line.is_empty() {
            command.raw_arg(line);
        }
    }
    #[cfg(not(windows))]
    command.args(&argv[1..]);
    command.spawn()
}

#[cfg(windows)]
fn watch(
    child: Child,
    _argv: Vec<OsString>,
    _rest: Vec<Vec<OsString>>,
    _fail: fn(&std::io::Error) -> String,
) {
    // explorer.exe 成功也返回 1，退出码在这里没有含义。
    drop(child);
}

#[cfg(not(windows))]
fn watch(
    mut child: Child,
    argv: Vec<OsString>,
    rest: Vec<Vec<OsString>>,
    fail: fn(&std::io::Error) -> String,
) {
    std::thread::spawn(move || {
        let line = describe(&argv);
        match child.wait() {
            Ok(status) if status.success() => {}
            Ok(status) => {
                crate::crashlog::log_warn(format!("{line} exited with {status}"));
                if rest.is_empty() {
                    return;
                }
                if let Err(e) = launch(rest, fail) {
                    crate::crashlog::log_warn(format!("{line} fallback failed: {e}"));
                }
            }
            Err(e) => crate::crashlog::log_warn(format!("{line}: wait failed: {e}")),
        }
    });
}

fn describe(argv: &[OsString]) -> String {
    argv.iter()
        .map(|a| a.to_string_lossy())
        .collect::<Vec<_>>()
        .join(" ")
}

fn file_not_found(path: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("文件不存在: {path}"),
        UiLang::En => format!("File not found: {path}"),
    }
}

fn folder_not_found(path: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("文件夹不存在: {path}"),
        UiLang::En => format!("Folder not found: {path}"),
    }
}

fn resolve_output_failed() -> String {
    match ui_lang() {
        UiLang::Zh => "无法解析输出目录".into(),
        UiLang::En => "Cannot resolve the output folder".into(),
    }
}

fn open_failed(e: &std::io::Error) -> String {
    match ui_lang() {
        UiLang::Zh => format!("无法打开文件: {e}"),
        UiLang::En => format!("Failed to open the file: {e}"),
    }
}

fn open_folder_failed(e: &std::io::Error) -> String {
    match ui_lang() {
        UiLang::Zh => format!("无法打开文件夹: {e}"),
        UiLang::En => format!("Failed to open folder: {e}"),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CloseAction {
    ToTray,

    Quit,
}

pub(crate) fn close_action(close_to_tray: bool) -> CloseAction {
    if close_to_tray {
        CloseAction::ToTray
    } else {
        CloseAction::Quit
    }
}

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

    let handle = HasWindowHandle::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(win32) => Some(HWND(win32.hwnd.get() as *mut core::ffi::c_void)),
        _ => None,
    }
}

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

    #[test]
    fn close_to_tray_keeps_running_instead_of_quitting() {
        assert_eq!(close_action(true), CloseAction::ToTray);
        assert_eq!(close_action(false), CloseAction::Quit);
    }

    #[test]
    fn macos_reveals_in_finder_and_opens_natively() {
        let file = sample();
        let shown = file.display().to_string();
        let parent = file.parent().unwrap().display().to_string();
        let plan = render(&reveal_plan(Platform::MacOs, &file));
        assert_eq!(plan[0], ["/usr/bin/open", "-R", shown.as_str()]);
        assert_eq!(plan[1], ["/usr/bin/open", parent.as_str()]);
        assert!(plan.iter().flatten().all(|arg| arg != "xdg-open"));
        let opened = render(&open_target_plan(Platform::MacOs, file.as_os_str()));
        assert_eq!(opened[0], ["/usr/bin/open", shown.as_str()]);
    }

    #[test]
    fn linux_falls_back_from_xdg_open_to_gio() {
        let file = sample();
        let parent = file.parent().unwrap().display().to_string();
        let plan = render(&reveal_plan(Platform::Linux, &file));
        assert_eq!(plan[0], ["xdg-open", parent.as_str()]);
        assert_eq!(plan[1], ["gio", "open", parent.as_str()]);
        let opened = render(&open_target_plan(Platform::Linux, file.as_os_str()));
        assert_eq!(
            opened[1],
            ["gio", "open", file.display().to_string().as_str()]
        );
    }

    #[test]
    fn windows_selects_the_file_in_explorer() {
        let file = sample();
        let plan = render(&reveal_plan(Platform::Windows, &file));
        assert_eq!(plan.len(), 1);
        assert_eq!(
            plan[0],
            [
                "explorer",
                format!("/select,\"{}\"", file.display()).as_str()
            ]
        );
    }

    /// Windows 上的 URL 不能走 `explorer` 的命令行：explorer.exe 在 MAX_PATH
    /// （259）处截断参数，percent-encoded 的 issue URL 会被切在 `%XX` 中间
    /// （GitHub 回 400）。这里断言 Windows 的计划里**根本没有命令行**。
    #[test]
    fn windows_hands_long_urls_to_the_shell_not_to_explorer() {
        let url = long_url();
        assert!(
            url.len() > 259,
            "样本必须超过 explorer 的截断点：{}",
            url.len()
        );
        assert_eq!(
            url_open_plan(Platform::Windows, &url),
            UrlPlan::Shell(url.clone()),
            "Windows 必须把 URL 原样交给 ShellExecuteW"
        );
    }

    /// macOS / Linux 把 URL 当成**一个**进程参数传下去：不经 shell 解释，
    /// `&`、`=`、`?` 和 `%XX` 都原样到达，也不会被命令行截断。
    #[test]
    fn macos_and_linux_pass_the_whole_url_as_a_single_argument() {
        let url = long_url();
        for (platform, program) in [
            (Platform::MacOs, "/usr/bin/open"),
            (Platform::Linux, "xdg-open"),
        ] {
            let UrlPlan::Command(plan) = url_open_plan(platform, &url) else {
                panic!("{platform:?} 应该走命令行");
            };
            assert_eq!(plan[0][0], program, "{platform:?} 的第一个候选");
            assert_eq!(
                plan[0].last(),
                Some(&OsString::from(url.clone())),
                "{platform:?} 必须收到完整 URL"
            );
            assert!(
                plan.iter().flatten().all(|arg| arg != "explorer"),
                "{platform:?} 不该调用 explorer"
            );
        }
    }

    /// 1800 字符的 issue 风格 URL：尾部是 `%XX` 转义，专门用来抓「切在 `%` 后」。
    fn long_url() -> String {
        let mut url = String::from("https://github.com/eclipse005/OneAsr/issues/new?title=t&body=");
        while url.len() < 1800 {
            url.push_str("%E4%B8%AD");
        }
        url
    }

    #[test]
    fn open_dir_uses_the_platform_opener() {
        let dir = sample();
        assert_eq!(
            render(&open_dir_plan(Platform::MacOs, &dir))[0][0],
            "/usr/bin/open"
        );
        assert_eq!(
            render(&open_dir_plan(Platform::Windows, &dir))[0][0],
            "explorer"
        );
        assert_eq!(
            render(&open_dir_plan(Platform::Linux, &dir))[0][0],
            "xdg-open"
        );
    }

    fn sample() -> PathBuf {
        std::env::temp_dir().join("oneasr-shell").join("clip.srt")
    }

    fn render(plan: &[Vec<OsString>]) -> Vec<Vec<String>> {
        plan.iter()
            .map(|argv| {
                argv.iter()
                    .map(|arg| arg.to_string_lossy().into_owned())
                    .collect()
            })
            .collect()
    }
}

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use oneasr_core::model::resolve_app_root_dir;

const MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;

const LOG_FILE_NAME: &str = "oneasr-error.log";
static WRITE_LOCK: Mutex<()> = Mutex::new(());
static SESSION_CONTEXT: OnceLock<Mutex<SessionContext>> = OnceLock::new();

#[derive(Default)]
struct SessionContext {
    text: String,
    included_bytes: usize,
}

fn session_context() -> &'static Mutex<SessionContext> {
    SESSION_CONTEXT.get_or_init(|| Mutex::new(SessionContext::default()))
}

fn lock_session_context() -> std::sync::MutexGuard<'static, SessionContext> {
    session_context()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
}

pub fn set_session_context(section: &str, details: impl AsRef<str>) {
    let mut context = lock_session_context();
    if !context.text.is_empty() {
        context.text.push('\n');
    }
    context.text.push_str(section);
    context.text.push_str(":\n");
    context.text.push_str(details.as_ref());
    context.text.push('\n');
}

fn append_problem(level: &str, msg: &str) -> std::io::Result<PathBuf> {
    let mut session = lock_session_context();
    let context = session.text[session.included_bytes..].to_string();
    let body = if context.is_empty() {
        msg.to_string()
    } else {
        format!("diagnostic context:\n{context}\n{msg}")
    };
    let result = append_raw(level, &body);
    if result.is_ok() {
        session.included_bytes = session.text.len();
    }
    result
}

pub fn log_path() -> PathBuf {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| resolve_app_root_dir().join(LOG_FILE_NAME))
        .clone()
}

fn fallback_log_path() -> PathBuf {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| {
        let primary = log_path();
        let base = oneasr_core::paths::log_fallback_base().unwrap_or_else(std::env::temp_dir);
        let data_path = base.join(LOG_FILE_NAME);
        if data_path != primary {
            return data_path;
        }
        std::env::temp_dir().join(LOG_FILE_NAME)
    })
    .clone()
}

fn primary_accepts_writes(path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    OpenOptions::new().create(true).append(true).open(path)?;
    Ok(())
}

pub fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "<unknown>".into());
        let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "Box<dyn Any>".into()
        };
        let thread = std::thread::current();
        let name = thread.name().unwrap_or("<unnamed>");

        let backtrace = std::backtrace::Backtrace::force_capture();
        let body = format!(
            "PANIC thread={name}\n  location: {location}\n  message: {payload}\n  backtrace:\n{backtrace}"
        );
        let _ = append_problem("PANIC", &body);
        previous(info);
    }));
}

pub fn log_session_start() {
    let ver = env!("CARGO_PKG_VERSION");
    let exe = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "<unknown>".into());
    let root = resolve_app_root_dir();
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    {
        let mut context = lock_session_context();
        context.text.clear();
        context.included_bytes = 0;
    }
    set_session_context(
        "session",
        format!(
            "OneAsr {ver}\n  pid: {}\n  exe: {exe}\n  app_root: {}\n  data_root: {}\n  os: {os}/{arch}",
            std::process::id(),
            root.display(),
            oneasr_core::paths::data_root_log_line()
        ),
    );
}

pub fn log_warn(msg: impl AsRef<str>) {
    let _ = append_problem("WARN", msg.as_ref());
}

#[cfg(windows)]
fn stamp() -> String {
    use windows::Win32::Foundation::SYSTEMTIME;
    use windows::Win32::System::SystemInformation::GetLocalTime;

    let st: SYSTEMTIME = unsafe { GetLocalTime() };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond, st.wMilliseconds
    )
}

#[cfg(not(windows))]
fn stamp() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let d = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    format!("{}.{:03}", d.as_secs(), d.subsec_millis())
}

fn append_raw(level: &str, msg: &str) -> std::io::Result<PathBuf> {
    let _guard = match WRITE_LOCK.lock() {
        Ok(g) => g,
        Err(e) => {
            static WARNED: std::sync::Once = std::sync::Once::new();
            WARNED.call_once(|| {
                eprintln!("oneasr crashlog: WRITE_LOCK poisoned ({e}); continuing");
            });
            e.into_inner()
        }
    };

    let msg = oneasr_core::paths::redact_home(msg);
    let primary = log_path();

    match primary_accepts_writes(&primary) {
        Ok(()) => match write_entry(&primary, level, &msg) {
            Ok(()) => Ok(primary),
            Err(primary_err) => write_fallback(primary, primary_err, level, &msg),
        },
        Err(primary_err) => write_fallback(primary, primary_err, level, &msg),
    }
}

fn write_fallback(
    primary: PathBuf,
    primary_err: std::io::Error,
    level: &str,
    msg: &str,
) -> std::io::Result<PathBuf> {
    let fallback = fallback_log_path();

    if fallback == primary {
        return Err(primary_err);
    }

    static MARKED: std::sync::Once = std::sync::Once::new();
    MARKED.call_once(|| {
        let marker = format!(
            "primary log unavailable, falling back\n  primary: {}\n  error: {primary_err}",
            primary.display()
        );
        let _ = write_entry(&fallback, "WARN", &marker);
    });
    write_entry(&fallback, level, msg)?;
    Ok(fallback)
}

fn write_entry(path: &Path, level: &str, msg: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    rotate_if_needed(path)?;

    let mut f = OpenOptions::new().create(true).append(true).open(path)?;
    writeln!(f, "---- [{}] {} ----", stamp(), level)?;
    for line in msg.lines() {
        writeln!(f, "{line}")?;
    }
    writeln!(f)?;
    f.flush()?;
    Ok(())
}

fn rotate_if_needed(path: &std::path::Path) -> std::io::Result<()> {
    let meta = match fs::metadata(path) {
        Ok(m) => m,
        Err(_) => return Ok(()),
    };
    if meta.len() < MAX_LOG_BYTES {
        return Ok(());
    }
    let old = path.with_extension("log.old");
    let _ = fs::remove_file(&old);
    let _ = fs::rename(path, &old);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{stamp, write_entry};
    use std::fs;

    #[cfg(windows)]
    #[test]
    fn stamp_matches_log_format() {
        let s = stamp();
        assert_eq!(s.len(), 23, "stamp() produced {s:?}");
        let bytes = s.as_bytes();
        let expect = b"0000-00-00 00:00:00.000";
        for (i, &b) in bytes.iter().enumerate() {
            let want = expect[i];
            if want == b'0' {
                assert!(b.is_ascii_digit(), "pos {i}: digit expected in {s:?}");
            } else {
                assert_eq!(b, want, "pos {i}: separator mismatch in {s:?}");
            }
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn epoch_stamp_matches_log_format() {
        let s = stamp();
        let (seconds, milliseconds) = s.split_once('.').expect("missing milliseconds");
        assert!(!seconds.is_empty(), "missing seconds in {s:?}");
        assert!(
            seconds.bytes().all(|b| b.is_ascii_digit()),
            "non-digit seconds in {s:?}"
        );
        assert_eq!(milliseconds.len(), 3, "milliseconds precision in {s:?}");
        assert!(
            milliseconds.bytes().all(|b| b.is_ascii_digit()),
            "non-digit milliseconds in {s:?}"
        );
    }

    #[test]
    fn write_entry_appends_and_creates_parents() {
        let dir = std::env::temp_dir().join(format!("oneasr-crashlog-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("nested").join("test.log");

        write_entry(&path, "INFO", "first").unwrap();
        write_entry(&path, "ERROR", "second\nline2").unwrap();

        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(text.matches("---- [").count(), 2, "{text}");
        assert!(text.contains("first"), "{text}");
        assert!(text.contains("line2"), "{text}");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn primary_probe_matches_write_entry() {
        let dir =
            std::env::temp_dir().join(format!("oneasr-crashlog-probe-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("nested").join("probe.log");

        super::primary_accepts_writes(&path).expect("nested parent must be creatable");

        super::write_entry(&path, "INFO", "probe").unwrap();
        assert!(fs::read_to_string(&path).unwrap().contains("probe"));

        let blocker = dir.join("blocker");
        fs::write(&blocker, b"x").unwrap();
        assert!(
            super::primary_accepts_writes(&blocker.join("under-file.log")).is_err(),
            "a file cannot host a log directory"
        );

        let _ = fs::remove_dir_all(&dir);
    }
}

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use oneasr_core::model::resolve_app_root_dir;

const MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;

const LOG_FILE_NAME: &str = "oneasr-error.log";
const TASK_JOURNAL_PREFIX: &str = "oneasr-task-";
const TASK_JOURNAL_SUFFIX: &str = ".pending";

/// 成功任务留下的**唯一一份**过程记录，每次滚动覆盖。
///
/// 成功与失败的区别是「报没报出来」，而不是「有没有问题」：识别只覆盖了半条
/// 音轨、后半段全部返回空文本，这类事故是**静默完成**的——错误日志里一个字都
/// 没有。于是「完成后内容缺失」的报告只剩这里能拿证据。固定名字、下次任务覆盖：
/// 留证据，但不像按任务命名那样越积越多。
const LAST_JOURNAL_NAME: &str = "oneasr-task-last.log";

/// `ONEASR_KEEP_JOURNAL=1` 给**这一趟**成功任务另存一份 `.log`（按任务留档）。
/// 默认 off：成功任务只滚动覆盖 [`LAST_JOURNAL_NAME`]，不按任务累积。
fn keep_journal() -> bool {
    std::env::var_os("ONEASR_KEEP_JOURNAL").is_some_and(|v| !v.is_empty() && v != "0")
}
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

/// 当前 ASR 任务的临时记录。成功时滚成一份日志（默认 [`LAST_JOURNAL_NAME`]，
/// `ONEASR_KEEP_JOURNAL=1` 时按任务另存）；失败/进程中断时先并入错误日志，
/// 同一个「最近一份」也照样滚过去，所以它总是**最近一次**任务的过程记录。
pub struct TaskJournal {
    path: PathBuf,
    file: Option<File>,
}

impl TaskJournal {
    pub fn begin(task_id: &str, details: &str) -> std::io::Result<Self> {
        let dir = oneasr_core::paths::data_dir();
        let path = dir.join(format!(
            "{TASK_JOURNAL_PREFIX}{}{TASK_JOURNAL_SUFFIX}",
            std::process::id()
        ));
        Self::begin_at(path, task_id, details)
    }

    fn begin_at(path: PathBuf, task_id: &str, details: &str) -> std::io::Result<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&path)?;
        // PID 文件名避免进程间重名；文件锁可区分已退出的旧任务和仍在运行的实例。
        file.try_lock()
            .map_err(|error| std::io::Error::other(error.to_string()))?;
        file.set_len(0)?;
        file.seek(SeekFrom::Start(0))?;

        let mut journal = Self {
            path,
            file: Some(file),
        };
        let header = format!(
            "OneAsr {} task journal\n  pid: {}\n  task: {task_id}\n{details}",
            env!("CARGO_PKG_VERSION"),
            std::process::id()
        );
        if let Err(error) = journal.record(&header) {
            journal.remove_file();
            return Err(error);
        }
        Ok(journal)
    }

    pub fn record(&mut self, msg: impl AsRef<str>) -> std::io::Result<()> {
        let file = self
            .file
            .as_mut()
            .ok_or_else(|| std::io::Error::other("task journal is already closed"))?;
        let msg = oneasr_core::paths::redact_home(msg.as_ref());
        writeln!(file, "---- [{}] ----", stamp())?;
        for line in msg.lines() {
            writeln!(file, "{line}")?;
        }
        writeln!(file)?;
        file.sync_data()
    }

    pub fn complete(self) {
        let per_task = keep_journal();
        match self.finish(per_task) {
            Ok(path) => {
                // 滚动的那一份不写 INFO：成功任务不该往错误日志里加字。
                if per_task {
                    log_info(format!("task journal kept: {}", path.display()));
                }
            }
            Err(error) => log_warn(format!("task journal keep failed: {error}")),
        }
    }

    /// 成功收尾：`keep_per_task` 为真时按任务另存 `.log`，否则滚动覆盖
    /// [`LAST_JOURNAL_NAME`]。写成功标记失败不改变结局。
    fn finish(mut self, keep_per_task: bool) -> std::io::Result<PathBuf> {
        // 若写入成功标记后清理被中断，恢复时只删除记录，不报成任务崩溃。
        let _ = self.record("task completed successfully");
        let kept = if keep_per_task {
            self.path.with_extension("log")
        } else {
            rolling_path(&self.path)
        };
        self.keep_as(kept)
    }

    pub fn promote_failure(self, summary: &str) -> std::io::Result<()> {
        self.promote_failure_with(summary, |body| append_problem("ERROR", body))
    }

    /// `promote_failure` 的本体：`append` 是写入错误日志的那一步。
    ///
    /// 单测把它换成一个临时文件，否则这一步会往真实的 `oneasr-error.log` 里写字。
    fn promote_failure_with(
        mut self,
        summary: &str,
        append: impl FnOnce(&str) -> std::io::Result<PathBuf>,
    ) -> std::io::Result<()> {
        self.record(summary)?;
        let mut contents = String::new();
        if let Some(file) = self.file.as_mut() {
            file.flush()?;
            file.seek(SeekFrom::Start(0))?;
            file.read_to_string(&mut contents)?;
        }
        let result = append(&format!("task failed; promoted task journal:\n{contents}"));
        match result {
            Ok(_) => {
                // 失败的那份也滚到同一个「最近一份」上：错误日志里已经有全文，
                // 但「反馈问题」读的是这个文件——留着一份旧的成功任务在那里，
                // 会让报障自带的日志和问题对不上。
                let kept = rolling_path(&self.path);
                let _ = self.keep_as(kept);
                Ok(())
            }
            Err(error) => Err(error),
        }
    }

    /// 关闭文件句柄后把 `.pending` 改名成 `kept`；同名旧文件先删掉。
    fn keep_as(mut self, kept: PathBuf) -> std::io::Result<PathBuf> {
        drop(self.file.take());
        let _ = fs::remove_file(&kept);
        fs::rename(&self.path, &kept)?;
        Ok(kept)
    }

    fn remove_file(self) {
        let Self { path, file } = self;
        drop(file);
        let _ = fs::remove_file(path);
    }
}

/// 把 `.pending` 换成同目录下的滚动日志名。
fn rolling_path(journal_path: &Path) -> PathBuf {
    journal_path.with_file_name(LAST_JOURNAL_NAME)
}

/// 上次进程在不法退出时留下的 `.pending`：能拿到锁的才是真中断了。
pub fn recover_interrupted_task_journals() {
    let dir = oneasr_core::paths::data_dir();
    let Ok(entries) = fs::read_dir(&dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if !name.starts_with(TASK_JOURNAL_PREFIX) || !name.ends_with(TASK_JOURNAL_SUFFIX) {
            continue;
        }
        let Ok(mut file) = OpenOptions::new().read(true).write(true).open(&path) else {
            continue;
        };
        // 仍在运行的 OneAsr 会持有文件锁；只有已解锁的记录才按中断任务处理。
        if file.try_lock().is_err() {
            continue;
        }
        let mut contents = String::new();
        if file.read_to_string(&mut contents).is_err() {
            continue;
        }
        let completed = contents.contains("task completed successfully");
        let recorded = contents.trim().is_empty()
            || completed
            || append_problem(
                "ERROR",
                &format!(
                    "previous process ended while an ASR task was active\n  journal: {}\n{contents}",
                    path.display()
                ),
            )
            .is_ok();
        drop(file);
        if recorded {
            let _ = fs::remove_file(path);
        }
    }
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

/// 只在用户显式要了按任务留档（`ONEASR_KEEP_JOURNAL=1`）时用：正常成功路径
/// 不往错误日志里加字。
pub fn log_info(msg: impl AsRef<str>) {
    let _ = append_problem("INFO", msg.as_ref());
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
    use super::{TaskJournal, stamp, write_entry};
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

    /// 成功任务的临时过程记录必须变成**唯一一份**滚动日志：
    /// 「完成但内容缺失」这类事故只在它里面留下线索（错误日志一片空白），
    /// 而它自身不能越积越多。
    #[test]
    fn successful_task_journal_becomes_the_single_rolling_log() {
        let dir =
            std::env::temp_dir().join(format!("oneasr-task-journal-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("oneasr-task-test.pending");
        let mut journal = TaskJournal::begin_at(path.clone(), "task-test", "file: input.wav")
            .expect("temporary task journal should open");
        journal.record("plan: duration=2700.0s chunks=49").unwrap();

        assert!(path.exists(), "journal should exist while the task runs");
        let kept = journal.finish(false).expect("successful finish");

        assert!(!path.exists(), ".pending name should be gone");
        assert_eq!(
            kept.file_name().and_then(|n| n.to_str()),
            Some("oneasr-task-last.log"),
            "成功任务滚到固定名字上"
        );
        let text = fs::read_to_string(&kept).unwrap();
        assert!(text.contains("file: input.wav"), "{text}");
        assert!(text.contains("chunks=49"), "{text}");
        assert!(text.contains("task completed successfully"), "{text}");

        // 第二次成功任务覆盖它，而不是再留一份。
        let next = TaskJournal::begin_at(path.clone(), "task-test", "file: other.wav")
            .expect("temp journal should open");
        next.finish(false).expect("successful finish");
        let logs = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| {
                let name = e.file_name();
                let name = name.to_string_lossy();
                name.starts_with("oneasr-task-") && name.ends_with(".log")
            })
            .count();
        assert_eq!(logs, 1, "只该留一份滚动日志");
        let text = fs::read_to_string(&kept).unwrap();
        assert!(text.contains("other.wav"), "{text}");
        assert!(!text.contains("input.wav"), "旧任务内容应被覆盖: {text}");

        let _ = fs::remove_dir_all(&dir);
    }

    /// `ONEASR_KEEP_JOURNAL=1` 的语义不变：按任务另存一份 `.log`。
    #[test]
    fn keep_journal_flag_saves_one_file_per_task() {
        let dir =
            std::env::temp_dir().join(format!("oneasr-task-journal-keep-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("oneasr-task-test.pending");
        let mut journal = TaskJournal::begin_at(path.clone(), "task-test", "file: input.wav")
            .expect("temporary task journal should open");
        journal.record("chunk 1/2").unwrap();

        let kept = journal.finish(true).expect("keep should succeed");
        assert!(!path.exists(), "pending name should be gone");
        assert!(
            kept.exists(),
            "kept journal should exist at {}",
            kept.display()
        );
        assert_eq!(
            kept.file_name().and_then(|n| n.to_str()),
            Some("oneasr-task-test.log"),
            "按任务留档时名字跟着任务走"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    /// 失败任务并入错误日志之后，同一份也滚到「最近一份」上，否则「反馈问题」
    /// 读到的旧日志会和用户报的问题对不上。
    #[test]
    fn failed_task_journal_promotes_and_rolls_to_the_last_log() {
        let dir = std::env::temp_dir().join(format!(
            "oneasr-task-journal-failure-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("oneasr-task-test.pending");
        let mut journal = TaskJournal::begin_at(path.clone(), "task-test", "file: input.wav")
            .expect("temporary task journal should open");
        journal.record("plan: chunks=3").unwrap();

        // 真实的 promote_failure 会往 oneasr-error.log 里写，这里换成临时文件：
        // 要测的是「并入之后也滚动」，不是日志文件本身。
        let error_log = dir.join("fake-error.log");
        journal
            .promote_failure_with("task failed: task-test\n  error: boom\n", |body| {
                write_entry(&error_log, "ERROR", body)?;
                Ok(error_log.clone())
            })
            .expect("promotion should succeed");

        assert!(!path.exists(), ".pending 应已滚走");
        let rolled = dir.join("oneasr-task-last.log");
        assert!(rolled.exists(), "失败任务也要滚到固定名字上");
        let text = fs::read_to_string(&rolled).unwrap();
        assert!(text.contains("file: input.wav"), "{text}");
        assert!(text.contains("error: boom"), "{text}");
        let logged = fs::read_to_string(&error_log).unwrap();
        assert!(logged.contains("promoted task journal"), "{logged}");
        assert!(logged.contains("plan: chunks=3"), "{logged}");

        let _ = fs::remove_dir_all(&dir);
    }
}

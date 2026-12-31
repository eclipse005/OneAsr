use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::catalog::{ModelDownloadFile, ModelId, model_definition};

use super::http::{
    content_length_total, content_range_start, discard_part, download_client, initial_bytes,
    is_success, modelscope_request, retry_backoff, sleep_cancellable, trace_download,
};
use super::ready::file_meets_ready_threshold;
#[cfg(test)]
use super::ready::probe_writable;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadState {
    Idle,
    Downloading,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone)]
pub struct DownloadProgress {
    pub state: DownloadState,
    pub model_id: ModelId,

    pub model_dir: PathBuf,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub speed_bytes_per_sec: u64,
    pub message: String,
}

impl DownloadProgress {
    pub fn percent(&self) -> f32 {
        if self.total_bytes == 0 {
            return 0.0;
        }
        ((self.downloaded_bytes as f64 / self.total_bytes as f64) * 100.0).clamp(0.0, 100.0) as f32
    }
}

#[derive(Debug, Clone)]
pub enum DownloadOutcome {
    Completed {
        model_dir: PathBuf,
    },
    Cancelled {
        downloaded_bytes: u64,
        total_bytes: u64,
    },
    Failed {
        message: String,
        downloaded_bytes: u64,
        total_bytes: u64,
    },
}

#[derive(Clone)]
pub struct DownloadHandle {
    pub model_id: ModelId,
    pub model_dir: PathBuf,
    cancel: Arc<AtomicBool>,
}

impl DownloadHandle {
    pub fn new(model_id: ModelId, model_dir: PathBuf) -> Self {
        Self {
            model_id,
            model_dir,
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

pub(crate) struct RemoteAssetFile {
    pub(crate) file_name: String,
    pub(crate) url: String,
    pub(crate) expected_size: u64,
    pub(crate) sha256: &'static str,
}

impl From<&ModelDownloadFile> for RemoteAssetFile {
    fn from(file: &ModelDownloadFile) -> Self {
        Self {
            file_name: file.file_name.clone(),
            url: file.url.clone(),
            expected_size: file.expected_size,
            sha256: file.sha256,
        }
    }
}

pub(crate) enum AssetDownloadOutcome {
    Completed,
    Cancelled,
    Failed {
        message: String,
        downloaded_bytes: u64,
        total_bytes: u64,
    },
}

fn initial_asset_bytes(files: &[RemoteAssetFile], dest_dir: &Path) -> (u64, u64) {
    let mut downloaded = 0_u64;
    let mut total = 0_u64;
    for file in files {
        let target = dest_dir.join(&file.file_name);
        let part = dest_dir.join(format!("{}.part", file.file_name.replace('/', "_")));
        let have = if target.is_file() {
            match std::fs::metadata(&target) {
                Ok(meta) if meta.len() == file.expected_size => meta.len(),
                _ => 0,
            }
        } else {
            let part_len = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
            if part_len > file.expected_size {
                0
            } else {
                part_len
            }
        };
        downloaded = downloaded.saturating_add(have);
        total = total.saturating_add(file.expected_size);
    }
    (downloaded, total)
}

/// 通用 ModelScope 断点续传 + SHA-256 校验 + 原子落盘下载循环（模型与内置字体共用）。
pub(crate) fn download_resumable_files(
    files: &[RemoteAssetFile],
    dest_dir: &Path,
    cancel: &AtomicBool,
    emit_interval_sec: f64,
    mut on_progress: impl FnMut(u64, u64, u64, &str),
) -> AssetDownloadOutcome {
    if let Err(e) = std::fs::create_dir_all(dest_dir) {
        return AssetDownloadOutcome::Failed {
            message: e.to_string(),
            downloaded_bytes: 0,
            total_bytes: 0,
        };
    }

    let (downloaded_bytes, total_bytes) = initial_asset_bytes(files, dest_dir);

    let client = match download_client() {
        Ok(c) => c,
        Err(e) => {
            return AssetDownloadOutcome::Failed {
                message: e,
                downloaded_bytes,
                total_bytes,
            };
        }
    };

    let mut ctx = FileDownloadCtx {
        client,
        cancel,
        on_progress: &mut on_progress,
        emit_interval_sec,
        downloaded_bytes,
        total_bytes,
        last_speed_mark: Instant::now(),
        last_speed_bytes: downloaded_bytes,
    };
    ctx.emit(0, "starting");

    for file in files {
        if ctx.cancelled() {
            return AssetDownloadOutcome::Cancelled;
        }

        let target = dest_dir.join(&file.file_name);
        let part_path = dest_dir.join(format!("{}.part", file.file_name.replace('/', "_")));

        if target.is_file() {
            if file_meets_ready_threshold(&target, file.expected_size) {
                continue;
            }
            let _ = std::fs::remove_file(&target);
        }

        if let Some(parent) = target.parent()
            && let Err(e) = std::fs::create_dir_all(parent)
        {
            return ctx.failed_asset(e.to_string());
        }

        let mut attempt = 1_u32;
        loop {
            match download_one_file(&mut ctx, file, &target, &part_path) {
                Ok(()) => break,
                Err(FileDownloadError::Cancelled) => return AssetDownloadOutcome::Cancelled,
                Err(FileDownloadError::Permanent(message)) => {
                    return ctx.failed_asset(format!("{}: {message}", file.file_name));
                }
                Err(FileDownloadError::Transient(message)) if attempt < MAX_FILE_ATTEMPTS => {
                    trace_download(&format!(
                        "{} transient failure (attempt {attempt}/{MAX_FILE_ATTEMPTS}): {message}",
                        file.file_name
                    ));
                    if !sleep_cancellable(ctx.cancel, retry_backoff(attempt)) {
                        return AssetDownloadOutcome::Cancelled;
                    }
                    attempt += 1;
                }
                Err(FileDownloadError::Transient(message)) => {
                    return ctx.failed_asset(crate::i18n::dl_file_retries_exhausted(
                        &file.file_name,
                        &message,
                        MAX_FILE_ATTEMPTS,
                    ));
                }
            }
        }
    }

    let (downloaded_bytes, total_bytes) = (ctx.downloaded_bytes, ctx.total_bytes);
    let bad: Vec<String> = files
        .iter()
        .filter_map(|f| {
            let path = dest_dir.join(&f.file_name);
            if file_meets_ready_threshold(&path, f.expected_size) {
                return None;
            }
            let actual = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            Some(crate::i18n::dl_size_mismatch(
                &f.file_name,
                actual,
                f.expected_size,
            ))
        })
        .collect();
    if !bad.is_empty() {
        return AssetDownloadOutcome::Failed {
            message: crate::i18n::dl_files_missing(&bad.join(", ")),
            downloaded_bytes,
            total_bytes,
        };
    }

    AssetDownloadOutcome::Completed
}

pub fn download_model(
    handle: &DownloadHandle,
    mut on_progress: impl FnMut(DownloadProgress),
) -> DownloadOutcome {
    let id = handle.model_id;
    let definition = model_definition(id);
    let model_dir = handle.model_dir.clone();
    let cancel = Arc::clone(&handle.cancel);
    let files: Vec<RemoteAssetFile> = definition
        .download_files
        .iter()
        .map(RemoteAssetFile::from)
        .collect();

    let (init_downloaded, init_total) = initial_bytes(&definition, &model_dir);
    let mut last_downloaded = init_downloaded;
    let mut last_total = init_total;

    let outcome = download_resumable_files(
        &files,
        &model_dir,
        &cancel,
        0.35,
        |downloaded_bytes, total_bytes, speed_bytes_per_sec, message| {
            last_downloaded = downloaded_bytes;
            last_total = total_bytes;
            on_progress(DownloadProgress {
                state: DownloadState::Downloading,
                model_id: id,
                model_dir: model_dir.clone(),
                downloaded_bytes,
                total_bytes,
                speed_bytes_per_sec,
                message: message.to_string(),
            });
        },
    );

    match outcome {
        AssetDownloadOutcome::Completed => {
            crate::asr::invalidate_model_check(&model_dir);
            DownloadOutcome::Completed { model_dir }
        }
        AssetDownloadOutcome::Cancelled => DownloadOutcome::Cancelled {
            downloaded_bytes: last_downloaded,
            total_bytes: last_total,
        },
        AssetDownloadOutcome::Failed {
            message,
            downloaded_bytes,
            total_bytes,
        } => DownloadOutcome::Failed {
            message,
            downloaded_bytes,
            total_bytes,
        },
    }
}

pub(super) struct FileDownloadCtx<'a> {
    client: &'a reqwest::blocking::Client,
    cancel: &'a AtomicBool,
    on_progress: &'a mut dyn FnMut(u64, u64, u64, &str),
    emit_interval_sec: f64,
    downloaded_bytes: u64,
    total_bytes: u64,
    last_speed_mark: Instant,
    last_speed_bytes: u64,
}

impl FileDownloadCtx<'_> {
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    fn failed_asset(&self, message: impl Into<String>) -> AssetDownloadOutcome {
        AssetDownloadOutcome::Failed {
            message: message.into(),
            downloaded_bytes: self.downloaded_bytes,
            total_bytes: self.total_bytes,
        }
    }

    fn emit(&mut self, speed: u64, message: &str) {
        (self.on_progress)(self.downloaded_bytes, self.total_bytes, speed, message);
    }

    fn add_written(&mut self, n: u64, file_name: &str) {
        self.downloaded_bytes = self.downloaded_bytes.saturating_add(n);

        if self.downloaded_bytes > self.total_bytes {
            self.total_bytes = self.downloaded_bytes;
        }
        let elapsed = self.last_speed_mark.elapsed().as_secs_f64();
        if elapsed >= self.emit_interval_sec {
            let speed = ((self.downloaded_bytes.saturating_sub(self.last_speed_bytes) as f64)
                / elapsed)
                .round() as u64;
            self.last_speed_mark = Instant::now();
            self.last_speed_bytes = self.downloaded_bytes;
            self.emit(speed, file_name);
        }
    }

    pub(super) fn subtract(&mut self, n: u64) {
        self.downloaded_bytes = self.downloaded_bytes.saturating_sub(n);
        self.last_speed_bytes = self.last_speed_bytes.saturating_sub(n);
    }

    fn reconcile_total(&mut self, file: &RemoteAssetFile, remote_total: u64) {
        let other = self.total_bytes.saturating_sub(file.expected_size);
        self.total_bytes = other.saturating_add(remote_total.max(file.expected_size));
    }
}

#[derive(Debug)]
pub(super) enum FileDownloadError {
    Cancelled,

    Transient(String),

    Permanent(String),
}

const MAX_FILE_ATTEMPTS: u32 = 3;

pub(super) const READ_IDLE_TIMEOUT: Duration = Duration::from_secs(60);

fn download_one_file(
    ctx: &mut FileDownloadCtx<'_>,
    file: &RemoteAssetFile,
    target: &Path,
    part_path: &Path,
) -> Result<(), FileDownloadError> {
    let expected = file.expected_size;
    let mut part_bytes = std::fs::metadata(part_path).map(|m| m.len()).unwrap_or(0);

    if part_bytes > expected {
        let _ = std::fs::remove_file(part_path);
        part_bytes = 0;
    }

    if part_bytes == expected {
        match sha256_matches(part_path, file.sha256) {
            Ok(true) => return finish_part_file(part_path, target),
            Ok(false) => {
                discard_part(ctx, part_path, part_bytes, expected);
                part_bytes = 0;
            }
            Err(e) => return Err(FileDownloadError::Transient(e.to_string())),
        }
    }

    let mut response = modelscope_request(ctx.client, &file.url, part_bytes)
        .send()
        .map_err(|e| FileDownloadError::Transient(e.to_string()))?;

    if response.status() == reqwest::StatusCode::OK && part_bytes > 0 {
        discard_part(ctx, part_path, part_bytes, expected);
        part_bytes = 0;
        response = modelscope_request(ctx.client, &file.url, 0)
            .send()
            .map_err(|e| FileDownloadError::Transient(e.to_string()))?;
    }

    if response.status() == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
        discard_part(ctx, part_path, part_bytes, expected);
        return Err(FileDownloadError::Transient(
            crate::i18n::dl_resume_rejected(),
        ));
    }

    if !is_success(response.status()) {
        let status = response.status();
        let message = format!("HTTP {status}");

        let permanent = status.is_client_error()
            && status != reqwest::StatusCode::REQUEST_TIMEOUT
            && status != reqwest::StatusCode::TOO_MANY_REQUESTS;
        return Err(if permanent {
            FileDownloadError::Permanent(message)
        } else {
            FileDownloadError::Transient(message)
        });
    }

    if part_bytes > 0 {
        match content_range_start(&response) {
            Some(start) if start == part_bytes => {}
            _ => {
                discard_part(ctx, part_path, part_bytes, expected);
                return Err(FileDownloadError::Transient(
                    crate::i18n::dl_resume_offset_invalid(),
                ));
            }
        }
    }

    if let Some(remote_total) = content_length_total(&response, part_bytes) {
        ctx.reconcile_total(file, remote_total);
    }

    let mut output = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(part_path)
        .map_err(|e| FileDownloadError::Permanent(e.to_string()))?;

    let mut buf = vec![0_u8; 64 * 1024];
    loop {
        if ctx.cancelled() {
            return Err(FileDownloadError::Cancelled);
        }
        let n = match response.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,

            Err(e) => return Err(FileDownloadError::Transient(e.to_string())),
        };
        output
            .write_all(&buf[..n])
            .map_err(|e| FileDownloadError::Permanent(e.to_string()))?;
        ctx.add_written(n as u64, &file.file_name);
    }
    drop(output);

    let have = std::fs::metadata(part_path).map(|m| m.len()).unwrap_or(0);
    if have != expected {
        if have > expected {
            let _ = std::fs::remove_file(part_path);
            ctx.subtract(have);
        }
        return Err(FileDownloadError::Transient(crate::i18n::dl_incomplete(
            have, expected,
        )));
    }

    match sha256_matches(part_path, file.sha256) {
        Ok(true) => finish_part_file(part_path, target),
        Ok(false) => {
            discard_part(ctx, part_path, have, expected);
            Err(FileDownloadError::Transient(crate::i18n::dl_sha256_reset()))
        }
        Err(e) => Err(FileDownloadError::Transient(e.to_string())),
    }
}

fn sha256_matches(path: &Path, expected_hex: &str) -> std::io::Result<bool> {
    use sha2::{Digest, Sha256};
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();

    let mut buf = vec![0_u8; 1024 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(hex, "{byte:02x}");
    }
    Ok(hex.eq_ignore_ascii_case(expected_hex))
}

fn finish_part_file(part_path: &Path, target: &Path) -> Result<(), FileDownloadError> {
    if let Some(parent) = target.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::rename(part_path, target).map_err(|e| FileDownloadError::Permanent(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn catalog_size_rejects_empty_truncated_and_oversized() {
        let dir = std::env::temp_dir().join(format!("oneasr-ready-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("x.bin");

        assert!(!file_meets_ready_threshold(&path, 1000));

        std::fs::File::create(&path).unwrap();
        assert!(!file_meets_ready_threshold(&path, 1000));

        let mut f = std::fs::File::create(&path).unwrap();
        f.write_all(&[0u8; 100]).unwrap();
        drop(f);
        assert!(!file_meets_ready_threshold(&path, 1000));

        let mut f = std::fs::File::create(&path).unwrap();
        f.write_all(&[0u8; 500]).unwrap();
        drop(f);
        assert!(!file_meets_ready_threshold(&path, 1000));

        let mut f = std::fs::File::create(&path).unwrap();
        f.write_all(&[0u8; 1000]).unwrap();
        drop(f);
        assert!(file_meets_ready_threshold(&path, 1000));

        let mut f = std::fs::File::create(&path).unwrap();
        f.write_all(&[0u8; 1001]).unwrap();
        drop(f);
        assert!(!file_meets_ready_threshold(&path, 1000));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sha256_matches_reads_files_larger_than_one_chunk() {
        use sha2::{Digest, Sha256};
        let dir = std::env::temp_dir().join(format!("oneasr-sha-chunk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("big.bin");

        let content: Vec<u8> = (0..(1024 * 1024 + 1)).map(|i| (i % 251) as u8).collect();
        std::fs::write(&path, &content).unwrap();
        let expected = Sha256::digest(&content)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();

        assert!(sha256_matches(&path, &expected).unwrap());
        assert!(sha256_matches(&path, &expected.to_uppercase()).unwrap());
        assert!(!sha256_matches(&path, &format!("0{expected}")).unwrap());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sha256_matches_lowercase_and_uppercase() {
        let dir = std::env::temp_dir().join(format!("oneasr-sha-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("abc.bin");
        std::fs::write(&path, b"abc").unwrap();

        let known = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(sha256_matches(&path, known).unwrap());
        assert!(sha256_matches(&path, &known.to_uppercase()).unwrap());
        assert!(!sha256_matches(&path, &format!("0{known}")).unwrap());

        std::fs::write(&path, b"abd").unwrap();
        assert!(!sha256_matches(&path, known).unwrap());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sleep_cancellable_honours_cancel_flag() {
        let cancelled = AtomicBool::new(true);
        assert!(!sleep_cancellable(&cancelled, Duration::from_millis(200)));

        let running = AtomicBool::new(false);
        assert!(sleep_cancellable(&running, Duration::from_millis(10)));
    }

    #[test]
    fn probe_writable_creates_dir_and_cleans_up() {
        let dir = std::env::temp_dir().join(format!("oneasr-probe-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        probe_writable(&dir).expect("fresh temp dir must be writable");
        assert!(dir.is_dir());

        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .filter(|n| n.to_string_lossy().starts_with(".oneasr-write-probe"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "probe files left behind: {leftovers:?}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}

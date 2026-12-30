use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Sender};
use std::sync::{Mutex, OnceLock};
use std::thread;

use std::time::{Duration, Instant, SystemTime};

use thiserror::Error;

#[cfg(windows)]
const FFMPEG_NAME: &str = "ffmpeg.exe";
#[cfg(not(windows))]
const FFMPEG_NAME: &str = "ffmpeg";

pub const TARGET_SAMPLE_RATE: u32 = 16_000;
pub const TARGET_CHANNELS: u16 = 1;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const PROBE_WORKERS: usize = 2;

#[derive(Debug, Error)]
pub enum MediaError {
    #[error("ffmpeg not found: expected {0}, or install ffmpeg on PATH")]
    FfmpegMissing(String),
    #[error("bundled ffmpeg is not executable: {0} (chmod +x, or install ffmpeg on PATH)")]
    FfmpegNotExecutable(PathBuf),
    #[error("ffmpeg failed: {0}")]
    FfmpegFailed(String),
    #[error("wav error: {0}")]
    Wav(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("cancelled")]
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FfmpegSource {
    Bundled(PathBuf),

    System(PathBuf),
}

impl FfmpegSource {
    pub fn path(&self) -> &Path {
        match self {
            Self::Bundled(path) | Self::System(path) => path,
        }
    }
}

impl std::fmt::Display for FfmpegSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Bundled(path) => write!(f, "bundled ({})", path.display()),
            Self::System(path) => write!(f, "system ({})", path.display()),
        }
    }
}

pub fn resolve_app_root() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
        && let Some(root) = app_root_from(dir)
    {
        return Some(root);
    }
    if let Ok(cwd) = std::env::current_dir()
        && let Some(root) = app_root_from(&cwd)
    {
        return Some(root);
    }
    None
}

fn app_root_from(start: &Path) -> Option<PathBuf> {
    let mut dir = start.to_path_buf();
    for _ in 0..8 {
        if dir.join("bin").join(FFMPEG_NAME).is_file() {
            return Some(dir);
        }
        if !dir.pop() {
            break;
        }
    }
    None
}

fn resolve_bin_dir() -> Option<PathBuf> {
    resolve_app_root().map(|root| root.join("bin"))
}

pub fn ffmpeg_source() -> Option<FfmpegSource> {
    locate_ffmpeg().ok()
}

fn locate_ffmpeg() -> Result<FfmpegSource, MediaError> {
    let bundled = resolve_bin_dir().map(|dir| dir.join(FFMPEG_NAME));
    let mut not_executable = None;

    if let Some(path) = &bundled
        && path.is_file()
    {
        if ensure_executable(path) {
            return Ok(FfmpegSource::Bundled(path.clone()));
        }
        not_executable = Some(path.clone());
    }

    if let Some(system) = std::env::var_os("PATH").and_then(|var| find_ffmpeg_in_path(&var)) {
        return Ok(FfmpegSource::System(system));
    }

    Err(match not_executable {
        Some(path) => MediaError::FfmpegNotExecutable(path),
        None => MediaError::FfmpegMissing(
            bundled
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| format!("<app>/bin/{FFMPEG_NAME}")),
        ),
    })
}

fn resolve_ffmpeg() -> Result<PathBuf, MediaError> {
    locate_ffmpeg().map(|source| source.path().to_path_buf())
}

fn find_ffmpeg_in_path(path_var: &std::ffi::OsStr) -> Option<PathBuf> {
    std::env::split_paths(path_var)
        .filter(|dir| !dir.as_os_str().is_empty())
        .map(|dir| dir.join(FFMPEG_NAME))
        .find(|candidate| is_executable_file(candidate))
}

fn is_executable_file(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .map(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

#[cfg(unix)]
fn ensure_executable(path: &Path) -> bool {
    if is_executable_file(path) {
        return true;
    }
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = std::fs::metadata(path)
        && meta.is_file()
    {
        let mut perms = meta.permissions();
        perms.set_mode(perms.mode() | 0o755);
        std::fs::set_permissions(path, perms).is_ok()
    } else {
        false
    }
}

#[cfg(not(unix))]
fn ensure_executable(path: &Path) -> bool {
    is_executable_file(path)
}

fn ffmpeg_command(ffmpeg: &Path) -> Command {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut cmd = Command::new(ffmpeg);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

const PROBE_TIMEOUT: Duration = Duration::from_secs(30);

fn run_capture_stderr(cmd: &mut Command, timeout: Duration) -> Option<(bool, String)> {
    match run_capture_stderr_with_cancel(cmd, timeout, &|| false) {
        ProbeOutcome::Finished(ok, stderr) => Some((ok, stderr)),
        ProbeOutcome::Cancelled | ProbeOutcome::Failed => None,
    }
}

enum ProbeOutcome {
    Finished(bool, String),
    Cancelled,
    Failed,
}

fn run_capture_stderr_with_cancel(
    cmd: &mut Command,
    timeout: Duration,
    cancelled: &dyn Fn() -> bool,
) -> ProbeOutcome {
    use std::process::Stdio;

    if cancelled() {
        return ProbeOutcome::Cancelled;
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let Ok(mut child) = cmd.spawn() else {
        return ProbeOutcome::Failed;
    };
    let mut stderr_pipe = child.stderr.take();
    let reader = thread::spawn(move || {
        let mut buf = String::new();
        if let Some(pipe) = stderr_pipe.as_mut() {
            let _ = pipe.read_to_string(&mut buf);
        }
        buf
    });

    let deadline = Instant::now() + timeout;
    let outcome = loop {
        if cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        match child.try_wait() {
            Ok(Some(status)) => break Some(status.success()),
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => thread::sleep(Duration::from_millis(50)),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let stderr = reader.join().unwrap_or_default();
    if cancelled() {
        return ProbeOutcome::Cancelled;
    }
    match outcome {
        Some(ok) => ProbeOutcome::Finished(ok, stderr),
        None => ProbeOutcome::Failed,
    }
}

const KSDATAFORMAT_SUBTYPE_PCM: [u8; 16] = [
    0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71,
];

/// 解析并严格校验紧凑 16kHz 单声道 s16le WAV 的 `(data_offset, num_samples)`。
/// 显式校验物理 `block_align == 2`（拒绝 `WAVE_FORMAT_EXTENSIBLE` 的 16-valid-bits-in-32），
/// 跳过非音频块与 RIFF 奇字节填充，并拒绝截断的 `data` 块。
pub(crate) fn read_packed_pcm16_mono_span(path: &Path) -> Result<(u64, u64), MediaError> {
    use std::io::{Seek, SeekFrom};
    let mut file = std::fs::File::open(path)
        .map_err(|e| MediaError::Wav(format!("open {}: {e}", path.display())))?;
    let file_len = file
        .metadata()
        .map_err(|e| MediaError::Wav(format!("stat {}: {e}", path.display())))?
        .len();
    if file_len < 12 {
        return Err(MediaError::Wav(format!(
            "wav too short: {}",
            path.display()
        )));
    }
    let mut riff = [0u8; 12];
    file.read_exact(&mut riff)
        .map_err(|e| MediaError::Wav(format!("read riff {}: {e}", path.display())))?;
    if &riff[0..4] != b"RIFF" || &riff[8..12] != b"WAVE" {
        return Err(MediaError::Wav(format!(
            "not a RIFF/WAVE file: {}",
            path.display()
        )));
    }

    let mut pos = 12u64;
    let mut fmt_ok = false;
    let mut data_span: Option<(u64, u64)> = None;
    let mut hdr = [0u8; 8];
    while pos.saturating_add(8) <= file_len {
        file.seek(SeekFrom::Start(pos))
            .map_err(|e| MediaError::Wav(format!("seek {}: {e}", path.display())))?;
        file.read_exact(&mut hdr)
            .map_err(|e| MediaError::Wav(format!("read chunk header {}: {e}", path.display())))?;
        let id = [hdr[0], hdr[1], hdr[2], hdr[3]];
        let size = u64::from(u32::from_le_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]));
        let data_start = pos + 8;
        let Some(data_end) = data_start.checked_add(size) else {
            return Err(MediaError::Wav(format!(
                "wav chunk overflow: {}",
                path.display()
            )));
        };
        if data_end > file_len {
            return Err(MediaError::Wav(format!(
                "truncated wav chunk: {}",
                path.display()
            )));
        }

        if &id == b"fmt " {
            if size < 16 {
                return Err(MediaError::Wav(format!(
                    "fmt chunk too short: {}",
                    path.display()
                )));
            }
            let read_len = size.min(40) as usize;
            let mut fmt = [0u8; 40];
            file.read_exact(&mut fmt[..read_len])
                .map_err(|e| MediaError::Wav(format!("read fmt {}: {e}", path.display())))?;
            let format_tag = u16::from_le_bytes([fmt[0], fmt[1]]);
            let channels = u16::from_le_bytes([fmt[2], fmt[3]]);
            let sample_rate = u32::from_le_bytes([fmt[4], fmt[5], fmt[6], fmt[7]]);
            let block_align = u16::from_le_bytes([fmt[12], fmt[13]]);
            let bits_per_sample = u16::from_le_bytes([fmt[14], fmt[15]]);
            if sample_rate != TARGET_SAMPLE_RATE
                || channels != TARGET_CHANNELS
                || block_align != 2
                || bits_per_sample != 16
            {
                return Err(MediaError::Wav(format!(
                    "expected packed {} Hz mono s16le (block_align=2), got {} Hz {}ch {}bit align={}",
                    TARGET_SAMPLE_RATE, sample_rate, channels, bits_per_sample, block_align
                )));
            }
            match format_tag {
                1 => fmt_ok = true,
                0xFFFE => {
                    if read_len < 40 {
                        return Err(MediaError::Wav(format!(
                            "extensible fmt chunk too short: {}",
                            path.display()
                        )));
                    }
                    let cb_size = u16::from_le_bytes([fmt[16], fmt[17]]);
                    let valid_bits = u16::from_le_bytes([fmt[18], fmt[19]]);
                    if cb_size < 22 || valid_bits != 16 || fmt[24..40] != KSDATAFORMAT_SUBTYPE_PCM {
                        return Err(MediaError::Wav(format!(
                            "unsupported extensible wav format in {}",
                            path.display()
                        )));
                    }
                    fmt_ok = true;
                }
                other => {
                    return Err(MediaError::Wav(format!(
                        "unsupported wav format tag {other} in {}",
                        path.display()
                    )));
                }
            }
        } else if &id == b"data" {
            data_span = Some((data_start, size));
        }
        if fmt_ok && data_span.is_some() {
            break;
        }
        pos = match data_end.checked_add(size & 1) {
            Some(next) => next,
            None => break,
        };
    }

    if !fmt_ok {
        return Err(MediaError::Wav(format!(
            "missing fmt chunk: {}",
            path.display()
        )));
    }
    let Some((data_offset, data_bytes)) = data_span else {
        return Err(MediaError::Wav(format!(
            "missing data chunk: {}",
            path.display()
        )));
    };
    if !data_bytes.is_multiple_of(2) {
        return Err(MediaError::Wav(format!(
            "odd pcm16 data byte length ({data_bytes}): {}",
            path.display()
        )));
    }
    Ok((data_offset, data_bytes / 2))
}

/// 仅规范 44 字节 RIFF/WAVE（16 kHz、单声道、16-bit PCM、`fmt` 16 字节、无前置/尾随块）
/// 允许跳过 FFmpeg 直通；其余合法但非规范的 WAV（如奇字节填充 `JUNK`、`WAVE_FORMAT_EXTENSIBLE`）
/// 一律交由 FFmpeg 规范化，避免下游 `hound` 或外部引擎解析失败。
pub fn is_target_pcm_wav(path: &Path) -> bool {
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let Ok(file_len) = file.metadata().map(|m| m.len()) else {
        return false;
    };
    if file_len < 44 {
        return false;
    }
    let mut hdr = [0u8; 44];
    if file.read_exact(&mut hdr).is_err() {
        return false;
    }
    let riff_ok = &hdr[0..4] == b"RIFF" && &hdr[8..12] == b"WAVE";
    let fmt_ok =
        &hdr[12..16] == b"fmt " && u32::from_le_bytes([hdr[16], hdr[17], hdr[18], hdr[19]]) == 16;
    let format_tag = u16::from_le_bytes([hdr[20], hdr[21]]);
    let channels = u16::from_le_bytes([hdr[22], hdr[23]]);
    let sample_rate = u32::from_le_bytes([hdr[24], hdr[25], hdr[26], hdr[27]]);
    let byte_rate = u32::from_le_bytes([hdr[28], hdr[29], hdr[30], hdr[31]]);
    let block_align = u16::from_le_bytes([hdr[32], hdr[33]]);
    let bits_per_sample = u16::from_le_bytes([hdr[34], hdr[35]]);
    let data_bytes = u64::from(u32::from_le_bytes([hdr[40], hdr[41], hdr[42], hdr[43]]));
    riff_ok
        && fmt_ok
        && format_tag == 1
        && channels == TARGET_CHANNELS
        && sample_rate == TARGET_SAMPLE_RATE
        && byte_rate == TARGET_SAMPLE_RATE * 2
        && block_align == 2
        && bits_per_sample == 16
        && &hdr[36..40] == b"data"
        && data_bytes.is_multiple_of(2)
        && 44u64.checked_add(data_bytes) == Some(file_len)
}

pub const VIDEO_EXTS: &[&str] = &[
    "mp4", "mkv", "mov", "webm", "avi", "flv", "ts", "m4v", "mpeg", "mpg", "wmv", "3gp",
];

pub fn is_video_ext(ext: &str) -> bool {
    let ext = ext.trim_start_matches('.').to_ascii_lowercase();
    VIDEO_EXTS.iter().any(|known| *known == ext)
}

pub const AUDIO_EXTS: &[&str] = &["wav", "mp3", "flac", "m4a", "aac", "ogg", "opus", "wma"];

pub fn is_audio_ext(ext: &str) -> bool {
    let ext = ext.trim_start_matches('.').to_ascii_lowercase();
    AUDIO_EXTS.iter().any(|known| *known == ext)
}

pub fn supported_exts() -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::with_capacity(AUDIO_EXTS.len() + VIDEO_EXTS.len());
    for ext in AUDIO_EXTS.iter().chain(VIDEO_EXTS.iter()).copied() {
        let normalized = ext.trim_start_matches('.').to_ascii_lowercase();
        debug_assert!(
            ext == normalized.as_str(),
            "扩展名表里只许写小写、不带点的规范写法: {ext}"
        );
        if !out.contains(&ext) {
            out.push(ext);
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Audio,
    Video,

    Other,
}

impl MediaKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Audio => "audio",
            Self::Video => "video",
            Self::Other => "other",
        }
    }

    pub fn label(self, lang: crate::i18n::UiLang) -> &'static str {
        use crate::i18n::UiLang;
        match (self, lang) {
            (Self::Audio, UiLang::Zh) => "音频",
            (Self::Audio, UiLang::En) => "audio",
            (Self::Video, UiLang::Zh) => "视频",
            (Self::Video, UiLang::En) => "video",
            (Self::Other, UiLang::Zh) => "其他",
            (Self::Other, UiLang::En) => "other",
        }
    }
}

pub fn media_kind(path: &Path) -> MediaKind {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return MediaKind::Other;
    };
    if is_video_ext(ext) {
        MediaKind::Video
    } else if is_audio_ext(ext) {
        MediaKind::Audio
    } else {
        MediaKind::Other
    }
}

pub fn wav_duration_sec(path: &Path) -> Option<f64> {
    let reader = hound::WavReader::open(path).ok()?;
    let sr = reader.spec().sample_rate as f64;
    if sr <= 0.0 {
        return None;
    }
    Some(reader.duration() as f64 / sr)
}

pub fn probe_duration_sec(input: &Path) -> Option<f64> {
    probe_video_info(input).duration_sec
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct VideoProbeInfo {
    pub duration_sec: Option<f64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<f64>,
    /// `Some(true)` = 确认含视频流；`Some(false)` = 探测成功且确认无视频流；`None` = 探测失败或超时。
    pub has_video: Option<bool>,
}

/// 从 FFmpeg 输入探测输出提取的音轨信息（按出现顺序，与 `-map 0:a?` 输出序号一致）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioStreamInfo {
    pub codec: String,
    pub channels: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProbeCancelled;

/// 探测媒体文件的音轨编码列表（复用指定 `ffmpeg`，支持取消；探测失败返回空列表不阻断导出）。
pub fn probe_audio_streams_with_cancel(
    ffmpeg: &Path,
    input: &Path,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<AudioStreamInfo>, ProbeCancelled> {
    let mut cmd = ffmpeg_command(ffmpeg);
    cmd.args([
        "-hide_banner",
        "-probesize",
        "5M",
        "-analyzeduration",
        "5M",
        "-i",
    ])
    .arg(input);
    match run_capture_stderr_with_cancel(&mut cmd, PROBE_TIMEOUT, cancelled) {
        ProbeOutcome::Finished(_, stderr) => Ok(parse_audio_streams_from_ffmpeg_stderr(&stderr)),
        ProbeOutcome::Cancelled => Err(ProbeCancelled),
        ProbeOutcome::Failed => Ok(Vec::new()),
    }
}

/// 按输入流索引 `Stream #0:N` 排序并去重（兼容 FFmpeg 多节目按节目分组重复打印流信息）。
pub fn parse_audio_streams_from_ffmpeg_stderr(stderr: &str) -> Vec<AudioStreamInfo> {
    use std::collections::BTreeMap;
    let mut by_index: BTreeMap<u32, AudioStreamInfo> = BTreeMap::new();
    for line in stderr.lines().map(str::trim) {
        let Some(after_stream) = line.strip_prefix("Stream #0:") else {
            continue;
        };
        let digits_len = after_stream
            .bytes()
            .take_while(|b| b.is_ascii_digit())
            .count();
        if digits_len == 0 {
            continue;
        }
        let Ok(stream_idx) = after_stream[..digits_len].parse::<u32>() else {
            continue;
        };
        let Some((_, rest)) = after_stream.split_once("Audio:") else {
            continue;
        };
        let Some(codec) = rest
            .split_whitespace()
            .next()
            .map(|c| c.trim_end_matches(',').to_ascii_lowercase())
            .filter(|c| !c.is_empty())
        else {
            continue;
        };
        let channels = rest
            .split(',')
            .map(str::trim)
            .find_map(|field| match field {
                "mono" => Some(1),
                "stereo" => Some(2),
                "quad" => Some(4),
                "5.1" | "5.1(side)" => Some(6),
                "7.1" => Some(8),
                _ => field
                    .strip_suffix(" channels")
                    .and_then(|n| n.trim().parse::<u32>().ok())
                    .filter(|&n| n > 0),
            });
        by_index
            .entry(stream_idx)
            .or_insert(AudioStreamInfo { codec, channels });
    }
    by_index.into_values().collect()
}

pub fn probe_video_info(input: &Path) -> VideoProbeInfo {
    probe_info(input).unwrap_or_default()
}

fn probe_info(input: &Path) -> Option<VideoProbeInfo> {
    if let Some(d) = wav_duration_sec(input) {
        return Some(VideoProbeInfo {
            duration_sec: Some(d),
            has_video: Some(false),
            ..Default::default()
        });
    }
    let ffmpeg = resolve_ffmpeg().ok()?;
    let mut cmd = ffmpeg_command(&ffmpeg);
    cmd.args([
        "-hide_banner",
        "-probesize",
        "5M",
        "-analyzeduration",
        "5M",
        "-i",
    ])
    .arg(input);

    let (_success, stderr) = run_capture_stderr(&mut cmd, PROBE_TIMEOUT)?;
    Some(parse_video_info_from_ffmpeg_stderr(&stderr))
}

fn parse_video_info_from_ffmpeg_stderr(stderr: &str) -> VideoProbeInfo {
    let mut info = VideoProbeInfo {
        duration_sec: parse_duration_from_ffmpeg_stderr(stderr),
        ..Default::default()
    };
    let mut lines = stderr.lines().map(str::trim);
    let has_audio = stderr
        .lines()
        .map(str::trim)
        .any(|line| line.starts_with("Stream ") && line.contains("Audio:"));
    let Some(video) = lines
        .by_ref()
        .filter(|line| line.starts_with("Stream "))
        .find_map(|line| line.split_once("Video:").map(|(_, video)| video))
    else {
        if has_audio {
            info.has_video = Some(false);
        }
        return info;
    };
    info.has_video = Some(true);
    // 尺寸是独立字段，跳过编码标签中的 0x... 和色彩空间括号。
    let fields = video.split(',').map(str::trim);
    if let Some((w, h)) = fields
        .clone()
        .flat_map(str::split_whitespace)
        .find_map(|field| {
            let (w, h) = field.split_once('x')?;
            Some((
                w.parse::<u32>().ok().filter(|v| *v > 0)?,
                h.parse::<u32>().ok().filter(|v| *v > 0)?,
            ))
        })
    {
        info.width = Some(w);
        info.height = Some(h);
    }
    let rate = |unit: &str| {
        fields.clone().find_map(|field| {
            field
                .strip_suffix(unit)?
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite() && *n > 0.)
        })
    };
    info.fps = rate(" fps").or_else(|| rate(" tbr"));
    // ffmpeg 默认自动旋转。只读取该流的附属元数据，遇到下一流即停止。
    let rotated = lines
        .take_while(|line| !line.starts_with("Stream "))
        .any(|line| {
            let Some((key, value)) = line.split_once(':') else {
                return false;
            };
            let angle = match key.trim() {
                "rotate" => Some(value.trim()),
                "displaymatrix" => value
                    .trim()
                    .strip_prefix("rotation of ")
                    .and_then(|s| s.strip_suffix(" degrees")),
                _ => None,
            };
            angle
                .and_then(|s| s.parse::<f64>().ok())
                .is_some_and(|a| a.abs() % 180.0 == 90.0)
        });
    if rotated {
        std::mem::swap(&mut info.width, &mut info.height);
    }
    info
}

fn parse_duration_from_ffmpeg_stderr(stderr: &str) -> Option<f64> {
    for line in stderr.lines() {
        let Some(idx) = line.find("Duration:") else {
            continue;
        };
        let rest = line[idx + "Duration:".len()..].trim();
        let token = rest.split([',', ' ']).next()?.trim();
        return parse_hms(token);
    }
    None
}

fn parse_hms(s: &str) -> Option<f64> {
    let parts: Vec<&str> = s.split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let h: f64 = parts[0].parse().ok()?;
    let m: f64 = parts[1].parse().ok()?;
    let sec: f64 = parts[2].parse().ok()?;
    Some(h * 3600.0 + m * 60.0 + sec)
}

pub fn convert_to_16k_mono_wav(input: &Path, out_wav: &Path) -> Result<PathBuf, MediaError> {
    convert_to_16k_mono_wav_cancellable(input, out_wav, &|| false)
}

pub fn convert_to_16k_mono_wav_cancellable(
    input: &Path,
    out_wav: &Path,
    cancelled: &dyn Fn() -> bool,
) -> Result<PathBuf, MediaError> {
    if let Some(parent) = out_wav.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let tmp_wav = out_wav.with_extension("converting.wav");
    let _ = std::fs::remove_file(&tmp_wav);

    if is_target_pcm_wav(input) {
        if same_file(input, out_wav) {
            return Ok(out_wav.to_path_buf());
        }
        if let Err(err) = std::fs::copy(input, &tmp_wav) {
            let _ = std::fs::remove_file(&tmp_wav);
            return Err(err.into());
        }
        if let Err(err) = replace_file(&tmp_wav, out_wav) {
            let _ = std::fs::remove_file(&tmp_wav);
            return Err(err.into());
        }
        return Ok(out_wav.to_path_buf());
    }

    let ffmpeg = resolve_ffmpeg()?;
    let mut cmd = ffmpeg_command(&ffmpeg);
    cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-i"])
        .arg(input)
        .args([
            "-vn",
            "-ac",
            "1",
            "-ar",
            &TARGET_SAMPLE_RATE.to_string(),
            "-c:a",
            "pcm_s16le",
        ])
        .arg(&tmp_wav);
    if let Err(err) = run_ffmpeg_cancellable(&mut cmd, cancelled) {
        let _ = std::fs::remove_file(&tmp_wav);
        return Err(err);
    }
    if let Err(err) = replace_file(&tmp_wav, out_wav) {
        let _ = std::fs::remove_file(&tmp_wav);
        return Err(err.into());
    }
    Ok(out_wav.to_path_buf())
}

/// 只解码指定时间段到 16 kHz 单声道 s16le WAV：非目标 WAV 走 ffmpeg
/// `-ss`（输入侧快进）+ `-t`，绝不先解码整片再切片；目标 WAV 直接按采样
/// 定位拷贝选区。
pub fn convert_range_to_16k_mono_wav(
    input: &Path,
    start_sec: f64,
    duration_sec: f64,
    out_wav: &Path,
) -> Result<PathBuf, MediaError> {
    convert_range_to_16k_mono_wav_cancellable(input, start_sec, duration_sec, out_wav, &|| false)
}

pub fn convert_range_to_16k_mono_wav_cancellable(
    input: &Path,
    start_sec: f64,
    duration_sec: f64,
    out_wav: &Path,
    cancelled: &dyn Fn() -> bool,
) -> Result<PathBuf, MediaError> {
    if let Some(parent) = out_wav.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if is_target_pcm_wav(input) {
        let start = start_sec.max(0.0) as f32;
        let end = (start_sec.max(0.0) + duration_sec.max(0.0)) as f32;
        return slice_wav(input, start, end, out_wav);
    }
    let tmp_wav = out_wav.with_extension("range.converting.wav");
    let _ = std::fs::remove_file(&tmp_wav);
    let ffmpeg = resolve_ffmpeg()?;
    let mut cmd = ffmpeg_command(&ffmpeg);
    cmd.args(range_ffmpeg_args(
        start_sec,
        duration_sec,
        input,
        &tmp_wav,
        TARGET_SAMPLE_RATE,
    ));
    if let Err(err) = run_ffmpeg_cancellable(&mut cmd, cancelled) {
        let _ = std::fs::remove_file(&tmp_wav);
        return Err(err);
    }
    if let Err(err) = replace_file(&tmp_wav, out_wav) {
        let _ = std::fs::remove_file(&tmp_wav);
        return Err(err.into());
    }
    Ok(out_wav.to_path_buf())
}

/// 范围转换参数：`-ss` 放在 `-i` 前并带 `-t`，只输出 16 kHz 单声道，
/// 不含整片转换。抽成纯函数便于测试锁定“只解码选区”。
fn range_ffmpeg_args(
    start_sec: f64,
    duration_sec: f64,
    input: &Path,
    out: &Path,
    target_rate: u32,
) -> Vec<std::ffi::OsString> {
    use std::ffi::OsString;
    let mut args: Vec<OsString> = [
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostdin",
        "-y",
        "-ss",
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    args.push(OsString::from(format!("{:.3}", start_sec.max(0.0))));
    args.push(OsString::from("-i"));
    args.push(input.as_os_str().to_os_string());
    args.extend(
        [
            "-t".to_owned(),
            format!("{:.3}", duration_sec.max(0.0)),
            "-vn".to_owned(),
            "-ac".to_owned(),
            "1".to_owned(),
            "-ar".to_owned(),
            target_rate.to_string(),
            "-c:a".to_owned(),
            "pcm_s16le".to_owned(),
        ]
        .into_iter()
        .map(OsString::from),
    );
    args.push(out.as_os_str().to_os_string());
    args
}

fn run_ffmpeg_cancellable(
    cmd: &mut Command,
    cancelled: &dyn Fn() -> bool,
) -> Result<(), MediaError> {
    use std::process::Stdio;

    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn()?;
    let mut stderr_pipe = child.stderr.take();
    let reader = thread::spawn(move || {
        let mut buf = String::new();
        if let Some(pipe) = stderr_pipe.as_mut() {
            let _ = pipe.read_to_string(&mut buf);
        }
        buf
    });

    let status = loop {
        if cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            let _ = reader.join();
            return Err(MediaError::Cancelled);
        }
        match child.try_wait()? {
            Some(status) => break status,
            None => thread::sleep(Duration::from_millis(50)),
        }
    };
    let stderr = reader.join().unwrap_or_default();
    if !status.success() {
        return Err(MediaError::FfmpegFailed(stderr.chars().take(500).collect()));
    }
    Ok(())
}

fn replace_file(from: &Path, to: &Path) -> std::io::Result<()> {
    match std::fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(_) if to.exists() => {
            std::fs::remove_file(to)?;
            std::fs::rename(from, to)
        }
        Err(err) => Err(err),
    }
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => a == b,
    }
}

pub(crate) const PCM_IO_BUF_BYTES: usize = 64 * 1024;

pub(crate) fn write_pcm16_mono_wav_header(
    w: &mut impl Write,
    sample_rate: u32,
    num_samples: u32,
) -> Result<(), MediaError> {
    let data_bytes = num_samples
        .checked_mul(2)
        .ok_or_else(|| MediaError::Wav("wav data exceeds 4 GiB limit".to_owned()))?;
    let riff_size = data_bytes
        .checked_add(36)
        .ok_or_else(|| MediaError::Wav("wav size exceeds 4 GiB limit".to_owned()))?;
    let byte_rate = sample_rate
        .checked_mul(2)
        .ok_or_else(|| MediaError::Wav("wav byte rate overflow".to_owned()))?;
    let mut header = [0u8; 44];
    header[0..4].copy_from_slice(b"RIFF");
    header[4..8].copy_from_slice(&riff_size.to_le_bytes());
    header[8..12].copy_from_slice(b"WAVE");
    header[12..16].copy_from_slice(b"fmt ");
    header[16..20].copy_from_slice(&16u32.to_le_bytes());
    header[20..22].copy_from_slice(&1u16.to_le_bytes());
    header[22..24].copy_from_slice(&TARGET_CHANNELS.to_le_bytes());
    header[24..28].copy_from_slice(&sample_rate.to_le_bytes());
    header[28..32].copy_from_slice(&byte_rate.to_le_bytes());
    header[32..34].copy_from_slice(&2u16.to_le_bytes());
    header[34..36].copy_from_slice(&16u16.to_le_bytes());
    header[36..40].copy_from_slice(b"data");
    header[40..44].copy_from_slice(&data_bytes.to_le_bytes());
    w.write_all(&header)
        .map_err(|e| MediaError::Wav(format!("write wav header: {e}")))
}

pub(crate) fn copy_pcm_bytes(
    r: &mut impl Read,
    w: &mut impl Write,
    mut remaining: u64,
    buf: &mut [u8],
) -> Result<(), MediaError> {
    while remaining > 0 {
        let want = remaining.min(buf.len() as u64) as usize;
        r.read_exact(&mut buf[..want])
            .map_err(|e| MediaError::Wav(format!("read samples: {e}")))?;
        w.write_all(&buf[..want])
            .map_err(|e| MediaError::Wav(format!("write samples: {e}")))?;
        remaining -= want as u64;
    }
    Ok(())
}

pub(crate) fn write_zero_pcm_samples(w: &mut impl Write, samples: u64) -> Result<(), MediaError> {
    static ZEROS: [u8; PCM_IO_BUF_BYTES] = [0u8; PCM_IO_BUF_BYTES];
    let mut remaining = samples
        .checked_mul(2)
        .ok_or_else(|| MediaError::Wav("seam bytes overflow".to_owned()))?;
    while remaining > 0 {
        let want = remaining.min(ZEROS.len() as u64) as usize;
        w.write_all(&ZEROS[..want])
            .map_err(|e| MediaError::Wav(format!("write seam: {e}")))?;
        remaining -= want as u64;
    }
    Ok(())
}

/// 16kHz 单声道 s16le WAV 的物理静音/直流死线判定：
/// 零采样或全段振幅峰峰值 `<= 2`（约 < -84 dBFS，绝不会误杀正常轻声/耳语）时返回 `true`。
/// 格式不符（含非紧凑 `block_align != 2`）或读取失败时返回 `false`（fail-open，交由下游正常处理或报错）。
pub fn is_digital_silence_wav(path: &Path) -> bool {
    use std::io::{Seek, SeekFrom};
    let Ok((data_offset, total)) = read_packed_pcm16_mono_span(path) else {
        return false;
    };
    if total == 0 {
        return true;
    }
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    if file.seek(SeekFrom::Start(data_offset)).is_err() {
        return false;
    }
    let mut buf = [0u8; PCM_IO_BUF_BYTES];
    let mut remaining = match total.checked_mul(2) {
        Some(n) => n,
        None => return false,
    };
    let mut seen = false;
    let mut min_s = 0i16;
    let mut max_s = 0i16;
    while remaining > 0 {
        let want = remaining.min(buf.len() as u64) as usize;
        if file.read_exact(&mut buf[..want]).is_err() {
            return false;
        }
        for pair in buf[..want].as_chunks::<2>().0 {
            let s = i16::from_le_bytes(*pair);
            if !seen {
                min_s = s;
                max_s = s;
                seen = true;
            } else {
                min_s = min_s.min(s);
                max_s = max_s.max(s);
                if i32::from(max_s) - i32::from(min_s) > 2 {
                    return false;
                }
            }
        }
        remaining -= want as u64;
    }
    true
}

pub fn slice_wav(
    input: &Path,
    start: f32,
    end: f32,
    out_wav: &Path,
) -> Result<PathBuf, MediaError> {
    use std::io::{Seek, SeekFrom};
    if let Some(parent) = out_wav.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let (data_offset, total) = read_packed_pcm16_mono_span(input)?;
    let start_s = start.max(0.0);
    let end_s = end.max(start_s);
    let start_i = ((start_s as f64) * f64::from(TARGET_SAMPLE_RATE))
        .round()
        .clamp(0.0, total as f64) as u64;
    let end_i = ((end_s as f64) * f64::from(TARGET_SAMPLE_RATE))
        .round()
        .clamp(start_i as f64, total as f64) as u64;
    let n = end_i.saturating_sub(start_i);
    let n_u32 = u32::try_from(n)
        .map_err(|_| MediaError::Wav("sliced wav exceeds 4 GiB limit".to_owned()))?;

    let file = std::fs::File::create(out_wav)
        .map_err(|e| MediaError::Wav(format!("create {}: {e}", out_wav.display())))?;
    let mut writer = std::io::BufWriter::with_capacity(PCM_IO_BUF_BYTES, file);
    write_pcm16_mono_wav_header(&mut writer, TARGET_SAMPLE_RATE, n_u32)?;

    if n > 0 {
        let mut src = std::fs::File::open(input)
            .map_err(|e| MediaError::Wav(format!("open {}: {e}", input.display())))?;
        let offset = data_offset
            .checked_add(start_i * 2)
            .ok_or_else(|| MediaError::Wav("wav seek offset overflow".to_owned()))?;
        src.seek(SeekFrom::Start(offset))
            .map_err(|e| MediaError::Wav(format!("seek: {e}")))?;
        let mut buf = vec![0u8; PCM_IO_BUF_BYTES];
        copy_pcm_bytes(&mut src, &mut writer, n * 2, &mut buf)?;
    }
    writer
        .flush()
        .map_err(|e| MediaError::Wav(format!("flush {}: {e}", out_wav.display())))?;

    Ok(out_wav.to_path_buf())
}

const QUIET_ENERGY_WINDOW_SEC: f32 = 0.1;

pub fn quiet_point_near(
    input: &Path,
    around_sec: f32,
    half_window_sec: f32,
) -> Result<Option<f32>, MediaError> {
    let mut reader = hound::WavReader::open(input)
        .map_err(|e| MediaError::Wav(format!("open {}: {e}", input.display())))?;
    let spec = reader.spec();
    if spec.sample_rate != TARGET_SAMPLE_RATE
        || spec.channels != TARGET_CHANNELS
        || spec.sample_format != hound::SampleFormat::Int
        || spec.bits_per_sample != 16
    {
        return Err(MediaError::Wav(format!(
            "quiet point expects {} Hz mono s16le, got {} Hz {}ch {}bit {:?}",
            TARGET_SAMPLE_RATE,
            spec.sample_rate,
            spec.channels,
            spec.bits_per_sample,
            spec.sample_format
        )));
    }

    let total = reader.duration();
    let sr = f64::from(TARGET_SAMPLE_RATE);
    let start_i = ((around_sec as f64 - half_window_sec as f64) * sr)
        .round()
        .clamp(0.0, f64::from(total)) as u32;
    let end_i = ((around_sec as f64 + half_window_sec as f64) * sr)
        .round()
        .clamp(f64::from(start_i), f64::from(total)) as u32;
    let n = end_i.saturating_sub(start_i) as usize;

    let win = ((QUIET_ENERGY_WINDOW_SEC as f64 * sr).round() as usize).min(n);
    if win == 0 {
        return Ok(None);
    }

    reader
        .seek(start_i)
        .map_err(|e| MediaError::Wav(format!("seek: {e}")))?;
    let samples: Vec<i16> = reader
        .samples::<i16>()
        .take(n)
        .collect::<Result<_, _>>()
        .map_err(|e| MediaError::Wav(format!("read samples: {e}")))?;

    if samples.len() < win {
        return Ok(None);
    }

    let mut prefix: Vec<i64> = Vec::with_capacity(samples.len() + 1);
    prefix.push(0);
    for &s in &samples {
        prefix.push(prefix[prefix.len() - 1] + i64::from(s.unsigned_abs()));
    }

    let mut best = (0usize, i64::MAX);
    for pos in 0..=samples.len() - win {
        let energy = prefix[pos + win] - prefix[pos];
        if energy < best.1 {
            best = (pos, energy);
        }
    }

    let (pos, _) = best;
    let mut inner = pos;
    let mut inner_abs = i64::MAX;
    for (offset, &s) in samples[pos..pos + win].iter().enumerate() {
        let abs = i64::from(s.unsigned_abs());
        if abs < inner_abs {
            inner_abs = abs;
            inner = pos + offset;
        }
    }

    Ok(Some(((start_i as usize + inner) as f64 / sr) as f32))
}

type ProbeJob = (PathBuf, Box<dyn FnOnce(Option<f64>) + Send>);

fn probe_sender() -> Sender<ProbeJob> {
    static TX: OnceLock<Sender<ProbeJob>> = OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<ProbeJob>();
        let rx = std::sync::Arc::new(Mutex::new(rx));
        for i in 0..PROBE_WORKERS {
            let rx = std::sync::Arc::clone(&rx);
            thread::Builder::new()
                .name(format!("oneasr-probe-{i}"))
                .spawn(move || {
                    loop {
                        let job = {
                            let guard = match rx.lock() {
                                Ok(g) => g,
                                Err(_) => break,
                            };
                            guard.recv()
                        };
                        match job {
                            Ok((path, done)) => done(probe_duration_sec(&path)),
                            Err(_) => break,
                        }
                    }
                })
                .expect("spawn duration probe worker");
        }
        tx
    })
    .clone()
}

pub fn probe_duration_async(path: PathBuf, on_done: impl FnOnce(Option<f64>) + Send + 'static) {
    let _ = probe_sender().send((path, Box::new(on_done)));
}

fn atomic_tmp_suffix() -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    static COUNTER: AtomicU32 = AtomicU32::new(1);
    let ts = SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u32)
        .unwrap_or(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!(
        "{:08x}.{:08x}.{:06x}",
        std::process::id(),
        ts.wrapping_add(seq),
        seq
    )
}

pub fn write_atomic(path: &Path, data: impl AsRef<[u8]>) -> std::io::Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let file_name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "out".into());
    let tmp = parent.join(format!(".{file_name}.{}.tmp", atomic_tmp_suffix()));
    {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(data.as_ref())?;
        // rename 前必须落盘：否则断电时目录项可能已换成新名字、
        // 内容却还是空洞/旧页（进程崩溃没事，断电会把半截文件留给恢复路径）。
        file.sync_all()?;
    }

    match std::fs::rename(&tmp, path) {
        Ok(()) => {
            sync_parent_dir(parent);
            Ok(())
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

fn sync_parent_dir(parent: &Path) {
    // 目录同步是 best-effort：Unix 上让 rename 的目录项落盘；
    // Windows 的目录句柄语义不同，失败就当没同步（不阻断写入）。
    if let Ok(dir) = std::fs::File::open(parent) {
        let _ = dir.sync_all();
    }
}

/// 把解析失败的原始字节留一份 `.corrupt` 兄弟文件，再让调用方走既有回退。
///
/// 加载器对坏 JSON 回退默认/空值本身没问题，危险在下一次 save 把唯一副本
/// 覆盖掉：留一份样本，用户至少能手工找回设置/队列原样。已有样本不覆盖
/// （第一次损坏的样本最值得保留）。全程 best-effort，留存失败不阻断回退。
pub fn quarantine_corrupt(path: &Path, bytes: &[u8]) {
    let Some(name) = path.file_name() else {
        return;
    };
    let backup = path.with_file_name(format!("{}.corrupt", name.to_string_lossy()));
    if backup.exists() {
        return;
    }
    let _ = write_atomic(&backup, bytes);
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TmpDir(PathBuf);
    impl TmpDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("oneasr_{tag}_{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }
    impl Drop for TmpDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn quiet_point_finds_the_notch() {
        let dir = TmpDir::new("quiet");
        let src = dir.0.join("tone.wav");
        let spec = hound::WavSpec {
            channels: TARGET_CHANNELS,
            sample_rate: TARGET_SAMPLE_RATE,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        {
            let mut w = hound::WavWriter::create(&src, spec).unwrap();
            let sr = f64::from(TARGET_SAMPLE_RATE);
            for i in 0..(10 * TARGET_SAMPLE_RATE) {
                let t = f64::from(i) / sr;
                let amp = if (4.4..4.6).contains(&t) {
                    10.0
                } else {
                    20_000.0
                };
                let s = amp * (2.0 * std::f64::consts::PI * 400.0 * t).sin();
                w.write_sample(s as i16).unwrap();
            }
            w.finalize().unwrap();
        }

        let point = quiet_point_near(&src, 5.0, 5.0)
            .unwrap()
            .expect("安静段应该找得到");
        assert!((4.4..4.6).contains(&point), "能量点落在安静段之外：{point}");

        assert_eq!(quiet_point_near(&src, 100.0, 5.0).unwrap(), None);
    }

    #[test]
    fn media_kind_maps_audio_video_and_unknown_to_other() {
        assert_eq!(media_kind(Path::new("a.wav")), MediaKind::Audio);
        assert_eq!(media_kind(Path::new("a.MP3")), MediaKind::Audio);
        assert_eq!(media_kind(Path::new("a.mp4")), MediaKind::Video);
        assert_eq!(media_kind(Path::new("CLIP.MKV")), MediaKind::Video);
        assert_eq!(media_kind(Path::new("notes.txt")), MediaKind::Other);
        assert_eq!(media_kind(Path::new("plain")), MediaKind::Other);
        assert_eq!(media_kind(Path::new("archive.tar.gz")), MediaKind::Other);

        assert_eq!(MediaKind::Other.as_str(), "other");
        assert_eq!(MediaKind::Audio.as_str(), "audio");
        assert_eq!(MediaKind::Video.as_str(), "video");
    }

    #[test]
    fn supported_exts_is_normalized_deduplicated_and_covers_the_product_set() {
        let exts = supported_exts();
        assert!(exts.contains(&"wav"), "音频代表项必须在: {exts:?}");
        assert!(exts.contains(&"mp4"), "视频代表项必须在: {exts:?}");
        assert!(!exts.contains(&"txt"), "非媒体扩展名不许混进来: {exts:?}");
        for ext in &exts {
            assert_eq!(*ext, ext.to_ascii_lowercase(), "必须全小写: {ext}");
            assert!(!ext.starts_with('.'), "必须不带点: {ext}");
            assert!(!ext.trim().is_empty(), "空扩展名没有意义");
        }
        let mut seen = std::collections::HashSet::new();
        for ext in &exts {
            assert!(seen.insert(*ext), "重复的扩展名: {ext}");
        }

        let expected: Vec<&str> = AUDIO_EXTS
            .iter()
            .chain(VIDEO_EXTS.iter())
            .copied()
            .collect();
        let mut unique = Vec::new();
        for ext in expected {
            if !unique.contains(&ext) {
                unique.push(ext);
            }
        }
        assert_eq!(exts, unique, "顺序必须稳定（音频在前、视频在后）");
    }

    #[test]
    fn app_root_walks_up_to_the_dir_holding_bin_ffmpeg() {
        let root = std::env::temp_dir().join(format!("oneasr_app_root_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);

        let deep = root.join("a").join("b").join("c");
        std::fs::create_dir_all(&deep).unwrap();

        let found = app_root_from(&deep);
        assert!(
            !found.as_deref().is_some_and(|p| p.starts_with(&root)),
            "没有 bin/ffmpeg 的目录不该被当成 app root: {found:?}"
        );

        std::fs::create_dir_all(root.join("bin")).unwrap();
        std::fs::write(root.join("bin").join(FFMPEG_NAME), b"stub").unwrap();
        assert_eq!(app_root_from(&root), Some(root.clone()));
        assert_eq!(app_root_from(&deep), Some(root.clone()));

        assert_eq!(app_root_from(&root.join("a").join("b")), Some(root.clone()));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn path_lookup_accepts_executable_ffmpeg() {
        let dir = std::env::temp_dir().join(format!("oneasr_path_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join(FFMPEG_NAME);
        std::fs::write(&fake, b"stub").unwrap();
        assert!(ensure_executable(&fake));

        assert_eq!(find_ffmpeg_in_path(dir.as_os_str()), Some(fake));

        assert_eq!(find_ffmpeg_in_path(std::ffi::OsStr::new("")), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn path_lookup_skips_non_executable_and_repairs_it() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("oneasr_noexec_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join(FFMPEG_NAME);
        std::fs::write(&fake, b"stub").unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o644)).unwrap();

        assert_eq!(find_ffmpeg_in_path(dir.as_os_str()), None);
        assert!(ensure_executable(&fake));
        assert_eq!(find_ffmpeg_in_path(dir.as_os_str()), Some(fake));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn video_probe_formats() {
        let info = parse_video_info_from_ffmpeg_stderr(
            "Duration: 00:01:30.05, start: 0\n Stream #0:0: Video: h264 (avc1 / 0x31637661), yuv420p(tv, bt709), 1920x1080 [SAR 1:1], 24 fps, 25 tbr",
        );
        assert_eq!(
            info,
            VideoProbeInfo {
                duration_sec: Some(90.05),
                width: Some(1920),
                height: Some(1080),
                fps: Some(24.),
                has_video: Some(true),
            }
        );
        let info = parse_video_info_from_ffmpeg_stderr(
            "Stream #0:0: Video: hevc, 3840x2160, 29.97 fps\nStream #0:1: Video: h264, 10x20\nrotate : 90",
        );
        assert_eq!(
            (info.width, info.height, info.fps),
            (Some(3840), Some(2160), Some(29.97))
        );
        assert_eq!(
            parse_video_info_from_ffmpeg_stderr("Duration: 00:00:10.0\nStream #0:0: Audio: aac"),
            VideoProbeInfo {
                duration_sec: Some(10.),
                has_video: Some(false),
                ..Default::default()
            }
        );
        for s in ["", "异常"] {
            assert_eq!(
                parse_video_info_from_ffmpeg_stderr(s),
                VideoProbeInfo::default()
            );
        }
        assert_eq!(
            parse_video_info_from_ffmpeg_stderr(
                "Stream #0:0: Video: 0x123, 0x456, NaN fps, -1 tbr"
            ),
            VideoProbeInfo {
                has_video: Some(true),
                ..Default::default()
            }
        );
    }

    #[test]
    fn video_probe_rotation() {
        for meta in [
            "displaymatrix: rotation of -90.00 degrees",
            "displaymatrix: rotation of 90.00 degrees",
            "rotate : 90",
            "rotate : 270",
        ] {
            let info = parse_video_info_from_ffmpeg_stderr(&format!(
                "Stream #0:0: Video: h264, 1920x1080, 0 fps, 30 tbr\n  {meta}"
            ));
            assert_eq!(
                (info.width, info.height, info.fps),
                (Some(1080), Some(1920), Some(30.))
            );
        }
    }

    #[test]
    fn parse_duration_line() {
        let s = "  Duration: 00:01:30.05, start: 0.000000, bitrate: 128 kb/s\n";
        assert!((parse_duration_from_ffmpeg_stderr(s).unwrap() - 90.05).abs() < 0.01);
    }

    #[test]
    fn range_convert_argv_seeks_before_input_and_limits_duration() {
        let argv: Vec<String> =
            super::range_ffmpeg_args(1.25, 2.5, Path::new("in.mp4"), Path::new("out.wav"), 16_000)
                .into_iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect();
        let ss = argv.iter().position(|a| a == "-ss").unwrap();
        let i = argv.iter().position(|a| a == "-i").unwrap();
        let t = argv.iter().position(|a| a == "-t").unwrap();
        assert!(ss < i, "-ss 必须在 -i 前，避免解码整片: {argv:?}");
        assert_eq!(argv[i + 1], "in.mp4");
        assert!(i < t, "-t 在输入之后限制时长: {argv:?}");
        assert_eq!(argv[ss + 1], "1.250");
        assert_eq!(argv[t + 1], "2.500");
        let ar = argv.iter().position(|a| a == "-ar").unwrap();
        assert_eq!(argv[ar + 1], "16000");
        let ac = argv.iter().position(|a| a == "-ac").unwrap();
        assert_eq!(argv[ac + 1], "1");
        assert!(argv.iter().any(|a| a == "-vn"));
        assert!(argv.iter().any(|a| a == "pcm_s16le"));
        assert_eq!(argv.last().map(String::as_str), Some("out.wav"));
    }

    #[test]
    fn range_convert_slices_target_pcm_without_ffmpeg() {
        let dir = std::env::temp_dir().join(format!("oneasr_range_wav_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        struct Guard(std::path::PathBuf);
        impl Drop for Guard {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _guard = Guard(dir.clone());
        let src = dir.join("src.wav");
        let out = dir.join("slice.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&src, spec).unwrap();
        for i in 0..16_000i16 {
            writer.write_sample(i).unwrap();
        }
        writer.finalize().unwrap();
        super::convert_range_to_16k_mono_wav(&src, 0.25, 0.5, &out).unwrap();
        let dur = super::wav_duration_sec(&out).unwrap();
        assert!((dur - 0.5).abs() < 0.02, "只保留选区 0.5s，实际 {dur}");
    }

    #[test]
    fn slice_target_pcm_roundtrip() {
        let dir = std::env::temp_dir().join(format!("oneasr_slice_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("src.wav");
        let out = dir.join("slice.wav");

        let spec = hound::WavSpec {
            channels: TARGET_CHANNELS,
            sample_rate: TARGET_SAMPLE_RATE,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };

        {
            let mut w = hound::WavWriter::create(&src, spec).unwrap();
            for i in 0..TARGET_SAMPLE_RATE {
                w.write_sample(i as i16).unwrap();
            }
            w.finalize().unwrap();
        }
        assert!(is_target_pcm_wav(&src));
        assert!((wav_duration_sec(&src).unwrap() - 1.0).abs() < 0.01);

        slice_wav(&src, 0.25, 0.75, &out).unwrap();
        assert!(is_target_pcm_wav(&out));
        let d = wav_duration_sec(&out).unwrap();
        assert!((d - 0.5).abs() < 0.02, "got {d}");

        let samples: Vec<i16> = hound::WavReader::open(&out)
            .unwrap()
            .samples::<i16>()
            .map(|s| s.unwrap())
            .collect();
        let start_i = ((0.25f64) * f64::from(TARGET_SAMPLE_RATE)).round() as i16;
        assert_eq!(samples.first().copied(), Some(start_i));
        assert_eq!(
            samples.last().copied(),
            Some(start_i + (samples.len() as i16) - 1)
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn quarantine_keeps_the_first_corrupt_sample() {
        let dir = TmpDir::new("quarantine");
        let path = dir.0.join("settings.json");
        quarantine_corrupt(&path, b"{broken");
        let backup = dir.0.join("settings.json.corrupt");
        assert_eq!(std::fs::read(&backup).unwrap(), b"{broken");

        quarantine_corrupt(&path, b"{second");
        assert_eq!(
            std::fs::read(&backup).unwrap(),
            b"{broken",
            "已有样本不许被第二次损坏覆盖"
        );
    }

    #[test]
    fn write_atomic_replaces() {
        let dir = std::env::temp_dir().join(format!("oneasr_atomic_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("out.srt");
        write_atomic(&p, "a").unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "a");
        write_atomic(&p, "b").unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "b");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn convert_skips_ffmpeg_for_target_pcm() {
        let dir = std::env::temp_dir().join(format!("oneasr_copy_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("a.wav");
        let dst = dir.join("b.wav");
        let spec = hound::WavSpec {
            channels: TARGET_CHANNELS,
            sample_rate: TARGET_SAMPLE_RATE,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        {
            let mut w = hound::WavWriter::create(&src, spec).unwrap();
            w.write_sample(42i16).unwrap();
            w.finalize().unwrap();
        }
        convert_to_16k_mono_wav(&src, &dst).unwrap();
        assert!(dst.is_file());
        assert!(is_target_pcm_wav(&dst));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn is_digital_silence_wav_and_bulk_slice_handle_zeros_dc_and_speech() {
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let dir = std::env::temp_dir().join(format!(
            "oneasr_silence_slice_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let _cleanup = Cleanup(dir.clone());
        let spec = hound::WavSpec {
            channels: TARGET_CHANNELS,
            sample_rate: TARGET_SAMPLE_RATE,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let write_wav = |name: &str, samples: &[i16]| {
            let p = dir.join(name);
            let mut w = hound::WavWriter::create(&p, spec).unwrap();
            for &s in samples {
                w.write_sample(s).unwrap();
            }
            w.finalize().unwrap();
            p
        };

        assert!(is_digital_silence_wav(&write_wav("empty.wav", &[])));
        assert!(is_digital_silence_wav(&write_wav(
            "zeros.wav",
            &vec![0i16; 40_000]
        )));
        assert!(is_digital_silence_wav(&write_wav(
            "dc.wav",
            &vec![300i16; 40_000]
        )));
        assert!(is_digital_silence_wav(&write_wav(
            "dither.wav",
            &[-1i16, 0, 1, 0, -1, 1]
        )));

        // > 2×64 KiB 的低音量信号（约 -60 dBFS）：不得被误判为数字静音，且跨多轮缓冲切片逐采样一致。
        let speech_like: Vec<i16> = (0..80_000)
            .map(|i| match i {
                72_000 => 32,
                72_001 => -32,
                72_002 => i16::MIN,
                72_003 => i16::MAX,
                _ => 0,
            })
            .collect();
        let src = write_wav("speech.wav", &speech_like);
        assert!(!is_digital_silence_wav(&src));

        let sliced = dir.join("sliced.wav");
        slice_wav(&src, 0.0, 4.5, &sliced).unwrap();
        assert!(is_target_pcm_wav(&sliced));
        let got: Vec<i16> = hound::WavReader::open(&sliced)
            .unwrap()
            .samples::<i16>()
            .map(Result::unwrap)
            .collect();
        assert_eq!(got.len(), 72_000);
        assert_eq!(got, speech_like[..72_000]);

        // 带奇字节填充 JUNK 块与尾随 metadata 块的标准 PCM16 WAV：必须正确跳过并定位 data。
        let junk_wav = dir.join("junk_padded.wav");
        {
            let mut raw = Vec::new();
            let mut data_bytes = Vec::new();
            for s in [0i16, 0, 50, -50] {
                data_bytes.extend_from_slice(&s.to_le_bytes());
            }
            let fmt_bytes: [u8; 16] = {
                let mut f = [0u8; 16];
                f[0..2].copy_from_slice(&1u16.to_le_bytes());
                f[2..4].copy_from_slice(&1u16.to_le_bytes());
                f[4..8].copy_from_slice(&TARGET_SAMPLE_RATE.to_le_bytes());
                f[8..12].copy_from_slice(&(TARGET_SAMPLE_RATE * 2).to_le_bytes());
                f[12..14].copy_from_slice(&2u16.to_le_bytes());
                f[14..16].copy_from_slice(&16u16.to_le_bytes());
                f
            };
            let junk_payload = b"odd";
            let trail_payload = b"meta";
            let riff_payload_len = 4 + (8 + 16) + (8 + 3 + 1) + (8 + data_bytes.len()) + (8 + 4);
            raw.extend_from_slice(b"RIFF");
            raw.extend_from_slice(&(riff_payload_len as u32).to_le_bytes());
            raw.extend_from_slice(b"WAVE");
            raw.extend_from_slice(b"fmt ");
            raw.extend_from_slice(&16u32.to_le_bytes());
            raw.extend_from_slice(&fmt_bytes);
            raw.extend_from_slice(b"JUNK");
            raw.extend_from_slice(&(junk_payload.len() as u32).to_le_bytes());
            raw.extend_from_slice(junk_payload);
            raw.push(0); // odd-byte RIFF pad
            raw.extend_from_slice(b"data");
            raw.extend_from_slice(&(data_bytes.len() as u32).to_le_bytes());
            raw.extend_from_slice(&data_bytes);
            raw.extend_from_slice(b"LIST");
            raw.extend_from_slice(&(trail_payload.len() as u32).to_le_bytes());
            raw.extend_from_slice(trail_payload);
            std::fs::write(&junk_wav, &raw).unwrap();
        }
        assert!(
            !is_target_pcm_wav(&junk_wav),
            "含奇字节填充 JUNK 与尾随 metadata 的非规范 WAV 必须走 FFmpeg 规范化"
        );
        assert!(!is_digital_silence_wav(&junk_wav));
        let junk_sliced = dir.join("junk_sliced.wav");
        slice_wav(&junk_wav, 0.0, 0.001, &junk_sliced).unwrap();
        assert!(is_target_pcm_wav(&junk_sliced));

        // 截断 data 块必须被拒绝（不得误判静音）。
        let trunc_wav = dir.join("truncated.wav");
        let mut trunc_bytes = std::fs::read(&junk_wav).unwrap();
        trunc_bytes.truncate(40);
        std::fs::write(&trunc_wav, &trunc_bytes).unwrap();
        assert!(!is_target_pcm_wav(&trunc_wav));
        assert!(!is_digital_silence_wav(&trunc_wav));

        // WAVE_FORMAT_EXTENSIBLE：16 有效位但物理容器 32 位（block_align = 4），
        // 必须被紧凑 PCM16 校验拒绝，绝不能只扫前半段静音并吞掉后半段语音。
        let ext_wav = dir.join("ext_16in32.wav");
        {
            let mut fmt = [0u8; 40];
            fmt[0..2].copy_from_slice(&0xFFFEu16.to_le_bytes());
            fmt[2..4].copy_from_slice(&1u16.to_le_bytes());
            fmt[4..8].copy_from_slice(&TARGET_SAMPLE_RATE.to_le_bytes());
            fmt[8..12].copy_from_slice(&(TARGET_SAMPLE_RATE * 4).to_le_bytes());
            fmt[12..14].copy_from_slice(&4u16.to_le_bytes()); // block_align = 4
            fmt[14..16].copy_from_slice(&16u16.to_le_bytes()); // bits_per_sample = 16
            fmt[16..18].copy_from_slice(&22u16.to_le_bytes()); // cb_size = 22
            fmt[18..20].copy_from_slice(&16u16.to_le_bytes()); // valid_bits = 16
            fmt[24..40].copy_from_slice(&KSDATAFORMAT_SUBTYPE_PCM);
            let mut data = vec![0u8; 16_000 * 4]; // 1s silence
            for _ in 0..16_000 {
                data.extend_from_slice(&1000i32.to_le_bytes()); // 1s speech
            }
            let riff_len = 4 + (8 + 40) + (8 + data.len());
            let mut raw = Vec::with_capacity(8 + riff_len);
            raw.extend_from_slice(b"RIFF");
            raw.extend_from_slice(&(riff_len as u32).to_le_bytes());
            raw.extend_from_slice(b"WAVEfmt ");
            raw.extend_from_slice(&40u32.to_le_bytes());
            raw.extend_from_slice(&fmt);
            raw.extend_from_slice(b"data");
            raw.extend_from_slice(&(data.len() as u32).to_le_bytes());
            raw.extend_from_slice(&data);
            std::fs::write(&ext_wav, &raw).unwrap();
        }
        assert!(!is_target_pcm_wav(&ext_wav));
        assert!(!is_digital_silence_wav(&ext_wav));
        assert!(slice_wav(&ext_wav, 0.0, 1.0, &dir.join("ext_out.wav")).is_err());
    }

    #[test]
    fn parse_audio_streams_extracts_codecs_and_channels_in_order() {
        let stderr = "\
  Stream #0:0(und): Video: h264 (High), yuv420p, 1920x1080, 25 fps\n\
  Program 1\n\
  Stream #0:3: Audio: pcm_f32le, 44100 Hz, mono, flt, 1411 kb/s\n\
  Stream #0:1(eng): Audio: aac (LC) (mp4a / 0x6134706D), 48000 Hz, stereo, fltp, 192 kb/s\n\
  Program 2\n\
  Stream #0:3: Audio: pcm_f32le, 44100 Hz, mono, flt, 1411 kb/s\n\
  Stream #0:2: Audio: pcm_s16le ([1][0][0][0] / 0x0001), 48000 Hz, 5.1(side), s16, 4608 kb/s\n\
  Stream #0:4: Audio: flac, 48000 Hz, 4 channels, s16\n";
        assert_eq!(
            parse_audio_streams_from_ffmpeg_stderr(stderr),
            vec![
                AudioStreamInfo {
                    codec: "aac".into(),
                    channels: Some(2),
                },
                AudioStreamInfo {
                    codec: "pcm_s16le".into(),
                    channels: Some(6),
                },
                AudioStreamInfo {
                    codec: "pcm_f32le".into(),
                    channels: Some(1),
                },
                AudioStreamInfo {
                    codec: "flac".into(),
                    channels: Some(4),
                },
            ]
        );
    }
}

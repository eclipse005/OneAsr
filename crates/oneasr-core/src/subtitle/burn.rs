//! 硬字幕压制与视频预览帧：候选是随包 ffmpeg（`app_root/bin/ffmpeg`，与转录
//! 管线同位置，用户选的是单一 GPL + libx264 完整构建）加 PATH 绝对目录里的
//! ffmpeg，**按实际能力**（解析 `-filters`/`-encoders`）择优。随包若已能完整
//! 预览且能压制，探测到它即提前返回，PATH 上的程序一次都不执行；只有旧的
//! 精简音频包（只有音频、没有视频解码与 ass）时才回退 PATH 绝对目录找完整
//! 版——它排在最前也绝不能遮挡后面的完整版。音频转写管线走
//! `media::locate_ffmpeg`（优先 bundled 精简版），与本模块的选择逻辑不混用、
//! 保持不变。
//! 只有音频能力的候选永不入选预览/压制；有帧能力无 ass 只做普通帧预览。
//!
//! 安全约束写死在纯函数里（都带跨平台单测）：
//! - PATH 解析只收绝对路径目录、跳过空条目与当前目录，防 cwd 里塞个假
//!   ffmpeg 就被当成系统工具执行（相对 PATH 条目是经典的劫持口）。
//! - 输出路径不许等于输入媒体：路径相等（Windows 大小写不敏感）或同一文件
//!   （canonicalize 后相同）都拒绝，压制永远写新文件。
//! - ass 滤镜的路径转义单独一函数，Windows 的盘符冒号、反斜杠、引号都在
//!   测试里钉着。
//!
//! 能力探测（`-filters` 里有没有 ass、能不能编 libx264）也走纯解析：
/// 外部 ffmpeg 的压制能力各缺一项时界面分别提示，不笼统报「不可用」。
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock, mpsc};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

#[cfg(windows)]
const FFMPEG_NAME: &str = "ffmpeg.exe";
#[cfg(not(windows))]
const FFMPEG_NAME: &str = "ffmpeg";
const CAP_PROBE_TIMEOUT: Duration = Duration::from_secs(15);
const HW_PROBE_TIMEOUT: Duration = Duration::from_secs(2);
const STDERR_TAIL_BYTES: usize = 2048;

/// 视频编码器候选（按平台硬件优先顺序排列，CPU `libx264` 兜底）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BurnEncoder {
    Nvenc,
    Qsv,
    Amf,
    VideoToolbox,
    Libx264,
}

impl BurnEncoder {
    pub fn ffmpeg_name(self) -> &'static str {
        match self {
            Self::Nvenc => "h264_nvenc",
            Self::Qsv => "h264_qsv",
            Self::Amf => "h264_amf",
            Self::VideoToolbox => "h264_videotoolbox",
            Self::Libx264 => "libx264",
        }
    }

    pub fn is_hardware(self) -> bool {
        !matches!(self, Self::Libx264)
    }

    /// 各编码器的 H.264 MP4 兼容参数（质量参数为初始均衡值，不跨编码器横比）。
    pub fn encode_args(self) -> &'static [&'static str] {
        match self {
            Self::Nvenc => &[
                "-c:v",
                "h264_nvenc",
                "-preset",
                "p4",
                "-tune",
                "hq",
                "-rc",
                "vbr",
                "-cq",
                "20",
                "-b:v",
                "0",
                "-pix_fmt",
                "yuv420p",
            ],
            Self::Qsv => &[
                "-c:v",
                "h264_qsv",
                "-preset",
                "medium",
                "-global_quality:v",
                "22",
                "-pix_fmt",
                "nv12",
            ],
            Self::Amf => &[
                "-c:v", "h264_amf", "-quality", "balanced", "-rc", "cqp", "-qp_i", "20", "-qp_p",
                "22", "-qp_b", "24", "-pix_fmt", "yuv420p",
            ],
            Self::VideoToolbox => {
                videotoolbox_encode_args(cfg!(all(target_os = "macos", target_arch = "aarch64")))
            }
            Self::Libx264 => &[
                "-c:v", "libx264", "-preset", "medium", "-crf", "18", "-pix_fmt", "yuv420p",
            ],
        }
    }
}

/// FFmpeg 7.1.2 仅允许 Apple Silicon 使用 VideoToolbox 恒定质量模式（`-q:v`），
/// Intel Mac 必须改用码率模式（`-b:v`）。
fn videotoolbox_encode_args(is_arm64: bool) -> &'static [&'static str] {
    if is_arm64 {
        &[
            "-c:v",
            "h264_videotoolbox",
            "-q:v",
            "65",
            "-allow_sw",
            "0",
            "-pix_fmt",
            "yuv420p",
        ]
    } else {
        &[
            "-c:v",
            "h264_videotoolbox",
            "-b:v",
            "8M",
            "-allow_sw",
            "0",
            "-pix_fmt",
            "yuv420p",
        ]
    }
}

fn aac_bitrate_for_channels(channels: Option<u32>) -> &'static str {
    match channels.unwrap_or(2) {
        1 => "128k",
        2 => "192k",
        3..=6 => "384k",
        _ => "512k",
    }
}

/// MP4 音轨参数：已识别的 `pcm_*` 音轨主动转 AAC 以保证浏览器/播放器兼容性，
/// 其余兼容音轨继续 copy，未知封装不兼容仍保留失败后全轨转 AAC 兜底。
fn audio_encode_args(
    has_aac: bool,
    force_all_aac: bool,
    streams: &[crate::media::AudioStreamInfo],
) -> (Vec<String>, bool) {
    if force_all_aac && has_aac {
        if streams.is_empty() {
            return (
                vec![
                    "-c:a".to_owned(),
                    "aac".to_owned(),
                    "-b:a".to_owned(),
                    "192k".to_owned(),
                ],
                true,
            );
        }
        let mut args = vec!["-c:a".to_owned(), "aac".to_owned()];
        for (idx, stream) in streams.iter().enumerate() {
            args.push(format!("-b:a:{idx}"));
            args.push(aac_bitrate_for_channels(stream.channels).to_owned());
        }
        return (args, true);
    }
    if has_aac
        && streams
            .iter()
            .any(|stream| stream.codec.starts_with("pcm_"))
    {
        let mut args = vec!["-c:a".to_owned(), "copy".to_owned()];
        for (idx, stream) in streams.iter().enumerate() {
            if stream.codec.starts_with("pcm_") {
                args.push(format!("-c:a:{idx}"));
                args.push("aac".to_owned());
                args.push(format!("-b:a:{idx}"));
                args.push(aac_bitrate_for_channels(stream.channels).to_owned());
            }
        }
        return (args, true);
    }
    (vec!["-c:a".to_owned(), "copy".to_owned()], false)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BurnPhase {
    Encoding,
    RetryingCpu,
    Saving,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BurnProgress {
    pub out_sec: f64,
    pub duration_sec: Option<f64>,
    /// 编码期间上限 0.99；仅在进程成功退出并完成发布后由调用方视作完成。
    pub fraction: Option<f32>,
    pub speed: Option<f32>,
    pub encoder: BurnEncoder,
    pub phase: BurnPhase,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BurnOutcome {
    pub output_path: PathBuf,
    pub encoder: BurnEncoder,
    pub fell_back_to_cpu: bool,
    pub transcoded_audio: bool,
}

#[derive(Debug, Clone, Copy)]
pub enum BurnOutputMode<'a> {
    Manual(&'a Path),
    AutoNoClobber { dir: &'a Path, stem: &'a str },
}

/// PATH 上的系统 ffmpeg（绝对路径目录里第一个可执行的）。
/// **故意不看 `bin/`、不看 cwd**：当前目录条目（`.` 或相对目录）一律跳过。
pub fn system_ffmpeg() -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    let dirs: Vec<PathBuf> = std::env::split_paths(&path_var).collect();
    system_ffmpeg_in_dirs(&dirs)
}

/// 纯函数版（可测）：在给定的 PATH 目录表里找系统 ffmpeg。
/// 跳过空条目与非绝对路径目录；只认真实文件（Unix 上还须可执行）。
pub fn system_ffmpeg_in_dirs(dirs: &[PathBuf]) -> Option<PathBuf> {
    dirs.iter()
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(FFMPEG_NAME))
        .find(|candidate| is_runnable_file(candidate))
}

/// 全部视频候选：随包 `bin/ffmpeg`（`app_root` 须为绝对路径，与 PATH 同一条
/// 防劫持口径；与转录管线同位置，不再另设视频版文件名）再加 PATH 绝对目录
/// 里的全部 ffmpeg（不止首个——首个只是精简版时后面的完整版仍要被探测到）。
/// 去重保序，只收真实可运行文件。顺序即探测顺序：随包在前，随包已完整时提前
/// 返回、不再探测 PATH（`resolve_video_ffmpeg`）；最终用哪个由能力
/// （`pick_ffmpeg_candidate`）决定，顺序只在能力同级时作 tie-break。
pub fn ffmpeg_candidates(app_root: Option<&Path>, path_dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let mut push_unique = |candidate: PathBuf| {
        if is_runnable_file(&candidate) && !out.iter().any(|seen| same_path(seen, &candidate)) {
            out.push(candidate);
        }
    };
    if let Some(root) = app_root.filter(|root| root.is_absolute()) {
        let bin = root.join("bin");
        push_unique(bin.join(FFMPEG_NAME));
    }
    for dir in path_dirs.iter().filter(|dir| dir.is_absolute()) {
        push_unique(dir.join(FFMPEG_NAME));
    }
    out
}

/// 运行期候选表：`resolve_app_root` 的随包目录 + 当前 PATH。
pub fn video_ffmpeg_candidates() -> Vec<PathBuf> {
    let root = crate::media::resolve_app_root();
    let dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|var| std::env::split_paths(&var).collect())
        .unwrap_or_default();
    ffmpeg_candidates(root.as_deref(), &dirs)
}

fn is_runnable_file(path: &Path) -> bool {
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

pub(crate) fn ffmpeg_command(ffmpeg: &Path) -> Command {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut cmd = Command::new(ffmpeg);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // 0x0800_0000 = CREATE_NO_WINDOW：console 程序不在桌面应用里弹黑窗。
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

/// 压制需要 ass 和至少一个 H.264 编码器；GPUI 预览只需要纯净帧（scale+fps 配 rawvideo 或 png）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BurnCaps {
    pub has_ass_filter: bool,
    pub has_libx264: bool,
    pub has_nvenc: bool,
    pub has_qsv: bool,
    pub has_amf: bool,
    pub has_videotoolbox: bool,
    pub has_pad_filter: bool,
    pub has_scale_filter: bool,
    pub has_aac: bool,
    /// `scale` + `fps` + `png` 编码器（支持 PNG 单帧/流与 libass 烧帧）。
    pub has_video_frame: bool,
    /// `scale` + `fps` + `rawvideo` 编码器（支持零 PNG 直读 BGRA 帧）。
    pub has_rawvideo: bool,
}

impl BurnCaps {
    pub const NONE: Self = Self {
        has_ass_filter: false,
        has_libx264: false,
        has_nvenc: false,
        has_qsv: false,
        has_amf: false,
        has_videotoolbox: false,
        has_pad_filter: false,
        has_scale_filter: false,
        has_aac: false,
        has_video_frame: false,
        has_rawvideo: false,
    };

    pub fn has_any_hw_encoder(self) -> bool {
        candidate_encoders(self).iter().any(|enc| enc.is_hardware())
    }

    pub fn has_any_h264_encoder(self) -> bool {
        !candidate_encoders(self).is_empty()
    }

    /// 能导出硬字幕 MP4（与帧能力无关：导出不走 png；支持当前平台硬件独占构建）。
    pub fn ready(self) -> bool {
        self.has_ass_filter && self.has_any_h264_encoder()
    }

    /// 能做带字幕样式的预览（libass 烧帧）。
    pub fn can_preview_styled(self) -> bool {
        self.has_ass_filter && self.has_video_frame
    }

    /// 能输出纯净帧（rawvideo 或 png 任一可用），预览字幕由 GPUI 叠加。
    pub fn can_preview_plain(self) -> bool {
        self.has_video_frame || self.has_rawvideo
    }

    /// 完整能力：既能压制（ass+libx264）又能输出预览帧。
    /// 探测到这种候选即可提前返回——后面的候选再完整也不会更好。
    pub fn is_complete(self) -> bool {
        self.ready() && self.can_preview_styled()
    }
}

/// 一台候选 ffmpeg 及其探测结果；`caps: None` 是探测失败（跑不起来），
/// 选择时直接跳过、回退后面的候选。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FfmpegCandidate {
    pub path: PathBuf,
    pub caps: Option<BurnCaps>,
}

/// 压制候选：第一个压制就绪的（ass+libx264）。只有音频的精简版永不入选。
pub fn pick_burn_candidate(candidates: &[FfmpegCandidate]) -> Option<&FfmpegCandidate> {
    candidates
        .iter()
        .find(|candidate| candidate.caps.is_some_and(|caps| caps.ready()))
}

/// 预览候选：先找能烧字幕预览的，没有再找能播普通帧的；纯音频版不入选做预览。
pub fn pick_preview_candidate(candidates: &[FfmpegCandidate]) -> Option<&FfmpegCandidate> {
    candidates
        .iter()
        .find(|candidate| candidate.caps.is_some_and(|caps| caps.can_preview_styled()))
        .or_else(|| {
            candidates
                .iter()
                .find(|candidate| candidate.caps.is_some_and(|caps| caps.can_preview_plain()))
        })
}

/// 界面统一用的一台：先找完整能力的（能压制又能带字幕预览），再按现有降级
/// 走——能压制的、能带字幕预览的、能播普通帧的。完整候选必须排在降级之前：
/// 只按压制能力选会先挑中 ass+libx264 但没有出帧能力的候选，它对压制够
/// 用，却遮挡后面能预览的完整候选。没有 libx264 的完整版仍可入选做预览，
/// 只被 `ready()` 挡在压制外（降级链不变）。
pub fn pick_ffmpeg_candidate(candidates: &[FfmpegCandidate]) -> Option<&FfmpegCandidate> {
    candidates
        .iter()
        .find(|candidate| candidate.caps.is_some_and(|caps| caps.is_complete()))
        .or_else(|| pick_burn_candidate(candidates))
        .or_else(|| pick_preview_candidate(candidates))
}

/// `-filters`/`-encoders` 输出里找精确项：行首标志后第一项即名字。
/// 不能拿 `contains("ass")` 蒙事——`allpass`/`vidstabdetect` 都带 ass 子串，
/// `libx264rgb` 也带 libx264 子串，都不算正主。
fn line_second_field_is(output: &str, name: &str) -> bool {
    output.lines().any(|line| {
        let mut fields = line.split_whitespace();
        let _flags = fields.next();
        fields.next().is_some_and(|field| field == name)
    })
}

/// `-hide_banner -filters` 输出里找精确的 `ass` 视频滤镜行。
pub fn parse_filters_has_ass(output: &str) -> bool {
    line_second_field_is(output, "ass")
}

/// `-hide_banner -encoders` 输出里找 `libx264` 编码器。
pub fn parse_encoders_has_libx264(output: &str) -> bool {
    line_second_field_is(output, "libx264")
}

/// `-hide_banner -encoders` 输出里找 `png` 编码器（单帧与预览流的输出格式）。
pub fn parse_encoders_has_png(output: &str) -> bool {
    line_second_field_is(output, "png")
}

pub fn parse_encoders_has_rawvideo(output: &str) -> bool {
    line_second_field_is(output, "rawvideo")
}

/// 按当前平台顺序过滤出可用编码器候选（硬件优先，CPU `libx264` 兜底）。
pub fn candidate_encoders(caps: BurnCaps) -> Vec<BurnEncoder> {
    candidate_encoders_for_macos(caps, cfg!(target_os = "macos"))
}

fn candidate_encoders_for_macos(caps: BurnCaps, is_macos: bool) -> Vec<BurnEncoder> {
    let order: &[BurnEncoder] = if is_macos {
        &[BurnEncoder::VideoToolbox, BurnEncoder::Libx264]
    } else {
        &[
            BurnEncoder::Nvenc,
            BurnEncoder::Qsv,
            BurnEncoder::Amf,
            BurnEncoder::Libx264,
        ]
    };
    order
        .iter()
        .copied()
        .filter(|enc| match enc {
            BurnEncoder::Nvenc => caps.has_nvenc,
            BurnEncoder::Qsv => caps.has_qsv,
            BurnEncoder::Amf => caps.has_amf,
            BurnEncoder::VideoToolbox => caps.has_videotoolbox,
            BurnEncoder::Libx264 => caps.has_libx264,
        })
        .collect()
}

/// 由两份探测输出纯函数算出一台 ffmpeg 的全部能力（单测直接喂构造输出）。
pub fn burn_caps_from_probe_outputs(filters: &str, encoders: &str) -> BurnCaps {
    let has_scale_fps =
        line_second_field_is(filters, "scale") && line_second_field_is(filters, "fps");
    let raw = parse_encoders_has_rawvideo(encoders);
    BurnCaps {
        has_ass_filter: parse_filters_has_ass(filters),
        has_libx264: parse_encoders_has_libx264(encoders),
        has_nvenc: line_second_field_is(encoders, "h264_nvenc"),
        has_qsv: line_second_field_is(encoders, "h264_qsv"),
        has_amf: line_second_field_is(encoders, "h264_amf"),
        has_videotoolbox: line_second_field_is(encoders, "h264_videotoolbox"),
        has_pad_filter: line_second_field_is(filters, "pad"),
        has_scale_filter: line_second_field_is(filters, "scale"),
        has_aac: line_second_field_is(encoders, "aac"),
        has_rawvideo: has_scale_fps && raw,
        has_video_frame: has_scale_fps && parse_encoders_has_png(encoders),
    }
}

fn append_tail(buf: &mut Vec<u8>, chunk: &[u8], max_bytes: usize) {
    if chunk.len() >= max_bytes {
        buf.clear();
        buf.extend_from_slice(&chunk[chunk.len() - max_bytes..]);
        return;
    }
    let overflow = buf
        .len()
        .saturating_add(chunk.len())
        .saturating_sub(max_bytes);
    if overflow > 0 {
        buf.drain(0..overflow);
    }
    buf.extend_from_slice(chunk);
}

fn drain_stderr_tail(pipe: Option<std::process::ChildStderr>) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let mut tail = Vec::new();
        if let Some(mut p) = pipe {
            let mut chunk = [0u8; 4096];
            loop {
                match p.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => append_tail(&mut tail, &chunk[..n], STDERR_TAIL_BYTES),
                }
            }
        }
        String::from_utf8_lossy(&tail).into_owned()
    })
}

fn run_probe(ffmpeg: &Path, args: &[&str], timeout: Duration) -> Option<String> {
    let mut cmd = ffmpeg_command(ffmpeg);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().ok()?;
    let mut out_pipe = child.stdout.take();
    let stderr_reader = drain_stderr_tail(child.stderr.take());
    let reader = thread::spawn(move || {
        let mut buf = String::new();
        if let Some(pipe) = out_pipe.as_mut() {
            let _ = pipe.read_to_string(&mut buf);
        }
        buf
    });
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => thread::sleep(Duration::from_millis(30)),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let out = reader.join().unwrap_or_default();
    let _ = stderr_reader.join();
    // -filters/-encoders 正常退出码是 0；非 0 多半是跑不起来的假二进制。
    match status {
        Some(s) if s.success() => Some(out),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HwProbeResult {
    Available,
    Unavailable,
    Timeout,
}

type HwProbeKey = (PathBuf, u64, Option<SystemTime>, BurnEncoder);

fn hw_probe_cache() -> &'static Mutex<HashMap<HwProbeKey, bool>> {
    static CACHE: OnceLock<Mutex<HashMap<HwProbeKey, bool>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn ffmpeg_identity_key(ffmpeg: &Path, encoder: BurnEncoder) -> Option<HwProbeKey> {
    let meta = std::fs::metadata(ffmpeg).ok()?;
    Some((
        ffmpeg.to_path_buf(),
        meta.len(),
        meta.modified().ok(),
        encoder,
    ))
}

/// 仅在错误与具体输入无关（缺少驱动/编码器/设备）时允许缓存不可用结论，
/// 防止某个异常尺寸/损坏文件或暂时设备繁忙永久把后续任务锁死在 CPU。
fn should_cache_hw_probe(res: HwProbeResult, encoder: BurnEncoder, stderr: &str) -> Option<bool> {
    match res {
        HwProbeResult::Available => Some(true),
        HwProbeResult::Timeout => None,
        HwProbeResult::Unavailable => is_permanent_hw_unavailable(encoder, stderr).then_some(false),
    }
}

fn is_permanent_hw_unavailable(encoder: BurnEncoder, stderr: &str) -> bool {
    let lower = stderr.to_ascii_lowercase();
    if [
        "no space left",
        "permission denied",
        "no such file",
        "invalid data found",
        "error reinitializing filters",
        "error opening input",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
    {
        return false;
    }
    let enc_name = encoder.ffmpeg_name();
    // 仅负缓存确定与输入和设备繁忙无关的硬缺失（缺少当前编码器/驱动库/驱动版本过低），
    // 避免 NVENC "no capable devices found"（可能因分辨率超限）或 VideoToolbox
    // "busy, or not supported" 把后续正常任务永久锁死在 CPU。
    for line in lower.lines() {
        let missing_this_encoder = line.contains(enc_name)
            && (line.contains("unknown encoder") || line.contains("encoder not found"));
        if missing_this_encoder {
            return true;
        }
        if encoder == BurnEncoder::Nvenc
            && [
                "cannot load nvcuda",
                "libcuda",
                "driver does not support the required nvenc",
            ]
            .iter()
            .any(|needle| line.contains(needle))
        {
            return true;
        }
    }
    false
}

/// 按需用真实输入做 1 帧空输出探测（无需 `lavfi`），可取消、限时；
/// 与正式导出共用相同的偶数尺寸滤镜；仅缓存成功或确定与输入无关的不可用结果。
fn probe_hw_encoder(
    ffmpeg: &Path,
    video: &Path,
    encoder: BurnEncoder,
    even_filter: Option<&str>,
    cancelled: &dyn Fn() -> bool,
) -> HwProbeResult {
    let cache_key = ffmpeg_identity_key(ffmpeg, encoder);
    if let Some(ref key) = cache_key
        && let Some(&ok) = hw_probe_cache()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(key)
    {
        return if ok {
            HwProbeResult::Available
        } else {
            HwProbeResult::Unavailable
        };
    }
    let mut cmd = ffmpeg_command(ffmpeg);
    cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-i"])
        .arg(video)
        .args(["-map", "0:V:0", "-an"]);
    if let Some(vf) = even_filter {
        cmd.args(["-vf", vf]);
    }
    cmd.args(["-frames:v", "1"])
        .args(encoder.encode_args())
        .args(["-abort_on", "empty_output", "-f", "null", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let Ok(mut child) = cmd.spawn() else {
        return HwProbeResult::Unavailable;
    };
    let stderr_reader = drain_stderr_tail(child.stderr.take());
    let deadline = Instant::now() + HW_PROBE_TIMEOUT;
    let res = loop {
        if cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            let _ = stderr_reader.join();
            return HwProbeResult::Timeout;
        }
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break HwProbeResult::Available,
            Ok(Some(_)) => break HwProbeResult::Unavailable,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                break HwProbeResult::Timeout;
            }
            Ok(None) => thread::sleep(Duration::from_millis(25)),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break HwProbeResult::Unavailable;
            }
        }
    };
    let stderr = stderr_reader.join().unwrap_or_default();
    if let Some(key) = cache_key
        && let Some(cached) = should_cache_hw_probe(res, encoder, &stderr)
    {
        hw_probe_cache()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, cached);
    }
    res
}

/// 探测一台 ffmpeg 是否能压制。跑不起来（假文件/权限）返回 `Err` 说明。
pub fn probe_burn_caps(ffmpeg: &Path) -> Result<BurnCaps, String> {
    let filters = run_probe(ffmpeg, &["-hide_banner", "-filters"], CAP_PROBE_TIMEOUT)
        .ok_or_else(|| format!("ffmpeg probe failed: {}", ffmpeg.display()))?;
    let encoders = run_probe(ffmpeg, &["-hide_banner", "-encoders"], CAP_PROBE_TIMEOUT)
        .ok_or_else(|| format!("ffmpeg probe failed: {}", ffmpeg.display()))?;
    Ok(burn_caps_from_probe_outputs(&filters, &encoders))
}

/// 探测一台候选并装箱；跑不起来 `caps: None`（选择时跳过它回退后面的）。
pub fn probe_ffmpeg_candidate(path: &Path) -> FfmpegCandidate {
    FfmpegCandidate {
        path: path.to_path_buf(),
        caps: probe_burn_caps(path).ok(),
    }
}

/// 按给定探测函数依次探测候选并择优：碰到完整能力（能压制 + 能带字幕预览）
/// 即提前返回、不再探测后面的候选；一个完整能力都没有才把探测过的拿
/// `pick_ffmpeg_candidate` 走现有降级。随包候选排第一，所以随包完整构建在位
/// 时 PATH 上的 ffmpeg 一次都不被执行（探测本身就是执行候选程序）；随包是
/// 旧的音频精简包时才继续往 PATH 绝对目录找完整版。
fn resolve_from_probe(
    paths: &[PathBuf],
    probe: impl Fn(&Path) -> Option<BurnCaps>,
) -> Option<FfmpegCandidate> {
    let mut probed: Vec<FfmpegCandidate> = Vec::new();
    for path in paths {
        let candidate = FfmpegCandidate {
            path: path.clone(),
            caps: probe(path),
        };
        if candidate.caps.is_some_and(|caps| caps.is_complete()) {
            return Some(candidate);
        }
        probed.push(candidate);
    }
    pick_ffmpeg_candidate(&probed).cloned()
}

/// 探测候选并按能力择优一台（随包在前、PATH 在后）：随包已完整时提前返回、
/// 不执行 PATH 上的程序；随包只有音频能力时继续探测 PATH 完整版；全程没有
/// 完整版才按降级（能压制 → 能带字幕预览 → 能播普通帧）选一台。探测在后台
/// 线程调用，候选表通常只有一两台。
pub fn resolve_video_ffmpeg() -> Option<FfmpegCandidate> {
    resolve_from_probe(&video_ffmpeg_candidates(), |path| {
        probe_burn_caps(path).ok()
    })
}

/// 输出路径合格性：结果的 `Err` 是给用户看的短句（英文短码，界面侧翻双语）。
///
/// - 输出不许等于输入（路径字面相等，Windows 上大小写不敏感地比；两边都
///   存在时再 canonicalize 比一次，防 `a/../a` 这类绕法）；
/// - 输出必须是 `.mp4`（压制口径定死 MP4，H.264+AAC 兼容性最好）；
/// - 输出父目录必须已存在（文件对话框保证，代码里再挡一道——不替用户
///   凭空建目录，建错地方比报错难找）。
pub fn validate_burn_output(video: &Path, output: &Path) -> Result<(), &'static str> {
    let ext_ok = output
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("mp4"));
    if !ext_ok {
        return Err("output-ext");
    }
    if same_path(video, output) {
        return Err("output-is-source");
    }
    if let (Ok(cv), Ok(co)) = (std::fs::canonicalize(video), std::fs::canonicalize(output))
        && cv == co
    {
        return Err("output-is-source");
    }
    if let Some(parent) = output.parent()
        && !parent.as_os_str().is_empty()
        && !parent.is_dir()
    {
        return Err("output-dir-missing");
    }
    Ok(())
}

/// 路径是否同一文件（字面比对，Windows 大小写不敏感）：两边都先绝对化再比。
/// 相对路径先拼上 cwd 再比——`clip.mp4` 与 `./clip.mp4`、与绝对路径指同一
/// 文件时都要认出来，不然「禁止覆盖」形同虚设。
pub fn same_path(a: &Path, b: &Path) -> bool {
    let abs = |p: &Path| {
        let joined = if p.is_absolute() {
            p.to_path_buf()
        } else {
            std::env::current_dir()
                .map(|cwd| cwd.join(p))
                .unwrap_or_else(|_| p.to_path_buf())
        };
        normalize_path(&joined)
    };
    let (na, nb) = (abs(a), abs(b));
    if cfg!(windows) {
        na.to_string_lossy()
            .eq_ignore_ascii_case(&nb.to_string_lossy())
    } else {
        na == nb
    }
}

/// 词法归一：去掉 `.` 段、把 `x/../` 对消（不碰文件系统，不解符号链接）。
fn normalize_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        use std::path::Component;
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// ass 滤镜参数里的路径转义：`ass='C\:/a/b.ass'` 这一路子。
/// 滤镜图里 `:` 分隔选项、`'` 是引用符、`\` 是转义符，Windows 盘符与
/// 反斜杠全要处理：先反斜杠转正斜杠，再转义引号与冒号，最后单引号包裹。
fn escape_filter_path(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    let mut escaped = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\'' => escaped.push_str("\\'"),
            ':' => escaped.push_str("\\:"),
            _ => escaped.push(ch),
        }
    }
    escaped
}

/// `ass='…'`，或者带上 libass 的字体目录：`ass='…':fontsdir='…'`。
/// 转义规则与 [`ass_filter_arg`] 相同。`fonts_dir` 为空时不写 `fontsdir`。
pub fn ass_filter_arg_with_fontsdir(ass_path: &Path, fonts_dir: Option<&Path>) -> String {
    let ass = escape_filter_path(ass_path);
    match fonts_dir {
        Some(dir) => format!("ass='{ass}':fontsdir='{}'", escape_filter_path(dir)),
        None => format!("ass='{ass}'"),
    }
}

pub fn ass_filter_arg(ass_path: &Path) -> String {
    ass_filter_arg_with_fontsdir(ass_path, None)
}

/// 压制错误（界面侧翻成双语短句，详情保留在 `message` 里给诊断行）。
#[derive(Debug)]
pub enum BurnError {
    /// ffmpeg 子进程非零退出，带截断的 stderr 尾巴。
    Failed(String),
    /// 用户点了取消，子进程已被杀。
    Cancelled,
    /// 工作文件准备失败（ASS/帧写临时目录）。
    Io(String),
}

/// 把 ASS 文本写到临时文件并返回路径（简单唯一名，避开空格/中文进滤镜路径）。
/// 文件名只含 pid + 流水号，滤镜转义只需应付盘符与 Temp 下的用户名。
fn write_temp_ass(ass_text: &str, tag: &str) -> Result<PathBuf, BurnError> {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU32, Ordering};
    static COUNTER: OnceLock<AtomicU32> = OnceLock::new();
    let counter = COUNTER.get_or_init(|| AtomicU32::new(1));
    let seq = counter.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join("oneasr-subtitle-burn");
    std::fs::create_dir_all(&dir).map_err(|e| BurnError::Io(e.to_string()))?;
    let path = dir.join(format!("{tag}_{}_{seq}.ass", std::process::id()));
    std::fs::write(&path, ass_text).map_err(|e| BurnError::Io(e.to_string()))?;
    Ok(path)
}

fn even_dimension_filter(has_pad_filter: bool, has_scale_filter: bool) -> Option<&'static str> {
    if has_pad_filter {
        Some("pad=ceil(iw/2)*2:ceil(ih/2)*2:0:0")
    } else if has_scale_filter {
        Some("scale=ceil(iw/2)*2:ceil(ih/2)*2")
    } else {
        None
    }
}

/// 构造字幕烧录滤镜：有 `pad` 时补齐 1px 黑边保原画，否则仅在确认存在 `scale` 时使用偶数缩放。
pub fn burn_video_filter(
    ass_path: &Path,
    fonts_dir: Option<&Path>,
    has_pad_filter: bool,
    has_scale_filter: bool,
) -> String {
    let ass = ass_filter_arg_with_fontsdir(ass_path, fonts_dir);
    match even_dimension_filter(has_pad_filter, has_scale_filter) {
        Some(vf) => format!("{ass},{vf}"),
        None => ass,
    }
}

/// 逐组解析 FFmpeg `-progress pipe:1` 输出（优先 `out_time_us`，次选 `out_time`）。
/// 不采信单位有历史歧义的 `out_time_ms`；忽略负值/`N/A`/畸形行；遇到 `progress=` 才提交。
#[derive(Debug, Default)]
struct ProgressParser {
    out_time_us: Option<i64>,
    out_time_hms_sec: Option<f64>,
    speed: Option<f32>,
}

impl ProgressParser {
    fn feed_line(&mut self, line: &str) -> Option<(f64, Option<f32>)> {
        let (key, val) = line.trim().split_once('=')?;
        let val = val.trim();
        match key.trim() {
            "out_time_us" => {
                self.out_time_us = val.parse::<i64>().ok().filter(|&us| us >= 0);
            }
            "out_time" => {
                self.out_time_hms_sec = parse_ffmpeg_hms(val);
            }
            "speed" => {
                self.speed = val
                    .strip_suffix('x')
                    .unwrap_or(val)
                    .trim()
                    .parse::<f32>()
                    .ok()
                    .filter(|s| s.is_finite() && *s > 0.0);
            }
            "progress" if matches!(val, "continue" | "end") => {
                // 先整体取走本组状态，确保无效时间戳不会把上一组的 speed 遗留到下一组。
                let pending = std::mem::take(self);
                let sec = pending
                    .out_time_us
                    .map(|us| us as f64 / 1_000_000.0)
                    .or(pending.out_time_hms_sec)?;
                if sec.is_finite() && sec >= 0.0 {
                    return Some((sec, pending.speed));
                }
            }
            _ => {}
        }
        None
    }
}

fn parse_ffmpeg_hms(value: &str) -> Option<f64> {
    if value.is_empty() || value.starts_with('-') || value.eq_ignore_ascii_case("n/a") {
        return None;
    }
    let mut parts = value.split(':');
    let h: f64 = parts.next()?.parse().ok()?;
    let m: f64 = parts.next()?.parse().ok()?;
    let s: f64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || h < 0.0 || m < 0.0 || s < 0.0 {
        return None;
    }
    let total = h * 3600.0 + m * 60.0 + s;
    total.is_finite().then_some(total)
}

fn compute_progress_fraction(out_sec: f64, duration_sec: Option<f64>) -> Option<f32> {
    let dur = duration_sec.filter(|d| d.is_finite() && *d > 0.0)?;
    Some((out_sec / dur).clamp(0.0, 0.99) as f32)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BurnFailureKind {
    AudioMux,
    EncoderOrHw,
    Fatal,
}

/// 统一错误分类：先排除输入/磁盘/权限/滤镜等不可重试错误，再判音频封装，
/// 最后仅匹配当前视频编码器的明确故障特征，未知错误一律直出不重试。
fn classify_burn_failure(encoder: BurnEncoder, stderr: &str) -> BurnFailureKind {
    let lower = stderr.to_ascii_lowercase();
    const NON_RETRYABLE: &[&str] = &[
        "no space left",
        "permission denied",
        "no such file",
        "invalid data found",
        "could not open ass",
        "libass",
        "error reinitializing filters",
        "unable to open font",
        "error opening input",
        "read-only file system",
    ];
    if NON_RETRYABLE.iter().any(|needle| lower.contains(needle)) {
        return BurnFailureKind::Fatal;
    }

    let audio_mux = lower.contains("could not find tag for codec")
        || lower.contains("codec not currently supported in container")
        || lower.contains("currently not supported in container")
        || (lower.contains("error initializing output stream")
            && lower.contains("audio")
            && !lower.contains("encoder"));
    if audio_mux {
        return BurnFailureKind::AudioMux;
    }

    if !encoder.is_hardware() {
        return BurnFailureKind::Fatal;
    }

    let enc_name = encoder.ffmpeg_name();
    let is_current_hw_fault = lower.lines().any(|line| {
        if line.contains("aost#") || line.contains("audio") || line.contains("/aac") {
            return false;
        }
        // 要求编码器标识与明确故障出现在同一行，防止两段无关日志或 AAC 打开失败误触发 CPU 回退。
        let common_this_enc = line.contains(enc_name)
            && [
                "error while opening encoder",
                "unknown encoder",
                "encoder not found",
                "incompatible pixel format",
            ]
            .iter()
            .any(|needle| line.contains(needle));
        if common_this_enc {
            return true;
        }
        match encoder {
            BurnEncoder::Nvenc => [
                "cannot load nvcuda",
                "libcuda",
                "no nvenc capable devices",
                "no capable devices found",
                "openencodesessionex failed",
                "driver does not support the required nvenc",
            ]
            .iter()
            .any(|needle| line.contains(needle)),
            BurnEncoder::Qsv => [
                "mfx_err",
                "error creating a mfx session",
                "error initializing a mfx session",
            ]
            .iter()
            .any(|needle| line.contains(needle)),
            BurnEncoder::Amf => {
                line.contains("failed to create amf")
                    || line.contains("dll amfrt64.dll failed to open")
            }
            BurnEncoder::VideoToolbox => line.contains("vtcompressionsession"),
            BurnEncoder::Libx264 => false,
        }
    });
    if is_current_hw_fault {
        BurnFailureKind::EncoderOrHw
    } else {
        BurnFailureKind::Fatal
    }
}

/// 给子进程跑 ffmpeg（支持 `-progress pipe:1` 实时进度与取消轮询）。
/// stdout 与 stderr 并发持续排空，stderr 只留尾部 2048 字节当错误详情。
fn run_ffmpeg_with_progress(
    cmd: &mut Command,
    duration_sec: Option<f64>,
    encoder: BurnEncoder,
    cancelled: &dyn Fn() -> bool,
    on_progress: &mut dyn FnMut(BurnProgress),
) -> Result<(), BurnError> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| BurnError::Failed(e.to_string()))?;
    let stdout_pipe = child.stdout.take();
    let stderr_reader = drain_stderr_tail(child.stderr.take());
    let (tx, rx) = mpsc::channel::<(f64, Option<f32>)>();
    let stdout_reader = thread::spawn(move || {
        if let Some(pipe) = stdout_pipe {
            let mut reader = BufReader::new(pipe);
            let mut line = String::new();
            let mut parser = ProgressParser::default();
            loop {
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        if let Some(sample) = parser.feed_line(&line) {
                            let _ = tx.send(sample);
                        }
                    }
                }
            }
        }
    });
    let emit_latest = |latest: (f64, Option<f32>), cb: &mut dyn FnMut(BurnProgress)| {
        let (out_sec, speed) = latest;
        cb(BurnProgress {
            out_sec,
            duration_sec,
            fraction: compute_progress_fraction(out_sec, duration_sec),
            speed,
            encoder,
            phase: BurnPhase::Encoding,
        });
    };
    let status = loop {
        let mut latest = None;
        while let Ok(sample) = rx.try_recv() {
            latest = Some(sample);
        }
        if let Some(sample) = latest {
            emit_latest(sample, on_progress);
        }
        if cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            let _ = stdout_reader.join();
            let _ = stderr_reader.join();
            return Err(BurnError::Cancelled);
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => thread::sleep(Duration::from_millis(50)),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_reader.join();
                let _ = stderr_reader.join();
                return Err(BurnError::Failed(e.to_string()));
            }
        }
    };
    let _ = stdout_reader.join();
    let mut latest = None;
    while let Ok(sample) = rx.try_recv() {
        latest = Some(sample);
    }
    if let Some(sample) = latest {
        emit_latest(sample, on_progress);
    }
    let stderr = stderr_reader.join().unwrap_or_default();
    if !status.success() {
        return Err(BurnError::Failed(stderr));
    }
    Ok(())
}

fn run_ffmpeg(cmd: &mut Command, cancelled: &dyn Fn() -> bool) -> Result<(), BurnError> {
    run_ffmpeg_with_progress(cmd, None, BurnEncoder::Libx264, cancelled, &mut |_| {})
}

/// 抽一帧（预览用）：在 `at_sec` 处取帧，`ass_text` 有值时把字幕烧上去，
/// 写 PNG 字节回传。用 `-ss` 在 `-i` 前快速定位；帧带字幕是因为参数改变时
/// 要看的正是当前帧的样式效果，与压制共用同一 ASS 文件、同一 ass 滤镜。
/// 无 ass 滤镜的 ffmpeg 走 `None`：只出画面帧，调用方必须明示样式未渲染。
fn extract_frame_inner(
    ffmpeg: &Path,
    video: &Path,
    ass_text: Option<&str>,
    fonts_dir: Option<&Path>,
    at_sec: f64,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<u8>, BurnError> {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU32, Ordering};
    static FRAME_SEQ: OnceLock<AtomicU32> = OnceLock::new();
    let counter = FRAME_SEQ.get_or_init(|| AtomicU32::new(1));
    let seq = counter.fetch_add(1, Ordering::Relaxed);

    let ass_path = ass_text
        .map(|text| write_temp_ass(text, "preview"))
        .transpose()?;
    let out_path = std::env::temp_dir()
        .join("oneasr-subtitle-burn")
        .join(format!("frame_{}_{seq}.png", std::process::id()));
    let result = (|| -> Result<Vec<u8>, BurnError> {
        let mut cmd = ffmpeg_command(ffmpeg);
        cmd.args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostdin",
            // 输入侧快速定位会重置时间戳；保留从媒体起点计算的时间供 libass 选句。
            "-copyts",
            "-start_at_zero",
            "-ss",
            &format!("{:.3}", at_sec.max(0.0)),
            "-i",
        ])
        .arg(video);
        if let Some(path) = &ass_path {
            cmd.args(["-vf", &ass_filter_arg_with_fontsdir(path, fonts_dir)]);
        }
        cmd.args(["-frames:v", "1", "-y"]).arg(&out_path);
        run_ffmpeg(&mut cmd, cancelled)?;
        let bytes = std::fs::read(&out_path).map_err(|e| BurnError::Io(e.to_string()))?;
        if bytes.is_empty() {
            return Err(BurnError::Failed("empty frame".to_string()));
        }
        Ok(bytes)
    })();
    if let Some(path) = &ass_path {
        let _ = std::fs::remove_file(path);
    }
    let _ = std::fs::remove_file(&out_path);
    result
}

/// 带字幕的一帧（libass 烧录）。
pub fn extract_burned_frame(
    ffmpeg: &Path,
    video: &Path,
    ass_text: &str,
    at_sec: f64,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<u8>, BurnError> {
    extract_frame_inner(ffmpeg, video, Some(ass_text), None, at_sec, cancelled)
}

pub fn extract_burned_frame_with_fonts(
    ffmpeg: &Path,
    video: &Path,
    ass_text: &str,
    fonts_dir: Option<&Path>,
    at_sec: f64,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<u8>, BurnError> {
    extract_frame_inner(ffmpeg, video, Some(ass_text), fonts_dir, at_sec, cancelled)
}

/// 普通一帧（无 ass 滤镜时）：只有画面，字幕样式没有被渲染，界面须明示降级。
pub fn extract_plain_frame(
    ffmpeg: &Path,
    video: &Path,
    at_sec: f64,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<u8>, BurnError> {
    extract_frame_inner(ffmpeg, video, None, None, at_sec, cancelled)
}

/// 连续预览共用一次解码进程。接收端只缓存少量帧，拖动、暂停、换片时释放
/// 接收端即可让解码线程退出。先在原片坐标上绘制字幕，再缩到预览尺寸。
pub const PREVIEW_FPS: u64 = 24;

pub fn preview_stream(
    ffmpeg: PathBuf,
    video: PathBuf,
    ass: String,
    start_ms: u64,
) -> std::sync::mpsc::Receiver<Vec<u8>> {
    preview_stream_inner(ffmpeg, video, Some(ass), None, start_ms)
}

pub fn preview_stream_with_fonts(
    ffmpeg: PathBuf,
    video: PathBuf,
    ass: String,
    fonts_dir: Option<&Path>,
    start_ms: u64,
) -> std::sync::mpsc::Receiver<Vec<u8>> {
    preview_stream_inner(
        ffmpeg,
        video,
        Some(ass),
        fonts_dir.map(Path::to_path_buf),
        start_ms,
    )
}

/// 普通预览流（无 ass 滤镜时）：只有画面帧，字幕样式没有被渲染。
pub fn preview_stream_plain(
    ffmpeg: PathBuf,
    video: PathBuf,
    start_ms: u64,
) -> std::sync::mpsc::Receiver<Vec<u8>> {
    preview_stream_inner(ffmpeg, video, None, None, start_ms)
}

fn preview_stream_inner(
    ffmpeg: PathBuf,
    video: PathBuf,
    ass: Option<String>,
    fonts_dir: Option<PathBuf>,
    start_ms: u64,
) -> std::sync::mpsc::Receiver<Vec<u8>> {
    let (tx, rx) = std::sync::mpsc::sync_channel(3);
    thread::spawn(move || {
        let ass_path = match &ass {
            Some(text) => match write_temp_ass(text, "play") {
                Ok(path) => Some(path),
                Err(_) => return,
            },
            None => None,
        };
        let mut filter_parts: Vec<String> = Vec::new();
        if let Some(path) = &ass_path {
            filter_parts.push(ass_filter_arg_with_fontsdir(path, fonts_dir.as_deref()));
        }
        filter_parts.push("setpts=PTS-STARTPTS".to_string());
        filter_parts.push(format!("fps={PREVIEW_FPS}"));
        filter_parts.push("scale='min(960,iw)':-2".to_string());
        let filter = filter_parts.join(",");
        let child = ffmpeg_command(&ffmpeg)
            .args([
                "-v",
                "error",
                "-nostdin",
                "-copyts",
                "-start_at_zero",
                "-ss",
                &format!("{:.3}", start_ms as f64 / 1000.),
                "-i",
            ])
            .arg(video)
            .args([
                "-an",
                "-vf",
                &filter,
                "-c:v",
                "png",
                "-compression_level",
                "1",
                "-f",
                "image2pipe",
                "pipe:1",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        if let Ok(mut child) = child {
            if let Some(pipe) = child.stdout.take() {
                let mut reader = std::io::BufReader::new(pipe);
                while let Some(frame) = next_png(&mut reader) {
                    if tx.send(frame).is_err() {
                        break;
                    }
                }
            }
            let _ = child.kill();
            let _ = child.wait();
        }
        if let Some(path) = ass_path {
            let _ = std::fs::remove_file(path);
        }
    });
    rx
}

// 按 PNG 块长度分帧，避免把压缩数据里碰巧出现的签名当成下一张图。
pub(crate) fn next_png(reader: &mut impl Read) -> Option<Vec<u8>> {
    let mut frame = vec![0; 8];
    reader.read_exact(&mut frame).ok()?;
    if frame != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    loop {
        let mut header = [0u8; 8];
        reader.read_exact(&mut header).ok()?;
        let len = u32::from_be_bytes(header[..4].try_into().ok()?) as usize;
        if len > 16_777_216 || frame.len() > 16_777_216 {
            return None;
        }
        frame.extend_from_slice(&header);
        let begin = frame.len();
        frame.resize(begin + len + 4, 0);
        reader.read_exact(&mut frame[begin..]).ok()?;
        if &header[4..] == b"IEND" {
            return Some(frame);
        }
    }
}

/// 压制：同一 ASS + libass 烧进新 MP4，音频原样保留（`copy`）。
/// 这是同步阻塞调用，界面侧必须放后台线程并经消息通道回结果，可取消。
/// 输出先写临时名、成功后改名——取消/失败不留半截文件冒充成品。
pub fn burn_mp4(
    ffmpeg: &Path,
    video: &Path,
    ass_text: &str,
    output: &Path,
    cancelled: &dyn Fn() -> bool,
) -> Result<(), BurnError> {
    burn_mp4_with_fonts(ffmpeg, video, ass_text, output, None, cancelled)
}

/// 压制默认文件名：源名 + `-hardsub.mp4`（ASCII 安全，GUI 与管线共用）。
pub fn burn_output_name(video: &Path) -> String {
    let stem = video
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "video".to_string());
    format!("{stem}-hardsub.mp4")
}

/// 自动压制无覆盖分配：优先 `{stem}-hardsub.mp4`，若与源视频同路径或已存在，
/// 依次尝试 `{stem}-hardsub-2.mp4`、`-3.mp4`……确保无人值守批处理永不覆盖已有文件。
pub fn allocate_unique_burn_path(dir: &Path, stem: &str, video: &Path) -> PathBuf {
    let clean_stem = if stem.trim().is_empty() {
        "video"
    } else {
        stem.trim()
    };
    let first = dir.join(format!("{clean_stem}-hardsub.mp4"));
    if !first.exists() && !same_path(video, &first) {
        return first;
    }
    for n in 2..=9999u32 {
        let candidate = dir.join(format!("{clean_stem}-hardsub-{n}.mp4"));
        if !candidate.exists() && !same_path(video, &candidate) {
            return candidate;
        }
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    dir.join(format!("{clean_stem}-hardsub-{stamp}.mp4"))
}

/// 原子无覆盖发布临时 MP4：用 `hard_link` 抢占目标路径（NTFS/ext4/APFS 上均不覆盖），
/// 若目标已被并发任务抢先创建（`AlreadyExists`），则始终以原始 `base_stem` 递增后缀重试。
fn publish_no_clobber(
    tmp_out: &Path,
    dir: &Path,
    base_stem: &str,
    video: &Path,
) -> Result<PathBuf, BurnError> {
    let clean_stem = if base_stem.trim().is_empty() {
        "video"
    } else {
        base_stem.trim()
    };
    for n in 1..=9999u32 {
        let candidate = if n == 1 {
            dir.join(format!("{clean_stem}-hardsub.mp4"))
        } else {
            dir.join(format!("{clean_stem}-hardsub-{n}.mp4"))
        };
        if same_path(video, &candidate) {
            continue;
        }
        match std::fs::hard_link(tmp_out, &candidate) {
            Ok(()) => {
                let _ = std::fs::remove_file(tmp_out);
                return Ok(candidate);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(BurnError::Io(e.to_string())),
        }
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let candidate = dir.join(format!("{clean_stem}-hardsub-{stamp}.mp4"));
    std::fs::hard_link(tmp_out, &candidate).map_err(|e| BurnError::Io(e.to_string()))?;
    let _ = std::fs::remove_file(tmp_out);
    Ok(candidate)
}

pub fn burn_mp4_with_fonts(
    ffmpeg: &Path,
    video: &Path,
    ass_text: &str,
    output: &Path,
    fonts_dir: Option<&Path>,
    cancelled: &dyn Fn() -> bool,
) -> Result<(), BurnError> {
    let caps = probe_burn_caps(ffmpeg).unwrap_or(BurnCaps {
        has_ass_filter: true,
        has_libx264: true,
        ..BurnCaps::NONE
    });
    burn_mp4_with_options(
        ffmpeg,
        caps,
        video,
        ass_text,
        BurnOutputMode::Manual(output),
        fonts_dir,
        None,
        cancelled,
        &mut |_| {},
    )
    .map(|_| ())
}

/// 自动压制入口：不覆盖目标位置已有文件，并发下以 `hard_link` 原子抢占新后缀名。
pub fn burn_mp4_no_clobber(
    ffmpeg: &Path,
    video: &Path,
    ass_text: &str,
    dir: &Path,
    stem: &str,
    fonts_dir: Option<&Path>,
    cancelled: &dyn Fn() -> bool,
) -> Result<PathBuf, BurnError> {
    let caps = probe_burn_caps(ffmpeg).unwrap_or(BurnCaps {
        has_ass_filter: true,
        has_libx264: true,
        ..BurnCaps::NONE
    });
    burn_mp4_with_options(
        ffmpeg,
        caps,
        video,
        ass_text,
        BurnOutputMode::AutoNoClobber { dir, stem },
        fonts_dir,
        None,
        cancelled,
        &mut |_| {},
    )
    .map(|out| out.output_path)
}

#[allow(clippy::too_many_arguments)]
pub fn burn_mp4_with_options(
    ffmpeg: &Path,
    caps: BurnCaps,
    video: &Path,
    ass_text: &str,
    mode: BurnOutputMode<'_>,
    fonts_dir: Option<&Path>,
    duration_sec: Option<f64>,
    cancelled: &dyn Fn() -> bool,
    on_progress: &mut dyn FnMut(BurnProgress),
) -> Result<BurnOutcome, BurnError> {
    let candidates = candidate_encoders(caps);
    if candidates.is_empty() {
        return Err(BurnError::Failed("no supported H.264 encoder".to_owned()));
    }
    let initial_output = match mode {
        BurnOutputMode::Manual(out) => out.to_path_buf(),
        BurnOutputMode::AutoNoClobber { dir, stem } => allocate_unique_burn_path(dir, stem, video),
    };
    validate_burn_output(video, &initial_output)
        .map_err(|code| BurnError::Failed(code.to_string()))?;
    let parent = initial_output
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let tmp_stem = initial_output
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("out")
        .to_owned();
    if cancelled() {
        return Err(BurnError::Cancelled);
    }
    let audio_streams = if caps.has_aac {
        crate::media::probe_audio_streams_with_cancel(ffmpeg, video, cancelled)
            .map_err(|_| BurnError::Cancelled)?
    } else {
        Vec::new()
    };
    let (_, proactive_transcoded) = audio_encode_args(caps.has_aac, false, &audio_streams);
    let ass_path = write_temp_ass(ass_text, "burn")?;
    let even_filter = even_dimension_filter(caps.has_pad_filter, caps.has_scale_filter);
    let filter_arg = burn_video_filter(
        &ass_path,
        fonts_dir,
        caps.has_pad_filter,
        caps.has_scale_filter,
    );
    let outcome = burn_with_runner(
        &candidates,
        caps.has_aac,
        duration_sec,
        cancelled,
        on_progress,
        |enc| {
            if !enc.is_hardware() {
                return true;
            }
            matches!(
                probe_hw_encoder(ffmpeg, video, enc, even_filter, cancelled),
                HwProbeResult::Available
            )
        },
        |attempt, enc, transcode_audio, on_progress| {
            let tmp_out = parent.join(format!(
                ".{tmp_stem}.burning-{}-{}-{attempt}.mp4",
                std::process::id(),
                SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos()
            ));
            let mut cmd = ffmpeg_command(ffmpeg);
            cmd.args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-nostdin",
                "-y",
                "-progress",
                "pipe:1",
                "-nostats",
                "-stats_period",
                "0.25",
                "-i",
            ])
            .arg(video)
            .args(["-map", "0:V:0", "-map", "0:a?", "-vf", &filter_arg])
            .args(enc.encode_args());
            let (audio_args, _) = audio_encode_args(caps.has_aac, transcode_audio, &audio_streams);
            cmd.args(&audio_args);
            cmd.args(["-movflags", "+faststart"]).arg(&tmp_out);
            match run_ffmpeg_with_progress(&mut cmd, duration_sec, enc, cancelled, on_progress) {
                Ok(()) => Ok(tmp_out),
                Err(err) => {
                    let _ = std::fs::remove_file(&tmp_out);
                    Err(err)
                }
            }
        },
        |tmp_out| match mode {
            BurnOutputMode::AutoNoClobber { stem, .. } => {
                publish_no_clobber(tmp_out, &parent, stem, video)
            }
            BurnOutputMode::Manual(out) => {
                std::fs::rename(tmp_out, out).map_err(|e| BurnError::Io(e.to_string()))?;
                Ok(out.to_path_buf())
            }
        },
    )
    .map(|mut out| {
        out.transcoded_audio |= proactive_transcoded;
        out
    });
    let _ = std::fs::remove_file(&ass_path);
    outcome
}

#[allow(clippy::too_many_arguments)]
fn burn_with_runner(
    candidates: &[BurnEncoder],
    has_aac: bool,
    duration_sec: Option<f64>,
    cancelled: &dyn Fn() -> bool,
    on_progress: &mut dyn FnMut(BurnProgress),
    mut probe_ok: impl FnMut(BurnEncoder) -> bool,
    mut run_attempt: impl FnMut(
        usize,
        BurnEncoder,
        bool,
        &mut dyn FnMut(BurnProgress),
    ) -> Result<PathBuf, BurnError>,
    publish: impl FnOnce(&Path) -> Result<PathBuf, BurnError>,
) -> Result<BurnOutcome, BurnError> {
    let mut attempt = 0usize;
    let mut fell_back_to_cpu = false;
    let mut last_err: Option<BurnError> = None;
    let mut tried_hw = false;

    for &encoder in candidates {
        if cancelled() {
            return Err(BurnError::Cancelled);
        }
        if !probe_ok(encoder) {
            if cancelled() {
                return Err(BurnError::Cancelled);
            }
            continue;
        }
        if tried_hw && !encoder.is_hardware() {
            fell_back_to_cpu = true;
            on_progress(BurnProgress {
                out_sec: 0.0,
                duration_sec,
                fraction: None,
                speed: None,
                encoder,
                phase: BurnPhase::RetryingCpu,
            });
        }
        if encoder.is_hardware() {
            tried_hw = true;
        }
        let mut transcode_audio = false;
        loop {
            if cancelled() {
                return Err(BurnError::Cancelled);
            }
            attempt += 1;
            match run_attempt(attempt, encoder, transcode_audio, on_progress) {
                Ok(tmp_out) => {
                    if cancelled() {
                        let _ = std::fs::remove_file(&tmp_out);
                        return Err(BurnError::Cancelled);
                    }
                    on_progress(BurnProgress {
                        out_sec: duration_sec.unwrap_or(0.0),
                        duration_sec,
                        fraction: compute_progress_fraction(
                            duration_sec.unwrap_or(0.0),
                            duration_sec,
                        ),
                        speed: None,
                        encoder,
                        phase: BurnPhase::Saving,
                    });
                    // Saving 回调期间也可能触发取消：publish 前做最后一次检查。
                    if cancelled() {
                        let _ = std::fs::remove_file(&tmp_out);
                        return Err(BurnError::Cancelled);
                    }
                    match publish(&tmp_out) {
                        Ok(output_path) => {
                            return Ok(BurnOutcome {
                                output_path,
                                encoder,
                                fell_back_to_cpu,
                                transcoded_audio: transcode_audio,
                            });
                        }
                        Err(err) => {
                            let _ = std::fs::remove_file(&tmp_out);
                            return Err(err);
                        }
                    }
                }
                Err(BurnError::Cancelled) => return Err(BurnError::Cancelled),
                Err(BurnError::Failed(stderr)) => match classify_burn_failure(encoder, &stderr) {
                    BurnFailureKind::AudioMux if has_aac && !transcode_audio => {
                        transcode_audio = true;
                        continue;
                    }
                    BurnFailureKind::EncoderOrHw if encoder.is_hardware() => {
                        last_err = Some(BurnError::Failed(stderr));
                        break;
                    }
                    _ => return Err(BurnError::Failed(stderr)),
                },
                Err(err) => return Err(err),
            }
        }
    }
    Err(last_err.unwrap_or_else(|| BurnError::Failed("no usable video encoder".to_owned())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocate_unique_burn_path_avoids_existing_and_source() {
        let dir = std::env::temp_dir().join(format!(
            "oneasr_burn_unique_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone());

        let src = dir.join("clip.mp4");
        std::fs::write(&src, b"src").unwrap();
        assert_eq!(burn_output_name(&src), "clip-hardsub.mp4");
        assert_eq!(burn_output_name(Path::new("a.b.mkv")), "a.b-hardsub.mp4");
        assert_eq!(burn_output_name(Path::new("noext")), "noext-hardsub.mp4");

        assert_eq!(
            allocate_unique_burn_path(&dir, "clip", &src),
            dir.join("clip-hardsub.mp4")
        );
        std::fs::write(dir.join("clip-hardsub.mp4"), b"1").unwrap();
        std::fs::write(dir.join("clip-hardsub-2.mp4"), b"2").unwrap();
        assert_eq!(
            allocate_unique_burn_path(&dir, "clip", &src),
            dir.join("clip-hardsub-3.mp4")
        );

        let tmp = dir.join(".clip.tmp.mp4");
        std::fs::write(&tmp, b"new").unwrap();
        let published = publish_no_clobber(&tmp, &dir, "clip", &src).unwrap();
        assert_eq!(published, dir.join("clip-hardsub-3.mp4"));
        assert_eq!(std::fs::read(&published).unwrap(), b"new");
        assert_eq!(std::fs::read(dir.join("clip-hardsub.mp4")).unwrap(), b"1");
        assert_eq!(std::fs::read(dir.join("clip-hardsub-2.mp4")).unwrap(), b"2");
        assert!(!tmp.exists(), "publish 成功后应清理临时源文件");
    }

    fn stub_named(dir: &Path, name: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, b"stub").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        path
    }

    fn stub_ffmpeg(dir: &Path) -> PathBuf {
        stub_named(dir, FFMPEG_NAME)
    }

    struct TmpDir(PathBuf);
    impl TmpDir {
        fn new(tag: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("oneasr_burn_{tag}_{}", std::process::id()));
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
    impl std::ops::Deref for TmpDir {
        type Target = Path;
        fn deref(&self) -> &Path {
            &self.0
        }
    }

    #[test]
    fn system_ffmpeg_search_skips_relative_and_empty_dirs() {
        let tmp = TmpDir::new("path");
        let good = tmp.join("good");
        std::fs::create_dir_all(&good).unwrap();
        let stub = stub_ffmpeg(&good);
        // 相对目录里放的“ffmpeg”绝不许被选中（cwd 劫持口）。
        let rel = PathBuf::from("relbin");
        let fake = tmp.join("relbin");
        std::fs::create_dir_all(&fake).unwrap();
        stub_ffmpeg(&fake);

        let dirs = vec![PathBuf::new(), rel, good.clone(), fake];
        assert_eq!(system_ffmpeg_in_dirs(&dirs), Some(stub));
        // 只剩相对目录时无解，返回 None（界面走“缺组件”提示，不静默用 bundled）。
        assert_eq!(system_ffmpeg_in_dirs(&[PathBuf::from(".")]), None);
        assert_eq!(system_ffmpeg_in_dirs(&[]), None);
        let _ = stub;
    }

    #[test]
    fn validate_burn_output_blocks_overwriting_the_source() {
        let tmp = TmpDir::new("validate");
        let video = tmp.join("clip.mp4");
        std::fs::write(&video, b"x").unwrap();
        // 原样同路径。
        assert_eq!(
            validate_burn_output(&video, &video),
            Err("output-is-source")
        );
        // 带 ./ 段的同文件路径也不能绕过。
        let dotty = tmp.join(".").join("clip.mp4");
        assert_eq!(
            validate_burn_output(&video, &dotty),
            Err("output-is-source"),
            "./ 段归一后仍是同一文件"
        );
        // 不同名新文件放行。
        let fresh = tmp.join("clip-hardsub.mp4");
        assert_eq!(validate_burn_output(&video, &fresh), Ok(()));
        // 非 mp4 一律拒（.mkv/.mov 都不许，压制口径只做 MP4）。
        assert_eq!(
            validate_burn_output(&video, &tmp.join("clip-hardsub.mkv")),
            Err("output-ext")
        );
        #[cfg(windows)]
        {
            // Windows 大小写不敏感：CLIP.MP4 是同一文件。
            let upper = tmp.join("CLIP.MP4");
            assert_eq!(
                validate_burn_output(&video, &upper),
                Err("output-is-source"),
                "Windows 路径大小写不敏感，同文件须拦下"
            );
        }
    }

    #[test]
    fn validate_burn_output_requires_existing_parent_dir() {
        let tmp = TmpDir::new("parent");
        let video = tmp.join("clip.mp4");
        std::fs::write(&video, b"x").unwrap();
        let inside_missing = tmp.join("no-such-dir").join("out.mp4");
        assert_eq!(
            validate_burn_output(&video, &inside_missing),
            Err("output-dir-missing")
        );
        // 已存在的目录放行（上一个断言只换目录，证明拒的是目录不是别的）。
        assert_eq!(validate_burn_output(&video, &tmp.join("out.mp4")), Ok(()));
    }

    #[test]
    fn ass_filter_arg_escapes_windows_path_punctuation() {
        let path = Path::new(r"C:\Users\A B\temp\burn_1.ass");
        assert_eq!(ass_filter_arg(path), "ass='C\\:/Users/A B/temp/burn_1.ass'");
        // 单引号须转义，不然引号对不齐、滤镜图解析直接炸。
        let quoted = PathBuf::from("a'b").join("x.ass");
        let arg = ass_filter_arg(&quoted);
        assert!(arg.starts_with("ass='") && arg.ends_with('\''), "{arg}");
        assert!(arg.contains("\\'"), "内嵌单引号要转义：{arg}");
        // Unix 路径无冒号无反斜杠，原样（加引号）。
        assert_eq!(ass_filter_arg(Path::new("/tmp/x.ass")), "ass='/tmp/x.ass'");
    }

    #[test]
    fn ass_filter_arg_with_fontsdir_escapes_drive_space_quotes_and_unix() {
        let ass = Path::new(r"C:\Users\A B\temp\burn_1.ass");
        let fonts = Path::new(r"C:\Program Files\OneAsr\fonts");
        assert_eq!(
            ass_filter_arg_with_fontsdir(ass, Some(fonts)),
            "ass='C\\:/Users/A B/temp/burn_1.ass':fontsdir='C\\:/Program Files/OneAsr/fonts'"
        );
        let quoted = PathBuf::from("a'b").join("x.ass");
        let quoted_dir = PathBuf::from("q'fonts");
        let arg = ass_filter_arg_with_fontsdir(&quoted, Some(&quoted_dir));
        assert!(arg.contains("fontsdir="), "{arg}");
        assert!(arg.contains("\\'"), "内嵌单引号要转义：{arg}");
        assert_eq!(
            ass_filter_arg_with_fontsdir(
                Path::new("/tmp/x.ass"),
                Some(Path::new("/opt/OneAsr/fonts"))
            ),
            "ass='/tmp/x.ass':fontsdir='/opt/OneAsr/fonts'"
        );
        assert_eq!(
            ass_filter_arg_with_fontsdir(Path::new("/tmp/x.ass"), None),
            ass_filter_arg(Path::new("/tmp/x.ass"))
        );
    }

    #[test]
    fn caps_parsers_match_exact_filter_and_encoder_names() {
        let filters = "Filters:\n  TSC allpass            A->A       Apply an all-pass filter.\n ... ass               V->V       Render ASS subtitles onto input video using the libass library.\n ... subtitles         V->V       Render text subtitles onto input video.\n";
        assert!(parse_filters_has_ass(filters), "精确命中 ass 行");
        let without = "Filters:\n ... subtitles         V->V       Render text subtitles.\n";
        assert!(!parse_filters_has_ass(without), "subtitles 不算 ass");
        let only_allpass = " ... allpass           A->A       x\n";
        assert!(
            !parse_filters_has_ass(only_allpass),
            "allpass 带 ass 子串但不是 ass 滤镜，contains 蒙事就会误报"
        );

        let encoders = " V..... = Video\n ------\n V....D libx264              libx264 H.264\n V....D libx264rgb           libx264 RGB\n A..... aac                 AAC\n";
        assert!(parse_encoders_has_libx264(encoders));
        assert!(!parse_encoders_has_libx264(" A..... aac  AAC\n"));
        // 名字里带 libx264 子串的别名不算正主（行里第一项须正好是 libx264）。
        assert!(!parse_encoders_has_libx264(" V..... libx264fake  x\n"));
    }

    #[test]
    fn burn_caps_ready_needs_both() {
        assert!(
            BurnCaps {
                has_ass_filter: true,
                has_libx264: true,
                has_video_frame: true,
                ..BurnCaps::NONE
            }
            .ready()
        );
        // 硬件独占构建仅在当前平台候选非空时算就绪，避免跨平台错判。
        assert!(
            BurnCaps {
                has_ass_filter: true,
                has_nvenc: !cfg!(target_os = "macos"),
                has_videotoolbox: cfg!(target_os = "macos"),
                ..BurnCaps::NONE
            }
            .ready()
        );
        assert!(
            !BurnCaps {
                has_ass_filter: true,
                has_nvenc: cfg!(target_os = "macos"),
                has_videotoolbox: !cfg!(target_os = "macos"),
                ..BurnCaps::NONE
            }
            .ready(),
            "非当前平台的硬件编码器不能判定为 ready"
        );
        assert!(
            !BurnCaps {
                has_ass_filter: true,
                has_video_frame: true,
                ..BurnCaps::NONE
            }
            .ready()
        );
        assert!(
            !BurnCaps {
                has_ass_filter: false,
                has_libx264: true,
                has_video_frame: true,
                ..BurnCaps::NONE
            }
            .ready()
        );
    }

    #[test]
    fn hwaccel_encoder_order_filter_progress_and_tail_helpers() {
        let caps = burn_caps_from_probe_outputs(
            " ... ass V->V x\n ... pad V->V x\n ... scale V->V x\n ... fps V->V x\n",
            " V....D h264_nvenc x\n V....D h264_qsv x\n V....D h264_amf x\n V....D h264_videotoolbox x\n V....D libx264 x\n A....D aac x\n",
        );
        assert!(caps.has_any_hw_encoder() && caps.has_pad_filter && caps.has_aac);
        assert_eq!(
            candidate_encoders_for_macos(caps, true),
            vec![BurnEncoder::VideoToolbox, BurnEncoder::Libx264]
        );
        assert_eq!(
            candidate_encoders_for_macos(caps, false),
            vec![
                BurnEncoder::Nvenc,
                BurnEncoder::Qsv,
                BurnEncoder::Amf,
                BurnEncoder::Libx264,
            ]
        );
        assert!(
            burn_video_filter(Path::new("/tmp/a.ass"), None, true, true)
                .contains(",pad=ceil(iw/2)*2:ceil(ih/2)*2:0:0")
        );
        assert!(
            burn_video_filter(Path::new("/tmp/a.ass"), None, false, true)
                .contains(",scale=ceil(iw/2)*2:ceil(ih/2)*2")
        );
        let no_resize = burn_video_filter(Path::new("/tmp/a.ass"), None, false, false);
        assert!(!no_resize.contains(",pad=") && !no_resize.contains(",scale="));

        let mut parser = ProgressParser::default();
        assert_eq!(parser.feed_line("out_time_us=-5"), None);
        assert_eq!(
            parser.feed_line("progress=continue"),
            None,
            "负 out_time_us 提交时必须被丢弃"
        );
        assert_eq!(parser.feed_line("out_time_ms=999999999"), None);
        assert_eq!(
            parser.feed_line("progress=continue"),
            None,
            "out_time_ms 不得被误解析为进度"
        );
        assert_eq!(parser.feed_line("speed=9.9x"), None);
        assert_eq!(parser.feed_line("out_time=N/A"), None);
        assert_eq!(
            parser.feed_line("progress=continue"),
            None,
            "N/A 不得产出进度"
        );
        assert_eq!(parser.feed_line("out_time_us=5000000"), None);
        assert_eq!(
            parser.feed_line("progress=continue"),
            Some((5.0, None)),
            "上一组无效进度里的 speed 不得遗留到下一组"
        );
        assert_eq!(parser.feed_line("speed=2.5x"), None);
        assert_eq!(parser.feed_line("out_time_us=12500000"), None);
        assert_eq!(parser.feed_line("out_time_ms=999999999"), None);
        assert_eq!(
            parser.feed_line("progress=continue"),
            Some((12.5, Some(2.5)))
        );
        assert_eq!(parser.feed_line("out_time=00:01:02.500000"), None);
        assert_eq!(parser.feed_line("progress=end"), Some((62.5, None)));
        assert_eq!(compute_progress_fraction(100.0, Some(100.0)), Some(0.99));
        assert_eq!(compute_progress_fraction(5.0, None), None);

        let mut tail = Vec::new();
        append_tail(&mut tail, b"0123456789", 4);
        assert_eq!(&tail, b"6789");
        append_tail(&mut tail, b"ab", 4);
        assert_eq!(&tail, b"89ab");

        assert_eq!(
            classify_burn_failure(BurnEncoder::Nvenc, "Cannot load nvcuda.dll"),
            BurnFailureKind::EncoderOrHw
        );
        assert_eq!(
            classify_burn_failure(
                BurnEncoder::Nvenc,
                "[vost#0:0/h264_nvenc @ 0x1] Error while opening encoder"
            ),
            BurnFailureKind::EncoderOrHw
        );
        assert_eq!(
            classify_burn_failure(
                BurnEncoder::Nvenc,
                "[aost#0:1/aac @ 0x1] Error while opening encoder"
            ),
            BurnFailureKind::Fatal,
            "音频 AAC 打开失败不得误判为视频硬件故障"
        );
        assert_eq!(
            classify_burn_failure(
                BurnEncoder::Nvenc,
                "h264_nvenc initialized\nSome unrelated error"
            ),
            BurnFailureKind::Fatal,
            "跨行无关日志不得拼成硬件故障"
        );
        assert_eq!(
            classify_burn_failure(BurnEncoder::Nvenc, "h264_nvenc: No space left on device"),
            BurnFailureKind::Fatal
        );
        assert_eq!(
            classify_burn_failure(
                BurnEncoder::Nvenc,
                "No space left on device: Could not find tag for codec pcm_s16le"
            ),
            BurnFailureKind::Fatal
        );
        assert_eq!(
            classify_burn_failure(BurnEncoder::Nvenc, "Metadata comment: encoded with nvenc"),
            BurnFailureKind::Fatal
        );
        assert_eq!(
            classify_burn_failure(BurnEncoder::Nvenc, "Could not open ass file"),
            BurnFailureKind::Fatal
        );
        assert_eq!(
            classify_burn_failure(BurnEncoder::Nvenc, "Error initializing output stream"),
            BurnFailureKind::Fatal
        );
        assert_eq!(
            classify_burn_failure(
                BurnEncoder::Libx264,
                "Could not find tag for codec pcm_s16le in stream #1"
            ),
            BurnFailureKind::AudioMux
        );
        assert_eq!(
            should_cache_hw_probe(HwProbeResult::Available, BurnEncoder::Nvenc, ""),
            Some(true)
        );
        assert_eq!(
            should_cache_hw_probe(
                HwProbeResult::Unavailable,
                BurnEncoder::Nvenc,
                "Width not divisible by 2"
            ),
            None,
            "与输入相关的探测失败不得污染缓存"
        );
        assert_eq!(
            should_cache_hw_probe(
                HwProbeResult::Unavailable,
                BurnEncoder::Nvenc,
                "No capable devices found"
            ),
            None,
            "NVENC no capable devices found 可能因分辨率超限触发，不得永久缓存"
        );
        assert_eq!(
            classify_burn_failure(
                BurnEncoder::Qsv,
                "[vost#0:0 @ 000001fc7bd5ebc0] Unknown encoder 'h264_qsv'\n\
                 [vost#0:0 @ 000001fc7bd5ebc0] Error selecting an encoder\n\
                 Error opening output file -.\n\
                 Error opening output files: Encoder not found"
            ),
            BurnFailureKind::EncoderOrHw,
            "真实 FFmpeg 缺编码器尾部包含 Error opening output file，不得误判 Fatal"
        );
        assert_eq!(
            classify_burn_failure(
                BurnEncoder::Qsv,
                "[vost#0:0 @ 0x1] Unknown encoder 'h264_qsv'\nPermission denied"
            ),
            BurnFailureKind::Fatal,
            "混入权限错误时仍必须优先按 Fatal 处理"
        );
        assert_eq!(
            classify_burn_failure(BurnEncoder::Nvenc, "Unknown encoder 'aac'"),
            BurnFailureKind::Fatal
        );
        assert_eq!(
            classify_burn_failure(
                BurnEncoder::Amf,
                "[h264_amf @ 0x1] DLL amfrt64.dll failed to open"
            ),
            BurnFailureKind::EncoderOrHw
        );
        assert_eq!(
            should_cache_hw_probe(
                HwProbeResult::Unavailable,
                BurnEncoder::Amf,
                "[h264_amf @ 0x1] DLL amfrt64.dll failed to open"
            ),
            None,
            "AMF DLL 加载失败可能来自临时环境/依赖问题，不永久负缓存"
        );
        assert!(videotoolbox_encode_args(true).contains(&"-q:v"));
        assert!(
            videotoolbox_encode_args(false).contains(&"-b:v")
                && !videotoolbox_encode_args(false).contains(&"-q:v"),
            "Intel Mac 不支持 VideoToolbox 恒定质量 -q:v"
        );
        let (audio_args, proactive) = audio_encode_args(
            true,
            false,
            &[
                crate::media::AudioStreamInfo {
                    codec: "aac".into(),
                    channels: Some(2),
                },
                crate::media::AudioStreamInfo {
                    codec: "pcm_s16le".into(),
                    channels: Some(6),
                },
            ],
        );
        assert!(proactive);
        assert_eq!(
            audio_args,
            vec!["-c:a", "copy", "-c:a:1", "aac", "-b:a:1", "384k"]
        );
        let (copy_args, proactive_copy) = audio_encode_args(
            true,
            false,
            &[crate::media::AudioStreamInfo {
                codec: "aac".into(),
                channels: Some(2),
            }],
        );
        assert!(!proactive_copy);
        assert_eq!(copy_args, vec!["-c:a", "copy"]);
        let (all_aac_args, all_aac_flag) = audio_encode_args(
            true,
            true,
            &[
                crate::media::AudioStreamInfo {
                    codec: "pcm_alaw".into(),
                    channels: Some(1),
                },
                crate::media::AudioStreamInfo {
                    codec: "opus".into(),
                    channels: Some(6),
                },
            ],
        );
        assert!(all_aac_flag);
        assert_eq!(
            all_aac_args,
            vec!["-c:a", "aac", "-b:a:0", "128k", "-b:a:1", "384k"]
        );
        assert_eq!(
            should_cache_hw_probe(
                HwProbeResult::Unavailable,
                BurnEncoder::VideoToolbox,
                "[h264_videotoolbox @ 0x1] Try -allow_sw 1. The hardware encoder may be busy, or not supported."
            ),
            None,
            "VideoToolbox 繁忙错误不得永久缓存"
        );
        assert_eq!(
            should_cache_hw_probe(
                HwProbeResult::Unavailable,
                BurnEncoder::Nvenc,
                "Unknown encoder 'aac'"
            ),
            None,
            "缺失非当前视频编码器不得负缓存"
        );
        assert_eq!(
            should_cache_hw_probe(
                HwProbeResult::Unavailable,
                BurnEncoder::Nvenc,
                "Cannot load nvcuda.dll"
            ),
            Some(false)
        );
        assert_eq!(
            should_cache_hw_probe(HwProbeResult::Timeout, BurnEncoder::Nvenc, ""),
            None
        );
    }

    #[test]
    fn burn_orchestration_handles_hw_fallback_audio_retry_and_cancel() {
        let dir = std::env::temp_dir().join(format!(
            "oneasr_burn_orch_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone());

        // 1. 硬件失败 → 发 RetryingCpu → CPU 音频 copy 失败 → 同编码器转 AAC 成功。
        let mut phases = Vec::new();
        let mut calls = Vec::new();
        let out = burn_with_runner(
            &[BurnEncoder::Nvenc, BurnEncoder::Libx264],
            true,
            Some(10.0),
            &|| false,
            &mut |p| phases.push((p.encoder, p.phase)),
            |_| true,
            |attempt, enc, transcode_audio, _| {
                calls.push((enc, transcode_audio));
                match (enc, transcode_audio) {
                    (BurnEncoder::Nvenc, false) => {
                        Err(BurnError::Failed("Cannot load nvcuda.dll".into()))
                    }
                    (BurnEncoder::Libx264, false) => Err(BurnError::Failed(
                        "Could not find tag for codec pcm_s16le".into(),
                    )),
                    (BurnEncoder::Libx264, true) => {
                        let tmp = dir.join(format!("tmp_{attempt}.mp4"));
                        std::fs::write(&tmp, b"ok").unwrap();
                        Ok(tmp)
                    }
                    _ => unreachable!(),
                }
            },
            |tmp| {
                let dst = dir.join("final.mp4");
                std::fs::rename(tmp, &dst).unwrap();
                Ok(dst)
            },
        )
        .unwrap();
        assert_eq!(out.encoder, BurnEncoder::Libx264);
        assert!(out.fell_back_to_cpu);
        assert!(out.transcoded_audio);
        assert_eq!(
            calls,
            vec![
                (BurnEncoder::Nvenc, false),
                (BurnEncoder::Libx264, false),
                (BurnEncoder::Libx264, true),
            ]
        );
        assert!(phases.contains(&(BurnEncoder::Libx264, BurnPhase::RetryingCpu)));
        assert!(phases.contains(&(BurnEncoder::Libx264, BurnPhase::Saving)));

        // 2. 磁盘满等非编码器错误不触发硬件→CPU 全片重跑。
        let mut non_enc_calls = 0usize;
        let err = burn_with_runner(
            &[BurnEncoder::Nvenc, BurnEncoder::Libx264],
            true,
            Some(10.0),
            &|| false,
            &mut |_| {},
            |_| true,
            |_, _, _, _| {
                non_enc_calls += 1;
                Err(BurnError::Failed("No space left on device".into()))
            },
            |_| unreachable!(),
        )
        .unwrap_err();
        assert!(matches!(err, BurnError::Failed(_)));
        assert_eq!(non_enc_calls, 1);

        // 3. 硬件尝试中被取消：立即返回 Cancelled，不回退 CPU。
        let mut cancel_calls = 0usize;
        let err = burn_with_runner(
            &[BurnEncoder::Nvenc, BurnEncoder::Libx264],
            true,
            Some(10.0),
            &|| false,
            &mut |_| {},
            |_| true,
            |_, _, _, _| {
                cancel_calls += 1;
                Err(BurnError::Cancelled)
            },
            |_| unreachable!(),
        )
        .unwrap_err();
        assert!(matches!(err, BurnError::Cancelled));
        assert_eq!(cancel_calls, 1);

        // 4. 发布前若已取消：清理临时文件并返回 Cancelled。
        let cancel_flag = std::cell::Cell::new(false);
        let tmp_race = dir.join("race.mp4");
        let err = burn_with_runner(
            &[BurnEncoder::Libx264],
            false,
            Some(10.0),
            &|| cancel_flag.get(),
            &mut |_| {},
            |_| true,
            |_, _, _, _| {
                std::fs::write(&tmp_race, b"half").unwrap();
                cancel_flag.set(true);
                Ok(tmp_race.clone())
            },
            |_| panic!("取消后不得发布"),
        )
        .unwrap_err();
        assert!(matches!(err, BurnError::Cancelled));
        assert!(!tmp_race.exists(), "取消后必须删除临时输出");

        // 5. Saving 回调期间才置取消：publish 前必须再次拦截并清理临时文件。
        let saving_cancel = std::cell::Cell::new(false);
        let tmp_saving = dir.join("saving_cancel.mp4");
        let err = burn_with_runner(
            &[BurnEncoder::Libx264],
            false,
            Some(10.0),
            &|| saving_cancel.get(),
            &mut |p| {
                if p.phase == BurnPhase::Saving {
                    saving_cancel.set(true);
                }
            },
            |_| true,
            |_, _, _, _| {
                std::fs::write(&tmp_saving, b"done").unwrap();
                Ok(tmp_saving.clone())
            },
            |_| panic!("Saving 回调期间取消后不得发布"),
        )
        .unwrap_err();
        assert!(matches!(err, BurnError::Cancelled));
        assert!(!tmp_saving.exists());

        // 6. AAC 重试前若已取消：不得启动第二次编码。
        let mux_cancel = std::cell::Cell::new(false);
        let mut mux_calls = 0usize;
        let err = burn_with_runner(
            &[BurnEncoder::Libx264],
            true,
            Some(10.0),
            &|| mux_cancel.get(),
            &mut |_| {},
            |_| true,
            |_, _, _, _| {
                mux_calls += 1;
                mux_cancel.set(true);
                Err(BurnError::Failed(
                    "Could not find tag for codec pcm_s16le".into(),
                ))
            },
            |_| unreachable!(),
        )
        .unwrap_err();
        assert!(matches!(err, BurnError::Cancelled));
        assert_eq!(mux_calls, 1);
    }

    #[test]
    fn rawvideo_capability() {
        let enc = " V..... rawvideo raw video";
        assert!(parse_encoders_has_rawvideo(enc));
        assert!(!parse_encoders_has_rawvideo(" V..... other rawvideo"));
        let caps = burn_caps_from_probe_outputs(" ... scale x\n ... fps x", enc);
        assert!(caps.has_rawvideo && caps.can_preview_plain());
        assert!(!burn_caps_from_probe_outputs(" ... scale x", enc).has_rawvideo);
    }
    #[test]
    fn burn_caps_from_probe_outputs_classifies_full_and_audio_only() {
        let full_filters = " ... ass               V->V       x\n ... scale             V->V       x\n ... fps               V->V       x\n";
        let full_encoders = " V....D libx264              x\n VF...D png                  x\n A..... aac                 x\n";
        let caps = burn_caps_from_probe_outputs(full_filters, full_encoders);
        assert!(caps.ready() && caps.can_preview_styled() && caps.can_preview_plain());
        assert!(caps.is_complete(), "压制与带字幕预览都行才算完整：{caps:?}");

        // 能压制但没有 png 编码器：ready 为真、帧能力为假、不算完整——
        // 这种候选绝不能在统一选择时遮挡后面的完整候选（见 pick 测试）。
        let no_png_encoders = " V....D libx264              x\n A..... aac                 x\n";
        let no_png = burn_caps_from_probe_outputs(full_filters, no_png_encoders);
        assert!(no_png.ready(), "ass+x264 已够压制：{no_png:?}");
        assert!(!no_png.has_video_frame, "缺 png 时帧能力须为假：{no_png:?}");
        assert!(!no_png.can_preview_styled() && !no_png.is_complete());

        // 随包精简版：只有音频编码器与 allpass，没有画面解码/帧能力。
        let lite_filters = " ... allpass           A->A       x\n";
        let lite_encoders = " A..... aac                 AAC\n A..... libmp3lame          x\n";
        let lite = burn_caps_from_probe_outputs(lite_filters, lite_encoders);
        assert_eq!(
            lite,
            BurnCaps {
                has_aac: true,
                ..BurnCaps::NONE
            }
        );
        assert!(
            !lite.ready() && !lite.can_preview_plain() && !lite.can_preview_styled(),
            "纯音频版绝不能被选来做预览或压制"
        );
    }

    #[test]
    fn burn_ffmpeg_candidate_picks_by_capability_not_order() {
        let cand = |name: &str, caps: Option<BurnCaps>| FfmpegCandidate {
            path: PathBuf::from(name),
            caps,
        };
        let audio_only = BurnCaps::NONE;
        let plain = BurnCaps {
            has_ass_filter: false,
            has_libx264: false,
            has_video_frame: true,
            ..BurnCaps::NONE
        };
        let styled_no_x264 = BurnCaps {
            has_ass_filter: true,
            has_libx264: false,
            has_video_frame: true,
            ..BurnCaps::NONE
        };
        let full = BurnCaps {
            has_ass_filter: true,
            has_libx264: true,
            has_video_frame: true,
            ..BurnCaps::NONE
        };
        let picked = |candidate: Option<&FfmpegCandidate>| candidate.map(|c| c.path.clone());
        // 精简版排最前也不遮挡：压制选完整版，预览选第一个能烧字幕的。
        let all = vec![
            cand("bundled-lite", Some(audio_only)),
            cand("plain", Some(plain)),
            cand("styled-no-x264", Some(styled_no_x264)),
            cand("full", Some(full)),
        ];
        assert_eq!(
            picked(pick_burn_candidate(&all)),
            Some(PathBuf::from("full"))
        );
        assert_eq!(
            picked(pick_preview_candidate(&all)),
            Some(PathBuf::from("styled-no-x264")),
            "无 libx264 只限制硬压，带字幕预览仍可选它"
        );
        assert_eq!(
            picked(pick_ffmpeg_candidate(&all)),
            Some(PathBuf::from("full"))
        );
        // 只剩能播帧无 ass 的：统一候选是它（普通预览），但压制入选为无、
        // 带字幕预览能力为假——界面据此明示降级，不假装样式已渲染。
        let plain_only = vec![cand("lite", Some(audio_only)), cand("plain", Some(plain))];
        assert_eq!(pick_burn_candidate(&plain_only), None);
        assert_eq!(
            picked(pick_ffmpeg_candidate(&plain_only)),
            Some(PathBuf::from("plain"))
        );
        assert!(
            !plain.can_preview_styled() && plain.can_preview_plain(),
            "plain: {plain:?}"
        );
        // 探测失败（caps None）的排前面：跳过它回退后面的可用候选。
        let broken_first = vec![cand("broken", None), cand("plain", Some(plain))];
        assert_eq!(
            picked(pick_preview_candidate(&broken_first)),
            Some(PathBuf::from("plain"))
        );
        // 全是纯音频：预览与压制都不入选。
        let audio = vec![cand("lite", Some(audio_only))];
        assert_eq!(pick_preview_candidate(&audio), None);
        assert_eq!(pick_ffmpeg_candidate(&audio), None);
        // 有 ass+x264 但无帧能力：压制能用，预览不能（烧帧要 png/scale）。
        let no_frame = BurnCaps {
            has_ass_filter: true,
            has_libx264: true,
            ..BurnCaps::NONE
        };
        let v = vec![cand("no-frame", Some(no_frame))];
        assert_eq!(
            picked(pick_burn_candidate(&v)),
            Some(PathBuf::from("no-frame"))
        );
        assert_eq!(pick_preview_candidate(&v), None);
        // 回归：只按压制能力选会先挑中 ass+libx264 但没有出帧能力的
        // 候选（no_frame 即此形状），统一用的一台被它遮挡后就播不了带字幕
        // 预览——完整候选必须优先于「只能压制」的降级候选。
        let shielded = vec![
            cand("burn-only-no-png", Some(no_frame)),
            cand("full", Some(full)),
        ];
        assert_eq!(
            picked(pick_burn_candidate(&shielded)),
            Some(PathBuf::from("burn-only-no-png")),
            "按用途分开选时不变：压制只认 ass+x264"
        );
        assert_eq!(
            picked(pick_preview_candidate(&shielded)),
            Some(PathBuf::from("full"))
        );
        assert_eq!(
            picked(pick_ffmpeg_candidate(&shielded)),
            Some(PathBuf::from("full")),
            "无 png 的可压制候选排在前面也不能遮挡完整候选"
        );
        // 没有完整候选时降级链不变：能压制的优先于只能带字幕预览的，
        // 单个「只能压制」的候选仍可入选（不把还能压制的那条路也堵死）。
        let degraded = vec![
            cand("burn-only-no-png", Some(no_frame)),
            cand("styled-no-x264", Some(styled_no_x264)),
        ];
        assert_eq!(
            picked(pick_ffmpeg_candidate(&degraded)),
            Some(PathBuf::from("burn-only-no-png"))
        );
        let only_burn = vec![cand("burn-only-no-png", Some(no_frame))];
        assert_eq!(
            picked(pick_ffmpeg_candidate(&only_burn)),
            Some(PathBuf::from("burn-only-no-png"))
        );
    }

    #[test]
    fn burn_ffmpeg_candidates_enumerate_bundled_then_absolute_path() {
        let tmp = TmpDir::new("candidates");
        let root = tmp.join("app");
        let bin = root.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let bundled = stub_ffmpeg(&bin);
        let path_dir = tmp.join("pathbin");
        std::fs::create_dir_all(&path_dir).unwrap();
        let on_path = stub_ffmpeg(&path_dir);

        // bin 也出现在 PATH 里时去重；相对 app_root 与相对 PATH 目录都不收
        // （cwd 劫持口，和 system_ffmpeg 同一条安全约束）。
        let dirs = vec![path_dir.clone(), bin.clone(), PathBuf::from("relbin")];
        assert_eq!(
            ffmpeg_candidates(Some(&root), &dirs),
            vec![bundled, on_path]
        );
        assert_eq!(
            ffmpeg_candidates(Some(Path::new("relative-root")), &[]),
            vec![] as Vec<PathBuf>
        );
        assert_eq!(
            ffmpeg_candidates(None, &[PathBuf::from(".")]),
            Vec::<PathBuf>::new()
        );
    }

    #[test]
    fn resolve_returns_early_once_a_complete_candidate_is_probed() {
        use std::cell::RefCell;
        let lite = BurnCaps::NONE;
        let burn_only = BurnCaps {
            has_ass_filter: true,
            has_libx264: true,
            ..BurnCaps::NONE
        };
        let plain = BurnCaps {
            has_video_frame: true,
            ..BurnCaps::NONE
        };
        let full = BurnCaps {
            has_ass_filter: true,
            has_libx264: true,
            has_video_frame: true,
            ..BurnCaps::NONE
        };
        let bundled = PathBuf::from("root").join("bin").join(FFMPEG_NAME);
        let on_path = PathBuf::from("sysbin").join(FFMPEG_NAME);
        let later = PathBuf::from("sysbin2").join(FFMPEG_NAME);

        // 探测函数只查表并记下被探测过的路径——真实实现里探测即执行候选
        // 程序，这张表就是「哪些程序被执行过」的账。
        fn run_case(table: &[(PathBuf, Option<BurnCaps>)]) -> (Option<PathBuf>, Vec<PathBuf>) {
            let paths: Vec<PathBuf> = table.iter().map(|(path, _)| path.clone()).collect();
            let probed = RefCell::new(Vec::new());
            let picked = resolve_from_probe(&paths, |path| {
                probed.borrow_mut().push(path.to_path_buf());
                table
                    .iter()
                    .find(|(candidate, _)| candidate == path)
                    .and_then(|(_, caps)| *caps)
            });
            (picked.map(|candidate| candidate.path), probed.into_inner())
        }

        // 随包已完整：只探测随包这一台就返回，PATH 上的程序一次都不执行。
        let (picked, probed) = run_case(&[
            (bundled.clone(), Some(full)),
            (on_path.clone(), Some(full)),
            (later.clone(), Some(full)),
        ]);
        assert_eq!(picked, Some(bundled.clone()));
        assert_eq!(
            probed,
            vec![bundled.clone()],
            "随包完整即提前返回，不探测 PATH 候选"
        );

        // 随包只是旧的音频精简包、PATH 首台只能压制（无 png）：都不算完整，
        // 继续探测到完整候选为止，不被「只能压制」那台遮挡。
        let (picked, probed) = run_case(&[
            (bundled.clone(), Some(lite)),
            (on_path.clone(), Some(burn_only)),
            (later.clone(), Some(full)),
        ]);
        assert_eq!(picked, Some(later.clone()));
        assert_eq!(
            probed,
            vec![bundled.clone(), on_path.clone(), later.clone()]
        );

        // 全程没有完整候选：探测完按现有降级选能压制的那台。
        let (picked, probed) = run_case(&[
            (bundled.clone(), Some(lite)),
            (on_path.clone(), Some(burn_only)),
        ]);
        assert_eq!(picked, Some(on_path.clone()));
        assert_eq!(probed, vec![bundled.clone(), on_path.clone()]);

        // 探测失败（跑不起来）不中断：继续回退后面的候选。
        let (picked, probed) = run_case(&[(bundled.clone(), None), (on_path.clone(), Some(plain))]);
        assert_eq!(picked, Some(on_path.clone()));
        assert_eq!(probed, vec![bundled.clone(), on_path.clone()]);
    }

    #[test]
    fn same_path_normalizes_dot_segments() {
        let tmp = TmpDir::new("same");
        let a = tmp.join("x").join("clip.mp4");
        let b = tmp.join("x").join(".").join("clip.mp4");
        assert!(same_path(&a, &b));
        assert!(!same_path(&a, &tmp.join("x").join("other.mp4")));
        let c = tmp.join("x").join("sub").join("..").join("clip.mp4");
        assert!(same_path(&a, &c), "x/sub/../clip.mp4 归一后同文件");
    }

    /// 真机冒烟（默认忽略）：需要 PATH 上真有带 libass+libx264 的 ffmpeg。
    /// 本机实测可用就跑一遍真压制 + 真抽帧，验的不是解析器是整条链；
    /// CI 的 ubuntu runner 不一定装 ffmpeg，`#[ignore]` 让它老实显示为
    /// ignored 而不是静默绿（见 docs/lessons.md 第 3 条）。
    #[test]
    #[ignore = "needs a real system ffmpeg with libass+libx264 on PATH"]
    fn real_system_ffmpeg_burns_and_extracts_a_frame() {
        let ffmpeg = system_ffmpeg().expect("system ffmpeg on PATH");
        let caps = probe_burn_caps(&ffmpeg).expect("probe caps");
        assert!(caps.ready(), "caps: {caps:?}");

        let tmp = TmpDir::new("real");
        let video = tmp.join("clip.mp4");
        // testsrc2 生成 3 秒小视频（无音频时压制 copy 音频轨自然缺席，
        // 链路本身与有音频同路；真机验的是 ass 滤镜与 libx264 编码）。
        let st = ffmpeg_command(&ffmpeg)
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=640x360:rate=25:duration=3",
                "-f",
                "lavfi",
                "-i",
                "sine=duration=3",
                "-c:a",
                "aac",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&video)
            .status()
            .expect("make test video");
        assert!(st.success());

        let style = crate::subtitle::styled::AssStyle {
            background: crate::subtitle::styled::AssBackground {
                enabled: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let cues = vec![crate::timeline::Cue {
            index: 1,
            start_ms: 800,
            end_ms: 3_000,
            text: "你好世界\nReal burn smoke".to_string(),
        }];
        let ass = crate::subtitle::styled::render_styled_ass(&cues, &style);

        let frame = extract_burned_frame(&ffmpeg, &video, &ass, 1.0, &|| false)
            .expect("extract burned frame");
        assert!(frame.starts_with(b"\x89PNG\r\n\x1a\n"), "预览帧应是 PNG");
        let empty = crate::subtitle::styled::render_styled_ass(&[], &style);
        let plain = extract_burned_frame(&ffmpeg, &video, &empty, 1.0, &|| false).unwrap();
        assert!(frame != plain, "跳到第 1 秒时必须显示从 800ms 开始的字幕");
        // 可选落盘（人工验像素时用）：ONEASR_BURN_SMOKE_DUMP=<路径>
        if let Ok(dump) = std::env::var("ONEASR_BURN_SMOKE_DUMP") {
            std::fs::write(&dump, &frame).expect("dump preview frame");
        }
        if let Ok(dump) = std::env::var("ONEASR_BURN_SMOKE_DUMP_ASS") {
            std::fs::write(&dump, &ass).expect("dump styled ass");
        }

        let stream = preview_stream(ffmpeg.clone(), video.clone(), ass.clone(), 1000);
        let first = stream
            .recv_timeout(Duration::from_secs(10))
            .expect("预览第一帧");
        let second = stream
            .recv_timeout(Duration::from_secs(10))
            .expect("预览第二帧");
        assert_ne!(first, second, "连续预览必须推进");
        drop(stream);
        let out = tmp.join("clip-hardsub.mp4");
        burn_mp4(&ffmpeg, &video, &ass, &out, &|| false).expect("burn mp4");
        assert!(out.is_file() && std::fs::metadata(&out).unwrap().len() > 0);
        assert!(
            ffmpeg_command(&ffmpeg)
                .args(["-v", "error", "-i"])
                .arg(&out)
                .args(["-map", "0:a:0", "-f", "null", "-"])
                .status()
                .unwrap()
                .success(),
            "压制保留音轨"
        );
        // 压制绝不许动源文件：源仍在且不是同一个文件。
        assert!(video.is_file());
        assert!(!same_path(&video, &out));
    }
}

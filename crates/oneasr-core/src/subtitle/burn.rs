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
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(windows)]
const FFMPEG_NAME: &str = "ffmpeg.exe";
#[cfg(not(windows))]
const FFMPEG_NAME: &str = "ffmpeg";
const CAP_PROBE_TIMEOUT: Duration = Duration::from_secs(15);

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

/// 压制需要 ass 和 libx264；GPUI 预览只需要纯净帧（scale+fps 配 rawvideo 或 png）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BurnCaps {
    pub has_ass_filter: bool,
    pub has_libx264: bool,
    /// `scale` + `fps` + `png` 编码器（支持 PNG 单帧/流与 libass 烧帧）。
    pub has_video_frame: bool,
    /// `scale` + `fps` + `rawvideo` 编码器（支持零 PNG 直读 BGRA 帧）。
    pub has_rawvideo: bool,
}

impl BurnCaps {
    pub const NONE: Self = Self {
        has_ass_filter: false,
        has_libx264: false,
        has_video_frame: false,
        has_rawvideo: false,
    };

    /// 能压制硬字幕 MP4（与帧能力无关：压制不走 png）。
    pub fn ready(self) -> bool {
        self.has_ass_filter && self.has_libx264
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

/// 由两份探测输出纯函数算出一台 ffmpeg 的全部能力（单测直接喂构造输出）。
pub fn burn_caps_from_probe_outputs(filters: &str, encoders: &str) -> BurnCaps {
    let has_scale_fps =
        line_second_field_is(filters, "scale") && line_second_field_is(filters, "fps");
    let raw = parse_encoders_has_rawvideo(encoders);
    BurnCaps {
        has_ass_filter: parse_filters_has_ass(filters),
        has_libx264: parse_encoders_has_libx264(encoders),
        has_rawvideo: has_scale_fps && raw,
        has_video_frame: has_scale_fps && parse_encoders_has_png(encoders),
    }
}

fn run_probe(ffmpeg: &Path, args: &[&str], timeout: Duration) -> Option<String> {
    let mut cmd = ffmpeg_command(ffmpeg);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().ok()?;
    let mut out_pipe = child.stdout.take();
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
                break None;
            }
        }
    };
    let out = reader.join().unwrap_or_default();
    // -filters/-encoders 正常退出码是 0；非 0 多半是跑不起来的假二进制。
    match status {
        Some(s) if s.success() => Some(out),
        _ => None,
    }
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

/// 给子进程跑 ffmpeg（可选取消轮询）。stderr 读走尾部 500 字当错误详情。
/// 与 `media::run_ffmpeg_cancellable` 同一形状，但那条是管线私有的、口径不同
/// （进度事件、取消语义），这里为压制单独一份——两边改一处不会互相打架，
/// 代价是重复一个 20 行的轮询器，换的是模块独立。
fn run_ffmpeg(cmd: &mut Command, cancelled: &dyn Fn() -> bool) -> Result<(), BurnError> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| BurnError::Failed(e.to_string()))?;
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
            return Err(BurnError::Cancelled);
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => thread::sleep(Duration::from_millis(50)),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.join();
                return Err(BurnError::Failed(e.to_string()));
            }
        }
    };
    let stderr = reader.join().unwrap_or_default();
    if !status.success() {
        return Err(BurnError::Failed(stderr.chars().take(500).collect()));
    }
    Ok(())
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
    burn_mp4_inner(ffmpeg, video, ass_text, output, fonts_dir, None, cancelled).map(|_| ())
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
    let output = allocate_unique_burn_path(dir, stem, video);
    burn_mp4_inner(
        ffmpeg,
        video,
        ass_text,
        &output,
        fonts_dir,
        Some(stem),
        cancelled,
    )
}

fn burn_mp4_inner(
    ffmpeg: &Path,
    video: &Path,
    ass_text: &str,
    output: &Path,
    fonts_dir: Option<&Path>,
    no_clobber_stem: Option<&str>,
    cancelled: &dyn Fn() -> bool,
) -> Result<PathBuf, BurnError> {
    validate_burn_output(video, output).map_err(|code| BurnError::Failed(code.to_string()))?;
    let ass_path = write_temp_ass(ass_text, "burn")?;
    let parent = output
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let stem = output.file_stem().and_then(|s| s.to_str()).unwrap_or("out");
    let tmp_out = parent.join(format!(
        ".{stem}.burning-{}-{}.mp4",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let result = (|| -> Result<PathBuf, BurnError> {
        let mut cmd = ffmpeg_command(ffmpeg);
        cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-i"])
            .arg(video)
            .args([
                "-map",
                "0:V:0",
                "-map",
                "0:a?",
                "-vf",
                &ass_filter_arg_with_fontsdir(&ass_path, fonts_dir),
                "-c:v",
                "libx264",
                "-preset",
                "medium",
                "-crf",
                "18",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "copy",
                "-movflags",
                "+faststart",
            ])
            .arg(&tmp_out);
        run_ffmpeg(&mut cmd, cancelled)?;
        if let Some(base_stem) = no_clobber_stem {
            publish_no_clobber(&tmp_out, &parent, base_stem, video)
        } else {
            // 同目录原子替换，失败时保持已有文件完好。
            std::fs::rename(&tmp_out, output).map_err(|e| BurnError::Io(e.to_string()))?;
            Ok(output.to_path_buf())
        }
    })();
    let _ = std::fs::remove_file(&ass_path);
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp_out);
    }
    result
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
                has_rawvideo: false,
            }
            .ready()
        );
        assert!(
            !BurnCaps {
                has_ass_filter: true,
                has_libx264: false,
                has_video_frame: true,
                has_rawvideo: false,
            }
            .ready()
        );
        assert!(
            !BurnCaps {
                has_ass_filter: false,
                has_libx264: true,
                has_video_frame: true,
                has_rawvideo: false,
            }
            .ready()
        );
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
        assert_eq!(lite, BurnCaps::NONE);
        assert!(!lite.can_preview_plain(), "纯音频版绝不能被选来做预览");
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
            has_rawvideo: false,
        };
        let styled_no_x264 = BurnCaps {
            has_ass_filter: true,
            has_libx264: false,
            has_video_frame: true,
            has_rawvideo: false,
        };
        let full = BurnCaps {
            has_ass_filter: true,
            has_libx264: true,
            has_video_frame: true,
            has_rawvideo: false,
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
            has_video_frame: false,
            has_rawvideo: false,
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
            has_video_frame: false,
            has_rawvideo: false,
        };
        let plain = BurnCaps {
            has_ass_filter: false,
            has_libx264: false,
            has_video_frame: true,
            has_rawvideo: false,
        };
        let full = BurnCaps {
            has_ass_filter: true,
            has_libx264: true,
            has_video_frame: true,
            has_rawvideo: false,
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

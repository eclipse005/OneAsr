//! 原生预览只解码纯净画面。已知尺寸时优先直读 BGRA，其余情况按 PNG 边界分帧。
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use super::burn::{BurnCaps, BurnError, ffmpeg_command, next_png};

pub const DEFAULT_PREVIEW_FPS: u32 = 24;
pub const PREVIEW_MAX_WIDTH: u32 = 1280;
pub const FULLSCREEN_MAX_WIDTH: u32 = 1920;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawVideoFrame {
    pub width: u32,
    pub height: u32,
    pub pts_ms: u64,
    pub bgra: Vec<u8>,
}

pub fn scaled_video_dimensions(src_w: u32, src_h: u32, max_width: u32) -> (u32, u32) {
    if src_w == 0 || src_h == 0 || max_width == 0 {
        return (2, 2);
    }
    let even = |n: u32| n.max(2) & !1;
    let width = even(src_w.min(max_width));
    let height = if src_w <= max_width {
        src_h
    } else {
        (src_h as f64 * width as f64 / src_w as f64 / 2.)
            .round()
            .min((u32::MAX / 2) as f64) as u32
            * 2
    };
    (width, even(height))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameTransport {
    RawBgra,
    UncompressedPng,
}

/// 未知尺寸时不能确定 BGRA 帧的字节长度。
pub fn preferred_frame_transport(caps: BurnCaps, has_dimensions: bool) -> Option<FrameTransport> {
    if caps.has_rawvideo && has_dimensions {
        Some(FrameTransport::RawBgra)
    } else if caps.has_video_frame {
        Some(FrameTransport::UncompressedPng)
    } else {
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodedVideoFrame {
    Raw(RawVideoFrame),
    Png { pts_ms: u64, bytes: Vec<u8> },
}
impl DecodedVideoFrame {
    pub fn pts_ms(&self) -> u64 {
        match self {
            Self::Raw(f) => f.pts_ms,
            Self::Png { pts_ms, .. } => *pts_ms,
        }
    }
}

#[derive(Clone, Copy)]
enum Output {
    Raw((u32, u32)),
    Png(Option<(u32, u32)>, u32),
}
impl Output {
    fn scale(self) -> String {
        match self {
            Self::Raw((w, h)) | Self::Png(Some((w, h)), _) => format!("scale={w}:{h}"),
            Self::Png(None, max) => format!("scale='min({max},iw)':-2"),
        }
    }
    fn read(self, stdout: &mut impl Read) -> Option<Vec<u8>> {
        match self {
            Self::Raw(size) => {
                let mut bytes = vec![0; frame_len(size)?];
                stdout.read_exact(&mut bytes).ok()?;
                Some(bytes)
            }
            Self::Png(..) => next_png(stdout),
        }
    }
}
fn decoder(
    ffmpeg: &Path,
    video: &Path,
    start: f64,
    output: Output,
    fps: Option<u32>,
) -> Result<Child, BurnError> {
    let mut cmd = ffmpeg_command(ffmpeg);
    cmd.args([
        "-v",
        "error",
        "-nostdin",
        "-ss",
        &format!("{start:.6}"),
        "-i",
    ])
    .arg(video)
    .args(["-map", "0:v:0", "-an"]);
    let scale = output.scale();
    let filter = match fps {
        Some(rate) => format!("setpts=PTS-STARTPTS,fps={rate},{scale}"),
        None => {
            cmd.args(["-frames:v", "1"]);
            scale
        }
    };
    cmd.args(["-vf", &filter]);
    match output {
        Output::Raw(_) => cmd.args(["-pix_fmt", "bgra", "-f", "rawvideo"]),
        Output::Png(..) => cmd.args(["-c:v", "png", "-compression_level", "0", "-f", "image2pipe"]),
    };
    cmd.arg("pipe:1")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| BurnError::Failed(e.to_string()))
}

fn frame_len((w, h): (u32, u32)) -> Option<usize> {
    // 避免畸形元数据触发巨额分配，允许最大 8192² 像素。
    (w as usize)
        .checked_mul(h as usize)?
        .checked_mul(4)
        .filter(|n| (1..=268_435_456).contains(n))
}

fn stop(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

pub fn extract_raw_frame(
    ffmpeg: &Path,
    video: &Path,
    at_sec: f64,
    target_size: (u32, u32),
    cancelled: &dyn Fn() -> bool,
) -> Result<RawVideoFrame, BurnError> {
    let (pts_ms, bgra) = extract(ffmpeg, video, at_sec, Output::Raw(target_size), cancelled)?;
    Ok(RawVideoFrame {
        width: target_size.0,
        height: target_size.1,
        pts_ms,
        bgra,
    })
}

/// dimensions 是源视频尺寸，传 None 时由 ffmpeg 按原比例缩放。
pub fn extract_clean_frame(
    ffmpeg: &Path,
    video: &Path,
    at_sec: f64,
    dimensions: Option<(u32, u32)>,
    max_width: u32,
    transport: FrameTransport,
    cancelled: &dyn Fn() -> bool,
) -> Result<DecodedVideoFrame, BurnError> {
    let size = dimensions.map(|(w, h)| scaled_video_dimensions(w, h, max_width));
    if let (FrameTransport::RawBgra, Some(size)) = (transport, size) {
        return extract_raw_frame(ffmpeg, video, at_sec, size, cancelled)
            .map(DecodedVideoFrame::Raw);
    }
    let (pts_ms, bytes) = extract(
        ffmpeg,
        video,
        at_sec,
        Output::Png(size, max_width),
        cancelled,
    )?;
    Ok(DecodedVideoFrame::Png { pts_ms, bytes })
}

fn extract(
    ffmpeg: &Path,
    video: &Path,
    at_sec: f64,
    output: Output,
    cancelled: &dyn Fn() -> bool,
) -> Result<(u64, Vec<u8>), BurnError> {
    if cancelled() {
        return Err(BurnError::Cancelled);
    }
    if let Output::Raw(size) = output
        && frame_len(size).is_none()
    {
        return Err(BurnError::Failed("invalid frame size".into()));
    }
    let start = at_sec.max(0.);
    let mut child = decoder(ffmpeg, video, start, output, None)?;
    let mut stdout = child.stdout.take().expect("管道已配置");
    let reader = thread::spawn(move || output.read(&mut stdout));
    let timer = Instant::now();
    let result = loop {
        if cancelled() {
            break Err(BurnError::Cancelled);
        }
        if timer.elapsed() >= Duration::from_secs(15) {
            break Err(BurnError::Failed("ffmpeg timeout".into()));
        }
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break Ok(()),
            Ok(Some(status)) => break Err(BurnError::Failed(status.to_string())),
            Err(e) => break Err(BurnError::Failed(e.to_string())),
            Ok(None) => thread::sleep(Duration::from_millis(10)),
        }
    };
    if result.is_err() {
        stop(&mut child)
    }
    let bytes = reader.join();
    result?;
    let bytes = bytes
        .ok()
        .flatten()
        .ok_or_else(|| BurnError::Failed("frame reader".into()))?;
    Ok(((start * 1000.).round() as u64, bytes))
}

pub fn raw_video_stream(
    ffmpeg: PathBuf,
    video: PathBuf,
    start_ms: u64,
    target_size: (u32, u32),
    fps: u32,
) -> Receiver<RawVideoFrame> {
    stream(
        ffmpeg,
        video,
        start_ms,
        Output::Raw(target_size),
        fps,
        move |pts_ms, bgra| RawVideoFrame {
            width: target_size.0,
            height: target_size.1,
            pts_ms,
            bgra,
        },
    )
}

/// 时间戳沿用源媒体时钟，播放倍速只影响消费端的取帧时刻。
pub fn clean_video_stream(
    ffmpeg: PathBuf,
    video: PathBuf,
    start_ms: u64,
    dimensions: Option<(u32, u32)>,
    max_width: u32,
    fps: u32,
    transport: FrameTransport,
) -> Receiver<DecodedVideoFrame> {
    let size = dimensions.map(|(w, h)| scaled_video_dimensions(w, h, max_width));
    // 和 raw_video_stream 共用读取循环，直接包装帧，省掉转发线程和第二条队列。
    if let (FrameTransport::RawBgra, Some(size)) = (transport, size) {
        return stream(
            ffmpeg,
            video,
            start_ms,
            Output::Raw(size),
            fps,
            move |pts_ms, bgra| {
                DecodedVideoFrame::Raw(RawVideoFrame {
                    width: size.0,
                    height: size.1,
                    pts_ms,
                    bgra,
                })
            },
        );
    }
    stream(
        ffmpeg,
        video,
        start_ms,
        Output::Png(size, max_width),
        fps,
        |pts_ms, bytes| DecodedVideoFrame::Png { pts_ms, bytes },
    )
}

fn stream<T: Send + 'static>(
    ffmpeg: PathBuf,
    video: PathBuf,
    start_ms: u64,
    output: Output,
    fps: u32,
    wrap: impl Fn(u64, Vec<u8>) -> T + Send + 'static,
) -> Receiver<T> {
    let (tx, rx) = mpsc::sync_channel(4);
    let fps = fps.max(1);
    thread::spawn(move || {
        if let Output::Raw(size) = output
            && frame_len(size).is_none()
        {
            return;
        }
        let Ok(mut child) = decoder(&ffmpeg, &video, start_ms as f64 / 1000., output, Some(fps))
        else {
            return;
        };
        let mut stdout = child.stdout.take().expect("管道已配置");
        for k in 0u64.. {
            let Some(bytes) = output.read(&mut stdout) else {
                break;
            };
            let pts_ms = start_ms.saturating_add(k * 1000 / u64::from(fps));
            if tx.send(wrap(pts_ms, bytes)).is_err() {
                break;
            }
        }
        stop(&mut child);
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transport_and_pts() {
        use FrameTransport::*;
        for dims in [false, true] {
            for raw in [false, true] {
                for png in [false, true] {
                    let caps = BurnCaps {
                        has_rawvideo: raw,
                        has_video_frame: png,
                        ..BurnCaps::NONE
                    };
                    let expected = match (raw, png, dims) {
                        (true, _, true) => Some(RawBgra),
                        (_, true, _) => Some(UncompressedPng),
                        _ => None,
                    };
                    assert_eq!(
                        preferred_frame_transport(caps, dims),
                        expected,
                        "raw={raw} png={png} dims={dims}"
                    );
                }
            }
        }
        assert_eq!(
            DecodedVideoFrame::Png {
                pts_ms: 15,
                bytes: vec![]
            }
            .pts_ms(),
            15
        );
        assert_eq!(
            DecodedVideoFrame::Raw(RawVideoFrame {
                width: 2,
                height: 2,
                bgra: vec![0; 16],
                pts_ms: 20
            })
            .pts_ms(),
            20
        );
        assert_eq!(Output::Png(None, 1280).scale(), "scale='min(1280,iw)':-2");
    }
    #[test]
    fn scaled_even_dimensions() {
        assert_eq!(scaled_video_dimensions(3840, 2160, 1281), (1280, 720));
        assert_eq!(scaled_video_dimensions(639, 479, 1280), (638, 478));
        assert_eq!(scaled_video_dimensions(1080, 1920, 1280), (1080, 1920));
        assert_eq!(scaled_video_dimensions(0, 1, 0), (2, 2));
        assert_eq!(frame_len((u32::MAX, u32::MAX)), None);
        assert!(matches!(
            extract_raw_frame(Path::new(""), Path::new(""), 0., (2, 2), &|| true),
            Err(BurnError::Cancelled)
        ));
    }

    #[test]
    #[ignore = "需要 PATH 中支持 y4m 和 rawvideo 的完整版 ffmpeg"]
    fn raw_ffmpeg_frames() {
        let ffmpeg = PathBuf::from("ffmpeg");
        let video = std::env::temp_dir().join(format!("oneasr-raw-{}.y4m", std::process::id()));
        let mut data = b"YUV4MPEG2 W16 H16 F24:1 Ip A1:1 C420jpeg\n".to_vec();
        for _ in 0..24 {
            data.extend_from_slice(b"FRAME\n");
            data.extend([81; 256]);
            data.extend([90; 64]);
            data.extend([240; 64]);
        }
        std::fs::write(&video, data).unwrap();
        let started = std::cell::Cell::new(false);
        let cancelled = extract_raw_frame(&ffmpeg, &video, 0., (8, 8), &|| started.replace(true));
        let single = extract_raw_frame(&ffmpeg, &video, 0.5, (8, 8), &|| false);
        let frames: Vec<_> = raw_video_stream(ffmpeg, video.clone(), 500, (8, 8), 24)
            .into_iter()
            .collect();
        std::fs::remove_file(video).unwrap();
        assert!(matches!(cancelled, Err(BurnError::Cancelled)));
        let single = single.unwrap();
        assert_eq!(single.bgra.len(), 256);
        assert!(single.bgra[2] > 240 && single.bgra[0] < 10 && single.bgra[3] == 255);
        assert_eq!(frames.len(), 12);
        assert_eq!(frames[0], single);
        assert_eq!(frames[11].pts_ms, 958);
    }
}

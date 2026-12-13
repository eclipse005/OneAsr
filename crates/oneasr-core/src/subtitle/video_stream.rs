//! 原生预览用的定长 BGRA 帧。管道直接读入最终交给渲染器的缓冲区。
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use super::burn::{BurnError, ffmpeg_command};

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

fn decoder(
    ffmpeg: &Path,
    video: &Path,
    start: f64,
    (w, h): (u32, u32),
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
    let scale = format!("scale={w}:{h}");
    let filter = match fps {
        Some(rate) => format!("setpts=PTS-STARTPTS,fps={rate},{scale}"),
        None => {
            cmd.args(["-frames:v", "1"]);
            scale
        }
    };
    cmd.args([
        "-vf", &filter, "-pix_fmt", "bgra", "-f", "rawvideo", "pipe:1",
    ])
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
    if cancelled() {
        return Err(BurnError::Cancelled);
    }
    let len =
        frame_len(target_size).ok_or_else(|| BurnError::Failed("invalid frame size".into()))?;
    let start = at_sec.max(0.);
    let mut child = decoder(ffmpeg, video, start, target_size, None)?;
    let mut stdout = child.stdout.take().expect("管道已配置");
    // read_exact 可能阻塞，控制线程独立轮询退出、取消和超时。
    let reader = thread::spawn(move || {
        let mut bytes = vec![0; len];
        stdout.read_exact(&mut bytes).map(|()| bytes)
    });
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
    let bgra = bytes
        .map_err(|_| BurnError::Failed("frame reader".into()))?
        .map_err(|e| BurnError::Failed(e.to_string()))?;
    Ok(RawVideoFrame {
        width: target_size.0,
        height: target_size.1,
        pts_ms: (start * 1000.).round() as u64,
        bgra,
    })
}

pub fn raw_video_stream(
    ffmpeg: PathBuf,
    video: PathBuf,
    start_ms: u64,
    target_size: (u32, u32),
    fps: u32,
) -> Receiver<RawVideoFrame> {
    let (tx, rx) = mpsc::sync_channel(4);
    let fps = fps.max(1);
    thread::spawn(move || {
        let Some(len) = frame_len(target_size) else {
            return;
        };
        let Ok(mut child) = decoder(
            &ffmpeg,
            &video,
            start_ms as f64 / 1000.,
            target_size,
            Some(fps),
        ) else {
            return;
        };
        let mut stdout = child.stdout.take().expect("管道已配置");
        for k in 0u64.. {
            let mut bgra = vec![0; len];
            if stdout.read_exact(&mut bgra).is_err() {
                break;
            }
            let pts_ms = start_ms.saturating_add(k * 1000 / u64::from(fps));
            if tx
                .send(RawVideoFrame {
                    width: target_size.0,
                    height: target_size.1,
                    pts_ms,
                    bgra,
                })
                .is_err()
            {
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

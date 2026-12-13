//! 按源媒体时钟非阻塞取帧。第二阶段任务 2 切换原生播放管线时接入。
use gpui_kit::RenderImage;
use oneasr_core::subtitle::video_stream::RawVideoFrame;
use std::sync::{
    Arc,
    mpsc::{Receiver, TryRecvError},
};

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn raw_frame_to_render_image(frame: RawVideoFrame) -> Option<Arc<RenderImage>> {
    let len = (frame.width as usize)
        .checked_mul(frame.height as usize)?
        .checked_mul(4)?;
    if len == 0 || len != frame.bgra.len() {
        return None;
    }
    // gpui-fast 按 BGRA 解释底层字节，直接转移 Vec 所有权。
    let buf = image::RgbaImage::from_raw(frame.width, frame.height, frame.bgra)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buf)])))
}

#[cfg_attr(not(test), allow(dead_code))]
#[derive(Debug)]
pub(crate) enum PollFrame {
    Ready(RawVideoFrame),
    Pending,
    Closed,
}

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct RawFrameStream {
    rx: Receiver<RawVideoFrame>,
    peeked: Option<RawVideoFrame>,
}

#[cfg_attr(not(test), allow(dead_code))]
impl RawFrameStream {
    pub(crate) fn new(rx: Receiver<RawVideoFrame>) -> Self {
        Self { rx, peeked: None }
    }

    pub(crate) fn poll_frame_for(&mut self, now_ms: u64) -> PollFrame {
        let mut latest = PollFrame::Pending;
        loop {
            let frame = match self
                .peeked
                .take()
                .map(Ok)
                .unwrap_or_else(|| self.rx.try_recv())
            {
                Ok(frame) => frame,
                Err(TryRecvError::Disconnected) if matches!(latest, PollFrame::Pending) => {
                    return PollFrame::Closed;
                }
                Err(_) => return latest,
            };
            if frame.pts_ms > now_ms {
                self.peeked = Some(frame);
                return latest;
            }
            latest = PollFrame::Ready(frame);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn frame(pts_ms: u64) -> RawVideoFrame {
        RawVideoFrame {
            width: 2,
            height: 1,
            pts_ms,
            bgra: vec![1, 2, 3, 255, 4, 5, 6, 255],
        }
    }

    #[test]
    fn render_image_validates_bytes() {
        let raw = frame(0);
        let ptr = raw.bgra.as_ptr();
        let image = raw_frame_to_render_image(raw).unwrap();
        let bytes = image.as_bytes(0).unwrap();
        assert_eq!(bytes.as_ptr(), ptr);
        assert_eq!(bytes, frame(0).bgra);
        let size = image.size(0);
        assert_eq!((size.width.0, size.height.0), (2, 1));
        for len in [7, 9] {
            let mut bad = frame(0);
            bad.bgra.resize(len, 0);
            assert!(raw_frame_to_render_image(bad).is_none());
        }
        let mut bad = frame(0);
        bad.width = u32::MAX;
        bad.height = u32::MAX;
        assert!(raw_frame_to_render_image(bad).is_none());
    }

    #[test]
    fn pts_clock_skips_and_holds() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut stream = RawFrameStream::new(rx);
        assert!(matches!(stream.poll_frame_for(0), PollFrame::Pending));
        for pts in [40, 80, 120, 160, 200] {
            tx.send(frame(pts)).unwrap();
        }
        drop(tx);
        assert!(matches!(stream.poll_frame_for(39), PollFrame::Pending));
        assert!(matches!(stream.poll_frame_for(40), PollFrame::Ready(f) if f.pts_ms == 40));
        // 2 倍速下经过 40 ms，源时钟推进 80 ms。
        assert!(matches!(stream.poll_frame_for(120), PollFrame::Ready(f) if f.pts_ms == 120));
        assert!(matches!(stream.poll_frame_for(159), PollFrame::Pending));
        assert!(matches!(stream.poll_frame_for(200), PollFrame::Ready(f) if f.pts_ms == 200));
        assert!(matches!(stream.poll_frame_for(201), PollFrame::Closed));
    }
}

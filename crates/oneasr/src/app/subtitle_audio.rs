//! 字幕工作台的真实音频播放与波形后端：后台解码、rodio 播放、多级波形。
//!
//! 解码走应用自带的 ffmpeg（`oneasr_core::media::ffmpeg_source`），输出单声道
//! 16 kHz s16le 原始采样：播放时落成临时 WAV 文件供 rodio 随机定位，波形金字塔
//! 在同一遍解码里顺带算出。全程不把整段音频存进内存——长视频只留 1/10/100/1000 ms
//! 四级紧凑桶和一个临时文件，解码线程逐块读取、逐块落盘。
//!
//! 播放放在独立工作线程里（同 `sfx.rs` 的做法）：设备打开与 `Player` 都不碰
//! 界面线程，界面侧只通过命令通道与共享快照通信。每隔约 100 ms 轮询的getter
//! 顺带收割解码线程的结果，加载中按播放会保留意图，文件就绪后从落点起播。

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use super::subtitle_waveform::{WaveformBuilder, WaveformPyramid};
use rodio::cpal::traits::HostTrait;
use rodio::stream::MixerDeviceSink;
use rodio::{Decoder, DeviceSinkBuilder, Player, Source};

pub(crate) const PLAYBACK_SPEEDS: [f32; 6] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];

pub(crate) fn step_playback_speed(current: f32, faster: bool) -> f32 {
    if faster {
        PLAYBACK_SPEEDS
            .into_iter()
            .find(|s| *s > current + 1e-4)
            .unwrap_or(*PLAYBACK_SPEEDS.last().unwrap())
    } else {
        PLAYBACK_SPEEDS
            .into_iter()
            .rfind(|s| *s < current - 1e-4)
            .unwrap_or(PLAYBACK_SPEEDS[0])
    }
}

pub(crate) fn format_playback_speed(speed: f32) -> String {
    format!("{speed}x")
}

// rodio 的播放位置在变速之后计时。直接数单声道 WAV 的源采样，切速无需重新定位。
struct MediaClockSource<S> {
    inner: S,
    sample_pos: Arc<AtomicU64>,
}

impl<S: Source> Iterator for MediaClockSource<S> {
    type Item = rodio::Sample;
    fn next(&mut self) -> Option<Self::Item> {
        let sample = self.inner.next()?;
        self.sample_pos.fetch_add(1, Ordering::Relaxed);
        Some(sample)
    }
}

impl<S: Source> Source for MediaClockSource<S> {
    fn channels(&self) -> rodio::ChannelCount {
        self.inner.channels()
    }

    fn sample_rate(&self) -> rodio::SampleRate {
        self.inner.sample_rate()
    }

    fn current_span_len(&self) -> Option<usize> {
        self.inner.current_span_len()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        self.inner.try_seek(pos)?;
        self.sample_pos.store(
            (pos.as_secs_f64() * SAMPLE_RATE as f64).round() as u64,
            Ordering::Relaxed,
        );
        Ok(())
    }
}

/// 解码目标规格：单声道 16 kHz，与转写用的目标规格一致，字幕回听足够清晰，
/// 且临时文件体积只有原始立体声的一半以下。
const SAMPLE_RATE: u32 = 16_000;
const CHANNELS: u16 = 1;
const BITS_PER_SAMPLE: u16 = 16;
const READ_CHUNK: usize = 64 * 1024;
/// 播放工作线程的空转节拍：位置快照每 50 ms 至多刷新一次（界面以约 100 ms 轮询）。
const WORKER_TICK: Duration = Duration::from_millis(20);

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 把毫秒位置夹到 `[0, duration]`；时长未知（加载中）时原样保留，文件就绪时再夹。
fn clamp_position_ms(ms: u64, duration_ms: Option<u64>) -> u64 {
    duration_ms.map_or(ms, |duration| ms.min(duration))
}

fn duration_ms_of_samples(samples: u64) -> u64 {
    samples * 1_000 / SAMPLE_RATE as u64
}

/// 44 字节 WAV 头（pcm_s16le 单声道）；先占位写入、解码结束再按真实数据量回填。
fn wav_header(data_size: u32) -> [u8; 44] {
    let mut header = [0u8; 44];
    let mut put = |at: usize, bytes: &[u8]| header[at..at + bytes.len()].copy_from_slice(bytes);
    put(0, b"RIFF");
    put(4, &(36 + data_size).to_le_bytes());
    put(8, b"WAVE");
    put(12, b"fmt ");
    put(16, &16u32.to_le_bytes());
    put(20, &1u16.to_le_bytes());
    put(22, &CHANNELS.to_le_bytes());
    put(24, &SAMPLE_RATE.to_le_bytes());
    put(
        28,
        &(SAMPLE_RATE * CHANNELS as u32 * (BITS_PER_SAMPLE as u32 / 8)).to_le_bytes(),
    );
    put(32, &(CHANNELS * (BITS_PER_SAMPLE / 8)).to_le_bytes());
    put(34, &BITS_PER_SAMPLE.to_le_bytes());
    put(36, b"data");
    put(40, &data_size.to_le_bytes());
    header
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status {
    /// 没有文件（初始或 `clear` 后）。
    Empty,
    /// 解码线程工作中，结果还没收割。
    Loading,
    /// 解码完成，临时文件与波形就绪。
    Ready,
    /// 解码失败（缺 ffmpeg / 文件不可读 / 无音频轨等）。
    Failed,
}

/// 界面线程与两个后台线程共享的状态快照，本身不含任何线程与设备句柄，
/// 状态迁移写成纯方法，单测可以直接驱动它。
struct Shared {
    speed: f32,
    volume: f32,
    muted: bool,
    generation: u64,
    status: Status,
    duration_ms: Option<u64>,
    waveform: Arc<WaveformPyramid>,
    /// Ready 时的当前播放位置；就绪瞬间为落点，之后由播放线程以 rodio
    /// 实际位置校准，播放/定位命令先乐观写入、随后被真实位置覆盖。
    position_ms: Option<u64>,
    /// Loading 期间 `play` / `seek` 的落点，就绪后转入 `position_ms`。
    pending_ms: Option<u64>,
    /// 用户意图：是否在播放。加载中的按播放、定位时保留播放状态都记在这里。
    playing: bool,
    /// 播放设备不可用（无输出设备或流中断）；设备恢复并成功起播后清除。
    output_failed: bool,
}

impl Shared {
    fn effective_volume(&self) -> f32 {
        if self.muted { 0. } else { self.volume }
    }

    fn new() -> Self {
        Self {
            speed: 1.,
            volume: 1.,
            muted: false,
            generation: 0,
            status: Status::Empty,
            duration_ms: None,
            waveform: Arc::default(),
            position_ms: None,
            pending_ms: None,
            playing: false,
            output_failed: false,
        }
    }

    fn reset(&mut self, generation: u64, status: Status) {
        self.generation = generation;
        self.status = status;
        self.duration_ms = None;
        self.waveform = Arc::default();
        self.position_ms = None;
        self.pending_ms = None;
        self.playing = false;
        self.output_failed = false;
    }

    fn begin_loading(&mut self, generation: u64) {
        self.reset(generation, Status::Loading);
    }

    fn clear(&mut self, generation: u64) {
        self.reset(generation, Status::Empty);
    }

    /// 就绪落点：没按过播放就从头（0），按过则用落点并夹到时长内。
    fn apply_ready(
        &mut self,
        generation: u64,
        duration_ms: u64,
        waveform: Arc<WaveformPyramid>,
    ) -> bool {
        if generation != self.generation {
            return false;
        }
        let start = clamp_position_ms(self.pending_ms.unwrap_or(0), Some(duration_ms));
        self.status = Status::Ready;
        self.duration_ms = Some(duration_ms);
        self.waveform = waveform;
        self.position_ms = Some(start);
        self.pending_ms = None;
        true
    }

    fn apply_failed(&mut self, generation: u64) -> bool {
        if generation != self.generation || self.status == Status::Failed {
            return false;
        }
        self.status = Status::Failed;
        self.duration_ms = None;
        self.waveform = Arc::default();
        self.position_ms = None;
        self.pending_ms = None;
        self.playing = false;
        self.output_failed = false;
        true
    }

    fn apply_play(&mut self, ms: u64) {
        match self.status {
            Status::Loading => {
                self.playing = true;
                self.pending_ms = Some(ms);
            }
            Status::Ready => {
                self.playing = true;
                self.position_ms = Some(clamp_position_ms(ms, self.duration_ms));
            }
            Status::Empty | Status::Failed => {}
        }
    }

    fn apply_pause(&mut self) {
        // Loading 时只撤意图、保留落点；Ready 时位置由播放线程在暂停瞬间写准，
        // 这里不动，避免用可能过期的快照把真实位置盖回去。
        self.playing = false;
    }

    fn apply_seek(&mut self, ms: u64) {
        match self.status {
            Status::Loading => {
                self.pending_ms = Some(ms);
            }
            Status::Ready => {
                self.position_ms = Some(clamp_position_ms(ms, self.duration_ms));
            }
            Status::Empty | Status::Failed => {}
        }
    }

    /// 界面对外可见的位置：无可用音频时为 `None`，加载中是已确认的落点。
    fn visible_position(&self) -> Option<u64> {
        match self.status {
            Status::Ready => self.position_ms,
            Status::Loading => self.pending_ms,
            Status::Empty | Status::Failed => None,
        }
    }

    fn failed(&self) -> bool {
        self.status == Status::Failed || self.output_failed
    }

    /// 播放线程回写 rodio 的真实位置（解码器已消费的采样位置）。
    fn sync_position(&mut self, generation: u64, pos_ms: u64) {
        if generation != self.generation || self.status != Status::Ready {
            return;
        }
        self.position_ms = Some(clamp_position_ms(pos_ms, self.duration_ms));
    }

    fn note_ended(&mut self, generation: u64) {
        if generation != self.generation || self.status != Status::Ready {
            return;
        }
        if let Some(duration) = self.duration_ms {
            self.position_ms = Some(duration);
        }
        self.playing = false;
    }

    /// 返回是否发生了 `false -> true` 翻转，供调用方只在首次失败时记日志。
    fn set_output_failed(&mut self, generation: u64, failed: bool) -> bool {
        if generation != self.generation {
            return false;
        }
        let flipped = failed && !self.output_failed;
        self.output_failed = failed;
        flipped
    }
}

fn lock_shared(shared: &Arc<Mutex<Shared>>) -> MutexGuard<'_, Shared> {
    shared
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

struct Decoded {
    temp_path: PathBuf,
    duration_ms: u64,
    waveform: Arc<WaveformPyramid>,
}

enum DecodeOutcome {
    Ready { generation: u64, decoded: Decoded },
    Failed { generation: u64 },
}

enum Cmd {
    /// 解码就绪：装上新源并按当前意图（落点 × 是否播放）起播或停在落点。
    LoadSource {
        generation: u64,
        path: PathBuf,
        duration_ms: u64,
    },
    SetSpeed(f32),
    SetVolume(f32),
    Play(u64),
    Pause,
    Seek(u64),
    /// 停播、卸源、删临时文件（切文件 / `clear`）。
    Stop,
    Shutdown,
}

/// 播放工作线程：独占输出设备与 `Player`（同 `sfx.rs` 的线程模型）。
struct Worker {
    speed: f32,
    volume: f32,
    sample_pos: Arc<AtomicU64>,
    cmd_rx: Receiver<Cmd>,
    shared: Arc<Mutex<Shared>>,
    stream_fault: Arc<AtomicBool>,
    sink: Option<MixerDeviceSink>,
    player: Option<Player>,
    source: Option<PathBuf>,
    source_gen: u64,
    duration_ms: u64,
}

impl Worker {
    fn run(&mut self) {
        loop {
            match self.cmd_rx.recv_timeout(WORKER_TICK) {
                Ok(Cmd::Shutdown) => break,
                Ok(cmd) => self.handle(cmd),
                Err(mpsc::RecvTimeoutError::Timeout) => self.tick(),
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        self.teardown_source();
        self.sink.take();
    }

    fn handle(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::LoadSource {
                generation,
                path,
                duration_ms,
            } => {
                self.teardown_source();
                self.source = Some(path);
                self.source_gen = generation;
                self.duration_ms = duration_ms;
                let (pos_ms, playing) = {
                    let shared = lock_shared(&self.shared);
                    (shared.visible_position().unwrap_or(0), shared.playing)
                };
                self.start_at(pos_ms, playing);
            }
            Cmd::Play(ms) => {
                if self.source.is_some() {
                    self.start_at(ms, true);
                }
            }
            Cmd::Pause => {
                if let Some(player) = &self.player {
                    let pos_ms = self.media_position_ms();
                    player.pause();
                    lock_shared(&self.shared).sync_position(self.source_gen, pos_ms);
                }
            }
            Cmd::Seek(ms) => {
                if self.source.is_some() {
                    let playing = lock_shared(&self.shared).playing;
                    self.start_at(ms, playing);
                }
            }
            Cmd::SetSpeed(speed) => {
                self.speed = speed;
                if let Some(player) = &self.player {
                    player.set_speed(speed);
                }
            }
            Cmd::SetVolume(volume) => {
                self.volume = volume;
                if let Some(player) = &self.player {
                    player.set_volume(volume);
                }
            }
            Cmd::Stop => self.teardown_source(),
            Cmd::Shutdown => {}
        }
    }

    /// 找准位置并按要求播放或暂停；设备打不开时如实标失败、不假装在播。
    fn media_position_ms(&self) -> u64 {
        duration_ms_of_samples(self.sample_pos.load(Ordering::Relaxed))
    }

    fn start_at(&mut self, ms: u64, play: bool) {
        if !self.ensure_player() {
            return;
        }
        let target = clamp_position_ms(ms, Some(self.duration_ms));
        // Speed::try_seek 会再乘上当前倍速。
        let seek_pos = Duration::from_secs_f64(target as f64 / 1000. / self.speed as f64);
        let seek_failed = self
            .player
            .as_ref()
            .is_some_and(|player| player.try_seek(seek_pos).is_err());
        if seek_failed {
            // 定位失败就整源重建再定位一次（临时 WAV 本应可定位，这只是兜底）。
            if let Some(old) = self.player.take() {
                old.stop();
            }
            if !self.ensure_player() {
                return;
            }
            if let Some(player) = &self.player {
                let _ = player.try_seek(seek_pos);
            }
        }
        match &self.player {
            Some(player) if play => player.play(),
            Some(player) => player.pause(),
            None => return,
        }
        let mut shared = lock_shared(&self.shared);
        shared.sync_position(self.source_gen, target);
        shared.set_output_failed(self.source_gen, false);
    }

    fn ensure_sink(&mut self) -> bool {
        if self.sink.is_some() {
            return true;
        }
        match open_sink(self.stream_fault.clone()) {
            Ok(mut sink) => {
                sink.log_on_drop(false);
                self.sink = Some(sink);
                true
            }
            Err(error) => {
                self.note_output_failed(&error);
                false
            }
        }
    }

    fn ensure_player(&mut self) -> bool {
        if self.player.is_some() {
            return true;
        }
        if !self.ensure_sink() {
            return false;
        }
        let Some(path) = self.source.clone() else {
            return false;
        };
        let opened = File::open(&path)
            .map_err(|error| error.to_string())
            .and_then(|file| Decoder::new_wav(file).map_err(|error| error.to_string()));
        let decoder = match opened {
            Ok(decoder) => decoder,
            Err(error) => {
                self.note_output_failed(&error);
                return false;
            }
        };
        let Some(sink) = self.sink.as_ref() else {
            return false;
        };
        let player = Player::connect_new(sink.mixer());
        // 先暂停再装源：装源后立刻定位/起播由 `start_at` 决定，避免漏出半秒音频。
        player.pause();
        player.set_speed(self.speed);
        player.set_volume(self.volume);
        // 每次重建都换计数器，防止旧源尾部的采样污染新时钟。
        self.sample_pos = Arc::default();
        player.append(MediaClockSource {
            inner: decoder,
            sample_pos: self.sample_pos.clone(),
        });
        self.player = Some(player);
        true
    }

    fn note_output_failed(&self, error: &str) {
        let flipped = lock_shared(&self.shared).set_output_failed(self.source_gen, true);
        if flipped {
            crate::crashlog::log_warn(format!("subtitle audio output unavailable: {error}"));
        }
    }

    fn tick(&mut self) {
        if self.stream_fault.swap(false, Ordering::SeqCst) {
            // 设备流中断：保住当前位置与源文件，等下次播放命令再重开设备。
            if self.player.is_some() {
                let pos_ms = self.media_position_ms();
                lock_shared(&self.shared).sync_position(self.source_gen, pos_ms);
            }
            if let Some(player) = self.player.take() {
                player.stop();
            }
            self.sink.take();
            self.note_output_failed("audio stream interrupted");
            return;
        }
        let Some(player) = &self.player else {
            return;
        };
        let pos_ms = clamp_position_ms(self.media_position_ms(), Some(self.duration_ms));
        let mut shared = lock_shared(&self.shared);
        if shared.generation != self.source_gen || shared.status != Status::Ready {
            return;
        }
        let ended = self.duration_ms > 0 && shared.playing && player.empty();
        if ended {
            shared.note_ended(self.source_gen);
        } else {
            shared.sync_position(self.source_gen, pos_ms);
        }
    }

    fn teardown_source(&mut self) {
        if let Some(player) = self.player.take() {
            player.stop();
        }
        if let Some(path) = self.source.take() {
            remove_temp_file(&path);
        }
        self.duration_ms = 0;
    }
}

/// 打开默认输出设备（同 `sfx.rs`）：固定小缓冲，流错误只标记、不在回调里重入。
fn open_sink(stream_fault: Arc<AtomicBool>) -> Result<MixerDeviceSink, String> {
    let device = rodio::cpal::default_host()
        .default_output_device()
        .ok_or_else(|| "no default audio output device".to_string())?;
    let mut sink = DeviceSinkBuilder::from_device(device)
        .map_err(|error| error.to_string())?
        .with_buffer_size(rodio::cpal::BufferSize::Fixed(2048))
        .with_error_callback(move |error| {
            // 缓冲不足可自愈（同 sfx 的判据）；其余错误才让工作线程拆设备重开。
            if !matches!(error, rodio::cpal::StreamError::BufferUnderrun) {
                stream_fault.store(true, Ordering::SeqCst);
            }
        })
        .open_sink_or_fallback()
        .map_err(|error| error.to_string())?;
    sink.log_on_drop(false);
    Ok(sink)
}

/// 临时文件可能还被混音线程占着句柄（Windows 删不掉打开中的文件），短重试几次。
fn remove_temp_file(path: &Path) {
    for _ in 0..3 {
        match std::fs::remove_file(path) {
            Ok(()) => return,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return,
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

fn temp_path_for_load() -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let unique = COUNTER.fetch_add(1, Ordering::SeqCst);
    std::env::temp_dir().join(format!(
        "oneasr-subtitle-audio-{}-{unique}.wav",
        std::process::id()
    ))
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

fn kill_child(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// 解码失败时是否作废：`true` = 已被新一代取代（静默回收），`false` = 真失败。
// 内置精简版只提供 WAV 封装。管道的长度字段可能为 0xffffffff，
// 按块跳过 fmt、LIST 等元数据，定位到 data 后按实际读到的字节数计时。
fn skip_wave_header(input: &mut impl Read) -> Option<()> {
    let mut head = [0; 12];
    input.read_exact(&mut head).ok()?;
    if &head[..4] != b"RIFF" || &head[8..] != b"WAVE" {
        return None;
    }
    loop {
        let mut chunk = [0; 8];
        input.read_exact(&mut chunk).ok()?;
        if &chunk[..4] == b"data" {
            return Some(());
        }
        let size = u32::from_le_bytes(chunk[4..].try_into().ok()?) as u64;
        let padded = size + (size & 1);
        if std::io::copy(&mut input.take(padded), &mut std::io::sink()).ok()? != padded {
            return None;
        }
    }
}

fn decode_to_temp_file(
    input: &Path,
    generation: u64,
    generations: &AtomicU64,
    temp_path: &Path,
) -> Result<Decoded, bool> {
    let stale = || generations.load(Ordering::SeqCst) != generation;
    let Some(ffmpeg) = oneasr_core::media::ffmpeg_source() else {
        return Err(false);
    };
    let rate = SAMPLE_RATE.to_string();
    let channels = CHANNELS.to_string();
    let mut cmd = ffmpeg_command(ffmpeg.path());
    cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-i"])
        .arg(input)
        .args([
            "-vn",
            "-ac",
            channels.as_str(),
            "-ar",
            rate.as_str(),
            "-c:a",
            "pcm_s16le",
            "-f",
            "wav",
            "pipe:1",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = cmd.spawn().map_err(|_| false)?;
    let mut stdout = match child.stdout.take() {
        Some(stdout) => stdout,
        None => {
            kill_child(&mut child);
            return Err(false);
        }
    };
    if skip_wave_header(&mut stdout).is_none() {
        kill_child(&mut child);
        return Err(false);
    }
    let mut file = match File::create(temp_path) {
        Ok(file) => file,
        Err(_) => {
            kill_child(&mut child);
            return Err(false);
        }
    };
    if file.write_all(&wav_header(0)).is_err() {
        kill_child(&mut child);
        remove_temp_file(temp_path);
        return Err(false);
    }

    let mut waveform = WaveformBuilder::new();
    let mut pending_byte: Option<u8> = None;
    let mut buffer = [0u8; READ_CHUNK];
    loop {
        if stale() {
            kill_child(&mut child);
            remove_temp_file(temp_path);
            return Err(true);
        }
        let read = match stdout.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(_) => {
                kill_child(&mut child);
                remove_temp_file(temp_path);
                return Err(false);
            }
        };
        let chunk = &buffer[..read];
        if file.write_all(chunk).is_err() {
            kill_child(&mut child);
            remove_temp_file(temp_path);
            return Err(false);
        }
        for &byte in chunk {
            match pending_byte.take() {
                Some(low) => {
                    let sample = i16::from_le_bytes([low, byte]);
                    waveform.push(f32::from(sample) / 32768.0);
                }
                None => pending_byte = Some(byte),
            }
        }
    }

    let status = match child.wait() {
        Ok(status) => status,
        Err(_) => {
            remove_temp_file(temp_path);
            return Err(false);
        }
    };
    if stale() {
        remove_temp_file(temp_path);
        return Err(true);
    }
    let samples = waveform.samples();
    let data_size = u32::try_from(samples.saturating_mul(2));
    match (status.success(), data_size) {
        (true, Ok(data_size)) if samples > 0 => {
            let patched = file.seek(SeekFrom::Start(0)).is_ok()
                && file.write_all(&wav_header(data_size)).is_ok();
            drop(file);
            if !patched {
                remove_temp_file(temp_path);
                return Err(false);
            }
        }
        _ => {
            drop(file);
            remove_temp_file(temp_path);
            return Err(false);
        }
    }

    Ok(Decoded {
        temp_path: temp_path.to_path_buf(),
        duration_ms: duration_ms_of_samples(samples),
        waveform: Arc::new(waveform.finish()),
    })
}

fn run_decode_job(
    input: PathBuf,
    generation: u64,
    generations: Arc<AtomicU64>,
    outcome_tx: Sender<DecodeOutcome>,
) {
    let temp_path = temp_path_for_load();
    match decode_to_temp_file(&input, generation, &generations, &temp_path) {
        Ok(decoded) => {
            if outcome_tx
                .send(DecodeOutcome::Ready {
                    generation,
                    decoded,
                })
                .is_err()
            {
                remove_temp_file(&temp_path);
            }
        }
        Err(true) => {
            // 已被切文件/`clear` 取代：临时文件已在解码内回收，不再上报。
        }
        Err(false) => {
            let _ = outcome_tx.send(DecodeOutcome::Failed { generation });
        }
    }
}

/// 字幕音频后端。所有getter都只做非阻塞收割与快照读取，可约每 100 ms 轮询一次。
pub(crate) struct SubtitleAudio {
    shared: Arc<Mutex<Shared>>,
    generations: Arc<AtomicU64>,
    outcome_tx: Sender<DecodeOutcome>,
    outcome_rx: Mutex<Receiver<DecodeOutcome>>,
    cmd_tx: Option<Sender<Cmd>>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl SubtitleAudio {
    pub(crate) fn speed(&self) -> f32 {
        lock_shared(&self.shared).speed
    }

    pub(crate) fn set_speed(&mut self, speed: f32) {
        if speed.is_nan() {
            return;
        }
        let speed = speed.clamp(0.5, 2.);
        lock_shared(&self.shared).speed = speed;
        self.send_cmd(Cmd::SetSpeed(speed));
    }

    pub(crate) fn volume(&self) -> f32 {
        lock_shared(&self.shared).volume
    }

    pub(crate) fn set_volume(&mut self, volume: f32) {
        if volume.is_nan() {
            return;
        }
        let mut state = lock_shared(&self.shared);
        state.volume = volume.clamp(0., 1.);
        self.send_cmd(Cmd::SetVolume(state.effective_volume()));
    }

    pub(crate) fn muted(&self) -> bool {
        lock_shared(&self.shared).muted
    }

    pub(crate) fn set_muted(&mut self, muted: bool) {
        let mut state = lock_shared(&self.shared);
        state.muted = muted;
        self.send_cmd(Cmd::SetVolume(state.effective_volume()));
    }

    pub(crate) fn toggle_muted(&mut self) {
        self.set_muted(!self.muted());
    }

    fn send_cmd(&self, cmd: Cmd) {
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(cmd);
        }
    }

    fn next_gen(&self) -> u64 {
        self.generations.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// 非阻塞收割解码结果：过期代次的临时文件直接回收；当前代次就绪后把源
    /// 交给播放线程（命令顺序保证先装源、再执行随后的播放/定位命令）。
    fn harvest(&self) {
        let outcomes: Vec<DecodeOutcome> = {
            let rx = self
                .outcome_rx
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let mut outcomes = Vec::new();
            while let Ok(outcome) = rx.try_recv() {
                outcomes.push(outcome);
            }
            outcomes
        };
        for outcome in outcomes {
            match outcome {
                DecodeOutcome::Ready {
                    generation,
                    decoded,
                } => {
                    let Decoded {
                        temp_path,
                        duration_ms,
                        waveform,
                    } = decoded;
                    let applied =
                        lock_shared(&self.shared).apply_ready(generation, duration_ms, waveform);
                    if applied {
                        self.send_cmd(Cmd::LoadSource {
                            generation,
                            path: temp_path,
                            duration_ms,
                        });
                    } else {
                        remove_temp_file(&temp_path);
                    }
                }
                DecodeOutcome::Failed { generation } => {
                    if lock_shared(&self.shared).apply_failed(generation) {
                        crate::crashlog::log_warn("subtitle audio decode failed");
                    }
                }
            }
        }
    }

    /// 换文件：取消上一份解码、停掉旧源，后台解码新文件。加载完成前可再调用。
    pub(crate) fn load(&mut self, path: PathBuf) {
        self.harvest();
        let generation = self.next_gen();
        {
            let mut shared = lock_shared(&self.shared);
            shared.begin_loading(generation);
        }
        self.send_cmd(Cmd::Stop);
        let generations = self.generations.clone();
        let outcome_tx = self.outcome_tx.clone();
        let spawned = std::thread::Builder::new()
            .name("oneasr-subtitle-audio-decode".to_string())
            .spawn(move || run_decode_job(path, generation, generations, outcome_tx));
        if spawned.is_err() {
            lock_shared(&self.shared).apply_failed(generation);
            crate::crashlog::log_warn("subtitle audio decode thread failed to start");
        }
    }

    /// 卸下当前音频并取消未完成的解码；之后所有getter回到空状态。
    pub(crate) fn clear(&mut self) {
        self.harvest();
        let generation = self.next_gen();
        lock_shared(&self.shared).clear(generation);
        self.send_cmd(Cmd::Stop);
    }

    /// 从 `ms` 起播。加载中调用只记意图（与落点），就绪后自动起播。
    pub(crate) fn play(&mut self, ms: u64) {
        self.harvest();
        let (status, position) = {
            let mut shared = lock_shared(&self.shared);
            shared.apply_play(ms);
            (shared.status, shared.position_ms)
        };
        if status == Status::Ready
            && let Some(position) = position
        {
            self.send_cmd(Cmd::Play(position));
        }
    }

    pub(crate) fn pause(&mut self) {
        self.harvest();
        let status = {
            let mut shared = lock_shared(&self.shared);
            shared.apply_pause();
            shared.status
        };
        if status == Status::Ready {
            self.send_cmd(Cmd::Pause);
        }
    }

    /// 定位并保留当前播放/暂停状态；加载中只更新落点。
    pub(crate) fn seek(&mut self, ms: u64) {
        self.harvest();
        let (status, position) = {
            let mut shared = lock_shared(&self.shared);
            shared.apply_seek(ms);
            (shared.status, shared.position_ms)
        };
        if status == Status::Ready
            && let Some(position) = position
        {
            self.send_cmd(Cmd::Seek(position));
        }
    }

    /// 播放中的音频位置；无可用音频（空/失败）时为 `None`，
    /// 加载中为已确认的播放落点，就绪后为当前播放位置。
    pub(crate) fn position_ms(&self) -> Option<u64> {
        self.harvest();
        lock_shared(&self.shared).visible_position()
    }

    /// 当前音频的多级波形金字塔；未就绪时为空。
    pub(crate) fn waveform(&self) -> Arc<WaveformPyramid> {
        self.harvest();
        lock_shared(&self.shared).waveform.clone()
    }

    /// 仅供 UI 测试注入合成波形，不依赖外部 ffmpeg 解码。
    #[cfg(test)]
    pub(crate) fn set_test_waveform(&self, duration_ms: u64, waveform: Arc<WaveformPyramid>) {
        let mut shared = lock_shared(&self.shared);
        let generation = shared.generation;
        shared.begin_loading(generation);
        shared.apply_ready(generation, duration_ms, waveform);
    }

    pub(crate) fn duration_ms(&self) -> Option<u64> {
        self.harvest();
        lock_shared(&self.shared).duration_ms
    }

    pub(crate) fn failed(&self) -> bool {
        self.harvest();
        lock_shared(&self.shared).failed()
    }

    pub(crate) fn loading(&self) -> bool {
        self.harvest();
        lock_shared(&self.shared).status == Status::Loading
    }
}

impl Default for SubtitleAudio {
    fn default() -> Self {
        let shared = Arc::new(Mutex::new(Shared::new()));
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (outcome_tx, outcome_rx) = mpsc::channel();
        let worker = Worker {
            speed: 1.,
            volume: 1.,
            sample_pos: Arc::default(),
            cmd_rx,
            shared: shared.clone(),
            stream_fault: Arc::new(AtomicBool::new(false)),
            sink: None,
            player: None,
            source: None,
            source_gen: 0,
            duration_ms: 0,
        };
        let handle = std::thread::Builder::new()
            .name("oneasr-subtitle-audio".to_string())
            .spawn(move || {
                let mut worker = worker;
                worker.run();
            });
        let (cmd_tx, worker) = match handle {
            Ok(handle) => (Some(cmd_tx), Some(handle)),
            Err(error) => {
                crate::crashlog::log_warn(format!(
                    "subtitle audio worker failed to start: {error}"
                ));
                (None, None)
            }
        };
        Self {
            shared,
            generations: Arc::new(AtomicU64::new(0)),
            outcome_tx,
            outcome_rx: Mutex::new(outcome_rx),
            cmd_tx,
            worker,
        }
    }
}

impl Drop for SubtitleAudio {
    fn drop(&mut self) {
        // 先作废在途解码（解码线程会自行杀掉 ffmpeg 并删临时文件），再停播放线程。
        self.generations.fetch_add(1, Ordering::SeqCst);
        self.send_cmd(Cmd::Shutdown);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn step_playback_speed_clamps_without_wrapping() {
        for (current, slower, faster) in [
            (0.5, 0.5, 0.75),
            (0.6, 0.5, 0.75),
            (0.75, 0.5, 1.0),
            (1.0, 0.75, 1.25),
            (1.00005, 0.75, 1.25),
            (0.99995, 0.75, 1.25),
            (1.1, 1.0, 1.25),
            (1.25, 1.0, 1.5),
            (1.5, 1.25, 2.0),
            (2.0, 1.5, 2.0),
        ] {
            assert_eq!(super::step_playback_speed(current, true), faster);
            assert_eq!(super::step_playback_speed(current, false), slower);
        }
    }

    use std::sync::Arc;

    use super::{SAMPLE_RATE, Shared, clamp_position_ms, duration_ms_of_samples, wav_header};
    use crate::app::subtitle_waveform::{WaveformBuilder, WaveformPyramid};

    #[test]
    fn media_clock_samples() {
        use rodio::Source;
        use std::sync::atomic::Ordering;
        let inner = rodio::buffer::SamplesBuffer::new(
            1.try_into().unwrap(),
            SAMPLE_RATE.try_into().unwrap(),
            vec![0.; 16000],
        );
        let mut source = super::MediaClockSource {
            inner,
            sample_pos: Arc::default(),
        };
        let pos = source.sample_pos.clone();
        assert_eq!(source.by_ref().take(32).count(), 32);
        assert_eq!(pos.load(Ordering::Relaxed), 32);
        let mut fast = source.speed(2.);
        fast.try_seek(std::time::Duration::from_millis(250))
            .unwrap();
        assert_eq!(duration_ms_of_samples(pos.load(Ordering::Relaxed)), 500);
        fast.set_factor(0.5);
        fast.next().unwrap();
        assert_eq!(pos.load(Ordering::Relaxed), 8001);
        assert_eq!(fast.count(), 7999);
        assert_eq!(pos.load(Ordering::Relaxed), 16000);
    }

    #[test]
    fn playback_preferences() {
        let mut audio = super::SubtitleAudio::default();
        assert_eq!(
            (audio.speed(), audio.volume(), audio.muted()),
            (1., 1., false)
        );
        for (speed, label) in [
            (0.5, "0.5x"),
            (0.75, "0.75x"),
            (1., "1x"),
            (1.25, "1.25x"),
            (1.5, "1.5x"),
            (2., "2x"),
        ] {
            audio.set_speed(speed);
            assert_eq!(super::format_playback_speed(audio.speed()), label);
        }
        assert_eq!(super::step_playback_speed(1., true), 1.25);
        assert_eq!(super::step_playback_speed(1., false), 0.75);
        audio.set_speed(-1.);
        audio.set_volume(3.);
        assert_eq!((audio.speed(), audio.volume()), (0.5, 1.));
        audio.set_speed(3.);
        audio.set_volume(-1.);
        assert_eq!((audio.speed(), audio.volume()), (2., 0.));
        audio.toggle_muted();
        audio.set_volume(0.4);
        audio.clear();
        super::lock_shared(&audio.shared).begin_loading(5);
        assert_eq!(
            (audio.speed(), audio.volume(), audio.muted()),
            (2., 0.4, true)
        );
        assert_eq!(super::lock_shared(&audio.shared).effective_volume(), 0.);
        audio.toggle_muted();
        assert_eq!(super::lock_shared(&audio.shared).effective_volume(), 0.4);
    }

    fn test_waveform(peak: f32) -> Arc<WaveformPyramid> {
        let mut builder = WaveformBuilder::new();
        builder.push(peak);
        Arc::new(builder.finish())
    }

    fn ready_shared(duration_ms: u64, waveform: Arc<WaveformPyramid>) -> Shared {
        let mut shared = Shared::new();
        shared.begin_loading(1);
        assert!(shared.apply_ready(1, duration_ms, waveform));
        shared
    }

    #[test]
    fn duration_comes_from_sample_count() {
        assert_eq!(duration_ms_of_samples(SAMPLE_RATE as u64), 1_000);
        assert_eq!(duration_ms_of_samples(SAMPLE_RATE as u64 / 2), 500);
        assert_eq!(duration_ms_of_samples(0), 0);
        assert_eq!(duration_ms_of_samples(1), 0);
    }

    #[test]
    fn wav_header_describes_mono_pcm_at_target_rate() {
        let header = wav_header(32_000);
        let u32_at = |at: usize| u32::from_le_bytes(header[at..at + 4].try_into().unwrap());
        let u16_at = |at: usize| u16::from_le_bytes(header[at..at + 2].try_into().unwrap());
        assert_eq!(&header[0..4], b"RIFF");
        assert_eq!(u32_at(4), 36 + 32_000);
        assert_eq!(&header[8..12], b"WAVE");
        assert_eq!(u16_at(22), 1);
        assert_eq!(u32_at(24), SAMPLE_RATE);
        assert_eq!(u32_at(28), SAMPLE_RATE * 2);
        assert_eq!(u16_at(34), 16);
        assert_eq!(&header[36..40], b"data");
        assert_eq!(u32_at(40), 32_000);
    }

    #[test]
    fn clamp_position_uses_duration_only_when_known() {
        assert_eq!(clamp_position_ms(50, Some(10)), 10);
        assert_eq!(clamp_position_ms(5, Some(10)), 5);
        assert_eq!(clamp_position_ms(5, None), 5);
    }

    #[test]
    fn play_and_seek_during_loading_land_clamped_on_ready() {
        let mut shared = Shared::new();
        shared.begin_loading(1);
        shared.apply_play(5_000);
        assert_eq!(shared.visible_position(), Some(5_000));
        // 加载中的定位保留播放意图（断骨：定位若清掉意图，此断言与下一条同红）。
        shared.apply_seek(999_999);
        assert!(shared.playing);
        assert_eq!(shared.visible_position(), Some(999_999));

        assert!(shared.apply_ready(1, 60_000, test_waveform(0.5)));
        assert_eq!(shared.visible_position(), Some(60_000));
        assert_eq!(shared.duration_ms, Some(60_000));
        assert!(!shared.waveform.is_empty());
    }

    #[test]
    fn seek_preserves_playing_state_and_pause_freezes_position() {
        let mut shared = ready_shared(60_000, Arc::default());
        assert_eq!(shared.visible_position(), Some(0));

        shared.apply_play(1_000);
        shared.apply_seek(2_000);
        assert!(shared.playing, "定位必须保留播放状态");
        assert_eq!(shared.visible_position(), Some(2_000));

        shared.apply_pause();
        assert!(!shared.playing);
        assert_eq!(shared.visible_position(), Some(2_000));

        shared.apply_seek(3_000);
        assert!(!shared.playing, "暂停中的定位不能变成播放");
        assert_eq!(shared.visible_position(), Some(3_000));
    }

    #[test]
    fn empty_failed_and_stale_generations_have_no_position() {
        let mut shared = Shared::new();
        assert_eq!(shared.visible_position(), None);
        assert!(!shared.failed());

        // 旧代次的就绪结果不许冒充当前文件。
        shared.begin_loading(2);
        assert!(!shared.apply_ready(1, 10_000, Arc::default()));
        assert_eq!(shared.visible_position(), None);
        assert_eq!(shared.duration_ms, None);

        assert!(shared.apply_failed(2));
        assert_eq!(shared.visible_position(), None);
        assert!(shared.failed());
        // 重复失败上报不重复触发（调用方据此只记一次日志）。
        assert!(!shared.apply_failed(2));
    }

    #[test]
    fn clear_and_new_load_reset_everything() {
        let mut shared = ready_shared(60_000, test_waveform(1.0));
        shared.apply_play(2_000);

        shared.clear(2);
        assert_eq!(shared.visible_position(), None);
        assert_eq!(shared.duration_ms, None);
        assert!(shared.waveform.is_empty());
        assert!(!shared.playing);
        assert!(!shared.failed());

        shared.begin_loading(3);
        assert_eq!(shared.visible_position(), None);
        assert!(shared.apply_ready(3, 1_000, Arc::default()));
        assert_eq!(shared.visible_position(), Some(0));
    }

    #[test]
    fn ended_position_is_the_duration_and_stops_playing() {
        let mut shared = ready_shared(60_000, Arc::default());
        shared.apply_play(59_000);
        shared.note_ended(1);
        assert_eq!(shared.visible_position(), Some(60_000));
        assert!(!shared.playing);
        // 旧代次的结束事件不许改当前状态。
        shared.apply_play(1_000);
        shared.note_ended(999);
        assert_eq!(shared.visible_position(), Some(1_000));
        assert!(shared.playing);
    }
}

#[test]
fn wave_pipe_excludes_odd_metadata_and_unknown_length() {
    let mut bytes = &b"RIFF\xff\xff\xff\xffWAVELIST\x03\0\0\0abc\0data\xff\xff\xff\xff\x12\x34"[..];
    assert_eq!(skip_wave_header(&mut bytes), Some(()));
    assert_eq!(bytes, b"\x12\x34");
}

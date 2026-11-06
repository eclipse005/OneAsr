<div align="center">
  <h1>OneAsr</h1>
  <p>Local · Offline · Batch audio/video → SRT / ASS / TXT subtitles</p>
  <p>Windows / Linux / macOS · Built on Qwen3-ASR · Nothing leaves your machine</p>

  [![GitHub stars](https://img.shields.io/github/stars/eclipse005/OneAsr?style=flat-square&logo=github&color=f59e0b)](https://github.com/eclipse005/OneAsr/stargazers) [![GitHub forks](https://img.shields.io/github/forks/eclipse005/OneAsr?style=flat-square&logo=github)](https://github.com/eclipse005/OneAsr/network/members) [![CI](https://img.shields.io/github/actions/workflow/status/eclipse005/OneAsr/ci.yml?branch=master&style=flat-square&label=ci)](https://github.com/eclipse005/OneAsr/actions/workflows/ci.yml) [![License](https://img.shields.io/github/license/eclipse005/OneAsr?style=flat-square&color=16a34a)](LICENSE)

  [![Windows](https://img.shields.io/badge/Windows-x64-0078D6?style=flat-square&logo=data%3Aimage%2Fsvg%2Bxml%3Bbase64%2CPHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCIgZmlsbD0iI2ZmZiI%2BPHBhdGggZD0iTTAsMEgxMS4zNzdWMTEuMzcySDBaTTEyLjYyMywwSDI0VjExLjM3MkgxMi42MjNaTTAsMTIuNjIzSDExLjM3N1YyNEgwWm0xMi42MjMsMEgyNFYyNEgxMi42MjMiLz48L3N2Zz4%3D)](#download) [![macOS](https://img.shields.io/badge/macOS-Apple%20Silicon-111111?style=flat-square&logo=apple&logoColor=white)](#download) [![Linux](https://img.shields.io/badge/Linux-x86__64-FCC624?style=flat-square&logo=linux&logoColor=111111)](#download)

  [Download](#download) · [Quick start](#quick-start) · [Screenshots](#screenshots) · [CLI](#cli) · [Release](https://github.com/eclipse005/OneAsr/releases)

  **English** · [简体中文](README.zh-CN.md)
</div>

## How it works

Everything runs on your machine — no cloud, no account.

| Mode | Input | Pipeline | Output |
|---|---|---|---|
| **Transcribe** | audio / video | VAD → Qwen3-ASR → CTC alignment → smart segmentation | SRT / ASS / TXT |
| **Transcript matching** | audio / video + a checked .txt / .srt | CTC alignment (recognition is skipped) | SRT / ASS |

Optional vocal separation (HTDemucs) can run before either mode.

## Download

Current version **[v2.0.0](https://github.com/eclipse005/OneAsr/releases/tag/v2.0.0)** (click a file name to download):

| Platform | Download |
|------|------|
| Windows | [Installer](https://github.com/eclipse005/OneAsr/releases/download/v2.0.0/OneAsr_2.0.0_windows_setup.exe) · [Portable](https://github.com/eclipse005/OneAsr/releases/download/v2.0.0/OneAsr_2.0.0_windows_portable.zip) |
| Linux x64 | [.deb](https://github.com/eclipse005/OneAsr/releases/download/v2.0.0/OneAsr_2.0.0_linux_x64.deb) · [Portable](https://github.com/eclipse005/OneAsr/releases/download/v2.0.0/OneAsr_2.0.0_linux_x64.tar.gz) |
| macOS (Apple Silicon) | [Disk image](https://github.com/eclipse005/OneAsr/releases/download/v2.0.0/OneAsr_2.0.0_macos.dmg) |

## Quick start

1. Run the app (`oneasr.exe` on Windows, `oneasr` on Linux / macOS)
2. **Settings** → download the **ASR** model (0.6B recommended first) + an **aligner** (required for SRT / ASS; a TXT-only run does not need it)
3. Pick the source language → add audio/video → Start
4. Grab the matching `.srt` from the output folder
5. Already have a verified script? Pick it together with the media and Start — recognition is skipped and your lines are aligned directly (output: `video.aligned.srt`; enable SRT or ASS in Settings first)

## Screenshots

Four screens of this build (same window size):

| Queue | Transcript |
|---|---|
| <img src="docs/images/main.png" width="420" alt="Queue with one task" /> | <img src="docs/images/transcript.png" width="420" alt="Transcript matching, line by line" /> |

| Statistics | Settings |
|---|---|
| <img src="docs/images/stats.png" width="420" alt="Statistics: totals, year heatmap, months, languages" /> | <img src="docs/images/settings.png" width="420" alt="Settings: general / output / models / inference / system" /> |

## Features

- **Small and native**: one Rust binary, no Electron, no bundled browser — the portable zip is 65 MB instead of 220 MB, and it starts in well under a second
- **Six screens, one window**: queue · transcript · hotwords · statistics · settings · guide, all reachable from a narrow rail; the status bar always shows both engines (ready / why not)
- **Fully local**: transcription and alignment run on your machine; after the models are downloaded you can go offline
- **Batch queue**: drop in many files at once; progress and stage are always visible
- **Reliable timing**: word-level alignment + smart sentence segmentation — not whole-segment guesses
- **Transcript matching**: already have a verified script? Attach it and recognition is skipped — your lines keep their wording and get real timestamps
- **ASS karaoke output**: CJK characters (words in spaced languages) each carry their own timing for player highlighting
- **Local aligner (default)**: frame-synchronous and fully local, no language coverage limits
- **Legacy aligner**: the Qwen forced aligner is still selectable in Settings if you prefer it
- **11 source languages**: 中文普通话, English, 粤语, 日本語, 한국어, Français, Deutsch, Italiano, Español, Português, Русский (set manually per task; no auto-detection)
- **Two ASR sizes**: 0.6B (faster / less VRAM) · 1.7B (more accurate / more resources)
- **Output options**: SRT / ASS / TXT, in any combination; saved next to the video by default
- **Transcribe only**: tick TXT alone (no SRT / ASS) and the task stops at transcription — one sentence per line, cut on sentence punctuation; an aligner model is not needed at all
- **Chinese script choice**: original / Simplified / Traditional (Chinese & Cantonese only; timing is unaffected)
- **Vocal separation (optional)**: strips BGM / noise before transcribing
- **Hotwords (optional)**: put the names and terms the model keeps mishearing in a list and the transcription gets them right; Chinese and English only (separate ~940 MB model download)
- **GPU acceleration**: NVIDIA / AMD / Intel / Apple Silicon; falls back to CPU automatically when no discrete GPU is present

## Models & sizes

The installer ships **no** weights; models download from ModelScope on first use (resumable):

| Component | Approx. size | Notes |
|------|--------|------|
| Qwen3-ASR-0.6B-hf | ~1.6 GB | Default recommendation |
| Qwen3-ASR-1.7B-hf | ~4.1 GB | Higher accuracy |
| omniASR-CTC-300M-v2-hf | ~1.3 GB | Required, shared by all ASR sizes |
| Qwen3-ForcedAligner-0.6B-hf | ~1.8 GB | Optional — only if you switch the aligner |
| HTDemucs v4 vocal weights | ~84 MB | Optional |
| SenseVoiceSmall (hotword model) | ~940 MB | Optional — only when you use hotwords |

Common setups total about 2.9–5.4 GB. Only the model download needs network; transcription itself runs offline.

## CLI

The installer ships `oneasr-cli` (same pipeline as the GUI). Download the models via the GUI first (or `oneasr-cli download --model 0.6b`), then:

```powershell
oneasr-cli.exe transcribe --input "video.mp4" --language zh --backend auto --output "out.srt"
```

`align` attaches a transcript (`--text script.txt`) and stamps it with timestamps without recognition; `render` re-renders a saved `timeline.json` into another preset without loading any models. `transcript inspect|split|polish` summarizes, re-segments or beautifies a script before alignment; `status` reports model readiness and `probe` reports a file's duration and media kind; `--events=json` streams machine-readable progress. `--txt` also writes a text transcript, `--script original|simplified|traditional` switches the Chinese glyph set, `--vocal-separation` separates vocals first, `--hotword-group <name>` uses a saved hotword group and `--hotwords <list>` takes an inline list (Chinese / English tasks). See `--help` for all options.

## Requirements

- OS: Windows 10 / 11, Linux, macOS (Apple Silicon)
- GPU: 4 GB+ VRAM recommended for 0.6B, 6 GB+ for 1.7B; CPU works without a discrete GPU (slower but usable)
- Network: only for the first model download
- ffmpeg: already bundled in every release. **Building from source?** Either way works — unpack the
  matching archive from [ffmpeg 7.1.2](https://github.com/Tyrrrz/FFmpegBin/releases/tag/7.1.2) and
  drop `ffmpeg.exe` (Windows) or `ffmpeg` (Linux / macOS) into `bin/`; or do nothing at all if ffmpeg
  is already installed system-wide (the app uses the copy in `bin/` first, then the one on `PATH`)

## Tips

- **Picking the wrong source language** is the most common failure; choose 粤语 for Cantonese, and 中文普通话 for other Chinese dialects
- With heavy BGM / noise, turn on vocal separation first — accuracy improves a lot
- The macOS build is unsigned: the DMG includes 安装 OneAsr.command + 安装说明.txt; follow the notes — the Terminal method is listed first and works on every macOS version
- On Linux, extract the tar.gz into your home folder
- On Linux, run `bash install-desktop.sh` from the portable package on first use — it registers the app icon and launcher (Linux does not embed icons in ELF executables)

## Community

Announced and discussed at: [LINUX DO](https://linux.do/) · [52pojie](https://www.52pojie.cn/) · [Appinn forums](https://meta.appinn.net/)

## License

- This project's code: **MIT**
- Model weights and their terms follow [Qwen3-ASR](https://github.com/QwenLM/Qwen3-ASR) and their hosts
- Engines: [qwen3-asr-wgpu](https://github.com/eclipse005/qwen3-asr-wgpu) · [ctc-forced-aligner-wgpu](https://github.com/eclipse005/ctc-forced-aligner-wgpu) · [qwen3-aligner-wgpu](https://github.com/eclipse005/qwen3-aligner-wgpu) · [demucs-wgpu](https://github.com/eclipse005/demucs-wgpu)

## Star History

[![Star History Chart](https://api.star-history.com/svg?repos=eclipse005/OneAsr&type=Date)](https://star-history.com/#eclipse005/OneAsr&Date)

<p align="center">
  <sub>When reporting an issue, please include your OS version, GPU & VRAM, the model used (0.6B / 1.7B) and the error message</sub>
</p>

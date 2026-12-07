<div align="center">
  <h1>OneAsr</h1>
  <p>Local · Offline · Batch audio/video → SRT / ASS / TXT subtitles</p>
  <p>Windows / Linux / macOS · Built on Qwen3-ASR &amp; Fluid Speech Pro · Nothing leaves your machine</p>

  [![GitHub stars](https://img.shields.io/github/stars/eclipse005/OneAsr?style=flat-square&logo=github&color=f59e0b)](https://github.com/eclipse005/OneAsr/stargazers) [![GitHub forks](https://img.shields.io/github/forks/eclipse005/OneAsr?style=flat-square&logo=github)](https://github.com/eclipse005/OneAsr/network/members) [![CI](https://img.shields.io/github/actions/workflow/status/eclipse005/OneAsr/ci.yml?branch=master&style=flat-square&label=ci)](https://github.com/eclipse005/OneAsr/actions/workflows/ci.yml) [![License](https://img.shields.io/github/license/eclipse005/OneAsr?style=flat-square&color=16a34a)](LICENSE)

  [![Windows](https://img.shields.io/badge/Windows-x64-0078D6?style=flat-square&logo=data%3Aimage%2Fsvg%2Bxml%3Bbase64%2CPHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCIgZmlsbD0iI2ZmZiI%2BPHBhdGggZD0iTTAsMEgxMS4zNzdWMTEuMzcySDBaTTEyLjYyMywwSDI0VjExLjM3MkgxMi42MjNaTTAsMTIuNjIzSDExLjM3N1YyNEgwWm0xMi42MjMsMEgyNFYyNEgxMi42MjMiLz48L3N2Zz4%3D)](#download) [![macOS](https://img.shields.io/badge/macOS-Apple%20Silicon-111111?style=flat-square&logo=apple&logoColor=white)](#download) [![Linux](https://img.shields.io/badge/Linux-x86__64-FCC624?style=flat-square&logo=linux&logoColor=111111)](#download)

  [Download](#download) · [Quick start](#quick-start) · [Screenshots](#screenshots) · [CLI](#cli) · [Release](https://github.com/eclipse005/OneAsr/releases)

  **English** · [简体中文](README.zh-CN.md)
</div>

## How it works

Everything runs on your machine — no cloud, no account.

| Mode | Input | Pipeline | Output |
|---|---|---|---|
| **Transcribe** | audio / video | VAD → Qwen3-ASR / Fluid Speech Pro → word-level timing (built-in on Fluid, or external aligner) → smart segmentation | SRT / ASS / TXT |
| **Transcript matching** | audio / video + a checked .txt / .srt | CTC alignment (recognition is skipped) | SRT / ASS |

## Download

Current version **[v2.0.0](https://github.com/eclipse005/OneAsr/releases/tag/v2.0.0)** (click a file name to download):

| Platform | Download |
|------|------|
| Windows | [Installer](https://github.com/eclipse005/OneAsr/releases/download/v2.0.0/OneAsr_2.0.0_windows_setup.exe) · [Portable](https://github.com/eclipse005/OneAsr/releases/download/v2.0.0/OneAsr_2.0.0_windows_portable.zip) · [CLI](https://github.com/eclipse005/OneAsr/releases/download/v2.0.0/OneAsr_2.0.0_windows_cli.zip) |
| Linux x64 | [.deb](https://github.com/eclipse005/OneAsr/releases/download/v2.0.0/OneAsr_2.0.0_linux_x64.deb) · [Portable](https://github.com/eclipse005/OneAsr/releases/download/v2.0.0/OneAsr_2.0.0_linux_x64.tar.gz) · [CLI](https://github.com/eclipse005/OneAsr/releases/download/v2.0.0/OneAsr_2.0.0_linux_x64_cli.tar.gz) |
| macOS (Apple Silicon) | [Disk image](https://github.com/eclipse005/OneAsr/releases/download/v2.0.0/OneAsr_2.0.0_macos.dmg) · [CLI](https://github.com/eclipse005/OneAsr/releases/download/v2.0.0/OneAsr_2.0.0_macos_cli.tar.gz) |

The desktop app and the CLI are now **separate downloads**: the installer and portable packages contain only the GUI app; grab the CLI asset for your platform if you need it.

## Quick start

1. Run the app (`oneasr.exe` on Windows, `oneasr` on Linux / macOS)
2. **Models** (or first-run setup) → download an **ASR** model (Qwen3-ASR 0.6B for CJK/general, or **Fluid Speech Pro** for 25 European languages with built-in timing) + an **aligner** when needed (skipped for TXT-only runs or Fluid with built-in timestamps)
3. Pick the source language → add audio/video → Start
4. Grab the matching `.srt` from the output folder
5. Already have a verified script? Pick it together with the media and Start — recognition is skipped and your lines are aligned directly (output: `video.aligned.srt`; enable SRT or ASS in Settings first)

## Screenshots

Six of the eight screens, at the default window size:

| Queue | Subtitles |
|---|---|
| <img src="docs/images/en/queue.png" width="420" alt="Queue: five files with status, language and actions, next to the current-task panel" /> | <img src="docs/images/en/subtitles.png" width="420" alt="Subtitles: a .txt transcript matched line by line, with review and export" /> |

| Hotwords | Statistics |
|---|---|
| <img src="docs/images/en/hotwords.png" width="420" alt="Hotwords: groups on the left, the selected group's words on the right" /> | <img src="docs/images/en/stats.png" width="420" alt="Statistics: totals, grouped KPIs, year heatmap, 30-day trend" /> |

| Models | Settings |
|---|---|
| <img src="docs/images/en/models.png" width="420" alt="Models: transcription and alignment cards, each with its own status" /> | <img src="docs/images/en/settings.png" width="420" alt="Settings: general / output / inference / system" /> |

## Features

- **Small and native**: one Rust binary, no Electron, no bundled browser — a fraction of the size of an Electron app, and it starts in well under a second
- **Eight screens, one window**: queue · subtitles · hotwords · stats · history · models · settings · manual, all reachable from a narrow rail; the status bar always shows both engines (ready / why not)
- **Fully local**: transcription and alignment run on your machine; after the models are downloaded you can go offline
- **Batch queue**: drop in many files at once; progress and stage are always visible
- **Reliable timing**: word-level alignment + smart sentence segmentation — not whole-segment guesses
- **Transcript matching**: already have a verified script? Attach it and recognition is skipped — your lines keep their wording and get real timestamps
- **ASS karaoke output**: CJK characters (words in spaced languages) each carry their own timing for player highlighting
- **Local alignment**: both aligners run on your machine; no cloud dependency
- **Two aligners, your pick**: Qwen (default, word-level) or CTC (frame-synchronous) — switchable in Settings
- **Model-aware languages (29 languages + auto-detect)**: Qwen3-ASR supports 11 languages (中文普通话, English, 粤语, 日本語, 한국어, Français, Deutsch, Italiano, Español, Português, Русский); **Fluid Speech Pro** supports 25 European languages plus automatic language detection. Language menus dynamically show what the active model stack supports
- **Two ASR families**: Qwen3-ASR (`0.6B` / `1.7B`, FP16 & int8) and **Fluid Speech Pro** (25 European languages, built-in word timestamps, optional Clean speech mode)
- **Output options**: SRT / ASS / TXT, in any combination; saved next to the video by default
- **Transcribe only**: tick TXT alone (no SRT / ASS) and the task stops at transcription — one sentence per line, cut on sentence punctuation; an aligner model is not needed at all
- **Chinese script choice**: original / Simplified / Traditional (Chinese & Cantonese only; timing is unaffected)
- **Hotwords (optional)**: put the names and terms the model keeps mishearing in a list and the transcription gets them right; Qwen3-ASR Chinese tasks (separate ~940 MB model download)
- **GPU acceleration**: NVIDIA / AMD / Intel / Apple Silicon; falls back to CPU automatically when no discrete GPU is present

## Models & sizes

The installer ships **no** weights; models download from ModelScope on first use (resumable):

| Component | Approx. size | Notes |
|------|--------|------|
| Qwen3-ASR-0.6B-hf | ~1.6 GB | Default recommendation for CJK / general (int8 available) |
| Qwen3-ASR-1.7B-hf | ~4.1 GB | Higher accuracy (int8 available) |
| fluid-speech-pro (`fluid-speech-pro.nemo`) | ~2.45 GB | 25 European languages · built-in word timing · optional Clean mode (CC BY 4.0) |
| omniASR-CTC-300M-v2-hf | ~1.3 GB | Optional — transcript matching always uses it |
| Qwen3-ForcedAligner-Ultra | ~1.8 GB | Default external aligner — downloaded when needed |
| SenseVoiceSmall (hotword model) | ~940 MB | Optional — only when you use hotwords on Qwen3-ASR |

Common setups total about 3.5–6.0 GB. Only the model download needs network; transcription itself runs offline.

## CLI

`oneasr-cli` is a **separate download** (see the table above), no longer bundled with the installer or portable app. Extract it into your OneAsr install folder beside `oneasr.exe` / `oneasr` and `bin/ffmpeg.exe` / `bin/ffmpeg`, or pass `--app-root`. Download the models via the GUI first (or `oneasr-cli download --model 0.6b`), then:

```powershell
oneasr-cli.exe transcribe --input "video.mp4" --language zh --backend auto --output "out.srt"
```

`align` attaches a transcript (`--text script.txt`) and stamps it with timestamps without recognition; `render` re-renders a saved `timeline.json` into another preset without loading any models. `transcript inspect|split|polish` summarizes, re-segments or beautifies a script before alignment; `status` reports model readiness and `probe` reports a file's duration and media kind; `--events=json` streams machine-readable progress. `--asr 0.6b|1.7b|fluid` selects the ASR engine (`--clean-mode` / `--no-native-timestamps` for Fluid), `--txt` also writes a text transcript, `--script original|simplified|traditional` switches the Chinese glyph set, `--hotword-group <name>` uses a saved hotword group and `--hotwords <list>` takes an inline list. See `--help` for all options.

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
- The macOS build is unsigned: the DMG includes 安装 OneAsr.command + 安装说明.txt; follow the notes — the Terminal method is listed first and works on every macOS version
- On Linux, extract the tar.gz into your home folder
- On Linux, run `bash install-desktop.sh` from the portable package on first use — it registers the app icon and launcher (Linux does not embed icons in ELF executables)

## Community

Announced and discussed at: [LINUX DO](https://linux.do/) · [52pojie](https://www.52pojie.cn/) · [Appinn forums](https://meta.appinn.net/)

## License

- This project's code: **MIT**
- Model weights and their terms follow [Qwen3-ASR](https://github.com/QwenLM/Qwen3-ASR), [Fluid Speech Pro](https://modelscope.cn/models/FluidVoice-Labs/fluid-speech-pro/files) (**CC BY 4.0**), and their hosts
- Fluid Speech Pro attribution (CC BY 4.0): *Fluid Speech Pro by FluidVoice. Built on NVIDIA Parakeet TDT 0.6B v3 and Moondream Parakeet Ultra.*
- Engines: [qwen3-asr-wgpu](https://github.com/eclipse005/qwen3-asr-wgpu) · [fluid-speech-pro-wgpu](https://github.com/eclipse005/fluid-speech-pro-wgpu) · [ctc-forced-aligner-wgpu](https://github.com/eclipse005/ctc-forced-aligner-wgpu) · [qwen3-aligner-wgpu](https://github.com/eclipse005/qwen3-aligner-wgpu)

## Star History

[![Star History Chart](https://api.star-history.com/svg?repos=eclipse005/OneAsr&type=Date)](https://star-history.com/#eclipse005/OneAsr&Date)

<p align="center">
  <sub>When reporting an issue, please include your OS version, GPU &amp; VRAM, the model used (0.6B / 1.7B / Fluid Pro) and the error message</sub>
</p>

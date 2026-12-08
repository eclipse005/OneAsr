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
- **Two aligners, your pick**: Qwen (default, word-level, 11 languages) or CTC (frame-synchronous, 1,600+ languages) — switchable on the Models screen
- **Model-aware languages**: Qwen3-ASR covers 30 languages (Chinese, Cantonese, English, Japanese, Korean, French, German, Spanish, Portuguese, Russian …) and identifies the language itself; the default Qwen aligner covers 11 of them, so pair it with CTC (or TXT-only output) to use all 30. **Fluid Speech Pro** covers 25 European languages. Menus only list what the active stack really supports, and Auto-detect is available
- **Three ASR families**: Qwen3-ASR (`0.6B` / `1.7B`), **Fluid Speech Pro** (25 European languages, built-in word timestamps, optional Clean speech mode) and SenseVoice (lightweight zh / en / ja / ko / yue)
- **Output options**: SRT / ASS / VTT / TXT in any combination, plus an optional JSON timeline; saved next to the video by default
- **Transcribe only**: tick TXT alone (no SRT / ASS / VTT) and the task stops at transcription — one sentence per line, cut on sentence punctuation; an aligner model is not needed at all
- **Chinese script choice**: original / Simplified / Traditional (Chinese & Cantonese only; timing is unaffected)
- **Hotwords (optional)**: put the names and terms the model keeps mishearing in a list and the transcription gets them right; Qwen3-ASR Chinese tasks (separate ~940 MB model download)
- **GPU acceleration**: NVIDIA / AMD / Intel / Apple Silicon; falls back to CPU automatically when no discrete GPU is present

## Models & selection

The installer ships **no** weights. Download them from the Models screen (or the first-run setup); the app pulls them from ModelScope and resumes interrupted downloads. Model names link to the **original open-source project** (Fluid Speech Pro has no repo, so it links to its model card).

**Recognition models**

| Model | Size | Languages | Accuracy | Speed | Best for |
|------|------|------|--------|------|----------|
| [Qwen3-ASR 0.6B](https://github.com/QwenLM/Qwen3-ASR) | 1.6 GB | Chinese, Cantonese, English, Japanese, Korean, French, German, Spanish, Portuguese, Russian + more (30) | Chinese ★★★★⯪ · English ★★★★ | ★★★★ | Everyday Chinese / Cantonese batches; fits 4 GB VRAM |
| [Qwen3-ASR 1.7B](https://github.com/QwenLM/Qwen3-ASR) | 4.1 GB | Same | Chinese ★★★★★ · English ★★★★⯪ | ★★★⯪ | Long Chinese audio, dialects, noisy rooms; 6 GB+ VRAM |
| [Fluid Speech Pro](https://huggingface.co/FluidVoice-Labs/fluid-speech-pro) | 2.6 GB | English, French, German, Spanish, Italian, Portuguese, Russian, Dutch + more (25 European) | English / European ★★★★★ | ★★★★★ | French, German, Spanish, Italian, Portuguese, Dutch…; fastest subtitles |
| [SenseVoiceSmall](https://github.com/FunAudioLLM/SenseVoice) | 940 MB | Chinese, Cantonese, English, Japanese, Korean (5) | Chinese ★★★★ · English ★★★ | ★★★★⯪ | Lightweight runs on CPU or small VRAM; rough pass for Qwen Chinese hotwords |

**Aligners**

| Model | Size | Languages | Timing accuracy | Speed | Best for |
|------|------|------|------------|------|----------|
| [Qwen3-ForcedAligner-Ultra](https://github.com/QwenLM/Qwen3-ASR) | 1.8 GB | Chinese, Cantonese, English, Japanese, Korean, French, German, Spanish, Portuguese, Russian, Italian (11) | ★★★★★ | ★★★★ | Regular SRT / ASS / VTT (default) |
| [omniASR-CTC-300M-v2](https://github.com/facebookresearch/omnilingual-asr) | 1.3 GB | 1,600+ (incl. Chinese, English …) | ★★★★ | ★★★★★ | Transcript matching (required); long scripts in one pass |

Stars (★★★★⯪ = 4.5, ⯪ is a half star) rank the models **inside this app**; every number behind them is public and checkable:

- **English accuracy**: Open ASR Leaderboard average WER, same benchmark for both — Fluid Speech Pro 6.06 (2nd among open models), Qwen3-ASR 1.7B 6.15; SenseVoice is clearly weaker (LibriSpeech-other 7.18 vs Whisper-Large-v3 3.50)
- **Chinese accuracy**: official WenetSpeech CER — Qwen3-ASR 0.6B 5.97 (net) / 1.7B 4.97, SenseVoice-Small 7.84; both Qwen sizes beat SenseVoice
- **Speed**: Fluid ≈3,700× real time on one GPU; Qwen3-ASR 0.6B 2,000× aggregate throughput at concurrency 128 (TTFT 92 ms); SenseVoice-Small 70 ms per 10 s of audio (RTF 0.007); omniASR-CTC RTF 0.001 ≈ 96×. This app runs one task at a time on wgpu, so absolute speed is lower; Qwen publishes only aggregate throughput, so single-stream is slower than the headline
- **Timing accuracy**: Qwen3-ForcedAligner averages 42.9 ms alignment shift (AAS) vs 129–161 ms for Monotonic-Aligner / NFA / WhisperX; Meta publishes no alignment metric for the CTC model, which is why transcript matching always uses it. Neither vendor publishes alignment speed, so those two stars follow the architecture (NAR per chunk vs a single frame-synchronous pass)

Common setups total about 3.5–6.0 GB (0.6B + aligner ≈ 3.4 GB, 1.7B + aligner ≈ 5.9 GB). Only the model download needs network; transcription itself runs offline. Licences are listed under [License](#license).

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
- Model licences are listed per model in [Models & selection](#models--selection): **Apache-2.0** for Qwen3-ASR / Qwen3-ForcedAligner / Omnilingual ASR, **CC BY 4.0** for Fluid Speech Pro, and the FunAudioLLM model licence for SenseVoice
- Fluid Speech Pro attribution (CC BY 4.0): *Fluid Speech Pro by FluidVoice. Built on NVIDIA Parakeet TDT 0.6B v3 and Moondream Parakeet Ultra.*
- Engines: [qwen3-asr-wgpu](https://github.com/eclipse005/qwen3-asr-wgpu) · [fluid-speech-pro-wgpu](https://github.com/eclipse005/fluid-speech-pro-wgpu) · [ctc-forced-aligner-wgpu](https://github.com/eclipse005/ctc-forced-aligner-wgpu) · [qwen3-aligner-wgpu](https://github.com/eclipse005/qwen3-aligner-wgpu)

## Star History

[![Star History Chart](https://api.star-history.com/svg?repos=eclipse005/OneAsr&type=Date)](https://star-history.com/#eclipse005/OneAsr&Date)

<p align="center">
  <sub>When reporting an issue, please include your OS version, GPU &amp; VRAM, the model used (0.6B / 1.7B / Fluid Pro) and the error message</sub>
</p>

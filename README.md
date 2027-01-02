<div align="center">

<h1>OneAsr</h1>

<p><strong>Local · Offline · Batch Audio/Video → SRT / ASS / VTT / LRC / TXT Subtitles</strong></p>
<p>Native Rust desktop app for Windows, Linux &amp; macOS · Powered by Cohere Transcribe 2.0, Qwen3-ASR &amp; Fluid Speech Pro · Nothing leaves your machine</p>

<p>
  <a href="https://github.com/eclipse005/OneAsr/stargazers"><img src="https://img.shields.io/github/stars/eclipse005/OneAsr?style=flat-square&logo=github&color=f59e0b" alt="GitHub stars" /></a>
  <a href="https://github.com/eclipse005/OneAsr/network/members"><img src="https://img.shields.io/github/forks/eclipse005/OneAsr?style=flat-square&logo=github" alt="GitHub forks" /></a>
  <a href="https://github.com/eclipse005/OneAsr/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/eclipse005/OneAsr/ci.yml?branch=master&style=flat-square&label=CI" alt="CI" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/eclipse005/OneAsr?style=flat-square&color=16a34a" alt="License" /></a>
</p>

<p>
  <a href="#download"><img src="https://img.shields.io/badge/Windows-x64-0078D6?style=flat-square&logo=windows&logoColor=white" alt="Windows x64" /></a>
  <a href="#download"><img src="https://img.shields.io/badge/macOS-Apple%20Silicon-111111?style=flat-square&logo=apple&logoColor=white" alt="macOS Apple Silicon" /></a>
  <a href="#download"><img src="https://img.shields.io/badge/Linux-x86__64-FCC624?style=flat-square&logo=linux&logoColor=111111" alt="Linux x86_64" /></a>
</p>

<p>
  <a href="https://oneasr.app"><strong>Website</strong></a> ·
  <a href="#download">Download</a> ·
  <a href="#quick-start">Quick Start</a> ·
  <a href="#screenshots">Screenshots</a> ·
  <a href="#models--selection">Models</a> ·
  <a href="#cli">CLI</a> ·
  <a href="https://github.com/eclipse005/OneAsr/releases">Releases</a>
</p>

<p><strong>English</strong> · <a href="README.zh-CN.md">简体中文</a></p>


</div>

## How It Works

Everything runs locally on your machine — no cloud uploads, no accounts.

| Mode | Input | Pipeline | Output |
| :--- | :--- | :--- | :--- |
| **Transcribe** | Audio / Video | VAD → ASR (`Cohere Transcribe 2.0` / `Qwen3-ASR` / `Fluid Speech Pro` / `SenseVoice`) → word-level alignment (built-in on Fluid and Cohere, or external aligner) → smart segmentation | `SRT` / `ASS` / `VTT` / `LRC` / `TXT` |
| **Script matching** | Audio / Video + verified `.txt` / `.srt` / `.vtt` / `.ass` | CTC forced alignment (recognition skipped) | `SRT` / `ASS` / `VTT` / `LRC` |

## Download

Current release: **[v2.5.0](https://github.com/eclipse005/OneAsr/releases/tag/v2.5.0)**

| Platform | Desktop App | Command Line |
| :--- | :--- | :--- |
| **Windows (x64)** | [Installer (`.exe`)](https://github.com/eclipse005/OneAsr/releases/download/v2.5.0/OneAsr_2.5.0_windows_setup.exe) · [Portable (`.zip`)](https://github.com/eclipse005/OneAsr/releases/download/v2.5.0/OneAsr_2.5.0_windows_portable.zip) | [CLI (`.zip`)](https://github.com/eclipse005/OneAsr/releases/download/v2.5.0/OneAsr_2.5.0_windows_cli.zip) |
| **Linux (x64)** | [Debian Package (`.deb`)](https://github.com/eclipse005/OneAsr/releases/download/v2.5.0/OneAsr_2.5.0_linux_x64.deb) · [Portable (`.tar.gz`)](https://github.com/eclipse005/OneAsr/releases/download/v2.5.0/OneAsr_2.5.0_linux_x64.tar.gz) | [CLI (`.tar.gz`)](https://github.com/eclipse005/OneAsr/releases/download/v2.5.0/OneAsr_2.5.0_linux_x64_cli.tar.gz) |
| **macOS (Apple Silicon)** | [Disk Image (`.dmg`)](https://github.com/eclipse005/OneAsr/releases/download/v2.5.0/OneAsr_2.5.0_macos.dmg) | [CLI (`.tar.gz`)](https://github.com/eclipse005/OneAsr/releases/download/v2.5.0/OneAsr_2.5.0_macos_cli.tar.gz) |

> [!NOTE]
> The desktop app and CLI are **separate downloads**. Installers and portable packages contain only the GUI; download the CLI archive separately if you need command-line automation.

## Quick Start

1. **Launch** `oneasr.exe` (Windows) or `oneasr` (Linux / macOS).
2. **Download models** from the **Models** screen (or first-run setup): pick an **ASR** model — **`Cohere Transcribe 2.0 Nano` is the default** (built-in word timestamps, no external aligner needed), or `Cohere Transcribe 2.0` (`2B` Standard/Quantized), `Qwen3-ASR 0.6B` for CJK/general, or `Fluid Speech Pro` for 25 European languages — and an **aligner** when needed (skipped for TXT-only runs or Fluid / Cohere native timestamps).
3. **Transcribe**: choose the source language, drop in your audio/video files, and click **Start**.
4. **Collect subtitles**: grab the generated `.srt` next to your media file (or in your configured output folder).
5. **Match an existing script** *(optional)*: on the **Script matching** page, add your media together with a verified `.txt` / `.srt` / `.vtt` / `.ass` and click **Start** — OneAsr skips recognition and times each line. Enable SRT, ASS, VTT or LRC in Settings first.

## Screenshots

Four main views at default window size:

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/images/en/queue.png" alt="Queue view" /><br />
      <sub><b>Queue</b> — Batch files, live status, and active task panel</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/images/en/models.png" alt="Models view" /><br />
      <sub><b>Models</b> — One-click downloads with resume and engine status</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/images/en/subtitles.png" alt="Subtitles view" /><br />
      <sub><b>Subtitles</b> — Line-by-line review, matching, and export</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/images/en/settings.png" alt="Settings view" /><br />
      <sub><b>Settings</b> — General, output formats, inference, and system</sub>
    </td>
  </tr>
</table>

## Features

**Native & Offline**
- **Single Rust binary**: no Electron, no bundled browser — tiny footprint and sub-second startup.
- **Eight views, one window**: Transcription, Script matching, Subtitle editing, Hotwords, Statistics, History, Models, and Preferences on a clean sidebar (collapsible), with live engine readiness in the status bar.
- **100% local execution**: transcription and alignment run on-device; works fully offline after downloading weights.
- **Cross-platform GPU acceleration**: supports NVIDIA, AMD, Intel, and Apple Silicon via `wgpu`, with automatic CPU fallback.

**Models & Languages**
- **Four ASR families**: `Cohere Transcribe 2.0` (recommended — `2B` Standard/Quantized plus a smaller `Nano`, the default choice, 14 languages, built-in word timestamps), `Qwen3-ASR` (`0.6B` / `1.7B`, 30 languages), `Fluid Speech Pro` (25 European languages, built-in word timestamps & optional Clean mode), and `SenseVoiceSmall` (lightweight 5-language CJK/EN).
- **Two local aligners**: `Qwen3-ForcedAligner-Ultra` (default, 11 languages) and `omniASR-CTC-300M-v2` (frame-synchronous, 1,600+ languages).
- **Model-aware language menus**: dynamically lists only languages supported by your active model stack, plus Auto-detect.
- **Chinese script conversion & hotwords**: output original, Simplified, or Traditional Chinese without affecting timing; optional hotword lists for Qwen3-ASR Chinese tasks (separate ~937 MB helper model).

**Subtitles & Workflow**
- **Word-level timing & smart segmentation**: accurate word timestamps instead of coarse segment estimates.
- **Subtitle editor**: view the video with synced word-level highlighting and an audio waveform timeline, drag/trim cues, edit text and global style (five SIL OFL font families downloaded on demand from the font picker, 12 presets that adapt to the video aspect ratio, and custom presets), preview and burn subtitles into video.
- **Review and shortcuts**: select multiple cues across the list and timeline, play the selection, and drag the divider to resize the waveform. Press F1 to explore gestures or customize shortcuts.
- **Script matching**: attach a verified script to skip ASR and stamp real timestamps directly onto your text (CTC aligner is required).
- **Flexible exports**: any combination of `SRT`, `ASS` (with character/word-level karaoke highlighting), `VTT`, `LRC` (standard `[mm:ss.xx]` lyrics with `[by:OneAsr]` and `[length:mm:ss]` when duration is known), `TXT`, and optional `JSON` timelines. `TXT` carries the same text as the subtitles, one sentence per line (transcription tasks); with transcript matching it is your manuscript, verbatim.
- **Transcribe-only mode**: selecting `TXT` alone skips alignment completely — no aligner download required.
- **Optional VAD refinement**: keeps long pauses out of the ASR/aligner window, drops words hallucinated in silence, and starts a new cue at long gaps. Off by default, toggle it in Settings or `--vad-refine`.

## Models & Selection

No weights are bundled with the installer. Download them on demand from the **Models** screen (fetched from ModelScope with resume support).

**Recognition Models**

| Model | Size | Languages | Accuracy (out of 5) | Speed (out of 5) | Best For |
| :--- | :--- | :--- | :--- | :--- | :--- |
| [Cohere Transcribe 2.0 Nano](https://modelscope.cn/models/CohereLabs/cohere-transcribe-2.0-nano) **★ default** | 915 MB (Standard) · 555 MB (Quantized) | 14 (ZH, EN, JA, KO, AR, DE, EL, ES, FR, IT, NL, PL, PT, VI) | EN `4.5` · ZH `4.0` | `4.5` | The smaller Cohere build — lower VRAM and faster, slightly less accurate; built-in word timestamps; optional quantized build uses less VRAM |
| **[Cohere Transcribe 2.0](https://modelscope.cn/models/CohereLabs/cohere-transcribe-2.0)** ★ recommended | 4.3 GB (Standard) · 2.5 GB (Quantized) | 14 (ZH, EN, JA, KO, AR, DE, EL, ES, FR, IT, NL, PL, PT, VI) | EN `5.0` · ZH `5.0` | `4.0` | Highest accuracy — 180 s segments; built-in word timestamps; optional quantized build uses less VRAM |
| [Fluid Speech Pro](https://modelscope.cn/models/FluidVoice-Labs/fluid-speech-pro) | 2.6 GB | 25 European (EN, FR, DE, ES, IT, PT, RU, NL…) | EN / EU `4.5` | `4.5` | European languages; fastest end-to-end subtitles |
| [Qwen3-ASR 0.6B](https://github.com/QwenLM/Qwen3-ASR) | 1.6 GB | 30 (ZH, YUE, EN, JA, KO, FR, DE, ES, PT, RU…) | EN `4.0` · ZH `4.5` | `3.5` | Cantonese (Cohere has none) and lighter batches; 4 GB+ VRAM |
| [Qwen3-ASR 1.7B](https://github.com/QwenLM/Qwen3-ASR) | 4.1 GB | 30 (same as above) | EN `4.5` · ZH `5.0` | `3.0` | Long Chinese audio, dialects, noisy rooms; 6 GB+ VRAM |
| [SenseVoiceSmall](https://github.com/FunAudioLLM/SenseVoice) | 937 MB | 5 (ZH, YUE, EN, JA, KO) | EN `3.0` · ZH `4.0` | `5.0` | Lightweight CPU / low-VRAM runs; Qwen hotword pass |

**Aligners**

| Model | Size | Languages | Timing Precision (out of 5) | Speed (out of 5) | Best For |
| :--- | :--- | :--- | :--- | :--- | :--- |
| [Qwen3-ForcedAligner-Ultra](https://github.com/QwenLM/Qwen3-ASR) *(0.6B)* | 1.8 GB | 11 (ZH, YUE, EN, JA, KO, FR, DE, ES, PT, RU, IT) | `5.0` | `4.5` | Standard SRT / ASS / VTT alignment (default) |
| [omniASR-CTC-300M-v2](https://github.com/facebookresearch/omnilingual-asr) | 1.3 GB | 1,600+ (ZH, EN…) | `4.5` | `5.0` | Script matching (required); long scripts in one pass |

> [!TIP]
> Ratings are on a 5-point scale against public benchmarks ([Open ASR Leaderboard](https://huggingface.co/spaces/hf-audio/open_asr_leaderboard), WenetSpeech, and vendor alignment metrics) and single-stream desktop speed. `5.0` accuracy is the strongest rating inside OneAsr: Cohere Transcribe 2.0 (Standard) on both Chinese and English, and Qwen3-ASR 1.7B on Chinese. Typical setups use **2.7–6.1 GB** of disk space.

## CLI

Download `oneasr-cli` separately — the archive is standalone and already includes `bin/ffmpeg`, so no GUI install is required. Run `oneasr-cli download --model 0.6b` to fetch a model first (or point `--app-root` at an existing install to reuse its models), then:

```powershell
oneasr-cli.exe transcribe --input "video.mp4" --language zh --backend auto --output "out.srt"
```

| Command / Flag | Description |
| :--- | :--- |
| `transcribe` | Run ASR + alignment (`--asr 0.6b\|1.7b\|0.6b-int8\|1.7b-int8\|fluid\|cohere\|cohere-int8\|cohere-nano\|cohere-nano-int8\|sensevoice`, `--txt`, `--vtt`, `--ass`, `--lrc`, `--output-json`, `--timeline`, `--clean-mode`, `--no-native-timestamps`) |
| `align --audio <media> --text <transcript>` | Align an existing `.txt` / `.srt` / `.vtt` / `.ass` directly without running ASR (uses the CTC aligner) |
| `render --timeline <file.timeline.json>` | Re-render a saved timeline into another preset without loading models |
| `transcript inspect\|split\|polish` | Inspect, re-segment, or clean up a transcript before alignment |
| `status` / `probe` | Check model readiness / inspect media duration and kind |
| `--script` / `--hotwords` / `--events=json` | Set Chinese script (`original\|simplified\|traditional`), pass `--hotword-group` or `--hotwords`, or stream JSON progress |

Run `oneasr-cli --help` for the complete reference.

## Requirements

- **OS**: Windows 10/11 (x64), Linux (x64), macOS (Apple Silicon)
- **GPU**: 4 GB+ VRAM recommended for `0.6B`, 6 GB+ for `1.7B` and `Cohere Transcribe 2.0` (`2B`); CPU fallback works automatically
- **Network**: Required to download models and on-demand subtitle fonts; using system-installed subtitle fonts works offline
- **FFmpeg**: A single prebuilt GPL `ffmpeg` is bundled in all releases. Building from source? Either place `ffmpeg` from [ffmpeg 7.1.2-r2-gpl](https://github.com/eclipse005/oneasr-ffmpeg/releases/tag/7.1.2-r2-gpl) into `bin/`, or use a system-wide `ffmpeg` on `PATH` (`bin/` takes priority).

## Tips

> [!TIP]
> - **macOS unsigned DMG**: Open the included `Install.command` / `安装说明.txt` inside the DMG — the Terminal command listed first works on all macOS versions (right-click Open is a fallback for macOS 14 and older).
> - **Linux portable package**: Extract the `.tar.gz` into your home directory and run `bash install-desktop.sh` once to register the app icon and desktop launcher.

## Community

Discussion & feedback: [LINUX DO](https://linux.do/) · [52pojie](https://www.52pojie.cn/) · [Appinn Forums](https://meta.appinn.net/)

## License

- **OneAsr source code**: [MIT](LICENSE); bundled `ffmpeg` is GPL-licensed (text and source note in `licenses/`).
- **Subtitle fonts**: Five font families licensed under **SIL OFL 1.1**, downloaded on demand; license and attribution texts are saved to `licenses/`.
- **Model weights**: **Apache-2.0** for Qwen3-ASR / Qwen3-ForcedAligner / Omnilingual ASR / Cohere Transcribe 2.0; **CC BY 4.0** for Fluid Speech Pro; FunAudioLLM Model License for SenseVoice.
- **Fluid Speech Pro attribution (CC BY 4.0)**: *Fluid Speech Pro by FluidVoice. Built on NVIDIA Parakeet TDT 0.6B v3 and Moondream Parakeet Ultra.*
- **Inference engines**: [qwen3-asr-wgpu](https://github.com/eclipse005/qwen3-asr-wgpu) · [fluid-speech-pro-wgpu](https://github.com/eclipse005/fluid-speech-pro-wgpu) · [cohere-transcribe-wgpu](https://github.com/eclipse005/cohere-transcribe-wgpu) · [ctc-forced-aligner-wgpu](https://github.com/eclipse005/ctc-forced-aligner-wgpu) · [qwen3-aligner-wgpu](https://github.com/eclipse005/qwen3-aligner-wgpu)

## Star History

[![Star History Chart](https://api.star-history.com/svg?repos=eclipse005/OneAsr&type=Date)](https://star-history.com/#eclipse005/OneAsr&Date)

<p align="center">
  <sub>When reporting an issue, please include your OS version, GPU &amp; VRAM, model used (0.6B / 1.7B / Fluid Pro / Cohere), and the error message.</sub>
</p>

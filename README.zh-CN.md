<div align="center">

<h1>OneAsr</h1>

<p><strong>本地 · 离线 · 批量音视频 → SRT / ASS / VTT / LRC / TXT 字幕</strong></p>
<p>Windows / Linux / macOS 原生 Rust 桌面应用 · 基于 Cohere Transcribe 2.0、Qwen3-ASR 与 Fluid Speech Pro · 数据全程不上传云端</p>

<p>
  <a href="https://github.com/eclipse005/OneAsr/stargazers"><img src="https://img.shields.io/github/stars/eclipse005/OneAsr?style=flat-square&logo=github&color=f59e0b" alt="GitHub stars" /></a>
  <a href="https://github.com/eclipse005/OneAsr/network/members"><img src="https://img.shields.io/github/forks/eclipse005/OneAsr?style=flat-square&logo=github" alt="GitHub forks" /></a>
  <a href="https://github.com/eclipse005/OneAsr/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/eclipse005/OneAsr/ci.yml?branch=master&style=flat-square&label=CI" alt="CI" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/eclipse005/OneAsr?style=flat-square&color=16a34a" alt="License" /></a>
</p>

<p>
  <a href="#下载安装"><img src="https://img.shields.io/badge/Windows-x64-0078D6?style=flat-square&logo=windows&logoColor=white" alt="Windows x64" /></a>
  <a href="#下载安装"><img src="https://img.shields.io/badge/macOS-Apple%20Silicon-111111?style=flat-square&logo=apple&logoColor=white" alt="macOS Apple Silicon" /></a>
  <a href="#下载安装"><img src="https://img.shields.io/badge/Linux-x86__64-FCC624?style=flat-square&logo=linux&logoColor=111111" alt="Linux x86_64" /></a>
</p>

<p>
  <a href="https://oneasr.app"><strong>官网</strong></a> ·
  <a href="#下载安装">下载安装</a> ·
  <a href="#快速上手">快速上手</a> ·
  <a href="#界面预览">界面预览</a> ·
  <a href="#模型与选型">模型选型</a> ·
  <a href="#cli-命令行">CLI 命令行</a> ·
  <a href="https://github.com/eclipse005/OneAsr/releases">Releases</a>
</p>

<p><a href="README.md">English</a> · <strong>简体中文</strong></p>


</div>

## 工作原理

全程在本地运行——不上传音视频、不需要账号。

| 模式 | 输入 | 处理管线 | 输出 |
| :--- | :--- | :--- | :--- |
| **自动转写** | 音视频文件 | VAD 分段 → ASR 转写（`Cohere Transcribe 2.0` / `Qwen3-ASR` / `Fluid Speech Pro` / `SenseVoice`）→ 词级时间轴（Fluid 与 Cohere 自带，或外挂时间轴模型）→ 智能断句 | `SRT` / `ASS` / `VTT` / `LRC` / `TXT` |
| **文稿匹配** | 音视频 + 校对好的 `.txt` / `.srt` / `.vtt` / `.ass` | CTC 强制打轴（跳过语音识别） | `SRT` / `ASS` / `VTT` / `LRC` |

## 下载安装

当前版本：**[v2.5.0](https://github.com/eclipse005/OneAsr/releases/tag/v2.5.0)**

| 平台 | 桌面端 | 命令行（CLI） |
| :--- | :--- | :--- |
| **Windows (x64)** | [安装包 (`.exe`)](https://github.com/eclipse005/OneAsr/releases/download/v2.5.0/OneAsr_2.5.0_windows_setup.exe) · [便携包 (`.zip`)](https://github.com/eclipse005/OneAsr/releases/download/v2.5.0/OneAsr_2.5.0_windows_portable.zip) | [CLI 压缩包 (`.zip`)](https://github.com/eclipse005/OneAsr/releases/download/v2.5.0/OneAsr_2.5.0_windows_cli.zip) |
| **Linux (x64)** | [安装包 (`.deb`)](https://github.com/eclipse005/OneAsr/releases/download/v2.5.0/OneAsr_2.5.0_linux_x64.deb) · [便携包 (`.tar.gz`)](https://github.com/eclipse005/OneAsr/releases/download/v2.5.0/OneAsr_2.5.0_linux_x64.tar.gz) | [CLI 压缩包 (`.tar.gz`)](https://github.com/eclipse005/OneAsr/releases/download/v2.5.0/OneAsr_2.5.0_linux_x64_cli.tar.gz) |
| **macOS (Apple Silicon)** | [磁盘映像 (`.dmg`)](https://github.com/eclipse005/OneAsr/releases/download/v2.5.0/OneAsr_2.5.0_macos.dmg) | [CLI 压缩包 (`.tar.gz`)](https://github.com/eclipse005/OneAsr/releases/download/v2.5.0/OneAsr_2.5.0_macos_cli.tar.gz) |

> [!NOTE]
> 桌面程序与命令行已**分开打包**：安装包和便携包仅包含 GUI；需要脚本批处理时请单独下载对应平台的 CLI 压缩包。

## 快速上手

1. **启动程序**：运行 `oneasr.exe`（Windows）或 `oneasr`（Linux / macOS）。
2. **下载模型**：在**模型**页（或首启引导）下载 **ASR 模型**（**默认 `Cohere Transcribe 2.0 Nano`**，自带词级时间轴，无需外挂时间轴模型；也可选 `Cohere Transcribe 2.0` 标准版/量化版、中文与综合场景的 `Qwen3-ASR 0.6B`，或欧洲语的 `Fluid Speech Pro`），按需下载**时间轴模型**（纯 TXT 输出或 Fluid / Cohere 开启自带时间轴时无需下载）。
3. **开始转写**：选好源语言 → 拖入音视频文件 → 点击**开始**。
4. **获取字幕**：在输出目录直接获取同名 `.srt` 字幕。
5. **已有文稿直接打轴** *(可选)*：在**文稿匹配**页添加媒体和校对好的 `.txt` / `.srt` / `.vtt` / `.ass` 再点开始——跳过识别，直接为文稿打轴。请先在设置中勾选 SRT、ASS、VTT 或 LRC。

## 界面预览

四个主要界面（默认窗口尺寸）：

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/images/zh/queue.png" alt="队列界面" /><br />
      <sub><b>队列</b> — 批量任务列表、状态进度与当前任务面板</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/images/zh/models.png" alt="模型界面" /><br />
      <sub><b>模型</b> — 识别与时间轴模型卡片，支持一键下载与断点续传</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/images/zh/subtitles.png" alt="字幕界面" /><br />
      <sub><b>字幕</b> — 逐行匹配预览、校对与多格式导出</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/images/zh/settings.png" alt="设置界面" /><br />
      <sub><b>设置</b> — 通用、输出格式、推理后端与系统选项</sub>
    </td>
  </tr>
</table>

## 功能亮点

**轻量原生 · 完全离线**
- **单文件 Rust 原生应用**：无 Electron、无内嵌浏览器，体积极小，启动不到一秒。
- **八个界面一个窗口**：语音转录、文稿匹配、字幕编辑、热词管理、数据统计、历史记录、模型管理、偏好设置从可收起的左侧窄栏直达，底部状态栏实时显示引擎就绪状态。
- **全程本地运行**：转写与打轴均在本机完成，下载模型后可完全断网使用。
- **跨平台 GPU 加速**：基于 `wgpu` 支持 NVIDIA / AMD / Intel / Apple Silicon，无独显时自动回退至 CPU。

**多模型 · 灵活语言**
- **四大转写模型家族**：`Cohere Transcribe 2.0`（**推荐**——`2B` 标准版/量化版与更小的 `Nano`，默认选用 `Nano`，14 语，自带词级时间轴）、`Qwen3-ASR`（`0.6B` / `1.7B`，30 语）、`Fluid Speech Pro`（25 种欧洲语言，自带词级时间轴与精简口语 Clean 模式）、`SenseVoiceSmall`（中粤英日韩轻量模型）。
- **双本地时间轴模型**：`Qwen3-ForcedAligner-Ultra`（默认，11 语）与 `omniASR-CTC-300M-v2`（帧同步，1600+ 语），随时在模型页切换。
- **动态语言筛选**：菜单只展示当前模型组合实际支持的语种，并支持自动检测。
- **简繁转换与热词**：支持原文 / 简体 / 繁体输出（仅中粤语，不影响时间轴）；支持为 Qwen3-ASR 中文任务配置热词词表（需另下约 937 MB 辅助模型）。

**专业字幕 · 高效工作流**
- **词级时间轴 + 智能断句**：精准到字/词的时间对齐，而非整段估算。
- **独立字幕编辑器**：视频同步逐字高亮与音频波形时间轴，支持拖动/修边字幕块、文字与全局样式编辑（5 个 SIL OFL 字体家族，在字体下拉中按需下载，提供纪录片、短视频等 12 套随画幅自动适配的场景预设，支持自定义预设）、实时预览与硬字幕压制。
- **字幕校对与快捷键**：在列表和时间轴同步多选、连续试听选段，拖动分隔线调整波形高度。按 F1 查看手势或自定义快捷键。
- **文稿匹配**：挂入校对好的文稿跳过识别，保留原文措辞并生成真实时间轴。
- **多格式与卡拉 OK 输出**：自由组合 `SRT` / `ASS`（支持中日韩逐字、西文逐词高亮）/ `VTT` / `LRC`（标准 `[mm:ss.xx]` 歌词，含 `[by:OneAsr]` 与已知时长 `[length:mm:ss]`）/ `TXT` 与可选 `JSON` 时间轴。`TXT` 与字幕是同一份文本，一句一行（转写任务）；文稿匹配时就是你给的原稿，一字不改。
- **纯转录模式**：仅勾选 `TXT` 时任务只执行到转写为止，按句末标点断行，完全无需下载时间轴模型。
- **VAD 精修（可选，默认关）**：把长静音挡在识别/打轴窗口外，丢弃静音段的误识别词，并在长停顿处强制断句。在设置页或 `--vad-refine` 开启。

## 模型与选型

安装包**不含**模型权重。首次使用时在「模型」页（或首启向导）从 ModelScope 下载，支持断点续传。

**转写模型**

| 模型 | 大小 | 支持语言 | 准确度（满分 5） | 速度（满分 5） | 推荐场景 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| [Cohere Transcribe 2.0 Nano](https://modelscope.cn/models/CohereLabs/cohere-transcribe-2.0-nano) **★ 默认** | 915 MB（标准版）· 555 MB（量化版） | 14 种（中、英、日、韩、阿拉伯、德、希腊、意、西、法、荷、葡、波、越） | 英文 `4.5` · 中文 `4.0` | `4.5` | 更小的 Cohere 规格：显存占用更低、速度更快，精度略低；自带词级时间轴；可切量化版更省显存 |
| **[Cohere Transcribe 2.0](https://modelscope.cn/models/CohereLabs/cohere-transcribe-2.0)** ★ 推荐 | 4.3 GB（标准版）· 2.5 GB（量化版） | 14 种（中、英、日、韩、阿拉伯、德、希腊、意、西、法、荷、葡、波、越） | 英文 `5.0` · 中文 `5.0` | `4.0` | 精度最高——180 秒分段；自带词级时间轴；可切量化版更省显存 |
| [Fluid Speech Pro](https://modelscope.cn/models/FluidVoice-Labs/fluid-speech-pro) | 2.6 GB | 25 种欧洲语言（英、法、德、西、意、葡、俄、荷等） | 英 / 欧语 `4.5` | `4.5` | 欧洲语言；最快出字幕 |
| [Qwen3-ASR 0.6B](https://github.com/QwenLM/Qwen3-ASR) | 1.6 GB | 30 种（中、粤、英、日、韩、法、德、西、葡、俄等） | 英文 `4.0` · 中文 `4.5` | `3.5` | 粤语（Cohere 不支持）与轻量批量；4 GB+ 显存 |
| [Qwen3-ASR 1.7B](https://github.com/QwenLM/Qwen3-ASR) | 4.1 GB | 30 种（同上） | 英文 `4.5` · 中文 `5.0` | `3.0` | 中文长音频、方言、嘈杂环境；6 GB+ 显存 |
| [SenseVoiceSmall](https://github.com/FunAudioLLM/SenseVoice) | 937 MB | 5 种（中、粤、英、日、韩） | 英文 `3.0` · 中文 `4.0` | `5.0` | 轻量 CPU / 小显存运行；Qwen 中文热词粗转 |

**时间轴模型**

| 模型 | 大小 | 支持语言 | 对齐精度（满分 5） | 速度（满分 5） | 推荐场景 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| [Qwen3-ForcedAligner-Ultra](https://github.com/QwenLM/Qwen3-ASR) *(0.6B)* | 1.8 GB | 11 种（中、粤、英、日、韩、法、德、西、葡、俄、意） | `5.0` | `4.5` | 常规 SRT / ASS / VTT 打轴（默认） |
| [omniASR-CTC-300M-v2](https://github.com/facebookresearch/omnilingual-asr) | 1.3 GB | 1,600+ 种（中、英等） | `4.5` | `5.0` | 文稿匹配（必装）；超长文稿一次打轴 |

> [!TIP]
> 评分基于公开基准（[Open ASR Leaderboard](https://huggingface.co/spaces/hf-audio/open_asr_leaderboard)、WenetSpeech 与官方对齐指标）及本机单任务体感。准确度 `5.0` 是软件内的最高档：Cohere Transcribe 2.0（标准版）的中文与英文，以及 Qwen3-ASR 1.7B 的中文。常用组合占磁盘约 **2.7–6.1 GB**。

## CLI 命令行

单独下载 `oneasr-cli`（压缩包自带 `bin/ffmpeg`，无需先装 GUI）。先执行 `oneasr-cli download --model 0.6b` 下载模型（或用 `--app-root` 指向已有安装目录复用其模型），即可调用：

```powershell
oneasr-cli.exe transcribe --input "video.mp4" --language zh --backend auto --output "out.srt"
```

| 子命令 / 常用参数 | 说明 |
| :--- | :--- |
| `transcribe` | 执行转写与打轴（支持 `--asr 0.6b\|1.7b\|0.6b-int8\|1.7b-int8\|fluid\|cohere\|cohere-int8\|cohere-nano\|cohere-nano-int8\|sensevoice`、`--txt`、`--vtt`、`--ass`、`--lrc`、`--output-json`、`--timeline`、`--clean-mode`、`--no-native-timestamps`） |
| `align --audio <媒体> --text <文稿>` | 挂入已有 `.txt` / `.srt` / `.vtt` / `.ass` 直接打轴，跳过语音识别（固定使用 CTC 时间轴模型） |
| `render --timeline <timeline.json>` | 基于已保存的时间轴免加载模型重新渲染其他字幕预设 |
| `transcript inspect\|split\|polish` | 打轴前查看文稿统计、智能断句或文本美化 |
| `status` / `probe` | 查看模型就绪状态 / 探测音视频时长与媒体类型 |
| `--script` / `--hotwords` / `--events=json` | 切换简繁（`original\|simplified\|traditional`）、指定 `--hotword-group` 或 `--hotwords`、输出逐行 JSON 进度 |

完整参数请执行 `oneasr-cli --help` 查看。

## 配置要求

- **操作系统**：Windows 10 / 11 (x64)、Linux (x64)、macOS (Apple Silicon)
- **显卡显存**：`0.6B` 推荐 4 GB+ 显存，`1.7B` 与 `Cohere Transcribe 2.0`（`2B`）建议 6 GB+；无独显自动回退 CPU（较慢但可用）
- **网络**：下载模型与按需下载字幕字体时需要联网；使用系统已安装的字体可完全离线
- **FFmpeg**：所有发布包均内置单个预编译 GPL 版 `ffmpeg`。从源码编译时，可将 [ffmpeg 7.1.2-r2-gpl](https://github.com/eclipse005/oneasr-ffmpeg/releases/tag/7.1.2-r2-gpl) 对应平台的二进制放入 `bin/`，或直接使用系统 `PATH` 中的 `ffmpeg`（优先读取 `bin/`）。

## 使用提示

> [!TIP]
> - **macOS 未签名说明**：DMG 内附 `Install.command` 与 `安装说明.txt`，按文档首条终端命令操作一次即可，兼容各版本 macOS（macOS 14 及更早可右键打开作兜底）。
> - **Linux 便携包**：建议解压至用户目录，首次使用运行 `bash install-desktop.sh` 注册应用图标与桌面启动器。

## 社区与交流

首发与交流：[LINUX DO](https://linux.do/) · [吾爱破解](https://www.52pojie.cn/) · [小众软件论坛](https://meta.appinn.net/)

## 许可

- **本项目代码**：[MIT](LICENSE)；随包 `ffmpeg` 为 GPL 许可（许可文本与来源说明见 `licenses/`）。
- **字幕字体**：5 个字体家族均为 **SIL OFL 1.1** 许可，按需下载；许可与署名文本随下载存入 `licenses/`。
- **模型权重许可**：Qwen3-ASR / Qwen3-ForcedAligner / Omnilingual ASR / Cohere Transcribe 2.0 为 **Apache-2.0**；Fluid Speech Pro 为 **CC BY 4.0**；SenseVoice 遵循 FunAudioLLM 模型许可。
- **Fluid Speech Pro 署名（CC BY 4.0）**：*Fluid Speech Pro by FluidVoice. Built on NVIDIA Parakeet TDT 0.6B v3 and Moondream Parakeet Ultra.*
- **推理引擎**：[qwen3-asr-wgpu](https://github.com/eclipse005/qwen3-asr-wgpu) · [fluid-speech-pro-wgpu](https://github.com/eclipse005/fluid-speech-pro-wgpu) · [cohere-transcribe-wgpu](https://github.com/eclipse005/cohere-transcribe-wgpu) · [ctc-forced-aligner-wgpu](https://github.com/eclipse005/ctc-forced-aligner-wgpu) · [qwen3-aligner-wgpu](https://github.com/eclipse005/qwen3-aligner-wgpu)

## 星标历史

[![Star History Chart](https://api.star-history.com/svg?repos=eclipse005/OneAsr&type=Date)](https://star-history.com/#eclipse005/OneAsr&Date)

<p align="center">
  <sub>问题反馈请附系统版本、显卡与显存、所用模型（0.6B / 1.7B / Fluid Pro / Cohere）以及完整报错信息。</sub>
</p>

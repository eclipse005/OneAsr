<div align="center">
  <h1>OneAsr</h1>
  <p>本地 · 离线 · 批量音视频 → SRT / ASS / TXT 字幕</p>
  <p>Windows / Linux / macOS · 基于 Qwen3-ASR 与 Fluid Speech Pro · 不上传云端</p>

  [![GitHub stars](https://img.shields.io/github/stars/eclipse005/OneAsr?style=flat-square&logo=github&color=f59e0b)](https://github.com/eclipse005/OneAsr/stargazers) [![GitHub forks](https://img.shields.io/github/forks/eclipse005/OneAsr?style=flat-square&logo=github)](https://github.com/eclipse005/OneAsr/network/members) [![CI](https://img.shields.io/github/actions/workflow/status/eclipse005/OneAsr/ci.yml?branch=master&style=flat-square&label=ci)](https://github.com/eclipse005/OneAsr/actions/workflows/ci.yml) [![License](https://img.shields.io/github/license/eclipse005/OneAsr?style=flat-square&color=16a34a)](LICENSE)

  [![Windows](https://img.shields.io/badge/Windows-x64-0078D6?style=flat-square&logo=data%3Aimage%2Fsvg%2Bxml%3Bbase64%2CPHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCIgZmlsbD0iI2ZmZiI%2BPHBhdGggZD0iTTAsMEgxMS4zNzdWMTEuMzcySDBaTTEyLjYyMywwSDI0VjExLjM3MkgxMi42MjNaTTAsMTIuNjIzSDExLjM3N1YyNEgwWm0xMi42MjMsMEgyNFYyNEgxMi42MjMiLz48L3N2Zz4%3D)](#下载安装) [![macOS](https://img.shields.io/badge/macOS-Apple%20Silicon-111111?style=flat-square&logo=apple&logoColor=white)](#下载安装) [![Linux](https://img.shields.io/badge/Linux-x86__64-FCC624?style=flat-square&logo=linux&logoColor=111111)](#下载安装)

  [下载安装](#下载安装) · [快速上手](#快速上手) · [界面预览](#界面预览) · [CLI 命令行](#cli-命令行) · [Release](https://github.com/eclipse005/OneAsr/releases)

  [English](README.md) · **简体中文**
</div>

## 工作原理

全程在本机跑——不上传、不需要账号。

| 模式 | 输入 | 管线 | 输出 |
|---|---|---|---|
| **转写** | 音视频 | VAD 分段 → Qwen3-ASR / Fluid Speech Pro 转写 → 词级时间轴（Fluid 自带或外挂时间轴模型）→ 智能断句 | SRT / ASS / TXT |
| **文稿匹配** | 音视频 + 校对好的 .txt / .srt | CTC 打轴（跳过识别） | SRT / ASS |

## 下载安装

当前版本 **[v2.0.0](https://github.com/eclipse005/OneAsr/releases/tag/v2.0.0)**（点文件名即下载）：

| 平台 | 下载 |
|------|------|
| Windows | [安装包](https://github.com/eclipse005/OneAsr/releases/download/v2.0.0/OneAsr_2.0.0_windows_setup.exe) · [便携包](https://github.com/eclipse005/OneAsr/releases/download/v2.0.0/OneAsr_2.0.0_windows_portable.zip) · [命令行](https://github.com/eclipse005/OneAsr/releases/download/v2.0.0/OneAsr_2.0.0_windows_cli.zip) |
| Linux x64 | [安装包](https://github.com/eclipse005/OneAsr/releases/download/v2.0.0/OneAsr_2.0.0_linux_x64.deb) · [便携包](https://github.com/eclipse005/OneAsr/releases/download/v2.0.0/OneAsr_2.0.0_linux_x64.tar.gz) · [命令行](https://github.com/eclipse005/OneAsr/releases/download/v2.0.0/OneAsr_2.0.0_linux_x64_cli.tar.gz) |
| macOS（M 芯片） | [磁盘映像](https://github.com/eclipse005/OneAsr/releases/download/v2.0.0/OneAsr_2.0.0_macos.dmg) · [命令行](https://github.com/eclipse005/OneAsr/releases/download/v2.0.0/OneAsr_2.0.0_macos_cli.tar.gz) |

桌面程序与命令行现在**分开下载**：安装包和便携包只含 GUI；需要命令行时请单独下载对应平台的 CLI 资产。

## 快速上手

1. 运行主程序（Windows `oneasr.exe`，Linux / macOS `oneasr`）
2. **模型**页（或首启引导）→ 下载 **ASR** 模型（中文与综合场景推荐 Qwen3-ASR 0.6B，欧洲语言推荐 **Fluid Speech Pro**，自带词级时间轴）+ 按需下载**时间轴模型**（纯 TXT 或 Fluid 开启自带时间轴时不需要）
3. 选好源语言 → 添加音视频 → 开始
4. 输出目录拿同名 `.srt`
5. 已有校对好的文稿？添加文件时把它和视频一起选中再点开始——跳过识别直接打轴（输出 `视频名.aligned.srt`；先在设置里勾选 SRT 或 ASS）

## 界面预览

八个屏里的六个（默认窗口尺寸）：

| 队列 | 字幕 |
|---|---|
| <img src="docs/images/zh/queue.png" width="420" alt="队列：五个文件带状态、语言与操作，右侧是当前任务面板" /> | <img src="docs/images/zh/subtitles.png" width="420" alt="字幕：同名文稿逐行匹配，右侧是检查与导出" /> |

| 热词 | 统计 |
|---|---|
| <img src="docs/images/zh/hotwords.png" width="420" alt="热词：左侧词组，右侧是选中组的词条" /> | <img src="docs/images/zh/stats.png" width="420" alt="统计：总计、分组指标、年度热力图、30 天趋势" /> |

| 模型 | 设置 |
|---|---|
| <img src="docs/images/zh/models.png" width="420" alt="模型：识别与时间轴模型卡片，各自给出状态" /> | <img src="docs/images/zh/settings.png" width="420" alt="设置：通用 / 输出 / 推理 / 系统" /> |

## 功能

- **小而原生**：只有一个 Rust 程序，不带 Electron、不带内嵌浏览器 —— 体积远小于 Electron 应用，启动不到一秒
- **八个屏一个窗口**：队列 · 字幕 · 热词 · 统计 · 历史 · 模型 · 设置 · 说明，都从左侧窄栏直达；状态栏常驻两个引擎的状态（就绪，或为什么不行）
- **完全本地**：转写与打轴都在本机，下完模型可断网用
- **批量队列**：一次丢多个文件，进度与阶段一目了然
- **时间轴可靠**：词级时间轴 + 智能断句，不是整段估时间
- **文稿匹配**：已有校对好的文稿？挂上去直接跳过识别，每一行都有真实时间轴
- **ASS 卡拉OK输出**：中日韩逐字（空格语言逐词）各带时间戳，播放器可做逐字高亮
- **本地打轴**：两种时间轴模型都在本机跑，不依赖云端
- **两个时间轴模型可选**：Qwen（默认，词级，11 语）与 CTC（帧同步，1600+ 语），在「模型」页随时切换
- **按模型动态筛选语言**：Qwen3-ASR 覆盖 30 种语言（中文、粤语、英、日、韩、法、德、西、葡、俄…），能自己判断语种；默认的 Qwen 时间轴模型只覆盖其中 11 种，配 CTC 或只出 TXT 时 30 种全可用。**Fluid Speech Pro** 覆盖 25 种欧洲语言。菜单只列当前模型组合真能跑的，并支持「自动检测」
- **三个转写模型家族**：Qwen3-ASR（`0.6B` / `1.7B`）、**Fluid Speech Pro**（25 种欧洲语言，内置词级时间轴，可选精简口语 Clean 模式）、SenseVoice（中英日韩粤轻量转写）
- **输出可选**：SRT / ASS / VTT / TXT 任意组合，JSON 时间轴可选；默认与视频同目录
- **仅转录**：只勾 TXT、不勾 SRT / ASS / VTT 时，任务转到转写为止——一行一句、按句末标点断句；完全不需要时间轴模型
- **简繁可选**：原文 / 简体 / 繁体（仅中文、粤语生效，不影响时间轴）
- **热词（可选）**：把总被听错的词（人名、品牌、术语）放进词表，转写就按你写的出；适用于 Qwen3-ASR 中文任务（热词模型另下，约 940 MB）
- **GPU 加速**：NVIDIA / AMD / Intel / Mac M 芯片；无独显自动走 CPU

## 模型与选型

安装包**不含**权重。首次在「模型」页（或首启向导）下载，源站是 ModelScope、支持断点续传。模型名指向**原始开源项目**（Fluid Speech Pro 没有开源仓库，指向它的模型卡）。

**转写模型**

| 模型 | 大小 | 语言 | 准确度 | 速度 | 推荐场景 |
|------|------|------|--------|------|----------|
| [Qwen3-ASR 0.6B](https://github.com/QwenLM/Qwen3-ASR) | 1.6 GB | 中、粤、英、日、韩、法、德、西、葡、俄等 30 种 | 中文 ★★★★⯪ · 英文 ★★★★ | ★★★★ | 中文 / 粤语日常与批量；4 GB 显存够用 |
| [Qwen3-ASR 1.7B](https://github.com/QwenLM/Qwen3-ASR) | 4.1 GB | 同上 | 中文 ★★★★★ · 英文 ★★★★⯪ | ★★★⯪ | 中文长音频、方言、嘈杂环境；6 GB+ 显存 |
| [Fluid Speech Pro](https://huggingface.co/FluidVoice-Labs/fluid-speech-pro) | 2.6 GB | 英、法、德、西、意、葡、俄、荷等 25 种欧洲语言 | 英文 / 欧洲语 ★★★★★ | ★★★★★ | 法德西意葡荷等欧洲语；要最快出字幕 |
| [SenseVoiceSmall](https://github.com/FunAudioLLM/SenseVoice) | 940 MB | 中、粤、英、日、韩（5 种） | 中文 ★★★★ · 英文 ★★★ | ★★★★⯪ | 轻量转写、CPU 或小显存；Qwen 中文热词的粗转 |

**时间轴模型**

| 模型 | 大小 | 语言 | 打轴准确度 | 速度 | 推荐场景 |
|------|------|------|------------|------|----------|
| [Qwen3-ForcedAligner-Ultra](https://github.com/QwenLM/Qwen3-ASR) | 1.8 GB | 中、粤、英、日、韩、法、德、西、葡、俄、意（11 种） | ★★★★★ | ★★★★ | 常规 SRT / ASS / VTT（默认） |
| [omniASR-CTC-300M-v2](https://github.com/facebookresearch/omnilingual-asr) | 1.3 GB | 1600+ 种（中、英等） | ★★★★ | ★★★★★ | 文稿匹配（必装）；长文稿整段打轴 |

星级（★★★★⯪ = 4.5 星，⯪ 是半颗）只表示**本应用内各模型的相对档位**，依据如下（都是官方公开数据，可直接核对）：

- **英文准确度**：Open ASR Leaderboard 平均 WER，同榜可比 —— Fluid Speech Pro 6.06（开源第 2）、Qwen3-ASR 1.7B 6.15；SenseVoice 明显偏弱（LibriSpeech-other 7.18，Whisper-Large-v3 3.50）
- **中文准确度**：官方 WenetSpeech 测试集 CER —— Qwen3-ASR 0.6B 5.97 / 1.7B 4.97（net），SenseVoice-Small 7.84；Qwen 两档都优于 SenseVoice
- **速度**：Fluid ≈3700× 实时（单卡）；Qwen3-ASR 0.6B 2000× 聚合吞吐（128 并发，TTFT 92 ms）；SenseVoice-Small 70 ms / 10 s 音频（RTF 0.007）；omniASR-CTC RTF 0.001 ≈ 96×。本应用是 wgpu 单条推理，绝对值会低于这些数字；Qwen 只公布聚合吞吐，单条更慢
- **打轴准确度**：Qwen3-ForcedAligner 平均 AAS 42.9 ms（Monotonic-Aligner / NFA / WhisperX 为 129～161 ms）；Meta 没有公开 CTC 的打轴指标，所以文稿匹配固定用它。两家都没公布打轴速度，表里那两个星按结构给（NAR 逐块 / 帧同步一次算完）

常用组合约 3.5～6.0 GB（0.6B + 时间轴模型约 3.4 GB，1.7B + 时间轴模型约 5.9 GB）。仅下载模型需要联网，转写过程可离线。许可见下方「许可」一节。

## CLI 命令行

`oneasr-cli` 现在**单独下载**（见上表），不再随安装包或便携包分发。把它解压到 OneAsr 安装目录，与 `oneasr.exe` / `oneasr` 和 `bin/ffmpeg.exe` / `bin/ffmpeg` 放一起，或者传 `--app-root`。先用 GUI 下好模型（或 `oneasr-cli download --model 0.6b`）再调用：

```powershell
oneasr-cli.exe transcribe --input "video.mp4" --language zh --backend auto --output "out.srt"
```

`align` 挂文稿（`--text 文稿.txt`）打轴、不跑识别；`render` 从落盘的 `timeline.json` 免加载模型重渲染其它预设。`transcript inspect|split|polish` 在打轴之前读文稿 / 智能断句 / 美化；`status` 报模型就绪、`probe` 报文件的时长与类型；`--events=json` 输出逐行 JSON 进度。`--asr 0.6b|1.7b|fluid` 选择识别模型（Fluid 支持 `--clean-mode` 与 `--no-native-timestamps`），`--txt` 额外出 txt、`--script original|simplified|traditional` 切中文字形、`--hotword-group <组名>` 用保存的热词组、`--hotwords <词表>` 直接给词表。`--help` 看完整参数。

## 配置要求

- 系统：Windows 10 / 11、Linux、macOS（Apple Silicon）
- 显卡：0.6B 推荐 4GB+ 显存，1.7B 建议 6GB+；无独显走 CPU（慢但可用）
- 网络：仅首次下载模型需要
- ffmpeg：发布包里已经带好了。**从源码自己编译**的话，两条路任选 —— 把
  [ffmpeg 7.1.2](https://github.com/Tyrrrz/FFmpegBin/releases/tag/7.1.2) 里对应平台的
  压缩包解开，把 `ffmpeg.exe`（Windows）或 `ffmpeg`（Linux / macOS）放进 `bin/`；
  或者系统里已经装了 ffmpeg 就什么都不用做（程序先用 `bin/` 里那份，找不到再用 `PATH` 上的）

## 提示

- **语种选错**是最常见的翻车原因；粤语选「粤语」，其他中文方言一般选「中文普通话」
- macOS 包未签名：dmg 里有「安装 OneAsr.command」+「安装说明.txt」，按说明装一次即可（说明里终端方式排在前面，任何版本都能用）
- Linux 建议把 tar.gz 解压到用户目录
- Linux 便携包首次使用运行 `bash install-desktop.sh`，注册应用图标和启动器（Linux 不会把图标嵌入 ELF 可执行文件）

## 致谢

首发与交流：[LINUX DO](https://linux.do/) · [吾爱破解](https://www.52pojie.cn/) · [小众软件论坛](https://meta.appinn.net/)

## 许可

- 本项目代码：**MIT**
- 模型权重的许可逐个标在上面的「模型与选型」表里：Qwen3-ASR / Qwen3-ForcedAligner / Omnilingual ASR 为 **Apache-2.0**，Fluid Speech Pro 为 **CC BY 4.0**，SenseVoice 为 FunAudioLLM 模型许可
- Fluid Speech Pro 署名（CC BY 4.0）：*Fluid Speech Pro by FluidVoice. Built on NVIDIA Parakeet TDT 0.6B v3 and Moondream Parakeet Ultra.*
- 引擎：[qwen3-asr-wgpu](https://github.com/eclipse005/qwen3-asr-wgpu) · [fluid-speech-pro-wgpu](https://github.com/eclipse005/fluid-speech-pro-wgpu) · [ctc-forced-aligner-wgpu](https://github.com/eclipse005/ctc-forced-aligner-wgpu) · [qwen3-aligner-wgpu](https://github.com/eclipse005/qwen3-aligner-wgpu)

## 星标历史

[![Star History Chart](https://api.star-history.com/svg?repos=eclipse005/OneAsr&type=Date)](https://star-history.com/#eclipse005/OneAsr&Date)

<p align="center">
  <sub>问题反馈请附系统版本、显卡与显存、所用模型（0.6B / 1.7B / Fluid Pro）与报错信息</sub>
</p>

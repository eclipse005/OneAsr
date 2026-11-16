# 架构、门禁与里程碑

---

## 1. 依赖与版本

```toml
# crates/oneasr/Cargo.toml
[dependencies]
oneasr-core = { workspace = true }
# 钉死快照：gpui-pre 是 Zed 的重发版本，跟 longbridge 走，不是官方语义化版本。
gpui-kit = "=0.9.1"
```

- **不启用 `gpui-component` 的默认皮肤**（见 `README.md` 决策 2）：`component` 随默认 feature
  引入，但只用它的行为（文本输入、下拉、选择器），视觉一律走自己的 `design/tokens.rs`。
- **不加 `[patch.crates-io] gpui`**：删除 `vendor/gpui/`（约 5 MB）与仓库里那份 4 条补丁说明。
  逐个核实结论见下表。
- `[patch.crates-io] gpu-allocator`（钉 `windows 0.62`）**保留**——它服务的是 wgpu-hal，不是 gpui。
- 工具链保持 `rust-toolchain.toml` 的 **1.96.0**：实测 gpui-kit 0.9.1 在 1.96 上
  `cargo check --locked --workspace --all-targets` 通过、0 警告，不需要升级。

### 1.1 旧补丁的去留

| 旧补丁 | 0.3.12 现状（已读源码） | 处置 |
| --- | --- | --- |
| Windows 自绘标题栏 NC 按钮失效 | 事件层重写：`WM_NCLBUTTONDOWN` 先派发 GPUI 事件，未消费才落 `DefWindowProc`（`gpui-pre-windows/src/events.rs:117`），全 crate 无 `default_prevented` 拦截 | **删除补丁**；M1 真机验：拖动、最小化、最大化、关闭 |
| `select_font` 缺字体 panic | 已改为 `log_err()` + `continue` 逐候选跳过（`direct_write.rs:395-462`） | **删除补丁**；保留我们自己的 `ui_font.rs` 字体计划（它是应用层，不是补丁） |
| `taffy` f32 字面量 lint | 布局栈不同 | 无关 |
| `PlatformWindow::set_visible`（关窗到托盘） | **仍无**：只有创建时 `WindowOptions.show` 与 `minimize_window()` | 不再 vendor 补丁：Windows 用原版 `Window: HasWindowHandle` 取 HWND，在 `shell.rs` 调 `ShowWindowAsync(SW_HIDE)`，托盘唤回 `SW_SHOW` / `SW_RESTORE`；macOS / Linux 按 2026-11-12 用户决定保持最小化 |

---

## 2. 代码结构

```
crates/oneasr/
├── main.rs              进程、panic 捕获、托盘、窗口创建（沿用现有 crashlog/sysinfo/tray）
├── app.rs               根视图、当前屏幕（路由）、全局状态（OneAsrApp）
├── design/
│   ├── tokens.rs        颜色/字号/间距/半径/阴影 —— 唯一视觉真相 + 对比度单测
│   ├── motion.rs        时长/曲线/弹簧 + 与 docs/design/motion.md 对账的单测
│   └── icons.rs         16px outline 图标的加载与着色
├── primitives/          Button Chip Field Toggle Segmented Panel Tooltip Kebab Ring
├── components/
│   ├── queue.rs         一行任务（无 WaveRail）
│   ├── wave_rail.rs     签名动效（见 motion.md §4）
│   ├── transcript_view.rs
│   ├── settings_panel.rs
│   ├── stats_matrix.rs
│   └── hotword_editor.rs
├── screens/             queue transcript hotwords stats settings guide
├── shell/               titlebar tray drop window status_bar
├── i18n.rs              zh / en（UI 文案；core 的 `t()` 管管线文案）
└── worker.rs            与 core 的任务线程（复用现有实现）
```

**分层规矩**（`scripts/verify-motion.py` 之外，用 clippy + 人工 review 守）：

0. 文本输入、下拉、选择器的**行为**用 `gpui-kit` 的 `Input` / `InputState` / `Select` / `Combobox`，
   只换皮肤。IME、光标、选中区、粘贴这些是硬功夫，不重写（旧壳的 `widgets/text_field.rs` 1695 行
   就是重写它的代价）。

1. `primitives/` 不认识业务类型（没有 `Task`、`Settings`）。
2. `components/` 只接业务数据与回调，不持有全局状态。
3. `screens/` 只读 `OneAsrApp` 的字段，写状态一律走 `app.rs` 的方法。
4. 颜色、间距、圆角、时长：**禁止字面量**。`screens/`、`components/`、`primitives/` 里出现
   `rgba(`、`px(1`、`Duration::from_millis(` 都算违规（脚本扫）。

---

## 3. 数据流

```
core（后台线程，零改动）
   │  AsrJob / WorkerMsg（现有通道）
   ▼
worker.rs ──► OneAsrApp（Entity）──► screens/* 的 render
                    ▲                       │
                    └──── 事件回调 ────────┘
```

- 重活永远不在 UI 线程（沿用现有的 ASR worker + `rayon` 上限设置）。
- `render` 里不做 I/O、不做排序、不做聚合（统计聚合缓存在 `OneAsrApp`，复用现有 `StatsSummary`）。
- 列表虚拟化：`gpui-base` 的 `VirtualList`；右栏文稿同理。目标是 5000 行不掉帧。
- 每帧的分配：`design::` 的 token 是 `const`，不做运行时字符串拼装；格式化结果缓存（有 `StatusBarTextCache` 的先例）。
- 动画帧只在有活跃动画时 `request_animation_frame`（现有 `animations_active()` 的思路保留，改成由一个
  `MotionState` 统一回答）。

---

## 4. 测试与门禁

| 门禁 | 命令 | 拦什么 |
| --- | --- | --- |
| 编译 0 警告 | `cargo check --locked --workspace --all-targets` | 死代码、未用导入 |
| clippy | `cargo clippy --locked --workspace --all-targets -- -D warnings` | 语义问题 |
| 格式 | `cargo fmt --all --check` | — |
| 引擎测试 | `cargo test --locked -p oneasr-core` | 583 个既有测试（**一行不改就该全绿**） |
| 视觉与动效单测 | `cargo test -p oneasr` | 对比度 ≥4.5:1、时长 ≤300ms、弹簧落定 ≤300ms、曲线端点、tokens ↔ 文档一致 |
| UI 集成测试（未落地） | 暂无 `test-support` feature | 目标是用 `gpui_kit::test` 覆盖四态、键盘焦点顺序、模态焦点陷阱；当前只有纯函数单测 + 真机截图 |
| 动效门禁 | `python3 scripts/verify-motion.py` | 常量与文档双向对账；业务代码里的裸时长/曲线字面量 |
| 双语门禁 | `python3 scripts/verify-i18n.py` + 新线自己的键齐平单测 | 管线文案（既有）+ UI 文案 zh/en 键集合一致、无硬编码中文 |
| 版本一致 | `python3 scripts/verify-version.py --tag v3.0.0` | `Cargo.toml` ↔ 两份 README ↔ tag |
| 体积 | `scripts/pack-release.ps1` 内置断言 | setup.exe ≤ 35 MB、portable.zip ≤ 90 MB |

**测试要断骨验证**（仓库既有规矩）：每个新测试写完，把被测的修复还原一次，确认它变红；
在提交正文里写清哪个测试在坏代码上失败、失败信息是什么。

---

## 5. 里程碑

| 阶段 | 交付 | 验收（缺一不可） |
| --- | --- | --- |
| **M0 设计规格**（本文档集） | 视觉/动效/屏幕/架构四份规格 + 决策记录 | 拍板通过 |
| **M1 骨架** | 依赖接入、`vendor/gpui` 删除、能开窗、自绘标题栏、托盘（Windows 隐藏 / 其它平台最小化）、拖放、`design/` 落地 | 三端能启动；`cargo check` 0 警告；标题栏四项真机可用；setup 体积初测 ≤ 35 MB |
| **M2 队列主屏** | 行、chip、状态栏、四态、虚拟滚动、音效邮箱（WaveRail 与右栏文稿未落地；文稿为独立屏） | `features.md` §1.1–1.3 全绿；5000 行滚动不闪；四态截图 ×2 视口（1440×900 / 880×560）；headless 测试待补 |
| **M3 设置 + 热词 + 统计** | 两栏设置、粘性保存栏、热词编辑、年度矩阵 | `features.md` §1.5–1.8 全绿；每个设置字段都能改并落盘（对照 `Settings` 全字段清单）；保存/放弃/回滚与半提交提示逐条对上 §2.6–2.7 |
| **M4 文稿 + 指南 + 动效与音效打磨** | 整页文稿、引导屏、弹簧与 reduce-motion 全量验收、三个音效 | `features.md` §1.4、§1.10、§4 全绿；三端 reduce-motion 截图（位移为 0）；动效门禁绿；断骨验证通过 |
| **M5 发版** | 三端包、体积复核、README ×2、`docs/release-notes/v3.0.0.md` | CI 全绿；`features.md` 全部 80 条打勾；`gh release view v3.0.0` 五个产物齐全 |

每个里程碑结束都要：更新本文档（若决定变了先改文档）、写一条 `docs/lessons.md` 里值得记的教训。

---

## 6. 清理清单（旧线在 M5 后删除）

| 对象 | 动作 | 时机 |
| --- | --- | --- |
| `vendor/gpui/`（约 5 MB） | 删除；`Cargo.toml` 去掉 `[patch.crates-io] gpui` | **M1** |
| `crates/oneasr/src/{app,widgets,theme,ui_font?}/` 旧 GPUI 壳 | 逐步替换；`widgets/`（text_field 1695 行等）全部退役 | M1–M4 |
| `vendor/gpui/PATCHES.md` 的 4 条 | 结论并入本文 §1.1；把"哪些已上游修好"记进 `docs/lessons.md` | M1 |
| `feat/electron-ui` 分支 + 远端 | M5 合并后删除；`apps/electron` 从未进 `master`，无需清文件 | M5 |
| Electron 版 `scripts/verify-motion.py`、`i18n/gate.test.ts` | 随分支一起消失；新线用 Rust 单测 + 新脚本替代（思路复用，代码重写） | M5 |
| `AGENTS.md` | 删 Electron 命令段；门禁表换成 §4；目录说明更新 | M5 |
| `README.md` / `README.zh-CN.md` | 体积数字、下载链接、截图、macOS 安装段落重写 | M5 |
| `installer/`（Inno Setup）与 `scripts/pack-release.*` | **保留并适配**（Windows 打包仍走它） | M1 |
| `Cargo.toml` 版本 | `1.4.0` → `2.0.0`（`apps/electron/package.json` 随分支消失） | M5 |

### 需要现在就处理的一件事

主工作区（`D:/OneAsr`）当前在 `feat/electron-ui` 上有 **14 个未提交改动**（含新增的
`scripts/verify-motion.py`、`scripts/test_verify_motion.py` 与三个 CSS 测试）。既然那条线最终要删：

- 有价值的是 **`verify-motion.py` 的思路**（常量与文档双向对账 + 断骨验证），新线重写一遍 Rust 版即可；
- 其余（App.tsx / GuidePanel / tokens.css 等）随分支废弃。
- **建议**：在那条线上先 `git add -A && git commit`（哪怕是 `wip:` 提交），免得将来删分支时
  连"当时的实现长什么样"都查不到——它同时也是本次重写的**行为参照**。

---

## 7. 版本与发版

- 版本唯一出处仍是 `Cargo.toml` 的 `[workspace.package] version`；新线从 **`3.0.0`** 起。
- 发版链路：`pwsh -File scripts/pack-release.ps1`（Windows）/ `scripts/pack-unix.sh --os linux|macos`，
  与 GPUI 线保持一致；`release.yml` 的 tag 触发逻辑不变，只是现在只有一条线。
- 发布说明：`docs/release-notes/v3.0.0.md`，双语（英文在前、中文在后），面向使用者，
  重点写：**安装包从 151 MB 回到 25 MB 左右**、界面重做、动效与无障碍、以及"需要重新下载模型吗"（不需要）。
- 兼容性承诺：`settings.json` 与 `hotword.json` 格式不变（core 未改），v2 的配置可直接被 v3 读取。

---

## 8. 已知风险与对策

| 风险 | 对策 |
| --- | --- |
| gpui-pre 是快照重发，上游 API 会漂 | `=0.9.1` 钉死 + `Cargo.lock` 提交 + `deny.toml` 白名单；升级是显式动作（整条快照一起换） |
| 三端字体与等宽数字不一致 | M1 在三端各截一张数字列；不一致就用时间码/数字的等宽回退字体 |
| Linux CI 缺系统库 | M1 就把 `ubuntu-24.04` 上的 `cargo check` 跑通，缺什么写进 `docs/`，不要留到 M5 |
| 视觉回退（重写完不如 Electron） | 验收以 **`features.md` 的功能清单 + 四态截图** 为准，不以印象为准；设计规格里的块清单是逐屏对照物 |
| 动效成为性能负担 | 只动 transform/opacity；弹簧用解析步进；动画帧只在有动画时请求；`gpui-fps` HUD 可以在本地开着看 |
| 范围膨胀（深色主题、WASM、插件） | 明确不在 3.0 范围；记在 `docs/release-notes` 的"未做"里，别默默扩张 |

# 交接提示词（整段复制给接手的 AI）

你的任务：接手 `D:/OneAsr-gpui-kit` 的 OneAsr 2.0.0 新壳，把 **80 条功能契约逐条核对到全绿**，
并完成**剩余按钮的真机点验**。UI 已经打磨过一轮，**不要重做已完成项**。

---

## 0. 先花 10 分钟（不要跳过）

按顺序读：

1. `D:/OneAsr-gpui-kit/HANDOFF.md` —— **唯一状态源**：现状、待办、门禁、坑、设计约束都在里面。
2. `docs/design/features.md` —— **80 条功能契约 + 12 条行为契约，唯一判据**。
3. `docs/design/visual.md`、`screens.md`、`motion.md` —— 改 UI 必须遵守。

然后跑一遍基线，确认起点是绿的（在 `D:/OneAsr-gpui-kit`，`--offline` 必须带）：

```bash
cargo check  --locked --offline --workspace --all-targets          # 0 警告
cargo clippy --locked --offline --workspace --all-targets -- -D warnings
cargo test   --locked --offline -p oneasr-core -p oneasr           # 666 passed / 2 ignored
python scripts/verify-i18n.py && python scripts/verify-version.py --tag v2.0.0 && python scripts/verify-motion.py
cargo fmt --all --check
```

任何一条红，先修到绿再动手。**工作树现在是干净的，别去找"未提交的改动"。**

---

## 1. 这个项目是什么

| 项 | 值 |
|---|---|
| 产品 | 本地离线的音视频转字幕桌面应用（Qwen3-ASR） |
| 技术 | 纯 Rust + `gpui-kit` 0.9.1（**只用原版 API，不许 fork / 打补丁**） |
| 工作目录 | `D:/OneAsr-gpui-kit`（worktree，分支 `gpui-kit`，直接提交，不走 PR） |
| 主仓（只读参考，**不要动**） | `D:/OneAsr`（Electron 线 + 旧 GPUI 壳） |
| 引擎 | `crates/oneasr-core`（37k 行 / 609 tests，**不要改**；壳只通过 CLI 调用） |
| 壳 | `crates/oneasr`（`main.rs` / `app/` / `ui/` / `design/`） |
| 版本 | `Cargo.toml` 的 `[workspace.package] version = "2.0.0"`（唯一出处） |
| 便携包 | `release/OneAsr_2.0.0_windows_portable.zip`（64.9 MB，已解包跑通真实转写） |

---

## 2. 主线（详细步骤见 HANDOFF.md §3）

### 2.A 80 条功能契约逐条核对（当前 0 / 80，这是最重要的事）

- 打开 `docs/design/features.md` §1.1 → §1.10，逐条读「功能 / 来源（G/E/C）/ 验收」。
- 到代码里找实现，有测试就跑，没测试就补；验收写「手动」的真机点一遍。
- **每条都要有证据**：单测名 / 截图路径 / 手动步骤与结果。"看起来做了"不算过。
- 做完一条就记进 `HANDOFF.md` 的进度表（或 commit 正文），不要攒到最后。
- 只标 **E**（Electron 有、旧 GPUI 没有）的也要做，不许用"旧壳没有"当理由略过。

### 2.B 剩余按钮真机点验（用户最在意）

清单在 `HANDOFF.md` §3.B：文稿工具栏、热词组管理、设置五分页与保存类动作、模型下载/取消、
指南四按钮、托盘菜单、Tab 顺序与 Esc。点一个划一个，问题**当场修、修完再验**，
记录写进 HANDOFF.md §9。

### 2.C 已知缺口补齐（只优化、只增加，绝不砍功能）

优先级见 `HANDOFF.md` §3.C：每行热词组选择 → 用时明细 → 文稿行内编辑 → 任务日志三动作 →
Esc 浮层栈 → 时间码列 → 批量勾选 → 趋势 hover → 设置屏「大灰托盘」设计债。

---

## 3. 硬约束（违反会被打回）

1. **不许抢用户的鼠标键盘。** 全程后台：`CreateProcessW + SW_SHOWNOACTIVATE` + `HWND_BOTTOM`，
   交互用 `PostMessage`，截图用 `PrintWindow`，读状态用 UIA。
   **禁止** `SetCursorPos` / `mouse_event` / `SendKeys` / `SetForegroundWindow`。
   工具已入库：`scripts/backstage/`（用法见该目录 `README.md`）。
   文件对话框在后台无法代选文件，只验"能打开 / 取消能归位"，选文件请用户人工走一遍。
2. **不许改 `crates/oneasr-core`**。确实必须动（例如契约要求 core 保留时间轴），**先问用户**。
3. **不许动 `D:/OneAsr`**（只读参考）。
4. **只用 gpui-kit 0.9.1 原版 API**；颜色一律经 `crate::design::ink(cx)`，不自己定调色板。
   例外（用户 2026-11-12 放行）：窗口可见性允许应用层直接调 Win32 `ShowWindowAsync`
   （`shell.rs` 从原版 `Window: HasWindowHandle` 取 HWND），**不 fork / 不 vendor 补丁**。
5. **门禁要看真实退出码**：输出管到 `tail` 会吞掉退出码（曾经打出假的 ALL GREEN），
   用 `set -euo pipefail` 或直接看 `$?`。
6. **新增测试必须断骨验证**：把修复还原后测试要变红，否则等于没写。
7. **提交**：conventional commits + 中文，正文写清"为什么"和"验证边界（含没验什么）"。
8. **只本地提交**：不 `git push`、不打 tag、不发版 —— 发版等用户点头。
9. 仓库 `.rs` / `.md` 工作树是 **CRLF**，按原样写回。

---

## 4. 最容易踩的几个坑（完整表见 HANDOFF.md §10）

| 坑 | 说明 |
|---|---|
| `background_executor().spawn()` 不 `.detach()` | 等于取消任务（文件对话框就是这么坏的） |
| 六屏 wrapper 漏 `.flex()` | 子元素 `flex_1()` 全失效，整屏塌成一条灰横幅 |
| UIA ref 过期 | 每次动作后必须重新 observe，旧 ref 会按到别的控件 |
| 后台窗口不重绘 | 抓某屏用 `--screen <name>` 启动新实例抓初始帧 |
| `find /` | 会挂死几小时；找 crate 用 `ls ~/.cargo/registry/src/*/gpui-kit-0.9.1` |
| 改文案不同步 `i18n.rs` | `verify-i18n.py` 会红 |
| 改 tokens/motion 不同步文档 | 视觉/动效门禁会红 |

---

## 5. 完成的定义

1. `features.md` 的 80 条全部核对完，每条有证据，`HANDOFF.md` 进度表填满。
2. 剩余按钮全部点过，每个有一行结论（通过 / 修了什么）。
3. 七条门禁全绿，`cargo fmt --all --check` 干净。
4. 便携包重新打出，解包跑一次真实转写成功。
5. 提交信息写清"为什么"和"没验什么"；**没有** push / tag / 发版。

你的任务：接手 OneAsr 2.0.0 的 UI 打磨与**逐按钮真机点验**，把它做到"全功能、全流程、每个按钮都验过"。

# 0. 先做这三件事（不超过 10 分钟）

1. 读 `D:/OneAsr-gpui-kit/HANDOFF.md`（交接说明，含待办清单、门禁、坑）。
2. 读 `D:/OneAsr-gpui-kit/docs/design/visual.md` 与 `docs/design/screens.md`（视觉与分屏规格，改 UI 必须遵守）。
3. 在 `D:/OneAsr-gpui-kit` 跑一遍基线，确认起点是绿的：

```bash
cd /d/OneAsr-gpui-kit
cargo check --locked --offline --workspace --all-targets    # 必须 0 警告
cargo clippy --locked --offline --workspace --all-targets -- -D warnings
cargo test --locked --offline -p oneasr-core -p oneasr      # 期望 51 passed / 1 ignored
python scripts/verify-i18n.py
```

若任何一条红，先修到绿再往下做，不要带着红基线改 UI。

# 1. 项目是什么

OneAsr 是**本地离线的音视频转字幕桌面应用**（Qwen3-ASR，Rust + gpui-kit）。
本轮把它从 Electron / 旧 GPUI 壳重写成纯 Rust 单进程，版本 **2.0.0**。

| 项 | 值 |
|---|---|
| 工作目录 | `D:/OneAsr-gpui-kit`（git worktree，分支 `gpui-kit`，直接提交，不走 PR） |
| 主仓 | `D:/OneAsr`（旧 `feat/electron-ui` 线，**绝对不要动**） |
| 引擎 crate | `crates/oneasr-core`（37k 行、583 测试，**一行都不要改**，只改 UI 壳） |
| 壳 crate | `crates/oneasr`（`main.rs` / `app/` / `ui/` / `design/`） |
| 版本唯一出处 | `Cargo.toml` 的 `[workspace.package] version = "2.0.0"` |
| 便携包 | `release/OneAsr_2.0.0_windows_portable.zip`（64.8 MB） |
| 设计文档 | `docs/design/{README,visual,motion,screens,architecture,features}.md` |
| 发布说明 | `docs/release-notes/v2.0.0.md`（双语，已写好） |

关键约束：**只用 gpui-kit 0.9.0 原版 API**，不许 fork、不许打补丁（`vendor/gpui` 已删）。
颜色一律从 `cx.theme()` 经 `crate::design::ink(cx)` 取，不自己定调色板。
CLI 是运行契约：UI 通过子进程调 `oneasr-cli transcribe`，不在 UI 进程里跑推理。

# 2. 当前状态（已提交到 `8984dd4`）

- 六个屏全部接完：队列 / 文稿 / 热词 / 统计 / 设置 / 指南。
- 界面文案**全部双语**（`crates/oneasr/src/i18n.rs` 的 `L` 表 + `t(L::X)`），门禁绿。
- 系统托盘、提示音、模型下载（每行状态 + 进度 + 取消）、设置保存/放弃/快照回滚、统计账本、指南检查单都在。
- 已修的两个真 bug（用户实测报的）：
  1. 「添加」按钮点不开对话框 —— `background_executor().spawn()` 的 Task 被 `let _ =` 丢掉 = 取消；
     且 `picking` 标志位永不归位，点一次之后所有对话框都死。已改 `.detach()` + 取消也回消息。
  2. 拖视频会去目录里找同名 `.txt` 自动配对 —— 已删除目录扫描，只有**同一次拖入**里有同名媒体与文稿才配对。
- **未提交的改动**（我改到一半）：字号三档化（`design/tokens.rs` 的 `fs` 模块：
  `SECTION 20 / FIGURE 28 / BODY 14 / META 12`，`CELL`/`PILL`/`TITLE` 已删除）+
  队列行去重复状态 + `docs/design/visual.md` §2.2 同步。**先看一眼 `git status`，别丢**。

# 2.5 最重要的前提：这是"功能对齐"，不是重新设计

OneAsr 已经是一个成熟产品，**你接手的是重写后的新壳，功能必须一条不少地对齐原版**。
判据就在仓库里，先读完再动手：

| 来源 | 位置 | 怎么用 |
|---|---|---|
| **功能契约 80 条** | `docs/design/features.md` §1.1–§1.10 | **唯一判据**，每条都有"来源（G/E/C）"与"验收"列。做完一条记一行 |
| 行为契约 | 同文件 §2 | 逐条成立，能写测试的就写成测试 |
| 引擎能力 | `crates/oneasr-core`（37k 行 / 583 测试） | 已完备，**一行都不要改**，壳只调用 |
| 旧实现（只读参考） | `D:/OneAsr` 的 `apps/electron`（Electron 线）与 `crates/oneasr`（旧 GPUI 壳） | 行为有歧义时去读它，**绝不在那边改代码** |

标签：**G** = 旧 GPUI 壳有 · **E** = Electron 线有 · **C** = core/CLI 提供。
标 G+E 的两边都有、语义必须一致；**只标 E 的是 Electron 补齐而旧壳没有的，也要做**。

顺序建议：先把你手上的 UI 打磨做完（下一节 3.1–3.6），再按 §1.1 → §1.10 过 80 条契约；
每条的验收方式写进 HANDOFF.md 的"对齐记录"。**80 条全绿才算完成**，截图好看不算。

# 3. 要做的事（按顺序，做完一项就更新 HANDOFF.md 的清单）

## 3.1 收尾"去重复状态"（只差最后一点）

现状：队列行第二行已改成只写事实（`218.8 KB · 0:07`），状态交给右侧胶囊；顶条摘要只写非零项。
**问题**：选中行底色 `ink.accent_soft` = `t.secondary`，而状态胶囊（`Tag::secondary()` / 自定义 `raised`）
和「文稿 · N 行」按钮的底色**也是同一个色**，所以选中行上这些胶囊看不见了。

要求：让"选中行 / 状态胶囊 / 文稿入口按钮"三者在一行里可分辨。建议方向（任选，别两种都做）：
- 行选中色改成 `ink.raised`，胶囊改用 `ink.surface` + 1px `ink.border`；或
- 胶囊统一加 1px 边框。

验收：截一张"选中行"的图，三个元素肉眼可分辨。

## 3.2 队列行动作收敛

一行现在有 8 个可点元素（语言 / 分离 / 状态 / 加文稿 / ▶ / 📁 / 🗑 / 整行选中）。
目标：行内只留 **▶（或停止）+ 状态胶囊 + 文稿入口**；「打开所在文件夹」「删除这一行」收进行尾一个 `⋯` 菜单。
另外 **「加文稿」现在点下去是跳到文稿屏，标签却写着"加"** —— 改成直接开文件对话框
（`pick_transcript(id, cx)` 已存在，队列行直接调它，别再跳屏）。

## 3.3 语言选择改成直选

语言 chip 现在是**轮换** 11 种语言（最坏点 10 次才到目标，`oneasr_core::lang::SOURCE_LANGUAGES`）。
改成一次选中：下拉 / 菜单 / 弹出列表都行，但必须能用键盘操作、必须有 accessible name。

## 3.4 破坏性操作加保护

- `clear_all` 现在无确认直接清空整个队列 → 加二段确认（或用可撤销的"清空后 5 秒内可撤销"提示）。
- `remove_task` 删单行无撤销 → 同上处理。
- 队列是用户的劳动成果，误点不该清零。

## 3.5 指南屏与空态

- 指南屏：三张同形 1px 描边卡片（"每个东西都套一个托盘"）→ 改**一条列表 + 分隔线**，行高一致。
- 空态（队列 / 文稿）：去掉 `border_dashed` 虚线框，改 tone step + 大号空态文字（用 `fs::BODY` 以上）。
- 全部就绪时不要再叠"全部就绪"横幅 + 三个绿勾三处重复，收成一处。

## 3.6 逐按钮真机点验（用户最在意，必须逐个来）

每个按钮都要**在真机窗口里点一次**，记录"按钮 → 预期 → 实际"。下面这些**还没点过**：

- 队列：清空 / 删除这一行 / 打开所在文件夹 / 停止转写 / 全部开始（多任务时）
- 文稿：选择文稿 / 智能断句 / 美化 / 重新读取 / 移除文稿 / 上一条 · 下一条 / 返回队列
- 热词：新建词组 / 导入词表 / 保存热词 / 点组名改名（Enter 与失焦两种）/ 删词 / 删组 / 切组
- 设置：五个分页 / 保存 / 放弃 / 恢复默认 / 复制路径 / 四个"选择目录" / 推理后端分段 / 输出格式互斥 / 模型行下载与取消
- 指南：选择模型目录 / 去设置 / 设置输出 / 添加文件
- 托盘：显示窗口 / 退出；关窗到托盘（设置里勾上后点 ×，任务应继续跑）
- 键盘：Tab 顺序、Esc 能否取消改名、Enter 能否提交、可点元素是否都有 accessible name

规则：
- 跑一次真实转写（`--run`），确认产物 `.srt` + `.timeline.json` 落盘、状态变「完成」。
- 每个问题**当场修**，修完再验一次；不要在最后一次性修一堆。
- 发现的问题记在 HANDOFF.md 的"点验记录"里（我会留一节给你写）。

## 3.7 收尾

```bash
cd /d/OneAsr-gpui-kit
cargo fmt --all --check
cargo clippy --locked --offline --workspace --all-targets -- -D warnings
cargo test --locked --offline -p oneasr-core -p oneasr
python scripts/verify-i18n.py
python scripts/verify-version.py --tag v2.0.0
pwsh -NoProfile -File scripts/pack-release.ps1 -SkipBuild -SkipInstaller   # 重新出便携包
```

提交信息用 conventional commits + 中文，正文写清"为什么"和一段**验证边界**
（跑了哪些检查、手动试了什么、什么没试）。例如：

```
fix(queue): 行动作收进 ⋯ 菜单，加文稿改成直接选文件

- 一行 8 个可点元素太密……（写清为什么）
- 「加文稿」标签写"加"却跳到文稿屏，行为与标签不符……（写清为什么）

验证：cargo test 51 passed；clippy -D warnings 通过；真机点了 12 个按钮，
逐个记录（见 HANDOFF.md）。
未验：macOS / Linux 的 rfd 对话框路径（本机无环境）。
```

# 4. 真机操作手册（Windows，照抄）

**编译前先杀进程**（否则 exe 被占用，报 `拒绝访问 (os error 5)`）：

```bash
for pid in $(tasklist //FI "IMAGENAME eq oneasr.exe" //FO CSV //NH | awk -F'","' '{print $2}'); do taskkill //PID $pid //F; done
cargo build -p oneasr --release --offline      # 约 50-60 秒（--offline 必须带）
./target/release/oneasr.exe --screen settings  # 或 queue|transcript|hotwords|stats|guide
./target/release/oneasr.exe --run "D:/OneAsr-gpui-kit/target/会议录音 2026-11-05.wav"
```

**截图（不动鼠标，PrintWindow）**：

```bash
pwsh -NoProfile -File /tmp/printwin.ps1 -Out "D:\OneAsr-gpui-kit\target\shot-x.png"
```

输出必须是 `printwindow=True 1196x768`。若出现 `160x28`，说明抓到的是最小化窗口 ——
先用 user32 `ShowWindow(hwnd, 9)` 恢复，再截。

**点按钮（UIA，不抢焦点，这是唯一允许的点击方式）**：

`find_roots` → `observe_ui(root)` → `expand_ui` 拿 `@eN` →
`act_ui(stateId, actions:[{action:"press", ref:"@eN"}], expect:{text:"...", timeoutMs:5000})`。

**每次动作后 stateId 变了，必须重新 observe**；用旧 ref 会命中别的控件
（我踩过一次：把窗口最小化了）。不要用 SetCursorPos / mouse_event 动真实鼠标。

**测试素材**：

- `target/会议录音 2026-11-05.wav`（7 秒）+ 同名 `.txt`（4 行）
- `C:/Users/ADMIN/Videos/Donald Trump & Volodymyr Zelensky’s explosive White House fight IN FULL.mp4`（48 MB / 3:59）
- `models/` 是指向 `D:/OneAsr/models` 的 junction（**不要提交**）；没有它引擎显示「模型缺失」
- 统计屏数据来自 `{app_root}/stats.jsonl`，跑一次 `--run` 才有

# 5. 别踩的坑

| 坑 | 说明 |
|---|---|
| **不要 `find /`** | 我这么干过一次，扫全盘卡了 **3 小时**。找 crate 用 `ls "$USERPROFILE/.cargo/registry/src/"*/gpui-kit-0.9.0`（组件在旁边的 `gpui-component-0.9.0` / `gpui-base-0.9.0`） |
| `background_executor().spawn()` 必须 `.detach()` | 丢进 `let _ =` 等于**取消**任务 |
| 对话框开关要能归位 | 用户取消也要回消息，否则 `picking` 卡死，之后所有对话框都点不开 |
| 不许扫目录给文稿配对 | 用户明确要求：只有同一次拖入里的同名媒体+文稿才配对 |
| UIA ref 会过期 | 每次动作后重新 observe |
| 仓库是 CRLF | `.rs` / `.md` 按原样写回 |
| 单测必须跨平台 | 路径用 `join` 构造，不许写死 `D:\` 当期望值；被门禁拦过 |
| 新测试要"断骨验证" | 把修复还原后测试必须变红，否则等于没写 |

# 6. 用户明确表达过的偏好（违反会被打回）

- 侧栏窄而密：中文 96px（图标 20 + 两字标签），英文按标签实算（`size::sidebar_width`）。
  绝不放宽成一排无名字图标。
- 一屏只有一个实心主按钮；状态胶囊用「浅底 + 深墨」，不用实心色块。
- 键盘动作零动画；UI 动效 ≤300ms。
- 页面标题不在画布重复（侧栏已高亮）；顶条只放「返回/切换 · 当前对象名 · 该屏动作」。
- 队列列表贴边（与操作区之间只有一条 1px 分隔线），不要卡片框。
- 所有控件必须有 accessible name。
- 不喜欢：输入框套灰底/阴影、删除按钮常驻、改动前就显示「未保存」/「已保存」、
  列表被卡片框住、空态用虚线框、同一个状态说三遍。
- 字号只许三档文本（12 / 14 / 20）+ 数字 28，**不许再加 13 / 15 / 11 这类差 1px 的档**。

# 7. 完成的定义

1. 上面 3.1–3.6 全部做完，每个改动都能在真机截图上看到。
2. 每个按钮都点过，且 HANDOFF.md 的"点验记录"里有一行结论（通过 / 修了什么）。
3. 门禁四条全绿（0 警告、clippy、测试、双语），`cargo fmt --check` 干净。
4. 便携包重新打出来，解包跑一次真实转写成功。
5. 提交信息写清"为什么"和"验证边界"（含**没验什么**）。
6. **不要**自己 push / 打 tag / 发版 —— 发版等用户点头。

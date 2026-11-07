# OneAsr 2.0.0 交接说明（HANDOFF）

> 这份文件是给**接手的 AI**看的。读完后从「待办」里第一个 ⬜ 接着做，不要重做已完成的。
> 最后更新：2026-11-06 晚 —— 评审后按 P0 → P1 → P2 全做完，统计屏增强，
> 并与主仓 `D:/OneAsr` 做了只读功能对比（见「主仓功能对比」）；全套门禁真实全绿。
> **80 条功能契约仍未逐条核对**，那是下一轮真正的主线；未 push / 未打 tag / 未发版。

## 一句话现状

OneAsr 已从 Electron / 旧 GPUI 壳重写成**纯 Rust + gpui-kit 0.9.0** 的单一桌面应用，
版本号 **2.0.0**，六屏（队列 / 文稿 / 热词 / 统计 / 设置 / 指南）全部接完、界面文案全双语、
Windows 便携包 64.9 MB 已能打包并跑通一次真实转写。**剩下的是逐按钮真机点验 + 80 条功能契约。**

## 仓库与分支

| 项 | 值 |
|---|---|
| 工作目录 | `D:/OneAsr-gpui-kit`（git worktree，分支 `gpui-kit`） |
| 主仓 | `D:/OneAsr`（`feat/electron-ui` 旧线，**不要动**） |
| 版本 | `Cargo.toml` → 2.0.0（唯一出处） |
| 便携包 | `release/OneAsr_2.0.0_windows_portable.zip`（64.9 MB） |
| 设计文档 | `docs/design/{README,visual,motion,screens,architecture,features}.md`（要遵守） |
| 发布说明 | `docs/release-notes/v2.0.0.md`（已写好双语） |

最近三次提交：

```
8984dd4 fix(app): 添加按钮开不出对话框；只拖视频不再自动挂同名文稿
f1124a7 feat(i18n): 界面文案全部走上双语表，版本 2.0.0 收尾
582b0f0 build: Windows 便携包 64.8 MB（对比 Electron 219.6 MB / 旧 GPUI 81 MB）
```

**未提交的改动**（本轮做完 #1/#2 的产物，别丢）：`design/tokens.rs`、`i18n.rs`、`ui/{chrome,guide,hotwords,queue,settings,transcript}.rs`、`docs/design/visual.md`。

## 待办（按顺序做，做完一项就更新本文件）

1. ✅ 字号收敛：文本三档 12 / 14 / 20 + 数字 28（`design/tokens.rs` 的 `fs` 模块；
   `CELL` / `PILL` / `TITLE` 已删除，别再加回来）。
2. ✅ **去重复状态**：状态胶囊与「文稿 · N 行」按钮统一加 1px `ink.control` 描边
   （`design/mod.rs` 新增这一档，从主题 `muted_foreground` 派生），选中行仍是 `accent_soft`。
   **顺手修了一个同构 bug**：主题里 `raised` 与 `accent_soft` 都是 `t.secondary`，
   所以"把选中色改成 raised"根本无效，且原来的 hover 也用它 —— 鼠标划过哪行都像被选中。
   现在非选中行 hover 只降到页面地面色。截图 `target/shot-31-selected.png`：三者可分辨。
3. ✅ **队列行动作收敛**：📁 / 🗑 收进行尾 `⋯` 菜单（原版 `DropdownMenu` + `PopupMenuItem`）。
   「加文稿」核对后发现代码里**本来就是**直接开文件对话框（`open_transcript_for` 无文稿 →
   `pick_transcript`），交接说明写的是旧状态，不用再改。
4. ✅ **破坏性操作**：`clear_all` / `remove_task` 改成 5 秒可撤销：整份队列快照 +
   状态栏一句话 +「撤销」按钮；过期由 100ms 消息泵清掉。新增两个单测做过断骨验证
   （把"不删行 / 撤销永不过期"还原后两条都红，恢复后 53 passed / 1 ignored）。
5. ✅ **语言直选**：11 种一次选中的下拉，当前项打勾；`cx.listener` 造好的 handler 包 `Rc`
   才能进 `Fn` 形状的菜单 builder。真机点 English 后 chip 变 `识别语言：English`。
6. ✅ **指南屏与空态**：三步改成一条列表 + 1px 分隔线、数字序号，整体状态只在顶部说一次；
   队列 / 文稿空态去掉 `border_dashed`，改 `raised` 底色 + `fs::SECTION` 大号文字
   （文稿屏外面那层容器不是 flex，必须补 `h_full()` 才不会只剩一条灰横幅）。
   `docs/design/visual.md` §6 与 `docs/design/screens.md` §3.3 / §4 / §8 已同步。
7. 🔄 **逐按钮真机点验**：本轮点过的一批见「点验记录」；**仍有一批没点到**，见该节末尾。
8. ⬜ **功能契约 80 条逐条核对**（`docs/design/features.md` §1.1–§1.10）。**没做。**
   这是真正的主线，UI 好看不能替代它；接手后从这里开始。
9. ✅ 收尾：门禁六条全绿；`release/OneAsr_2.0.0_windows_portable.zip` 重打（64.9 MB），
   解包到 `target/portable-check/`、接上模型 junction 后 `--run` 跑通（产物落解包目录的
   `output/sample.srt` + `.timeline.json`）；本轮改动已**本地提交**，未 push / 未打 tag / 未发版。

## 点验记录（2026-11-06，全程后台）

**方式（用户明确要求：不抢鼠标键盘）**：`CreateProcessW + SW_SHOWNOACTIVATE` 启动窗口并放
`HWND_BOTTOM`；点击与按键一律 `PostMessage`（`WM_LBUTTONDOWN/UP`、`WM_KEYDOWN/UP`）；
状态读 UIA 无障碍树；截图用 `PrintWindow(PW_RENDERFULLCONTENT)`。
脚本在 `%TEMP%`（`startbg.ps1` / `postclick.ps1` / `printwin_big.ps1` / `wakebg.ps1`），不进仓库。
**坑**：窗口放到底层后 GPUI 仍更新 UIA 树，但 DWM 画面停在最后一帧（截图不变、树已变）。
要抓某屏画面，用 `--screen <name>` 启动新实例抓初始帧；另外 `PostMessage` 前补一条
`WM_ACTIVATE` / `WM_ACTIVATEAPP` 消息，后台窗口才会继续吃输入。

| 按钮 / 动作 | 预期 | 实际 |
|---|---|---|
| 语言 chip | 一次选中的 11 项菜单 | 11 项全列、当前项打勾；点 English 后变 `识别语言：English` ✓ |
| `⋯` 菜单 | 展开两个低频动作 | 「打开所在文件夹」「删除这一行」都在 UIA 树里 ✓ |
| 删除这一行 | 行消失 + 可撤销 | 状态栏 `已删除这一行，可以撤销` + [撤销] ✓ |
| 撤销（删行） | 行回来 | `sample.wav · 待处理` 回来，状态栏 `已撤销` ✓ |
| 清空 | 队列空 + 可撤销 | `已清空 1 个任务` + [撤销]，队列空态无虚线框 ✓ |
| 撤销（清空） | 队列恢复 | 任务与选中行一起回来 ✓ |
| 侧栏六屏 | 落到对应屏 | 统计 / 指南 / 文稿 / 设置屏截图确认 ✓（后台树会滞后，以截图为准） |
| 指南屏 | 一条列表、状态只说一次 | `target/shot-final-guide.png` ✓ |
| 队列 / 文稿空态 | 无虚线框、tone step + 大号文字 | `shot-34-clear-undo.png` / `shot-final-transcript.png` ✓ |
| `--run` 真实转写 | `.srt` + `.timeline.json` 落盘、行变「完成」 | `output/sample.srt`（`嗯。` 0.02–1.04s）、`output/sample.timeline.json`（VAD 0–7s + words）落盘；`stats.jsonl` 1→2 行；UIA 读到 `sample.wav · 完成` ✓ |
| 热词屏 | 空组有加词入口、提示不自相矛盾 | 提示为「这一组还没有词」，「+ 加词」与「N 个词」左沿对齐；有改动才出现「未保存」✓ |
| 便携包解包跑一次 | 解包后能独立转写 | `target/portable-check2/`（新 zip 解出 + 模型 junction）`--run` 后产出 `output/sample.srt` / `sample.timeline.json`，账本 `cues:1`（修复前同一条字幕写 3）✓ |
| 便携包解包开某屏 | 与开发构建一致 | 解包目录 `--screen hotwords` 截图与 `target/review-hotwords.png` **逐字节相同**（同 hash），说明 zip 里就是最新构建 ✓ |

**没点到的**（下一轮继续）：文稿屏工具行四个按钮、热词屏新建·导入·保存·改名·删组、
设置屏五个分页与保存·放弃·恢复默认·复制路径·四个选目录、模型下载与取消、指南四个按钮、
托盘菜单、Tab 顺序、Esc 关浮层（ESC 消息发过，但后台窗口节流，没能确认）。
文件对话框（添加 / 加文稿 / 选择目录）在后台无法代选文件，只验到"能打开、取消能归位"，
真机上仍需人工走一遍。

## 功能对齐（parity）—— 这是真正的主线，别只做"好看"

**OneAsr 是原版，功能必须一条不少地对齐。** 判据不是我的印象，是仓库里的契约表：

| 来源 | 位置 | 用途 |
|---|---|---|
| **功能契约 80 条** | `docs/design/features.md` §1.1–§1.10 | **唯一判据**。每条都有"来源（G/E/C）"与"验收"列 |
| 行为契约 | 同文件 §2 | 必须逐条成立，最好写成测试 |
| core 能力（不重写） | `crates/oneasr-core`（37k 行、583 测试） | 引擎已完备，壳只负责调用；**不要改 core** |
| 旧实现（只作参考，不提交） | 主仓 `D:/OneAsr` 的 `apps/electron`（Electron 线）与 `crates/oneasr`（旧 GPUI 壳） | 行为有歧义时去读它，但**不要在那边改代码** |

标签含义：**G** = 旧 GPUI 壳有、**E** = Electron 线有、**C** = core / CLI 提供的。
标 G+E 的两边都有，语义必须一致；只标 E 的是 Electron 补齐而旧 GPUI 没有的 —— **也要做**。

工作方式：打开 `features.md`，按 §1.1 → §1.10 逐节过，每完成一条就在你的 commit 正文或
本文件末尾记一行「#编号 已对齐 + 验收方式」。**80 条全绿才算 parity 完成**，
UI 打磨（下面的 2–8）是并行的质量线，不能替代它。

### 主仓功能对比（2026-11-06，只读盘点 `D:/OneAsr`）

Electron 源码在主仓提交 `39ff26a`（工作树当前没有 `apps/`，从 git 对象库只读检索），
旧 GPUI 壳在 `crates/oneasr/`。**结论：不是所有功能都实现了。** 下面是差异，
原则是只优化、只增加，绝不拿"简化"当理由砍掉旧版能力。

| 域 | 旧实现有 | 新壳状态 |
|---|---|---|
| 导入 | 多选/拖放/同批同名配对/单行换文稿/探针并发闸门 2/拖文稿到某行 | 前 4 项 ✅；并发闸门、拖到某行 ❌ |
| 队列行 | 应用到全部、输出到文件/所在目录、用时明细、批量勾选、热词组按语言绑定 | 应用到全部 ✅（本轮补）、打开输出 ✅（本轮补）、打开目录 ✅、文稿/语言/分离 ✅；用时明细、批量勾选、热词组选择器 ❌ |
| 运行 | 串行/顺序/取消/阶段进度/锁定/门禁/批量汇总/失败原因/崩溃恢复 | 全部 ✅（批量结束汇总本轮补回）；「删除运行中先停后删」还差一步 |
| 文稿 | 逐行/时间码/字数/断句/重读/移除/行内编辑保存/美化/格式约束 | 逐行 + 字数列表 ✅（本轮补真实字数列）；**时间码列 ❌**（core 的 `StagedTranscript` 只留文本，要恢复得 core 支持）、行内编辑保存 ❌；移除文稿已补撤销 ✅ |
| 热词 | 组增删改/词表编辑/语言绑定/与设置同次提交/粗转降级 | 组增删改 ✅、手动加词 ✅（本轮补）、落盘 ✅；语言绑定 ❌、降级说明部分 |
| 模型 | 四角色/下载取消进度/打开模型文件夹/重置配置/尺寸与对齐器切换 | 下载取消进度 ✅、尺寸切换 ✅；打开模型文件夹、重置配置 ❌ |
| 设置 | 五分区/保存放弃恢复默认/复制路径/选目录/诊断日志打开清理 | 前四项 ✅；日志打开与清理 ❌ |
| 统计 | 8 卡 / 30 天折线 / 90 天热力 / 语言条形 / 本次会话 / 悬停明细 | **本轮增强**：12 项指标、年度 365 格热力（月份+星期刻度）、近 30 天趋势、按月/按星期/按语言三列、本次会话、批量汇总；悬停某天只有 aria label，缺 hover card |
| 系统壳 | 标题栏/托盘/关窗到托盘/崩溃日志/任务日志打开清空定位/复制文本/Esc 浮层栈/快捷键 | 标题栏/托盘/关窗/崩溃日志/复制路径 ✅；任务日志三动作、Esc 浮层栈、完整快捷键 ❌ |
| 引导 | 7 步 tour / 使用说明 6 tab / 跳过与 welcome_done | 指南屏三步 ✅；tour、使用说明、welcome_done ❌ |

**本轮新增/补回（只增不减）**：热词手动加词、设置常驻保存入口、移除文稿撤销、
应用到全部、打开输出文件、批量结束汇总、统计 12 项指标 + 近 30 天趋势 + 按星期分布
+ 本次会话、动效接线与 `verify-motion.py` 门禁、状态栏一次性提示 3 秒消失。

**下一轮优先补**：① 每行热词组选择（含语言约束）② 用时明细展示 ③ 文稿行内编辑保存
④ 任务日志打开/清空/定位 ⑤ Esc 浮层栈与键盘导航 ⑥ 时间码列（需 core 保留时间轴）
⑦ 批量勾选与「取消全部」⑧ 30 天趋势补 hover card。80 条契约仍要逐条打勾。

## 门禁（一条不能少）

```bash
cd /d/OneAsr-gpui-kit
cargo check --locked --offline --workspace --all-targets      # 0 警告
cargo clippy --locked --offline --workspace --all-targets -- -D warnings
cargo test --locked --offline -p oneasr-core -p oneasr        # 现在 57 passed / 1 ignored（壳）
python scripts/verify-i18n.py                                 # 界面文案双语
python scripts/verify-version.py --tag v2.0.0
python scripts/verify-motion.py                               # 动效常量↔文档 + 业务层真的接线
python scripts/test_verify_motion.py                          # 动效门禁自己的断骨自测
python scripts/test_verify_i18n.py                            # 双语门禁自己的自测
cargo fmt --all --check
```

- `--offline` **必须带**：本机到 crates.io 的索引经常失败。
- 改 UI 文案后必须同步 `crates/oneasr/src/i18n.rs` 的双语表（`L::X` + `t(L::X)`，
  带参数的写 helper 函数），否则 `verify-i18n.py` 会红。
- 改 `design/tokens.rs` 必须同步 `docs/design/visual.md`。
- 改 `design/motion.rs` 必须同步 `docs/design/motion.md` §2；UI 层只能引用 `motion::` 常量，
  不许裸写毫秒或曲线，且至少两个 UI 文件真的用上动画——`verify-motion.py` 会查。

## 真机操作手册（Windows）

**编译 / 运行**

```bash
cargo build -p oneasr --release --offline        # 约 50-60 秒
# 先杀进程，否则 exe 被占用会 "拒绝访问 (os error 5)"
for pid in $(tasklist //FI "IMAGENAME eq oneasr.exe" //FO CSV //NH | awk -F'","' '{print $2}'); do taskkill //PID $pid //F; done
./target/release/oneasr.exe --screen <queue|transcript|hotwords|stats|settings|guide> [媒体路径]
```

- `--run <媒体>`：启动即开跑。`--screen` 有时会被文件参数顶回队列屏，**每次截图确认屏别**。
- `models` 是指向 `D:/OneAsr/models` 的 junction（**不要提交**）。

**截图（不动鼠标）**

```bash
pwsh -NoProfile -File /tmp/printwin.ps1 -Out "D:\OneAsr-gpui-kit\target\shot-x.png"
```

输出 `printwindow=True 1196x768` 才对；出现 `160x28` 说明抓到的是最小化窗口，先恢复窗口：
`ShowWindow(hwnd, 9)`（PowerShell + user32，见会话历史）。

**点按钮（UIA，不抢焦点）**

`find_roots` → `observe_ui(root)` → `search_ui`/`expand_ui` 拿 `@eN` →
`act_ui(stateId, actions:[{action:"press",ref:"@eN"}], expect:{text:"...", timeoutMs:5000})`。
**每次动作后 stateId 会变**，必须重新 observe；拿旧 ref 去按会按到别的东西
（踩过一次：把窗口最小化了）。

**测试素材**

- `target/会议录音 2026-11-05.wav`（7 秒静音以外的正弦）+ 同名 `.txt`（4 行）
- `C:/Users/ADMIN/Videos/Donald Trump & Volodymyr Zelensky’s explosive White House fight IN FULL.mp4`
  （48 MB / 3:59，用户实测用的就是这个）
- 账本在 `{app_root}/stats.jsonl`，`--run` 一次就会写一条，统计屏才有数据。

## 已经踩过的坑（别再踩）

| 坑 | 说明 |
|---|---|
| **`find /` 会挂死** | 从文件系统根扫全盘，卡了 3 小时。找 crate 用 `ls "$USERPROFILE/.cargo/registry/src/"*/gpui-kit-0.9.0`（gpui-kit 的组件在旁边的 `gpui-component-0.9.0` / `gpui-base-0.9.0` 里） |
| **`background_executor().spawn()` 必须 `.detach()`** | 把 Task 丢进 `let _ =` 等于**取消**。`pick_files` 就是这么坏的：对话框从没出现，还让 `picking` 永久卡住 |
| **对话框开关要能归位** | `picking` 只在对话框返回时清；用户取消也必须回一条消息（`Msg::{DirPicked,TranscriptPicked}` 的 path 已是 `Option`） |
| **别扫目录给文稿配对** | 用户明确要求：只有**同一次拖入**里有同名媒体与文稿才配对，不许去目录里找 |
| **UIA ref 过期** | 见上节；旧 ref 会命中别的控件 |
| **exe 被占用** | 重编前先 taskkill |
| **CRLF 资料** | 仓库 `.rs` / `.md` 都是 CRLF；改文件时按原样写回 |
| 改完只在 Windows 跑过 | CI 只在 ubuntu 跑 `cargo test`，跨平台断言用 `join` 构造路径 |
| **不许抢鼠标键盘** | 用户明确要求全程后台。不许 `SetCursorPos` / `mouse_event` / `SendKeys` / `SetForegroundWindow`；启动用 `CreateProcessW + SW_SHOWNOACTIVATE` + `HWND_BOTTOM`，交互用 `PostMessage`，截图用 `PrintWindow` |
| **后台窗口不重绘** | 窗口放底层后 UIA 无障碍树仍更新，DWM 画面却停在最后一帧（`PrintWindow` 抓到旧图）。抓某屏用 `--screen <name>` 启动新实例抓初始帧；`PostMessage` 前补 `WM_ACTIVATE` / `WM_ACTIVATEAPP` 后台窗口才继续吃输入 |

## 设计约束（用户明确要过的）

- 侧栏窄而密：中文 96px（图标 20 + 两字标签），英文按标签实算（`size::sidebar_width`），
  绝不放宽成一排无名字图标。
- 一屏只有一个实心主按钮；状态胶囊用「浅底 + 深墨」，不用实心色块。
- 键盘动作零动画；UI 动效 ≤300ms。
- 页面标题不在画布重复（侧栏已高亮）；顶条只放「返回/切换 · 当前对象名 · 该屏动作」。
- 队列列表贴边（与操作区之间只一条 1px 分隔线），不要卡片框。
- 所有控件必须有 accessible name（也是能 UIA 点的前提）。
- 用户不喜欢：输入框套灰底/阴影、删除按钮常驻、改动前就显示「未保存」/「已保存」、
  列表被卡片框住、空态用虚线框。

## 发版（等用户点头再做）

代码在 `gpui-kit` 分支，`master` 还是旧 Electron 线。发版 = push 分支 → 合 master →
`git tag v2.0.0` → push tag（触发 `.github/workflows/release.yml` 出三平台产物 + 建 Release）。
本机没有 Inno Setup（`ISCC.exe`），**installer 只能由 CI 出**，本地只出便携包。

# OneAsr 2.0.0 交接说明（HANDOFF）

> 这份文件是给**接手的 AI**看的。读完后从「待办」第 2 项接着做，不要重做已完成的。
> 最后更新：字体三档 + 队列去重复状态 已改完、**尚未提交**。

## 一句话现状

OneAsr 已从 Electron / 旧 GPUI 壳重写成**纯 Rust + gpui-kit 0.9.0** 的单一桌面应用，
版本号 **2.0.0**，六屏（队列 / 文稿 / 热词 / 统计 / 设置 / 指南）全部接完、界面文案全双语、
Windows 便携包 64.8 MB 已能打包并跑通一次真实转写。**剩下的是 UI 打磨 + 逐按钮真机点验。**

## 仓库与分支

| 项 | 值 |
|---|---|
| 工作目录 | `D:/OneAsr-gpui-kit`（git worktree，分支 `gpui-kit`） |
| 主仓 | `D:/OneAsr`（`feat/electron-ui` 旧线，**不要动**） |
| 版本 | `Cargo.toml` → 2.0.0（唯一出处） |
| 便携包 | `release/OneAsr_2.0.0_windows_portable.zip`（64.8 MB） |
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
2. 🔄 **去重复状态**（就差最后一点）：
   - ✅ 队列行第二行改成只写事实：`218.8 KB · 0:07`（运行中写阶段名），状态交给右侧胶囊。
   - ✅ 顶条摘要只写非零项：`1 个任务 · 1 待处理`（不再 `· 0 进行中 · 0 完成`）。
   - ❌ **没做完**：选中行的底色 = `ink.accent_soft` = `t.secondary`，而状态胶囊
     （`Tag::secondary()` / 自定义 `raised`）和「文稿 · N 行」按钮的底色**也是同一个色**，
     于是选中行上这些"胶囊"看不见了。**要么**把行选中色改成 `ink.raised` 并让胶囊用
     `ink.surface` + 1px `ink.border`，**要么**给胶囊加边框。改完在选中行上确认三者可分辨。
3. 队列行动作收敛：现在一行有 8 个可点元素（语言 / 分离 / 状态 / 加文稿 / ▶ / 📁 / 🗑 + 整行）。
   目标：行内只留 ▶（或停止）+ 状态胶囊 + 文稿入口；「打开所在文件夹」「删除这一行」收进行尾
   一个 `⋯` 菜单。**「加文稿」现在是跳到文稿屏，标签却写着"加"** —— 改成直接开文件对话框
   （`pick_transcript(id, cx)` 已存在，队列行直接调它）。
4. 破坏性操作加保护：`clear_all` 无确认直接清空、`remove_task` 无撤销。加二段确认或撤销。
5. 语言选择直选：语言 chip 现在是**轮换 11 种**（最坏点 10 次）。改成一次选中的下拉/菜单。
   `oneasr_core::lang::SOURCE_LANGUAGES` 是数据源。
6. 指南屏三张同形 1px 边卡 → 改一条列表 + 分隔线；空态（队列/文稿）去掉 `border_dashed`，
   用 tone step + 大号空态文字。
7. **逐按钮真机点验**（见下节，这是用户最在意的）。发现的每个问题都修掉。
8. 收尾：跑门禁四条 + 重新打包 + 提交（提交信息用 conventional commits + 中文，
   正文写清"为什么"和"验证边界"）。

还没点过的按钮（清单）：清空 / 删行 / 打开所在文件夹 / 停止转写 / 设置保存·放弃·恢复默认·
复制路径 / 模型下载与取消 / 热词新建·导入·保存·改名·删除·删除组 / 指南四个按钮 / 托盘菜单 /
键盘 Tab 顺序与 Esc。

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

## 门禁（四条，一条不能少）

```bash
cd /d/OneAsr-gpui-kit
cargo check --locked --offline --workspace --all-targets      # 0 警告
cargo clippy --locked --offline --workspace --all-targets -- -D warnings
cargo test --locked --offline -p oneasr-core -p oneasr        # 现在 51 passed / 1 ignored
python scripts/verify-i18n.py                                 # 界面文案双语
python scripts/verify-version.py --tag v2.0.0
cargo fmt --all --check
```

- `--offline` **必须带**：本机到 crates.io 的索引经常失败。
- 改 UI 文案后必须同步 `crates/oneasr/src/i18n.rs` 的双语表（`L::X` + `t(L::X)`，
  带参数的写 helper 函数），否则 `verify-i18n.py` 会红。
- 改 `design/tokens.rs` 必须同步 `docs/design/visual.md`。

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

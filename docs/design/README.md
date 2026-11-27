# OneAsr 3.0 设计规格

> 这一套文档是 `gpui-kit` 线（纯 Rust UI，gpui-pre 0.3.12 + gpui-base + gpui-kit 测试层）
> 的**唯一视觉与交互真相**。写代码前先读这里；改这里的数字必须同步改代码里的
> `design/tokens.rs` / `design/motion.rs`，`scripts/verify-motion.py` 会对账。

目录：

| 文件 | 内容 |
| --- | --- |
| `README.md`（本文） | 决策记录、方向选型、与设计 skill 的偏差、工作方式 |
| `visual.md` | 颜色阶梯、字号、间距、圆角、边框与阴影、图标、状态语义、四态、禁止清单 |
| `features.md` | **功能契约（100% 移植清单）**、行为语义、音效设计、不做清单、待确认项 |
| `motion.md` | 动效原则、时长与曲线常量、弹簧预设、签名动效、reduce-motion、门禁 |
| `screens.md` | 信息架构、响应式三档、六个屏幕的逐屏规格（含四态） |
| `architecture.md` | 代码结构、数据流、core 接线、测试与门禁、里程碑、清理清单、发版 |

> **文档状态**：本文四份规格 + `features.md` 是 M0 交付。它们引用的
> `scripts/verify-motion.py`、`design/tokens.rs`、`design/motion.rs` 与
> `gpui_kit::test` 集成测试都属于 **M1/M2 才落地的东西**，现在仓库里还没有。

---

## 1. 决策记录（2026-11-05 拍板）

| # | 问题 | 决定 | 理由 |
| --- | --- | --- | --- |
| 1 | 是否重写引擎 | **不重写**。`crates/oneasr-core` 一行不改 = 引擎、CLI、设置格式、583 个测试全部留住 | 这不等于"养着两条线"。旧线会删；保留 core 是因为它已经是纯 Rust、与 UI 框架无关，重写它等于用一个里程碑换取零收益。**引擎与 UI 分开重写**是这次重构唯一的安全垫 |
| 2 | 用哪一层 | **`gpui-pre` + `gpui-base` 自建设计系统**，`gpui-component` 只在纯行为重的地方按需借用 | 抄它的默认皮肤 = 应用长成 Zed 的样子，且以后改一个圆角都要跟上游打架。纯视觉原语（按钮/chip/开关/面板/分隔控件/提示/数字环等）自己写约 600 行；**文本输入、下拉、选择器的行为直接借 gpui-kit**（IME、光标、选中区、粘贴是硬功夫，不重写） |
| 3 | 关窗到托盘 | **Windows 真隐藏**：应用层从原版 `Window: HasWindowHandle` 取 HWND 调 Win32 `ShowWindowAsync`；macOS / Linux 按 2026-11-12 用户决定保持最小化。不 fork、不 vendor 补丁 | gpui-pre 0.3.12 仍无运行时隐藏窗口的 setter（只有 `WindowOptions.show` 与 `minimize_window()`），但原版 `HasWindowHandle` 给了 HWND；Wayland 协议本身无法 unmap toplevel，三端一致不追 |
| 4 | 视觉方向 | 由 `taste-skill` 的 app-screen 掷出三案，选 **`accent-ladder`**，色相换成产品自己的青，详见 §2 | 长会话、媒体、单人、白天 —— 与这个 style 的适用面完全对上 |
| 5 | 动效规矩 | 接受"键盘动作零动画、UI 动效 ≤300ms、禁原生 ease-in" | 见 `motion.md`；弹簧的收敛时间写成单测断言 |
| 6 | Rust 侧 UI 测试 | 接受，`gpui_kit::test` 进 CI | 四态与焦点顺序变成机器可查，而不是靠人眼看 |
| 7 | 版本与范围 | 新线从 **v3.0.0** 起；**不做 WASM 目标** | WASM 会扩大三端验证面，对桌面应用没有收益 |
| 8 | 旧线去留（本轮追加） | 重构完成后**只维护 `gpui-kit` 这一条线**，`feat/electron-ui` 与 GPUI 旧壳一并删除 | 见 `architecture.md` §6 清理清单 |
| 9 | 契约是什么 | **功能 100% 保留（`features.md` 逐条验收），交互/布局/动效/音效由本次重新设计**，不要求与上一代一致 | 上一代的交互是历史沉淀而不是目标；但它能做的事一件都不能丢。两件事分开后，重写才有自由度 |

未列入拍板、但本文档已经定下的（如有异议在 M1 前提出）：

- 主题：**只有浅色**。深色主题需要一套独立的对比度与状态色验证，不在本次范围。
- 窗口默认尺寸：**1180×760**（当前 860×560 在"侧栏 230 + 列表 + 右栏 384"下只剩 200px 列表，不可用）。
- 字体：**跟随系统 UI 字体**（离线应用，不能下载 webfont；嵌入 CJK 字体会让安装包多出几 MB）。
- 保存模型：**一屏一保存**（设置屏底部粘性栏），沿用 core 的"抽屉会话快照"语义。

---

## 2. 方向选型（可复现）

生成的原始方向表来自 `taste-skill`：

```bash
node <skill>/scripts/draw.mjs --app --kind creator \
  --brief "OneAsr: local offline speech-to-subtitle desktop tool. …" \
  --screens list,settings,detail,analytics --style accent-ladder
# seed 818499171 · drawn 2026-11-04 · kind creator · light
```

掷出的三个候选：`true-black-flat`（深色）、`accent-ladder`（浅色）、`editorial-greeting`（浅色）。

**选 `accent-ladder`**：这个产品是"长时间盯着看、一天开很多次"的工具，不是夜里看的媒体应用，
也不是带问候语的个人主页。`accent-ladder` 的动作是"一个色相只出现在小面积标记上，大面积交给它的
浅色调"——正好解决当前界面的两个毛病：颜色到处都在（按钮、徽标、边框、图表），而没有哪一处
真正承载信息。

### 2.1 相对方向表的三处改动（必须记录）

| 改动 | 原值 | 新值 | 理由 |
| --- | --- | --- | --- |
| 色相 | `#b8336a`（覆盆子，表里明说是紫罗兰的替身） | 青绿阶梯，基准 `#0F766E` | 方向表的 "Its face" 第一条就是"用品牌自己的色相换掉掷出的颜色"。产品 logo 与七年积累的识别度都是青色 |
| 地面色 | `#f9fafb` | `#F7F9F9`（向青的极浅调偏一格） | 方向表 "Its face" 第三条：让页面与浅调读成一家 |
| 字体 | DM Sans | 系统 UI 字体栈 | 见表里同样明写"必须是真正加载成功的字体"。离线桌面应用无法联网拉 Google Fonts；嵌 CJK 字体代价是数 MB。改用平台上真实存在的字体，并把 CJK 回退链写死（`ui_font.rs` 已有） |

### 2.2 "给产品一张脸"（方向表要求的三件事）

- **一句话记号**：产品标记（白底圆角方块上的墨色「1」，横脚是一行字幕）+ 统计热力阶梯。
  原计划的每行波形条 `WaveRail` **未落地**（2026-11-16 评审确认），队列进度目前只走文字百分比；
  要么在后续版本补上，要么把这条从规格里删掉，不能继续拿它当已完成的设计。
- **色相落在主数据上**：队列的进度、统计矩阵的热度、统计的箭头，全用同一支青色；其余一切中性。
- **名字与范围**：侧栏顶部是 logo + `OneAsr` + 版本号（12px 灰），画布标题行是屏幕名 + 一行事实副行。

---

## 3. 与设计 skill 的关系（读了哪几条、没跟哪几条）

| skill | 采纳 | 说明 |
| --- | --- | --- |
| `design-taste-frontend` → `references/app-screens.md` | 全部结构规则：Open plane 外壳、两栏设置、列表与表格对齐、四态、密度三档、无障碍对比度下限 | 这是本次界面骨架的来源。第 13 节的"app screen 放宽清单"逐条照做 |
| `emil-design-eng` | 频率→是否动画的判定、时长表、"exit 快于 enter"、"不从 scale(0) 进场"、`transform/opacity only`、`prefers-reduced-motion` | `motion.md` 每一条都能指回它 |
| `ui-ux-pro-max` | 优先级 1（对比度/键盘/焦点环）、2（目标尺寸与状态反馈）、7（动效时长与 reduced-motion） | 其余类别与本产品无关 |

**反对 app-screens 的一条**：§2.8 说"app screen 没有入场动效"。我们保留**行到达**的 140ms 淡入
（最多 4px 位移），理由是这一行是**内容真的到了**，不淡入会像界面卡了一下。除此之外没有任何
整屏或整块的入场动画——这条限制我们接受。

---

## 4. 工作方式

1. 改视觉 → 先改本文档，再改 `design/tokens.rs`，跑 `verify-motion.py` 与 tokens 单测。
2. 新增一个屏幕 → 先在 `screens.md` 写它的"一个问题 / 主块 / 四态"，再写代码。
3. 修 bug → 修一类不修一个：同形状的位置一起改（队列行、设置面板、统计格子都各有同构位置）。
4. 每个里程碑结束：`cargo check --workspace --all-targets` 0 警告 + 本文档与代码一致。

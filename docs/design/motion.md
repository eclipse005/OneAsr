# 动效规范

> 两条来源：`emil-design-eng`（频率→是否动画→曲线→时长）与 `app-screens.md` §2.8
> （"app screen 没有入场动效；动效是反馈：按下、悬停、焦点、菜单/面板打开、行到达"）。
> 唯一的例外见 §3 末（行到达）。

---

## 1. 决策框架（先问三个问题）

1. **这个动效用户一天看几次？**
   - 上百次（快捷键、Esc、勾选、切换保留）→ **零动画**，立即生效。
   - 几十次（悬停、行内 chip）→ 只做颜色与 1px 变化，**不做位移**。
   - 偶发（浮层、面板、抽屉、对话框）→ 标准动效。
   - 首次/罕见（首次运行、完成提示）→ 允许一次克制的愉悦反馈。
2. **它解释什么？** 空间一致性（浮层从触发点长出来）、状态变化（进行中→完成）、反馈（按下了）、
   避免突兀（内容真的到了）。答不上来就别加。
3. **它在动什么？** 只允许 `transform` / `opacity` / 颜色（gpui 侧等价物：`scale`、`opacity`、
   `bg`、`border_color`）。**禁止逐帧改布局属性**（宽、高、内外边距）——那会每帧重排。

---

## 2. 常量（`design/motion.rs`，唯一出处）

### 2.1 时长

| token | 值 | 用途 |
| --- | --- | --- |
| `DUR_KEYBOARD` | **0 ms** | 键盘触发的状态切换（见 §1） |
| `DUR_MICRO` | 120 ms | 按下 `scale(0.97)`、悬停底色、chip 切换 |
| `DUR_ROW_LEAVE` | 120 ms | 行离开（比进入快） |
| `DUR_ROW_ENTER` | 140 ms | 行到达（淡入 + 4px 上移） |
| `DUR_TOOLTIP` | 160 ms | 提示气泡（**仅第一个**有延时 400ms，之后的同类气泡 0 延时且跳过动画） |
| `DUR_POPOVER` | 180 ms | 下拉、菜单、选择器、日期行 |
| `DUR_LAYER` | 240 ms | 右栏滑出、sheet、设置分区切页 |
| `DUR_DIALOG` | 260 ms | **仅**破坏性确认（删除全部、清空） |

统计屏的模块错开另有一个步长 `STAGGER_STATS` = 20 ms；它不是独立时长，叠在
180 ms 的进场之内（最多 4 步 = 80 ms），总时长仍 ≤ 300 ms。

上限 **300ms**。超过就是错，不是风格。

### 2.2 曲线

| token | 值 | 用途 |
| --- | --- | --- |
| `EASE_OUT` | `cubic-bezier(0.23, 1, 0.32, 1)` | 进场与所有反馈（起步就动，读起来快） |
| `EASE_IN_OUT` | `cubic-bezier(0.77, 0, 0.175, 1)` | 屏内位置移动（就地变形、指示器滑动） |
| `EASE_LAYER` | `cubic-bezier(0.32, 0.72, 0, 1)` | 面板/抽屉滑出滑入（iOS sheet 曲线） |

- **禁止原生 `ease-in`**：起步迟滞，恰好发生在用户注意力最集中的时刻，读起来像卡。
- 禁止对属性用 `linear`，除非它是**持续运动**（进度条填充、下载百分比）——那种就应该是线性的。
- 曲线在 `motion.rs` 里只有这三个常量 + 一个 `bezier(x1,y1,x2,y2)` 采样函数，业务代码不得内联。

### 2.3 弹簧（gpui-pre 0.3 自带 `SpringConfig` / `SpringAnimation`）

物理弹簧用于两件事：**可被打断的跟随**（指针、波形指针）与**许可能保持速度的切换**。
CSS 式时长动画一旦被打断就从头再来，弹簧不会。

| 预设 | `(stiffness, damping, mass)` | 阻尼比 ζ | 感知落定（ε=1%） | 用途 |
| --- | --- | --- | --- | --- |
| `SPRING_FOLLOW` | `(420, 38, 1.0)` | 0.93 | 242 ms | 指针跟随、波形播放位、悬停鼓包平滑 |
| `SPRING_POP` | `(600, 42, 1.0)` | 0.86 | 219 ms | 浮层进出（可与 `EASE_OUT` 二选一，同一控件只用一种） |
| `SPRING_NAV` | `(520, 34, 1.0)` | 0.75 | 271 ms | 导航/分段控件的指示器滑动 |

- `ζ` 都在 0.75–0.95：**有重叠、不回弹**。UI 里禁止 `bounce`（播放/收藏这类罕见装饰除外）。
- 弹簧参数用 `SpringConfig::new()` 定义，落定时间用 `SpringConfig::settle_time()` 在单测里断言 ≤ 300ms。
- 每个弹簧都用 `SpringAnimation::step(dt)` 推进，**不得**用固定时长的 `with_animation` 假装弹簧。

---

## 3. 交互 → 动效映射

| 交互 | 频率 | 动效 | 参数 |
| --- | --- | --- | --- |
| 按钮按下 | 极高 | `scale(0.97)` | `DUR_MICRO` / `EASE_OUT`；`:hover` 只变底色 |
| 按钮悬停 | 极高 | 底色 `surface → raised` | `DUR_MICRO` / 颜色插值 |
| 行悬停 | 高 | 底色 `surface → raised`，不位移 | `DUR_MICRO` |
| 行选中 | 中 | 底色 `surface → accent-soft` | `DUR_MICRO` |
| 行到达 | 中 | `opacity 0→1` + `translateY(4px)→0` | `DUR_ROW_ENTER` / `EASE_OUT`，同一批最多错开 30ms |
| 行离开 | 中 | `opacity 1→0` | `DUR_ROW_LEAVE`（比进入快） |
| 下拉 / 菜单 | 中 | `scale(0.96)→1` + `opacity`，**从触发点**长出来（`transform-origin` = 触发控件的角） | `DUR_POPOVER` / `EASE_OUT` |
| 选择器的选中指示 | 中 | 指示块滑动到新位置 | `SPRING_NAV` |
| 提示气泡 | 高 | 首个：延时 400ms + `DUR_TOOLTIP` 淡入；后续同类：0 延时、跳过动画 | — |
| 右栏滑出 / sheet | 低 | `translateX(16px)→0` + `opacity` | `DUR_LAYER` / `EASE_LAYER` |
| 内容屏切换 | 中 | 只淡入，不位移 | `DUR_LAYER` / `EASE_OUT` |
| 设置分区切页 | 中 | 只淡入，不位移 | `DUR_LAYER` / `EASE_OUT` |
| 统计卡片进场 | 低 | 淡入 + 20ms 错开（最多 4 步） | 180ms（`DUR_POPOVER`）+ `STAGGER_STATS` / `EASE_OUT` |
| 统计柱子 / 热力图 | 低 | 柱高从 0 长到值，热力格整体淡入 | `DUR_LAYER` / `EASE_OUT`；reduce-motion 直接终态 |
| 模态对话框 | 低 | 中心 `scale(0.97)→1` + `opacity`（**不用**抽屉曲线，不用 origin） | `DUR_DIALOG` / `EASE_OUT` |
| 破坏性确认出现 | 罕见 | 同上，但按钮不做额外动效 | `DUR_DIALOG` |
| 队列/KPI 数字变化 | 中 | 数字直接替换，**不做滚动计数** | 0 |
| 进度条 / 下载百分比 | 持续 | 线性的宽度变化（进度是信息） | `linear` |
| 统计格子悬停 | 高 | 该格描边 `accent` 1px + 同行同列不变 | `DUR_MICRO` |
| 完成提示（罕见） | 罕见 | 状态栏一句"已保存 · 12 个任务"，一次淡入 | `DUR_ROW_ENTER` |
| 首次运行引导 | 罕见 | 无入场动画；它是屏幕，不是弹窗 | 0 |

**永远不做**：整屏位移/缩放入场、卡片依次飞入后停不住、数字滚动、光晕呼吸、无限循环的装饰动画。
内容屏切换只允许一次 240ms 淡入（不位移）；统计屏的数据可视化只允许一次进场，
不做循环，也不在数据刷新时重复播放。

### 3.1 统计屏的数据进场

统计屏（`ui/stats.rs`）的卡片、柱子和热力图是一次性数据可视化，不是每次数据变化的
过渡。规则：

- **卡片**：`with_animation` 淡入，`DUR_POPOVER` 180ms + 每组错开 `STAGGER_STATS`
  （20ms，最多 4 步），总时长 ≤ 260ms；reduce-motion 直接终态。
- **柱子**：高度从 0 长到数据值（30 天趋势、按月、按星期）。柱子只在屏幕首次挂载
  时进场；数据刷新时同一个 `ElementId` 不重播。
- **热力图**：365 个格子整体淡入，不逐格错开——逐格错开会一次排 365 个动画帧。
- **数字**：仍然不做滚动计数（§3）。统计项的"动"是卡片与图形的进场，不是数字。
- **悬停**：KPI 卡只换 1px 边框，柱子只换填充色，分布轴的月份/星期可悬停看精确值；
  不位移、不缩放。
- **无障碍**：柱子与热力格都有 `aria_label`；月份/星期的悬停卡只是补充，不是唯一信息。

来源：gpui-kit 官方 **Animation Guide**（<https://gpui-kit.com/docs/animation>）。
它把动效分成三层：GPUI 的 `with_animation`（固定播放，自动尊重 `App::reduce_motion`）、
Base motion（可重定向的 spring/transition/presence）与组件主题的 motion tokens。
统计屏是一次性固定播放，所以用第一层；可被第二次点击打断的选择器才用第二层。

---

## 4. 签名动效：`WaveRail`（每行的波形条）

这是产品自己的元素，规则要写死，否则它会变成装饰：

1. **数据必须真实**：高度来自 core 的 VAD 分段（每段的 RMS 或时长），没有分段数据时画一条 1px
   水平细线，**不画随机波形**。
2. **三态**：
   - 未开始：`control` 色静态波形，高 20px，密度按媒体时长归一。
   - 进行中：已播放部分 `accent` 填充，未播放 `accent-track`；位置指针是 1px `accent-ink` 竖线。
   - 完成：120ms 内淡出到 1px `rule` 细线（让行回到"文字为主"的静止状态）。
3. **帧率与代价**：波形位图只在尺寸变化时重建（缓存），每帧只移动指针；指针用 `SPRING_FOLLOW`
   推进（`step(dt)`），避免进度事件的抖动直接传到屏幕上。
4. **无障碍**：波形条不是唯一的进度通道，必须有文字百分比（屏幕阅读器读文字）。
5. **reduce-motion**：指针直接落位（无弹簧、无补间），填充仍按真实进度更新。

---

## 5. 减少动效（reduce-motion）

- 读 `App::reduce_motion()`（gpui-pre 自带，系统设置变化时自动更新）；`with_animation` 默认尊重它。
- 开启后：**所有位移与缩放归零**，保留 `opacity` 与颜色过渡（120ms）。行到达只淡入；面板瞬间出现；
  波形指针直接落位；进度填充照常。
- 这条不是可选优化：动效会让人前庭不适，必须可关。
- 验收：M2 要在三个平台各切一次系统"减少动态效果"，截图对比（位移为 0、内容不丢）。

---

## 6. 门禁（两道，都会红）

### 6.1 Rust 单测（`design/motion.rs`）

1. 每个 `DUR_*`（除 `DUR_KEYBOARD`）≤ 300ms。
2. 每个 `SPRING_*` 的 `settle_time(epsilon=0.01)` ≤ 300ms。
3. 三条曲线在 t∈[0,1] 上单调不减，且 t=0→0、t=1→1（数值采样，容差 1e-3）。
4. 常量与 `docs/design/motion.md` §2 的表格**逐行同名同值**（解析 markdown 表格对比）。

**断骨验证**：把 `DUR_LAYER` 改成 420、把 `SPRING_POP` 的 damping 改成 8（回弹），两处都必须让测试变红。

### 6.2 `scripts/verify-motion.py`

- 读 `crates/oneasr/src/design/motion.rs` 与本文档 §2，双向核对（代码多一个常量、文档少一行，都算失败）。
- 扫描 `crates/oneasr/src/{screens,components,primitives}`：出现 `ease_in(`、`cubic_bezier(` 字面量、
  或裸写的毫秒数（`Duration::from_millis`）即失败——业务代码只能引用 `motion::` 的常量。
- 输出编码沿用 `_verify_common.py`；读不到文件按失败处理，不按通过放行（沿用 `verify-i18n.py` 的规矩）。

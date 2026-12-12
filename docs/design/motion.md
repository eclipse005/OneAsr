# 动效常量

界面怎么动，以 `crates/oneasr/src/ui/` 为准。本文只锁 `crates/oneasr/src/design/motion.rs` 里的常量。`scripts/verify-motion.py` 核对下面 §2.1 的时长、§2.2 的延迟与代码同名同值，§2.3 的曲线与弹簧必须在本文出现（值由 `motion.rs` 的单测守）。

颜色、字号、间距在 `design/tokens.rs`，不在这里。

## 2. 常量

### 2.1 时长

| token | 值 | 现在用在 |
| --- | --- | --- |
| `DUR_MICRO` | 120 ms | 状态栏普通通知淡入；导航选中底色淡入；耗时卡淡入；队列从空态切到有任务时整块淡入；参考线读数淡入 |
| `DUR_EXIT` | 100 ms | 状态栏通知与撤销条的淡出（`Presence`） |
| `DUR_POPOVER` | 180 ms | 状态栏撤销条淡入；统计卡片进场；分段控件（设置页与模型卡「原版 / 量化」共用）的选中块滑动 |
| `DUR_LAYER` | 240 ms | 统计柱、趋势、热力图一次性淡入；队列行完成 / 新加入的高亮淡出；进度条数值补间的默认时长 |
| `DUR_FLY` | 400 ms | 跨区飞行（热词牌从输入框飞入词流）与浮层滑入共用同一时长档 |

统计卡片的错开是 `STAGGER_STATS` = 20 ms，叠在 `DUR_POPOVER` 上，最多 4 步。三条进场 `DUR_*` 各自不超过 300 ms，退场比进场最短的一档还短（`DUR_EXIT` < 其余三档）：进场值得看一眼，退场拖长只会挡住后面该出现的内容。

### 2.2 延迟

延迟不是时长：它决定"什么时候开始"，而不是"用多久变完"，所以不归 300 ms 的动画上限管（`motion.rs` 的上限单测只跑 `DUR_*`）。延迟必须长于所有进场时长，否则等于没有延迟。

| token | 值 | 现在用在 |
| --- | --- | --- |
| `DELAY_HOVER_OPEN` | 400 ms | 所有 `HoverCard` 的打开延迟：队列行错误卡、耗时卡、模型信息卡、统计热力图格子 |
| `DELAY_HOVER_CLOSE` | 100 ms | 同一批卡片的关闭延迟 |
| `STAGGER_FLY` | 60 ms | 热词牌批量飞行的起飞间隔：逐词错开数帧，一个个地飞 |
| `STAGGER_FLY_BUDGET` | 1200 ms | 热词飞行起飞窗口总预算：词再多只压缩间隔（最后一个词的延迟不超过它），间隔仍随词序严格递增，不压平 |

悬停延迟不要复用 `DUR_*`：它们当初混用（120 / 180 ms）时，鼠标纵向扫过一列行，卡片会一个接一个弹出来又消失，看起来像闪烁。

"预热"（刚关掉一张卡后 300 ms 内，下一张按 0 延迟打开）暂未实现：gpui-kit 的 `HoverCard` 在**渲染时**把 `open_delay` 快照进内部状态（`HoverCardState::sync`），指针进入触发点时用的还是上一帧的值，按"距上次关闭多久"算出来的延迟会滞留（该按 0 时仍是 400 ms，或反过来），而这种时延不可控的卡片比没有预热更糟。

### 2.3 曲线

| token | 值 | 用途 |
| --- | --- | --- |
| `EASE_OUT` | `cubic-bezier(0.23, 1, 0.32, 1)` | `motion::enter`、`motion::enter_after` 的唯一曲线（退场曲线走官方 `Easing::EaseIn`） |

进场用 ease-out（先快后慢，像"落地"），退场用 ease-in（先慢后快，读完最后一眼才消失）。

### 2.4 弹簧

| token | 值（刚度, 阻尼, 质量） | 用途 |
| --- | --- | --- |
| `spring_snappy()` | 官方 Spring（response 275ms，阻尼比 0.62，约 9% 过冲） | 分段控件选中块、侧栏魔法药丸、向导步骤胶囊、状态栏引擎浮层选中框：滑过去再回弹半步 |

弹簧走 gpui-base 官方 `spring()`（策略由 `spring_snappy()` 给出），不再维护自研解析解：静止时零帧请求、打断保留速度、reduce-motion 由官方按 `cx` 接管。活跃状态灯的呼吸周期也留在 `motion.rs` 内部（`PULSE_PERIOD`），不进 `DUR_*` 表：它不是一次性的进场/退场，不适用 300 ms 上限。

## 3. 动效形态

常量之外，`motion.rs` 提供 `enter` / `enter_after`、`Tween`、`Presence`，以及连续的 `Spring` 与 `pulse()`。**UI 层只许用这些入口**，不要在渲染代码里自己算时间差或写曲线。

### 3.1 `enter(duration)` / `enter_after(duration, delay)`

一次性进场，交给 gpui 的 `with_animation`。元素按 **ElementId** 记起始时刻，所以：

- 同一个 ID 只播一次。想让动画重播，就得让元素换 ID（导航选中项的 `nav-{id}-on`、下载频道的 `status-channel-{name}` 都是这个道理）。
- 持续刷新的内容（下载百分比）必须复用稳定 ID，否则每次刷新都会从 0 淡入，看起来一闪一闪。

`enter_when(duration, animate)` / `enter_after_when(duration, delay, animate)` 是同一件事的“按需”版本：`animate` 为假时换成 `instant()`（1 ms），元素照样包在 `with_animation` 里。统计页靠它在“这一次不播”时保留元素状态，而不是把元素卸下来——卸下再挂就是一个全新的起始时刻，下一帧会从 0 淡入。

### 3.2 `Tween`

连续量的插值，可打断：

```rust
let mut tween = Tween::with_duration(current, now, DUR_POPOVER);
tween.retarget(target, now);      // 从当前采样值继续，不从旧端点重来
if tween.is_running(now) { window.request_animation_frame(); }
```

- 目标变了就从**当前采样值**重新起步，进度条不会回退，选中块不会先跳回起点。
- 默认时长 `DUR_LAYER`（进度数值），分段控件的选中块显式传 `DUR_POPOVER`。
- `dur` 是**请求**时长：真正动不动、走多久，由采样那一刻的动效开关决定。所以用户在滑块滑到一半把动效关掉，它会立刻落到终值，而不是把这一趋走完。
- `value(now)` 的 `now` 由调用方传（渲染侧用 `cx.background_executor().now()`）：测试可以注入假时钟，不与内部时钟打架。
- **只有还在补间时才请求下一帧**，静止或空闲时一帧都不排。

### 3.3 官方 `spring()` / `pulse()`

```rust
let p = spring("nav-pill-asr", selected as f32, motion::spring_snappy(), window, cx);
```

- 物理弹簧：目标中途变更保留当前速度继续，不会从旧端点重来；落定后不排帧。
- `reduce_motion()` 时官方实现直接落到终值，不需要调用方分支。
- `pulse()` 是正弦的 `0 → 1 → 0` easing（`repeat()`），用于活跃任务灯；关掉动效时换成静态中点且 `instant()`，GPUI 的 reduce-motion 分支不会把循环动画冻结在 0。

### 3.4 `Presence<T>`

退场。gpui 的元素没有卸载动画——元素一从树里拿掉就没了，`with_animation` 也不会为"消失"补帧。所以退场只能由调用方把上一帧的值留着：

```rust
presence.update(next_value, now, motion::exit_hold());   // 每帧喂一次
let shown = presence.visible(now);                        // 含退场中的旧值
let alpha = presence.opacity(now);                        // 在场 1，退场 1→0
if presence.is_exiting(now) { window.request_animation_frame(); }
```

`exit_hold()` 就是 `DUR_EXIT`（关掉动效时是 0：什么也不留）。退场中的那一条不要再画按钮——点下去已经没有对应动作了。

## 4. 减少动态效果

三态设置 `motion`（`system` / `on` / `off`，见 `oneasr-core/src/settings.rs`）加上系统偏好，算出一个布尔值，由 `motion::set_reduce_motion` 一处写进静态量与 gpui 的 `App::reduce_motion`。

关掉之后：

- `enter` / `enter_after` 返回 **1 ms** 的动画，不是 0——gpui 拿时长做除数，0 会算出 NaN，也不该在这里留一个"除零"的坑。`enter_when` / `enter_after_when` 的“这一次不播”档也是这同一个 1 ms（`motion::instant()`），并且丢掉错开的延迟：留延迟的话元素会先隐身几十毫秒再出现。
- `Tween` 直接把采样值短路到终值（时长是 0，不做插值）；`Spring` 同理，`value`/`velocity` 立刻到终值/0，`is_running` 为假。
- `pulse()` 不再循环，换成静态中点且不排帧。
- `exit_hold()` 是 0，`Presence` 不保留旧值，退场那一段根本不播。

系统偏好的读法在 `design/motion_pref.rs`：Windows 用 `SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION)`，macOS 用 `NSWorkspace.accessibilityDisplayShouldReduceMotion`，Linux 调 `gsettings get org.gnome.desktop.interface enable-animations`。**读不到一律返回 `None`，按"动效开着"处理**：猜错的方向不能是让人忽然失去所有动效。

## 接到界面上的地方

- 状态栏通知淡入、退场淡出。同一下载频道复用稳定动画 ID，百分比更新不重新从 0 淡入；撤销条与通知被清掉时按 `Presence` 再留 `DUR_EXIT` 淡出。
- 分段控件（`ui/segmented.rs`，设置页 `seg2` / `seg3` 与模型卡的「原版 / 量化」共用）：容器 + 绝对定位的选中块 + 上面的文字格子，选中块的位置在格子之间用官方 `spring`（`motion::spring_snappy()`）滑动。格子宽度由文案决定，所以位置和宽度是 **换算不出来的**，只能由 `on_children_prepainted` 量出来；量到变化时补一帧。内外圆角按设计指南取 `inner = outer − gap`，选中块与容器同一个轮廓。模型卡给每一格传一个「已下载」标记：那一格末尾常驻 12 px 槽位，标记出现/消失都 **不改格子宽度**，所以下载完成不会让选中块跟着跳。
- 侧栏导航（`ui/chrome.rs`）：`TOP` / `BOTTOM` 各挂一枚绝对定位的 `nav-magic-pill`，用官方 `spring`（`motion::spring_snappy()`）在同一组内纵向滑行；跨组切换时新组的药丸按 `DUR_MICRO` 淡入。行几何由 `on_children_prepainted` 量出，只改药丸的 `top` / `height`，不改行布局。
- 切屏（`ui/mod.rs`）：内容容器按屏幕身份用 `DUR_MICRO` 淡入，并用 `relative().top` 做 5px → 0 的落位；`top` 不占 Taffy 布局流，静止与关动效时归零。
- 首启向导（`ui/setup.rs`）：每一步内容按步号用 `DUR_POPOVER` 淡入并上移 8px → 0；底部步骤胶囊宽 6 ↔ 22 px 用官方 `spring`（`motion::spring_snappy()`）平滑伸缩。
- 队列运行中（`ui/queue.rs`）：媒体格里的三根 2.5px 均衡器柱与状态点用 `pulse()` 呼吸；关掉动效时保留可见的中间亮度。
- 统计图（`ui/stats.rs`）：趋势柱与分布柱用 `DUR_LAYER` 的 `enter_when` 从基线向上长出，不再只是原地淡入。
- 统计卡片按组错开淡入（`DUR_POPOVER` + `STAGGER_STATS`），柱状图、趋势、热力图整张淡入（`DUR_LAYER`）。**只在数据变了之后重新挂载（切回这一页）时播一次**：gpui 的元素状态不跨挂载保留（每帧结束 `Frame::finish` 只把这一帧访问过的状态交给下一帧，`next_frame.clear()` 随后清掉其余），切到别的页再回来必然是一次全新挂载——把数据指纹写进动画 ID 拦不住重播，得由挂载之外的应用状态记住「上次给哪份指纹播过」（`app/stats.rs` 的 `EntranceMemo`）。元素自身**永远**包在 `with_animation` 里（`motion::enter_after_when`：不播的那几帧只把时长换成 1 ms，不换 ID、也不卸载），`AnimationState::start` 因此一直保留：正看着这一页时数据变了不会重播（起始时刻还是旧的），也就不会整页闪一下。指纹变了之后的 `DUR_POPOVER + STAGGER_STATS × 4` 之内仍然按完整时长算，否则期间任何一次重渲染（进度补间、悬停图表、改窗口尺寸）都会把时长掉到 1 ms，已经过的时长立刻超过它，淡入会在一帧内跳到终值。
- 引导向导选择类卡片（语言步、时间轴步）：选中态由滑动选框表达（`ui/motion/frame.rs`，与模型页同一机制：量测卡片位置、四通道 `spring_snappy()` 跟随、卡面不再自绘选中色），选框首帧量到直接落位、不飞入。
- 引导向导 ASR 步置顶卡：换模型时内容原地淡入+上移 8px（动画键带基础卡 id，切规格不重播），外层高度随实测卡高弹簧（选项行数随模型能力 0–3 行变化），下方「更多」按钮与网格滑行而非跳变。
- 队列行在**刚完成**或**刚加进来**时高亮一次：行内绝对定位的一层 `accent_soft` 用 `DUR_LAYER` 淡出，不占布局、不改行的元素路径（行上挂着点击、右键菜单与焦点）。判定看 `Task::status_changed_at` / `added_at` 两个时间戳（`ui/queue.rs` 的 `row_highlight`），**不许只靠元素 ID**：队列是虚拟列表，行滚出视口就卸载，滚回来重新挂载时 `with_animation` 会从 0 重播。启动时从 `index.json` 恢复的行没有这两个时间戳，所以不会整列闪一下。
- 耗时卡淡入。模型卡没有位移动画；队列行除完成 / 加入高亮外，拖入新建的行有落位飞行（见下条），行上其余反馈只用悬停延迟。
- 拖入文件落位飞行（`ui/motion/drop_fly.rs`）：松手落点在 `on_drag_move` 时 latch（`on_drop` 拿不到坐标）、新建 task id 由 `add_paths` 的 effects 带出；ghost 是「40px 媒体格＋文件名」的小卡（不克隆整行——行挂着点击/菜单/焦点），位置吃 `fly_progress` 弹簧过冲、宽高走钳过的 ease-out，从落点小卡撑到整行矩形，落位帧与真行同帧交接（真行飞行期 `opacity(0)` 保盒子、虚拟列表不跳）。终点每帧由行根部 `on_prepaint` 重测，不存死（队列会滚到底、是虚拟列表）；状态住 `OneAsrApp.drop_fly` 字段而非 keyed state——登记发生在 drop 事件处理里，`use_keyed_state` 要绘制阶段上下文会 panic。逐帧申请同样只能放在 ghost 容器的 `on_prepaint` 里。`DUR_FLY` 同一口墙钟、批量错峰上限 `MAX_GHOSTS=8`，reduce-motion 不建飞行；文件选择框添加没有落点、不起飞。
- 队列从空态切到有任务：整块内容换了一个挂载点，按 `DUR_MICRO` 淡入一次；空态分支不挂动画。行内的进度条读 `app.displayed_fraction(cx)`（`Tween` 平滑后的比例），与详情面板、状态栏同一条数据，不再自己取原始进度。
- 文稿参考线：**悬停**与拖动都显示读数（悬停同样走 `motion::enter(DUR_MICRO)` 的淡入），读数是绝对定位在表头带里的一枚标签——它在行 1 之上，永远不会盖住第一行正文。抓取柄、线宽、行框描边都是静态的，只有颜色随悬停 / 拖动切换：状态不改几何（`docs/lessons.md` §1）。
- 热词飞行（`ui/motion/fly.rs`）：新词牌从输入框逐个（间隔 `STAGGER_FLY`，整批窗口不超过 `STAGGER_FLY_BUDGET`）弹簧飞进词流里各自的位置。飞行有一口统一的墙钟：ghost 的位置（`fly_progress` 终点归一化为精确 1.0）、真实词牌的隐身窗（渲染期 `chip_hidden`：飞行中、排队中、以及刚出现未被量测登记的新词牌都隐身）与落位交接用同一个 `started + DUR_FLY` 判定，同一帧交接不跳格；更早的做法是 ghost 自带 `with_animation` 时钟 + 落位首帧先亮一帧的「闪一下」，不要回退。ghost 内层与真实词牌同形（含删除钮图标，只不挂事件），全程不透明，从输入框原地出发。
- 外部文件拖入遮罩（`ui/mod.rs` 的 `drop_overlay`）：根部一层绝对定位暗幕（`accent_soft` 半透明）＋居中 pill（下载图标＋「松开以添加文件」）。入场走 `spring_pop_animation()`（上移 8px＋淡入），退场走官方 `Presence`（`exit_hold()` 100ms 淡出后卸载，空闲不挂载）；空态卡不再挂 `drag_over` 高亮，拖入反馈只归这一处。遮罩全是绝对定位层，拖入前后根布局包围盒不变（`tests_ui` 钉死）。
- 导航只有**新选中**的那一项播一次底色淡入（`bg` → `accent_soft`），未选中项不挂动画；同一组内的选中变化另由魔法药丸用弹簧滑行，跨组换到新组时药丸重新淡入。

`crates/oneasr/src/ui` 里不要写 `Duration::from_millis`、`ease_in(`、`cubic_bezier(`。时长和曲线从 `motion.rs` 取。

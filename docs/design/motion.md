# OneAsr 动效

## 1. 设计原则与官方依据

遵循 [GPUI Kit Design Guides §Motion](https://gpui-kit.com/docs/design-guides.md#motion)。动效用来解释变化，例如选中了哪一项、浮层从哪里展开、热词落到了哪里。静止画面也要能读懂状态，不给所有组件默认加动效。

`gpui-base` 管采样、打断和生命周期。主题 `MotionTokens` 提供通用策略，`crates/oneasr/src/design/motion.rs` 集中产品参数并封装官方原语。每个独立变化的值用稳定的 ID，改向从当前位置继续。

## 2. 动效常量与弹簧策略

### 2.1 通用主题令牌

通过 `cx.theme().motion_tokens()` 读取，以下是默认值。业务代码直接用令牌，不复制数值。

- 时长分为 `duration_fast`（120 ms）、`duration_normal`（180 ms）和 `duration_slow`（280 ms）。
- 进场、退场、移动分别用 `easing_enter`、`easing_exit`、`easing_move`。
- 控件和位移弹簧取 `spring_control`、`spring_move`。滑入距离取 `distance_short` 或 `distance_medium`，由 `slide_offset` 换算成像素。

### 2.2 OneAsr 产品专属常量

| 常量 | 时长 | 用途 |
| --- | ---: | --- |
| `DUR_EXIT` | 100 ms | 浮层退场 |
| `DUR_LAYER` | 240 ms | 统计图表生长/淡入、队列行事件高亮消退、剩余时间数字滚动 |
| `DUR_FLY` | 400 ms | 单枚热词牌飞行 |
| `DELAY_HOVER_OPEN` | 400 ms | 悬停后等待打开 |
| `DELAY_HOVER_CLOSE` | 100 ms | 移出后等待关闭 |
| `STAGGER_STATS` | 20 ms | 统计项依次进场的间隔 |
| `STAGGER_FLY` | 60 ms | 相邻热词牌的默认起飞间隔 |
| `STAGGER_FLY_BUDGET` | 1200 ms | 首末两枚词牌起飞的最大时间差 |
| `PULSE_PERIOD` | 1200 ms | 均衡器循环周期与字体下载等待弧旋转周期 |
| `DUR_FONT_RING_COMPLETE` | 420 ms | 内置字体下载完成后圆环合拢并过渡到对勾 |

### 2.3 弹簧混合策略

按目标值的单位确定停止容差。归一化进度和索引用 `0.001`，像素选框、胶囊和有界高度用 `0.1`，避免亚像素尾差持续请求帧。

- 普通控件用 `spring_control`。有界高度用 `spring_bounded_px`，沿用主题位移弹簧的响应时间，以临界阻尼避免越界。
- 归一化或按索引滑动的指示器用 `spring_snappy`，像素选框和胶囊用 `spring_snappy_px`，允许轻微回弹。
- 浮层统一用 `spring_overlay`（响应时间 210 ms，阻尼比 ζ = 0.76，约 2.5% 过冲）。像素位移用 `spring_overlay_px`，停止容差为 0.1 px。引擎面板从下方滑入，语言、历史导出、拖放提示、标尺读数与搜索卡从上方滑入。
- 拖拽时用 `.with_travel(false)` 直接跟手。文稿引导线单独采用半像素容差。

## 3. 场景 → 官方原语选型表

| 场景 | 原语 | 使用约定 |
| --- | --- | --- |
| 数字滚动、状态渐变 | `transition` | 同一目标持续采样，更新时从当前值接续 |
| 虚拟列表持续选中 | `TransitionState` | 状态跟随业务条目，跨行元素重挂保留 |
| 选框、胶囊、展开高度 | `spring` | 几何分量独立采样，首次量到直接落位 |
| 浮层开合 | `Presence`、`spring` | `presence_sample` 控制透明度和挂载，`overlay_slide_offset` 独立控制位移 |
| 一次性进场、延迟进场 | `Sequence` | 用 `enter_progress` 或 `enter_after_progress` 读取进度 |
| 统计项依次出现 | `Stagger` | 按顺序计算各项延迟 |
| 事件高亮 | `Timing` | 根据事件已过去的时间采样 |
| 均衡器循环 | `animate_keyframes` | 仅由 `design/motion.rs` 门面 `equalizer_phase` 调用（各柱共享相位，按偏移取波形）；UI 目录禁止直接调用 |
| 任务进度条 | `Progress` | 传入真实百分比，由组件做唯一一次补间，业务层禁止重复补间 |

锁定的 `gpui-base 0.13.0` 在反向首帧用传入的缓动重采上一段。`presence_sample` 用 `phase-direction` 记录前一方向。改向帧沿用上一段缓动，时长取新段，避免位置跳变。后续帧使用新方向的缓动。

`ui/motion/frame.rs` 量测卡片并驱动选框的横纵位置和宽高。`rolling.rs` 按字符位置逐位滚动数字。`fly.rs` 量测起终点、安排起飞并绘制飞行中的词牌。轨迹与真实词牌的显隐共用起飞时间，`fly_progress` 保证交接帧精确落位。

## 4. 生命周期、虚拟列表与退场交互边界

队列和历史详情在切换条目时原位更新，不淡入或滑动，仅在空选、单选、多选模式切换时让内容不透明度从 72% 恢复到 100%，底色和边框保持不变。

逻辑关闭时立即撤掉点击、键盘处理、焦点和控件角色（如 `Role::Button`、`Role::Group`），并撤掉遮挡点击的 `.occlude()`，退场期间只保留绘制。静止后停止请求动画帧。

每帧在判断是否挂载前采样 `overlay_slide_offset`，关闭时目标是带方向的偏移量，打开时目标为零。中途反向保留位置和速度。减少动态效果时直接到达目标。

历史导出浮层（`ui/history.rs`）与倍速浮层（`ui/subtitle_style.rs`）同样遵守这条边界：打开态才挂活动 Popover/交互胶囊（焦点、`Role::Dialog`/`Role::Group`/`Role::Button`、`.occlude()` 只在打开态挂载），逻辑关闭当帧立即卸载活动层，不再遮挡或拦截底层点击；退场期间只按最后一次快照画纯绘制影子（只留 disabled 标记、角色已卸载、零 hitbox），退场播完清理快照。历史导出活动层卸载时由应用层延迟把焦点还给打开前的目标（不在树里则回历史列表）。

切页正文（`ui/mod.rs`）只做 `0→1` 短淡入（`duration_fast`），没有位移或亮跳，且**每个页面每次应用会话只首次进入播放一次**：`app` 层 `ScreenEntrance` 记录已访问页面集合与当前正在播放的首次进场，进行中的首次进场不会被下一帧 render 提前掐断，回访首帧直接 `opacity = 1.0`；统计页继续由自身 `EntranceMemo` 与错峰独立管理，不叠壳层淡入；减少动态时直接落位。

侧栏（`ui/chrome.rs`）手动收起/展开时，宽度弹簧 `progress`（0=展开、1=收起）同时驱动文字渐变：文字不透明度取 `(0.5 - progress) * 2` 的 `0..1` 钳制（展开后半程渐显、收起反向渐隐），包在 `overflow_hidden` + `whitespace_nowrap` 的裁切盒里，完全收起（`progress >= 1.0`）后才卸载文字节点；图标保持固定命中区，快速反向复用同一 `spring("sidebar-width")` 的位置与速度，文字透明度只读当前弹簧位置而无跳变。药丸位移继续使用 `spring_snappy()`（索引容差 `0.001`），不改成像素容差。

`ui/menu.rs` 在窗口根层绘制唯一的活动菜单。右键菜单和下拉菜单用短距离弹簧进场，透明度按 `duration_fast` 变化。鼠标和键盘共用一个高亮胶囊，首次选中直接落在量测行上，换行用 `spring_snappy_px` 移动并调整高度，危险操作的底色按 `duration_fast` 渐变。关闭时立即卸载 `popup-menu`，恢复焦点，仅保留无交互的 `popup-menu-exiting` 淡出 100 ms。减少动态效果时跳过退场层。菜单重开时若旧会话仍持有焦点（含 `close_all` 后 `pending_restore` 尚未归还的同帧重开），继承原归还目标；若用户已把焦点移到别处，则继承窗口当前焦点、绝不抢回，延迟归还仍只在菜单句柄仍持焦点时执行。子菜单翻边方向在展开态每帧更新、关闭瞬间冻结，窗口缩放与关闭同帧或退场中途缩放都不会令退场偏移方向翻边。

`ui/btn.rs` 用 `transition` 平滑切换悬停色，按下时用弹簧下移 1 px，松开后回到原位。减少动态效果时不移动按钮。

虚拟列表不能用元素挂载时刻计时。短暂高亮由 `event_fade_alpha` 按事件绝对时间计算，滚回视口时过期就消失。持续选中的 `TransitionState` 由 GUI 按条目持有。

统计页由 `EntranceMemo` 记录进场依据，`stats-playing` 标记本次挂载是否仍在播放。落位后即使闲置期间释放了序列，刷新数据也不会重播。

## 5. 系统减少动态效果与领域内容边界

`gpui_kit::init` 接入系统偏好，应用始终读 `cx.reduce_motion()`。不提供独立设置项，不重复探测平台。启用减少动态效果时直接呈现目标状态。热词飞行途中切换时，同一帧清空飞行记录、撤掉飞行层并显示真实词牌。

字幕编辑器的 ASS Fade、Pop、卡拉 OK 属于作品效果。视频播放帧调度、音轨波形和播放头跟随媒体时间。这些内容由作品或媒体时钟驱动，不受 UI 的 `reduce_motion` 干涉。

## 6. 测试与门禁

`python3 scripts/verify-motion.py` 执行六项检查，`python3 scripts/test_verify_motion.py` 用临时夹具验证门禁。

1. 双向核对 §2.2 与源码中四类产品时长的名称和毫秒值。
2. UI 禁止裸写 `Duration::from_millis(`、`ease_in(`、`cubic_bezier(` 和 `Animation::new(`。
3. 至少两个 UI 文件使用官方原语或 `motion::` 门面，行注释不计。
4. UI 禁止任何 `.with_animation(` 调用，违规定位到文件和行号。
5. UI 目录（`crates/oneasr/src/ui/`，含子目录）禁止直接调用 `animate_keyframes(`，只允许 `design/motion.rs` 门面内部调用；行注释不计，违规定位到文件和行号。
6. 整个 GUI 源码禁止另存减少动态效果偏好或重复探测系统。

Rust 单元与 UI 测试覆盖弹簧容差、时长顺序、静止零帧、退场非交互、反向连续、虚拟列表重挂和减少动态效果。

改动界面后用 `cargo build -p oneasr --features driver` 构建调试版。Windows 下设置 `GPUI_KIT_DRIVER=stdin`，启动 `target/debug/oneasr.exe`，用 `click`、`wait`、`screenshot` 对照开合、快速反向和最终落位，再开启系统减少动态效果复验。

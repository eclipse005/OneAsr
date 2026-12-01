# 动效常量

界面怎么动，以 `crates/oneasr/src/ui/` 为准。本文只锁 `crates/oneasr/src/design/motion.rs` 里的常量。`scripts/verify-motion.py` 核对下面 §2.1 的 `DUR_*` 与代码同名同值，并要求 `EASE_OUT` 在本文出现。

颜色、字号、间距在 `design/tokens.rs`，不在这里。

## 2. 常量

### 2.1 时长

| token | 值 | 现在用在 |
| --- | --- | --- |
| `DUR_MICRO` | 120 ms | 状态栏普通通知淡入；队列行与耗时卡的悬停延迟；耗时卡淡入 |
| `DUR_POPOVER` | 180 ms | 状态栏撤销条淡入；统计卡片进场；模型卡悬停延迟 |
| `DUR_LAYER` | 240 ms | 统计柱、趋势、热力图一次性淡入 |

统计卡片的错开是 `STAGGER_STATS` = 20 ms，叠在 `DUR_POPOVER` 上，最多 4 步。三条 `DUR_*` 各自不超过 300 ms。

### 2.2 曲线

| token | 值 | 用途 |
| --- | --- | --- |
| `EASE_OUT` | `cubic-bezier(0.23, 1, 0.32, 1)` | `motion::enter` 与 `motion::enter_after` 的唯一曲线 |

没有弹簧常量。

## 接到界面上的地方

- 状态栏通知淡入。同一下载频道复用稳定动画 ID，百分比更新不重新从 0 淡入。
- 统计卡片按组错开淡入；柱状图、趋势、热力图整张淡入。
- 耗时卡淡入。队列行和模型卡只用悬停延迟，没有位移动画。
- 切屏、设置分区、说明书换章直接换内容，不播切屏动画。

`crates/oneasr/src/ui` 里不要写 `Duration::from_millis`、`ease_in(`、`cubic_bezier(`。时长和曲线从 `motion.rs` 取。

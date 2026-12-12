//! UI 动效组件：只组合官方原语（Base `spring`/`transition`、GPUI
//! `AnimationExt`）并把位姿/数值采样转成样式，参数令牌统一在
//! `crate::design::motion`（验证门禁 `verify-motion.py` 守裸字面量）。
//!
//! - `rolling`：逐位滚动数字（剩余时间等会跳变的数值）。
//! - `indicator`：等高行之间的滑动选中框（引擎浮层条目等）。
//! - `fly`：热词牌从输入框飞到词流（测量 + ghost 层）。
//! - `drop_fly`：拖入文件从落点弹簧飞进队列行（同型双生，终点每帧重测）。
//! - `frame`：卡片组的滑动选中框（向导语言/时间轴步，模型页同一机制）。
//!
//! 分段控件、侧栏药丸、向导胶囊的指示物各自带几何测量逻辑（格子实测、
//! 行高记录），不走这里的等高 helper，各自在原处采样官方 `spring()`。

pub(crate) mod drop_fly;
pub(crate) mod fly;
pub(crate) mod frame;
pub(crate) mod indicator;
pub(crate) mod rolling;

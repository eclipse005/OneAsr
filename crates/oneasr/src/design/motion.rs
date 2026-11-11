//! 动效常量：时长、曲线、弹簧。与 `docs/design/motion.md` 逐项对应。
//!
//! 规矩（由单测与 `scripts/verify-motion.py` 守）：
//! - 业务代码只能引用本文件的常量，不许内联毫秒数或曲线；
//! - 键盘触发的状态切换用 `DUR_KEYBOARD`（0ms），即不动画；
//! - 任何 UI 动效 ≤ 300ms，`ease-in` 禁用。

use std::time::Duration;

// ── 时长 ────────────────────────────────────────────────────────

/// 键盘触发的状态切换：立即生效，**不动画**。
pub const DUR_KEYBOARD: Duration = Duration::from_millis(0);
/// 按下、悬停、chip 切换、行选中。
pub const DUR_MICRO: Duration = Duration::from_millis(120);
/// 行离开（比进入快）。
pub const DUR_ROW_LEAVE: Duration = Duration::from_millis(120);
/// 行到达（淡入 + 4px 上移）。
pub const DUR_ROW_ENTER: Duration = Duration::from_millis(140);
/// 提示气泡（仅第一个有 400ms 延时）。
pub const DUR_TOOLTIP: Duration = Duration::from_millis(160);
/// 下拉、菜单、选择器。
pub const DUR_POPOVER: Duration = Duration::from_millis(180);
/// 右栏滑出、sheet、分区切页。
pub const DUR_LAYER: Duration = Duration::from_millis(240);
/// 仅破坏性确认。
pub const DUR_DIALOG: Duration = Duration::from_millis(260);

/// 提示气泡首开的悬停延时。
pub const DELAY_TOOLTIP_FIRST: Duration = Duration::from_millis(400);

/// 统计屏模块之间的错开步长。最多 4 步 = 80ms，叠在 180ms 进场之内，
/// 总时长仍 ≤ 300ms（与 §3 的「任何 UI 动效 ≤ 300ms」一致）。
pub const STAGGER_STATS: Duration = Duration::from_millis(20);

// ── 曲线 ────────────────────────────────────────────────────────

/// 进场与所有反馈：起步就动。
pub const EASE_OUT: (f32, f32, f32, f32) = (0.23, 1.0, 0.32, 1.0);
/// 屏内位置移动：就地变形、指示器滑动。
pub const EASE_IN_OUT: (f32, f32, f32, f32) = (0.77, 0.0, 0.175, 1.0);
/// 面板 / 抽屉滑出滑入。
pub const EASE_LAYER: (f32, f32, f32, f32) = (0.32, 0.72, 0.0, 1.0);

/// 三次贝塞尔缓动：给定控制点与进度 `t∈[0,1]`，返回缓动后的值。
///
/// 用牛顿迭代从 x 反解参数（浏览器 `cubic-bezier()` 的同一套做法）。
pub fn bezier(p: (f32, f32, f32, f32), t: f32) -> f32 {
    let (x1, y1, x2, y2) = p;
    let t = t.clamp(0.0, 1.0);
    // x(u) 单调，二分足够稳（牛顿在近线性段会抖）。
    let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
    let mut u = t;
    for _ in 0..24 {
        let x = cubic(x1, x2, u);
        if (x - t).abs() < 1e-4 {
            break;
        }
        if x < t {
            lo = u;
        } else {
            hi = u;
        }
        u = (lo + hi) * 0.5;
    }
    cubic(y1, y2, u)
}

fn cubic(p1: f32, p2: f32, u: f32) -> f32 {
    let v = 1.0 - u;
    3.0 * v * v * u * p1 + 3.0 * v * u * u * p2 + u * u * u
}

// ── 弹簧（gpui 的 SpringConfig 参数三元组 stiffness / damping / mass）──

/// 指针跟随、波形播放位、悬停鼓包平滑。
pub const SPRING_FOLLOW: (f32, f32, f32) = (420.0, 38.0, 1.0);
/// 浮层进出。
pub const SPRING_POP: (f32, f32, f32) = (600.0, 42.0, 1.0);
/// 导航 / 分段控件的指示器滑动。
pub const SPRING_NAV: (f32, f32, f32) = (520.0, 34.0, 1.0);

/// 把三元组变成 gpui 的 `SpringConfig`。
pub fn spring(spec: (f32, f32, f32)) -> gpui_kit::SpringConfig {
    gpui_kit::SpringConfig::new(spec.0, spec.1, spec.2)
}

/// 业务层唯一的进场动画入口：时长由调用方从上面的 `DUR_*` 里挑，曲线固定 `EASE_OUT`。
///
/// `Animation::new` 默认是 linear（规范里 linear 只留给进度条这种持续运动），
/// 所以这里统一包一层；`with_animation` 自身会在系统开启"减少动态效果"时
/// 直接渲染终态，不再排动画帧（gpui-pre 的行为，见 `AnimationExt` 文档）。
pub fn enter(duration: Duration) -> gpui_kit::Animation {
    gpui_kit::Animation::new(duration).with_easing(move |t| bezier(EASE_OUT, t))
}

/// 迟到的进场：前 `delay` 保持 0，再用 `duration` 走完 `EASE_OUT`。
///
/// `with_animation` 本身没有 delay 参数；统计屏的几个模块用同一个一次性
/// 进场、只错开 20ms，靠这个函数把等待压进曲线里，不多排一帧定时器。
pub fn enter_after(duration: Duration, delay: Duration) -> gpui_kit::Animation {
    let total = duration + delay;
    let dur = duration.as_secs_f32().max(f32::EPSILON);
    let wait = delay.as_secs_f32();
    gpui_kit::Animation::new(total).with_easing(move |t| {
        let elapsed = t * total.as_secs_f32();
        if elapsed <= wait {
            0.0
        } else {
            bezier(EASE_OUT, ((elapsed - wait) / dur).clamp(0.0, 1.0))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const UI_DURATIONS: &[(&str, Duration)] = &[
        ("DUR_MICRO", DUR_MICRO),
        ("DUR_ROW_LEAVE", DUR_ROW_LEAVE),
        ("DUR_ROW_ENTER", DUR_ROW_ENTER),
        ("DUR_TOOLTIP", DUR_TOOLTIP),
        ("DUR_POPOVER", DUR_POPOVER),
        ("DUR_LAYER", DUR_LAYER),
        ("DUR_DIALOG", DUR_DIALOG),
    ];

    /// 上限 300ms。断骨验证：把 DUR_LAYER 改成 420 跑一遍，必须红。
    #[test]
    fn ui_durations_stay_under_300ms() {
        assert_eq!(DUR_KEYBOARD, Duration::ZERO, "键盘动作必须零动画");
        for (name, d) in UI_DURATIONS {
            assert!(
                *d <= Duration::from_millis(300),
                "{name} = {:?} 超过 300ms 上限",
                d
            );
        }
    }

    /// 键盘动作零动画这条规则本身也要能红。
    #[test]
    fn keyboard_durations_are_zero() {
        assert!(DUR_KEYBOARD.is_zero());
    }

    /// 迟到的进场：延迟段必须精确为 0，结束后落到 1；总时长仍受 300ms 上限约束。
    #[test]
    fn enter_after_holds_then_reaches_one() {
        let a = enter_after(DUR_POPOVER, STAGGER_STATS * 4);
        assert_eq!(a.duration, DUR_POPOVER + STAGGER_STATS * 4);
        assert!(a.duration <= Duration::from_millis(300));
        assert_eq!((a.easing)(0.0), 0.0);
        assert_eq!((a.easing)(0.1), 0.0);
        assert!(((a.easing)(1.0) - 1.0).abs() < 1e-3);
    }

    /// 曲线端点必须精确：0 → 0，1 → 1，且单调不减。
    #[test]
    fn easing_curves_have_exact_endpoints() {
        for (name, p) in [
            ("EASE_OUT", EASE_OUT),
            ("EASE_IN_OUT", EASE_IN_OUT),
            ("EASE_LAYER", EASE_LAYER),
        ] {
            assert!(bezier(p, 0.0).abs() < 1e-3, "{name} 起点不是 0");
            assert!((bezier(p, 1.0) - 1.0).abs() < 1e-3, "{name} 终点不是 1");
            let mut prev = bezier(p, 0.0);
            for i in 1..=100 {
                let v = bezier(p, i as f32 / 100.0);
                assert!(v >= prev - 1e-3, "{name} 在 t={} 处回退", i as f32 / 100.0);
                prev = v;
            }
        }
    }

    /// 三条曲线互不相同（复制粘贴时最容易犯的错）。
    ///
    /// 只比 t=0.25 会误判：ease-out 与 drawer 曲线在前段都很陡，采样差 <0.01。
    /// 所以沿整条曲线取 19 个点，比最大差。
    #[test]
    fn easing_curves_are_distinct() {
        let sample = |p: (f32, f32, f32, f32)| -> Vec<f32> {
            (1..=19).map(|i| bezier(p, i as f32 / 20.0)).collect()
        };
        let max_diff = |a: &[f32], b: &[f32]| {
            a.iter()
                .zip(b)
                .map(|(x, y)| (x - y).abs())
                .fold(0.0_f32, f32::max)
        };
        let out = sample(EASE_OUT);
        let in_out = sample(EASE_IN_OUT);
        let layer = sample(EASE_LAYER);
        assert!(
            max_diff(&out, &in_out) > 0.05,
            "EASE_OUT 与 EASE_IN_OUT 太像"
        );
        assert!(max_diff(&out, &layer) > 0.05, "EASE_OUT 与 EASE_LAYER 太像");
        assert!(
            max_diff(&in_out, &layer) > 0.05,
            "EASE_IN_OUT 与 EASE_LAYER 太像"
        );
    }

    /// 弹簧必须是"有重叠、不回弹"（ζ ∈ 0.7–0.95）且感知落定 ≤ 300ms。
    ///
    /// ε=1% 的落定估计 t ≈ ln(100)/ (ζ·ω₀)。断骨验证：把 SPRING_POP 的 damping 改成 8
    /// （ζ≈0.16，明显回弹）跑一遍，必须红。
    #[test]
    fn springs_settle_fast_enough() {
        for (name, (k, c, m)) in [
            ("SPRING_FOLLOW", SPRING_FOLLOW),
            ("SPRING_POP", SPRING_POP),
            ("SPRING_NAV", SPRING_NAV),
        ] {
            let omega0 = (k / m).sqrt();
            let zeta = c / (2.0 * (k * m).sqrt());
            assert!(
                (0.7..=0.95).contains(&zeta),
                "{name} 阻尼比 ζ={zeta:.3} 不在 0.7–0.95（会回弹或发木）"
            );
            let settle_ms = 4.605 / (zeta * omega0) * 1000.0;
            assert!(
                settle_ms <= 300.0,
                "{name} 落定 {settle_ms:.0}ms 超过 300ms"
            );
        }
    }

    /// 与 gpui 的 SpringConfig 对齐（参数顺序写错会静默变成一个很硬的弹簧）。
    #[test]
    fn spring_config_matches_spec() {
        let cfg = spring(SPRING_NAV);
        assert!((cfg.stiffness - 520.0).abs() < f32::EPSILON);
        assert!((cfg.damping - 34.0).abs() < f32::EPSILON);
        assert!((cfg.mass - 1.0).abs() < f32::EPSILON);
    }
}

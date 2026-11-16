//! 动效常量：时长、曲线、弹簧。与 `docs/design/motion.md` 逐项对应。
//!
//! 规矩（由单测与 `scripts/verify-motion.py` 守）：
//! - 业务代码只能引用本文件的常量，不许内联毫秒数或曲线；
//! - 任何 UI 动效 ≤ 300ms，`ease-in` 禁用；
//! - 只保留真的被 UI 引用的 token；没有引用的常量不放在这里冒充规范。

use std::time::Duration;

// ── 时长 ────────────────────────────────────────────────────────

/// 状态栏提示、chip 切换等高频反馈。
pub const DUR_MICRO: Duration = Duration::from_millis(120);
/// 内容进场（统计模块、模型卡）。
pub const DUR_ROW_ENTER: Duration = Duration::from_millis(140);
/// 统计模块与撤销条（原来的浮层面板；现在只用于这两处）。
pub const DUR_POPOVER: Duration = Duration::from_millis(180);
/// 切屏与图表进场。
pub const DUR_LAYER: Duration = Duration::from_millis(240);
/// 仅破坏性确认。
pub const DUR_DIALOG: Duration = Duration::from_millis(260);

/// 统计屏模块之间的错开步长。最多 4 步 = 80ms，叠在 180ms 进场之内，
/// 总时长仍 ≤ 300ms（与 §3 的「任何 UI 动效 ≤ 300ms」一致）。
pub const STAGGER_STATS: Duration = Duration::from_millis(20);

/// 模型库扇形发牌的错开步长。7 张牌 × 24ms 叠在 140ms 进场之内，
/// 总时长 284ms ≤ 300ms；最后一张牌落定后不再重播。
pub const STAGGER_CARDS: Duration = Duration::from_millis(24);

// ── 曲线 ────────────────────────────────────────────────────────

/// 进场与所有反馈：起步就动。
pub const EASE_OUT: (f32, f32, f32, f32) = (0.23, 1.0, 0.32, 1.0);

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

/// 模型卡中轴翻转：阻尼比 0.922，感知落定 ~279ms（≤300ms）。
pub const SPRING_FLIP: (f32, f32, f32) = (320.0, 33.0, 1.0);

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
        ("DUR_ROW_ENTER", DUR_ROW_ENTER),
        ("DUR_POPOVER", DUR_POPOVER),
        ("DUR_LAYER", DUR_LAYER),
        ("DUR_DIALOG", DUR_DIALOG),
    ];

    /// 上限 300ms。断骨验证：把 DUR_LAYER 改成 420 跑一遍，必须红。
    #[test]
    fn ui_durations_stay_under_300ms() {
        for (name, d) in UI_DURATIONS {
            assert!(
                *d <= Duration::from_millis(300),
                "{name} = {:?} 超过 300ms 上限",
                d
            );
        }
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

    /// 模型库发牌：7 张牌错开后的总时长也必须 ≤ 300ms。
    /// 断骨验证：把 `STAGGER_CARDS` 改成 40ms 跑一遍，这条必须红。
    #[test]
    fn fan_deal_stays_under_300ms() {
        let a = enter_after(DUR_ROW_ENTER, STAGGER_CARDS * 6);
        assert_eq!(a.duration, DUR_ROW_ENTER + STAGGER_CARDS * 6);
        assert!(a.duration <= Duration::from_millis(300));
    }

    /// 曲线端点必须精确：0 → 0，1 → 1，且单调不减。
    #[test]
    fn easing_curve_has_exact_endpoints() {
        let p = EASE_OUT;
        assert!(bezier(p, 0.0).abs() < 1e-3, "起点不是 0");
        assert!((bezier(p, 1.0) - 1.0).abs() < 1e-3, "终点不是 1");
        let mut prev = bezier(p, 0.0);
        for i in 1..=100 {
            let v = bezier(p, i as f32 / 100.0);
            assert!(v >= prev - 1e-3, "在 t={} 处回退", i as f32 / 100.0);
            prev = v;
        }
    }

    /// 弹簧必须是"有重叠、不回弹"（ζ ∈ 0.7–0.95）且感知落定 ≤ 300ms。
    ///
    /// ε=1% 的落定估计 t ≈ ln(100)/ (ζ·ω₀)。断骨验证：把 SPRING_FLIP 的 damping
    /// 改成 8（ζ≈0.22，明显回弹）跑一遍，必须红。
    #[test]
    fn springs_settle_fast_enough() {
        let (name, (k, c, m)) = ("SPRING_FLIP", SPRING_FLIP);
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

    /// 与 gpui 的 SpringConfig 对齐（参数顺序写错会静默变成一个很硬的弹簧）。
    #[test]
    fn spring_config_matches_spec() {
        let cfg = spring(SPRING_FLIP);
        assert!((cfg.stiffness - 320.0).abs() < f32::EPSILON);
        assert!((cfg.damping - 33.0).abs() < f32::EPSILON);
        assert!((cfg.mass - 1.0).abs() < f32::EPSILON);
    }
}

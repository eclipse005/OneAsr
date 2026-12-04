use std::time::{Duration, Instant};

pub const DUR_MICRO: Duration = Duration::from_millis(120);

pub const DUR_POPOVER: Duration = Duration::from_millis(180);

pub const DUR_LAYER: Duration = Duration::from_millis(240);

pub const STAGGER_STATS: Duration = Duration::from_millis(20);

/// 悬停卡的打开延迟。它不归 300 ms 的动画上限管：它要明显**长于**任何进场时长，
/// 鼠标纵向扫过一列触发点时卡片才不会一个接一个弹出来（复用 `DUR_MICRO` 时
/// 120 ms 几乎等于没有延迟）。
pub const DELAY_HOVER_OPEN: Duration = Duration::from_millis(400);

/// 悬停卡的关闭延迟。留出指针从触发点移到卡片上的时间，又不能让卡片黏着鼠标。
pub const DELAY_HOVER_CLOSE: Duration = Duration::from_millis(100);

pub const EASE_OUT: (f32, f32, f32, f32) = (0.23, 1.0, 0.32, 1.0);

pub fn bezier(p: (f32, f32, f32, f32), t: f32) -> f32 {
    let (x1, y1, x2, y2) = p;
    let t = t.clamp(0.0, 1.0);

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

pub fn enter(duration: Duration) -> gpui_kit::Animation {
    gpui_kit::Animation::new(duration).with_easing(move |t| bezier(EASE_OUT, t))
}

/// 可打断的数值补间：进度条每次收到新目标都从当前采样值继续，
/// 时长和曲线统一取这里的 token，业务层不写裸字面量。
#[derive(Debug, Clone)]
pub struct Tween {
    from: f32,
    to: f32,
    started: Instant,
}

impl Tween {
    /// `now` 由调用方传入：渲染侧用 GPUI executor 的时钟（测试时可注入假时钟），
    /// 不在内部直接读 `Instant::now()`，否则两端时钟不一致会把补间卡在起点。
    pub fn new(value: f32, now: Instant) -> Self {
        Self {
            from: value,
            to: value,
            started: now,
        }
    }

    /// 目标变化时从当前值重新起步，避免进度条回退或重头补间。
    pub fn retarget(&mut self, to: f32, now: Instant) {
        let from = self.value(now);
        self.from = from;
        self.to = to;
        self.started = now;
    }

    pub fn value(&self, now: Instant) -> f32 {
        let elapsed = now.saturating_duration_since(self.started);
        let t = elapsed.as_secs_f32() / DUR_LAYER.as_secs_f32();
        let t = t.clamp(0.0, 1.0);
        self.from + (self.to - self.from) * bezier(EASE_OUT, t)
    }

    pub fn is_running(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.started) < DUR_LAYER
    }
}

/// gpui-kit 的 `Progress::value` 走 0..=100；这里只做 0..=1 → 百分数的换算。
/// 与 `ui::progress_percent`（下载进度的 u32 → f32）量纲不同，故另起名字。
pub fn fraction_percent(fraction: f32) -> f32 {
    fraction.clamp(0.0, 1.0) * 100.0
}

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
        ("DUR_POPOVER", DUR_POPOVER),
        ("DUR_LAYER", DUR_LAYER),
    ];

    #[test]
    fn ui_durations_stay_under_the_cap() {
        for (name, d) in UI_DURATIONS {
            assert!(
                d.as_millis() as u64 <= 300,
                "{name} = {:?} 超过 300ms 上限",
                d
            );
        }
    }

    #[test]
    fn hover_delays_outlast_every_animation() {
        for (name, d) in UI_DURATIONS {
            assert!(
                DELAY_HOVER_OPEN > *d,
                "DELAY_HOVER_OPEN = {DELAY_HOVER_OPEN:?} 不长于 {name} = {d:?}：那样卡片会在鼠标扫过时照样弹出来",
            );
        }
        assert!(
            DELAY_HOVER_OPEN > DELAY_HOVER_CLOSE,
            "打开延迟必须比关闭延迟长，否则卡片会自己闪一下"
        );
    }

    #[test]
    fn enter_after_holds_then_reaches_one() {
        let a = enter_after(DUR_POPOVER, STAGGER_STATS * 4);
        assert_eq!(a.duration, DUR_POPOVER + STAGGER_STATS * 4);
        assert!(a.duration <= Duration::from_millis(300));
        assert_eq!((a.easing)(0.0), 0.0);
        assert_eq!((a.easing)(0.1), 0.0);
        assert!(((a.easing)(1.0) - 1.0).abs() < 1e-3);
    }

    #[test]
    fn tween_is_monotonic_and_can_be_retargeted_midflight() {
        let start = Instant::now();
        let mut tween = Tween::new(0.0, start);
        tween.retarget(1.0, start);
        let mut previous = tween.value(start);
        for i in 1..=10 {
            let now = start + DUR_LAYER * i / 10;
            let value = tween.value(now);
            assert!(value >= previous, "补间不能回退：{previous} → {value}");
            if i == 3 {
                // EASE_OUT 在前段明显快于线性；常量退化成线性时这里必须变红。
                assert!(
                    value > 0.55,
                    "补间必须走 motion::EASE_OUT，实际 t=0.3 时仅 {value}"
                );
            }
            previous = value;
        }
        assert!((tween.value(start + DUR_LAYER) - 1.0).abs() < 1e-3);
        assert!(!tween.is_running(start + DUR_LAYER));

        // 半途改目标：新曲线从当前采样值出发，不从 0 重来。
        let halfway = start + DUR_LAYER / 2;
        let mut tween = Tween::new(0.0, start);
        tween.retarget(1.0, start);
        let sampled = tween.value(halfway);
        tween.retarget(0.6, halfway);
        assert!((tween.value(halfway) - sampled).abs() < 1e-4);
        assert!((tween.value(halfway + DUR_LAYER) - 0.6).abs() < 1e-3);
    }

    #[test]
    fn fraction_percent_maps_fraction_to_gpui_kit_scale() {
        assert_eq!(fraction_percent(0.0), 0.0);
        assert_eq!(fraction_percent(0.4), 40.0);
        assert_eq!(fraction_percent(1.0), 100.0);
        assert_eq!(fraction_percent(1.5), 100.0);
    }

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
}

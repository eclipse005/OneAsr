use std::time::Duration;

pub const DUR_MICRO: Duration = Duration::from_millis(120);

pub const DUR_POPOVER: Duration = Duration::from_millis(180);

pub const DUR_LAYER: Duration = Duration::from_millis(240);

pub const DUR_DIALOG: Duration = Duration::from_millis(260);

pub const STAGGER_STATS: Duration = Duration::from_millis(20);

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
        ("DUR_DIALOG", DUR_DIALOG),
    ];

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

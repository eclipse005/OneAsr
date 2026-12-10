use std::cell::Cell;
use std::time::{Duration, Instant};

use gpui_kit::App;

pub const DUR_MICRO: Duration = Duration::from_millis(120);

pub const DUR_POPOVER: Duration = Duration::from_millis(180);

pub const DUR_LAYER: Duration = Duration::from_millis(240);

pub const DUR_EXIT: Duration = Duration::from_millis(100);

pub const STAGGER_STATS: Duration = Duration::from_millis(20);

pub const DELAY_HOVER_OPEN: Duration = Duration::from_millis(400);

pub const DELAY_HOVER_CLOSE: Duration = Duration::from_millis(100);

pub const EASE_OUT: (f32, f32, f32, f32) = (0.23, 1.0, 0.32, 1.0);

pub const EASE_IN: (f32, f32, f32, f32) = (0.32, 0.0, 0.67, 0.0);

pub const SPRING_SNAPPY: (f32, f32, f32) = (520.0, 36.0, 1.0);

#[allow(dead_code)]
pub const SPRING_FLUID: (f32, f32, f32) = (340.0, 30.0, 1.0);

#[allow(dead_code)]
pub const SPRING_GENTLE: (f32, f32, f32) = (220.0, 28.0, 1.0);

/// 官方 spring（gpui-base）版的 SNAPPY：与上面 SPRING_SNAPPY 同手感。
/// ω=√520 → 周期≈275ms；阻尼比 ζ=36/(2√520)≈0.79。业务层只引这一个，
/// 不许在 UI 里裸写 Duration/阻尼字面量（verify-motion 门禁）。
pub fn spring_snappy() -> gpui_kit::base::motion::Spring {
    gpui_kit::base::motion::Spring::new(Duration::from_millis(275)).with_damping(0.79)
}

thread_local! {
    static REDUCE_MOTION: Cell<bool> = const { Cell::new(false) };
}

pub fn reduce_motion() -> bool {
    REDUCE_MOTION.with(Cell::get)
}

pub fn set_reduce_motion(cx: &mut App, reduce: bool) {
    REDUCE_MOTION.with(|flag| flag.set(reduce));
    cx.set_reduce_motion(reduce);
}

pub fn effective_duration(dur: Duration, reduce: bool) -> Duration {
    if reduce { Duration::ZERO } else { dur }
}

pub fn instant() -> Duration {
    Duration::from_millis(1)
}

fn animation_duration(dur: Duration, reduce: bool) -> Duration {
    effective_duration(dur, reduce).max(instant())
}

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
    gpui_kit::Animation::new(animation_duration(duration, reduce_motion()))
        .with_easing(move |t| bezier(EASE_OUT, t))
}

const PULSE_PERIOD: Duration = Duration::from_millis(1200);

pub fn pulse() -> gpui_kit::Animation {
    if reduce_motion() {
        gpui_kit::Animation::new(instant()).with_easing(|_| 0.5)
    } else {
        gpui_kit::Animation::new(PULSE_PERIOD)
            .with_easing(|t| 0.5 - 0.5 * (std::f32::consts::TAU * t).cos())
            .repeat()
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Spring {
    from: f32,
    velocity: f32,
    to: f32,
    start: Instant,
    params: (f32, f32, f32),
}

impl Spring {
    pub fn new(value: f32, now: Instant, params: (f32, f32, f32)) -> Self {
        Self {
            from: value,
            velocity: 0.0,
            to: value,
            start: now,
            params,
        }
    }

    pub fn retarget(&mut self, to: f32, now: Instant) {
        let (position, velocity) = self.sample(now);
        self.from = position;
        self.velocity = velocity;
        self.to = to;
        self.start = now;
    }

    pub fn value(&self, now: Instant) -> f32 {
        if reduce_motion() || self.is_settled_now(now) {
            return self.to;
        }
        self.sample(now).0
    }

    pub fn velocity(&self, now: Instant) -> f32 {
        if reduce_motion() || self.is_settled_now(now) {
            return 0.0;
        }
        self.sample(now).1
    }

    pub fn is_running(&self, now: Instant) -> bool {
        !reduce_motion() && !self.is_settled_now(now)
    }

    fn is_settled_now(&self, now: Instant) -> bool {
        let (position, velocity) = self.sample(now);
        (position - self.to).abs() < 5e-4 && velocity.abs() < 5e-3
    }

    fn sample(&self, now: Instant) -> (f32, f32) {
        let (stiffness, damping, mass) = self.params;
        let omega = (stiffness / mass).max(f32::EPSILON).sqrt();
        let zeta = damping / (2.0 * (stiffness * mass).max(f32::EPSILON).sqrt());
        let t = now.saturating_duration_since(self.start).as_secs_f32();
        let x0 = self.from - self.to;
        let v0 = self.velocity;

        if omega * t > 32.0 {
            return (self.to, 0.0);
        }

        if zeta < 1.0 - 1e-4 {
            let decay = (-zeta * omega * t).exp();
            let wd = omega * (1.0 - zeta * zeta).sqrt();
            let (sin, cos) = (wd * t).sin_cos();
            let a = x0;
            let b = (v0 + zeta * omega * x0) / wd;
            let position = decay * (a * cos + b * sin);
            let velocity =
                decay * ((-zeta * omega) * (a * cos + b * sin) - a * wd * sin + b * wd * cos);
            (self.to + position, velocity)
        } else if zeta > 1.0 + 1e-4 {
            let root = (zeta * zeta - 1.0).sqrt();
            let r1 = -omega * (zeta - root);
            let r2 = -omega * (zeta + root);
            let b = (v0 - r1 * x0) / (r2 - r1);
            let a = x0 - b;
            let e1 = (r1 * t).exp();
            let e2 = (r2 * t).exp();
            (self.to + a * e1 + b * e2, a * r1 * e1 + b * r2 * e2)
        } else {
            let decay = (-omega * t).exp();
            let b = v0 + omega * x0;
            (
                self.to + decay * (x0 + b * t),
                decay * (b - omega * (x0 + b * t)),
            )
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Tween {
    from: f32,
    to: f32,
    start: Instant,
    dur: Duration,
}

impl Tween {
    pub fn new(value: f32, now: Instant) -> Self {
        Self::with_duration(value, now, DUR_LAYER)
    }

    pub fn with_duration(value: f32, now: Instant, dur: Duration) -> Self {
        Self {
            from: value,
            to: value,
            start: now,
            dur,
        }
    }

    pub fn retarget(&mut self, to: f32, now: Instant) {
        let from = self.value(now);
        self.from = from;
        self.to = to;
        self.start = now;
    }

    pub fn value(&self, now: Instant) -> f32 {
        let dur = self.effective_duration();
        if dur.is_zero() {
            return self.to;
        }
        let elapsed = now.saturating_duration_since(self.start);
        let t = elapsed.as_secs_f32() / dur.as_secs_f32();
        self.from + (self.to - self.from) * bezier(EASE_OUT, t.clamp(0.0, 1.0))
    }

    pub fn is_running(&self, now: Instant) -> bool {
        let dur = self.effective_duration();
        !dur.is_zero() && now.saturating_duration_since(self.start) < dur
    }

    fn effective_duration(&self) -> Duration {
        effective_duration(self.dur, reduce_motion())
    }
}

#[derive(Debug, Clone)]
pub struct Presence<T> {
    current: Option<T>,
    exiting: Option<(T, Instant)>,
    hold: Duration,
}

impl<T: Clone> Default for Presence<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Clone> Presence<T> {
    pub fn new() -> Self {
        Self {
            current: None,
            exiting: None,
            hold: Duration::ZERO,
        }
    }

    pub fn update(&mut self, next: Option<T>, now: Instant, hold: Duration) {
        self.hold = hold;
        if hold.is_zero() {
            self.exiting = None;
        }
        match next {
            Some(value) => {
                self.current = Some(value);
                self.exiting = None;
            }
            None => {
                if self.exiting.is_none()
                    && let Some(value) = self.current.take()
                    && !self.hold.is_zero()
                {
                    self.exiting = Some((value, now));
                }
            }
        }
    }

    pub fn visible(&self, now: Instant) -> Option<&T> {
        if let Some(value) = self.current.as_ref() {
            return Some(value);
        }
        let (value, at) = self.exiting.as_ref()?;
        (now.saturating_duration_since(*at) < self.hold).then_some(value)
    }

    pub fn opacity(&self, now: Instant) -> f32 {
        if self.current.is_some() {
            return 1.0;
        }
        let Some((_, at)) = self.exiting.as_ref() else {
            return 0.0;
        };
        if self.hold.is_zero() {
            return 0.0;
        }
        let t = now.saturating_duration_since(*at).as_secs_f32() / self.hold.as_secs_f32();
        1.0 - bezier(EASE_IN, t.clamp(0.0, 1.0))
    }

    pub fn is_exiting(&self, now: Instant) -> bool {
        self.exiting
            .as_ref()
            .is_some_and(|(_, at)| now.saturating_duration_since(*at) < self.hold)
    }
}

pub fn exit_hold() -> Duration {
    effective_duration(DUR_EXIT, reduce_motion())
}

pub fn fraction_percent(fraction: f32) -> f32 {
    fraction.clamp(0.0, 1.0) * 100.0
}

pub fn enter_after(duration: Duration, delay: Duration) -> gpui_kit::Animation {
    if reduce_motion() {
        return enter(duration);
    }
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

pub fn enter_when(duration: Duration, animate: bool) -> gpui_kit::Animation {
    enter(if animate { duration } else { instant() })
}

pub fn enter_after_when(duration: Duration, delay: Duration, animate: bool) -> gpui_kit::Animation {
    if animate {
        enter_after(duration, delay)
    } else {
        enter(instant())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CRITICAL: (f32, f32, f32) = (400.0, 40.0, 1.0);
    const OVERDAMPED: (f32, f32, f32) = (400.0, 80.0, 1.0);

    fn motion_test_guard() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        LOCK.lock().unwrap_or_else(|err| err.into_inner())
    }

    fn force_reduce_motion(reduce: bool) {
        REDUCE_MOTION.with(|flag| flag.set(reduce));
    }

    const UI_DURATIONS: &[(&str, Duration)] = &[
        ("DUR_MICRO", DUR_MICRO),
        ("DUR_POPOVER", DUR_POPOVER),
        ("DUR_LAYER", DUR_LAYER),
        ("DUR_EXIT", DUR_EXIT),
    ];

    #[test]
    fn spring_settles_to_target_and_stops_running() {
        let _guard = motion_test_guard();
        force_reduce_motion(false);
        let start = Instant::now();

        for params in [
            SPRING_SNAPPY,
            SPRING_FLUID,
            SPRING_GENTLE,
            CRITICAL,
            OVERDAMPED,
        ] {
            let mut spring = Spring::new(0.0, start, params);
            spring.retarget(10.0, start);
            assert!(
                spring.value(start).abs() < 1e-3,
                "spring 从当前值起步：{}",
                spring.value(start)
            );

            let mut previous = 0.0;
            let mut moved_forward = false;
            for i in 1..=200 {
                let now = start + Duration::from_millis(i * 5);
                let value = spring.value(now);
                assert!(
                    value.is_finite(),
                    "解析解不能产生 NaN/Inf：{params:?} t={}ms",
                    i * 5
                );
                if value > previous + 0.1 {
                    moved_forward = true;
                }
                assert!(
                    value >= previous - 3.0,
                    "轨迹不该突跳：{params:?} {previous} → {value}"
                );
                previous = value;
            }
            assert!(moved_forward, "spring 必须真的朝目标走：{params:?}");

            let done = start + Duration::from_secs(2);
            assert!((spring.value(done) - 10.0).abs() < 5e-4);
            assert_eq!(spring.velocity(done), 0.0);
            assert!(!spring.is_running(done), "落定后不能请求下一帧");
        }
        force_reduce_motion(false);
    }

    #[test]
    fn spring_preserves_velocity_on_midflight_retarget() {
        let _guard = motion_test_guard();
        force_reduce_motion(false);
        let start = Instant::now();
        let mut spring = Spring::new(0.0, start, SPRING_SNAPPY);
        spring.retarget(10.0, start);

        let mid = start + Duration::from_millis(60);
        let sampled = spring.value(mid);
        let momentum = spring.velocity(mid);
        assert!(momentum > 0.0, "中途必须还在朝目标运动：{momentum}");
        spring.retarget(10.0, mid);
        assert!(
            (spring.value(mid) - sampled).abs() < 1e-4,
            "打断瞬间位置不能跳"
        );
        let shortly_after = mid + Duration::from_millis(8);
        let continuity = spring.value(shortly_after);
        let mut restarted = Spring::new(sampled, mid, SPRING_SNAPPY);
        restarted.retarget(10.0, mid);
        let dropped = restarted.value(shortly_after);
        assert!(
            continuity > dropped + 0.01,
            "速度必须保留：连续 {continuity}，丢弃速度 {dropped}"
        );
        force_reduce_motion(false);
    }

    #[test]
    fn spring_snaps_instantly_when_reduce_motion_is_on() {
        let _guard = motion_test_guard();
        let start = Instant::now();
        let mut spring = Spring::new(0.0, start, SPRING_SNAPPY);
        spring.retarget(10.0, start);
        force_reduce_motion(true);
        assert_eq!(spring.value(start), 10.0);
        assert_eq!(spring.velocity(start), 0.0);
        assert!(!spring.is_running(start));

        force_reduce_motion(false);
        let mid = start + Duration::from_millis(20);
        assert!(spring.is_running(mid));
        force_reduce_motion(true);
        assert_eq!(spring.value(mid), 10.0);
        assert!(!spring.is_running(mid));

        assert!(pulse().oneshot, "关动效后 pulse 不循环");
        assert_eq!((pulse().easing)(0.0), 0.5, "静态灯保持中点亮度");
        force_reduce_motion(false);
        assert!(!pulse().oneshot, "开动效时 pulse 循环");
        let easing = pulse().easing;
        assert!((easing(0.0)).abs() < 1e-3);
        assert!((easing(0.5) - 1.0).abs() < 1e-3);
        assert!((easing(1.0)).abs() < 1e-3);
    }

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
    fn exit_is_the_shortest_step() {
        for (name, d) in UI_DURATIONS {
            if *name == "DUR_EXIT" {
                continue;
            }
            assert!(
                DUR_EXIT < *d,
                "DUR_EXIT = {DUR_EXIT:?} 不短于 {name} = {d:?}：退场不该比进场久",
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
        let _guard = motion_test_guard();
        force_reduce_motion(false);
        let a = enter_after(DUR_POPOVER, STAGGER_STATS * 4);
        assert_eq!(a.duration, DUR_POPOVER + STAGGER_STATS * 4);
        assert!(a.duration <= Duration::from_millis(300));
        assert_eq!((a.easing)(0.0), 0.0);
        assert_eq!((a.easing)(0.1), 0.0);
        assert!(((a.easing)(1.0) - 1.0).abs() < 1e-3);
    }

    #[test]
    fn tween_is_monotonic_and_can_be_retargeted_midflight() {
        let _guard = motion_test_guard();
        force_reduce_motion(false);
        let start = Instant::now();
        let mut tween = Tween::new(0.0, start);
        tween.retarget(1.0, start);
        let mut previous = tween.value(start);
        for i in 1..=10 {
            let now = start + DUR_LAYER * i / 10;
            let value = tween.value(now);
            assert!(value >= previous, "补间不能回退：{previous} → {value}");
            if i == 3 {
                assert!(
                    value > 0.55,
                    "补间必须走 motion::EASE_OUT，实际 t=0.3 时仅 {value}"
                );
            }
            previous = value;
        }
        assert!((tween.value(start + DUR_LAYER) - 1.0).abs() < 1e-3);
        assert!(!tween.is_running(start + DUR_LAYER));

        let halfway = start + DUR_LAYER / 2;
        let mut tween = Tween::new(0.0, start);
        tween.retarget(1.0, start);
        let sampled = tween.value(halfway);
        tween.retarget(0.6, halfway);
        assert!((tween.value(halfway) - sampled).abs() < 1e-4);
        assert!((tween.value(halfway + DUR_LAYER) - 0.6).abs() < 1e-3);
    }

    #[test]
    fn tween_takes_its_duration_from_the_caller() {
        let _guard = motion_test_guard();
        force_reduce_motion(false);
        let start = Instant::now();
        let mut tween = Tween::with_duration(0.0, start, DUR_POPOVER);
        tween.retarget(2.0, start);
        assert!(tween.value(start + DUR_POPOVER / 2) < 2.0);
        assert!((tween.value(start + DUR_POPOVER) - 2.0).abs() < 1e-3);
        assert!(tween.is_running(start + DUR_POPOVER / 2));
        assert!(!tween.is_running(start + DUR_POPOVER));
    }

    #[test]
    fn zero_duration_tween_jumps_to_the_target() {
        let start = Instant::now();
        let mut tween = Tween {
            from: 0.0,
            to: 0.0,
            start,
            dur: Duration::ZERO,
        };
        tween.retarget(3.0, start);
        assert_eq!(tween.value(start), 3.0, "0 时长必须直接落在终值");
        assert!(!tween.is_running(start));
    }

    #[test]
    fn reduced_motion_collapses_durations() {
        assert_eq!(effective_duration(DUR_LAYER, true), Duration::ZERO);
        assert_eq!(effective_duration(DUR_LAYER, false), DUR_LAYER);
        assert_eq!(
            animation_duration(DUR_MICRO, true),
            Duration::from_millis(1)
        );
        assert_eq!(animation_duration(DUR_MICRO, false), DUR_MICRO);
    }

    #[test]
    fn reduce_motion_switch_makes_entering_instant() {
        let _guard = motion_test_guard();
        force_reduce_motion(true);
        let start = Instant::now();
        let animation = enter(DUR_MICRO);
        assert_eq!(
            animation.duration,
            Duration::from_millis(1),
            "关掉动效后进场必须压到 1 ms（不是 0，gpui 拿时长做除数）"
        );
        let mut tween = Tween::with_duration(0.0, start, DUR_POPOVER);
        tween.retarget(1.0, start);
        assert_eq!(tween.value(start), 1.0, "关掉动效后补间不再插值");
        assert!(!tween.is_running(start));
        assert_eq!(
            enter_after(DUR_POPOVER, STAGGER_STATS * 4).duration,
            Duration::from_millis(1)
        );
        assert_eq!(exit_hold(), Duration::ZERO);
        force_reduce_motion(false);
    }

    #[test]
    fn enter_when_collapses_to_instant_without_dropping_the_wrapper() {
        let _guard = motion_test_guard();
        force_reduce_motion(false);
        assert_eq!(enter_when(DUR_POPOVER, true).duration, DUR_POPOVER);
        assert_eq!(
            enter_after_when(DUR_POPOVER, STAGGER_STATS * 4, true).duration,
            DUR_POPOVER + STAGGER_STATS * 4
        );
        assert_eq!(enter_when(DUR_POPOVER, false).duration, instant());
        assert_eq!(
            enter_after_when(DUR_POPOVER, STAGGER_STATS * 4, false).duration,
            instant()
        );
        assert_eq!(instant(), Duration::from_millis(1));
        force_reduce_motion(false);
    }

    #[test]
    fn presence_keeps_the_last_value_then_fades_out() {
        let start = Instant::now();
        let mut presence: Presence<&'static str> = Presence::new();
        presence.update(Some("done"), start, DUR_EXIT);
        assert_eq!(presence.visible(start), Some(&"done"));
        assert_eq!(presence.opacity(start), 1.0);
        assert!(!presence.is_exiting(start));

        presence.update(None, start, DUR_EXIT);
        assert_eq!(presence.visible(start), Some(&"done"));
        assert!(presence.is_exiting(start));
        assert!((presence.opacity(start) - 1.0).abs() < 1e-3);
        let mid = start + DUR_EXIT / 2;
        let mid_opacity = presence.opacity(mid);
        assert!(
            (0.0..0.9).contains(&mid_opacity),
            "退场中段透明度应当明显下降，实际 {mid_opacity}"
        );
        assert!(presence.opacity(mid) <= presence.opacity(start));

        let end = start + DUR_EXIT;
        assert_eq!(presence.visible(end), None);
        assert!(!presence.is_exiting(end));
        assert_eq!(presence.opacity(end), 0.0);
    }

    #[test]
    fn presence_swaps_without_a_gap_when_a_new_value_arrives() {
        let start = Instant::now();
        let mut presence: Presence<u8> = Presence::new();
        presence.update(Some(1), start, DUR_EXIT);
        presence.update(None, start, DUR_EXIT);
        presence.update(Some(2), start + DUR_EXIT / 2, DUR_EXIT);
        assert_eq!(presence.visible(start + DUR_EXIT / 2), Some(&2));
        assert_eq!(presence.opacity(start + DUR_EXIT / 2), 1.0);
    }

    #[test]
    fn presence_holds_nothing_when_motion_is_off() {
        let start = Instant::now();
        let mut presence: Presence<&'static str> = Presence::new();
        presence.update(Some("done"), start, DUR_EXIT);
        presence.update(None, start, Duration::ZERO);
        assert_eq!(presence.visible(start), None, "关掉动效时不该留旧值");
        assert!(!presence.is_exiting(start));
        assert_eq!(presence.opacity(start), 0.0);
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

        assert!(bezier(EASE_IN, 0.0).abs() < 1e-3);
        assert!((bezier(EASE_IN, 1.0) - 1.0).abs() < 1e-3);
        let mut prev = 1.0 - bezier(EASE_IN, 0.0);
        for i in 1..=100 {
            let v = 1.0 - bezier(EASE_IN, i as f32 / 100.0);
            assert!(v <= prev + 1e-3, "退场在 t={} 处回弹", i as f32 / 100.0);
            prev = v;
        }
    }
}

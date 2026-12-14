use std::time::Duration;

use gpui_kit::base::motion::{
    Easing, IterationCount, Keyframe, Keyframes, Presence, PresenceSample, Sequence, Timing,
    Transition, TransitionId, animate_keyframes,
};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{App, Pixels, Rems, Window};

#[allow(dead_code)]
pub const DUR_MICRO: Duration = Duration::from_millis(120);

#[allow(dead_code)]
pub const DUR_POPOVER: Duration = Duration::from_millis(180);

pub const DUR_LAYER: Duration = Duration::from_millis(240);

pub const DUR_EXIT: Duration = Duration::from_millis(100);

/// 跨区飞行类运动（热词牌从输入框飞入词流）：位移远、要看得见轨迹，
/// 比一次性进场多给一拍；与向上/向下展开的浮层滑入共用同一时长档。
pub const DUR_FLY: Duration = Duration::from_millis(400);

pub const STAGGER_STATS: Duration = Duration::from_millis(20);

/// 热词牌批量飞行的起飞间隔：一个个地飞，就得每词错开数帧（20ms
/// 不到两帧，眼睛看不出先后）。词多时按总预算压缩（见下），但不许
/// 压平——起飞时刻必须随词序严格递增。
pub const STAGGER_FLY: Duration = Duration::from_millis(60);

/// 热词飞行起飞窗口总预算：最后一个词的起飞延迟不许超过它，
/// 免得粘贴一大批词要等数秒；窗口内均分步长仍严格有序。
pub const STAGGER_FLY_BUDGET: Duration = Duration::from_millis(1200);

pub const DELAY_HOVER_OPEN: Duration = Duration::from_millis(400);

pub const DELAY_HOVER_CLOSE: Duration = Duration::from_millis(100);

#[allow(dead_code)]
pub const EASE_OUT: (f32, f32, f32, f32) = (0.23, 1.0, 0.32, 1.0);

/// 官方 spring（gpui-base）版的 SNAPPY：选中块类滑动指标专用手感。
/// ω=√520 → 周期≈275ms；阻尼比 ζ=28/(2√520)≈0.62，约 9% 过冲——
/// 滑过去再回弹半步才是弹簧感，ζ=0.79 的旧值基本看不出回弹，体感
/// 和普通缓动无异。业务层按用途选用下方函数，不许在 UI 里裸写
/// Duration/阻尼字面量（verify-motion 门禁）。
const SPRING_STIFFNESS: f32 = 520.0;
const SPRING_DAMPING_COEF: f32 = 28.0;
const SPRING_RESPONSE: Duration = Duration::from_millis(275);

pub fn spring_snappy() -> gpui_kit::base::motion::Spring {
    let omega = SPRING_STIFFNESS.sqrt();
    gpui_kit::base::motion::Spring::new(SPRING_RESPONSE)
        .with_damping(SPRING_DAMPING_COEF / (2.0 * omega))
}

/// 卡片选框与胶囊宽度以像素计，亚像素尾差无需继续请求帧。
pub fn spring_snappy_px() -> gpui_kit::base::motion::Spring {
    spring_snappy().with_epsilon(0.1)
}

/// 普通控件的归一化进度沿用主题的临界阻尼。
pub fn spring_control(cx: &App) -> gpui_kit::base::motion::Spring {
    cx.theme().motion_tokens().spring_control
}

/// 有界高度沿用主题位移的响应时间与像素容差，临界阻尼避免过冲。
pub fn spring_bounded_px(cx: &App) -> gpui_kit::base::motion::Spring {
    cx.theme().motion_tokens().spring_move.with_damping(1.0)
}

pub fn enter_progress(
    id: impl Into<TransitionId>,
    duration: Duration,
    window: &mut Window,
    cx: &mut App,
) -> f32 {
    enter_after_progress(id, duration, Duration::ZERO, true, window, cx)
}

pub fn enter_after_progress(
    id: impl Into<TransitionId>,
    duration: Duration,
    delay: Duration,
    animate: bool,
    window: &mut Window,
    cx: &mut App,
) -> f32 {
    if !animate {
        return 1.0;
    }
    *Sequence::new(id, 0.0_f32)
        .with_step(1.0, enter_transition(duration, cx).delay(delay))
        .sample(window, cx)
        .value()
}

pub fn equalizer_phase(
    id: impl Into<TransitionId>,
    window: &mut Window,
    cx: &mut App,
) -> Option<f32> {
    if cx.reduce_motion() {
        return None;
    }
    thread_local! {
        static TRACK: Keyframes<f32> = Keyframes::try_new([
            Keyframe::new(0.0, 0.0).ease(Easing::Linear),
            Keyframe::new(1.0, 1.0),
        ]).expect("valid linear keyframes");
    }
    TRACK.with(|track| {
        Some(
            animate_keyframes(
                id,
                track,
                Timing::new(PULSE_PERIOD)
                    .iterations(IterationCount::Infinite)
                    .ease(Easing::Linear),
                window,
                cx,
            )
            .value,
        )
    })
}

pub fn equalizer_bar_wave(phase: Option<f32>, bar_offset: f32) -> f32 {
    phase.map_or(0.5, |p| {
        0.5 - 0.5 * (std::f32::consts::TAU * (p + bar_offset)).cos()
    })
}

pub fn event_fade_alpha(elapsed: Duration, duration: Duration, cx: &App) -> Option<f32> {
    if cx.reduce_motion() {
        return None;
    }
    let sample = Timing::new(duration)
        .ease(cx.theme().motion_tokens().easing_enter.clone())
        .sample(elapsed);
    sample
        .active
        .then(|| (1.0 - sample.directed_progress).clamp(0.0, 1.0))
}

pub fn enter_transition(duration: Duration, cx: &App) -> Transition {
    Transition::new(duration).easing(cx.theme().motion_tokens().easing_enter.clone())
}

pub fn exit_transition(cx: &App) -> Transition {
    Transition::new(DUR_EXIT).easing(cx.theme().motion_tokens().easing_exit.clone())
}

/// 进退场共用同一份进度，反向时从当前位置继续。
pub fn presence_sample(
    id: impl Into<TransitionId>,
    present: bool,
    enter_duration: Duration,
    window: &mut Window,
    cx: &mut App,
) -> PresenceSample {
    let id = id.into();
    // 锁定版 Presence 在改向帧用传入的缓动重采上一段，再从零开始新段。
    // 该帧沿用上一段的缓动以免跳位，时长始终取新段；只记方向，不另计时。
    let key = gpui_kit::ElementId::NamedChild(
        gpui_kit::ElementId::from(id.clone()).into(),
        "phase-direction".into(),
    );
    let direction = window.use_keyed_state(key, cx, |_, _| std::cell::Cell::new(present));
    let previous = direction.read(cx).replace(present);
    let mut transition = if present {
        enter_transition(enter_duration, cx)
    } else {
        exit_transition(cx)
    };
    if previous != present {
        let tokens = cx.theme().motion_tokens();
        transition = transition.easing(if previous {
            tokens.easing_enter.clone()
        } else {
            tokens.easing_exit.clone()
        });
    }
    Presence::new(id, present)
        .transition(transition)
        .sample(window, cx)
}

pub fn slide_offset(progress: f32, distance: Rems, window: &Window) -> Pixels {
    distance.to_pixels(window.rem_size()) * (1.0 - progress.clamp(0.0, 1.0))
}

/// 热词飞行的归一化进度（t 为 0..1 的墙钟进度）：与 `spring_step_response`
/// 同一条弹簧曲线，但除以它在 t=1 处的值——原始阶跃在 400ms 处只到
/// 0.9955，ghost 会在离终点 0.45% 的地方被真实词牌接管、跳一小格；
/// 归一化后交接帧精确落在终点。过冲峰值随除数同步放大，忽略不计。
pub fn fly_progress(t: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    spring_step_response(t) / spring_step_response(1.0)
}

fn spring_step_response(t: f32) -> f32 {
    let omega = SPRING_STIFFNESS.sqrt();
    let zeta = SPRING_DAMPING_COEF / (2.0 * omega);
    let time = t.clamp(0.0, 1.0) * DUR_FLY.as_secs_f32();
    let wd = omega * (1.0 - zeta * zeta).sqrt();
    let envelope = (-zeta * omega * time).exp();
    1.0 - envelope * ((wd * time).cos() + (zeta * omega / wd) * (wd * time).sin())
}

pub fn effective_duration(dur: Duration, reduce: bool) -> Duration {
    if reduce { Duration::ZERO } else { dur }
}

#[allow(dead_code)]
pub fn instant() -> Duration {
    Duration::from_millis(1)
}

#[allow(dead_code)]
fn animation_duration(dur: Duration, reduce: bool) -> Duration {
    effective_duration(dur, reduce).max(instant())
}

#[allow(dead_code)]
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

#[allow(dead_code)]
fn cubic(p1: f32, p2: f32, u: f32) -> f32 {
    let v = 1.0 - u;
    3.0 * v * v * u * p1 + 3.0 * v * u * u * p2 + u * u * u
}

#[allow(dead_code)]
pub fn enter(duration: Duration, reduce: bool) -> gpui_kit::Animation {
    gpui_kit::Animation::new(animation_duration(duration, reduce))
        .with_easing(move |t| bezier(EASE_OUT, t))
}

const PULSE_PERIOD: Duration = Duration::from_millis(1200);

#[allow(dead_code)]
pub fn pulse(reduce: bool) -> gpui_kit::Animation {
    if reduce {
        gpui_kit::Animation::new(instant()).with_easing(|_| 0.5)
    } else {
        gpui_kit::Animation::new(PULSE_PERIOD)
            .with_easing(|t| 0.5 - 0.5 * (std::f32::consts::TAU * t).cos())
            .repeat()
    }
}

// 进度补间已迁 gpui-base `transition()`（见 app::displayed_fraction）：
// 打断从当前采样值续算、反向按剩余距离缩短，不再自维护解析式补间。

#[allow(dead_code)] // 保留到后续动效迁移完成。
pub fn exit_hold(reduce: bool) -> Duration {
    effective_duration(DUR_EXIT, reduce)
}

pub fn fraction_percent(fraction: f32) -> f32 {
    fraction.clamp(0.0, 1.0) * 100.0
}

#[allow(dead_code)]
pub fn enter_after(duration: Duration, delay: Duration, reduce: bool) -> gpui_kit::Animation {
    if reduce {
        return enter(duration, reduce);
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

#[allow(dead_code)]
pub fn enter_when(duration: Duration, animate: bool, reduce: bool) -> gpui_kit::Animation {
    enter(if animate { duration } else { instant() }, reduce)
}

#[allow(dead_code)]
pub fn enter_after_when(
    duration: Duration,
    delay: Duration,
    animate: bool,
    reduce: bool,
) -> gpui_kit::Animation {
    if animate {
        enter_after(duration, delay, reduce)
    } else {
        enter(instant(), reduce)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui_kit::test]
    fn spring_tolerances_follow_target_units(cx: &mut gpui_kit::TestAppContext) {
        cx.update(gpui_kit::init);
        cx.update(|cx| {
            assert!(spring_snappy().epsilon() < 0.01);
            assert_eq!(spring_snappy_px().epsilon(), 0.1);
            assert!(spring_control(cx).epsilon() < 0.01);
            assert_eq!(spring_bounded_px(cx).epsilon(), 0.1);
        });
    }

    const UI_DURATIONS: &[(&str, Duration)] = &[
        ("DUR_MICRO", DUR_MICRO),
        ("DUR_POPOVER", DUR_POPOVER),
        ("DUR_LAYER", DUR_LAYER),
        ("DUR_EXIT", DUR_EXIT),
    ];

    #[test]
    fn pulse_collapses_when_reduce_motion_is_on() {
        assert!(pulse(true).oneshot, "关动效后 pulse 不循环");
        assert_eq!((pulse(true).easing)(0.0), 0.5, "静态灯保持中点亮度");
        assert!(!pulse(false).oneshot, "开动效时 pulse 循环");
        let easing = pulse(false).easing;
        assert!((easing(0.0)).abs() < 1e-3);
        assert!((easing(1.0)).abs() < 1e-3);
        assert!(((easing(0.5) - 1.0).abs() < 1e-3));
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
        let a = enter_after(DUR_POPOVER, STAGGER_STATS * 4, false);
        assert_eq!(a.duration, DUR_POPOVER + STAGGER_STATS * 4);
        assert!(a.duration <= Duration::from_millis(300));
        assert_eq!((a.easing)(0.0), 0.0);
        assert_eq!((a.easing)(0.1), 0.0);
        assert!(((a.easing)(1.0) - 1.0).abs() < 1e-3);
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
        let animation = enter(DUR_MICRO, true);
        assert_eq!(
            animation.duration,
            Duration::from_millis(1),
            "关掉动效后进场必须压到 1 ms（不是 0，gpui 拿时长做除数）"
        );
        assert_eq!(
            enter_after(DUR_POPOVER, STAGGER_STATS * 4, true).duration,
            Duration::from_millis(1)
        );
        assert_eq!(exit_hold(true), Duration::ZERO);
        assert_eq!(exit_hold(false), DUR_EXIT);
    }

    #[test]
    fn enter_when_collapses_to_instant_without_dropping_the_wrapper() {
        assert_eq!(enter_when(DUR_POPOVER, true, false).duration, DUR_POPOVER);
        assert_eq!(
            enter_after_when(DUR_POPOVER, STAGGER_STATS * 4, true, false).duration,
            DUR_POPOVER + STAGGER_STATS * 4
        );
        assert_eq!(enter_when(DUR_POPOVER, false, false).duration, instant());
        assert_eq!(
            enter_after_when(DUR_POPOVER, STAGGER_STATS * 4, false, false).duration,
            instant()
        );
        assert_eq!(instant(), Duration::from_millis(1));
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

    #[test]
    fn spring_pop_response_settles_with_a_small_overshoot() {
        assert!(spring_step_response(0.0).abs() < 1e-3, "起点不是 0");
        assert!(
            (spring_step_response(1.0) - 1.0).abs() < 0.01,
            "终点不落回 1：{}",
            spring_step_response(1.0)
        );
        let peak = (1..=100)
            .map(|i| spring_step_response(i as f32 / 100.0))
            .fold(f32::MIN, f32::max);
        assert!(
            peak > 1.05,
            "过冲太小，弹簧感会和普通 ease-out 无区别（ζ≈0.62 应约 1.09）：{peak}"
        );
        // 前半段必须单调上升（回弹只发生在过冲之后）
        let mut prev = spring_step_response(0.0);
        for i in 1..=40 {
            let v = spring_step_response(i as f32 / 100.0);
            assert!(v >= prev - 1e-3, "t={} 处提前回退", i as f32 / 100.0);
            prev = v;
        }
    }

    #[test]
    fn fly_progress_lands_exactly_on_the_target() {
        assert_eq!(fly_progress(0.0), 0.0);
        assert_eq!(fly_progress(-0.1), 0.0);
        assert_eq!(fly_progress(1.0), 1.0, "交接帧必须精确落位");
        assert_eq!(fly_progress(1.5), 1.0);
        // 交接前最后一帧（t=0.999）离终点不足 0.1%：500px 飞行不足半像素。
        // 原始阶跃在此处差 0.45%，被真实词牌接管时会跳一小格。
        assert!(
            (fly_progress(0.999) - 1.0).abs() < 1e-3,
            "终点未归一化：{}",
            fly_progress(0.999)
        );
        let peak = (1..=100)
            .map(|i| fly_progress(i as f32 / 100.0))
            .fold(f32::MIN, f32::max);
        assert!(peak > 1.05, "过冲比原始阶跃还小了：{peak}");
        let mut prev = fly_progress(0.0);
        for i in 1..=40 {
            let v = fly_progress(i as f32 / 100.0);
            assert!(v >= prev - 1e-3, "t={} 处提前回退", i as f32 / 100.0);
            prev = v;
        }
    }
}

#[cfg(test)]
pub(crate) fn motion_probe<F: FnMut(u8, &mut Window, &mut App) -> f32 + 'static>(
    cx: &mut gpui_kit::TestAppContext,
    sample: F,
) -> impl Fn(&mut gpui_kit::TestAppContext, u8, u64) -> (f32, usize) + use<F> {
    use gpui_kit::{Context, IntoElement, Render, div, px, size};
    struct Probe<F>(u8, F, f32);
    impl<F: FnMut(u8, &mut Window, &mut App) -> f32 + 'static> Render for Probe<F> {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.2 = (self.1)(self.0, window, cx);
            div()
        }
    }
    cx.update(gpui_kit::init);
    let handle = cx.open_window(size(px(100.), px(100.)), move |_, _| Probe(0, sample, 0.));
    cx.run_until_parked();
    move |cx, mode, ms| {
        cx.executor().advance_clock(Duration::from_millis(ms));
        handle
            .update(cx, |view, window, _| {
                view.0 = mode;
                window.refresh()
            })
            .unwrap();
        cx.run_until_parked();
        handle
            .update(cx, |view, window, cx| {
                (view.2, window.simulate_next_frame(cx))
            })
            .unwrap()
    }
}

#[gpui_kit::test]
fn motion_equalizer_clock(cx: &mut gpui_kit::TestAppContext) {
    let probe = motion_probe(cx, |_, window, cx| {
        equalizer_phase("eq", window, cx).unwrap_or(-1.)
    });
    assert_eq!(probe(cx, 0, 0).0, 0.);
    let (p, frames) = probe(cx, 0, 150);
    assert!((p - 0.125).abs() < 0.001, "phase={p}");
    assert!(frames > 0);
    for (offset, expected) in [(0., 0.146447), (1. / 3., 0.982963), (2. / 3., 0.370590)] {
        let wave = equalizer_bar_wave(Some(p), offset);
        assert!((wave - expected).abs() < 0.001, "wave={wave}");
    }
    cx.update(|cx| cx.set_reduce_motion(true));
    probe(cx, 0, 0);
    assert_eq!(probe(cx, 0, 0), (-1., 0));
    assert_eq!(equalizer_bar_wave(None, 0.), 0.5);
}

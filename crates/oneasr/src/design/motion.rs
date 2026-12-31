use std::time::Duration;

use gpui_kit::base::motion::{
    Easing, IterationCount, Keyframe, Keyframes, Presence, PresenceSample, Sequence, Timing,
    Transition, TransitionId, animate_keyframes,
};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{App, Pixels, Rems, Window};

pub const DUR_LAYER: Duration = Duration::from_millis(240);

pub const DUR_EXIT: Duration = Duration::from_millis(100);

/// 跨区飞行类运动（热词牌从输入框飞入词流）：位移远、要看得见轨迹，
/// 比一次性进场多给一拍；起飞间隔另计。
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

pub const PULSE_PERIOD: Duration = Duration::from_millis(1200);

/// 内置字体下载完成后，圆环合拢并过渡到对勾的时长。
pub const DUR_FONT_RING_COMPLETE: Duration = Duration::from_millis(420);

/// 官方 spring（gpui-base）版的 SNAPPY：选中块类滑动指标专用手感。
/// ω=√520 → 周期≈275ms；阻尼比 ζ=28/(2√520)≈0.62，约 9% 过冲——
/// 滑过去再回弹半步才是弹簧感，ζ=0.79 的旧值基本看不出回弹，体感
/// 和普通缓动无异。业务层按用途选用下方函数，不许在 UI 里裸写
/// 时长或阻尼。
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

/// 浮层进场略过冲，位移与控制挂载的透明度分开采样。
const OVERLAY_SPRING_RESPONSE: Duration = Duration::from_millis(210);
const OVERLAY_SPRING_DAMPING: f32 = 0.76;

pub fn spring_overlay() -> gpui_kit::base::motion::Spring {
    gpui_kit::base::motion::Spring::new(OVERLAY_SPRING_RESPONSE)
        .with_damping(OVERLAY_SPRING_DAMPING)
}

pub fn spring_overlay_px() -> gpui_kit::base::motion::Spring {
    spring_overlay().with_epsilon(0.1)
}

/// 关闭时也要采样，为下次展开保留起点和速度；彻底卸载后立即复位，
/// 不再为不可见的弹簧尾段请求动画帧。
pub fn overlay_slide_offset(
    id: impl Into<TransitionId>,
    open: bool,
    mounted: bool,
    closed_offset: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> Pixels {
    let spring = if open || mounted {
        spring_overlay_px()
    } else {
        spring_overlay_px().with_travel(false)
    };
    gpui_kit::base::motion::spring(
        (id.into(), "slide"),
        if open {
            gpui_kit::px(0.)
        } else {
            closed_offset
        },
        spring,
        window,
        cx,
    )
}

/// 普通控件的归一化进度沿用主题的临界阻尼。
pub fn spring_control(cx: &App) -> gpui_kit::base::motion::Spring {
    cx.theme().motion_tokens().spring_control
}

/// 有界高度沿用主题位移的响应时间与像素容差，临界阻尼避免过冲。
pub fn spring_bounded_px(cx: &App) -> gpui_kit::base::motion::Spring {
    cx.theme().motion_tokens().spring_move.with_damping(1.0)
}

/// 同一面板只按选择模式入场，逐行浏览时复用已完成的序列。
pub fn detail_mode_key(panel_id: &str, count: usize) -> gpui_kit::ElementId {
    let mode = match count {
        0 => "empty",
        1 => "single",
        _ => "multi",
    };
    gpui_kit::ElementId::Name(format!("{panel_id}-{mode}-enter").into())
}

pub fn inspector_mode_opacity(progress: f32) -> f32 {
    0.72 + 0.28 * progress.clamp(0.0, 1.0)
}

pub fn inspector_opacity(panel_id: &str, count: usize, window: &mut Window, cx: &mut App) -> f32 {
    inspector_mode_opacity(enter_progress(
        detail_mode_key(panel_id, count),
        cx.theme().motion_tokens().duration_fast,
        window,
        cx,
    ))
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

/// 采样内置字体完成过渡（0.0 = 下载刚结束，1.0 = 对勾落位）；减少动态效果时直接返回 1.0。
pub fn font_ring_complete_progress(elapsed: Duration, cx: &App) -> f32 {
    if cx.reduce_motion() {
        return 1.0;
    }
    let sample = Timing::new(DUR_FONT_RING_COMPLETE)
        .ease(cx.theme().motion_tokens().easing_move.clone())
        .sample(elapsed);
    if sample.active {
        sample.directed_progress.clamp(0.0, 1.0)
    } else {
        1.0
    }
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

pub fn fraction_percent(fraction: f32) -> f32 {
    fraction.clamp(0.0, 1.0) * 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inspector_opacity_is_bounded_and_monotone() {
        assert_eq!(inspector_mode_opacity(-1.), 0.72);
        let mut previous = inspector_mode_opacity(0.);
        assert!(previous >= 0.7);
        for step in 1..=100 {
            let value = inspector_mode_opacity(step as f32 / 100.);
            assert!(value >= previous);
            previous = value;
        }
        assert_eq!(previous, 1.);
        assert_eq!(inspector_mode_opacity(2.), 1.);
    }

    #[gpui_kit::test]
    fn inspector_modes_replay_only_after_leaving(cx: &mut gpui_kit::TestAppContext) {
        let probe = motion_probe(cx, |count, window, cx| {
            inspector_opacity("detail", count.into(), window, cx)
        });
        assert_eq!(probe(cx, 1, 0).0, 0.72);
        assert_eq!(probe(cx, 1, 120).0, 1.);
        assert_eq!(probe(cx, 1, 0), (1., 0));
        assert_eq!(probe(cx, 2, 0).0, 0.72);
        assert!((0.72..1.).contains(&probe(cx, 3, 60).0));
        assert_eq!(probe(cx, 3, 60).0, 1.);
        assert_eq!(probe(cx, 1, 0).0, 0.72);
        cx.update(|cx| cx.set_reduce_motion(true));
        assert_eq!(probe(cx, 2, 0).0, 1.);
    }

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

    #[gpui_kit::test]
    fn ui_durations_and_theme_tiers_respect_ordering(cx: &mut gpui_kit::TestAppContext) {
        cx.update(gpui_kit::init);
        cx.update(|cx| {
            let tokens = cx.theme().motion_tokens();
            let cap = Duration::from_millis(300);
            assert!(DUR_EXIT < tokens.duration_fast);
            assert!(tokens.duration_fast < tokens.duration_normal);
            assert!(tokens.duration_normal < DUR_LAYER);
            assert!(DUR_LAYER <= cap);
            assert!(DELAY_HOVER_OPEN > DUR_LAYER);
            assert!(DELAY_HOVER_OPEN > DELAY_HOVER_CLOSE);
            assert!(tokens.duration_normal + STAGGER_STATS * 4 <= cap);
        });
    }

    #[gpui_kit::test]
    fn presence_sample_reverses_without_position_jump(cx: &mut gpui_kit::TestAppContext) {
        let probe = motion_probe(cx, |mode, window, cx| {
            presence_sample("panel", mode != 0, DUR_LAYER, window, cx).progress
        });
        probe(cx, 1, 0);
        let entering = probe(cx, 1, 80).0;
        assert!(entering > 0.0 && entering < 1.0);
        // 同一时刻改向，首帧位置必须与上一段的采样一致。
        assert_eq!(probe(cx, 0, 0).0, entering);
        let exiting = probe(cx, 0, 40).0;
        assert!(exiting > 0.0 && exiting < entering);
        assert_eq!(probe(cx, 1, 0).0, exiting);
    }

    #[gpui_kit::test]
    fn overlay_spring_lifecycle(cx: &mut gpui_kit::TestAppContext) {
        assert!(spring_overlay().epsilon() < 0.01);
        assert_eq!(spring_overlay_px().epsilon(), 0.1);
        // mode: 0 = 卸载静止，1 = 打开，2 = 退场挂载中。
        let probe = motion_probe(cx, |mode, w, cx| {
            f32::from(overlay_slide_offset(
                "panel",
                mode == 1,
                mode != 0,
                gpui_kit::px(100.),
                w,
                cx,
            ))
        });
        assert_eq!(probe(cx, 0, 0), (100., 0));
        assert_eq!(probe(cx, 1, 0).0, 100.);
        let peak = probe(cx, 1, 162).0;
        assert!((-3.0..-2.0).contains(&peak), "peak={peak}");
        probe(cx, 1, 1000);
        assert_eq!(probe(cx, 1, 0), (0., 0));
        probe(cx, 2, 0);
        let mid = probe(cx, 2, 40).0;
        assert!(mid > 0. && mid < 100.);
        assert_eq!(probe(cx, 1, 0).0, mid);
        assert!(probe(cx, 1, 1).0 > mid);
        // 退场结束后立即卸载：弹簧归位且不再为不可见尾段请求帧。
        probe(cx, 2, 0);
        let exiting = probe(cx, 2, 40).0;
        assert!(exiting > 0. && exiting < 100.);
        assert_eq!(probe(cx, 0, 0).0, 100.);
        assert_eq!(probe(cx, 0, 0), (100., 0));
        assert_eq!(probe(cx, 1, 0).0, 100.);
        cx.update(|cx| cx.set_reduce_motion(true));
        probe(cx, 0, 0);
        assert_eq!(probe(cx, 1, 0), (0., 0));
    }

    #[test]
    fn fraction_percent_maps_fraction_to_gpui_kit_scale() {
        assert_eq!(fraction_percent(0.0), 0.0);
        assert_eq!(fraction_percent(0.4), 40.0);
        assert_eq!(fraction_percent(1.0), 100.0);
        assert_eq!(fraction_percent(1.5), 100.0);
    }

    #[test]
    fn fly_step_response_settles_with_a_small_overshoot() {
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

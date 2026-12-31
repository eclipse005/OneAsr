//! 滚动数字：剩余时间这类会跳变的数字逐位滚动（官方 Base `transition`
//! 逐位采样，模式同官方 motion 示例的 Sliding time）。
//!
//! 正常倒计时（每秒小步前进）只向下滚（`advance_down`）；估计反增、大幅跳变、
//! 换阶段/重跑/换语言/换秒分格式或系统 `reduce_motion` 时直接落位，绝不反向
//! 长距离滚动。非数字字符原样占位。

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::base::motion::{Easing, Transition, transition};
use gpui_kit::*;
use oneasr_core::i18n::UiLang;

use crate::design::motion;

/// 数字格尺寸（按 META 12px tabular 字体）：宽略放防止裁字，高度对齐行高。
const DIGIT_W: f32 = 8.0;
const DIGIT_H: f32 = 16.0;
/// ETA 文本发布上限：同一 `(job, stage)` 最多每 1 秒刷新一次显示。
const REFRESH_INTERVAL: Duration = Duration::from_secs(1);
/// 秒数单次减少达到该跨度视为大幅跳变（如回退重算、换模型估速），落位不滚动。
const BIG_JUMP_SECS: u64 = 15;

struct RollingState {
    targets: Rc<RefCell<Vec<f32>>>,
}

/// 一次 ETA 显示决策：`text = None` 时隐藏剩余时间（只留当前阶段文案），
/// `animate = false` 时数字直接落位不滚动。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RemainingDecision {
    pub text: Option<String>,
    pub animate: bool,
}

#[derive(Default)]
struct ThrottleInner {
    key: Option<(String, String)>,
    lang: Option<UiLang>,
    last_publish: Option<Instant>,
    published_text: Option<String>,
    published_num: Option<u64>,
    published_secs: Option<u64>,
    published_animate: bool,
}

/// 以 `(job, stage)` 为键的 1Hz ETA 节流器：无新估计时不按墙钟自行减秒，
/// 所有共用同一来源的界面读同一份已发布结果。用 `RefCell` 内部可变性，
/// 使只读借用 `&OneAsrApp` 的渲染路径也能安全共享同一来源状态。
#[derive(Default)]
pub(crate) struct RemainingThrottle {
    inner: RefCell<ThrottleInner>,
}

impl RemainingThrottle {
    pub(crate) fn update(
        &self,
        job: &str,
        stage: &str,
        estimate: Option<Duration>,
        lang: UiLang,
        now: Instant,
    ) -> RemainingDecision {
        let secs_now = estimate.map(|d| d.as_secs());
        let text_now = estimate.and_then(|d| crate::i18n::remaining_in(lang, d));
        let num_now = secs_now.map(|secs| if secs < 90 { secs } else { (secs + 30) / 60 });
        let mut s = self.inner.borrow_mut();
        let key = (job.to_owned(), stage.to_owned());

        // 阶段变化 / 任务重跑（job key 变）/ 语言格式变化：立即重置，直接落位。
        if s.key.as_ref() != Some(&key) || s.lang != Some(lang) {
            s.key = Some(key);
            s.lang = Some(lang);
            s.last_publish = Some(now);
            s.published_text = text_now.clone();
            s.published_num = num_now;
            s.published_secs = secs_now;
            s.published_animate = false;
            return RemainingDecision {
                text: text_now,
                animate: false,
            };
        }

        // 无可靠估计或 0s（阶段收尾）：立即收起剩余时间，不提前宣布完成。
        if text_now.is_none() {
            s.last_publish = Some(now);
            s.published_text = None;
            s.published_num = None;
            s.published_secs = None;
            s.published_animate = false;
            return RemainingDecision {
                text: None,
                animate: false,
            };
        }

        // 从隐藏恢复显示时立即给出，不被 1Hz 节流窗口压住。
        let due = s
            .last_publish
            .is_none_or(|at| now.saturating_duration_since(at) >= REFRESH_INTERVAL);
        if s.published_text.is_none() || due {
            // 文案未变不算一次发布：不推进节流时钟，也不动正在跑的过渡。
            if s.published_text.is_some() && s.published_text == text_now {
                return RemainingDecision {
                    text: text_now,
                    animate: s.published_animate,
                };
            }
            let prev_num = s.published_num.unwrap_or(0);
            let prev_secs = s.published_secs.unwrap_or(0);
            let next_num = num_now.unwrap_or(0);
            let next_secs = secs_now.unwrap_or(0);
            let branch_changed = (prev_secs < 90) != (next_secs < 90);
            let big_jump = prev_secs.abs_diff(next_secs) >= BIG_JUMP_SECS;
            // 只有正常的小幅递减才向下滚一格；数值反增/大跳/跨 89↔90 格式直接落位。
            let animate =
                next_num < prev_num && !branch_changed && !big_jump && s.published_text.is_some();
            s.last_publish = Some(now);
            s.published_text = text_now.clone();
            s.published_num = num_now;
            s.published_secs = secs_now;
            s.published_animate = animate;
            return RemainingDecision {
                text: text_now,
                animate,
            };
        }

        // 节流窗口内：保留上一次已发布的文本与滚动决策，所有界面读同一份结果。
        RemainingDecision {
            text: s.published_text.clone(),
            animate: s.published_animate,
        }
    }
}

/// 把节流决策渲染为滚动数字；无可靠估计 / 0s 返回 `None` 由调用方隐藏。
pub(crate) fn remaining_rolling(
    id: &str,
    decision: &RemainingDecision,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    decision
        .text
        .as_deref()
        .map(|text| rolling_digits(id, text, decision.animate, window, cx))
}

/// 把累加目标推到指定数字（向下滚动，仅在允许倒计时滚动时调用）。
pub(crate) fn advance_down(current: f32, digit: u8) -> f32 {
    let visible = (current.floor() as i32).rem_euclid(10);
    current - (visible - i32::from(digit)).rem_euclid(10) as f32
}

fn digit_step(prev: f32, digit: u8, snap: bool) -> f32 {
    if prev.is_nan() || snap {
        f32::from(digit)
    } else {
        advance_down(prev, digit)
    }
}

fn sample_digit(
    id: &str,
    ix: usize,
    target: f32,
    snap: bool,
    window: &mut Window,
    cx: &mut App,
) -> f32 {
    let policy = if snap {
        Transition::new(Duration::ZERO)
    } else {
        Transition::new(motion::DUR_LAYER).easing(Easing::EaseInOut)
    };
    transition(
        ("rolling-digit", format!("{id}-{ix}")),
        target,
        policy,
        window,
        cx,
    )
}

fn digit_cell(digit: i32, top: f32) -> impl IntoElement {
    div()
        .absolute()
        .top(px(top))
        .w_full()
        .h(px(DIGIT_H))
        .flex()
        .items_center()
        .justify_center()
        .child(digit.rem_euclid(10).to_string())
}

/// 一段带滚动数字的文本。字体大小/颜色/tabular 字特性由父容器继承；
/// `animate = false` 或系统 `reduce_motion` 时直接落位且不请求后续动画帧。
pub(crate) fn rolling_digits(
    id: &str,
    text: &str,
    animate: bool,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let snap = !animate || cx.reduce_motion();
    let state = window.use_keyed_state(
        ElementId::Name(format!("rolling-{id}").into()),
        cx,
        |_, _| RollingState {
            targets: Rc::new(RefCell::new(Vec::new())),
        },
    );
    let targets = state.read(cx).targets.clone();
    let mut targets = targets.borrow_mut();
    if targets.len() < text.chars().count() {
        // NaN 标记未初始化位置，首帧直接落在显示数字上不滚动。
        targets.resize(text.chars().count(), f32::NAN);
    }

    let mut row = div()
        .id(ElementId::Name(format!("rolling-row-{id}").into()))
        .test_support()
        .flex()
        .items_center()
        .aria_label(text.to_owned());
    for (ix, ch) in text.chars().enumerate() {
        if let Some(digit) = ch.to_digit(10) {
            let digit = digit as u8;
            let current = digit_step(targets[ix], digit, snap);
            targets[ix] = current;
            let value = sample_digit(id, ix, current, snap, window, cx);
            let whole = value.floor();
            let visible = whole as i32;
            let offset = (value - whole) * DIGIT_H;
            row = row.child(
                div()
                    .relative()
                    .w(px(DIGIT_W))
                    .h(px(DIGIT_H))
                    .flex_shrink_0()
                    .overflow_hidden()
                    .child(digit_cell(visible, -offset))
                    .child(digit_cell(visible + 1, DIGIT_H - offset)),
            );
        } else {
            row = row.child(div().flex_shrink_0().child(ch.to_string()));
        }
    }
    row.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{RemainingDecision, RemainingThrottle, advance_down};
    use oneasr_core::i18n::UiLang;
    use std::time::{Duration, Instant};

    #[gpui_kit::test]
    fn rolling_digits_snap_and_reduce_motion_land_without_frames(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        use gpui_kit::AppContext as _;
        use gpui_kit::{Context, IntoElement, Render, Window, div, px, size};
        use std::cell::Cell;

        struct Probe {
            prev: Cell<f32>,
            digit: Cell<u8>,
            animate: Cell<bool>,
            sampled: Cell<f32>,
        }
        impl Render for Probe {
            fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let snap = !self.animate.get() || cx.reduce_motion();
                let current = super::digit_step(self.prev.get(), self.digit.get(), snap);
                self.prev.set(current);
                self.sampled.set(super::sample_digit(
                    "probe-eta",
                    0,
                    current,
                    snap,
                    window,
                    cx,
                ));
                div()
            }
        }

        cx.update(gpui_kit::init);
        cx.update(|cx| cx.set_reduce_motion(false));
        let handle = cx.open_window(size(px(120.), px(40.)), |_, _| Probe {
            prev: Cell::new(f32::NAN),
            digit: Cell::new(3),
            animate: Cell::new(true),
            sampled: Cell::new(0.0),
        });
        cx.run_until_parked();

        let sample = |cx: &mut gpui_kit::TestAppContext| {
            handle.update(cx, |view, _, _| view.sampled.get()).unwrap()
        };
        assert_eq!(sample(cx), 3.0, "首帧直接落在 3");

        // 正常递减（3 → 2，允许滚动）：未推进时钟时仍在起点附近，证明走的是动画路径。
        handle
            .update(cx, |view, window, _| {
                view.digit.set(2);
                view.animate.set(true);
                window.refresh();
            })
            .unwrap();
        let animating = sample(cx);
        assert!(
            (animating - 3.0).abs() < 1e-4,
            "正常滚动首帧从 3 起步：{animating}"
        );

        // 反增（目标数字变大）走 snap：必须立刻落在新数字、不回退长滚也不请求帧。
        handle
            .update(cx, |view, window, _| {
                view.digit.set(9);
                view.animate.set(false);
                window.refresh();
            })
            .unwrap();
        assert_eq!(
            sample(cx),
            9.0,
            "snap 反增必须首帧直接落在 9 而非从 3 向下滚"
        );

        // reduce_motion：即便业务层 animate=true，也直达目标数字且不请求动画帧。
        cx.update(|cx| cx.set_reduce_motion(true));
        handle
            .update(cx, |view, window, _| {
                view.digit.set(4);
                view.animate.set(true);
                window.refresh();
            })
            .unwrap();
        assert_eq!(sample(cx), 4.0, "reduce_motion 直达 4");
        cx.update_window(handle.into(), |_, window, cx| {
            // 先消费 refresh() 排下的那一帧重绘回调，再确认后续没有动画持续请求帧。
            let _ = window.simulate_next_frame(cx);
            assert_eq!(
                window.simulate_next_frame(cx),
                0,
                "reduce_motion 不应请求帧"
            );
        })
        .unwrap();
    }

    #[test]
    fn advance_down_rolls_backwards_and_wraps() {
        assert_eq!(advance_down(5.0, 4), 4.0);
        assert_eq!(advance_down(4.0, 4), 4.0);
        assert_eq!(advance_down(0.0, 9), -1.0);
        assert_eq!(advance_down(12.3, 9), 9.3);
        assert_eq!(advance_down(-1.3, 8), -1.3, "可见数字已是目标则不动");
        assert_eq!(advance_down(-1.3, 7), -2.3);
    }

    fn at(base: Instant, ms: u64) -> Instant {
        base + Duration::from_micros(ms * 1000)
    }

    #[test]
    fn eta_throttle_caps_at_one_hz_and_never_self_decrements() {
        let throttle = RemainingThrottle::default();
        let base = Instant::now();
        let first = throttle.update(
            "job-1",
            "transcribing",
            Some(Duration::from_secs(60)),
            UiLang::Zh,
            base,
        );
        assert_eq!(
            first,
            RemainingDecision {
                text: Some("剩余约 60 秒".to_owned()),
                animate: false,
            }
        );

        // 1Hz 窗口内的轻微波动不发布新值。
        let held = throttle.update(
            "job-1",
            "transcribing",
            Some(Duration::from_secs(58)),
            UiLang::Zh,
            at(base, 400),
        );
        assert_eq!(held.text.as_deref(), Some("剩余约 60 秒"));

        // 引擎没有新估计时，即使过了 1 秒也绝不按墙钟减成 59 秒。
        let no_new = throttle.update(
            "job-1",
            "transcribing",
            Some(Duration::from_secs(60)),
            UiLang::Zh,
            at(base, 1000),
        );
        assert_eq!(no_new.text.as_deref(), Some("剩余约 60 秒"));

        // 满 1 秒有新估计才发布新值（57 秒而非墙钟推出来的 59 秒），正常递减允许滚动。
        let published = throttle.update(
            "job-1",
            "transcribing",
            Some(Duration::from_secs(57)),
            UiLang::Zh,
            at(base, 1300),
        );
        assert_eq!(
            published,
            RemainingDecision {
                text: Some("剩余约 57 秒".to_owned()),
                animate: true,
            }
        );
    }

    #[test]
    fn eta_throttle_lands_directly_on_increase_and_big_jump_and_oscillation() {
        let throttle = RemainingThrottle::default();
        let base = Instant::now();
        throttle.update(
            "job-1",
            "transcribing",
            Some(Duration::from_secs(60)),
            UiLang::Zh,
            base,
        );

        // 节流窗口内多次反增/89↔90 抖动都不刷屏（最多 1Hz 发布）。
        assert_eq!(
            throttle
                .update(
                    "job-1",
                    "transcribing",
                    Some(Duration::from_secs(70)),
                    UiLang::Zh,
                    at(base, 100),
                )
                .text
                .as_deref(),
            Some("剩余约 60 秒")
        );
        assert_eq!(
            throttle
                .update(
                    "job-1",
                    "transcribing",
                    Some(Duration::from_secs(90)),
                    UiLang::Zh,
                    at(base, 200),
                )
                .text
                .as_deref(),
            Some("剩余约 60 秒")
        );
        assert_eq!(
            throttle
                .update(
                    "job-1",
                    "transcribing",
                    Some(Duration::from_secs(89)),
                    UiLang::Zh,
                    at(base, 300),
                )
                .text
                .as_deref(),
            Some("剩余约 60 秒")
        );

        // 1 秒到点发布反增：直接落位，不调用 advance_down 长距离滚动。
        let increased = throttle.update(
            "job-1",
            "transcribing",
            Some(Duration::from_secs(75)),
            UiLang::Zh,
            at(base, 1000),
        );
        assert_eq!(
            increased,
            RemainingDecision {
                text: Some("剩余约 75 秒".to_owned()),
                animate: false,
            }
        );

        // 大幅跳变（75s → 30s，跨度 45s >= 15s）到点直接落位。
        let jumped = throttle.update(
            "job-1",
            "transcribing",
            Some(Duration::from_secs(30)),
            UiLang::Zh,
            at(base, 2100),
        );
        assert_eq!(
            jumped,
            RemainingDecision {
                text: Some("剩余约 30 秒".to_owned()),
                animate: false,
            }
        );

        // 跨 89/90 格式边界到点切换分钟口径时直接落位，不把 89 滚成 2。
        let to_minutes = throttle.update(
            "job-1",
            "transcribing",
            Some(Duration::from_secs(90)),
            UiLang::Zh,
            at(base, 3200),
        );
        assert_eq!(
            to_minutes,
            RemainingDecision {
                text: Some("剩余约 2 分钟".to_owned()),
                animate: false,
            }
        );
    }

    #[test]
    fn eta_throttle_repeated_reads_share_same_animate_decision() {
        let throttle = RemainingThrottle::default();
        let base = Instant::now();
        throttle.update(
            "job-1",
            "transcribing",
            Some(Duration::from_secs(30)),
            UiLang::Zh,
            base,
        );
        // 反增发布为直接落位：同一帧内先后读取的多个界面（详情、底栏）拿到完全一致的结果。
        let first = throttle.update(
            "job-1",
            "transcribing",
            Some(Duration::from_secs(50)),
            UiLang::Zh,
            at(base, 1000),
        );
        let second = throttle.update(
            "job-1",
            "transcribing",
            Some(Duration::from_secs(50)),
            UiLang::Zh,
            at(base, 1000),
        );
        assert_eq!(first, second);
        assert!(!second.animate, "第二个消费者不能拿到 animate=true 去反滚");

        // 正常递减发布为滚动：节流窗口内的重复读取同样保持同一份 animate 决策。
        let down1 = throttle.update(
            "job-1",
            "transcribing",
            Some(Duration::from_secs(48)),
            UiLang::Zh,
            at(base, 2100),
        );
        let down2 = throttle.update(
            "job-1",
            "transcribing",
            Some(Duration::from_secs(47)),
            UiLang::Zh,
            at(base, 2150),
        );
        assert_eq!(down1, down2);
        assert!(down2.animate);
    }

    #[test]
    fn eta_throttle_resets_on_stage_job_restart_and_format_change() {
        let throttle = RemainingThrottle::default();
        let base = Instant::now();
        throttle.update(
            "job-1",
            "transcribing",
            Some(Duration::from_secs(60)),
            UiLang::Zh,
            base,
        );

        // 同任务内换阶段：立即重置节流窗口并直接落位。
        let stage = throttle.update(
            "job-1",
            "aligning",
            Some(Duration::from_secs(120)),
            UiLang::Zh,
            at(base, 100),
        );
        assert_eq!(
            stage,
            RemainingDecision {
                text: Some("剩余约 2 分钟".to_owned()),
                animate: false,
            }
        );

        // 同任务重跑：job 键（含运行 job_id）变了，即使阶段名相同也立即重置。
        let restarted = throttle.update(
            "job-2",
            "aligning",
            Some(Duration::from_secs(45)),
            UiLang::Zh,
            at(base, 150),
        );
        assert_eq!(
            restarted,
            RemainingDecision {
                text: Some("剩余约 45 秒".to_owned()),
                animate: false,
            }
        );

        // 界面语言格式变化：不等 1Hz 节流，立即重排为新语言文案并落位。
        let en = throttle.update(
            "job-2",
            "aligning",
            Some(Duration::from_secs(44)),
            UiLang::En,
            at(base, 200),
        );
        assert_eq!(
            en,
            RemainingDecision {
                text: Some("~44s left".to_owned()),
                animate: false,
            }
        );
    }

    #[test]
    fn eta_throttle_hides_on_zero_or_missing_and_recovers_directly() {
        let throttle = RemainingThrottle::default();
        let base = Instant::now();
        throttle.update(
            "job-1",
            "transcribing",
            Some(Duration::from_secs(5)),
            UiLang::Zh,
            base,
        );
        assert_eq!(
            throttle
                .update(
                    "job-1",
                    "transcribing",
                    Some(Duration::ZERO),
                    UiLang::Zh,
                    at(base, 100),
                )
                .text,
            None,
            "0s 不显示剩余时间、不提前宣布完成"
        );
        let recovered = throttle.update(
            "job-1",
            "transcribing",
            Some(Duration::from_secs(9)),
            UiLang::Zh,
            at(base, 200),
        );
        assert_eq!(recovered.text.as_deref(), Some("剩余约 9 秒"));
        assert_eq!(
            throttle
                .update("job-1", "transcribing", None, UiLang::Zh, at(base, 250))
                .text,
            None,
            "无可靠估计时隐藏"
        );
    }
}

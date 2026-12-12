//! 拖入文件落位飞行：文件从落点以弹簧飞进队列行（与热词牌飞行同型）。
//!
//! 落点在拖拽移动时 latch（`on_drop` 的监听拿不到坐标，`on_drag_move`
//! 的 `ev.event.position` 才是现成的），松手时刻按同一口墙钟起飞。
//! 终点每帧由行根部的 `on_prepaint` 量回来——队列会滚到最底部、
//! 是虚拟列表，起飞时把落点存死会在滚动后撞墙。同形取舍同 fly：
//! ghost 只克隆「行首身份」（40px 媒体格 + 文件名），不克隆整行
//! （行挂着点击/菜单/焦点，克隆必然漂移）。

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, Sizable};
use gpui_kit::*;

use crate::design::Ink;
use crate::design::motion;
use crate::design::tokens::{fs, radius, space};
use crate::ui::motion::fly::Rect;

/// 落点小卡尺寸：约系统拖影的大小感，落位时撑到整行。
pub(crate) const CHIP_W: f32 = 240.0;
pub(crate) const CHIP_H: f32 = 48.0;
/// 同批起飞的 ghost 上限：拖入一文件夹几百个文件时不许满屏飞卡，
/// 超出上限的行直接出现（与行内高亮一致）。
pub(crate) const MAX_GHOSTS: usize = 8;

/// 沿 from→to 插值：位置吃 `p_pos`（可 >1：弹簧过冲照单全收），
/// 宽高吃 `p_size`（调用方钳 ≤1，行框不跟着橡皮胀）。
pub(crate) fn rect_at(from: Rect, to: Rect, p_pos: f32, p_size: f32) -> Rect {
    let lerp = |a: f32, b: f32, p: f32| a + (b - a) * p;
    (
        lerp(from.0, to.0, p_pos),
        lerp(from.1, to.1, p_pos),
        lerp(from.2, to.2, p_size),
        lerp(from.3, to.3, p_size),
    )
}

/// 落点小卡的初始矩形：以落点为中心、钳在窗口内（贴边落下不许半张卡在窗外）。
pub(crate) fn chip_rect(center: (f32, f32), window: (f32, f32)) -> Rect {
    let clamp_into = |v: f32, span: f32, size: f32| v.clamp(0.0, (span - size).max(0.0));
    (
        clamp_into(center.0 - CHIP_W / 2.0, window.0, CHIP_W),
        clamp_into(center.1 - CHIP_H / 2.0, window.1, CHIP_H),
        CHIP_W,
        CHIP_H,
    )
}

/// 这批最多起飞几张 ghost（纯函数，调用点不分支）。
pub(crate) fn flight_batch(count: usize) -> usize {
    count.min(MAX_GHOSTS)
}

/// 飞行中的真行该不该隐身（纯函数，单测守真值表）：有飞行在册、
/// 未结束（同一口墙钟 `started + DUR_FLY`）、且动效开着。
pub(crate) fn row_hidden(has_flight: bool, ended: bool, reduce: bool) -> bool {
    has_flight && !ended && !reduce
}

#[derive(Clone)]
struct DropFlight {
    task_id: String,
    name: String,
    video: bool,
    from: Rect,
    started: Instant,
    generation: u64,
}

#[derive(Default)]
pub(crate) struct DropFlyStore {
    flights: Vec<DropFlight>,
    bounds: HashMap<String, Rect>,
    next_generation: u64,
}

pub(crate) type DropFlyShared = Rc<RefCell<DropFlyStore>>;

/// 队列行渲染时的一次性飞行上下文（隐身判定已在本帧算好，
/// store 供行根部量测回写 bounds）：收成一个参数而不是往
/// `row()` 上继续堆位置参数。
pub(crate) struct RowDrop<'a> {
    pub(crate) hidden: bool,
    pub(crate) store: &'a DropFlyShared,
}

/// 同批落点起飞登记（在 `on_drop` 处理里调用，row 在下一帧挂载）。
/// `items` 是 (task_id, 文件名, 是否视频)。reduce-motion 时不建飞行。
pub(crate) fn register(
    store: &DropFlyShared,
    items: &[(String, String, bool)],
    center: (f32, f32),
    window_size: (f32, f32),
    now: Instant,
) {
    if motion::reduce_motion() || items.is_empty() {
        return;
    }
    let count = flight_batch(items.len());
    let from = chip_rect(center, window_size);
    let mut store = store.borrow_mut();
    for (ix, (task_id, name, video)) in items.iter().take(count).enumerate() {
        store.next_generation += 1;
        let generation = store.next_generation;
        store.flights.push(DropFlight {
            task_id: task_id.clone(),
            name: name.clone(),
            video: *video,
            from,
            started: now + crate::ui::motion::fly::flight_delay(ix, count),
            generation,
        });
    }
}

/// 行根部 `on_prepaint` 回调：只记在册飞行的行（量测不留历史包袱）。
pub(crate) fn record_bounds(store: &DropFlyShared, task_id: &str, bounds: Rect) {
    let mut store = store.borrow_mut();
    if store.flights.iter().any(|f| f.task_id == task_id) {
        store.bounds.insert(task_id.to_owned(), bounds);
    }
}

/// 渲染期真行隐身判定（按同一口墙钟采样，与 ghost 显隐同帧交接）。
pub(crate) fn is_row_hidden(store: &DropFlyShared, task_id: &str, now: Instant) -> bool {
    let store = store.borrow();
    match store.flights.iter().find(|f| f.task_id == task_id) {
        Some(flight) => row_hidden(
            true,
            now >= flight.started + motion::DUR_FLY,
            motion::reduce_motion(),
        ),
        None => false,
    }
}

/// 清理：结束/关动效切换/任务已删的飞行撤册；bounds 只留还在飞的行。
pub(crate) fn prune(store: &DropFlyShared, now: Instant, exists: &dyn Fn(&str) -> bool) {
    let mut store = store.borrow_mut();
    if motion::reduce_motion() {
        store.flights.clear();
        store.bounds.clear();
        return;
    }
    store
        .flights
        .retain(|flight| now < flight.started + motion::DUR_FLY && exists(&flight.task_id));
    let live: std::collections::HashSet<String> =
        store.flights.iter().map(|f| f.task_id.clone()).collect();
    store.bounds.retain(|id, _| live.contains(id.as_str()));
}

/// 还有飞行在册（在飞或排队）时为真，调用方据此申请下一帧。
pub(crate) fn is_active(store: &DropFlyShared, _now: Instant) -> bool {
    !store.borrow().flights.is_empty()
}

// store 住在 OneAsrApp 字段上（单例根实体）：登记发生在 drop 事件
// 处理里，use_keyed_state 要绘制阶段上下文、事件处理里调会 panic，
// 所以不照热词的 keyed-state 挂法——形状同型、挂法适配触发时机。

/// 飞行中的 ghost 层（窗口坐标，直接挂根上）。位置按墙钟采样
/// `fly_progress`（不挂 `with_animation`：那口时钟会和交接帧差一格，
/// fly.rs 注释钉死的教训）。还没起飞的排队帧不渲染；
/// 终点未量到（刚松手那一帧列表还没挂载）时停在落点小卡。
pub(crate) fn layer(store: &DropFlyShared, now: Instant, ink: &Ink) -> Vec<AnyElement> {
    if motion::reduce_motion() {
        return Vec::new();
    }
    let store = store.borrow();
    let mut out = Vec::new();
    for flight in &store.flights {
        if now < flight.started || now >= flight.started + motion::DUR_FLY {
            continue;
        }
        let t = (now - flight.started).as_secs_f32() / motion::DUR_FLY.as_secs_f32();
        let to = store
            .bounds
            .get(&flight.task_id)
            .copied()
            .unwrap_or(flight.from);
        let (x, y, w, h) = rect_at(
            flight.from,
            to,
            motion::fly_progress(t),
            motion::bezier(motion::EASE_OUT, t),
        );
        out.push(
            div()
                .id(ElementId::Name(
                    format!("drop-fly-{}", flight.generation).into(),
                ))
                .test_support()
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(w))
                .h(px(h))
                .flex()
                .items_center()
                .gap(px(space::S3))
                .px(px(space::S4))
                .rounded(px(radius::CONTROL))
                .border_1()
                .border_color(ink.border)
                .bg(ink.surface)
                .child(
                    div()
                        .w(px(40.0))
                        .h(px(40.0))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(radius::CONTROL))
                        .bg(ink.raised)
                        .child(
                            Icon::new(if flight.video {
                                IconName::Video
                            } else {
                                IconName::AudioLines
                            })
                            .small()
                            .text_color(ink.muted),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(fs::BODY))
                        .font_weight(FontWeight(500.0))
                        .text_color(ink.fg)
                        .child(flight.name.clone()),
                )
                .into_any_element(),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{CHIP_H, CHIP_W, flight_batch, rect_at, row_hidden};
    use crate::ui::motion::drop_fly::chip_rect;

    #[test]
    fn rect_at_hits_both_endpoints() {
        let from = (10.0, 20.0, 100.0, 40.0);
        let to = (300.0, 400.0, 500.0, 56.0);
        assert_eq!(rect_at(from, to, 0.0, 0.0), from);
        assert_eq!(rect_at(from, to, 1.0, 1.0), to);
    }

    #[test]
    fn rect_at_overshoots_position_but_not_size() {
        // 位置 p=1.1 飞过终点 10%；尺寸用钳过的 p_size=0.5 走中点，
        // 两条进度各管一段，不许混成一个 p（行框胀过头、或位置没弹簧感）。
        let got = rect_at(
            (0.0, 0.0, 100.0, 40.0),
            (100.0, 50.0, 300.0, 56.0),
            1.1,
            0.5,
        );
        assert_eq!(got, (110.0, 55.0, 200.0, 48.0));
    }

    #[test]
    fn chip_rect_centers_on_the_drop_point() {
        assert_eq!(
            chip_rect((300.0, 240.0), (1200.0, 800.0)),
            (300.0 - CHIP_W / 2.0, 240.0 - CHIP_H / 2.0, CHIP_W, CHIP_H)
        );
    }

    #[test]
    fn chip_rect_clamps_inside_the_window() {
        // 左上贴边：不许半张卡在窗外。
        assert_eq!(
            chip_rect((10.0, 5.0), (1200.0, 800.0)),
            (0.0, 0.0, CHIP_W, CHIP_H)
        );
        // 放错坐标系（远超窗口）：钳到右下内沿。
        assert_eq!(
            chip_rect((5000.0, 5000.0), (1200.0, 800.0)),
            (1200.0 - CHIP_W, 800.0 - CHIP_H, CHIP_W, CHIP_H)
        );
    }

    #[test]
    fn flight_batch_caps_the_storm() {
        assert_eq!(flight_batch(0), 0);
        assert_eq!(flight_batch(3), 3);
        assert_eq!(
            flight_batch(100),
            super::MAX_GHOSTS,
            "整文件夹拖入不许一百张卡齐飞"
        );
    }

    #[test]
    fn row_hidden_truth_table() {
        assert!(row_hidden(true, false, false), "飞行中必须藏真行");
        assert!(!row_hidden(true, true, false), "飞行结束当帧交接显示");
        assert!(!row_hidden(true, false, true), "关动效不建飞行、也不能藏行");
        assert!(!row_hidden(false, false, false), "没登记的行正常显示");
    }
}

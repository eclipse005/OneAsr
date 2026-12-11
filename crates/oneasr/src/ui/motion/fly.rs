//! 新词牌飞行：热词从输入框飞进词流里自己的位置，一词一条轨迹。
//!
//! 测量走 `on_children_prepainted`（与分段控件同一路子）：输入行、词牌
//! 容器、内容区三层回调把窗口坐标量进 [`FlyStore`]，内容区回调顺带检测
//! 新词并为每个新词建一条飞行（官方 `Stagger` 错开起点、延迟封顶）。
//! Ghost 层在内容区相对坐标里用 `spring_pop_animation` 的阶跃曲线插值
//! 位置（可过冲），到达后由真实词牌接管；飞行中的真实词牌隐身。

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Instant;

use gpui_kit::base::motion::{Stagger, StaggerOrigin};
use gpui_kit::*;

use crate::design::Ink;
use crate::design::motion;
use crate::design::tokens::{fs, radius, space};

/// 矩形（窗口坐标或相对坐标，取决于存放位置）：(x, y, w, h)。
pub(crate) type Rect = (f32, f32, f32, f32);

#[derive(Clone)]
pub(crate) struct Flight {
    word: String,
    from: (f32, f32),
    to: (f32, f32),
    size: (f32, f32),
    started: Instant,
    generation: u64,
}

#[derive(Default)]
pub(crate) struct FlyStore {
    primed: bool,
    known: HashSet<String>,
    chip_bounds: HashMap<String, Rect>,
    input_bounds: Option<Rect>,
    flights: Vec<Flight>,
    next_generation: u64,
}

pub(crate) type FlyShared = Rc<RefCell<FlyStore>>;

/// 按词组分键的飞行状态（`use_keyed_state` 的值）：换组即新状态，
/// 首帧只量测不飞行（`FlyStore::primed`）。
pub(crate) struct FlyState {
    pub(crate) store: FlyShared,
}

impl FlyState {
    pub(crate) fn new() -> Self {
        Self {
            store: Rc::new(RefCell::new(FlyStore::default())),
        }
    }
}

fn rect_of(bounds: &Bounds<Pixels>) -> Rect {
    (
        f32::from(bounds.origin.x),
        f32::from(bounds.origin.y),
        f32::from(bounds.size.width),
        f32::from(bounds.size.height),
    )
}

/// 输入行量测：第一个子元素是输入框包装。
pub(crate) fn on_input_row(store: &FlyShared, bounds: Vec<Bounds<Pixels>>) {
    if let Some(first) = bounds.first() {
        store.borrow_mut().input_bounds = Some(rect_of(first));
    }
}

/// 词牌量测：与渲染顺序一一对应。
pub(crate) fn on_chips(store: &FlyShared, words: &[String], bounds: Vec<Bounds<Pixels>>) {
    let mut store = store.borrow_mut();
    store.chip_bounds.clear();
    for (word, bound) in words.iter().zip(bounds.iter()) {
        store.chip_bounds.insert(word.clone(), rect_of(bound));
    }
}

fn flight_delay(index: usize, count: usize) -> std::time::Duration {
    Stagger::new(motion::STAGGER_STATS, StaggerOrigin::First)
        .delay(index, count)
        .min(motion::DUR_FLY / 2)
}

/// 内容区量测 + 新词检测建飞行。`words` 为当前渲染顺序的全部词。
pub(crate) fn on_area(
    store: &FlyShared,
    words: &[String],
    bounds: Vec<Bounds<Pixels>>,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(first) = bounds.first() else {
        return;
    };
    let origin = (f32::from(first.origin.x), f32::from(first.origin.y));
    let now = cx.background_executor().now();
    let mut store = store.borrow_mut();
    // 过期飞行清掉（真实词牌已接管显示）。
    store
        .flights
        .retain(|flight| now < flight.started + motion::DUR_FLY);

    if !store.primed {
        store.known = words.iter().cloned().collect();
        store.primed = true;
        return;
    }

    let fresh: Vec<&String> = words
        .iter()
        .filter(|word| !store.known.contains(*word))
        .collect();
    store.known = words.iter().cloned().collect();
    if fresh.is_empty() || motion::reduce_motion() {
        return;
    }
    let Some(input) = store.input_bounds else {
        return;
    };
    let from = (input.0 - origin.0, input.1 - origin.1);
    let count = fresh.len();
    for (ix, word) in fresh.iter().enumerate() {
        let Some(to) = store.chip_bounds.get(*word).copied() else {
            continue;
        };
        store.next_generation += 1;
        let generation = store.next_generation;
        store.flights.push(Flight {
            word: (*word).clone(),
            from,
            to: (to.0 - origin.0, to.1 - origin.1),
            size: (to.2, to.3),
            started: now + flight_delay(ix, count),
            generation,
        });
    }
    if !store.flights.is_empty() {
        window.request_animation_frame();
    }
}

/// 正在飞（或排队待飞）的词集合时间窗：真实词牌在窗口内隐身。
pub(crate) fn is_flying(store: &FlyShared, word: &str, now: Instant) -> bool {
    store
        .borrow()
        .flights
        .iter()
        .any(|flight| flight.word == word && now < flight.started + motion::DUR_FLY)
}

/// 沿 from→to 按归一化进度插值（p 可 >1 过冲，照单全收）。
pub(crate) fn flight_point(from: (f32, f32), to: (f32, f32), p: f32) -> (f32, f32) {
    (from.0 + (to.0 - from.0) * p, from.1 + (to.1 - from.1) * p)
}

/// 飞行中的 ghost 层（内容区相对坐标）。只渲染已起飞的；未到起飞时刻的
/// 等后续帧（已有 ghost 在播会持续请求帧，还有 request_animation_frame 兜底）。
pub(crate) fn layer(store: &FlyShared, now: Instant, ink: &Ink) -> Vec<AnyElement> {
    let flights: Vec<Flight> = store
        .borrow()
        .flights
        .iter()
        .filter(|flight| now >= flight.started && now < flight.started + motion::DUR_FLY)
        .cloned()
        .collect();
    flights
        .into_iter()
        .map(
            |Flight {
                 word,
                 from,
                 to,
                 size,
                 generation,
                 ..
             }| {
                div()
                    .id(ElementId::Name(format!("hotword-fly-{generation}").into()))
                    .test_support()
                    .absolute()
                    .left(px(from.0))
                    .top(px(from.1))
                    .w(px(size.0))
                    .h(px(size.1))
                    .flex()
                    .items_center()
                    .px(px(space::S2))
                    .rounded(px(radius::CONTROL))
                    .border_1()
                    .border_color(ink.border)
                    .bg(ink.raised)
                    .text_size(px(fs::META))
                    .text_color(ink.fg)
                    .child(word.clone())
                    .with_animation(
                        ElementId::Name(format!("hotword-fly-in-{generation}").into()),
                        motion::spring_pop_animation(),
                        move |this, p| {
                            let (x, y) = flight_point(from, to, p);
                            this.left(px(x)).top(px(y)).opacity(p.clamp(0.0, 1.0))
                        },
                    )
                    .into_any_element()
            },
        )
        .collect()
}

#[cfg(test)]
mod tests {
    use super::flight_point;

    #[test]
    fn flight_point_interpolates_and_overshoots() {
        assert_eq!(flight_point((0.0, 0.0), (100.0, 50.0), 0.0), (0.0, 0.0));
        assert_eq!(flight_point((0.0, 0.0), (100.0, 50.0), 1.0), (100.0, 50.0));
        // 弹簧过冲在终点之外再回来。
        assert_eq!(flight_point((0.0, 0.0), (100.0, 50.0), 1.1), (110.0, 55.0));
    }
}

//! 新词牌飞行：热词从输入框飞进词流里自己的位置，一词一条轨迹。
//!
//! 测量走 `on_children_prepainted`（与分段控件同一路子）：输入行、词牌
//! 容器、内容区三层回调把窗口坐标量进 [`FlyStore`]，内容区回调顺带检测
//! 新词并为每个新词建一条飞行（起飞时刻按词序严格递增、总窗口封顶）。
//! 位置、ghost 显隐与真实词牌接管共用同一口墙钟（`Flight::started` +
//! `DUR_FLY`，ghost 位置由 [`crate::design::motion::fly_progress`] 按
//! 同一时刻采样），不存在第二口动画时钟，交接帧严丝合缝。
//!
//! 渲染期真实词牌是否隐身由 [`chip_hidden`] 决定：飞行中的词牌隐身、
//! 还没被登记进 `known` 的新词牌也先隐身——否则量测回调建飞行之前，
//! 新词牌会以完整不透明的姿态在终点先亮一帧（「闪一下」的主因）。

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Instant;

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, Sizable, Size};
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

/// 起飞延迟：词序第 `index` 个新词的延迟。步长取「标准间隔」与
/// 「总预算均分」中较小者——词少时按标准间隔一个个飞，词多时压缩
/// 步长把最后一个词的起飞压进总预算，但绝不封顶压平（压平后尾部
/// 的词会同一帧齐飞，重新变回「一团」而不是「一个个」）。
pub(crate) fn flight_delay(index: usize, count: usize) -> std::time::Duration {
    if count <= 1 || index == 0 {
        return std::time::Duration::ZERO;
    }
    let step = motion::STAGGER_FLY.min(motion::STAGGER_FLY_BUDGET / count as u32);
    step * index as u32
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
    let has_flights = {
        let mut store = store.borrow_mut();
        // 过期飞行清掉（真实词牌已接管显示）；飞行途中被删的词也清掉，
        // 不让 ghost 飞向一个已经不存在的落点。
        store.flights.retain(|flight| {
            now < flight.started + motion::DUR_FLY && words.contains(&flight.word)
        });

        if !store.primed {
            // 首帧只登记、不飞行：这一屏的词一个都别藏（见 chip_hidden）。
            store.known = words.iter().cloned().collect();
            store.primed = true;
            false
        } else {
            let fresh: Vec<&String> = words
                .iter()
                .filter(|word| !store.known.contains(*word))
                .collect();
            store.known = words.iter().cloned().collect();
            if !motion::reduce_motion()
                && let Some(input) = store.input_bounds
            {
                let count = fresh.len();
                for (ix, word) in fresh.iter().enumerate() {
                    let Some(to) = store.chip_bounds.get(*word).copied() else {
                        continue;
                    };
                    // 出发点对齐输入框里文字的起始处（左内边距 S3、垂直居中），
                    // 不是输入框的左上角：词牌在原地「变成」词牌再出发，
                    // 交接的那一帧文字与牌身重合，眼睛才认得出是同一个词。
                    let from = (
                        input.0 + (space::S3 - space::S2) - origin.0,
                        input.1 + (input.3 - to.3) / 2.0 - origin.1,
                    );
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
            }
            !store.flights.is_empty()
        }
    };
    // 只要还有飞行（在飞或排队起飞），就请求下一帧：ghost 的位置按墙钟
    // 在渲染期采样，靠逐帧重渲染推进；排队中的词也要等到自己的时刻。
    if has_flights {
        window.request_animation_frame();
    }
}

/// 渲染期真实词牌该不该隐身（纯函数，单测守真值表）：
///
/// - 已 primed、动效开着、量到过输入框（飞行有起点），且：
/// - 这个词正在飞（或排队待飞）；**或**这个词还没被 `on_area` 登记进
///   `known`——新词出现的那一帧飞行还没建出来，不藏的话它会先以
///   完整形态在落点亮一帧，再被 ghost 的出发点接替，看起来就是闪。
///
/// 三个否决条件各护一类场景：未 primed（首帧全是「未登记」，藏了
/// 会整屏词牌消失一帧）、reduce-motion（不建飞行，藏了就永不出现）、
/// 没量到输入框（建不了飞行，`known` 同步后只剩「未登记」这一条
/// 判据会一直成立）。
pub(crate) fn chip_hidden(
    primed: bool,
    reduce_motion: bool,
    has_input: bool,
    known: bool,
    flying: bool,
) -> bool {
    primed && !reduce_motion && has_input && (flying || !known)
}

/// [`chip_hidden`] 的状态封装：渲染期对每个词牌调用一次。
pub(crate) fn is_chip_hidden(store: &FlyShared, word: &str, now: Instant) -> bool {
    let store = store.borrow();
    chip_hidden(
        store.primed,
        motion::reduce_motion(),
        store.input_bounds.is_some(),
        store.known.contains(word),
        store
            .flights
            .iter()
            .any(|flight| flight.word == word && now < flight.started + motion::DUR_FLY),
    )
}

/// 沿 from→to 按归一化进度插值（p 可 >1 过冲，照单全收）。
pub(crate) fn flight_point(from: (f32, f32), to: (f32, f32), p: f32) -> (f32, f32) {
    (from.0 + (to.0 - from.0) * p, from.1 + (to.1 - from.1) * p)
}

/// 飞行中的 ghost 层（内容区相对坐标）。只渲染已起飞的；排队中的词
/// 等 `on_area` 请求帧推到自己的起飞时刻。
///
/// 位置不走 `with_animation`：那口时钟从元素挂载帧起算，与飞行窗口
/// 的墙钟差一帧，交接时会跳一小格；改在这里按同一口墙钟采样
/// `fly_progress`，与真实词牌的显隐（`is_chip_hidden` + 同一 `now`）
/// 在同一帧交接。ghost 全程不透明——出生帧就在输入框原地，是「出发」，
/// 不是淡入浮现；内层与真实词牌同形（含删除钮图标、只不挂事件），
/// 落位交接时没有元素凭空出现或消失。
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
        .map(|flight| {
            let t = (now - flight.started).as_secs_f32() / motion::DUR_FLY.as_secs_f32();
            let (x, y) = flight_point(flight.from, flight.to, motion::fly_progress(t));
            div()
                .id(ElementId::Name(
                    format!("hotword-fly-{}", flight.generation).into(),
                ))
                .test_support()
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(flight.size.0))
                .h(px(flight.size.1))
                .flex()
                .items_center()
                .gap(px(space::S1))
                .pl(px(space::S2))
                .pr(px(space::S1))
                .rounded(px(radius::CONTROL))
                .border_1()
                .border_color(ink.border)
                .bg(ink.raised)
                .text_size(px(fs::META))
                .text_color(ink.fg)
                .child(flight.word.clone())
                .child(
                    div()
                        .size(px(20.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            Icon::new(IconName::X)
                                .with_size(Size::Size(px(12.0)))
                                .text_color(ink.faint),
                        ),
                )
                .into_any_element()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{chip_hidden, flight_delay, flight_point};
    use crate::design::motion;

    #[test]
    fn flight_point_interpolates_and_overshoots() {
        assert_eq!(flight_point((0.0, 0.0), (100.0, 50.0), 0.0), (0.0, 0.0));
        assert_eq!(flight_point((0.0, 0.0), (100.0, 50.0), 1.0), (100.0, 50.0));
        // 弹簧过冲在终点之外再回来。
        assert_eq!(flight_point((0.0, 0.0), (100.0, 50.0), 1.1), (110.0, 55.0));
    }

    #[test]
    fn chips_stay_visible_until_they_are_on_the_flight_manifest() {
        // 首帧未 primed：全屏词牌都「未登记」，一个都不能藏。
        assert!(!chip_hidden(false, false, true, false, false));
        // 关动效：不建飞行，新词直接落位，藏了就再也不出现。
        assert!(!chip_hidden(true, true, true, false, false));
        // 还没量到输入框（起飞点未定）：建不了飞行，不能藏。
        assert!(!chip_hidden(true, false, false, false, false));
        // 已登记、没在飞：正常显示。
        assert!(!chip_hidden(true, false, true, true, false));
        // 新词的第一帧：on_area 还没登记，飞行还没建——必须先藏起来，
        // 否则它会以完整形态在落点亮一帧（「闪一下」的主因）。
        assert!(chip_hidden(true, false, true, false, false));
        // 排队中（还没起飞）与飞行中：真牌隐身，只留空位给 ghost 落位。
        assert!(chip_hidden(true, false, true, true, true));
    }

    #[test]
    fn flight_delay_increases_strictly_within_the_budget() {
        assert_eq!(flight_delay(0, 1), Duration::ZERO);
        assert_eq!(flight_delay(0, 9), Duration::ZERO);
        // 词少：按标准间隔起飞，前一个已经飞出大半，后一个才出发。
        assert_eq!(flight_delay(1, 3), motion::STAGGER_FLY);
        assert_eq!(flight_delay(2, 3), motion::STAGGER_FLY * 2);
        // 词多：步长压缩，但最后一个必须压进总预算，且全程严格递增——
        // 旧实现是「20ms 步长封顶 200ms」，第 11 个词起延迟全为 200ms，
        // 尾部齐飞，正是这一串断言在旧代码上会红的地方。
        for count in [12usize, 20, 69, 200] {
            let delays: Vec<Duration> = (0..count).map(|ix| flight_delay(ix, count)).collect();
            for pair in delays.windows(2) {
                assert!(
                    pair[1] > pair[0],
                    "count={count} 时起飞延迟没有严格递增：{:?} -> {:?}",
                    pair[0],
                    pair[1]
                );
            }
            assert!(
                *delays.last().unwrap() <= motion::STAGGER_FLY_BUDGET,
                "count={count} 时最后一个词起飞太晚：{:?}",
                delays.last()
            );
        }
    }
}

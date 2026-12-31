//! 新词牌飞行：热词从输入框飞进词流里自己的位置，一词一条轨迹。
//!
//! 测量走 `on_children_prepainted` 与外层可见区 `canvas`：输入行、词牌、
//! 外层视口三层把窗口坐标量进 [`FlyStore`]，内容区回调（在每帧子元素量测
//! 完成后触发）统一建单、刷新待飞终点、剔除量测失效项并检测滚动/布局失效。
//! 位置、ghost 显隐与真实词牌接管共用同一口墙钟（`Flight::started` +
//! `DUR_FLY`，ghost 位置由 [`crate::design::motion::fly_progress`] 按同一时刻
//! 采样），交接帧严丝合缝。
//!
//! 渲染期真实词牌是否隐身由 [`chip_hidden`] 决定：有活跃飞行（待飞或起飞中）
//! 的词牌隐身、首帧还没登记进 `known` 的新词牌也先隐身；已登记且无活跃飞行
//! （`known && !flying`）时真牌立即显示，量测失败或飞行取消都不会让真牌消失。

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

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
    /// 过冲允许区间（与 from/to 同一坐标系的词牌左上角坐标区间）：
    /// 只限制弹簧过冲不越出可见区域，空间足够时区间宽松、原弹性过冲完整保留。
    /// 区间始终包含 from 与 to，保证起点出发与终点交接位置不被压缩。
    /// 待飞刷新时同步重算，起飞后随轨迹一起冻结。
    min_pos: (f32, f32),
    max_pos: (f32, f32),
}

#[derive(Default)]
pub(crate) struct FlyStore {
    primed: bool,
    known: HashSet<String>,
    chip_bounds: HashMap<String, Rect>,
    input_bounds: Option<Rect>,
    /// 词牌区可见视口的窗口坐标（外包裹层 canvas 量测，不随内部滚动改变）。
    viewport: Option<Rect>,
    viewport_size: Option<(f32, f32)>,
    /// 上一帧 content 相对 viewport 左上角的偏移（即当前滚动位置）。
    last_scroll_pos: Option<(f32, f32)>,
    flights: Vec<Flight>,
    next_generation: u64,
}

pub(crate) type FlyShared = Rc<RefCell<FlyStore>>;

/// 按词组分键的飞行状态（`use_keyed_state` 的值）：换组即新状态，
/// 首帧只量测不飞行（`FlyStore::primed`）。
pub(crate) struct FlyState {
    pub(crate) store: FlyShared,
    pub(crate) scroll: ScrollHandle,
}

impl FlyState {
    pub(crate) fn new() -> Self {
        Self {
            store: Rc::new(RefCell::new(FlyStore::default())),
            scroll: ScrollHandle::new(),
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

fn valid_rect(rect: &Rect) -> bool {
    rect.0.is_finite()
        && rect.1.is_finite()
        && rect.2.is_finite()
        && rect.3.is_finite()
        && rect.2 > 0.5
        && rect.3 > 0.5
}

/// 输入行量测：第一个子元素是输入框包装。量不到或尺寸无效就置 None，
/// `has_input` 随之变 false，真牌不会被隐身判据误伤。
pub(crate) fn on_input_row(store: &FlyShared, bounds: Vec<Bounds<Pixels>>) {
    store.borrow_mut().input_bounds = bounds.first().map(rect_of).filter(valid_rect);
}

/// 词牌量测：与渲染顺序一一对应。
pub(crate) fn on_chips(store: &FlyShared, words: &[String], bounds: Vec<Bounds<Pixels>>) {
    let mut store = store.borrow_mut();
    store.chip_bounds.clear();
    for (word, bound) in words.iter().zip(bounds.iter()) {
        store.chip_bounds.insert(word.clone(), rect_of(bound));
    }
}

/// 外层可见区量测：canvas 在 `chip_area` 之前 prepaint，拿到的是外包裹层
/// 可见视口的窗口矩形，不受内部滚动内容高度影响。
pub(crate) fn on_viewport(store: &FlyShared, bounds: Bounds<Pixels>) {
    store.borrow_mut().viewport = Some(rect_of(&bounds)).filter(valid_rect);
}

/// 起飞延迟：词序第 `index` 个新词的延迟。步长取「标准间隔」与
/// 「总预算均分」中较小者——词少时按标准间隔一个个飞，词多时压缩
/// 步长把最后一个词的起飞压进总预算，但绝不封顶压平。
fn flight_delay(index: usize, count: usize) -> Duration {
    if count <= 1 || index == 0 {
        return Duration::ZERO;
    }
    let step = motion::STAGGER_FLY.min(motion::STAGGER_FLY_BUDGET / count as u32);
    step * index as u32
}

/// 计算过冲允许的左上角坐标区间：可见区 [left, right - w]（上下同理），
/// 再并上 from/to 本身。若目标点离边缘足够远，弹簧峰值也在区间内，过冲
/// 原样保留；若目标贴近右缘/下缘，过冲在可见边缘处收住，不飞出视野。
fn overshoot_bounds(
    from: (f32, f32),
    to: (f32, f32),
    size: (f32, f32),
    visible: Rect,
) -> ((f32, f32), (f32, f32)) {
    let min_x = visible.0.min(from.0).min(to.0);
    let max_x = (visible.0 + visible.2 - size.0).max(from.0).max(to.0);
    let min_y = visible.1.min(from.1).min(to.1);
    let max_y = (visible.1 + visible.3 - size.1).max(from.1).max(to.1);
    ((min_x, min_y), (max_x.max(min_x), max_y.max(min_y)))
}

/// 内容区量测 + 新词检测建飞行。`words` 为当前渲染顺序的全部词。
pub(crate) fn on_area(
    store: &FlyShared,
    scroll: &ScrollHandle,
    words: &[String],
    cx: &App,
) -> bool {
    let now = cx.background_executor().now();
    let reduce = cx.reduce_motion();
    let offset = scroll.offset();
    let scroll_pos = (f32::from(offset.x), f32::from(offset.y));
    // content 的滚动后窗口原点 = 视口原点 + 滚动偏移（chip_area 无 top 内边距）。
    // 它与 prepaint 期间采集的 input_bounds / chip_bounds 同属「含滚动偏移的
    // 窗口坐标系」；ScrollHandle 的 child_bounds 是应用滚动前的坐标，不能当原点。
    let origin = store
        .borrow()
        .viewport
        .map(|vp| (vp.0 + scroll_pos.0, vp.1 + scroll_pos.1));
    update_area(
        &mut store.borrow_mut(),
        words,
        origin,
        scroll_pos,
        now,
        reduce,
    )
}

/// `on_area` 的纯逻辑核心：显式吃 `origin` 与 `now`，单测可精确控制起飞前后、
/// 待飞刷新、滚动偏移与量测失败。
pub(crate) fn update_area(
    store: &mut FlyStore,
    words: &[String],
    origin: Option<(f32, f32)>,
    scroll_pos: (f32, f32),
    now: Instant,
    reduce_motion: bool,
) -> bool {
    if reduce_motion {
        let had_flights = !store.flights.is_empty();
        store.flights.clear();
        store.known = words.iter().cloned().collect();
        store.primed = true;
        store.last_scroll_pos = Some(scroll_pos);
        return had_flights;
    }

    let scroll_pos = Some(scroll_pos);
    let scrolled = match (store.last_scroll_pos, scroll_pos) {
        (Some(prev), Some(cur)) => (prev.0 - cur.0).abs() > 0.5 || (prev.1 - cur.1).abs() > 0.5,
        _ => false,
    };
    let viewport_size_changed = match (store.viewport, store.viewport_size) {
        (Some(vp), Some((pw, ph))) => (vp.2 - pw).abs() > 0.5 || (vp.3 - ph).abs() > 0.5,
        _ => false,
    };
    if let (Some(pos), Some(vp)) = (scroll_pos, store.viewport) {
        store.last_scroll_pos = Some(pos);
        store.viewport_size = Some((vp.2, vp.3));
    }

    // 剔除已到期、词已消失或词牌量测失效的飞行：移除后该词 `known && !flying`
    // 立即成立，真实词牌直接显示，绝不因量测失败持续隐身。
    let before_retain = store.flights.len();
    let chip_bounds = &store.chip_bounds;
    store.flights.retain(|flight| {
        now < flight.started + motion::DUR_FLY
            && words.contains(&flight.word)
            && chip_bounds.get(&flight.word).is_some_and(valid_rect)
    });
    let mut need_redraw = store.flights.len() != before_retain;

    // 实际滚动或视口尺寸变化会改变既有轨迹语境：终止全部剩余飞行（含待飞）。
    if (scrolled || viewport_size_changed) && !store.flights.is_empty() {
        store.flights.clear();
        need_redraw = true;
    }

    let unregistered = store.primed && words.iter().any(|word| !store.known.contains(word));

    if !store.primed {
        store.known = words.iter().cloned().collect();
        store.primed = true;
        return need_redraw;
    }

    let (Some(origin), Some(vp)) = (origin, store.viewport) else {
        // 起点或可见区量测失败：撤掉剩余飞行，known 同步后真牌立显；若新词曾在
        // render 帧因未登记被隐身，也必须再要一帧把它恢复显示。
        let had = !store.flights.is_empty();
        store.flights.clear();
        store.known = words.iter().cloned().collect();
        return need_redraw || had || unregistered;
    };

    // 输入框量测失败时 `has_input` 为 false、真牌立显；剩余飞行与 ghost 必须同步
    // 撤下，绝不能真牌与 ghost 同屏重影。
    let input = store.input_bounds.filter(valid_rect);
    if input.is_none() && !store.flights.is_empty() {
        store.flights.clear();
        need_redraw = true;
    }

    let visible_rel: Rect = (vp.0 - origin.0, vp.1 - origin.1, vp.2, vp.3);
    refresh_pending_flights(store, origin, visible_rel, now);

    let fresh: Vec<&String> = words
        .iter()
        .filter(|word| !store.known.contains(*word))
        .filter(|word| store.chip_bounds.contains_key(*word))
        .collect();
    store.known = words.iter().cloned().collect();

    if let Some(input) = input {
        spawn_flights(store, input, &fresh, origin, visible_rel, now);
    }

    // `unregistered`：新词在 render 帧曾因未登记被隐身；若本帧量测失败没建出
    // 飞行，必须再要一帧把 `known && !flying` 的真牌恢复显示，不能停在这一帧。
    need_redraw || !store.flights.is_empty() || unregistered
}

fn refresh_pending_flights(
    store: &mut FlyStore,
    origin: (f32, f32),
    visible_rel: Rect,
    now: Instant,
) {
    // 未起飞 Flight：每次有效量测刷新相对终点与尺寸（含真正起飞前最后一次
    // 量测）。起飞后的飞行轨迹冻结，不重算 from/to/size/过冲区间。
    for flight in store.flights.iter_mut().filter(|f| now < f.started) {
        if let Some(&to) = store.chip_bounds.get(&flight.word) {
            flight.to = (to.0 - origin.0, to.1 - origin.1);
            flight.size = (to.2, to.3);
            let (min_pos, max_pos) =
                overshoot_bounds(flight.from, flight.to, flight.size, visible_rel);
            flight.min_pos = min_pos;
            flight.max_pos = max_pos;
        }
    }
}

fn spawn_flights(
    store: &mut FlyStore,
    input: Rect,
    fresh: &[&String],
    origin: (f32, f32),
    visible_rel: Rect,
    now: Instant,
) {
    let count = fresh.len();
    for (ix, word) in fresh.iter().enumerate() {
        let Some(&to) = store.chip_bounds.get(*word) else {
            continue;
        };
        if !valid_rect(&to) {
            continue;
        }
        // 出发点对齐输入框里文字的起始处（左内边距 S3、垂直居中），
        // 不是输入框的左上角：词牌在原地「变成」词牌再出发。
        let from = (
            input.0 + (space::S3 - space::S2) - origin.0,
            input.1 + (input.3 - to.3) / 2.0 - origin.1,
        );
        let rel_to = (to.0 - origin.0, to.1 - origin.1);
        let size = (to.2, to.3);
        let (min_pos, max_pos) = overshoot_bounds(from, rel_to, size, visible_rel);
        store.next_generation += 1;
        let generation = store.next_generation;
        store.flights.push(Flight {
            word: (*word).clone(),
            from,
            to: rel_to,
            size,
            started: now + flight_delay(ix, count),
            generation,
            min_pos,
            max_pos,
        });
    }
}

/// 渲染期真实词牌该不该隐身（纯函数，单测守真值表）：只有「正在飞 / 排队
/// 待飞」或「首帧还没登记进 `known`」才隐身；已登记且无活跃飞行
/// （`known && !flying`）一律立显。
pub(crate) fn chip_hidden(
    primed: bool,
    reduce_motion: bool,
    has_input: bool,
    known: bool,
    flying: bool,
) -> bool {
    if !primed || reduce_motion || !has_input {
        return false;
    }
    let visible_when_settled = known && !flying;
    !visible_when_settled
}

/// [`chip_hidden`] 的状态封装：渲染期对每个词牌调用一次。
pub(crate) fn is_chip_hidden(
    store: &FlyShared,
    word: &str,
    now: Instant,
    reduce_motion: bool,
) -> bool {
    let store = store.borrow();
    chip_hidden(
        store.primed,
        reduce_motion,
        store.input_bounds.is_some(),
        store.known.contains(word),
        store
            .flights
            .iter()
            .any(|flight| flight.word == word && now < flight.started + motion::DUR_FLY),
    )
}

/// placeholder 是否该为当前飞行窗口抑制：待飞 / 在飞，或已 primed 的新词在
/// 首帧 render 等待 `on_area` 建单的那一小段过渡（与 `chip_hidden` 同口径，
/// 保证飞行交接、取消、量测失败、reduce_motion 切回时 placeholder 同步恢复）。
pub(crate) fn flight_window_active(
    store: &FlyShared,
    words: &[String],
    now: Instant,
    reduce_motion: bool,
) -> bool {
    if reduce_motion {
        return false;
    }
    let s = store.borrow();
    s.flights.iter().any(|f| now < f.started + motion::DUR_FLY)
        || (s.primed && s.input_bounds.is_some() && words.iter().any(|w| !s.known.contains(w)))
}

/// 沿 from→to 按归一化进度直线插值（p 可 >1 产生弹性过冲）。
pub(crate) fn flight_point(from: (f32, f32), to: (f32, f32), p: f32) -> (f32, f32) {
    (from.0 + (to.0 - from.0) * p, from.1 + (to.1 - from.1) * p)
}

/// 冻结轨迹上的词牌左上角位置：插值后套可见区过冲约束盒。`p == 0` 与
/// `p == 1` 恒等返回 from / to（约束盒包含 from 与 to）。
pub(crate) fn flight_pos(flight: &Flight, p: f32) -> (f32, f32) {
    let (x, y) = flight_point(flight.from, flight.to, p);
    (
        x.clamp(flight.min_pos.0, flight.max_pos.0),
        y.clamp(flight.min_pos.1, flight.max_pos.1),
    )
}

/// 飞行中的 ghost 层（内容区相对坐标）。只渲染已起飞的；显隐窗口与
/// `is_chip_hidden` 严格互补（`now < started + DUR_FLY`），交接帧无重影
/// 也无空窗；位置按同一口墙钟采样 `fly_progress`，落位精确在 `to`。
pub(crate) fn layer(
    store: &FlyShared,
    now: Instant,
    ink: &Ink,
    reduce_motion: bool,
) -> Vec<AnyElement> {
    if reduce_motion {
        return Vec::new();
    }
    let flights: Vec<Flight> = {
        let s = store.borrow();
        // 与 `chip_hidden` 的 `has_input` 条件严格对齐：没有输入框量测时真牌已立显，
        // ghost 一帧都不能画。
        if s.input_bounds.is_none() {
            return Vec::new();
        }
        s.flights
            .iter()
            .filter(|flight| now >= flight.started && now < flight.started + motion::DUR_FLY)
            .cloned()
            .collect()
    };
    flights
        .into_iter()
        .map(|flight| {
            let t = (now - flight.started).as_secs_f32() / motion::DUR_FLY.as_secs_f32();
            let (x, y) = flight_pos(&flight, motion::fly_progress(t));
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
    use std::time::{Duration, Instant};

    use super::{FlyStore, chip_hidden, flight_delay, flight_point};
    use crate::design::motion;
    use gpui_kit::ScrollHandle;

    fn peak_progress() -> f32 {
        (0..=2000)
            .map(|i| motion::fly_progress(i as f32 / 2000.0))
            .fold(0.0f32, f32::max)
    }

    fn primed_store(now: Instant) -> FlyStore {
        let mut store = FlyStore {
            input_bounds: Some((104.0, 54.0, 400.0, 32.0)),
            viewport: Some((100.0, 50.0, 600.0, 300.0)),
            ..FlyStore::default()
        };
        store
            .chip_bounds
            .insert("旧词".to_owned(), (120.0, 200.0, 80.0, 26.0));
        assert!(!super::update_area(
            &mut store,
            &["旧词".to_owned()],
            Some((100.0, 50.0)),
            (0.0, 0.0),
            now,
            false,
        ));
        assert!(store.primed);
        store
    }

    #[test]
    fn pending_flight_refreshes_destination_before_takeoff_then_freezes() {
        let now = Instant::now();
        let mut store = primed_store(now);
        let words = vec!["旧词".to_owned(), "甲".to_owned(), "乙".to_owned()];
        store
            .chip_bounds
            .insert("甲".to_owned(), (200.0, 200.0, 60.0, 26.0));
        store
            .chip_bounds
            .insert("乙".to_owned(), (280.0, 200.0, 60.0, 26.0));
        super::update_area(
            &mut store,
            &words,
            Some((100.0, 50.0)),
            (0.0, 0.0),
            now,
            false,
        );
        assert_eq!(store.flights.len(), 2);
        // 甲 delay=0 已起飞，乙 delay=STAGGER_FLY 仍在待飞队列。
        let queued_started = store.flights[1].started;
        assert!(queued_started > now, "第二个词应当处于待飞期");

        // 起飞前最后一次量测前模拟批量重排：两个词的终点都移动，但已起飞的甲冻结。
        let at = queued_started - Duration::from_micros(500);
        store
            .chip_bounds
            .insert("甲".to_owned(), (360.0, 260.0, 72.0, 30.0));
        store
            .chip_bounds
            .insert("乙".to_owned(), (500.0, 260.0, 72.0, 30.0));
        super::update_area(
            &mut store,
            &words,
            Some((100.0, 50.0)),
            (0.0, 0.0),
            at,
            false,
        );
        assert_eq!(
            store.flights[1].to,
            (400.0, 210.0),
            "待飞 Flight 必须在起飞前最后一次量测更新相对终点"
        );
        assert_eq!(store.flights[1].size, (72.0, 30.0), "待飞尺寸同步刷新");
        assert_eq!(
            store.flights[0].to,
            (100.0, 150.0),
            "已起飞的 Flight 轨迹必须冻结，不随后续重排移动"
        );

        // 起飞之后再量测：乙也冻结，不再跟随新位置。
        let new_to = store.flights[1].to;
        store
            .chip_bounds
            .insert("乙".to_owned(), (150.0, 290.0, 60.0, 26.0));
        super::update_area(
            &mut store,
            &words,
            Some((100.0, 50.0)),
            (0.0, 0.0),
            queued_started,
            false,
        );
        assert_eq!(store.flights[1].to, new_to, "起飞后终点冻结");
    }

    #[test]
    fn long_flight_overshoot_is_bounded_by_visible_area_and_short_keeps_spring() {
        let now = Instant::now();
        let mut store = primed_store(now);
        // 可见区窗口 x ∈ [100, 700]，宽 600；贴右缘目标牌 x=592、w=100 -> 右缘 692。
        let words = vec!["旧词".to_owned(), "贴右缘".to_owned(), "中间词".to_owned()];
        store
            .chip_bounds
            .insert("贴右缘".to_owned(), (592.0, 200.0, 100.0, 26.0));
        store
            .chip_bounds
            .insert("中间词".to_owned(), (320.0, 200.0, 80.0, 26.0));
        super::update_area(
            &mut store,
            &words,
            Some((100.0, 50.0)),
            (0.0, 0.0),
            now,
            false,
        );
        assert_eq!(store.flights.len(), 2);

        let peak_p = peak_progress();
        assert!(peak_p > 1.08, "弹簧必须仍有过冲峰值：{peak_p}");

        let long = &store.flights[0];
        let raw_x = flight_point(long.from, long.to, peak_p).0;
        assert!(
            raw_x + long.size.0 > 600.0,
            "前提：长距飞行无约束过冲会越出右缘（raw right={}）",
            raw_x + long.size.0
        );
        let (clamped_x, clamped_y) = super::flight_pos(long, peak_p);
        assert!(
            clamped_x >= 0.0 && clamped_x + long.size.0 <= 600.0 + 0.01,
            "长距飞行过冲右缘不得越出可见区：x={clamped_x} w={}",
            long.size.0
        );
        assert!(clamped_y >= 0.0 && clamped_y + long.size.1 <= 300.0);
        assert_eq!(
            super::flight_pos(long, 0.0),
            long.from,
            "出发点不受约束盒影响"
        );
        assert_eq!(
            super::flight_pos(long, 1.0),
            long.to,
            "终点不受约束盒影响，精确交接"
        );

        let short = &store.flights[1];
        let (sx, _) = super::flight_pos(short, peak_p);
        assert!(
            sx > short.to.0,
            "空间足够时短距飞行必须保留弹性过冲（sx={sx}, to={}）",
            short.to.0
        );
    }

    #[test]
    fn actual_scroll_or_viewport_resize_cancels_flights_and_shows_real_chips() {
        let now = Instant::now();
        let mut store = primed_store(now);
        let words = vec!["旧词".to_owned(), "新词".to_owned()];
        store
            .chip_bounds
            .insert("新词".to_owned(), (300.0, 200.0, 80.0, 26.0));
        assert!(super::update_area(
            &mut store,
            &words,
            Some((100.0, 50.0)),
            (0.0, 0.0),
            now,
            false,
        ));
        assert_eq!(store.flights.len(), 1);
        assert!(super::chip_hidden(true, false, true, true, true));

        // 用户实际向下滚动 160px：content 原点窗口 y 从 50 变成 -110，viewport 不动。
        let scrolled_origin = Some((100.0, -110.0));
        super::update_area(
            &mut store,
            &words,
            scrolled_origin,
            (0.0, -160.0),
            now,
            false,
        );
        assert!(store.flights.is_empty(), "滚动必须终止剩余飞行");
        assert!(
            !super::chip_hidden(true, false, true, store.known.contains("新词"), false),
            "滚动取消后真实词牌立即显示"
        );

        // 再建一条，然后改变视口尺寸（布局失效）——同样终止。
        store
            .chip_bounds
            .insert("新词2".to_owned(), (390.0, 200.0, 80.0, 26.0));
        let words2 = vec!["旧词".to_owned(), "新词".to_owned(), "新词2".to_owned()];
        // 新词2 是相对上次 known 的新词（注意滚动后 last_scroll_pos 已更新）。
        super::update_area(
            &mut store,
            &words2,
            scrolled_origin,
            (0.0, -160.0),
            now,
            false,
        );
        assert!(!store.flights.is_empty());
        store.viewport = Some((100.0, 50.0, 520.0, 300.0));
        super::update_area(
            &mut store,
            &words2,
            scrolled_origin,
            (0.0, -160.0),
            now,
            false,
        );
        assert!(store.flights.is_empty(), "视口尺寸失效必须终止剩余飞行");
        assert!(!super::chip_hidden(
            true,
            false,
            true,
            store.known.contains("新词2"),
            false
        ));
    }

    #[test]
    fn failed_measurement_never_leaves_real_chip_hidden() {
        let now = Instant::now();
        let mut store = primed_store(now);
        let words = vec!["旧词".to_owned(), "新词".to_owned()];
        store
            .chip_bounds
            .insert("新词".to_owned(), (300.0, 200.0, 80.0, 26.0));
        super::update_area(
            &mut store,
            &words,
            Some((100.0, 50.0)),
            (0.0, 0.0),
            now,
            false,
        );
        assert_eq!(store.flights.len(), 1);

        // 场景 1：词牌量测从 chip_bounds 中丢失 -> 移除飞行，known && !flying 立显。
        store.chip_bounds.remove("新词");
        assert!(super::update_area(
            &mut store,
            &words,
            Some((100.0, 50.0)),
            (0.0, 0.0),
            now,
            false
        ));
        assert!(store.flights.is_empty());
        assert!(store.known.contains("新词"));
        assert!(!super::chip_hidden(
            true,
            false,
            true,
            store.known.contains("新词"),
            false
        ));

        // 场景 2：chip 尺寸为 0（量测无效）-> 不建飞行、真牌直接可见。
        store
            .chip_bounds
            .insert("新词".to_owned(), (300.0, 200.0, 0.0, 26.0));
        super::update_area(
            &mut store,
            &words,
            Some((100.0, 50.0)),
            (0.0, 0.0),
            now,
            false,
        );
        assert!(store.flights.is_empty());
        assert!(!super::chip_hidden(
            true,
            false,
            true,
            store.known.contains("新词"),
            false
        ));

        // 场景 3：输入框或可见区量测缺失 -> 不建飞行，has_input false 真牌立显。
        store.input_bounds = None;
        // 失败帧仍需请求一帧重绘（把曾按未登记隐藏的新词2恢复显示），下一帧起停。
        assert!(super::update_area(
            &mut store,
            &["旧词".to_owned(), "新词2".to_owned()],
            Some((100.0, 50.0)),
            (0.0, 0.0),
            now,
            false
        ));
        assert!(store.flights.is_empty(), "输入量测失败不保留剩余 ghost");
        assert!(!super::update_area(
            &mut store,
            &["旧词".to_owned(), "新词2".to_owned()],
            Some((100.0, 50.0)),
            (0.0, 0.0),
            now,
            false
        ));
        assert!(!super::chip_hidden(true, false, false, true, false));
    }

    #[test]
    fn reduce_motion_clears_pending_and_active_flights_immediately() {
        let now = Instant::now();
        let mut store = primed_store(now);
        let words = vec!["旧词".to_owned(), "甲".to_owned(), "乙".to_owned()];
        store
            .chip_bounds
            .insert("甲".to_owned(), (200.0, 200.0, 60.0, 26.0));
        store
            .chip_bounds
            .insert("乙".to_owned(), (280.0, 200.0, 60.0, 26.0));
        super::update_area(
            &mut store,
            &words,
            Some((100.0, 50.0)),
            (0.0, 0.0),
            now,
            false,
        );
        assert_eq!(store.flights.len(), 2);
        assert!(
            store.flights.iter().any(|f| now < f.started),
            "含待飞 Flight"
        );

        assert!(super::update_area(
            &mut store,
            &words,
            Some((100.0, 50.0)),
            (0.0, 0.0),
            now,
            true
        ));
        assert!(store.flights.is_empty(), "reduce_motion 当帧清空待飞与在飞");
        for w in &words {
            assert!(store.known.contains(w));
            assert!(!super::chip_hidden(true, true, true, true, false));
            assert!(!super::chip_hidden(true, true, true, false, false));
        }
    }

    #[test]
    fn flight_window_active_covers_queue_flight_and_first_frame_only() {
        let now = Instant::now();
        let mut store = primed_store(now);
        let words = vec!["旧词".to_owned(), "甲".to_owned(), "乙".to_owned()];
        store
            .chip_bounds
            .insert("甲".to_owned(), (200.0, 200.0, 60.0, 26.0));
        store
            .chip_bounds
            .insert("乙".to_owned(), (280.0, 200.0, 60.0, 26.0));
        let shared = super::FlyShared::new(std::cell::RefCell::new(store));
        let words_slice = ["旧词".to_owned(), "甲".to_owned(), "乙".to_owned()];
        // 建单前的第一帧 render：新词未登记，但飞行窗口已开启（防止 placeholder 闪出）。
        {
            let mut s = shared.borrow_mut();
            s.primed = true;
            s.known = ["旧词".to_owned()].into_iter().collect();
            s.input_bounds = Some((104.0, 54.0, 400.0, 32.0));
        }
        assert!(super::flight_window_active(
            &shared,
            &words_slice,
            now,
            false
        ));
        super::update_area(
            &mut shared.borrow_mut(),
            &words,
            Some((100.0, 50.0)),
            (0.0, 0.0),
            now,
            false,
        );
        // 甲起飞、乙待飞：待飞与起飞期间都为 true。
        assert!(super::flight_window_active(
            &shared,
            &words_slice,
            now,
            false
        ));
        // 最后一个在飞航班结束后为 false。
        let after = now + motion::DUR_FLY * 2;
        assert!(!super::flight_window_active(
            &shared,
            &words_slice,
            after,
            false
        ));
        // reduce_motion 下立即为 false。
        assert!(!super::flight_window_active(
            &shared,
            &words_slice,
            now,
            true
        ));
    }

    #[test]
    fn missing_geometry_requests_recovery_frame_and_never_overlaps_real_chip() {
        let now = Instant::now();
        for which in [0u8, 1, 2] {
            let mut store = primed_store(now);
            store
                .chip_bounds
                .insert("新词".to_owned(), (300.0, 200.0, 80.0, 26.0));
            if which == 0 {
                store.input_bounds = None;
            } else if which == 1 {
                store.viewport = None;
            }
            let origin = if which == 2 {
                None
            } else {
                Some((100.0, 50.0))
            };
            assert!(
                super::update_area(
                    &mut store,
                    &["旧词".to_owned(), "新词".to_owned()],
                    origin,
                    (0.0, 0.0),
                    now,
                    false
                ),
                "which={which} 量测失败帧必须请求恢复重绘"
            );
            assert!(store.flights.is_empty());
            assert!(store.known.contains("新词"), "known 已同步，真牌立显");
            assert!(!super::chip_hidden(true, false, true, true, false));
            assert!(!super::update_area(
                &mut store,
                &["旧词".to_owned(), "新词".to_owned()],
                Some((100.0, 50.0)),
                (0.0, 0.0),
                now,
                false
            ));
        }

        // 既有在飞航班时输入框量测变 None：飞行清空，ghost layer 一帧也不画。
        let shared = super::FlyShared::new(std::cell::RefCell::new(primed_store(now)));
        let words = ["旧词".to_owned(), "飞词".to_owned()];
        shared
            .borrow_mut()
            .chip_bounds
            .insert("飞词".to_owned(), (300.0, 200.0, 80.0, 26.0));
        super::update_area(
            &mut shared.borrow_mut(),
            &words,
            Some((100.0, 50.0)),
            (0.0, 0.0),
            now,
            false,
        );
        assert_eq!(shared.borrow().flights.len(), 1);
        shared.borrow_mut().input_bounds = None;
        super::update_area(
            &mut shared.borrow_mut(),
            &words,
            Some((100.0, 50.0)),
            (0.0, 0.0),
            now,
            false,
        );
        assert!(shared.borrow().flights.is_empty());
    }

    #[gpui_kit::test]
    fn layer_is_empty_without_measured_input(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            let shared = super::FlyState::new().store;
            super::update_area(
                &mut shared.borrow_mut(),
                &["旧词".to_owned(), "飞词".to_owned()],
                Some((100.0, 50.0)),
                (0.0, 0.0),
                cx.background_executor().now(),
                false,
            );
            // 直接放一条在飞记录再清 input_bounds，验证 layer 的 has_input 守卫。
            let t = cx.background_executor().now();
            shared.borrow_mut().input_bounds = Some((104.0, 54.0, 400.0, 32.0));
            shared
                .borrow_mut()
                .chip_bounds
                .insert("飞词".to_owned(), (300.0, 200.0, 80.0, 26.0));
            shared.borrow_mut().flights.push(super::Flight {
                word: "飞词".to_owned(),
                from: (0.0, 0.0),
                to: (100.0, 100.0),
                size: (60.0, 26.0),
                started: t,
                generation: 99,
                min_pos: (-1000.0, -1000.0),
                max_pos: (1000.0, 1000.0),
            });
            let ink = crate::design::ink(cx);
            assert_eq!(super::layer(&shared, t, &ink, false).len(), 1);
            shared.borrow_mut().input_bounds = None;
            assert!(super::layer(&shared, t, &ink, false).is_empty());
        });
    }

    #[test]
    fn flight_point_interpolates_and_overshoots() {
        assert_eq!(flight_point((0.0, 0.0), (100.0, 50.0), 0.0), (0.0, 0.0));
        assert_eq!(flight_point((0.0, 0.0), (100.0, 50.0), 1.0), (100.0, 50.0));
        assert_eq!(flight_point((0.0, 0.0), (100.0, 50.0), 1.1), (110.0, 55.0));
    }

    #[test]
    fn chips_stay_visible_until_they_are_on_the_flight_manifest() {
        assert!(!chip_hidden(false, false, true, false, false));
        assert!(!chip_hidden(true, true, true, false, false));
        assert!(!chip_hidden(true, false, false, false, false));
        assert!(!chip_hidden(true, false, true, true, false));
        assert!(
            !chip_hidden(true, false, true, true, false),
            "known && !flying 立显"
        );
        assert!(chip_hidden(true, false, true, false, false));
        assert!(chip_hidden(true, false, true, true, true));
    }

    #[test]
    fn flight_delay_increases_strictly_within_the_budget() {
        assert_eq!(flight_delay(0, 1), Duration::ZERO);
        assert_eq!(flight_delay(0, 9), Duration::ZERO);
        assert_eq!(flight_delay(1, 3), motion::STAGGER_FLY);
        assert_eq!(flight_delay(2, 3), motion::STAGGER_FLY * 2);
        for count in [12usize, 20, 69, 200] {
            let delays: Vec<Duration> = (0..count).map(|ix| flight_delay(ix, count)).collect();
            for pair in delays.windows(2) {
                assert!(pair[1] > pair[0], "count={count} 时起飞延迟没有严格递增");
            }
            assert!(*delays.last().unwrap() <= motion::STAGGER_FLY_BUDGET);
        }
    }

    #[gpui_kit::test]
    fn handoff_frame_and_reduce_motion_switch_have_no_overlap_or_blank(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(false);
            let ink = crate::design::ink(cx);
            let store = super::FlyState::new().store;
            let mk_bounds = |r: (f32, f32, f32, f32)| {
                vec![gpui_kit::Bounds {
                    origin: gpui_kit::point(gpui_kit::px(r.0), gpui_kit::px(r.1)),
                    size: gpui_kit::size(gpui_kit::px(r.2), gpui_kit::px(r.3)),
                }]
            };
            let scroll = ScrollHandle::new();
            super::on_viewport(
                &store,
                gpui_kit::Bounds {
                    origin: gpui_kit::point(gpui_kit::px(100.0), gpui_kit::px(50.0)),
                    size: gpui_kit::size(gpui_kit::px(600.0), gpui_kit::px(300.0)),
                },
            );
            super::on_input_row(&store, mk_bounds((104.0, 54.0, 400.0, 32.0)));
            assert!(!super::update_area(
                &mut store.borrow_mut(),
                &[],
                Some((100.0, 50.0)),
                (0.0, 0.0),
                cx.background_executor().now(),
                false
            ));
            let words = vec![String::from("新牌")];
            store
                .borrow_mut()
                .chip_bounds
                .insert("新牌".to_owned(), (300.0, 200.0, 80.0, 26.0));
            assert!(super::update_area(
                &mut store.borrow_mut(),
                &words,
                Some((100.0, 50.0)),
                (0.0, 0.0),
                cx.background_executor().now(),
                false
            ));
            let (started, generation) = {
                let s = store.borrow();
                (s.flights[0].started, s.flights[0].generation)
            };
            let flight = store.borrow().flights[0].clone();
            assert_eq!(
                super::flight_pos(&flight, 1.0),
                flight.to,
                "p=1 位置精确落在真实词牌终点"
            );
            assert_eq!(generation, 1);
            assert!(super::is_chip_hidden(&store, "新牌", started, false));
            assert_eq!(super::layer(&store, started, &ink, false).len(), 1);

            // 起飞中（174.5ms 峰值附近）有 ghost 且无真牌；最后一瞬间位置紧贴终点。
            let mid = started + motion::DUR_FLY / 2;
            assert!(super::is_chip_hidden(&store, "新牌", mid, false));
            assert_eq!(super::layer(&store, mid, &ink, false).len(), 1);

            // 交接帧：now == started + DUR_FLY -> ghost 撤下且真牌立显，同一帧无重影无空窗。
            let end = started + motion::DUR_FLY;
            assert!(!super::is_chip_hidden(&store, "新牌", end, false));
            assert!(super::layer(&store, end, &ink, false).is_empty());
            assert!(!super::flight_window_active(&store, &words, end, false));

            // 系统 reduce_motion 切换当帧：即使航班还在中途，真牌立显、ghost 全撤。
            store.borrow_mut().flights.push(super::Flight {
                started: mid,
                ..flight.clone()
            });
            cx.set_reduce_motion(true);
            let reduce = cx.reduce_motion();
            assert!(reduce);
            assert!(!super::is_chip_hidden(&store, "新牌", mid, reduce));
            assert!(super::layer(&store, mid, &ink, reduce).is_empty());
            assert!(!super::flight_window_active(&store, &words, mid, reduce));
            // 中途开 reduce_motion：首帧把残留 flights 清空并要一帧恢复显示，随后不再要帧。
            assert!(super::on_area(&store, &scroll, &words, cx));
            assert!(store.borrow().flights.is_empty());
            assert!(!super::on_area(&store, &scroll, &words, cx));
        });
    }
}

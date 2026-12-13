use gpui_kit::assets::IconName;
use gpui_kit::base::Scrollbar;
use gpui_kit::component::button::Button;
use gpui_kit::component::{Icon, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::design::motion as design_motion;
use crate::design::tokens::{fs, layout, radius, size, space};
use crate::design::{Ink, ink};
use crate::i18n::{L, t};

pub mod btn;
pub mod chrome;
pub(crate) mod flags;
pub mod guide;
mod guide_models;
pub mod history;
pub mod hotwords;
pub(crate) mod lang_picker;
pub mod manual;
pub mod models;
pub(crate) mod motion;
pub mod queue;
pub(crate) mod score_tip;
pub(crate) mod scores;
pub(crate) mod segmented;
pub mod settings;
pub(crate) mod setup;
pub mod stats;
pub mod subtitle_edit;
mod subtitle_overlay;
pub(crate) mod subtitle_style;
mod subtitle_tracks;
pub mod timing;
pub mod transcript;

pub(crate) fn progress_percent(pct: u32) -> f32 {
    pct.min(100) as f32
}

pub(crate) fn enabled_formats_label(s: &oneasr_core::settings::Settings) -> String {
    [
        (s.output_srt, "SRT"),
        (s.output_txt, "TXT"),
        (s.output_vtt, "VTT"),
        (s.output_ass, "ASS"),
        (s.output_json, "JSON"),
    ]
    .into_iter()
    .filter_map(|(enabled, name)| enabled.then_some(name))
    .collect::<Vec<_>>()
    .join(" · ")
}

pub(crate) fn model_stack_label(
    asr: oneasr_core::ModelId,
    align: oneasr_core::ModelId,
    native_timestamps: bool,
) -> String {
    let align_text = if native_timestamps {
        t(L::MODELS_BADGE_NATIVE_TIMING).to_owned()
    } else {
        crate::i18n::short_label(align)
    };
    format!("{} · {align_text}", crate::i18n::short_label(asr))
}

pub(crate) fn kv_section(label: &str, value: impl IntoElement, ink: &Ink) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(space::S1))
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(label.to_owned()),
        )
        .child(value)
}

pub(crate) fn kv_text(label: &str, value: String, ink: &Ink) -> Div {
    kv_section(
        label,
        div()
            .text_size(px(fs::BODY))
            .text_color(ink.fg)
            .child(value),
        ink,
    )
}

pub(crate) fn page_scroll(
    id: impl Into<ElementId>,
    handle: &ScrollHandle,
    width: layout::Width,
    content: impl IntoElement,
) -> AnyElement {
    let gutter = width.gutter();
    let right_gutter = gutter.max(size::SCROLLBAR_GUTTER);
    div()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .child(
            div()
                .id(id.into())
                .test_support()
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .flex_col()
                .track_scroll(handle)
                .overflow_y_scroll()
                .child(
                    div()
                        .w_full()
                        .pl(px(gutter))
                        .pr(px(right_gutter))
                        // 顶部留白在内容里：分隔线之后先呼吸一口再进正文，
                        // 滚动时这段留白跟着内容走，不在滚动框边上留死条。
                        .pt(px(gutter))
                        .pb(px(gutter))
                        .flex()
                        .flex_col()
                        .child(content),
                ),
        )
        .child(Scrollbar::vertical(handle))
        .into_any_element()
}

pub(crate) fn dropdown_button(ink: &Ink, button: Button) -> Button {
    button.child(
        Icon::new(IconName::ChevronDown)
            .size(px(12.0))
            .text_color(ink.faint),
    )
}

pub(crate) type MenuHandler = std::rc::Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

pub(crate) fn empty_content(
    ink: &Ink,
    title_id: &'static str,
    icon: IconName,
    title: &str,
    hint: &str,
    actions: AnyElement,
) -> Div {
    // 空态内容本体：各页共用的唯一空态长相——居中、适度限宽，标题与提示
    // 居中。调用方只管把这块放进自己居中的容器，不再往外套卡。
    div()
        .w_full()
        .max_w(px(560.0))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(space::S3))
        .child(
            Icon::new(icon)
                .with_size(gpui_kit::component::Size::Large)
                .text_color(ink.faint),
        )
        .child(
            div()
                .id(ElementId::Name(title_id.into()))
                .test_support()
                .text_center()
                .text_size(px(fs::SECTION))
                .font_weight(FontWeight(600.0))
                .text_color(ink.fg)
                .child(title.to_owned()),
        )
        .child(
            div()
                .text_center()
                .text_size(px(fs::BODY))
                .text_color(ink.muted)
                .child(hint.to_owned()),
        )
        .child(actions)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    Queue,
    Transcript,
    SubtitleEdit,
    Hotwords,
    Stats,
    History,
    Models,
    Settings,
    Guide,
}

impl Screen {
    #[cfg(test)]
    pub const ALL: [Screen; 9] = [
        Screen::Queue,
        Screen::Transcript,
        Screen::SubtitleEdit,
        Screen::Hotwords,
        Screen::Stats,
        Screen::History,
        Screen::Models,
        Screen::Settings,
        Screen::Guide,
    ];

    pub fn nav_label(self) -> &'static str {
        match self {
            Screen::Queue => t(L::SCR_QUEUE),
            Screen::Transcript => t(L::SCR_TRANSCRIPT),
            Screen::SubtitleEdit => t(L::SCR_SUBTITLE_EDIT),
            Screen::Hotwords => t(L::SCR_HOTWORDS),
            Screen::Stats => t(L::SCR_STATS),
            Screen::History => t(L::SCR_HISTORY),
            Screen::Models => t(L::SCR_MODELS),
            Screen::Settings => t(L::SCR_SETTINGS),
            Screen::Guide => t(L::SCR_GUIDE),
        }
    }

    pub fn nav_id(self) -> &'static str {
        match self {
            Screen::Queue => "queue",
            Screen::Transcript => "transcript",
            Screen::SubtitleEdit => "subtitle-edit",
            Screen::Hotwords => "hotwords",
            Screen::Stats => "stats",
            Screen::History => "history",
            Screen::Models => "models",
            Screen::Settings => "settings",
            Screen::Guide => "guide",
        }
    }
}

/// 切页进场的透明度：纯淡入，没有位移、没有亮起跳。以前从 0.65 起亮
/// 再加 5px 上移，切页会先闪一下再滑进位——淡入只负责「页面换了」，
/// 不负责表演。`design::motion::enter` 在减少动态时已把时长压到 1ms。
pub(crate) fn screen_enter_opacity(progress: f32) -> f32 {
    progress.clamp(0.0, 1.0)
}

pub fn init(cx: &mut App) {
    crate::design::theme::init(cx);
}

/// FPS HUD（`--features fps` + `ONEASR_FPS=1`）的开关解析：只认显式开值，
/// 空串/0/没设都关——诊断开关宁可难开，不可在用户构建里误亮。
#[cfg(any(feature = "fps", test))]
pub(crate) fn fps_flag_on(value: Option<&str>) -> bool {
    matches!(value, Some("1") | Some("true"))
}

/// FPS HUD 挂点：官方要求 parent 是 `relative()`（根节点已满足）、每窗至多渲染
/// 一次（多次调用内部复用同一 monitor）。正式构建（无 fps feature）恒为空。
#[cfg(feature = "fps")]
fn fps_overlay(window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
    use std::sync::OnceLock;
    static ENABLED: OnceLock<bool> = OnceLock::new();
    let on = *ENABLED.get_or_init(|| fps_flag_on(std::env::var("ONEASR_FPS").ok().as_deref()));
    if on {
        gpui_fps::fps_monitor(window, cx).into_any_element()
    } else {
        div().into_any_element()
    }
}

#[cfg(not(feature = "fps"))]
fn fps_overlay(_window: &mut Window, _cx: &mut Context<OneAsrApp>) -> AnyElement {
    div().into_any_element()
}

impl Render for OneAsrApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.screen != Screen::SubtitleEdit {
            self.leave_preview_page();
        }
        self.sync_native_fullscreen_exit(window);
        let ink = ink(cx);

        if self.setup.is_some() {
            return div()
                .id("oneasr-root")
                .relative()
                .track_focus(&self.focus)
                .size_full()
                .flex()
                .flex_col()
                .bg(ink.bg)
                .text_color(ink.fg)
                .child(chrome::titlebar(self, window, cx, false))
                .child(setup::render(self, window, cx))
                // 评分明细浮层：贴着光标，画在根上（根的原点就是窗口原点）。
                .when_some(self.score_tip.shown.clone(), |this, tip| this.child(tip))
                .into_any_element();
        }

        // 历史导出浮层：挂在根上按点击位置展开（根的原点即窗口原点，
        // 与评分浮层同一挂法），不再固定在工具栏按钮上。
        let export_popover = if matches!(self.screen, Screen::History) {
            let hv = self.history_view().read(cx);
            let anchor = hv.export_anchor();
            hv.state()
                .export()
                .map(|e| (anchor, e.formats.clone(), e.available.clone(), e.ids.len()))
        } else {
            None
        }
        .map(|(anchor, formats, available, count)| {
            (
                anchor,
                crate::ui::history::export_popover(true, Some(formats), available, count, cx),
            )
        });

        div()
            .id("oneasr-root")
            .relative()
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &crate::DismissOverlays, window, cx| {
                this.dismiss_overlays(window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &crate::SelectPrevRow, _, cx| this.select_prev_row(cx)),
            )
            .on_action(
                cx.listener(|this, _: &crate::SelectNextRow, _, cx| this.select_next_row(cx)),
            )
            .on_action(
                cx.listener(|this, _: &crate::StartSelectedRow, _, cx| this.start_selected_row(cx)),
            )
            .on_action(
                cx.listener(|this, _: &crate::DeleteSelectedRow, _, cx| {
                    this.delete_selected_row(cx)
                }),
            )
            .on_action(cx.listener(|this, _: &crate::AddMedia, _, cx| this.pick_files(cx)))
            .on_action(cx.listener(|this, _: &crate::StartAllRows, _, cx| this.start_all(cx)))
            .on_action(cx.listener(|this, _: &crate::SaveDirty, _, cx| this.save_shortcut(cx)))
            .on_action(cx.listener(|this, _: &crate::UndoLast, _, cx| this.undo_last(cx)))
            .on_action(cx.listener(|this, _: &crate::RedoLast, _, cx| this.redo_last(cx)))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                let k = &ev.keystroke;
                if k.modifiers.control
                    && !k.modifiers.shift
                    && !k.modifiers.alt
                    && k.key.eq_ignore_ascii_case("s")
                {
                    this.save_shortcut(cx);
                    cx.stop_propagation();
                    return;
                }

                if k.key.eq_ignore_ascii_case("escape") {
                    this.dismiss_overlays(window, cx);
                    cx.stop_propagation();
                }
            }))
            .size_full()
            .flex()
            .flex_col()
            .bg(ink.bg)
            .text_color(ink.fg)
            .can_drop(|drag, _, _| drag.is::<ExternalPaths>())
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.add_paths(paths.paths().to_vec(), cx);
                this.external_drag_over = false;
            }))
            .on_drag_move::<ExternalPaths>(cx.listener(
                |this, ev: &DragMoveEvent<ExternalPaths>, _, cx| {
                    let inside = ev.bounds.contains(&ev.event.position);
                    if this.external_drag_over != inside {
                        this.external_drag_over = inside;
                        cx.notify();
                    }
                },
            ))
            .on_file_drop_exit(cx.listener(|this, _: &FileDropEvent, _, cx| {
                if this.external_drag_over {
                    this.external_drag_over = false;
                    cx.notify();
                }
            }))
            .group("oneasr-drop-target")
            .map(|root| {
                if self.screen == Screen::SubtitleEdit && self.preview_fullscreen() {
                    root.child(subtitle_style::fullscreen_preview(self, window, cx))
                } else {
                    root.child(chrome::titlebar(self, window, cx, true))
                        .child(
                            div()
                                .id("canvas-wrap")
                                .test_support()
                                .flex_1()
                                .min_h_0()
                                .w_full()
                                .flex()
                                .child(chrome::sidebar(self, window, cx))
                                .child(self.canvas(window, cx)),
                        )
                        .child(chrome::status_bar(window, self, cx))
                }
            })
            .child(drop_overlay(&ink, self.external_drag_over, window, cx))
            // 评分明细浮层：贴着光标，画在根上（根的原点就是窗口原点）。
            .when_some(self.score_tip.shown.clone(), |this, tip| this.child(tip))
            .when_some(export_popover, |this, (anchor, popover)| {
                // 容器钉在展开点上：Popover 按触发器（1px 隐形按钮）定位，
                // 子元素若用绝对定位，量到的行框仍是容器在流内的位置，对不上。
                this.child(div().absolute().left(anchor.x).top(anchor.y).child(popover))
            })
            .child(fps_overlay(window, cx))
            .into_any_element()
    }
}

fn drop_overlay(
    ink: &Ink,
    external_drag_over: bool,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    // 官方 Presence：逻辑关后保留挂载播完 100ms 退场才卸载——常驻
    // opacity-0 层没有退场可播，也会让「空闲无遮罩」不成立。
    let sample = gpui_kit::base::motion::Presence::new("drop-overlay-presence", external_drag_over)
        .transition(
            gpui_kit::base::motion::Transition::new(design_motion::exit_hold())
                .easing(gpui_kit::base::motion::Easing::EaseIn),
        )
        .sample(window, cx);
    if !sample.should_render() {
        return div().into_any_element();
    }
    let presence = sample.progress;
    let label = t(L::DROP_TO_ADD);
    div()
        .id("drop-overlay")
        .test_support()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .id("drop-overlay-scrim")
                .test_support()
                .absolute()
                .inset_0()
                .bg(ink.accent_soft.alpha(0.55))
                .opacity(presence),
        )
        .child(
            div()
                .border_2()
                .border_dashed()
                .border_color(ink.accent)
                .bg(ink.surface)
                .rounded(px(radius::CARD))
                .px(px(space::S6))
                .py(px(space::S5))
                .flex()
                .items_center()
                .gap(px(space::S2))
                .text_size(px(fs::SECTION))
                .font_weight(FontWeight(600.0))
                .text_color(ink.accent_fg)
                .child(
                    div()
                        .id("drop-overlay-icon")
                        .test_support()
                        .flex_shrink_0()
                        .child(Icon::new(IconName::Download).small()),
                )
                .child(
                    div()
                        .id("drop-overlay-label")
                        .test_support()
                        .aria_label(label)
                        .child(label),
                )
                // 入场弹簧：上移 8px + 淡入，退场乘 Presence 进度淡出
                //（lang_picker 同款组合：两口时钟各管一段，不混算）。
                .with_animation(
                    ElementId::Name("drop-overlay-in".into()),
                    design_motion::spring_pop_animation(),
                    move |this, p| {
                        this.opacity((p * presence).clamp(0.0, 1.0))
                            .relative()
                            .top(px(-(1.0 - p) * 8.0))
                    },
                ),
        )
        .into_any_element()
}

impl OneAsrApp {
    fn canvas(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = layout::Width::from_px(f32::from(window.viewport_size().width));
        let gutter = width.gutter();
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .id("canvas")
            .role(Role::Group)
            .aria_label(self.screen.nav_label())
            .accessibility_id("canvas")
            .child(self.header(cx, gutter, width))
            .child({
                let content: AnyElement = match self.screen {
                    Screen::Queue => div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .flex()
                        .flex_col()
                        .track_focus(&self.queue_focus)
                        .key_context("Queue")
                        .child(queue::render(self, window, cx))
                        .into_any_element(),
                    Screen::Transcript => transcript::render(self, window, cx),
                    Screen::SubtitleEdit => subtitle_edit::render(self, window, cx),
                    Screen::Settings => settings::render(self, window, cx),
                    Screen::Hotwords => hotwords::render(self, window, cx),
                    Screen::Stats => stats::render(self, window, cx),
                    Screen::History => self.history_view().clone().into_any_element(),
                    Screen::Models => models::render(self, window, cx),
                    Screen::Guide => guide::render(self, window, cx),
                };

                // 全页面统一全宽（外壳层不再限宽居中）：正文与标题行共用
                // 同一条左右边距缝。阅读类页面需要限宽时在自己内部收窄内容列，
                // 不再由外壳统一夹一层 1440 列——那会让宽窗口下每个页面
                // 都出现「正文全宽、标题缩在中间」的错位。
                let content = div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_col()
                    .child(content)
                    .into_any_element();

                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_col()
                    .with_animation(
                        ElementId::Name(format!("screen-enter-{}", self.screen.nav_id()).into()),
                        design_motion::enter(design_motion::DUR_MICRO),
                        |this, p| this.opacity(screen_enter_opacity(p)),
                    )
                    .child(content)
                    .into_any_element()
            })
    }

    fn header(
        &self,
        cx: &mut Context<Self>,
        gutter: f32,
        width: layout::Width,
    ) -> impl IntoElement {
        let ink = ink(cx);
        let compact = matches!(width, layout::Width::Compact);
        let transcript_has_task =
            self.screen == Screen::Transcript && self.match_selected_task().is_some();
        let context: Option<AnyElement> = match self.screen {
            Screen::Transcript if transcript_has_task => Some(transcript::context(self, cx)),
            Screen::Transcript => None,
            Screen::Queue
            | Screen::SubtitleEdit
            | Screen::History
            | Screen::Models
            | Screen::Settings
            | Screen::Hotwords
            | Screen::Stats
            | Screen::Guide => None,
        };
        let actions = match self.screen {
            Screen::Queue => queue::actions(self, cx).into_any_element(),
            Screen::Transcript if !width.is_wide() => {
                transcript::actions(self, width, cx).into_any_element()
            }
            // 宽屏时原稿动作在右侧检查器里，头部放匹配页的批量动作。
            Screen::Transcript => transcript::match_actions(self, cx),
            Screen::Settings => settings::actions(self, cx),
            Screen::Hotwords => hotwords::actions(self, cx).into_any_element(),
            Screen::Models => models::actions(self, cx),
            Screen::SubtitleEdit => subtitle_edit::actions(self, width, cx),
            Screen::History => history::actions(self, cx).into_any_element(),
            Screen::Guide => guide::actions(self, cx).into_any_element(),
            _ => div().into_any_element(),
        };

        let left: AnyElement = if transcript_has_task {
            context.unwrap_or_else(|| div().into_any_element())
        } else if compact {
            div()
                .flex()
                .items_baseline()
                .min_w_0()
                .when(context.is_some(), |this| this.gap(px(space::S2)))
                .child(
                    div()
                        .id("page-title")
                        .test_support()
                        .flex_shrink_0()
                        .whitespace_nowrap()
                        .text_size(px(fs::CARD_TITLE))
                        .font_weight(FontWeight(650.0))
                        .text_color(ink.fg)
                        .child(self.screen.nav_label()),
                )
                .children(context)
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .when(context.is_some(), |this| this.gap(px(2.0)))
                .child(
                    div()
                        .id("page-title")
                        .test_support()
                        .text_size(px(fs::SECTION))
                        .font_weight(FontWeight(650.0))
                        .text_color(ink.fg)
                        .child(self.screen.nav_label()),
                )
                .children(context)
                .into_any_element()
        };

        let row: Div = div()
            .w_full()
            .min_w_0()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(space::S4))
            .pt(px(if compact { space::S3 } else { space::S4 }))
            .pb(px(space::S3))
            .child(left)
            .child(actions);
        // 分隔线挂外层通宽的一层：线通到窗口两边，标题内容才在里面用
        // 响应式内边距，与正文共用同一条左右边距缝。
        div()
            .w_full()
            .border_b_1()
            .border_color(ink.border)
            .child(
                div()
                    .w_full()
                    .px(px(gutter))
                    .child(row.id("page-title-row").test_support()),
            )
            .id("context-bar")
            .test_support()
    }
}

#[cfg(test)]
mod tests {
    use super::{Screen, progress_percent, screen_enter_opacity};

    #[test]
    fn screen_enter_is_a_plain_fade_from_dark() {
        assert_eq!(screen_enter_opacity(0.0), 0.0, "进场第一帧不许亮起跳");
        assert_eq!(screen_enter_opacity(1.0), 1.0);
        assert_eq!(screen_enter_opacity(-0.5), 0.0, "越界钳在 0");
        assert_eq!(screen_enter_opacity(1.5), 1.0, "越界钳在 1");
        let mid = screen_enter_opacity(0.5);
        assert!(
            (mid - 0.5).abs() < 1e-6,
            "中点透明度应是线性淡入的一半：{mid}"
        );
    }

    #[test]
    fn progress_percent_matches_gpui_kit_hundred_scale() {
        assert_eq!(progress_percent(0), 0.0);
        assert_eq!(progress_percent(59), 59.0);
        assert_eq!(progress_percent(97), 97.0);
        assert_eq!(progress_percent(100), 100.0);
        assert_eq!(progress_percent(140), 100.0, "超过 100 时封顶在 100");
    }

    #[test]
    fn fps_flag_only_accepts_explicit_on_values() {
        assert!(super::fps_flag_on(Some("1")));
        assert!(super::fps_flag_on(Some("true")));
        assert!(!super::fps_flag_on(Some("0")));
        assert!(!super::fps_flag_on(Some("")));
        assert!(!super::fps_flag_on(None));
    }

    #[test]
    fn navigation_ids_are_unique_and_language_independent() {
        let mut ids = std::collections::HashSet::new();
        for screen in Screen::ALL {
            assert!(
                screen
                    .nav_id()
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            );
            assert!(
                ids.insert(screen.nav_id()),
                "重复导航 ID: {}",
                screen.nav_id()
            );
        }
    }
}

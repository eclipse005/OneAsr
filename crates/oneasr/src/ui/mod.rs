use gpui_kit::assets::IconName;
use gpui_kit::base::Scrollbar;
use gpui_kit::component::button::Button;
use gpui_kit::component::{Icon, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::design::tokens::{fs, layout, radius, size, space};
use crate::design::{Ink, ink, motion};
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
pub mod queue;
pub(crate) mod score_tip;
pub(crate) mod scores;
pub(crate) mod segmented;
pub mod settings;
pub(crate) mod setup;
pub mod stats;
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
    lang: oneasr_core::i18n::UiLang,
) -> String {
    let align_text = if native_timestamps {
        t(L::MODELS_BADGE_NATIVE_TIMING).to_owned()
    } else {
        align.label(lang).to_owned()
    };
    format!("{} · {align_text}", asr.label(lang))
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
                        .max_w(px(layout::SHELL_PAGE_MAX))
                        .self_center()
                        .pl(px(gutter))
                        .pr(px(right_gutter))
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
    div()
        .w_full()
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
                .text_size(px(fs::SECTION))
                .font_weight(FontWeight(600.0))
                .text_color(ink.fg)
                .child(title.to_owned()),
        )
        .child(
            div()
                .text_size(px(fs::BODY))
                .text_color(ink.muted)
                .child(hint.to_owned()),
        )
        .child(actions)
}

pub(crate) fn empty_card(
    ink: &Ink,
    title_id: &'static str,
    icon: IconName,
    title: &str,
    hint: &str,
    actions: AnyElement,
) -> Div {
    div()
        .w_full()
        .max_w(px(560.0))
        .p(px(space::S6))
        .rounded(px(radius::CARD))
        .border_1()
        .border_color(ink.border)
        .bg(ink.surface)
        .child(empty_content(ink, title_id, icon, title, hint, actions))
}

pub(crate) fn empty_state(
    ink: &Ink,
    title_id: &'static str,
    icon: IconName,
    title: &str,
    hint: &str,
    actions: AnyElement,
) -> Div {
    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .p(px(space::S4))
        .child(empty_card(ink, title_id, icon, title, hint, actions))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    Queue,
    Transcript,
    Hotwords,
    Stats,
    History,
    Models,
    Settings,
    Guide,
}

impl Screen {
    #[allow(dead_code)]
    pub const ALL: [Screen; 8] = [
        Screen::Queue,
        Screen::Transcript,
        Screen::Hotwords,
        Screen::Stats,
        Screen::History,
        Screen::Models,
        Screen::Settings,
        Screen::Guide,
    ];

    pub fn nav_label(self) -> &'static str {
        match self {
            Screen::Queue => t(L::NAV_QUEUE),
            Screen::Transcript => t(L::NAV_TRANSCRIPT),
            Screen::Hotwords => t(L::NAV_HOTWORDS),
            Screen::Stats => t(L::NAV_STATS),
            Screen::History => t(L::NAV_HISTORY),
            Screen::Models => t(L::NAV_MODELS),
            Screen::Settings => t(L::NAV_SETTINGS),
            Screen::Guide => t(L::NAV_GUIDE),
        }
    }

    pub fn nav_id(self) -> &'static str {
        match self {
            Screen::Queue => "queue",
            Screen::Transcript => "transcript",
            Screen::Hotwords => "hotwords",
            Screen::Stats => "stats",
            Screen::History => "history",
            Screen::Models => "models",
            Screen::Settings => "settings",
            Screen::Guide => "guide",
        }
    }

    pub fn page_max(self) -> f32 {
        #[cfg(test)]
        debug_assert!(Self::ALL.contains(&self));
        layout::SHELL_PAGE_MAX
    }
}

pub fn init(cx: &mut App) {
    crate::design::theme::init(cx);
}

impl OneAsrApp {
    fn update_progress_tween(&mut self, window: &Window, cx: &App) {
        use crate::design::motion::Tween;
        let current_task = self.running_task_id().map(str::to_owned);
        if current_task != self.progress_task_id {
            self.progress_tween = None;
            self.progress_target = None;
            self.progress_task_id = current_task;
        }
        let target = self.progress_fraction();
        if target != self.progress_target {
            let now = cx.background_executor().now();
            if let Some(tween) = self.progress_tween.as_mut() {
                if let Some(target) = target {
                    tween.retarget(target, now);
                } else {
                    self.progress_tween = None;
                }
            } else if let Some(target) = target {
                self.progress_tween = Some(Tween::new(target, now));
            }
            self.progress_target = target;
        }
        let now = cx.background_executor().now();
        if let Some(tween) = self.progress_tween.as_ref()
            && tween.is_running(now)
        {
            window.request_animation_frame();
        }
    }
}

impl Render for OneAsrApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.update_progress_tween(window, cx);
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
                .child(chrome::titlebar(cx))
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
            .child(chrome::titlebar(cx))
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
            .child(drop_overlay(&ink, self.external_drag_over))
            // 评分明细浮层：贴着光标，画在根上（根的原点就是窗口原点）。
            .when_some(self.score_tip.shown.clone(), |this, tip| this.child(tip))
            .when_some(export_popover, |this, (anchor, popover)| {
                // 容器钉在展开点上：Popover 按触发器（1px 隐形按钮）定位，
                // 子元素若用绝对定位，量到的行框仍是容器在流内的位置，对不上。
                this.child(div().absolute().left(anchor.x).top(anchor.y).child(popover))
            })
            .into_any_element()
    }
}

fn drop_overlay(ink: &Ink, external_drag_over: bool) -> AnyElement {
    let label = t(L::DROP_TO_ADD);
    let overlay = div()
        .id("drop-overlay")
        .test_support()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .opacity(if external_drag_over { 1.0 } else { 0.0 })
        .child(
            div()
                .border_2()
                .border_dashed()
                .border_color(ink.accent)
                .bg(ink.accent_soft)
                .rounded(px(radius::CARD))
                .px(px(space::S6))
                .py(px(space::S5))
                .text_size(px(fs::SECTION))
                .font_weight(FontWeight(600.0))
                .text_color(ink.accent_fg)
                .child(
                    div()
                        .id("drop-overlay-label")
                        .test_support()
                        .aria_label(label)
                        .child(label),
                ),
        );
    if external_drag_over {
        overlay
            .with_animation(
                ElementId::Name("drop-overlay-fade".into()),
                crate::design::motion::enter(crate::design::motion::DUR_MICRO),
                |this, p| this.opacity(p),
            )
            .into_any_element()
    } else {
        overlay.into_any_element()
    }
}

impl OneAsrApp {
    fn canvas(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = layout::Width::from_px(f32::from(window.viewport_size().width));
        let gutter = width.gutter();
        let page_max = self.screen.page_max();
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
            .child(self.header(cx, gutter, page_max, width))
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
                    Screen::Settings => settings::render(self, window, cx),
                    Screen::Hotwords => hotwords::render(self, window, cx),
                    Screen::Stats => stats::render(self, window, cx),
                    Screen::History => self.history_view().clone().into_any_element(),
                    Screen::Models => models::render(self, window, cx),
                    Screen::Guide => guide::render(self, window, cx),
                };

                let full_bleed = matches!(
                    self.screen,
                    Screen::Queue
                        | Screen::Stats
                        | Screen::Models
                        | Screen::Settings
                        | Screen::Guide
                );
                let content = if full_bleed {
                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .flex()
                        .flex_col()
                        .child(content)
                        .into_any_element()
                } else {
                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .max_w(px(page_max))
                        .self_center()
                        .px(px(gutter))
                        .pb(px(gutter))
                        .flex()
                        .flex_col()
                        .child(content)
                        .into_any_element()
                };

                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_col()
                    .with_animation(
                        ElementId::Name(format!("screen-enter-{}", self.screen.nav_id()).into()),
                        motion::enter(motion::DUR_MICRO),
                        |this, p| {
                            this.opacity(0.65 + 0.35 * p)
                                .relative()
                                .top(px((1.0 - p) * 5.0))
                        },
                    )
                    .child(content)
                    .into_any_element()
            })
    }

    fn header(
        &self,
        cx: &mut Context<Self>,
        gutter: f32,
        page_max: f32,
        width: layout::Width,
    ) -> impl IntoElement {
        let ink = ink(cx);
        let compact = matches!(width, layout::Width::Compact);
        let transcript_has_task =
            self.screen == Screen::Transcript && self.selected_task().is_some();
        let context: Option<AnyElement> = match self.screen {
            Screen::Transcript if transcript_has_task => Some(transcript::context(self, cx)),
            Screen::Transcript => None,
            Screen::Hotwords => Some(hotwords::context(self, cx).into_any_element()),
            Screen::Stats => Some(stats::context(self, cx)),
            Screen::Guide => Some(guide::context(self, cx).into_any_element()),
            Screen::Queue | Screen::History | Screen::Models | Screen::Settings => None,
        };
        let actions = match self.screen {
            Screen::Queue => queue::actions(self, cx).into_any_element(),
            Screen::Transcript if !width.is_wide() => {
                transcript::actions(self, width, cx).into_any_element()
            }
            Screen::Transcript => div().into_any_element(),
            Screen::Settings => settings::actions(self, cx),
            Screen::Hotwords => hotwords::actions(self, cx).into_any_element(),
            Screen::Models => models::actions(self, cx),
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
            .when(
                matches!(self.screen, Screen::Stats | Screen::Models),
                |this| this.border_b_1().border_color(ink.border),
            )
            .child(left)
            .child(actions);
        div()
            .w_full()
            .max_w(px(page_max))
            .self_center()
            .px(px(gutter))
            .child(row.id("page-title-row").test_support())
            .id("context-bar")
            .test_support()
    }
}

#[cfg(test)]
mod tests {
    use super::{Screen, progress_percent};

    #[test]
    fn progress_percent_matches_gpui_kit_hundred_scale() {
        assert_eq!(progress_percent(0), 0.0);
        assert_eq!(progress_percent(59), 59.0);
        assert_eq!(progress_percent(97), 97.0);
        assert_eq!(progress_percent(100), 100.0);
        assert_eq!(progress_percent(140), 100.0, "超过 100 时封顶在 100");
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

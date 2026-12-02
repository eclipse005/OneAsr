use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::design::ink;
use crate::design::tokens::{fs, layout, space};
use crate::i18n::{L, t};

pub mod btn;
pub mod chrome;
pub mod guide;
mod guide_models;
pub mod history;
pub mod hotwords;
pub(crate) mod lang_picker;
pub mod manual;
pub mod models;
pub mod queue;
pub mod settings;
pub(crate) mod setup;
pub mod stats;
pub mod timing;
pub mod transcript;

/// `gpui_kit::component::progress::Progress::value` 的取值范围是 `0.0..=100.0`
/// （百分比，不是 `0.0..=1.0`）。所有下载进度条统一经这里换算，防止再写错量纲。
pub(crate) fn progress_percent(pct: u32) -> f32 {
    pct.min(100) as f32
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

    /// 与界面语言无关的导航身份，避免切语言时重建选中态与动画。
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
        match self {
            Screen::Queue => layout::QUEUE_PAGE_MAX,
            Screen::Transcript => layout::DOCUMENT_PAGE_MAX,
            Screen::Models | Screen::Stats | Screen::History => layout::PAGE_MAX,
            Screen::Settings | Screen::Hotwords => layout::SETTINGS_PAGE_MAX,
            Screen::Guide => layout::GUIDE_PAGE_MAX,
        }
    }
}

pub fn init(cx: &mut App) {
    use crate::design::tokens::color;
    use gpui_kit::component::Theme;
    Theme::update(cx, |theme| {
        let accent: Hsla = color::ACCENT.into();
        let accent_ink: Hsla = color::ACCENT_INK.into();
        let accent_soft: Hsla = color::ACCENT_SOFT.into();
        let surface: Hsla = color::SURFACE.into();

        theme.primary = accent;
        theme.primary_hover = accent_ink;
        theme.primary_active = accent_ink;
        theme.primary_foreground = surface;
        theme.button_primary_foreground = surface;

        theme.tokens.primary = accent.into();
        theme.tokens.primary_hover = accent_ink.into();
        theme.tokens.primary_active = accent_ink.into();
        theme.tokens.primary_foreground = surface.into();
        theme.tokens.button_primary = accent.into();
        theme.tokens.button_primary_hover = accent_ink.into();
        theme.tokens.button_primary_active = accent_ink.into();
        theme.tokens.button_primary_foreground = surface.into();

        theme.tokens.button_active = accent_soft.into();

        let hover: Hsla = color::HOVER.into();
        let raised: Hsla = color::RAISED.into();
        let text: Hsla = color::TEXT.into();
        let negative: Hsla = color::NEGATIVE.into();
        theme.tokens.button = surface.into();
        theme.tokens.button_foreground = text.into();
        theme.tokens.button_hover = hover.into();
        theme.tokens.button_secondary = raised.into();
        theme.tokens.button_secondary_foreground = text.into();
        theme.tokens.button_secondary_hover = hover.into();
        theme.tokens.button_secondary_active = accent_soft.into();
        theme.tokens.button_danger = negative.into();
        theme.tokens.button_danger_foreground = surface.into();
        theme.tokens.button_danger_hover = negative.into();
        theme.tokens.button_danger_active = negative.into();
        theme.tokens.accent = accent_soft.into();
        theme.tokens.accent_foreground = accent_ink.into();

        theme.accent = color::ACCENT_SOFT.into();
        theme.accent_foreground = color::ACCENT_INK.into();

        theme.background = color::GROUND.into();
        theme.foreground = color::TEXT.into();
        theme.popover = color::SURFACE.into();
        theme.popover_foreground = color::TEXT.into();
        theme.border = color::BORDER.into();
        theme.input = color::CONTROL.into();
        theme.ring = color::ACCENT.into();
        theme.caret = color::TEXT.into();
        theme.muted = color::RAISED.into();
        theme.muted_foreground = color::MUTED.into();
        theme.secondary = color::RAISED.into();
        theme.secondary_hover = color::HOVER.into();

        theme.secondary_active = color::ACCENT_SOFT.into();
        theme.secondary_foreground = color::TEXT.into();
        theme.danger = color::NEGATIVE.into();
        theme.danger_foreground = color::SURFACE.into();
        theme.success = color::POSITIVE.into();
        theme.success_foreground = color::SURFACE.into();
        theme.warning = color::WARNING.into();
        theme.warning_foreground = color::SURFACE.into();
        theme.info = color::ACCENT.into();
        theme.info_foreground = color::SURFACE.into();
        theme.sidebar = color::GROUND.into();
        theme.sidebar_foreground = color::TEXT.into();
        theme.sidebar_border = color::BORDER.into();
        theme.sidebar_accent = color::ACCENT_SOFT.into();
        theme.sidebar_accent_foreground = color::ACCENT_INK.into();
        theme.list_hover = color::HOVER.into();
        theme.list_active = color::ACCENT_SOFT.into();
        theme.list_active_border = color::ACCENT.into();
        theme.list_head = color::RAISED.into();
        theme.list_even = color::SURFACE.into();
        theme.table = color::SURFACE.into();
        theme.table_head = color::RAISED.into();
        theme.table_hover = color::HOVER.into();
        theme.table_active = color::ACCENT_SOFT.into();
        theme.table_active_border = color::ACCENT.into();
        theme.table_row_border = color::BORDER.into();
        theme.tab_bar = color::RAISED.into();
        theme.tab_bar_segmented = color::RAISED.into();
        theme.tab_active = color::ACCENT_SOFT.into();
        theme.tab_active_foreground = color::ACCENT_INK.into();
        theme.tab_foreground = color::MUTED.into();
        theme.selection = color::ACCENT_SOFT.into();
        theme.scrollbar = color::RAISED.into();
        theme.scrollbar_thumb = color::CONTROL.into();
        theme.scrollbar_thumb_hover = color::MUTED.into();
        theme.skeleton = color::RAISED.into();
        theme.slider_bar = color::ACCENT_TRACK.into();
        theme.slider_thumb = color::ACCENT.into();
        theme.switch = color::CONTROL.into();
        theme.switch_thumb = color::SURFACE.into();
        theme.progress_bar = color::ACCENT.into();
        theme.group_box = color::RAISED.into();
        theme.group_box_foreground = color::TEXT.into();
        theme.title_bar = color::GROUND.into();
        theme.title_bar_border = color::BORDER.into();
        theme.status_bar = color::GROUND.into();
        theme.status_bar_border = color::BORDER.into();
        theme.link = color::ACCENT.into();
        theme.link_hover = color::ACCENT_INK.into();
        theme.link_active = color::ACCENT_INK.into();
    });
}

impl Render for OneAsrApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ink = ink(cx);

        // 首启向导：保留共享 TitleBar，仅内容区替换成全页 Setup。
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
                .into_any_element();
        }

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
            }))
            .drag_over::<ExternalPaths>(move |style, _, _, _| {
                style.border_2().border_color(ink.accent)
            })
            .child(chrome::titlebar(cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .child(chrome::sidebar(self, cx))
                    .child(self.canvas(window, cx)),
            )
            .child(chrome::status_bar(self, cx))
            .into_any_element()
    }
}

impl OneAsrApp {
    fn canvas(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ink = ink(cx);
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
            .child(
                div()
                    .w_full()
                    .max_w(px(page_max))
                    .self_center()
                    .px(px(gutter))
                    .pt(px(gutter))
                    .pb(px(space::S3))
                    .child(
                        div()
                            .text_size(px(fs::PAGE))
                            .font_weight(FontWeight(650.0))
                            .text_color(ink.fg)
                            .child(self.screen.nav_label()),
                    ),
            )
            .child(self.context_bar(cx, gutter, page_max, width))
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

                let content = div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .max_w(px(page_max))
                    .self_center()
                    .flex()
                    .flex_col()
                    .child(content);

                if matches!(self.screen, Screen::Queue) {
                    content.into_any_element()
                } else {
                    content.px(px(gutter)).pb(px(gutter)).into_any_element()
                }
            })
    }

    fn context_bar(
        &self,
        cx: &mut Context<Self>,
        gutter: f32,
        page_max: f32,
        width: layout::Width,
    ) -> impl IntoElement {
        div()
            .w_full()
            .max_w(px(page_max))
            .self_center()
            .px(px(gutter))
            .pb(px(space::S4))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(space::S4))
            .child(match self.screen {
                Screen::Queue => queue::context(self, cx),
                Screen::Transcript => transcript::context(self, cx),
                Screen::Hotwords => hotwords::context(self, cx).into_any_element(),
                Screen::Stats => stats::context(self, cx),
                Screen::History => history::context(self, cx).into_any_element(),
                Screen::Models => models::context(self, cx),
                Screen::Guide => guide::context(self, cx).into_any_element(),

                Screen::Settings => settings::context(self, cx),
            })
            .child(match self.screen {
                Screen::Queue => queue::actions(self, cx).into_any_element(),
                Screen::Transcript if !width.is_wide() => {
                    transcript::actions(self, cx).into_any_element()
                }
                Screen::Transcript => div().into_any_element(),
                Screen::Settings => settings::actions(self, cx),
                Screen::Hotwords => hotwords::actions(self, cx).into_any_element(),
                Screen::Models => models::actions(self, cx),
                Screen::History => history::actions(self, cx).into_any_element(),
                Screen::Guide => guide::actions(self, cx).into_any_element(),
                _ => div().into_any_element(),
            })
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

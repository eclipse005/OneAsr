use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Icon, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use oneasr_core::AvailableLanguages;

use crate::app::OneAsrApp;
use crate::design::tokens::{fs, radius, size, space};
use crate::design::{Ink, ink};
use crate::i18n::{self, L, t};

pub(crate) const PRIMARY_LANG_LIMIT: usize = 5;
pub(crate) const FLAT_SCROLL_MAX_H: f32 = 208.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LangPickerMode {
    Folded,
    Flat,
}

pub(crate) type LangClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

pub(crate) fn partition_languages(
    avail: &AvailableLanguages,
) -> (Vec<&'static str>, Vec<&'static str>) {
    let split = avail.ids.len().min(PRIMARY_LANG_LIMIT);
    (avail.ids[..split].to_vec(), avail.ids[split..].to_vec())
}

pub(crate) struct LangPickerFooter {
    pub label: &'static str,
    pub on_click: LangClickHandler,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn language_popover(
    app: &OneAsrApp,
    key: String,
    avail: AvailableLanguages,
    current: &str,
    locked: bool,
    trigger: impl gpui_kit::component::Selectable + IntoElement + 'static,
    on_select: impl Fn(&mut OneAsrApp, &'static str, &mut Context<OneAsrApp>) + Copy + 'static,
    footer: Option<LangPickerFooter>,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Popover {
    language_popover_with_mode(
        app,
        key,
        avail,
        current,
        locked,
        trigger,
        on_select,
        footer,
        LangPickerMode::Folded,
        window,
        cx,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn language_popover_flat(
    app: &OneAsrApp,
    key: String,
    avail: AvailableLanguages,
    current: &str,
    locked: bool,
    trigger: impl gpui_kit::component::Selectable + IntoElement + 'static,
    on_select: impl Fn(&mut OneAsrApp, &'static str, &mut Context<OneAsrApp>) + Copy + 'static,
    footer: Option<LangPickerFooter>,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Popover {
    language_popover_with_mode(
        app,
        key,
        avail,
        current,
        locked,
        trigger,
        on_select,
        footer,
        LangPickerMode::Flat,
        window,
        cx,
    )
}

#[allow(clippy::too_many_arguments)]
fn language_popover_with_mode(
    app: &OneAsrApp,
    key: String,
    avail: AvailableLanguages,
    current: &str,
    locked: bool,
    trigger: impl gpui_kit::component::Selectable + IntoElement + 'static,
    on_select: impl Fn(&mut OneAsrApp, &'static str, &mut Context<OneAsrApp>) + Copy + 'static,
    footer: Option<LangPickerFooter>,
    mode: LangPickerMode,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Popover {
    let ui = oneasr_core::i18n::ui_lang();
    let (open, expanded) = app.lang_picker_open(&key);
    let (primary, rest) = partition_languages(&avail);
    let current_in_rest = rest.contains(&current);
    let rest_count = rest.len();

    let mut visible_ids: Vec<&'static str> = Vec::with_capacity(
        usize::from(avail.supports_auto)
            + primary.len()
            + if expanded || mode == LangPickerMode::Flat {
                rest.len()
            } else {
                0
            },
    );
    if avail.supports_auto {
        visible_ids.push(oneasr_core::lang::LANG_AUTO);
    }
    visible_ids.extend(primary);
    if expanded || mode == LangPickerMode::Flat {
        visible_ids.extend(rest);
    }

    let items: Vec<(&'static str, String, bool, LangClickHandler)> = visible_ids
        .into_iter()
        .map(|lang_id| {
            let label = i18n::source_language_label(lang_id, ui);
            let checked = lang_id == current;
            let handler: LangClickHandler =
                Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    on_select(this, lang_id, cx);
                    this.close_lang_picker(cx);
                }));
            (lang_id, label, checked, handler)
        })
        .collect();

    let key_open = key.clone();
    let on_open = cx.listener(move |this, next_open: &bool, _, cx| {
        if locked && *next_open {
            return;
        }
        this.set_lang_picker_open(key_open.clone(), *next_open, cx);
    });

    let key_toggle = key.clone();
    let on_toggle: LangClickHandler = Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
        if mode == LangPickerMode::Folded {
            this.toggle_lang_picker_expanded(&key_toggle, cx);
        }
    }));

    let on_escape = Rc::new(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
        if ev.keystroke.key.eq_ignore_ascii_case("escape") {
            this.close_lang_picker(cx);
        }
    }));

    // 退场：逻辑关后保持挂载淡出（官方 Presence），播完才卸载。
    let exit_sample =
        gpui_kit::base::motion::Presence::new(format!("lang-popover-presence-{key}"), open)
            .transition(
                gpui_kit::base::motion::Transition::new(crate::design::motion::exit_hold())
                    .easing(gpui_kit::base::motion::Easing::EaseIn),
            )
            .sample(window, cx);
    let effective_open = open || exit_sample.should_render();
    let exit_progress = exit_sample.progress;

    let key_popover = key.clone();
    Popover::new(ElementId::Name(
        format!("lang-popover-{key_popover}").into(),
    ))
    .open(effective_open)
    .on_open_change(move |next_open, window, cx| on_open(next_open, window, cx))
    .trigger(trigger)
    .content(move |_, _, cx| {
        let ink = ink(cx);
        let mut list = div().flex().flex_col().gap(px(2.0));
        for (lang_id, label, checked, handler) in &items {
            list = list.child(lang_option_row(
                &key,
                lang_id,
                label,
                *checked,
                handler.clone(),
                &ink,
            ));
        }

        let list_container: AnyElement = if expanded || mode == LangPickerMode::Flat {
            div()
                .id(ElementId::Name(format!("lang-scroll-{key}").into()))
                .max_h(px(if mode == LangPickerMode::Flat {
                    FLAT_SCROLL_MAX_H
                } else {
                    300.0
                }))
                .overflow_y_scrollbar()
                .pr(px(size::SCROLLBAR_GUTTER))
                .child(list)
                .into_any_element()
        } else {
            list.into_any_element()
        };

        let mut panel = div()
            .id(ElementId::Name(format!("lang-panel-{key}").into()))
            .test_support()
            .w(px(180.0))
            .p(px(space::S1))
            .flex()
            .flex_col()
            .gap(px(space::S1))
            .on_key_down({
                let on_escape = on_escape.clone();
                move |ev: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                    on_escape(ev, window, cx)
                }
            })
            .child(list_container);

        if rest_count > 0 && mode == LangPickerMode::Folded {
            let toggle = on_toggle.clone();
            let label = if expanded {
                t(L::LANG_PICKER_LESS).to_owned()
            } else {
                i18n::lang_picker_more(rest_count)
            };
            let highlight_more = !expanded && current_in_rest;
            panel = panel.child(
                div()
                    .pt(px(space::S1))
                    .border_t_1()
                    .border_color(ink.border)
                    .child(
                        div()
                            .id("lang-picker-toggle")
                            .test_support()
                            .h(px(30.0))
                            .px(px(space::S2))
                            .rounded(px(radius::CONTROL))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(space::S2))
                            .text_size(px(fs::META))
                            .text_color(if highlight_more {
                                ink.accent_fg
                            } else {
                                ink.muted
                            })
                            .hover(|style| style.bg(ink.hover))
                            .on_click(move |ev, window, cx| toggle(ev, window, cx))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(space::S1))
                                    .when(highlight_more, |this| {
                                        this.child(
                                            div().size(px(5.0)).rounded_full().bg(ink.accent),
                                        )
                                    })
                                    .child(label),
                            )
                            .child(
                                Icon::new(if expanded {
                                    IconName::ChevronUp
                                } else {
                                    IconName::ChevronDown
                                })
                                .xsmall()
                                .text_color(ink.faint),
                            ),
                    ),
            );
        }

        if let Some(footer) = footer.as_ref() {
            let handler = footer.on_click.clone();
            panel = panel.child(
                div()
                    .pt(px(space::S1))
                    .border_t_1()
                    .border_color(ink.border)
                    .child(
                        div()
                            .id(ElementId::Name(format!("lang-footer-{key}").into()))
                            .h(px(30.0))
                            .px(px(space::S2))
                            .rounded(px(radius::CONTROL))
                            .flex()
                            .items_center()
                            .text_size(px(fs::META))
                            .text_color(ink.muted)
                            .hover(|style| style.bg(ink.hover).text_color(ink.fg))
                            .on_click(move |ev, window, cx| handler(ev, window, cx))
                            .child(footer.label),
                    ),
            );
        }

        // 入场弹簧（挂链尾：with_animation 会包掉后续样式方法）。
        // 向下展开的下拉从触发器上方 10px 处滑入到位，方向与向上
        // 展开的状态栏引擎浮层相反；官方外观动画在受控 open 下
        // 看不见（挂载即终点帧），靠这层补。
        panel.with_animation(
            ElementId::Name(format!("lang-panel-in-{key}").into()),
            crate::design::motion::spring_pop_animation(),
            move |this, p| {
                this.opacity((p * exit_progress).clamp(0.0, 1.0))
                    .relative()
                    .top(px(-(1.0 - p) * 10.0))
            },
        )
    })
}

fn lang_option_row(
    key: &str,
    lang_id: &'static str,
    label: &str,
    checked: bool,
    on_click: LangClickHandler,
    ink: &Ink,
) -> impl IntoElement {
    div()
        .id(ElementId::Name(format!("lang-opt-{key}-{lang_id}").into()))
        .test_support()
        .h(px(30.0))
        .px(px(space::S2))
        .rounded(px(radius::CONTROL))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(space::S2))
        .bg(if checked {
            ink.accent_soft
        } else {
            gpui_kit::transparent_black()
        })
        .text_size(px(fs::BODY))
        .font_weight(FontWeight(if checked { 600.0 } else { 400.0 }))
        .text_color(if checked { ink.accent_fg } else { ink.fg })
        .hover(|style| style.bg(if checked { ink.accent_soft } else { ink.hover }))
        .on_click(move |ev, window, cx| on_click(ev, window, cx))
        .child(
            div()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .child(
                    div()
                        .flex_shrink_0()
                        .child(crate::ui::flags::flag_element(lang_id)),
                )
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(label.to_owned()),
                ),
        )
        .when(checked, |this| {
            this.child(Icon::new(IconName::Check).xsmall().text_color(ink.accent))
        })
}

#[cfg(test)]
mod tests {
    use super::{PRIMARY_LANG_LIMIT, partition_languages};
    use oneasr_core::{ModelId, available_languages_for};

    #[test]
    fn partition_languages_shows_five_primary_and_folds_the_rest() {
        let qwen = available_languages_for(ModelId::Qwen3Asr06B, ModelId::QwenAlignUltra, true);
        let (primary, rest) = partition_languages(&qwen);
        assert_eq!(primary.len(), PRIMARY_LANG_LIMIT);
        assert_eq!(primary, ["zh", "en", "yue", "ja", "ko"]);
        assert_eq!(rest.len(), 6);

        let fluid =
            available_languages_for(ModelId::FluidSpeechPro, ModelId::QwenAlignUltra, false);
        let (primary, rest) = partition_languages(&fluid);
        assert_eq!(primary.len(), PRIMARY_LANG_LIMIT);
        assert_eq!(primary, ["en", "fr", "de", "it", "es"]);
        assert_eq!(rest.len(), 20);
        assert!(rest.contains(&"nl"));

        let small = oneasr_core::AvailableLanguages {
            ids: vec!["zh", "en", "ja"],
            supports_auto: false,
        };
        let (primary, rest) = partition_languages(&small);
        assert_eq!(primary, ["zh", "en", "ja"]);
        assert!(rest.is_empty(), "不超过 5 个语种时不需要更多分组");
    }
}

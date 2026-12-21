use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use oneasr_core::AvailableLanguages;

use crate::app::OneAsrApp;
use crate::design::tokens::{fs, radius, size, space};
use crate::design::{Ink, ink, motion};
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

/// 语言下拉的静态配置（键、候选语言、当前值、是否锁定、页脚）：
/// 三个入口共用一份，模式（折叠/平铺）与触发器、回调仍分开传。
pub(crate) struct LangPickerSpec<'a> {
    pub key: String,
    pub avail: AvailableLanguages,
    pub current: &'a str,
    pub locked: bool,
    pub footer: Option<LangPickerFooter>,
}

pub(crate) fn language_popover(
    app: &OneAsrApp,
    spec: LangPickerSpec<'_>,
    trigger: impl gpui_kit::component::Selectable + IntoElement + 'static,
    on_select: impl Fn(&mut OneAsrApp, &'static str, &mut Context<OneAsrApp>) + Copy + 'static,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Popover {
    language_popover_with_mode(
        app,
        spec,
        trigger,
        on_select,
        LangPickerMode::Folded,
        window,
        cx,
    )
}

pub(crate) fn language_popover_flat(
    app: &OneAsrApp,
    spec: LangPickerSpec<'_>,
    trigger: impl gpui_kit::component::Selectable + IntoElement + 'static,
    on_select: impl Fn(&mut OneAsrApp, &'static str, &mut Context<OneAsrApp>) + Copy + 'static,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Popover {
    language_popover_with_mode(
        app,
        spec,
        trigger,
        on_select,
        LangPickerMode::Flat,
        window,
        cx,
    )
}

fn language_popover_with_mode(
    app: &OneAsrApp,
    spec: LangPickerSpec<'_>,
    trigger: impl gpui_kit::component::Selectable + IntoElement + 'static,
    on_select: impl Fn(&mut OneAsrApp, &'static str, &mut Context<OneAsrApp>) + Copy + 'static,
    mode: LangPickerMode,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Popover {
    let LangPickerSpec {
        key,
        avail,
        current,
        locked,
        footer,
    } = spec;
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

    let item_focus: Vec<FocusHandle> = items
        .iter()
        .map(|(lang_id, ..)| {
            crate::ui::keyed_tab_focus(
                window,
                cx,
                ElementId::Name(format!("lang-opt-focus-{key}-{lang_id}").into()),
            )
        })
        .collect();
    let has_toggle = rest_count > 0 && mode == LangPickerMode::Folded;
    let toggle_focus = has_toggle.then(|| {
        crate::ui::keyed_tab_focus(
            window,
            cx,
            ElementId::Name(format!("lang-toggle-focus-{key}").into()),
        )
    });
    let footer_focus = footer.as_ref().map(|_| {
        crate::ui::keyed_tab_focus(
            window,
            cx,
            ElementId::Name(format!("lang-footer-focus-{key}").into()),
        )
    });
    let toggle_ix = item_focus.len();
    let footer_ix = item_focus.len() + usize::from(toggle_focus.is_some());
    let mut nav_handles: Vec<FocusHandle> = item_focus.clone();
    if let Some(focus) = toggle_focus.as_ref() {
        nav_handles.push(focus.clone());
    }
    if let Some(focus) = footer_focus.as_ref() {
        nav_handles.push(focus.clone());
    }
    let nav_handles = Rc::new(nav_handles);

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
    let sample = motion::presence_sample(
        format!("lang-popover-presence-{key}"),
        open,
        cx.theme().motion_tokens().duration_normal,
        window,
        cx,
    );
    let offset = motion::overlay_slide_offset(
        format!("lang-popover-presence-{key}"),
        open,
        sample.should_render(),
        -cx.theme()
            .motion_tokens()
            .distance_medium
            .to_pixels(window.rem_size()),
        window,
        cx,
    );
    let progress = sample.progress;

    let key_popover = key.clone();
    Popover::new(ElementId::Name(
        format!("lang-popover-{key_popover}").into(),
    ))
    // 逻辑关闭立刻把 open=false 交给 Popover 释放焦点与命中测试；
    // 退场淡出期间若继续传 true，Popover 会 sync_open(true) 把浮层重新
    // 注册成开启态，抢回焦点并继续用 .occlude() 吞掉外面的点击。
    .open(open)
    .on_open_change(move |next_open, window, cx| on_open(next_open, window, cx))
    .trigger(trigger)
    .content(move |_, _, cx| {
        let ink = ink(cx);
        let mut list = div().flex().flex_col().gap(px(2.0));
        for (ix, (lang_id, label, checked, handler)) in items.iter().enumerate() {
            list = list.child(lang_option_row(
                &key,
                lang_id,
                label,
                *checked,
                handler.clone(),
                open,
                &item_focus[ix],
                nav_handles.clone(),
                ix,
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
            .when(open, |el| {
                el.on_key_down({
                    let on_escape = on_escape.clone();
                    move |ev: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                        on_escape(ev, window, cx)
                    }
                })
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
                            .when_some(toggle_focus.as_ref(), |el, focus| {
                                el.track_focus(focus)
                                    .role(Role::Button)
                                    .aria_label(label.to_owned())
                                    .aria_expanded(expanded)
                                    .tab_index(0)
                                    .focus_visible(|style| style.bg(ink.hover))
                                    .on_key_down(lang_row_key_down(nav_handles.clone(), toggle_ix))
                            })
                            .when(open, |el| {
                                el.hover(|style| style.bg(ink.hover))
                                    .on_click(move |ev, window, cx| toggle(ev, window, cx))
                            })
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
                            .when_some(footer_focus.as_ref(), |el, focus| {
                                el.track_focus(focus)
                                    .role(Role::Button)
                                    .aria_label(footer.label)
                                    .tab_index(0)
                                    .focus_visible(|style| style.bg(ink.hover))
                                    .on_key_down(lang_row_key_down(nav_handles.clone(), footer_ix))
                            })
                            .when(open, |el| {
                                el.hover(|style| style.bg(ink.hover).text_color(ink.fg))
                                    .on_click(move |ev, window, cx| handler(ev, window, cx))
                            })
                            .child(footer.label),
                    ),
            );
        }

        panel.opacity(progress).relative().top(offset)
    })
}

fn lang_row_key_down(
    handles: Rc<Vec<FocusHandle>>,
    ix: usize,
) -> impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static {
    move |ev, window, cx| {
        let n = handles.len();
        if n == 0 {
            return;
        }
        let next = match ev.keystroke.key.as_str() {
            "down" | "arrowdown" => (ix + 1) % n,
            "up" | "arrowup" => (ix + n - 1) % n,
            "home" => 0,
            "end" => n - 1,
            _ => return,
        };
        handles[next].focus(window, cx);
        cx.stop_propagation();
    }
}

#[allow(clippy::too_many_arguments)]
fn lang_option_row(
    key: &str,
    lang_id: &'static str,
    label: &str,
    checked: bool,
    on_click: LangClickHandler,
    interactive: bool,
    focus: &FocusHandle,
    nav: Rc<Vec<FocusHandle>>,
    ix: usize,
    ink: &Ink,
) -> impl IntoElement {
    div()
        .id(ElementId::Name(format!("lang-opt-{key}-{lang_id}").into()))
        .test_support()
        .track_focus(focus)
        .role(Role::RadioButton)
        .aria_label(label.to_owned())
        .aria_selected(checked)
        .tab_index(0)
        .focus_visible(|style| style.bg(ink.hover))
        .on_key_down(lang_row_key_down(nav, ix))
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
        .when(interactive, |el| {
            el.hover(|style| style.bg(if checked { ink.accent_soft } else { ink.hover }))
                .on_click(move |ev, window, cx| on_click(ev, window, cx))
        })
        .child(
            div()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .child(
                    div()
                        .flex_shrink_0()
                        .child(crate::ui::flags::flag_element(lang_id, ink.border)),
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

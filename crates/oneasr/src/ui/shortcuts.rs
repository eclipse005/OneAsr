//! 快捷键查看与改键浮层：直接由 `keymap::COMMANDS` 生成，编辑先写入弹窗草稿，
//! 点击底栏「保存」才单独落盘并热重载（不牵动设置页的其它未保存项）。

use std::collections::BTreeMap;

use gpui_kit::assets::IconName;
use gpui_kit::component::{ActiveTheme as _, Disableable, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use oneasr_core::i18n::UiLang;

use crate::app::{KeybindingFeedback, OneAsrApp};
use crate::design::motion;
use crate::design::tokens::{fs, radius, space};
use crate::design::{Ink, ink};
use crate::i18n::{L, ShortcutPlatform, t};
use crate::keymap::{self, CommandSpec, ShortcutGroup};
use crate::ui::btn;

pub(crate) fn layer(
    app: &OneAsrApp,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let open = app.shortcut_sheet_open;
    let sample = motion::presence_sample(
        "shortcut-sheet-presence",
        open,
        cx.theme().motion_tokens().duration_normal,
        window,
        cx,
    );
    let offset = motion::overlay_slide_offset(
        "shortcut-sheet-presence",
        open,
        sample.should_render(),
        -cx.theme()
            .motion_tokens()
            .distance_medium
            .to_pixels(window.rem_size()),
        window,
        cx,
    );
    if !sample.should_render() {
        return div().into_any_element();
    }
    let exiting = !open;
    let ink = ink(cx);
    let lang = app.ui_lang();
    let bindings = app.shortcut_sheet_bindings();
    let active_group = app.shortcut_sheet_group;
    let dirty_count = app.shortcut_sheet_dirty_count();
    let dirty = app.shortcut_sheet_dirty();
    let platform = ShortcutPlatform::current();
    let recording = app.keybinding_recording;

    let feedback_text = app
        .keybinding_feedback
        .as_ref()
        .map(|feedback| match feedback {
            KeybindingFeedback::Problem(problem) => {
                crate::i18n::sc_problem(*problem, lang).to_owned()
            }
            KeybindingFeedback::Conflict { with, chord } => {
                let with_label = keymap::command_by_id(with)
                    .map(|spec| spec.label.get(lang))
                    .unwrap_or(with);
                crate::i18n::sc_conflict(with_label, chord, lang)
            }
        });
    let feedback_label = feedback_text.clone().unwrap_or_default();

    let viewport = window.viewport_size();
    let card_w = (f32::from(viewport.width) - 96.0).clamp(420.0, 720.0);
    let scroll_h = (f32::from(viewport.height) - 290.0).clamp(200.0, 460.0);

    let header = div()
        .px(px(space::S6))
        .pt(px(space::S5))
        .pb(px(space::S3))
        .flex()
        .items_start()
        .gap(px(space::S3))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .id("shortcut-sheet-title")
                        .test_support()
                        .text_size(px(fs::CARD_TITLE))
                        .font_weight(FontWeight(600.0))
                        .text_color(ink.fg)
                        .child(t(L::SC_SHEET_TITLE)),
                )
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .child(t(L::S_SHORTCUTS_HINT)),
                ),
        )
        .child(
            btn::icon(
                "shortcut-sheet-close",
                IconName::Close,
                t(L::SC_SHEET_CLOSE),
            )
            .small()
            .when(!exiting, |el| {
                el.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.close_shortcut_sheet(cx);
                }))
            }),
        );

    let tabs = group_tabs(active_group, &ink, lang, exiting, cx);

    let visible_groups: Vec<ShortcutGroup> = match active_group {
        Some(group) => vec![group],
        None => ShortcutGroup::ALL.to_vec(),
    };
    let mut body = div().flex().flex_col().gap(px(space::S5)).min_w_0();
    for group in visible_groups {
        body = body.child(group_card(
            group, &ink, bindings, platform, lang, recording, exiting, cx,
        ));
    }

    let feedback = div()
        .id("sc-feedback")
        .test_support()
        .px(px(space::S6))
        .h(px(22.0))
        .min_w_0()
        .flex()
        .items_center()
        .opacity(if feedback_text.is_some() { 1.0 } else { 0.0 })
        .child(
            div()
                .id("sc-feedback-text")
                .test_support()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(fs::META))
                .text_color(ink.warn)
                .aria_label(feedback_label.clone())
                .child(feedback_label),
        );

    let status_text = crate::i18n::sc_sheet_status(dirty_count, keymap::COMMANDS.len(), lang);
    let footer = div()
        .px(px(space::S6))
        .py(px(space::S3))
        .border_t_1()
        .border_color(ink.border)
        .bg(ink.bg.alpha(0.35))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(space::S3))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S3))
                .min_w_0()
                .child(
                    btn::secondary("sc-reset-all")
                        .small()
                        .label(t(L::S_SHORTCUTS_RESET_ALL))
                        .disabled(bindings.is_empty())
                        .when(!exiting && !bindings.is_empty(), |el| {
                            el.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.reset_all_keybindings(cx);
                            }))
                        }),
                )
                .child(
                    div()
                        .id("shortcut-sheet-status")
                        .test_support()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(fs::META))
                        .text_color(if dirty { ink.warn } else { ink.faint })
                        .child(status_text),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .flex_shrink_0()
                .gap(px(space::S2))
                .child(
                    btn::secondary("shortcut-sheet-cancel")
                        .label(t(L::SC_SHEET_CANCEL))
                        .when(!exiting, |el| {
                            el.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.close_shortcut_sheet(cx);
                            }))
                        }),
                )
                .child(
                    btn::primary("shortcut-sheet-save")
                        .icon(IconName::Save)
                        .label(t(L::SC_SHEET_SAVE))
                        .disabled(!dirty)
                        .when(!exiting && dirty, |el| {
                            el.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.save_shortcut_sheet(cx);
                            }))
                        }),
                ),
        );

    let card = div()
        .id("shortcut-sheet")
        .test_support()
        .aria_label(t(L::SC_SHEET_TITLE))
        .w(px(card_w))
        .max_w_full()
        .bg(ink.surface)
        .border_1()
        .border_color(ink.border)
        .rounded(px(radius::PANEL))
        .shadow_lg()
        .overflow_hidden()
        .flex()
        .flex_col()
        .opacity(sample.progress.clamp(0.0, 1.0))
        .relative()
        .top(offset)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(header)
        .child(tabs)
        .child(
            div()
                .id("shortcut-sheet-scroll")
                .test_support()
                .px(px(space::S6))
                .pb(px(space::S2))
                .max_h(px(scroll_h))
                .overflow_y_scroll()
                .child(body),
        )
        .child(feedback)
        .child(footer)
        .when(!exiting, |el| el.occlude());

    div()
        .id("shortcut-sheet-layer")
        .test_support()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .id("shortcut-sheet-backdrop")
                .test_support()
                .absolute()
                .inset_0()
                .bg(black().alpha(0.32 * sample.progress.clamp(0.0, 1.0)))
                .when(!exiting, |el| {
                    el.on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, _, cx| {
                            this.close_shortcut_sheet(cx);
                        }),
                    )
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.close_shortcut_sheet(cx);
                    }))
                }),
        )
        .child(card)
        .into_any_element()
}

fn group_tabs(
    active: Option<ShortcutGroup>,
    ink: &Ink,
    lang: UiLang,
    exiting: bool,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let mut row = div()
        .px(px(space::S6))
        .pb(px(space::S4))
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(space::S2));
    row = row.child(group_tab(
        "shortcut-tab-all",
        t(L::SC_SHEET_ALL),
        keymap::COMMANDS.len(),
        None,
        active.is_none(),
        ink,
        exiting,
        cx,
    ));
    for group in ShortcutGroup::ALL {
        let count = keymap::COMMANDS
            .iter()
            .filter(|spec| spec.group == group)
            .count();
        row = row.child(group_tab(
            ElementId::Name(format!("shortcut-tab-{group:?}").into()),
            group.label().get(lang),
            count,
            Some(group),
            active == Some(group),
            ink,
            exiting,
            cx,
        ));
    }
    row
}

#[allow(clippy::too_many_arguments)]
fn group_tab(
    id: impl Into<ElementId>,
    label: &'static str,
    count: usize,
    target: Option<ShortcutGroup>,
    selected: bool,
    ink: &Ink,
    exiting: bool,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    div()
        .id(id)
        .test_support()
        .aria_label(label)
        .cursor_pointer()
        .h(px(28.0))
        .px(px(space::S3))
        .rounded_full()
        .border_1()
        .border_color(if selected {
            ink.accent.alpha(0.35)
        } else {
            ink.border
        })
        .bg(if selected {
            ink.accent_soft
        } else {
            ink.raised.alpha(0.6)
        })
        .hover(|s| s.bg(if selected { ink.accent_soft } else { ink.hover }))
        .flex()
        .items_center()
        .gap(px(6.0))
        .text_size(px(fs::META))
        .font_weight(if selected {
            FontWeight(600.0)
        } else {
            FontWeight(500.0)
        })
        .text_color(if selected { ink.accent_fg } else { ink.muted })
        .child(label)
        .child(
            div()
                .text_size(px(11.0))
                .font_features(crate::design::tabular())
                .text_color(if selected {
                    ink.accent_fg.alpha(0.8)
                } else {
                    ink.faint
                })
                .child(count.to_string()),
        )
        .when(!exiting, |el| {
            el.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.set_shortcut_sheet_group(target, cx);
            }))
        })
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn group_card(
    group: ShortcutGroup,
    ink: &Ink,
    overrides: &BTreeMap<String, String>,
    platform: ShortcutPlatform,
    lang: UiLang,
    recording: Option<&'static str>,
    exiting: bool,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let specs: Vec<&'static CommandSpec> = keymap::COMMANDS
        .iter()
        .filter(|spec| spec.group == group)
        .collect();
    let mut list = div()
        .w_full()
        .rounded(px(radius::CARD))
        .border_1()
        .border_color(ink.border)
        .bg(ink.bg.alpha(0.45))
        .overflow_hidden()
        .flex()
        .flex_col();
    for (ix, spec) in specs.iter().enumerate() {
        let is_last = ix + 1 == specs.len();
        list = list.child(command_row(
            spec, ink, overrides, platform, lang, recording, exiting, is_last, cx,
        ));
    }
    div()
        .flex()
        .flex_col()
        .gap(px(space::S2))
        .min_w_0()
        .child(
            div()
                .id(ElementId::Name(format!("shortcut-group-{group:?}").into()))
                .test_support()
                .px(px(2.0))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(fs::META))
                        .font_weight(FontWeight(600.0))
                        .text_color(ink.muted)
                        .child(group.label().get(lang)),
                )
                .child(
                    div()
                        .text_size(px(fs::META))
                        .font_features(crate::design::tabular())
                        .text_color(ink.faint)
                        .child(specs.len().to_string()),
                ),
        )
        .child(list)
}

#[allow(clippy::too_many_arguments)]
fn command_row(
    spec: &'static CommandSpec,
    ink: &Ink,
    overrides: &BTreeMap<String, String>,
    platform: ShortcutPlatform,
    lang: UiLang,
    recording: Option<&'static str>,
    exiting: bool,
    is_last: bool,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let chord = keymap::effective_chord(spec, overrides, platform);
    let hint = chord.format_for(platform);
    let customized = overrides.contains_key(spec.id);
    let is_recording = recording == Some(spec.id);
    let alias_text = alias_hint(spec.aliases, platform);
    let button_label = if is_recording {
        t(L::S_SHORTCUTS_RECORDING).to_owned()
    } else {
        hint.clone()
    };
    let button_tip = if is_recording {
        t(L::S_SHORTCUTS_RECORDING).to_owned()
    } else {
        hint
    };
    let reset_label = t(L::S_SHORTCUTS_RESET_ONE);
    div()
        .id(ElementId::Name(format!("shortcut-row-{}", spec.id).into()))
        .test_support()
        .h(px(42.0))
        .px(px(space::S4))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(space::S3))
        .min_w_0()
        .when(!is_last, |el| el.border_b_1().border_color(ink.border))
        .hover(|s| s.bg(ink.hover.alpha(0.45)))
        .child(
            div()
                .min_w_0()
                .flex_1()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(fs::BODY))
                        .text_color(ink.fg)
                        .child(spec.label.get(lang)),
                )
                .child(
                    div()
                        .id(ElementId::Name(
                            format!("shortcut-custom-{}", spec.id).into(),
                        ))
                        .test_support()
                        .aria_label(t(L::SC_SHEET_CUSTOMIZED))
                        .flex_shrink_0()
                        .size(px(6.0))
                        .rounded_full()
                        .bg(ink.accent)
                        .opacity(if customized { 1.0 } else { 0.0 }),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .flex_shrink_0()
                .gap(px(space::S2))
                .when(!alias_text.is_empty(), |el| {
                    el.child(
                        div()
                            .id(ElementId::Name(
                                format!("shortcut-alias-{}", spec.id).into(),
                            ))
                            .test_support()
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(radius::PILL))
                            .bg(ink.raised)
                            .text_size(px(fs::META))
                            .text_color(ink.faint)
                            .whitespace_nowrap()
                            .child(alias_text),
                    )
                })
                .child(
                    btn::secondary(ElementId::Name(format!("sc-record-{}", spec.id).into()))
                        .small()
                        .h(px(28.0))
                        .min_w(px(64.0))
                        .px(px(space::S3))
                        .font_features(crate::design::tabular())
                        .label(button_label)
                        .disabled(!spec.editable)
                        .bg(if is_recording || customized {
                            ink.accent_soft
                        } else {
                            ink.surface
                        })
                        .border_color(if is_recording {
                            ink.accent
                        } else if customized {
                            ink.accent.alpha(0.45)
                        } else {
                            ink.control
                        })
                        .when(is_recording || customized, |b| b.text_color(ink.accent_fg))
                        .tooltip(button_tip)
                        .when(!exiting && spec.editable, |b| {
                            b.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.begin_keybinding_record(spec.id, window, cx);
                            }))
                        }),
                )
                .child(
                    btn::icon(
                        ElementId::Name(format!("sc-reset-{}", spec.id).into()),
                        IconName::RotateCcw,
                        reset_label,
                    )
                    .small()
                    .w(px(26.0))
                    .h(px(26.0))
                    .disabled(!customized)
                    .opacity(if customized { 1.0 } else { 0.0 })
                    .when(!exiting && customized, |b| {
                        b.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.reset_keybinding(spec.id, cx);
                        }))
                    }),
                ),
        )
        .into_any_element()
}

fn alias_hint(aliases: &[&'static str], platform: ShortcutPlatform) -> String {
    aliases
        .iter()
        .filter_map(|alias| keymap::KeyChord::parse(alias).map(|chord| chord.format_for(platform)))
        .collect::<Vec<_>>()
        .join(" / ")
}

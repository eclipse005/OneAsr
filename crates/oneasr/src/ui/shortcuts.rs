//! 快捷键查看与改键浮层：直接由 `keymap::COMMANDS` 生成，键位实时读
//! `settings.keybindings`，改键后无需重启即可生效。同时服务于设置页
//! 「管理快捷键」入口与全局 `F1` / `Ctrl/Cmd+/`（及工具栏键盘按钮）。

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
    let overrides = &app.settings().keybindings;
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
    let card_w = (f32::from(viewport.width) - 96.0).clamp(360.0, 860.0);
    let scroll_h = (f32::from(viewport.height) - 180.0).clamp(180.0, 620.0);
    let two_col = card_w >= 680.0;

    let content = if two_col {
        let left_groups = [ShortcutGroup::Playback, ShortcutGroup::Global];
        let right_groups = [
            ShortcutGroup::Proofreading,
            ShortcutGroup::TimingAndSplit,
            ShortcutGroup::SelectionAndNav,
        ];
        div()
            .w_full()
            .flex()
            .items_start()
            .gap(px(space::S7))
            .child(
                group_column(
                    &left_groups,
                    &ink,
                    overrides,
                    platform,
                    lang,
                    recording,
                    exiting,
                    cx,
                )
                .flex_1()
                .min_w_0(),
            )
            .child(
                group_column(
                    &right_groups,
                    &ink,
                    overrides,
                    platform,
                    lang,
                    recording,
                    exiting,
                    cx,
                )
                .flex_1()
                .min_w_0(),
            )
    } else {
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(space::S3))
            .child(group_column(
                &ShortcutGroup::ALL,
                &ink,
                overrides,
                platform,
                lang,
                recording,
                exiting,
                cx,
            ))
    };

    let header = div()
        .flex()
        .items_center()
        .gap(px(space::S3))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.0))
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
            div().flex_shrink_0().child(
                btn::secondary("sc-reset-all")
                    .small()
                    .label(t(L::S_SHORTCUTS_RESET_ALL))
                    .disabled(overrides.is_empty())
                    .when(!exiting && !overrides.is_empty(), |el| {
                        el.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.reset_all_keybindings(cx);
                        }))
                    }),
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

    let feedback = div()
        .id("sc-feedback")
        .test_support()
        .h(px(18.0))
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

    let card = div()
        .id("shortcut-sheet")
        .test_support()
        .aria_label(t(L::SC_SHEET_TITLE))
        .w(px(card_w))
        .max_w_full()
        .bg(ink.surface)
        .border_1()
        .border_color(ink.border)
        .rounded(px(radius::CARD))
        .shadow_md()
        .p(px(space::S5))
        .flex()
        .flex_col()
        .gap(px(space::S2))
        .opacity(sample.progress.clamp(0.0, 1.0))
        .relative()
        .top(offset)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(header)
        .child(feedback)
        .child(
            div()
                .id("shortcut-sheet-scroll")
                .test_support()
                .max_h(px(scroll_h))
                .overflow_y_scroll()
                .child(content),
        )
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

#[allow(clippy::too_many_arguments)]
fn group_column(
    groups: &[ShortcutGroup],
    ink: &Ink,
    overrides: &BTreeMap<String, String>,
    platform: ShortcutPlatform,
    lang: UiLang,
    recording: Option<&'static str>,
    exiting: bool,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let mut col = div().flex().flex_col().gap(px(space::S3)).min_w_0();
    for group in groups {
        let mut rows = div().flex().flex_col().gap(px(2.0)).min_w_0();
        for spec in keymap::COMMANDS.iter().filter(|spec| spec.group == *group) {
            rows = rows.child(command_row(
                spec, ink, overrides, platform, lang, recording, exiting, cx,
            ));
        }
        col = col.child(
            div()
                .flex()
                .flex_col()
                .gap(px(space::S1))
                .min_w_0()
                .child(
                    div()
                        .id(ElementId::Name(format!("shortcut-group-{group:?}").into()))
                        .test_support()
                        .pb(px(space::S1))
                        .border_b_1()
                        .border_color(ink.border)
                        .text_size(px(fs::META))
                        .font_weight(FontWeight(600.0))
                        .text_color(ink.fg)
                        .child(group.label().get(lang)),
                )
                .child(rows),
        );
    }
    col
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
        .h(px(22.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(space::S2))
        .min_w_0()
        .child(
            div()
                .min_w_0()
                .flex_1()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(fs::META))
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
                        .size(px(5.0))
                        .rounded(px(radius::PILL))
                        .bg(ink.accent)
                        .opacity(if customized { 1.0 } else { 0.0 }),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .flex_shrink_0()
                .gap(px(space::S1))
                .when(!alias_text.is_empty(), |el| {
                    el.child(
                        div()
                            .id(ElementId::Name(
                                format!("shortcut-alias-{}", spec.id).into(),
                            ))
                            .test_support()
                            .text_size(px(fs::META))
                            .text_color(ink.faint)
                            .whitespace_nowrap()
                            .child(alias_text),
                    )
                })
                .child(
                    btn::secondary(ElementId::Name(format!("sc-record-{}", spec.id).into()))
                        .xsmall()
                        .h(px(22.0))
                        .min_w(px(56.0))
                        .px(px(space::S2))
                        .font_features(crate::design::tabular())
                        .label(button_label)
                        .disabled(!spec.editable)
                        .when(is_recording || customized, |b| {
                            b.border_color(ink.accent)
                                .text_color(ink.accent_fg)
                                .bg(ink.accent_soft)
                        })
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
                    .w(px(22.0))
                    .h(px(22.0))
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

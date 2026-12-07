use gpui_kit::assets::IconName;
use gpui_kit::component::Sizable;
use gpui_kit::component::hover_card::HoverCard;
use gpui_kit::component::menu::{ContextMenuExt, DropdownMenu, PopupMenu, PopupMenuItem};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::design::tokens::{fs, layout, radius, size, space};
use crate::design::{Ink, ink};
use crate::i18n::{L, t};
use crate::ui::btn;
use crate::ui::guide::base_card;
use oneasr_core::asr::ModelDirStatus;
use oneasr_core::{ModelId, ModelKind};
use std::rc::Rc;

pub fn actions(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let total = ModelId::all().count();
    let ready = ModelId::all()
        .filter(|id| {
            oneasr_core::asr::model_dir_status(*id, &app.model_home_dir(*id))
                == ModelDirStatus::Ready
        })
        .count();
    div()
        .flex()
        .items_center()
        .gap(px(space::S3))
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink(cx).muted)
                .font_features(crate::design::tabular())
                .child(crate::i18n::models_ready_summary(ready, total)),
        )
        .child(
            btn::ghost("models-open-root")
                .small()
                .icon(IconName::FolderOpen)
                .accessibility_label(t(L::MODELS_OPEN_ROOT))
                .tooltip(t(L::MODELS_OPEN_ROOT))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.open_models_root(cx))),
        )
        .into_any_element()
}

pub fn render(app: &OneAsrApp, window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let width = layout::Width::from_px(f32::from(window.viewport_size().width));
    let compact = matches!(width, layout::Width::Compact);

    let body = div()
        .id("models-body")
        .test_support()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(space::S5))
        .pt(px(space::S1))
        .pb(px(space::S4))
        .child(active_stack_bar(app, &ink, compact))
        .child(asr_group(app, width, &ink, window, cx))
        .child(align_group(app, &ink, cx))
        .child(hotword_group(app, &ink, cx));

    crate::ui::page_scroll("models-scroll", &app.models_scroll, width, body)
}

fn active_stack_bar(app: &OneAsrApp, ink: &Ink, compact: bool) -> impl IntoElement {
    let s = app.settings();
    let lang = oneasr_core::i18n::ui_lang();
    let asr = s.selected_asr_id();
    let align = s.selected_aligner_id();
    let asr_ready = app.model_ready(asr);
    let align_ready = app.model_ready(align);
    let native_timing = s.uses_native_timestamps();
    let needs_aligner = s.needs_external_aligner(None);

    let (timing_dot, timing_value, timing_status) = if native_timing {
        (
            if asr_ready { ink.success } else { ink.warn },
            format!("{} · {}", asr.label(lang), t(L::MODELS_BADGE_NATIVE_TIMING)),
            Some(
                if asr_ready {
                    t(L::ENGINE_READY)
                } else {
                    t(L::ENGINE_NO_MODEL)
                }
                .to_owned(),
            ),
        )
    } else if needs_aligner {
        (
            if align_ready { ink.success } else { ink.warn },
            align.label(lang).to_owned(),
            Some(
                if align_ready {
                    t(L::ENGINE_READY)
                } else {
                    t(L::ENGINE_NO_MODEL)
                }
                .to_owned(),
            ),
        )
    } else {
        (ink.faint, t(L::ENGINE_SKIPPED).to_owned(), None)
    };

    div()
        .id("models-stack")
        .test_support()
        .w_full()
        .h(px(34.0))
        .flex()
        .items_center()
        .gap(px(space::S3))
        .px(px(space::S4))
        .rounded(px(radius::CONTROL))
        .border_1()
        .border_color(ink.border)
        .bg(ink.surface)
        .when(!compact, |this| {
            this.child(stack_segment(
                "vad",
                ink.success,
                t(L::MODELS_SUMMARY_VAD),
                t(L::MODELS_VAD_BUILTIN).to_owned(),
                None,
                ink,
            ))
            .child(stack_divider(ink))
        })
        .child(stack_segment(
            "asr",
            if asr_ready { ink.success } else { ink.warn },
            t(L::MODELS_SUMMARY_ASR),
            asr.label(lang).to_owned(),
            Some(
                if asr_ready {
                    t(L::ENGINE_READY)
                } else {
                    t(L::ENGINE_NO_MODEL)
                }
                .to_owned(),
            ),
            ink,
        ))
        .child(stack_divider(ink))
        .child(stack_segment(
            "timing",
            timing_dot,
            t(L::MODELS_SUMMARY_ALIGN),
            timing_value,
            timing_status,
            ink,
        ))
}

fn stack_segment(
    key: &'static str,
    dot: Hsla,
    role: &'static str,
    value: String,
    status: Option<String>,
    ink: &Ink,
) -> impl IntoElement {
    div()
        .id(ElementId::Name(format!("models-stack-{key}").into()))
        .test_support()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .child(div().flex_shrink_0().size(px(6.0)).rounded_full().bg(dot))
        .child(
            div()
                .flex_shrink_0()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(role),
        )
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(fs::BODY))
                .text_color(ink.fg)
                .child(value),
        )
        .children(status.map(|text| {
            div()
                .flex_shrink_0()
                .text_size(px(fs::META))
                .text_color(dot)
                .child(text)
        }))
}

fn stack_divider(ink: &Ink) -> Div {
    div().flex_shrink_0().w(px(1.0)).h(px(16.0)).bg(ink.border)
}

fn group_header(title: &'static str, hint: &'static str, ink: &Ink) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_baseline()
        .gap(px(space::S2))
        .pt(px(space::S3))
        .pb(px(space::S2))
        .child(
            div()
                .text_size(px(fs::CARD_TITLE))
                .font_weight(FontWeight(600.0))
                .text_color(ink.fg)
                .child(title),
        )
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .child(hint),
        )
}

fn asr_group(
    app: &OneAsrApp,
    width: layout::Width,
    ink: &Ink,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let grid = if width.is_wide() {
        let mut row = div().w_full().flex().gap(px(space::S3));
        for base in ModelId::ASR_CHOICES {
            row = row.child(asr_family_card(app, base, ink, window, cx));
        }
        row
    } else {
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(space::S3))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_stretch()
                    .gap(px(space::S3))
                    .children(ModelId::ASR_CHOICES[..2].iter().map(|base| {
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .child(asr_family_card(app, *base, ink, window, cx))
                    })),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_stretch()
                    .gap(px(space::S3))
                    .children(ModelId::ASR_CHOICES[2..].iter().map(|base| {
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .child(asr_family_card(app, *base, ink, window, cx))
                    })),
            )
    };
    div()
        .flex()
        .flex_col()
        .child(group_header(
            t(L::MODELS_GROUP_ASR),
            t(L::MODELS_GROUP_ASR_HINT),
            ink,
        ))
        .child(grid)
}

fn align_group(app: &OneAsrApp, ink: &Ink, cx: &mut Context<OneAsrApp>) -> Div {
    let hint = if app.settings().uses_native_timestamps() {
        t(L::MODELS_GROUP_ALIGN_HINT_NATIVE)
    } else {
        t(L::MODELS_GROUP_ALIGN_HINT)
    };
    let order = [ModelId::QwenAlignUltra, ModelId::OmniAsrCtc300M];
    let mut grid = div().w_full().flex().flex_wrap().gap(px(space::S3));
    for id in order {
        grid = grid.child(align_card(app, id, ink, cx));
    }
    div()
        .flex()
        .flex_col()
        .child(group_header(t(L::MODELS_GROUP_ALIGN), hint, ink))
        .child(grid)
}

fn hotword_group(app: &OneAsrApp, ink: &Ink, cx: &mut Context<OneAsrApp>) -> Div {
    div()
        .flex()
        .flex_col()
        .child(group_header(
            t(L::MODELS_GROUP_HOTWORD),
            t(L::MODELS_GROUP_HOTWORD_HINT),
            ink,
        ))
        .child(hotword_strip_card(app, ModelId::SenseVoiceSmall, ink, cx))
}

fn asr_family_card(
    app: &OneAsrApp,
    base: ModelId,
    ink: &Ink,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let lang = oneasr_core::i18n::ui_lang();
    let effective = app.model_card_variant(base);
    let active_asr = app.settings().selected_asr_id();
    let family_active = active_asr.asr_base() == base;
    let variant_active = active_asr == effective;
    let dir = app.model_home_dir(effective);
    let percent = app.download_percent(effective.as_str());
    let status = oneasr_core::asr::model_dir_status(effective, &dir);
    let (state_text, state_fg) = status_display(percent, status, ink);

    let facts: &[&'static str] = match base {
        ModelId::Qwen3Asr06B => &[
            t(L::MODELS_BADGE_30_LANGS),
            t(L::MODELS_BADGE_HOTWORD),
            t(L::MODELS_BADGE_LIGHT),
        ],
        ModelId::Qwen3Asr17B => &[
            t(L::MODELS_BADGE_30_LANGS),
            t(L::MODELS_BADGE_HOTWORD),
            t(L::MODELS_BADGE_ACCURATE),
        ],
        ModelId::FluidSpeechPro => &[
            t(L::MODELS_BADGE_25_LANGS),
            t(L::MODELS_BADGE_NATIVE_TIMING),
        ],
        ModelId::SenseVoiceSmall => &[t(L::MODELS_BADGE_5_LANGS), t(L::MODELS_BADGE_LIGHT)],
        _ => &[],
    };
    let quant_key = effective.is_quantized().then(|| base.as_str().to_owned());
    let facts = fact_line(facts, quant_key, ink);

    let size_text = crate::i18n::format_size(oneasr_core::model::model_total_bytes(effective));
    let can_activate = !variant_active;
    let missing = status == ModelDirStatus::Absent && percent.is_none();
    let is_fluid = base == ModelId::FluidSpeechPro;
    let card_menu = model_card_menu_spec(
        app,
        effective,
        status,
        percent.is_some(),
        variant_active,
        true,
        cx,
    );
    let context_menu = card_menu.clone();
    div()
        .id(ElementId::Name(
            format!("models-card-{}", base.as_str()).into(),
        ))
        .test_support()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .justify_between()
        .gap(px(space::S3))
        .p(px(space::S4))
        .rounded(px(radius::CARD))
        .border_1()
        .border_color(if family_active {
            ink.accent
        } else if missing {
            ink.control
        } else {
            ink.border
        })
        .when(missing, |this| this.border_dashed())
        .bg(if family_active {
            ink.accent_soft
        } else if missing {
            ink.raised
        } else {
            ink.surface
        })
        .hover(|style| {
            style.bg(if family_active {
                ink.accent_soft
            } else {
                ink.hover
            })
        })
        .role(Role::Button)
        .aria_label(crate::i18n::models_card_action(
            lang,
            effective.label(lang),
            variant_active,
        ))
        .aria_selected(variant_active)
        .when(can_activate, |this| {
            this.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.set_default_model(effective, cx);
            }))
        })
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(space::S2))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(space::S2))
                        .child(title_with_info(
                            base.label(lang),
                            effective,
                            variant_active,
                            ink,
                        ))
                        .child(status_pill(state_text, state_fg)),
                )
                .child(facts)
                .when(base.has_quantized(), |this| {
                    this.child(variant_segmented(
                        app,
                        base,
                        effective.is_quantized(),
                        window,
                        cx,
                    ))
                })
                .when(is_fluid, |this| {
                    this.child(fluid_options_panel(app, ink, cx))
                })
                .when_some(percent, |this, pct| {
                    this.child(
                        Progress::new(ElementId::Name(
                            format!("models-prog-{}", effective.as_str()).into(),
                        ))
                        .value(crate::ui::progress_percent(pct))
                        .w_full(),
                    )
                }),
        )
        .child(
            div()
                .id(ElementId::Name(
                    format!("models-footer-{}", base.as_str()).into(),
                ))
                .test_support()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(space::S2))
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .font_features(crate::design::tabular())
                        .child(size_text),
                )
                .child(card_icon_actions(
                    effective,
                    status,
                    percent.is_some(),
                    &card_menu,
                    cx,
                )),
        )
        .context_menu(move |menu, window, cx| {
            model_card_menu_items(&context_menu, menu, window, cx)
        })
        .into_any_element()
}

fn variant_segmented(
    app: &OneAsrApp,
    base: ModelId,
    selected_int8: bool,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ready = [
        app.model_ready(base),
        app.model_ready(base.with_quant(true)),
    ];
    let labels: [&'static str; 2] = [t(L::MODELS_VARIANT_STANDARD), t(L::MODELS_BADGE_QUANT)];
    div()
        .mt(px(space::S2))
        .child(crate::ui::segmented::segmented_full(
            &format!("models-var-{}", base.as_str()),
            &labels,
            &ready,
            usize::from(selected_int8),
            window,
            cx,
            move |this, ix, cx| {
                cx.stop_propagation();
                this.set_model_card_quant(base, ix == 1, cx);
            },
        ))
        .into_any_element()
}

fn fluid_options_panel(
    app: &OneAsrApp,
    ink: &Ink,
    cx: &mut Context<OneAsrApp>,
) -> impl IntoElement {
    let s = app.settings();
    div()
        .id("models-fluid-options")
        .test_support()
        .mt(px(space::S2))
        .h(px(size::CONTROL_FIELD))
        .px(px(space::S2))
        .rounded(px(radius::CONTROL))
        .border_1()
        .border_color(ink.border)
        .bg(ink.raised)
        .flex()
        .items_center()
        .gap(px(space::S2))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(space::S2))
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.fg)
                        .whitespace_nowrap()
                        .child(t(L::MODELS_FLUID_NATIVE_TS)),
                )
                .child(
                    Switch::new("models-fluid-native-ts")
                        .small()
                        .checked(s.fluid_native_timestamps)
                        .accessibility_label(t(L::MODELS_FLUID_NATIVE_TS))
                        .on_change(cx.listener(|this, on: &bool, _, cx| {
                            this.set_fluid_native_timestamps(*on, cx);
                        })),
                ),
        )
        .child(div().w(px(1.0)).h(px(14.0)).bg(ink.border))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(space::S2))
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.fg)
                        .whitespace_nowrap()
                        .child(t(L::MODELS_FLUID_CLEAN)),
                )
                .child(
                    Switch::new("models-fluid-clean")
                        .small()
                        .checked(s.fluid_clean_mode)
                        .accessibility_label(t(L::MODELS_FLUID_CLEAN))
                        .on_change(cx.listener(|this, on: &bool, _, cx| {
                            this.set_fluid_clean_mode(*on, cx);
                        })),
                ),
        )
}

fn align_card(app: &OneAsrApp, id: ModelId, ink: &Ink, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let lang = oneasr_core::i18n::ui_lang();
    let active = app.settings().selected_aligner_id() == id;
    let dir = app.model_home_dir(id);
    let percent = app.download_percent(id.as_str());
    let status = oneasr_core::asr::model_dir_status(id, &dir);
    let (state_text, state_fg) = status_display(percent, status, ink);

    let facts: &[&'static str] = match id {
        ModelId::QwenAlignUltra => &[t(L::MODELS_BADGE_11_LANGS), t(L::MODELS_BADGE_ACCURATE)],
        ModelId::OmniAsrCtc300M => &[
            t(L::MODELS_BADGE_1600_LANGS),
            t(L::MODELS_BADGE_SCRIPT_ALIGN),
            t(L::MODELS_BADGE_WHOLE_SCRIPT),
        ],
        _ => &[],
    };
    let facts = fact_line(facts, None, ink);

    let size_text = crate::i18n::format_size(oneasr_core::model::model_total_bytes(id));
    let can_activate = !active;
    let missing = status == ModelDirStatus::Absent && percent.is_none();
    let card_menu = model_card_menu_spec(app, id, status, percent.is_some(), active, true, cx);
    let context_menu = card_menu.clone();
    div()
        .id(ElementId::Name(
            format!("models-card-{}", id.as_str()).into(),
        ))
        .test_support()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .justify_between()
        .gap(px(space::S3))
        .p(px(space::S4))
        .rounded(px(radius::CARD))
        .border_1()
        .border_color(if active {
            ink.accent
        } else if missing {
            ink.control
        } else {
            ink.border
        })
        .when(missing, |this| this.border_dashed())
        .bg(if active {
            ink.accent_soft
        } else if missing {
            ink.raised
        } else {
            ink.surface
        })
        .hover(|style| style.bg(if active { ink.accent_soft } else { ink.hover }))
        .role(Role::Button)
        .aria_label(crate::i18n::models_card_action(
            lang,
            id.label(lang),
            active,
        ))
        .aria_selected(active)
        .when(can_activate, |this| {
            this.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.set_default_model(id, cx);
            }))
        })
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(space::S2))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(space::S2))
                        .child(title_with_info(id.label(lang), id, active, ink))
                        .child(status_pill(state_text, state_fg)),
                )
                .child(facts)
                .when_some(percent, |this, pct| {
                    this.child(
                        Progress::new(ElementId::Name(
                            format!("models-prog-{}", id.as_str()).into(),
                        ))
                        .value(crate::ui::progress_percent(pct))
                        .w_full(),
                    )
                }),
        )
        .child(
            div()
                .id(ElementId::Name(
                    format!("models-footer-{}", id.as_str()).into(),
                ))
                .test_support()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(space::S2))
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .font_features(crate::design::tabular())
                        .child(size_text),
                )
                .child(card_icon_actions(
                    id,
                    status,
                    percent.is_some(),
                    &card_menu,
                    cx,
                )),
        )
        .context_menu(move |menu, window, cx| {
            model_card_menu_items(&context_menu, menu, window, cx)
        })
        .into_any_element()
}

fn hotword_strip_card(
    app: &OneAsrApp,
    id: ModelId,
    ink: &Ink,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let lang = oneasr_core::i18n::ui_lang();
    let dir = app.model_home_dir(id);
    let percent = app.download_percent(id.as_str());
    let status = oneasr_core::asr::model_dir_status(id, &dir);
    let (state_text, state_fg) = status_display(percent, status, ink);
    let size_text = crate::i18n::format_size(oneasr_core::model::model_total_bytes(id));
    let card_menu = model_card_menu_spec(app, id, status, percent.is_some(), false, false, cx);
    let context_menu = card_menu.clone();

    div()
        .id(ElementId::Name(
            format!("models-hotword-card-{}", id.as_str()).into(),
        ))
        .test_support()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(space::S2))
        .px(px(space::S4))
        .py(px(space::S3))
        .rounded(px(radius::CARD))
        .border_1()
        .border_color(ink.border)
        .bg(ink.surface)
        .hover(|style| style.bg(ink.hover))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(space::S3))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::S2))
                        .child(title_with_info_key(
                            id.label(lang),
                            id,
                            false,
                            ink,
                            format!("models-hotword-info-{}", id.as_str()),
                        ))
                        .child(fact_line(
                            &[t(L::MODELS_BADGE_ZH), t(L::MODELS_BADGE_HOTWORD_USE)],
                            None,
                            ink,
                        )),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::S3))
                        .child(status_pill(state_text, state_fg))
                        .child(
                            div()
                                .text_size(px(fs::META))
                                .text_color(ink.muted)
                                .font_features(crate::design::tabular())
                                .child(size_text),
                        )
                        .child(card_icon_actions(
                            id,
                            status,
                            percent.is_some(),
                            &card_menu,
                            cx,
                        )),
                ),
        )
        .when_some(percent, |this, pct| {
            this.child(
                Progress::new(ElementId::Name(
                    format!("models-prog-{}", id.as_str()).into(),
                ))
                .value(crate::ui::progress_percent(pct))
                .w_full(),
            )
        })
        .context_menu(move |menu, window, cx| {
            model_card_menu_items(&context_menu, menu, window, cx)
        })
        .into_any_element()
}

fn title_with_info(name: &'static str, id: ModelId, active: bool, ink: &Ink) -> HoverCard {
    title_with_info_key(
        name,
        id,
        active,
        ink,
        format!("models-info-{}", id.as_str()),
    )
}

fn title_with_info_key(
    name: &'static str,
    id: ModelId,
    active: bool,
    ink: &Ink,
    key: String,
) -> HoverCard {
    let info_ink = *ink;
    HoverCard::new(ElementId::Name(key.into()))
        .open_delay(crate::design::motion::DELAY_HOVER_OPEN)
        .close_delay(crate::design::motion::DELAY_HOVER_CLOSE)
        .anchor(Anchor::TopLeft)
        .trigger(
            div()
                .text_size(px(fs::BODY))
                .font_weight(FontWeight(600.0))
                .text_color(ink.fg)
                .child(name),
        )
        .content(move |_, _, _| info_card(id, active, &info_ink))
}

fn status_display(percent: Option<u32>, status: ModelDirStatus, ink: &Ink) -> (String, Hsla) {
    match percent {
        Some(pct) => (crate::i18n::models_downloading(pct), ink.accent),
        None => match status {
            ModelDirStatus::Ready => (t(L::MODELS_STATE_READY).to_owned(), ink.success),
            ModelDirStatus::Incomplete => (t(L::MODELS_STATE_INCOMPLETE).to_owned(), ink.warn),
            ModelDirStatus::Absent => (t(L::MODELS_STATE_ABSENT).to_owned(), ink.muted),
        },
    }
}

fn status_pill(text: String, fg: Hsla) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(5.0))
        .flex_shrink_0()
        .child(div().size(px(6.0)).rounded_full().bg(fg))
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(fg)
                .font_features(crate::design::tabular())
                .child(text),
        )
}

struct ModelCardMenuSpec {
    can_default: bool,
    active: bool,
    downloadable: bool,
    downloading: bool,
    can_reset: bool,
    set_default: crate::ui::MenuHandler,
    download: crate::ui::MenuHandler,
    cancel: crate::ui::MenuHandler,
    open: crate::ui::MenuHandler,
    pick: crate::ui::MenuHandler,
    reset: crate::ui::MenuHandler,
}

fn model_card_menu_spec(
    app: &OneAsrApp,
    id: ModelId,
    status: ModelDirStatus,
    downloading: bool,
    active: bool,
    can_default: bool,
    cx: &mut Context<OneAsrApp>,
) -> Rc<ModelCardMenuSpec> {
    let set_default = Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
        this.set_default_model(id, cx);
    }));
    let download = Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
        this.download_model_id(id, cx);
    }));
    let cancel = Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
        this.cancel_download_id(id, cx);
    }));
    let open = Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
        this.open_model_dir(id, cx);
    }));
    let pick = Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
        this.pick_model_dir(id, cx);
    }));
    let reset = Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
        this.reset_model_dir(id, cx);
    }));
    Rc::new(ModelCardMenuSpec {
        can_default,
        active,
        downloadable: !downloading && status != ModelDirStatus::Ready,
        downloading,
        can_reset: app.settings().model_dir_is_custom(id),
        set_default,
        download,
        cancel,
        open,
        pick,
        reset,
    })
}

fn model_card_menu_items(
    spec: &Rc<ModelCardMenuSpec>,
    menu: PopupMenu,
    _window: &mut Window,
    _cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let mut menu = menu;
    if spec.can_default {
        let set_default = spec.set_default.clone();
        menu = menu.item(
            PopupMenuItem::new(t(L::MODELS_ACT_SET_DEFAULT))
                .icon(IconName::Check)
                .checked(spec.active)
                .disabled(spec.active)
                .on_click(move |e, w, cx| (*set_default)(e, w, cx)),
        );
    }
    if spec.downloading {
        let cancel = spec.cancel.clone();
        menu = menu.item(
            PopupMenuItem::new(t(L::S_MODEL_CANCEL))
                .icon(IconName::X)
                .on_click(move |e, w, cx| (*cancel)(e, w, cx)),
        );
    } else if spec.downloadable {
        let download = spec.download.clone();
        menu = menu.item(
            PopupMenuItem::new(t(L::MODELS_ACT_DOWNLOAD))
                .icon(IconName::Download)
                .on_click(move |e, w, cx| (*download)(e, w, cx)),
        );
    }
    let open = spec.open.clone();
    let pick = spec.pick.clone();
    menu = menu
        .item(
            PopupMenuItem::new(t(L::MODELS_ACT_OPEN_DIR))
                .icon(IconName::FolderOpen)
                .on_click(move |e, w, cx| (*open)(e, w, cx)),
        )
        .item(
            PopupMenuItem::new(t(L::MODELS_ACT_PICK_DIR))
                .icon(IconName::FolderInput)
                .on_click(move |e, w, cx| (*pick)(e, w, cx)),
        );
    if spec.can_reset {
        let reset = spec.reset.clone();
        menu = menu.item(PopupMenuItem::separator()).item(
            PopupMenuItem::new(t(L::MODELS_ACT_RESET_DIR))
                .icon(IconName::RotateCcw)
                .on_click(move |e, w, cx| (*reset)(e, w, cx)),
        );
    }
    menu
}

fn card_icon_actions(
    id: ModelId,
    status: ModelDirStatus,
    downloading: bool,
    spec: &Rc<ModelCardMenuSpec>,
    cx: &mut Context<OneAsrApp>,
) -> Stateful<Div> {
    let mut actions = div()
        .id(ElementId::Name(
            format!("models-actions-{}", id.as_str()).into(),
        ))
        .flex()
        .items_center()
        .gap(px(space::S1))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(|_, _, cx| cx.stop_propagation());

    if downloading {
        actions = actions.child(
            btn::ghost(format!("models-cancel-{}", id.as_str()))
                .small()
                .icon(IconName::X)
                .accessibility_label(t(L::MODELS_ACT_CANCEL))
                .tooltip(t(L::MODELS_ACT_CANCEL))
                .on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.cancel_download_id(id, cx)),
                ),
        );
    } else if status != ModelDirStatus::Ready {
        let size = crate::i18n::format_size(oneasr_core::model::model_total_bytes(id));
        actions = actions.child(
            btn::secondary(format!("models-download-{}", id.as_str()))
                .small()
                .icon(IconName::Download)
                .label(t(L::MODELS_DOWNLOAD))
                .accessibility_label(t(L::MODELS_ACT_DOWNLOAD))
                .tooltip(crate::i18n::models_download_tip(&size))
                .on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.download_model_id(id, cx)),
                ),
        );
    }

    let label = t(L::MODELS_ACT_MORE);
    let menu_spec = spec.clone();
    actions.child(
        btn::ghost(format!("models-more-{}", id.as_str()))
            .small()
            .icon(IconName::Ellipsis)
            .accessibility_label(label)
            .tooltip(label)
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, window, cx| {
                model_card_menu_items(&menu_spec, menu, window, cx)
            }),
    )
}

fn info_card(id: ModelId, active: bool, ink: &Ink) -> Div {
    let card = base_card(id);
    let lang = oneasr_core::i18n::ui_lang();

    let timing = match id.kind() {
        ModelKind::Asr if id.has_native_timestamps() => t(L::MODELS_TIMING_NATIVE),
        ModelKind::Asr => t(L::MODELS_TIMING_FROM_ALIGNER),
        ModelKind::Hotword => t(L::MODELS_TIMING_NONE),
        ModelKind::Align if id.strips_punctuation() => t(L::MODELS_TIMING_PER_CHAR),
        ModelKind::Align => t(L::MODELS_TIMING_WHOLE),
    };

    let mut panel = div()
        .w(px(340.0))
        .flex()
        .flex_col()
        .gap(px(space::S2))
        .p(px(space::S3))
        .bg(ink.surface)
        .border_1()
        .border_color(ink.border)
        .rounded(px(radius::CARD))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .pb(px(space::S1))
                .child(
                    div()
                        .text_size(px(fs::BODY))
                        .font_weight(FontWeight(600.0))
                        .text_color(ink.fg)
                        .child(id.asr_base().label(lang)),
                )
                .when(id.is_quantized(), |this| {
                    this.child(
                        div()
                            .text_size(px(fs::META))
                            .text_color(ink.muted)
                            .child(t(L::MODELS_BADGE_QUANT)),
                    )
                })
                .when(active, |this| {
                    this.child(status_pill(t(L::MODELS_ACTIVE).to_owned(), ink.accent))
                }),
        )
        .child(info_line(t(L::MODELS_INFO_LANGS), t(card.langs), ink))
        .child(info_line(t(L::MODELS_INFO_FIT), t(card.summary), ink))
        .child(info_line(t(L::MODELS_INFO_FOR), t(card.fit), ink))
        .child(info_line(
            t(L::MODELS_INFO_USE),
            format!("{} · {}", t(card.usage), t(card.when)),
            ink,
        ))
        .child(info_line(
            t(L::MODELS_INFO_SIZE),
            crate::i18n::format_size(oneasr_core::model::model_total_bytes(id)),
            ink,
        ))
        .child(info_line(t(L::MODELS_INFO_TIMING), timing, ink));

    if id.kind() == ModelKind::Asr && !id.is_quantized() && id.has_quantized() {
        let smaller = id.with_quant(true);
        panel = panel.child(info_line(
            t(L::MODELS_INFO_QUANT),
            format!(
                "{} · {}",
                smaller.label(lang),
                crate::i18n::format_size(oneasr_core::model::model_total_bytes(smaller))
            ),
            ink,
        ));
    }

    panel
}

fn info_line(label: &'static str, value: impl IntoElement, ink: &Ink) -> Div {
    div()
        .flex()
        .items_start()
        .gap(px(space::S3))
        .child(
            div()
                .w(px(48.0))
                .flex_shrink_0()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(label),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(fs::META))
                .text_color(ink.fg)
                .child(value),
        )
}

fn fact_line(items: &[&'static str], quant_key: Option<String>, ink: &Ink) -> Div {
    let mut text = items.join(" · ");
    if quant_key.is_some() && !text.is_empty() {
        text.push_str(" · ");
    }
    let mut row = div()
        .flex()
        .flex_wrap()
        .items_center()
        .text_size(px(fs::META))
        .text_color(ink.muted);
    if !text.is_empty() {
        row = row.child(text);
    }
    if let Some(key) = quant_key {
        row = row.child(
            div()
                .id(ElementId::Name(format!("models-quant-badge-{key}").into()))
                .test_support()
                .child(t(L::MODELS_BADGE_QUANT)),
        );
    }
    row
}

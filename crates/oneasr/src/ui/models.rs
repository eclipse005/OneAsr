use gpui_kit::assets::IconName;
use gpui_kit::base::Scrollbar;
use gpui_kit::component::hover_card::HoverCard;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Icon, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use std::rc::Rc;

use crate::app::OneAsrApp;
use crate::design::tokens::{fs, radius, space};
use crate::design::{Ink, ink};
use crate::i18n::{L, t};
use crate::ui::btn;
use crate::ui::guide::base_card;
use oneasr_core::asr::ModelDirStatus;
use oneasr_core::{HotwordCapability, ModelId, ModelKind};

/// 内容区上限：宽屏下保持卡片呼吸感，不把动作栏拉到屏幕边缘。
const PAGE_MAX: f32 = 980.0;

/// 星标槽位：静态实心星与图标按钮同宽，默认项切换时按钮不跳位。
const DEFAULT_SLOT: f32 = 26.0;

pub fn context(_app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    div()
        .text_size(px(fs::META))
        .text_color(ink.muted)
        .child(t(L::MODELS_HINT))
        .into_any_element()
}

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

/// 模型屏只回答三件事：当前激活哪套组合、各家族有哪些版本已就绪、缺的怎么下。
pub fn render(app: &OneAsrApp, _window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);

    let body = div()
        .w_full()
        .max_w(px(PAGE_MAX))
        .flex()
        .flex_col()
        .gap(px(space::S5))
        .pt(px(space::S1))
        .pb(px(space::S4))
        .child(active_stack_bar(app, &ink))
        .child(asr_group(app, &ink, cx))
        .child(align_group(app, &ink, cx))
        .child(hotword_group(app, &ink, cx));

    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .child(
            div()
                .id("models-scroll")
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .flex_col()
                .track_scroll(&app.models_scroll)
                .overflow_y_scroll()
                .child(body),
        )
        .child(Scrollbar::vertical(&app.models_scroll))
        .into_any_element()
}

/// 顶部一行安静的激活组合摘要：一眼看清当前转写 / 时间轴 / 热词的真实组合。
fn active_stack_bar(app: &OneAsrApp, ink: &Ink) -> Div {
    let s = app.settings();
    let lang = oneasr_core::i18n::ui_lang();
    let asr = s.selected_asr_id();
    let align = s.selected_aligner_id();
    let asr_ready = app.model_ready(asr);
    let align_ready = app.model_ready(align);
    let sv_ready = app.model_ready(ModelId::SenseVoiceSmall);

    let (align_dot, align_text) = if s.uses_native_timestamps() {
        // 时间轴由 ASR 自己出：写「模型自带」等于没说，直接报真正产时间轴的模型。
        (
            if asr_ready { ink.success } else { ink.warn },
            asr.label(lang).to_owned(),
        )
    } else {
        (
            if align_ready { ink.success } else { ink.warn },
            align.label(lang).to_owned(),
        )
    };

    let (hw_dot, hw_text) = if asr.capabilities().hotwords != HotwordCapability::None {
        (
            if sv_ready { ink.success } else { ink.muted },
            ModelId::SenseVoiceSmall.label(lang).to_owned(),
        )
    } else {
        (ink.faint, t(L::MODELS_HOTWORD_UNUSED).to_owned())
    };

    div()
        .w_full()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(space::S5))
        .px(px(space::S4))
        .py(px(space::S2))
        .rounded(px(radius::CARD))
        .border_1()
        .border_color(ink.border)
        .bg(ink.raised)
        .child(summary_item(
            t(L::MODELS_SUMMARY_ASR),
            if asr_ready { ink.success } else { ink.warn },
            asr.label(lang).to_owned(),
            ink,
        ))
        .child(summary_item(
            t(L::MODELS_SUMMARY_ALIGN),
            align_dot,
            align_text,
            ink,
        ))
        .child(summary_item(
            t(L::MODELS_SUMMARY_HOTWORD),
            hw_dot,
            hw_text,
            ink,
        ))
}

fn summary_item(role: &'static str, dot: Hsla, value: String, ink: &Ink) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(role),
        )
        .child(div().size(px(6.0)).rounded_full().bg(dot))
        .child(
            div()
                .text_size(px(fs::META))
                .font_weight(FontWeight(500.0))
                .text_color(ink.fg)
                .child(value),
        )
}

fn group_header(title: &'static str, hint: &'static str, ink: &Ink) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_baseline()
        .gap(px(space::S2))
        .pb(px(space::S2))
        .child(
            div()
                .text_size(px(fs::BODY))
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

fn asr_group(app: &OneAsrApp, ink: &Ink, cx: &mut Context<OneAsrApp>) -> Div {
    let mut grid = div().w_full().flex().flex_wrap().gap(px(space::S3));
    for base in ModelId::ASR_CHOICES {
        grid = grid.child(asr_family_card(app, base, ink, cx));
    }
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
    // 推荐在前：ForcedAligner Ultra 与 omniASR-CTC 300M 并列。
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
    cx: &mut Context<OneAsrApp>,
) -> Stateful<Div> {
    let lang = oneasr_core::i18n::ui_lang();
    let effective = app.model_card_variant(base);
    let active_asr = app.settings().selected_asr_id();
    let family_active = active_asr.asr_base() == base;
    let variant_active = active_asr == effective;
    let dir = app.model_home_dir(effective);
    let percent = app.download_percent(effective.as_str());
    let status = oneasr_core::asr::model_dir_status(effective, &dir);
    let (state_text, state_fg) = status_display(percent, status, ink);

    let mut badges = div().flex().flex_wrap().items_center().gap(px(space::S1));
    match base {
        ModelId::Qwen3Asr06B => {
            badges = badges
                .child(fact_badge(t(L::MODELS_BADGE_30_LANGS), ink))
                .child(fact_badge(t(L::MODELS_BADGE_HOTWORD), ink))
                .child(fact_badge(t(L::MODELS_BADGE_LIGHT), ink));
        }
        ModelId::Qwen3Asr17B => {
            badges = badges
                .child(fact_badge(t(L::MODELS_BADGE_30_LANGS), ink))
                .child(fact_badge(t(L::MODELS_BADGE_HOTWORD), ink))
                .child(fact_badge(t(L::MODELS_BADGE_ACCURATE), ink));
        }
        ModelId::FluidSpeechPro => {
            badges = badges
                .child(fact_badge(t(L::MODELS_BADGE_25_LANGS), ink))
                .child(fact_badge(t(L::MODELS_BADGE_NATIVE_TIMING), ink));
        }
        _ => {}
    }
    if effective.is_quantized() {
        badges = badges.child(
            fact_badge(t(L::MODELS_BADGE_QUANT), ink)
                .id(ElementId::Name(
                    format!("models-quant-badge-{}", base.as_str()).into(),
                ))
                .test_support(),
        );
    }

    let size_text = crate::i18n::format_size(oneasr_core::model::model_total_bytes(effective));
    let mut card = div()
        .id(ElementId::Name(
            format!("models-card-{}", base.as_str()).into(),
        ))
        .flex_1()
        .min_w(px(250.0))
        .flex()
        .flex_col()
        .justify_between()
        .gap(px(space::S3))
        .p(px(space::S4))
        .rounded(px(radius::CARD))
        .border_1()
        .border_color(if family_active {
            ink.accent
        } else {
            ink.border
        })
        .bg(if family_active {
            ink.accent_soft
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
                .child(badges)
                .when(base.has_quantized(), |this| {
                    this.child(variant_segmented(
                        app,
                        base,
                        effective.is_quantized(),
                        ink,
                        cx,
                    ))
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
                    app,
                    effective,
                    variant_active,
                    status,
                    percent.is_some(),
                    ink,
                    cx,
                )),
        );

    // Fluid 专属的两个开关：只在 Fluid 被设为当前默认转写模型时就地展开，
    // 其它模型保持安静，避免未启用模型的设置常驻占视线。
    if base == ModelId::FluidSpeechPro && active_asr == ModelId::FluidSpeechPro {
        card = card.child(fluid_options_panel(app, ink, cx));
    }

    card
}

fn variant_segmented(
    app: &OneAsrApp,
    base: ModelId,
    selected_int8: bool,
    ink: &Ink,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let fp16_ready = app.model_ready(base);
    let int8_id = base.with_quant(true);
    let int8_ready = app.model_ready(int8_id);

    div()
        .mt(px(space::S2))
        .flex()
        .items_center()
        .gap(px(2.0))
        .p(px(2.0))
        .rounded(px(radius::CONTROL))
        .border_1()
        .border_color(ink.border)
        .bg(ink.raised)
        .child(variant_option(
            base,
            false,
            t(L::MODELS_VARIANT_STANDARD),
            !selected_int8,
            fp16_ready,
            ink,
            cx,
        ))
        .child(variant_option(
            base,
            true,
            t(L::MODELS_BADGE_QUANT),
            selected_int8,
            int8_ready,
            ink,
            cx,
        ))
}

fn variant_option(
    base: ModelId,
    is_int8: bool,
    label: &'static str,
    selected: bool,
    ready: bool,
    ink: &Ink,
    cx: &mut Context<OneAsrApp>,
) -> Stateful<Div> {
    let suffix = if is_int8 { "int8" } else { "fp16" };
    div()
        .id(ElementId::Name(
            format!("models-var-{}-{suffix}", base.as_str()).into(),
        ))
        .flex_1()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(space::S1))
        .py(px(3.0))
        .px(px(space::S2))
        .rounded(px(radius::CONTROL - 2.0))
        .bg(if selected {
            ink.surface
        } else {
            gpui_kit::transparent_black()
        })
        .text_size(px(fs::META))
        .font_weight(FontWeight(if selected { 600.0 } else { 400.0 }))
        .text_color(if selected { ink.fg } else { ink.muted })
        .cursor_pointer()
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.set_model_card_quant(base, is_int8, cx);
        }))
        .when(ready, |this| {
            this.child(div().size(px(5.0)).rounded_full().bg(ink.success))
        })
        .child(label)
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
        .flex()
        .flex_col()
        .gap(px(space::S2))
        .pt(px(space::S3))
        .border_t_1()
        .border_color(ink.border)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(space::S2))
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.fg)
                        .child(t(L::MODELS_FLUID_NATIVE_TS)),
                )
                .child(
                    Switch::new("models-fluid-native-ts")
                        .checked(s.fluid_native_timestamps)
                        .accessibility_label(t(L::MODELS_FLUID_NATIVE_TS))
                        .on_change(cx.listener(|this, on: &bool, _, cx| {
                            this.set_fluid_native_timestamps(*on, cx);
                        })),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(space::S2))
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.fg)
                        .child(t(L::MODELS_FLUID_CLEAN)),
                )
                .child(
                    Switch::new("models-fluid-clean")
                        .checked(s.fluid_clean_mode)
                        .accessibility_label(t(L::MODELS_FLUID_CLEAN))
                        .on_change(cx.listener(|this, on: &bool, _, cx| {
                            this.set_fluid_clean_mode(*on, cx);
                        })),
                ),
        )
}

fn align_card(
    app: &OneAsrApp,
    id: ModelId,
    ink: &Ink,
    cx: &mut Context<OneAsrApp>,
) -> Stateful<Div> {
    let lang = oneasr_core::i18n::ui_lang();
    let active = app.settings().selected_aligner_id() == id;
    let dir = app.model_home_dir(id);
    let percent = app.download_percent(id.as_str());
    let status = oneasr_core::asr::model_dir_status(id, &dir);
    let (state_text, state_fg) = status_display(percent, status, ink);

    let mut badges = div().flex().flex_wrap().items_center().gap(px(space::S1));
    match id {
        ModelId::QwenAlignUltra => {
            badges = badges
                .child(fact_badge(t(L::MODELS_BADGE_11_LANGS), ink))
                .child(fact_badge(t(L::MODELS_BADGE_ACCURATE), ink));
        }
        ModelId::OmniAsrCtc300M => {
            badges = badges
                .child(fact_badge(t(L::MODELS_BADGE_1600_LANGS), ink))
                .child(fact_badge(t(L::MODELS_BADGE_SCRIPT_ALIGN), ink))
                .child(fact_badge(t(L::MODELS_BADGE_WHOLE_SCRIPT), ink));
        }
        _ => {}
    }

    let size_text = crate::i18n::format_size(oneasr_core::model::model_total_bytes(id));
    div()
        .id(ElementId::Name(
            format!("models-card-{}", id.as_str()).into(),
        ))
        .flex_1()
        .min_w(px(280.0))
        .flex()
        .flex_col()
        .justify_between()
        .gap(px(space::S3))
        .p(px(space::S4))
        .rounded(px(radius::CARD))
        .border_1()
        .border_color(if active { ink.accent } else { ink.border })
        .bg(if active { ink.accent_soft } else { ink.surface })
        .hover(|style| style.bg(if active { ink.accent_soft } else { ink.hover }))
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
                .child(badges)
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
                    app,
                    id,
                    active,
                    status,
                    percent.is_some(),
                    ink,
                    cx,
                )),
        )
}

fn hotword_strip_card(
    app: &OneAsrApp,
    id: ModelId,
    ink: &Ink,
    cx: &mut Context<OneAsrApp>,
) -> Stateful<Div> {
    let lang = oneasr_core::i18n::ui_lang();
    let dir = app.model_home_dir(id);
    let percent = app.download_percent(id.as_str());
    let status = oneasr_core::asr::model_dir_status(id, &dir);
    let (state_text, state_fg) = status_display(percent, status, ink);
    let size_text = crate::i18n::format_size(oneasr_core::model::model_total_bytes(id));

    div()
        .id(ElementId::Name(
            format!("models-card-{}", id.as_str()).into(),
        ))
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
                        .child(title_with_info(id.label(lang), id, false, ink))
                        .child(fact_badge(t(L::MODELS_BADGE_ZH_ONLY), ink)),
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
                            app,
                            id,
                            false,
                            status,
                            percent.is_some(),
                            ink,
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
}

fn title_with_info(name: &'static str, id: ModelId, active: bool, ink: &Ink) -> HoverCard {
    let info_ink = *ink;
    HoverCard::new(ElementId::Name(
        format!("models-info-{}", id.as_str()).into(),
    ))
    .open_delay(crate::design::motion::DUR_POPOVER)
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

/// 卡片动作栏：一律使用图标按钮 + tooltip，保持克制精致。
fn card_icon_actions(
    app: &OneAsrApp,
    id: ModelId,
    active: bool,
    status: ModelDirStatus,
    downloading: bool,
    ink: &Ink,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let mut actions = div().flex().items_center().gap(px(space::S1));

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
            btn::ghost(format!("models-download-{}", id.as_str()))
                .small()
                .icon(IconName::Download)
                .accessibility_label(t(L::MODELS_ACT_DOWNLOAD))
                .tooltip(crate::i18n::models_download_tip(&size))
                .on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.download_model_id(id, cx)),
                ),
        );
    }

    if status == ModelDirStatus::Ready && id.kind() != ModelKind::Hotword {
        actions = actions.child(if active {
            div()
                .id(ElementId::Name(
                    format!("models-current-{}", id.as_str()).into(),
                ))
                .w(px(DEFAULT_SLOT))
                .flex()
                .items_center()
                .justify_center()
                .role(Role::Image)
                .aria_label(t(L::MODELS_DEFAULT_CURRENT))
                .child(Icon::new(IconName::StarFill).text_color(ink.accent))
                .into_any_element()
        } else {
            btn::ghost(ElementId::Name(
                format!("models-default-{}", id.as_str()).into(),
            ))
            .small()
            .icon(Icon::new(IconName::Star))
            .accessibility_label(t(L::MODELS_ACT_SET_DEFAULT))
            .tooltip(t(L::MODELS_ACT_SET_DEFAULT))
            .on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| this.set_default_model(id, cx)),
            )
            .into_any_element()
        });
    }

    actions = actions.child(
        btn::ghost(format!("models-open-{}", id.as_str()))
            .small()
            .icon(IconName::FolderOpen)
            .accessibility_label(t(L::MODELS_ACT_OPEN_DIR))
            .tooltip(t(L::MODELS_ACT_OPEN_DIR))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open_model_dir(id, cx))),
    );

    type MenuHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
    let custom_dir = app.settings().model_dir_is_custom(id);
    let pick: MenuHandler =
        Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| this.pick_model_dir(id, cx)));
    let reset: MenuHandler =
        Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| this.reset_model_dir(id, cx)));
    actions.child(
        btn::ghost(ElementId::Name(
            format!("models-more-{}", id.as_str()).into(),
        ))
        .small()
        .icon(IconName::Ellipsis)
        .accessibility_label(t(L::MODELS_ACT_MORE))
        .tooltip(t(L::MODELS_ACT_MORE))
        .dropdown_menu(move |menu, _, _| {
            let pick = pick.clone();
            let reset = reset.clone();
            let mut menu = menu.item(
                PopupMenuItem::new(t(L::MODELS_MENU_PICK_DIR))
                    .on_click(move |e, w, cx| pick(e, w, cx)),
            );
            if custom_dir {
                menu = menu.item(
                    PopupMenuItem::new(t(L::MODELS_MENU_RESET))
                        .on_click(move |e, w, cx| reset(e, w, cx)),
                );
            }
            menu
        }),
    )
}

/// 悬停信息面板：只放真实事实（语言 / 特点 / 适合 / 用途 / 体积 / 时间戳 / 量化）。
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
                    this.child(fact_badge(t(L::MODELS_BADGE_QUANT), ink))
                })
                .when(active, |this| {
                    this.child(active_badge(t(L::MODELS_ACTIVE), ink))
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

fn active_badge(label: &'static str, ink: &Ink) -> Div {
    div()
        .px(px(6.0))
        .py(px(1.0))
        .rounded(px(radius::PILL))
        .bg(ink.accent)
        .text_size(px(10.5))
        .font_weight(FontWeight(600.0))
        .text_color(ink.surface)
        .child(label)
}

fn fact_badge(label: &'static str, ink: &Ink) -> Div {
    div()
        .px(px(6.0))
        .py(px(1.0))
        .rounded(px(radius::PILL))
        .bg(ink.raised)
        .border_1()
        .border_color(ink.border)
        .text_size(px(10.5))
        .text_color(ink.muted)
        .child(label)
}

use crate::ui::menu::{ContextMenuExt, DropdownMenuExt, OneAsrMenu, OneAsrMenuItem};
use gpui_kit::assets::IconName;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::Sizable;
use gpui_kit::component::hover_card::HoverCard;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::design::tokens::{fs, layout, radius, size, space};
use crate::design::{Ink, ink};
use crate::i18n::{L, t};
use crate::ui::btn;
use crate::ui::model_catalog::base_card;
use crate::ui::scores::TipHandler;
use oneasr_core::asr::ModelDirStatus;
use oneasr_core::i18n::UiLang;
use oneasr_core::{ModelId, ModelKind};
use std::cell::RefCell;
use std::rc::Rc;

/// 转写卡网格量测：每张卡相对网格原点的矩形，选中框弹簧飞行用。
type CardRect = (f32, f32, f32, f32);

struct AsrGridState {
    rects: Rc<RefCell<Vec<(ModelId, CardRect)>>>,
}

pub fn actions(_app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .child(
            btn::icon(
                "models-open-root",
                IconName::FolderOpen,
                t(L::MODELS_OPEN_ROOT),
            )
            .small()
            .label(t(L::MODELS_OPEN_ROOT))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.open_models_root(cx))),
        )
        .into_any_element()
}

pub fn render(app: &OneAsrApp, window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    // 评分浮层回调整页建一次：各卡过去每渲染一张就新建一个 Rc 加实体弱引用，
    // 跟 Ink 一样沿参数往下传，卡上只做引用计数克隆。
    let tip = OneAsrApp::score_tip_handler(cx);
    let width = layout::Width::from_px(f32::from(window.viewport_size().width));
    let compact = matches!(width, layout::Width::Compact);

    let body = div()
        .id("models-body")
        .test_support()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(space::S5))
        .child(active_stack_bar(app, &ink, compact))
        .child(asr_group(app, width, &ink, &tip, window, cx))
        .child(align_group(app, width, &ink, &tip, cx))
        .child(hotword_group(app, &ink, &tip, cx));

    crate::ui::page_scroll("models-scroll", &app.models_scroll, width, body)
}

/// 模型页顶部摘要条的时间轴段该报什么：
/// 先看这次要不要带时间轴的产物（纯 TXT 一律「不参与」），再看时间轴来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StackTimingSource {
    Skipped,
    Native,
    Aligner,
}

pub(crate) fn stack_timing_source(
    wants_timed: bool,
    native_timing: bool,
    needs_aligner: bool,
) -> StackTimingSource {
    if !wants_timed {
        StackTimingSource::Skipped
    } else if native_timing {
        StackTimingSource::Native
    } else if needs_aligner {
        StackTimingSource::Aligner
    } else {
        StackTimingSource::Skipped
    }
}

/// 模型目录状态 →（状态字，是否就绪）。
/// 「不完整」与「缺失」必须分开说，不能一律当成「模型缺失」。
pub(crate) fn stack_status_in(status: ModelDirStatus, lang: UiLang) -> (&'static str, bool) {
    match status {
        ModelDirStatus::Ready => (L::ENGINE_READY.get(lang), true),
        ModelDirStatus::Incomplete => (L::ENGINE_MODEL_PARTIAL.get(lang), false),
        ModelDirStatus::Absent => (L::ENGINE_NO_MODEL.get(lang), false),
    }
}

fn active_stack_bar(app: &OneAsrApp, ink: &Ink, compact: bool) -> impl IntoElement {
    let s = app.settings();
    let lang = oneasr_core::i18n::ui_lang();
    let asr = s.selected_asr_id();
    let align = s.timeline_aligner();
    let wants_timed = crate::app::settings_want_timed_output(s);
    let native_timing = s.uses_native_timestamps();
    let needs_aligner = s.needs_external_aligner(None);
    let asr_status = oneasr_core::asr::model_dir_status(asr, &app.model_home_dir(asr));
    let align_status = oneasr_core::asr::model_dir_status(align, &app.model_home_dir(align));
    let (asr_state_text, asr_ready) = stack_status_in(asr_status, lang);
    let (align_state_text, align_ready) = stack_status_in(align_status, lang);
    let timing_source = stack_timing_source(wants_timed, native_timing, needs_aligner);

    let (timing_dot, timing_value, timing_status) = match timing_source {
        StackTimingSource::Skipped => (ink.faint, t(L::ENGINE_SKIPPED).to_owned(), None),
        StackTimingSource::Native => (
            if asr_ready { ink.success } else { ink.warn },
            t(L::MODELS_BADGE_NATIVE_TIMING).to_owned(),
            Some(asr_state_text.to_owned()),
        ),
        StackTimingSource::Aligner => (
            if align_ready { ink.success } else { ink.warn },
            crate::i18n::short_label_in(align, lang),
            Some(align_state_text.to_owned()),
        ),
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
        // 摘要条不再描边：底色已与页面底色分开，边框只是第二层强调。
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
            crate::i18n::short_label_in(asr, lang),
            Some(asr_state_text.to_owned()),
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
        .aria_label(value.clone())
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
                .flex_shrink(1.0)
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(fs::BODY))
                .text_color(ink.fg)
                .child(value),
        )
        .children(status.map(|text| {
            div()
                .id(ElementId::Name(format!("models-stack-status-{key}").into()))
                .test_support()
                .aria_label(text.clone())
                .min_w_0()
                .flex_shrink(2.0)
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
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
    tip: &TipHandler,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let choices = ModelId::asr_choices();
    let cols = if width.is_wide() { 3 } else { 2 };
    // 选中框量测：卡片矩形由网格容器 prepaint 实测（与分段控件同一路子），
    // 首帧量不到时不渲染，量到后弹簧首样本直接落在选中卡上。
    let grid_state =
        window.use_keyed_state(ElementId::Name("models-asr-grid".into()), cx, |_, _| {
            AsrGridState {
                rects: Rc::new(RefCell::new(Vec::new())),
            }
        });
    let rects_rc = grid_state.read(cx).rects.clone();
    let active_base = app.settings().selected_asr_id().asr_base();
    let target_rect = rects_rc
        .borrow()
        .iter()
        .find(|(id, _)| *id == active_base)
        .map(|(_, rect)| *rect);
    let frame = target_rect.map(|rect| {
        crate::ui::motion::frame::sliding_rect_frame(
            &format!("model-frame-{cols}"),
            "model-select-frame",
            rect,
            ink,
            window,
            cx,
        )
    });
    let measured = rects_rc.clone();
    let measured_choices = choices.clone();
    let recommended_base = recommended_card_for_language(&app.settings().language);
    // 宽屏 3 列 / 窄屏 2 列（用网格而不是分行拼：卡片数为奇数时最后一张仍占一格，
    // 不会被拉成整条横幅——模型从六张减到五张后最容易出这个问题）。
    let grid = div()
        .on_children_prepainted(move |bounds, window, _| {
            let Some((first, _)) = bounds.split_first() else {
                return;
            };
            let (ox, oy) = (f32::from(first.origin.x), f32::from(first.origin.y));
            let next: Vec<(ModelId, (f32, f32, f32, f32))> = measured_choices
                .iter()
                .zip(bounds.iter())
                .map(|(id, bound)| {
                    (
                        *id,
                        (
                            f32::from(bound.origin.x) - ox,
                            f32::from(bound.origin.y) - oy,
                            f32::from(bound.size.width),
                            f32::from(bound.size.height),
                        ),
                    )
                })
                .collect();
            if *measured.borrow() != next {
                *measured.borrow_mut() = next;
                window.request_animation_frame();
            }
        })
        .relative()
        .grid()
        .grid_cols(cols)
        .w_full()
        .gap(px(space::S3))
        .children(choices.iter().map(|base| {
            let recommended = *base == recommended_base;
            asr_family_card(app, *base, recommended, ink, tip, window, cx)
        }))
        .when_some(frame, |this, el| this.child(el));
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

fn align_group(
    app: &OneAsrApp,
    width: layout::Width,
    ink: &Ink,
    tip: &TipHandler,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let order = [ModelId::QwenAlignUltra, ModelId::OmniAsrCtc300M];
    // 两个时间轴模型宽屏并排一行（与转写卡网格同一节奏），窄屏才堆叠。
    let mut strips: Vec<AnyElement> = Vec::with_capacity(order.len());
    for id in order {
        strips.push(install_strip(app, id, true, ink, tip, cx));
    }
    let rows = if width.is_wide() {
        div()
            .w_full()
            .grid()
            .grid_cols(2)
            .gap(px(space::S3))
            .children(strips)
            .into_any_element()
    } else {
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(space::S2))
            .children(strips)
            .into_any_element()
    };
    div()
        .flex()
        .flex_col()
        .child(group_header(
            t(L::MODELS_GROUP_ALIGN),
            t(L::MODELS_GROUP_ALIGN_HINT),
            ink,
        ))
        .child(rows)
}

fn hotword_group(app: &OneAsrApp, ink: &Ink, tip: &TipHandler, cx: &mut Context<OneAsrApp>) -> Div {
    div()
        .flex()
        .flex_col()
        .child(group_header(
            t(L::MODELS_GROUP_HOTWORD),
            t(L::MODELS_GROUP_HOTWORD_HINT),
            ink,
        ))
        .child(install_strip(
            app,
            ModelId::SenseVoiceSmall,
            false,
            ink,
            tip,
            cx,
        ))
}

/// 与首次向导共用同一份语言→推荐模型规则（不另起推荐表），返回基础卡 id。
pub(crate) fn recommended_card_for_language(language: &str) -> ModelId {
    crate::ui::setup::recommended_asr_for_language(language).asr_base()
}

fn asr_family_card(
    app: &OneAsrApp,
    base: ModelId,
    recommended: bool,
    ink: &Ink,
    tip: &TipHandler,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let effective = app.model_card_variant(base);
    let active_asr = app.settings().selected_asr_id();
    let variant_active = active_asr == effective;
    let facts: &[&'static str] = match base {
        ModelId::Qwen3Asr06B | ModelId::Qwen3Asr17B => {
            &[t(L::MODELS_BADGE_30_LANGS), t(L::MODELS_BADGE_HOTWORD)]
        }
        ModelId::FluidSpeechPro => &[
            t(L::MODELS_BADGE_25_LANGS),
            t(L::MODELS_BADGE_NATIVE_TIMING),
        ],
        ModelId::CohereTranscribe2B | ModelId::CohereTranscribeNano => &[
            t(L::MODELS_BADGE_14_LANGS),
            t(L::MODELS_BADGE_NATIVE_TIMING),
        ],
        ModelId::SenseVoiceSmall => &[t(L::MODELS_BADGE_5_LANGS)],
        _ => &[],
    };
    // 规格徽章：只在切到另一个规格时出现，标签就是规格名（量化）。
    let variant = effective.is_variant().then(|| {
        (
            base.as_str().to_owned(),
            crate::i18n::variant_display_tag(effective, oneasr_core::i18n::ui_lang()),
        )
    });
    let extra = Some(asr_options(app, base, effective, ink, window, cx));
    model_select_card(
        ModelCardSpec {
            card_id: base,
            effective,
            selected: variant_active,
            facts: fact_line(facts, variant, recommended.then_some(base), ink),
            extra,
        },
        app,
        ink,
        tip,
        window,
        cx,
    )
}

/// 模型卡的静态内容（身份、生效规格、选中态、事实行与附加行）：
/// 调用点按字段命名，渲染上下文（app/ink/tip/window/cx）仍直传。
struct ModelCardSpec {
    card_id: ModelId,
    effective: ModelId,
    selected: bool,
    facts: Div,
    extra: Option<AnyElement>,
}

fn model_select_card(
    spec: ModelCardSpec,
    app: &OneAsrApp,
    ink: &Ink,
    tip: &TipHandler,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ModelCardSpec {
        card_id,
        effective,
        selected,
        facts,
        extra,
    } = spec;
    let lang = oneasr_core::i18n::ui_lang();
    let title_focus = crate::ui::keyed_tab_focus(
        window,
        cx,
        ElementId::Name(format!("models-title-focus-{}", card_id.as_str()).into()),
    );
    let dir = app.model_home_dir(effective);
    // 正在下载的规格：优先当前预览规格；若下的是兄弟规格，也要把它的进度
    // 与取消入口留在卡上，不能切一下预览就把正在下的那一份藏起来。
    let sibling = card_id
        .has_variant()
        .then(|| card_id.with_variant(!effective.is_variant()));
    let download_id = if app.is_downloading(effective.as_str()) {
        effective
    } else if let Some(sibling) = sibling.filter(|id| app.is_downloading(id.as_str())) {
        sibling
    } else {
        effective
    };
    let percent = app.download_percent(download_id.as_str());
    let status = oneasr_core::asr::model_dir_status(effective, &dir);
    let (state_text, state_fg) = status_display(percent, status, ink);
    let size_label = format!(
        "{} {}",
        t(L::MODELS_DOWNLOAD_SIZE),
        crate::i18n::format_size(oneasr_core::model::model_total_bytes(effective))
    );
    let missing = status == ModelDirStatus::Absent && percent.is_none();
    let card_menu = model_card_menu_spec(app, effective, selected, true, percent.is_some(), cx);
    let context_menu = card_menu.clone();
    let card_rect_key = format!("models-card-{}", card_id.as_str());
    let card_rects = app.score_tip_card_rects.clone();
    div()
        .id(ElementId::Name(
            format!("models-card-{}", card_id.as_str()).into(),
        ))
        .test_support()
        .relative()
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .flex_col()
        .gap(px(space::S3))
        .p(px(space::S4))
        .rounded(px(radius::CARD))
        // 常驻 1px 边框：未下载只改虚线与颜色，几何不随下载状态跳动（lessons.md #1）。
        .border_1()
        .border_color(if missing { ink.control } else { ink.border })
        .when(missing, |this| this.border_dashed())
        .bg(ink.surface)
        // 卡身是分组不是按钮：点空白不改默认模型；显式入口是标题按钮、菜单与「…」。
        .role(Role::Group)
        .aria_label(card_id.label(lang).to_owned())
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .gap(px(space::S2))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(space::S2))
                        .child(
                            div()
                                .id(ElementId::Name(
                                    format!("models-title-{}", card_id.as_str()).into(),
                                ))
                                .test_support()
                                .track_focus(&title_focus)
                                .min_w_0()
                                .flex_1()
                                .overflow_hidden()
                                .rounded(px(radius::CONTROL))
                                .border_1()
                                .border_color(gpui_kit::transparent_black())
                                .role(Role::Button)
                                .aria_label(crate::i18n::models_card_action(
                                    lang,
                                    effective.label(lang),
                                    selected,
                                ))
                                .aria_selected(selected)
                                .tab_index(0)
                                .hover(|style| style.bg(ink.hover))
                                .focus_visible(|style| {
                                    style.border_color(ink.accent).bg(ink.accent_soft)
                                })
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    cx.stop_propagation();
                                    if !selected {
                                        this.set_default_model(effective, cx);
                                    }
                                }))
                                .child(title_with_info(
                                    card_id.label(lang),
                                    effective,
                                    selected,
                                    ink,
                                )),
                        )
                        .child(status_pill(card_id.as_str(), state_text, state_fg)),
                )
                .child(crate::ui::scores::meter(effective, ink, false, tip.clone()))
                .child(facts)
                .children(extra)
                .when_some(percent, |this, pct| {
                    this.child(
                        Progress::new(ElementId::Name(
                            format!("models-prog-{}", download_id.as_str()).into(),
                        ))
                        .value(crate::ui::progress_percent(pct))
                        .w_full(),
                    )
                }),
        )
        .child(
            // 卡身 flex_1 吃掉多余高度，页脚自然钉在底边；同一排由网格等高，
            // 选项区保持内容高度不被拉开。
            div().pt(px(space::S2)).child(
                div()
                    .id(ElementId::Name(
                        format!("models-footer-{}", card_id.as_str()).into(),
                    ))
                    .test_support()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(space::S2))
                    .child(
                        div()
                            .id(ElementId::Name(
                                format!("models-size-{}", card_id.as_str()).into(),
                            ))
                            .test_support()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(fs::META))
                            .text_color(ink.muted)
                            .font_features(crate::design::tabular())
                            .aria_label(size_label.clone())
                            .child(size_label),
                    )
                    .child(card_icon_actions(
                        effective,
                        download_id,
                        status,
                        percent.is_some(),
                        &card_menu,
                        cx,
                    )),
            ),
        )
        // 绝对定位量测层不占布局：实时上报本卡窗口矩形给评分浮层做源卡内避让。
        .child(
            canvas(
                move |b, _, _| {
                    card_rects.borrow_mut().insert(card_rect_key.clone(), b);
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
        .context_menu(move |menu, window, cx| {
            model_card_menu_items(&context_menu, menu, window, cx)
        })
        .into_any_element()
}

fn variant_segmented(
    app: &OneAsrApp,
    base: ModelId,
    selected_variant: bool,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ready = [
        app.model_ready(base),
        app.model_ready(base.with_variant(true)),
    ];
    let lang = oneasr_core::i18n::ui_lang();
    // 第二格就是这张卡的另一个规格：Qwen 是 int8，Cohere 是 Nano。
    let (labels, hints) = variant_choices(lang, base);
    div()
        .child(crate::ui::segmented::segmented_with(
            crate::ui::segmented::SegmentedSpec {
                id: &format!("models-var-{}", base.as_str()),
                group: Some(L::MODELS_OPT_MODEL.get(lang)),
                labels: &labels,
                hints: &hints,
                marks: &ready,
                icons: &[],
                selected: usize::from(selected_variant),
                full: true,
            },
            window,
            cx,
            move |this, ix, cx| {
                cx.stop_propagation();
                this.set_model_card_variant(base, ix == 1, cx);
            },
        ))
        .into_any_element()
}

/// 规格组的选项与说明，一一对应。
///
/// 组名（模型）+ 逐项说明：「原版 | 量化」光看两个词猜不出选的是什么，
/// 说明是给悬停用的，也是这一组存在的理由。
pub(crate) fn variant_choices(
    lang: UiLang,
    base: ModelId,
) -> ([&'static str; 2], [&'static str; 2]) {
    let tag = base
        .variant()
        .map(|id| crate::i18n::variant_display_tag(id, lang))
        .unwrap_or_default();
    let second = match base.with_variant(true) {
        ModelId::Qwen3Asr06BInt8
        | ModelId::Qwen3Asr17BInt8
        | ModelId::CohereTranscribe2BInt8
        | ModelId::CohereTranscribeNanoInt8 => L::MODELS_HINT_INT8.get(lang),
        _ => "",
    };
    (
        [L::MODELS_VARIANT_STANDARD.get(lang), tag],
        [L::MODELS_HINT_STANDARD.get(lang), second],
    )
}

/// 时间轴组的选项与说明，一一对应。
pub(crate) fn timing_choices(
    lang: UiLang,
    base: ModelId,
) -> (Vec<&'static str>, Vec<&'static str>) {
    if base.has_native_timestamps() {
        (
            vec![
                L::MODELS_TIMING_SEG_BUILTIN.get(lang),
                L::MODELS_TIMING_SEG_ULTRA.get(lang),
                L::MODELS_TIMING_SEG_CTC.get(lang),
            ],
            vec![
                L::MODELS_HINT_BUILTIN.get(lang),
                L::MODELS_HINT_ULTRA.get(lang),
                L::MODELS_HINT_CTC.get(lang),
            ],
        )
    } else {
        (
            vec![
                L::MODELS_TIMING_SEG_ULTRA.get(lang),
                L::MODELS_TIMING_SEG_CTC.get(lang),
            ],
            vec![L::MODELS_HINT_ULTRA.get(lang), L::MODELS_HINT_CTC.get(lang)],
        )
    }
}

fn asr_options(
    app: &OneAsrApp,
    base: ModelId,
    effective: ModelId,
    ink: &Ink,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let mut col = div()
        .id(ElementId::Name(
            format!("models-asr-options-{}", base.as_str()).into(),
        ))
        .test_support()
        .flex()
        .flex_col()
        .gap(px(space::S2))
        .mt(px(space::S2));
    if base.has_variant() {
        col = col.child(variant_segmented(
            app,
            base,
            effective.is_variant(),
            window,
            cx,
        ));
    }
    col = col.child(timing_segment(app, base, window, cx));
    if base.supports_clean_mode() {
        col = col.child(clean_mode_row(app, base, ink, cx));
    }
    col.into_any_element()
}

/// 这张 ASR 卡的时间轴选项集（模型页分段控件与状态栏浮层共用一份，
/// 别在两处各写一遍 2/3 档的分支——以前就是两处各写，改一处漏一处）。
pub(crate) fn timing_options_of(base: ModelId) -> Vec<oneasr_core::settings::AsrTiming> {
    use oneasr_core::settings::AsrTiming;
    if base.has_native_timestamps() {
        vec![
            AsrTiming::Builtin,
            AsrTiming::Aligner(ModelId::QwenAlignUltra),
            AsrTiming::Aligner(ModelId::OmniAsrCtc300M),
        ]
    } else {
        vec![
            AsrTiming::Aligner(ModelId::QwenAlignUltra),
            AsrTiming::Aligner(ModelId::OmniAsrCtc300M),
        ]
    }
}

/// 当前 timing 在选项集里的下标（找不到时落回首档——非原生卡解析不出
/// Builtin，`asr_timing_of` 已保证不会出现单档之外的组合）。
pub(crate) fn timing_ix_of(base: ModelId, timing: oneasr_core::settings::AsrTiming) -> usize {
    timing_options_of(base)
        .iter()
        .position(|option| *option == timing)
        .unwrap_or(0)
}

/// 下标对应的 timing（越界落回 Ultra，与旧分段控件的 `_` 分支同义）。
pub(crate) fn timing_at_ix(base: ModelId, ix: usize) -> oneasr_core::settings::AsrTiming {
    timing_options_of(base).into_iter().nth(ix).unwrap_or(
        oneasr_core::settings::AsrTiming::Aligner(ModelId::QwenAlignUltra),
    )
}

fn timing_segment(
    app: &OneAsrApp,
    base: ModelId,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let timing = app.settings().asr_timing_of(base);
    let lang = oneasr_core::i18n::ui_lang();
    let (labels, hints) = timing_choices(lang, base);
    let selected = timing_ix_of(base, timing);
    crate::ui::segmented::segmented_with(
        crate::ui::segmented::SegmentedSpec {
            id: &format!("models-timing-{}", base.as_str()),
            group: Some(L::MODELS_NATIVE_TS.get(lang)),
            labels: &labels,
            hints: &hints,
            marks: &[],
            icons: &[],
            selected,
            full: true,
        },
        window,
        cx,
        move |this, ix, cx| {
            cx.stop_propagation();
            this.set_asr_timing(base, timing_at_ix(base, ix), cx);
        },
    )
}

fn clean_mode_row(
    app: &OneAsrApp,
    base: ModelId,
    ink: &Ink,
    cx: &mut Context<OneAsrApp>,
) -> impl IntoElement {
    let on = app.settings().clean_mode_of(base);
    div()
        .id(ElementId::Name(
            format!("models-options-{}", base.as_str()).into(),
        ))
        .test_support()
        .h(px(size::CONTROL_FIELD))
        .px(px(space::S2))
        .rounded(px(radius::CONTROL))
        .border_1()
        .border_color(gpui_kit::transparent_black())
        .flex()
        .items_center()
        .justify_between()
        .gap(px(space::S2))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(
            div()
                .id(ElementId::Name(
                    format!("models-clean-label-{}", base.as_str()).into(),
                ))
                .test_support()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .whitespace_nowrap()
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(t(L::MODELS_CLEAN_HINT))
                        .build(window, cx)
                })
                .child(t(L::MODELS_CLEAN)),
        )
        .child(
            Switch::new(ElementId::Name(
                format!("models-clean-{}", base.as_str()).into(),
            ))
            .small()
            .checked(on)
            .accessibility_label(t(L::MODELS_CLEAN))
            .on_change(cx.listener(move |this, on: &bool, _, cx| {
                this.set_clean_mode(base, *on, cx);
            })),
        )
}

fn install_strip(
    app: &OneAsrApp,
    id: ModelId,
    scored: bool,
    ink: &Ink,
    tip: &TipHandler,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let lang = oneasr_core::i18n::ui_lang();
    let facts = strip_facts(id);
    let dir = app.model_home_dir(id);
    let percent = app.download_percent(id.as_str());
    let status = oneasr_core::asr::model_dir_status(id, &dir);
    let (state_text, state_fg) = status_display(percent, status, ink);
    let size_text = crate::i18n::format_size(oneasr_core::model::model_total_bytes(id));
    let card_menu = model_card_menu_spec(app, id, false, false, percent.is_some(), cx);
    let context_menu = card_menu.clone();
    let card_rect_key = format!("models-install-{}", id.as_str());
    let card_rects = app.score_tip_card_rects.clone();

    div()
        .id(ElementId::Name(
            format!("models-install-{}", id.as_str()).into(),
        ))
        .test_support()
        .relative()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(space::S2))
        .px(px(space::S4))
        .py(px(space::S3))
        .rounded(px(radius::CARD))
        // 与转写卡同一口径：底色分层，不再逐卡描边。
        .bg(ink.surface)
        .hover(|style| style.bg(ink.row_hover))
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
                            None,
                            ink,
                            format!("models-hotword-info-{}", id.as_str()),
                        ))
                        .child(fact_line(&facts, None, None, ink)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::S3))
                        .child(status_pill(id.as_str(), state_text, state_fg))
                        .child(
                            div()
                                .text_size(px(fs::META))
                                .text_color(ink.muted)
                                .font_features(crate::design::tabular())
                                .child(size_text),
                        )
                        .child(card_icon_actions(
                            id,
                            id,
                            status,
                            percent.is_some(),
                            &card_menu,
                            cx,
                        )),
                ),
        )
        .when(scored, |this| {
            this.child(crate::ui::scores::meter(id, ink, true, tip.clone()))
        })
        .when_some(percent, |this, pct| {
            this.child(
                Progress::new(ElementId::Name(
                    format!("models-prog-{}", id.as_str()).into(),
                ))
                .value(crate::ui::progress_percent(pct))
                .w_full(),
            )
        })
        .child(
            canvas(
                move |b, _, _| {
                    card_rects.borrow_mut().insert(card_rect_key.clone(), b);
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
        .context_menu(move |menu, window, cx| {
            model_card_menu_items(&context_menu, menu, window, cx)
        })
        .into_any_element()
}

fn strip_facts(id: ModelId) -> Vec<&'static str> {
    match id {
        ModelId::QwenAlignUltra => vec![t(L::MODELS_BADGE_11_LANGS)],
        ModelId::OmniAsrCtc300M => vec![t(L::MODELS_BADGE_1600_LANGS)],
        ModelId::SenseVoiceSmall => {
            vec![t(L::MODELS_BADGE_ZH), t(L::MODELS_BADGE_HOTWORD_USE)]
        }
        _ => Vec::new(),
    }
}

fn title_with_info(name: &'static str, id: ModelId, active: bool, ink: &Ink) -> HoverCard {
    title_with_info_key(
        name,
        id,
        active,
        Some(active),
        ink,
        format!("models-info-{}", id.as_str()),
    )
}

fn recommended_badge(card_id: ModelId, ink: &Ink) -> impl IntoElement {
    div()
        .id(ElementId::Name(
            format!("models-recommended-{}", card_id.as_str()).into(),
        ))
        .test_support()
        .flex_shrink_0()
        .px(px(space::S1))
        .rounded_full()
        .bg(ink.accent_soft)
        .text_size(px(fs::META))
        .text_color(ink.accent)
        .child(t(L::SETUP_RECOMMENDED))
}

fn title_with_info_key(
    name: &'static str,
    id: ModelId,
    active: bool,
    radio: Option<bool>,
    ink: &Ink,
    key: String,
) -> HoverCard {
    let info_ink = *ink;
    HoverCard::new(ElementId::Name(key.into()))
        .open_delay(crate::design::motion::DELAY_HOVER_OPEN)
        .close_delay(crate::design::motion::DELAY_HOVER_CLOSE)
        .anchor(Anchor::TopLeft)
        .trigger_style(
            StyleRefinement::default()
                .min_w(px(0.))
                .w_full()
                .overflow_hidden(),
        )
        .trigger(
            div()
                .min_w_0()
                .w_full()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .overflow_hidden()
                .text_size(px(fs::BODY))
                .font_weight(FontWeight(600.0))
                .text_color(ink.fg)
                .when_some(radio, |this, checked| {
                    this.child(
                        div()
                            .flex_shrink_0()
                            .size(px(12.0))
                            .rounded_full()
                            .border_1()
                            .border_color(if checked { ink.accent } else { ink.faint })
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(checked, |d| {
                                d.child(div().size(px(6.0)).rounded_full().bg(ink.accent))
                            }),
                    )
                })
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(name),
                ),
        )
        .content(move |_, window, cx| {
            info_card(id, active, &info_ink).opacity(crate::design::motion::enter_progress(
                ("models-info-in", id.as_str()),
                cx.theme().motion_tokens().duration_fast,
                window,
                cx,
            ))
        })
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

fn status_pill(key: &str, text: String, fg: Hsla) -> impl IntoElement {
    div()
        .id(ElementId::Name(format!("models-status-{key}").into()))
        .test_support()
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
    can_reset: bool,
    downloading: bool,
    set_default: crate::ui::MenuHandler,
    open: crate::ui::MenuHandler,
    pick: crate::ui::MenuHandler,
    reset: crate::ui::MenuHandler,
}

fn model_card_menu_spec(
    app: &OneAsrApp,
    id: ModelId,
    active: bool,
    can_default: bool,
    downloading: bool,
    cx: &mut Context<OneAsrApp>,
) -> Rc<ModelCardMenuSpec> {
    let set_default = Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
        this.set_default_model(id, cx);
    }));
    let open = Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
        this.open_model_dir(id, cx);
    }));
    let pick = Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
        this.pick_model_dir(id, cx);
    }));
    let reset = Rc::new(cx.listener(move |this, _: &ClickEvent, window, cx| {
        this.request_reset_model_dir(id, window, cx);
    }));
    Rc::new(ModelCardMenuSpec {
        can_default,
        active,
        can_reset: app.settings().model_dir_is_custom(id),
        downloading,
        set_default,
        open,
        pick,
        reset,
    })
}

fn model_card_menu_items(
    spec: &Rc<ModelCardMenuSpec>,
    menu: OneAsrMenu,
    _window: &mut Window,
    _cx: &mut App,
) -> OneAsrMenu {
    let mut menu = menu;
    if spec.can_default {
        let set_default = spec.set_default.clone();
        menu = menu.item(
            OneAsrMenuItem::new(t(L::MODELS_ACT_SET_DEFAULT))
                .icon(IconName::Check)
                .checked(spec.active)
                .disabled(spec.active)
                .on_click(move |e, w, cx| (*set_default)(e, w, cx)),
        );
    }
    let open = spec.open.clone();
    let pick = spec.pick.clone();
    menu = menu
        .item(
            OneAsrMenuItem::new(t(L::MODELS_ACT_OPEN_DIR))
                .icon(IconName::FolderOpen)
                .on_click(move |e, w, cx| (*open)(e, w, cx)),
        )
        .item(
            // 下载中不许换目录或恢复默认目录：处理函数会静默拒绝，
            // 菜单里必须直接置灰，不能让人点了没反应。
            OneAsrMenuItem::new(t(L::MODELS_ACT_PICK_DIR))
                .icon(IconName::FolderInput)
                .disabled(spec.downloading)
                .on_click(move |e, w, cx| (*pick)(e, w, cx)),
        );
    if spec.can_reset {
        let reset = spec.reset.clone();
        menu = menu.item(OneAsrMenuItem::separator()).item(
            OneAsrMenuItem::new(t(L::MODELS_ACT_RESET_DIR))
                .icon(IconName::RotateCcw)
                .danger()
                .disabled(spec.downloading)
                .on_click(move |e, w, cx| (*reset)(e, w, cx)),
        );
    }
    menu
}

fn card_icon_actions(
    id: ModelId,
    cancel_id: ModelId,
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
            btn::danger_icon(
                format!("models-cancel-{}", cancel_id.as_str()),
                IconName::X,
                t(L::MODELS_ACT_CANCEL),
            )
            .small()
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.cancel_download_id(cancel_id, cx)
            })),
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
        btn::icon(
            format!("models-more-{}", id.as_str()),
            IconName::Ellipsis,
            label,
        )
        .small()
        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, window, cx| {
            model_card_menu_items(&menu_spec, menu, window, cx)
        }),
    )
}

fn info_card(id: ModelId, active: bool, ink: &Ink) -> Div {
    let card = base_card(id);
    let lang = oneasr_core::i18n::ui_lang();

    // 一个模型可以同时是 ASR 和对齐器：说明卡片按它当 ASR 时的时间轴来讲。
    let timing = if id.has_role(ModelKind::Asr) {
        if id.has_native_timestamps() {
            t(L::MODELS_TIMING_NATIVE)
        } else {
            t(L::MODELS_TIMING_FROM_ALIGNER)
        }
    } else if id.has_role(ModelKind::Align) {
        if id.strips_punctuation() {
            t(L::MODELS_TIMING_PER_CHAR)
        } else {
            t(L::MODELS_TIMING_WHOLE)
        }
    } else {
        t(L::MODELS_TIMING_NONE)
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
                .when(id.is_variant(), |this| {
                    this.child(
                        div()
                            .text_size(px(fs::META))
                            .text_color(ink.muted)
                            .child(crate::i18n::variant_display_tag(id, lang)),
                    )
                })
                .when(active, |this| {
                    this.child(status_pill(
                        &format!("info-{}", id.as_str()),
                        t(L::MODELS_ACTIVE).to_owned(),
                        ink.accent,
                    ))
                }),
        )
        .child(crate::ui::scores::star_block(id, ink))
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

    // 同一张卡的另一个规格：不管当前看的是哪一格，都把对面那格列出来。
    if id.has_role(ModelKind::Asr) && id.has_variant() {
        let other = if id.is_variant() {
            id.asr_base()
        } else {
            id.with_variant(true)
        };
        panel = panel.child(info_line(
            t(L::MODELS_INFO_VARIANT),
            format!(
                "{} · {}",
                other.label(lang),
                crate::i18n::format_size(oneasr_core::model::model_total_bytes(other))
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

fn fact_line(
    items: &[&'static str],
    variant: Option<(String, &'static str)>,
    recommended: Option<ModelId>,
    ink: &Ink,
) -> Div {
    let mut text = items.join(" · ");
    if variant.is_some() && !text.is_empty() {
        text.push_str(" · ");
    }
    // 推荐徽章放进既有单行信息区：信息区高度就是一行 META 文字行高，
    // 标题行也不再被徽章挤宽，不换行、不增加卡高（lessons.md #1）。
    let mut row = div()
        .flex()
        .items_center()
        .gap(px(space::S1))
        .min_w_0()
        .text_size(px(fs::META))
        .text_color(ink.muted);
    if let Some(base) = recommended {
        row = row.child(recommended_badge(base, ink));
    }
    if !text.is_empty() {
        row = row.child(div().flex_shrink_0().whitespace_nowrap().child(text));
    }
    if let Some((key, tag)) = variant {
        row = row.child(
            div()
                .id(ElementId::Name(
                    format!("models-variant-badge-{key}").into(),
                ))
                .test_support()
                .flex_shrink_0()
                .child(tag),
        );
    }
    row
}

#[cfg(test)]
mod tests {
    use super::{timing_at_ix, timing_choices, timing_ix_of, timing_options_of, variant_choices};

    #[test]
    fn timing_option_helpers_round_trip_for_every_asr_choice() {
        // 状态栏浮层与模型页分段共用这三个 helper：选项集随原生时间轴
        // 变长（3/2 档），下标↔timing 必须互为逆映射，漏一档就选错对齐器。
        for base in ModelId::asr_choices() {
            let options = timing_options_of(base);
            assert_eq!(
                options.len(),
                if base.has_native_timestamps() { 3 } else { 2 },
                "{base:?} 的时间轴选项数应随原生时间轴能力变"
            );
            for (ix, timing) in options.iter().enumerate() {
                assert_eq!(timing_ix_of(base, *timing), ix, "{base:?} 第 {ix} 档反查");
                assert_eq!(timing_at_ix(base, ix), *timing, "{base:?} 第 {ix} 档正查");
            }
            // 越界落回 Ultra（旧分段控件 `_` 分支的语义），不许 panic。
            assert_eq!(
                timing_at_ix(base, 99),
                oneasr_core::settings::AsrTiming::Aligner(ModelId::QwenAlignUltra)
            );
        }
    }
    use oneasr_core::ModelId;
    use oneasr_core::i18n::UiLang;
    use oneasr_core::model::ModelKind;

    #[test]
    fn stack_timing_reports_skipped_before_native_when_only_txt_is_on() {
        use super::{StackTimingSource, stack_timing_source};
        assert_eq!(
            stack_timing_source(false, true, false),
            StackTimingSource::Skipped,
            "纯 TXT 即使模型自带时间轴也不参与"
        );
        assert_eq!(
            stack_timing_source(true, true, false),
            StackTimingSource::Native,
            "JSON-only 等带时间轴的产物应走内置时间轴"
        );
        assert_eq!(
            stack_timing_source(true, false, true),
            StackTimingSource::Aligner
        );
        assert_eq!(
            stack_timing_source(true, false, false),
            StackTimingSource::Skipped,
            "无时间轴来源时跳过"
        );
    }

    #[test]
    fn stack_status_distinguishes_incomplete_from_absent() {
        use super::stack_status_in;
        use crate::i18n::L;
        use oneasr_core::asr::ModelDirStatus;
        for lang in [UiLang::Zh, UiLang::En] {
            assert_eq!(
                stack_status_in(ModelDirStatus::Ready, lang),
                (L::ENGINE_READY.get(lang), true)
            );
            assert_eq!(L::ENGINE_READY.get(UiLang::En), "Ready");
            let ready_text = stack_status_in(ModelDirStatus::Ready, lang).0;
            let partial_text = stack_status_in(ModelDirStatus::Incomplete, lang).0;
            let absent_text = stack_status_in(ModelDirStatus::Absent, lang).0;
            assert_ne!(partial_text, absent_text);
            assert_ne!(ready_text, partial_text);
            assert_eq!(
                stack_status_in(ModelDirStatus::Incomplete, lang),
                (L::ENGINE_MODEL_PARTIAL.get(lang), false),
                "不完整必须报「不完整」而不是「缺失」"
            );
            assert_eq!(
                stack_status_in(ModelDirStatus::Absent, lang),
                (L::ENGINE_NO_MODEL.get(lang), false)
            );
        }
    }

    #[test]
    fn recommendation_reuses_setup_rule_and_marks_at_most_one_card() {
        use super::recommended_card_for_language;
        for lang in ["auto", "en", "zh", "ja", "ko", "uk", "sl", "de", "fr", "th"] {
            let recommended = recommended_card_for_language(lang);
            assert_eq!(
                recommended,
                crate::ui::setup::recommended_asr_for_language(lang)
            );
            assert!(recommended.supports_language(lang) || lang == "auto");
            let hits = ModelId::asr_choices()
                .iter()
                .filter(|base| **base == recommended)
                .count();
            assert_eq!(
                hits, 1,
                "{lang} 推荐 {recommended:?} 必须在卡片网格中恰好命中一张"
            );
        }
        assert_eq!(
            recommended_card_for_language("en"),
            ModelId::CohereTranscribe2B
        );
        assert_eq!(recommended_card_for_language("uk"), ModelId::FluidSpeechPro);
        assert_eq!(recommended_card_for_language("th"), ModelId::Qwen3Asr06B);
    }

    #[test]
    fn every_option_carries_a_hint() {
        // 光看「原版 | int8」「内置 | Ultra | CTC」猜不出选的是什么，
        // 每个选项都得有一句说明（悬停显示的那句）。
        for lang in [UiLang::Zh, UiLang::En] {
            for id in ModelId::of_kind(ModelKind::Asr) {
                let (labels, hints) = timing_choices(lang, id);
                assert_eq!(
                    labels.len(),
                    hints.len(),
                    "{} 的时间轴选项与说明数量对不上",
                    id.as_str()
                );
                for hint in &hints {
                    assert!(!hint.is_empty(), "{} 的时间轴选项缺说明", id.as_str());
                }
                if id.has_variant() {
                    let (labels, hints) = variant_choices(lang, id);
                    assert_eq!(
                        labels.len(),
                        hints.len(),
                        "{} 的规格选项与说明数量对不上",
                        id.as_str()
                    );
                    for hint in &hints {
                        assert!(!hint.is_empty(), "{} 的规格选项缺说明", id.as_str());
                    }
                }
            }
        }
    }
}

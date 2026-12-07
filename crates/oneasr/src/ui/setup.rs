use std::collections::BTreeMap;

use gpui_kit::assets::IconName;

use gpui_kit::component::button::Button;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable, Icon, Sizable, Size};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use oneasr_core::i18n::Str;
use oneasr_core::settings::Settings;
use oneasr_core::{ModelId, ModelKind};

use crate::app::{DirTarget, Notice, NoticeKind, OneAsrApp};
use crate::design::tokens::{fs, radius, size, space};
use crate::design::{Ink, ink, motion};
use crate::i18n::{self, L, t};
use crate::ui::btn;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SetupStep {
    Language,
    Formats,
    AsrModel,
    AlignerModel,
    Download,
    Done,
}

impl SetupStep {
    fn steps(needs_aligner: bool) -> &'static [Self] {
        if needs_aligner {
            &[
                Self::Language,
                Self::Formats,
                Self::AsrModel,
                Self::AlignerModel,
                Self::Download,
                Self::Done,
            ]
        } else {
            &[
                Self::Language,
                Self::Formats,
                Self::AsrModel,
                Self::Download,
                Self::Done,
            ]
        }
    }

    pub(crate) fn next_for(self, needs_aligner: bool) -> Option<Self> {
        let steps = Self::steps(needs_aligner);
        match steps.iter().position(|s| *s == self) {
            Some(ix) => steps.get(ix + 1).copied(),
            None => Some(Self::Download),
        }
    }

    pub(crate) fn prev_for(self, needs_aligner: bool) -> Option<Self> {
        let steps = Self::steps(needs_aligner);
        match steps.iter().position(|s| *s == self) {
            Some(ix) => ix.checked_sub(1).and_then(|p| steps.get(p)).copied(),
            None => Some(Self::AsrModel),
        }
    }

    #[cfg(test)]
    pub(crate) fn next(self) -> Option<Self> {
        self.next_for(true)
    }

    #[cfg(test)]
    pub(crate) fn prev(self) -> Option<Self> {
        self.prev_for(true)
    }

    fn name(self) -> Str {
        match self {
            SetupStep::Language => L::SETUP_STEP_NAME_LANGUAGE,
            SetupStep::Formats => L::SETUP_STEP_NAME_FORMATS,
            SetupStep::AsrModel => L::SETUP_STEP_NAME_ASR,
            SetupStep::AlignerModel => L::SETUP_STEP_NAME_ALIGNER,
            SetupStep::Download => L::SETUP_STEP_NAME_DOWNLOAD,
            SetupStep::Done => L::SETUP_STEP_NAME_DONE,
        }
    }
}

pub(crate) fn recommended_asr_for_language(lang: &str) -> ModelId {
    if oneasr_core::lang::is_auto_language(lang)
        || oneasr_core::lang::FLUID_LANGUAGE_IDS.contains(&lang)
    {
        ModelId::FluidSpeechPro
    } else {
        ModelId::Qwen3Asr06B
    }
}

pub(crate) fn recommended_aligner_for(_asr_base: ModelId, lang: &str) -> ModelId {
    if ModelId::QwenAlignUltra.supports_language(lang) {
        ModelId::default_aligner()
    } else {
        ModelId::OmniAsrCtc300M
    }
}

#[derive(Debug, Clone)]
pub(crate) struct SetupState {
    pub(crate) step: SetupStep,
    pub(crate) language: String,
    pub(crate) output_srt: bool,
    pub(crate) output_txt: bool,
    pub(crate) output_vtt: bool,
    pub(crate) output_ass: bool,
    pub(crate) output_json: bool,
    pub(crate) asr_base: ModelId,
    pub(crate) asr_quantized: bool,
    pub(crate) fluid_native_timestamps: bool,
    pub(crate) fluid_clean_mode: bool,
    pub(crate) aligner: ModelId,
    pub(crate) errors: BTreeMap<String, String>,
}

impl SetupState {
    pub(crate) fn from_settings(s: &Settings) -> Self {
        let asr = s.selected_asr_id();
        Self {
            step: SetupStep::Language,
            language: s.language.clone(),
            output_srt: s.output_srt,
            output_txt: s.output_txt,
            output_vtt: s.output_vtt,
            output_ass: s.output_ass,
            output_json: s.output_json,
            asr_base: asr.asr_base(),
            asr_quantized: asr.is_quantized(),
            fluid_native_timestamps: s.fluid_native_timestamps,
            fluid_clean_mode: s.fluid_clean_mode,
            aligner: s.selected_aligner_id(),
            errors: BTreeMap::new(),
        }
    }

    pub(crate) fn effective_asr(&self) -> ModelId {
        self.asr_base.with_quant(self.asr_quantized)
    }

    pub(crate) fn uses_native_timestamps(&self) -> bool {
        self.effective_asr().has_native_timestamps() && self.fluid_native_timestamps
    }

    pub(crate) fn needs_aligner(&self) -> bool {
        oneasr_core::settings::timed_output_selected(
            self.output_srt,
            self.output_vtt,
            self.output_ass,
        ) && !self.uses_native_timestamps()
    }

    pub(crate) fn recommended_asr(&self) -> ModelId {
        recommended_asr_for_language(&self.language)
    }

    pub(crate) fn recommended_aligner(&self) -> ModelId {
        recommended_aligner_for(self.asr_base, &self.language)
    }

    pub(crate) fn visible_steps(&self) -> Vec<SetupStep> {
        SetupStep::steps(self.needs_aligner()).to_vec()
    }

    pub(crate) fn required_models(&self) -> Vec<ModelId> {
        let mut out = vec![self.effective_asr()];
        if self.needs_aligner() {
            out.push(self.aligner);
        }
        out
    }
}

pub(crate) fn render(
    app: &OneAsrApp,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let Some(setup) = app.setup.as_ref() else {
        return div().into_any_element();
    };
    let step = setup.step;
    let step_id = format!("setup-step-{step:?}");

    let eyebrow = t(step.name());

    let body = div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .overflow_y_scrollbar()
        .child(
            div()
                .w_full()
                .min_h(relative(1.0))
                .flex()
                .flex_col()
                .items_center()
                .px(px(space::S6))
                .py(px(space::S7))
                .gap(px(space::S6))
                .child(
                    div()
                        .w_full()
                        .my_auto()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(space::S3))
                        .child(
                            div()
                                .text_size(px(fs::META))
                                .text_color(ink.muted)
                                .child(eyebrow),
                        )
                        .child(
                            div()
                                .with_animation(
                                    ElementId::Name(step_id.clone().into()),
                                    motion::enter(motion::DUR_POPOVER),
                                    |this, p| this.opacity(p).relative().top(px((1.0 - p) * 8.0)),
                                )
                                .child(match step {
                                    SetupStep::Language => language_step(app, cx),
                                    SetupStep::Formats => formats_step(app, cx),
                                    SetupStep::AsrModel => asr_step(app, cx),
                                    SetupStep::AlignerModel => aligner_step(app, cx),
                                    SetupStep::Download => download_step(app, cx),
                                    SetupStep::Done => done_step(app, cx),
                                }),
                        ),
                ),
        );

    let mut root = div()
        .id("setup-root")
        .relative()
        .track_focus(&app.focus)
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .bg(ink.bg)
        .text_color(ink.fg)
        .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
            if ev.keystroke.key.eq_ignore_ascii_case("escape") {
                this.setup_escape(window, cx);
                cx.stop_propagation();
            }
        }));

    if let Some(notice) = app
        .notice
        .as_ref()
        .filter(|n| matches!(n.kind, NoticeKind::Warn | NoticeKind::Error) && !n.is_blocked())
    {
        root = root.child(notice_bar(notice, app.ui_lang(), &ink));
    }
    root.child(body)
        .child(footer(app, step, &ink, window, cx))
        .into_any_element()
}

fn notice_bar(notice: &Notice, lang: oneasr_core::i18n::UiLang, ink: &Ink) -> impl IntoElement {
    let (icon, color) = match notice.kind {
        NoticeKind::Warn => (IconName::TriangleAlert, ink.warn),
        NoticeKind::Error => (IconName::CircleX, ink.danger),
        _ => (IconName::Info, ink.muted),
    };
    div()
        .id("setup-notice")
        .test_support()
        .w_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .px(px(space::S6))
        .py(px(space::S3))
        .bg(if notice.kind == NoticeKind::Error {
            ink.danger_soft
        } else {
            ink.warn_soft
        })
        .border_b_1()
        .border_color(ink.border)
        .child(Icon::new(icon).small().text_color(color))
        .child(
            div()
                .min_w_0()
                .text_size(px(fs::META))
                .text_color(color)
                .child(notice.message(lang)),
        )
}

fn footer(
    app: &OneAsrApp,
    step: SetupStep,
    ink: &Ink,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let needs_aligner = app.setup.as_ref().is_none_or(SetupState::needs_aligner);
    let visible = app
        .setup
        .as_ref()
        .map(SetupState::visible_steps)
        .unwrap_or_else(|| vec![step]);
    let current_ix = visible.iter().position(|&s| s == step).unwrap_or(0);

    let back =
        if let Some(prev) = step.prev_for(needs_aligner) {
            btn::ghost("setup-back")
                .label(t(L::SETUP_BACK))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.setup_go(prev, window, cx)
                }))
                .into_any_element()
        } else {
            btn::ghost("setup-skip")
                .label(t(L::SETUP_SKIP))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.setup_finish_to(None, window, cx)
                }))
                .into_any_element()
        };

    let now = cx.background_executor().now();
    let mut pill_running = false;
    let mut dots = div().flex().items_center().gap(px(space::S2));
    for ix in 0..visible.len() {
        let target = if ix == current_ix { 22.0 } else { 6.0 };
        let state = window.use_keyed_state(
            ElementId::Name(format!("setup-step-pill-{ix}").into()),
            cx,
            |_, _| {
                motion::Spring::new(
                    if ix == current_ix { 22.0 } else { 6.0 },
                    now,
                    motion::SPRING_SNAPPY,
                )
            },
        );
        if (state.read(cx).value(now) - target).abs() > 5e-4
            || state.read(cx).velocity(now).abs() > 5e-3
        {
            state.update(cx, |spring, _| spring.retarget(target, now));
        }
        let width = state.read(cx).value(now);
        pill_running |= state.read(cx).is_running(now);
        dots = dots.child(
            div()
                .w(px(width))
                .h(px(6.0))
                .rounded(px(3.0))
                .bg(if ix == current_ix {
                    ink.accent
                } else {
                    ink.border
                }),
        );
    }
    if pill_running {
        window.request_animation_frame();
    }

    let right = match step {
        SetupStep::Language | SetupStep::Formats => btn::primary("setup-next")
            .label(t(L::SETUP_NEXT))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.setup_next(window, cx)))
            .into_any_element(),
        SetupStep::AsrModel if needs_aligner => btn::primary("setup-next")
            .label(t(L::SETUP_NEXT))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.setup_next(window, cx)))
            .into_any_element(),
        SetupStep::AsrModel | SetupStep::AlignerModel => btn::primary("setup-next")
            .label(t(L::SETUP_NEXT))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.setup_commit_then_next(window, cx)
            }))
            .into_any_element(),
        SetupStep::Download => download_footer_action(app, cx),
        SetupStep::Done => done_footer_action(app, cx),
    };

    div()
        .w_full()
        .flex_shrink_0()
        .flex()
        .justify_center()
        .border_t_1()
        .border_color(ink.border)
        .bg(ink.surface)
        .child(
            div()
                .w_full()
                .max_w(px(820.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(space::S4))
                .px(px(space::S2))
                .py(px(space::S4))
                .child(back)
                .child(dots)
                .child(right),
        )
}

fn download_footer_action(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let Some(setup) = app.setup.as_ref() else {
        return div().into_any_element();
    };
    let required = setup.required_models();
    let any_downloading = required.iter().any(|id| app.is_downloading(id.as_str()));
    let miss: Vec<ModelId> = required
        .iter()
        .copied()
        .filter(|id| !app.model_ready(*id))
        .collect();
    let total: u64 = miss
        .iter()
        .map(|id| oneasr_core::model::model_total_bytes(*id))
        .sum();

    if any_downloading {
        return div()
            .flex()
            .items_center()
            .gap(px(space::S3))
            .child(
                btn::ghost("setup-download-later")
                    .label(t(L::SETUP_BACKGROUND))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.setup_finish_to(Some(crate::ui::Screen::Queue), window, cx)
                    })),
            )
            .child(
                btn::primary("setup-downloading")
                    .label(t(L::SETUP_DOWNLOADING))
                    .disabled(true),
            )
            .into_any_element();
    }

    if miss.is_empty() {
        return btn::primary("setup-next")
            .label(t(L::SETUP_NEXT))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.setup_go(SetupStep::Done, window, cx)
            }))
            .into_any_element();
    }

    let label = i18n::setup_download_models(&i18n::format_size(total));
    div()
        .flex()
        .items_center()
        .gap(px(space::S3))
        .child(
            btn::ghost("setup-download-later")
                .label(t(L::SETUP_LATER))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.setup_go(SetupStep::Done, window, cx)
                })),
        )
        .child(
            btn::primary("setup-download")
                .icon(IconName::Download)
                .label(label)
                .on_click(
                    cx.listener(|this, _: &ClickEvent, _, cx| this.setup_download_required(cx)),
                ),
        )
        .into_any_element()
}

fn done_footer_action(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let all_ready = app
        .setup
        .as_ref()
        .is_some_and(|s| s.required_models().iter().all(|id| app.model_ready(*id)));
    if all_ready {
        return btn::primary("setup-enter")
            .label(t(L::SETUP_ENTER))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.setup_finish_to(Some(crate::ui::Screen::Queue), window, cx)
            }))
            .into_any_element();
    }
    div()
        .flex()
        .items_center()
        .gap(px(space::S3))
        .child(
            btn::ghost("setup-enter")
                .label(t(L::SETUP_ENTER))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.setup_finish_to(Some(crate::ui::Screen::Queue), window, cx)
                })),
        )
        .child(
            btn::primary("setup-go-models")
                .icon(IconName::Boxes)
                .label(t(L::SETUP_GO_MODELS))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.setup_finish_to(Some(crate::ui::Screen::Models), window, cx)
                })),
        )
        .into_any_element()
}

fn step_head(title: &'static str, hint: &'static str, ink: &Ink) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(space::S2))
        .child(
            div()
                .text_size(px(fs::PAGE))
                .font_weight(FontWeight(650.0))
                .text_color(ink.fg)
                .child(title),
        )
        .child(
            div()
                .max_w(px(640.0))
                .text_center()
                .text_size(px(fs::BODY))
                .line_height(crate::design::line_body())
                .text_color(ink.muted)
                .child(hint),
        )
}

pub(crate) const QUICK_LANGUAGES: [&str; 5] =
    [oneasr_core::lang::LANG_AUTO, "zh", "en", "ja", "ko"];

pub(crate) fn more_languages() -> oneasr_core::AvailableLanguages {
    oneasr_core::AvailableLanguages {
        ids: oneasr_core::lang::ALL_LANGUAGES
            .iter()
            .map(|lang| lang.id)
            .filter(|id| !QUICK_LANGUAGES.contains(id))
            .collect(),
        supports_auto: false,
    }
}

fn language_step(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let ui = oneasr_core::i18n::ui_lang();
    let current = app
        .setup
        .as_ref()
        .map(|s| s.language.as_str())
        .unwrap_or(oneasr_core::lang::LANG_AUTO)
        .to_owned();
    let label = i18n::source_language_label(&current, ui);
    let tip = i18n::queue_language(&label);

    let mut grid = div()
        .w_full()
        .max_w(px(720.0))
        .flex()
        .flex_wrap()
        .justify_center()
        .gap(px(space::S3));
    for id in QUICK_LANGUAGES {
        grid = grid.child(language_choice_card(id, current.as_str(), ui, &ink, cx));
    }

    let native = !QUICK_LANGUAGES.contains(&current.as_str());
    let trigger = crate::ui::dropdown_button(
        &ink,
        Button::new("setup-lang")
            .outline()
            .h(px(size::CONTROL_FIELD))
            .w_full()
            .icon(IconName::Languages)
            .label(if native {
                label.clone()
            } else {
                t(L::SETUP_LANG_PICK_OTHER).to_owned()
            })
            .accessibility_label(tip.clone())
            .tooltip(tip),
    );
    let picker = crate::ui::lang_picker::language_popover_flat(
        app,
        "setup".to_owned(),
        more_languages(),
        &current,
        false,
        trigger,
        OneAsrApp::setup_set_language,
        None,
        cx,
    );
    grid = grid.child(
        div()
            .w(px(228.0))
            .h(px(86.0))
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(space::S2))
            .px(px(space::S3))
            .rounded(px(radius::CARD))
            .border_1()
            .border_color(if native { ink.accent } else { ink.border })
            .bg(if native { ink.accent_soft } else { ink.surface })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(space::S2))
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(fs::BODY))
                            .font_weight(FontWeight(500.0))
                            .text_color(ink.fg)
                            .child(t(L::SETUP_LANG_MORE)),
                    )
                    .when(native, |this| {
                        this.child(Icon::new(IconName::Check).small().text_color(ink.accent))
                    }),
            )
            .child(picker),
    );

    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(space::S5))
        .child(step_head(
            t(L::SETUP_LANG_TITLE),
            t(L::SETUP_LANG_HINT),
            &ink,
        ))
        .child(grid)
        .into_any_element()
}

fn language_choice_card(
    id: &'static str,
    current: &str,
    ui: oneasr_core::i18n::UiLang,
    ink: &Ink,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let selected = id == current;
    let caption = if id == oneasr_core::lang::LANG_AUTO {
        t(L::SETUP_LANG_AUTO_HINT)
    } else {
        t(L::SETUP_LANG_QUICK_HINT)
    };
    div()
        .id(ElementId::Name(format!("setup-lang-{id}").into()))
        .test_support()
        .w(px(228.0))
        .h(px(86.0))
        .flex()
        .flex_col()
        .justify_center()
        .gap(px(space::S2))
        .px(px(space::S3))
        .rounded(px(radius::CARD))
        .border_1()
        .border_color(if selected { ink.accent } else { ink.border })
        .bg(if selected {
            ink.accent_soft
        } else {
            ink.surface
        })
        .role(Role::RadioButton)
        .aria_selected(selected)
        .hover(|style| style.bg(if selected { ink.accent_soft } else { ink.hover }))
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.setup_set_language(id, cx);
        }))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(space::S2))
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(fs::BODY))
                        .font_weight(FontWeight(if selected { 600.0 } else { 500.0 }))
                        .text_color(ink.fg)
                        .child(i18n::source_language_label(id, ui)),
                )
                .when(selected, |this| {
                    this.child(Icon::new(IconName::Check).small().text_color(ink.accent))
                }),
        )
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .child(caption),
        )
        .into_any_element()
}

fn formats_step(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let (srt, txt, vtt, ass) = app
        .setup
        .as_ref()
        .map(|s| (s.output_srt, s.output_txt, s.output_vtt, s.output_ass))
        .unwrap_or((true, false, false, false));
    let cards = div()
        .flex()
        .flex_wrap()
        .justify_center()
        .gap(px(space::S4))
        .child(format_card(
            "srt",
            t(L::SETUP_FMT_SRT),
            t(L::SETUP_FMT_SRT_DESC),
            srt,
            &ink,
            cx.listener(|this, on: &bool, _, cx| this.setup_set_format("srt", *on, cx)),
        ))
        .child(format_card(
            "vtt",
            t(L::SETUP_FMT_VTT),
            t(L::SETUP_FMT_VTT_DESC),
            vtt,
            &ink,
            cx.listener(|this, on: &bool, _, cx| this.setup_set_format("vtt", *on, cx)),
        ))
        .child(format_card(
            "ass",
            t(L::SETUP_FMT_ASS),
            t(L::SETUP_FMT_ASS_DESC),
            ass,
            &ink,
            cx.listener(|this, on: &bool, _, cx| this.setup_set_format("ass", *on, cx)),
        ))
        .child(format_card(
            "txt",
            t(L::SETUP_FMT_TXT),
            t(L::SETUP_FMT_TXT_DESC),
            txt,
            &ink,
            cx.listener(|this, on: &bool, _, cx| this.setup_set_format("txt", *on, cx)),
        ));
    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(space::S6))
        .child(step_head(t(L::SETUP_FMT_TITLE), t(L::SETUP_FMT_HINT), &ink))
        .child(cards)
        .into_any_element()
}

const ASR_CARD_W: f32 = 404.0;
const MODEL_CARD_H: f32 = 148.0;
const MODEL_OPTIONS_SLOT_H: f32 = 140.0;

fn asr_step(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let Some(setup) = app.setup.as_ref() else {
        return div().into_any_element();
    };
    let recommended = setup.recommended_asr();
    let mut cards = div()
        .w_full()
        .max_w(px(820.0))
        .flex()
        .flex_wrap()
        .justify_center()
        .gap(px(space::S3));
    for base in ModelId::ASR_CHOICES {
        let effective = base.with_quant(setup.asr_quantized);
        let selected = setup.asr_base == base;
        let desc = match base {
            ModelId::Qwen3Asr06B => t(L::SETUP_ASR_06B_DESC),
            ModelId::Qwen3Asr17B => t(L::SETUP_ASR_17B_DESC),
            ModelId::FluidSpeechPro => t(L::SETUP_ASR_FLUID_DESC),
            ModelId::SenseVoiceSmall => t(L::SETUP_ASR_SENSEVOICE_DESC),
            ModelId::Qwen3Asr06BInt8
            | ModelId::Qwen3Asr17BInt8
            | ModelId::QwenAlignUltra
            | ModelId::OmniAsrCtc300M => t(L::SETUP_ASR_17B_DESC),
        };
        cards = cards.child(model_choice_card(
            base,
            effective,
            selected,
            base == recommended,
            app.model_ready(effective),
            desc,
            ASR_CARD_W,
            &ink,
            OneAsrApp::setup_set_asr,
            cx,
        ));
    }

    let options_panel: AnyElement = if setup.asr_base.has_native_timestamps() {
        div()
            .w_full()
            .max_w(px(820.0))
            .flex()
            .flex_col()
            .gap(px(space::S3))
            .p(px(space::S4))
            .rounded(px(radius::CARD))
            .border_1()
            .border_color(ink.border)
            .bg(ink.surface)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(space::S4))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(space::S1))
                            .child(
                                div()
                                    .text_size(px(fs::BODY))
                                    .text_color(ink.fg)
                                    .child(t(L::MODELS_FLUID_NATIVE_TS)),
                            )
                            .child(
                                div()
                                    .text_size(px(fs::META))
                                    .text_color(ink.muted)
                                    .child(t(L::MODELS_FLUID_NATIVE_TS_HINT)),
                            ),
                    )
                    .child(
                        Switch::new("setup-fluid-native-ts")
                            .checked(setup.fluid_native_timestamps)
                            .accessibility_label(t(L::MODELS_FLUID_NATIVE_TS))
                            .on_change(cx.listener(|this, on: &bool, _, cx| {
                                this.setup_set_fluid_native_timestamps(*on, cx)
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(space::S4))
                    .pt(px(space::S3))
                    .border_t_1()
                    .border_color(ink.border)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(space::S1))
                            .child(
                                div()
                                    .text_size(px(fs::BODY))
                                    .text_color(ink.fg)
                                    .child(t(L::MODELS_FLUID_CLEAN)),
                            )
                            .child(
                                div()
                                    .text_size(px(fs::META))
                                    .text_color(ink.muted)
                                    .child(t(L::MODELS_FLUID_CLEAN_HINT)),
                            ),
                    )
                    .child(
                        Switch::new("setup-fluid-clean")
                            .checked(setup.fluid_clean_mode)
                            .accessibility_label(t(L::MODELS_FLUID_CLEAN))
                            .on_change(cx.listener(|this, on: &bool, _, cx| {
                                this.setup_set_fluid_clean_mode(*on, cx)
                            })),
                    ),
            )
            .into_any_element()
    } else if setup.asr_base.has_quantized() {
        div()
            .w_full()
            .max_w(px(820.0))
            .p(px(space::S4))
            .rounded(px(radius::CARD))
            .border_1()
            .border_color(ink.border)
            .bg(ink.surface)
            .child(quant_switch(setup, &ink, cx))
            .into_any_element()
    } else {
        div()
            .w_full()
            .flex()
            .justify_center()
            .pt(px(space::S4))
            .text_size(px(fs::META))
            .text_color(ink.muted)
            .child(t(L::SETUP_ASR_NO_OPTIONS))
            .into_any_element()
    };

    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(space::S6))
        .child(step_head(t(L::SETUP_ASR_TITLE), t(L::SETUP_ASR_HINT), &ink))
        .child(cards)
        .child(
            div()
                .w_full()
                .max_w(px(820.0))
                .h(px(MODEL_OPTIONS_SLOT_H))
                .flex()
                .flex_col()
                .items_start()
                .child(options_panel),
        )
        .into_any_element()
}

fn quant_switch(setup: &SetupState, ink: &Ink, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let base = setup.asr_base;
    let fp16 = oneasr_core::model::model_total_bytes(base);
    let int8 = oneasr_core::model::model_total_bytes(base.with_quant(true));
    let hint = i18n::setup_quant_hint(&i18n::format_size(fp16), &i18n::format_size(int8));
    div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(space::S3))
        .child(
            div()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.fg)
                        .child(t(L::SETUP_QUANT)),
                )
                .child(
                    div()
                        .max_w(px(520.0))
                        .text_size(px(fs::META))
                        .line_height(crate::design::line_meta())
                        .text_color(ink.muted)
                        .child(hint),
                ),
        )
        .child(
            Switch::new("setup-quant")
                .checked(setup.asr_quantized)
                .accessibility_label(t(L::SETUP_QUANT))
                .on_change(cx.listener(|this, on: &bool, _, cx| this.setup_set_quant(*on, cx))),
        )
        .into_any_element()
}

const ALIGN_CARD_W: f32 = 322.0;

fn aligner_step(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let Some(setup) = app.setup.as_ref() else {
        return div().into_any_element();
    };
    let recommended = setup.recommended_aligner();
    let order = [ModelId::QwenAlignUltra, ModelId::OmniAsrCtc300M];
    let mut cards = div()
        .w_full()
        .max_w(px(660.0))
        .flex()
        .flex_wrap()
        .justify_center()
        .gap(px(space::S4));
    for id in order {
        let desc = if id == ModelId::QwenAlignUltra {
            t(L::SETUP_ALIGN_QWEN_DESC)
        } else {
            t(L::SETUP_ALIGN_CTC_DESC)
        };
        cards = cards.child(model_choice_card(
            id,
            id,
            setup.aligner == id,
            id == recommended,
            app.model_ready(id),
            desc,
            ALIGN_CARD_W,
            &ink,
            OneAsrApp::setup_set_aligner,
            cx,
        ));
    }
    let hint = if setup.needs_aligner() {
        t(L::SETUP_ALIGN_HINT)
    } else {
        t(L::SETUP_ALIGN_HINT_TXT_ONLY)
    };
    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(space::S6))
        .child(step_head(t(L::SETUP_ALIGN_TITLE), hint, &ink))
        .child(cards)
        .into_any_element()
}

fn download_step(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let Some(setup) = app.setup.as_ref() else {
        return div().into_any_element();
    };
    let needs = setup.needs_aligner();
    let asr = setup.effective_asr();
    let mut rows = div()
        .w_full()
        .max_w(px(680.0))
        .flex()
        .flex_col()
        .gap(px(space::S3));
    rows = rows.child(download_row(asr, ModelKind::Asr, true, app, &ink, cx));
    if needs {
        rows = rows.child(download_row(
            setup.aligner,
            ModelKind::Align,
            true,
            app,
            &ink,
            cx,
        ));
    }

    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(space::S6))
        .child(step_head(
            t(L::SETUP_DOWNLOAD_TITLE),
            t(L::SETUP_DOWNLOAD_HINT),
            &ink,
        ))
        .child(rows)
        .into_any_element()
}

fn done_step(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let Some(setup) = app.setup.as_ref() else {
        return div().into_any_element();
    };
    let all_ready = setup
        .required_models()
        .iter()
        .all(|id| app.model_ready(*id));
    let (title, hint) = if all_ready {
        (t(L::SETUP_DONE_READY_TITLE), t(L::SETUP_DONE_READY_HINT))
    } else {
        (t(L::SETUP_DONE_SAVED_TITLE), t(L::SETUP_DONE_SAVED_HINT))
    };
    let align_text = if setup.needs_aligner() {
        setup.aligner.label(oneasr_core::i18n::ui_lang()).to_owned()
    } else if setup.uses_native_timestamps() {
        setup
            .effective_asr()
            .label(oneasr_core::i18n::ui_lang())
            .to_owned()
    } else {
        t(L::SETUP_NOT_NEEDED).to_owned()
    };
    let formats = setup
        .output_srt
        .then_some("SRT")
        .into_iter()
        .chain(setup.output_ass.then_some("ASS"))
        .chain(setup.output_txt.then_some("TXT"))
        .chain(setup.output_vtt.then_some("VTT"))
        .chain(setup.output_json.then_some("JSON"))
        .collect::<Vec<_>>()
        .join("/");
    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(space::S6))
        .child(
            div()
                .w(px(72.0))
                .h(px(72.0))
                .rounded(px(36.0))
                .bg(ink.accent_soft)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Icon::new(if all_ready {
                        IconName::CircleCheck
                    } else {
                        IconName::Check
                    })
                    .with_size(Size::Size(px(32.0)))
                    .text_color(ink.accent),
                ),
        )
        .child(step_head(title, hint, &ink))
        .child(
            div()
                .w_full()
                .max_w(px(520.0))
                .flex()
                .flex_col()
                .rounded(px(radius::CARD))
                .border_1()
                .border_color(ink.border)
                .bg(ink.surface)
                .px(px(space::S4))
                .child(summary_row(
                    t(L::SETUP_STEP_NAME_LANGUAGE),
                    i18n::source_language_label(&setup.language, oneasr_core::i18n::ui_lang()),
                    &ink,
                ))
                .child(summary_row(t(L::SETUP_STEP_NAME_FORMATS), formats, &ink))
                .child(summary_row(
                    t(L::SETUP_STEP_NAME_ASR),
                    setup
                        .effective_asr()
                        .label(oneasr_core::i18n::ui_lang())
                        .to_owned(),
                    &ink,
                ))
                .child(summary_row(t(L::SETUP_STEP_NAME_ALIGNER), align_text, &ink)),
        )
        .into_any_element()
}

fn summary_row(label: &str, value: String, ink: &Ink) -> Div {
    div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(space::S4))
        .py(px(space::S2))
        .border_b_1()
        .border_color(ink.border)
        .child(
            div()
                .flex_shrink_0()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(label.to_owned()),
        )
        .child(
            div()
                .min_w_0()
                .text_right()
                .text_size(px(fs::BODY))
                .text_color(ink.fg)
                .child(value),
        )
}

fn format_card(
    id: &str,
    title: &'static str,
    desc: &'static str,
    checked: bool,
    ink: &Ink,
    handler: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let check = Checkbox::new(ElementId::Name(format!("setup-fmt-{id}").into()))
        .checked(checked)
        .label(title);
    div()
        .id(ElementId::Name(format!("setup-fmt-card-{id}").into()))
        .w(px(220.0))
        .flex()
        .flex_col()
        .gap(px(space::S3))
        .p(px(space::S4))
        .rounded(px(radius::PANEL))
        .border_1()
        .border_color(if checked { ink.accent } else { ink.border })
        .bg(if checked {
            ink.accent_soft
        } else {
            ink.surface
        })
        .hover(|style| style.bg(if checked { ink.accent_soft } else { ink.hover }))
        .on_click(move |_, window, cx| handler(&!checked, window, cx))
        .child(check)
        .child(
            div()
                .text_size(px(fs::META))
                .line_height(crate::design::line_meta())
                .text_color(ink.muted)
                .child(desc),
        )
}

#[allow(clippy::too_many_arguments)]
fn model_choice_card(
    base: ModelId,
    effective: ModelId,
    selected: bool,
    recommended: bool,
    ready: bool,
    desc: &'static str,
    width: f32,
    ink: &Ink,
    on_pick: fn(&mut OneAsrApp, ModelId, &mut Context<OneAsrApp>),
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let label = effective.label(oneasr_core::i18n::ui_lang());
    let size = i18n::format_size(oneasr_core::model::model_total_bytes(effective));
    let border = if selected { ink.accent } else { ink.border };
    let bg = if selected {
        ink.accent_soft
    } else {
        ink.surface
    };
    let id = ElementId::Name(format!("setup-model-{}", base.as_str()).into());
    let aria = format!("{label} · {size}");

    let pill = |text: &str, selected: bool| {
        div()
            .px(px(space::S2))
            .py(px(space::S1))
            .rounded(px(radius::PILL))
            .bg(if selected { ink.accent } else { ink.hover })
            .text_color(if selected { ink.on_accent } else { ink.muted })
            .text_size(px(fs::META))
            .whitespace_nowrap()
            .child(text.to_owned())
    };

    div()
        .id(id)
        .test_support()
        .w(px(width))
        .h(px(MODEL_CARD_H))
        .flex()
        .flex_col()
        .justify_between()
        .gap(px(space::S2))
        .p(px(space::S4))
        .rounded(px(radius::PANEL))
        .border_2()
        .border_color(border)
        .bg(bg)
        .hover(|style| style.bg(if selected { ink.accent_soft } else { ink.hover }))
        .role(Role::RadioButton)
        .aria_label(aria)
        .aria_selected(selected)
        .tab_index(0)
        .focus_visible(|style| style.border_color(ink.accent))
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| on_pick(this, base, cx)))
        .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, _, cx| {
            if ev.keystroke.key == "enter" || ev.keystroke.key == " " {
                on_pick(this, base, cx);
                cx.stop_propagation();
            }
        }))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(space::S2))
                .child(
                    div()
                        .id(ElementId::Name(
                            format!("setup-model-head-{}", base.as_str()).into(),
                        ))
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(space::S2))
                        .test_support()
                        .child(
                            div()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(fs::CARD_TITLE))
                                .font_weight(FontWeight(600.0))
                                .text_color(ink.fg)
                                .child(label),
                        )
                        .child(if selected {
                            pill(t(L::SETUP_SELECTED), true)
                        } else if recommended {
                            pill(t(L::SETUP_RECOMMENDED), false)
                        } else {
                            pill(" ", false).invisible()
                        }),
                )
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .font_features(crate::design::tabular())
                        .child(size),
                )
                .child(
                    div()
                        .text_size(px(fs::META))
                        .line_height(crate::design::line_meta())
                        .text_color(ink.muted)
                        .child(desc),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S1))
                .text_size(px(fs::META))
                .text_color(if ready { ink.success } else { ink.warn })
                .child(
                    Icon::new(if ready {
                        IconName::CircleCheck
                    } else {
                        IconName::Download
                    })
                    .xsmall(),
                )
                .child(t(if ready {
                    L::SETUP_READY
                } else {
                    L::SETUP_NOT_DOWNLOADED
                })),
        )
        .into_any_element()
}

fn download_row(
    id: ModelId,
    kind: ModelKind,
    required: bool,
    app: &OneAsrApp,
    ink: &Ink,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let key = id.as_str().to_owned();
    let label = id.label(oneasr_core::i18n::ui_lang());
    let size = i18n::format_size(oneasr_core::model::model_total_bytes(id));
    let ready = app.model_ready(id);
    let pct = app.download_percent(&key);
    let error = app.setup.as_ref().and_then(|s| s.errors.get(&key)).cloned();

    let role = t(if kind == ModelKind::Asr {
        L::SETUP_ROLE_ASR
    } else {
        L::SETUP_ROLE_ALIGN
    });
    let status = if !required {
        div()
            .text_size(px(fs::META))
            .text_color(ink.faint)
            .child(t(L::SETUP_NOT_NEEDED))
    } else if let Some(pct) = pct {
        div()
            .flex()
            .items_center()
            .gap(px(space::S2))
            .child(
                Progress::new(ElementId::Name(format!("setup-prog-{key}").into()))
                    .value(crate::ui::progress_percent(pct))
                    .w(px(160.0)),
            )
            .child(
                div()
                    .text_size(px(fs::META))
                    .text_color(ink.muted)
                    .font_features(crate::design::tabular())
                    .child(format!("{pct}%")),
            )
    } else if ready {
        div()
            .flex()
            .items_center()
            .gap(px(space::S1))
            .text_size(px(fs::META))
            .text_color(ink.success)
            .child(Icon::new(IconName::CircleCheck).xsmall())
            .child(t(L::SETUP_READY))
    } else if let Some(error) = error {
        div()
            .flex()
            .items_center()
            .gap(px(space::S1))
            .text_size(px(fs::META))
            .text_color(ink.danger)
            .child(Icon::new(IconName::CircleX).xsmall())
            .child(error)
    } else {
        div()
            .text_size(px(fs::META))
            .text_color(ink.warn)
            .child(t(L::SETUP_NOT_DOWNLOADED))
    };

    let action: AnyElement = if !required {
        div().into_any_element()
    } else if pct.is_some() {
        btn::ghost(ElementId::Name(format!("setup-cancel-{key}").into()))
            .small()
            .icon(IconName::X)
            .accessibility_label(t(L::SETUP_CANCEL))
            .tooltip(t(L::SETUP_CANCEL))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.setup_cancel_download_by_key(&key, cx)
            }))
            .into_any_element()
    } else if ready {
        div().into_any_element()
    } else {
        let retry = app
            .setup
            .as_ref()
            .is_some_and(|s| s.errors.contains_key(&key));
        let dl_tip = if retry {
            t(L::SETUP_RETRY)
        } else {
            t(L::SETUP_DOWNLOAD)
        };
        div()
            .flex()
            .items_center()
            .gap(px(space::S1))
            .child(
                btn::ghost(ElementId::Name(format!("setup-dir-{key}").into()))
                    .small()
                    .icon(IconName::FolderOpen)
                    .accessibility_label(t(L::SETUP_PICK_DIR_TIP))
                    .tooltip(t(L::SETUP_PICK_DIR_TIP))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.pick_dir(DirTarget::Model(id), cx)
                    })),
            )
            .child(
                btn::ghost(ElementId::Name(format!("setup-dl-{key}").into()))
                    .small()
                    .icon(IconName::Download)
                    .accessibility_label(dl_tip)
                    .tooltip(dl_tip)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.download_model_id(id, cx)
                    })),
            )
            .into_any_element()
    };

    div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(space::S4))
        .p(px(space::S4))
        .rounded(px(radius::CARD))
        .border_1()
        .border_color(ink.border)
        .bg(ink.surface)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(space::S1))
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.faint)
                        .child(role),
                )
                .child(
                    div()
                        .text_size(px(fs::CARD_TITLE))
                        .font_weight(FontWeight(600.0))
                        .text_color(ink.fg)
                        .child(label),
                )
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .child(size),
                )
                .child(status),
        )
        .child(action)
}

#[cfg(test)]
mod tests {
    use super::{SetupState, SetupStep};
    use oneasr_core::ModelId;
    use oneasr_core::settings::Settings;

    fn state() -> SetupState {
        SetupState::from_settings(&Settings::default())
    }

    #[test]
    fn pure_txt_needs_no_aligner() {
        let mut s = state();
        assert!(s.needs_aligner(), "默认 SRT 需要时间轴模型");
        s.output_srt = false;
        s.output_ass = false;
        s.output_txt = true;
        assert!(!s.needs_aligner());
        assert_eq!(s.required_models(), vec![s.effective_asr()]);
    }

    #[test]
    fn quantization_switches_the_effective_model() {
        let mut s = state();
        s.asr_base = ModelId::Qwen3Asr06B;
        s.asr_quantized = false;
        assert_eq!(s.effective_asr(), ModelId::Qwen3Asr06B);
        s.asr_quantized = true;
        assert_eq!(s.effective_asr(), ModelId::Qwen3Asr06BInt8);
    }

    #[test]
    fn required_models_includes_aligner_for_timed_output() {
        let s = state();
        assert_eq!(s.required_models(), vec![s.effective_asr(), s.aligner]);
    }

    #[test]
    fn setup_steps_are_contiguous() {
        assert_eq!(SetupStep::Language.next(), Some(SetupStep::Formats));
        assert_eq!(SetupStep::AlignerModel.next(), Some(SetupStep::Download));
        assert_eq!(SetupStep::Download.next(), Some(SetupStep::Done));
        assert_eq!(SetupStep::Done.next(), None);
        assert_eq!(SetupStep::Language.prev(), None);
        assert_eq!(SetupStep::Done.prev(), Some(SetupStep::Download));
    }

    #[test]
    fn european_languages_and_auto_recommend_fluid_speech_pro() {
        for lang in ["en", "fr", "de", "nl", "pl", "uk", "auto"] {
            assert_eq!(
                super::recommended_asr_for_language(lang),
                ModelId::FluidSpeechPro,
                "{lang} 应推荐 Fluid Speech Pro"
            );
        }
        for lang in ["zh", "yue", "ja", "ko"] {
            assert_eq!(
                super::recommended_asr_for_language(lang),
                ModelId::Qwen3Asr06B,
                "{lang} 应推荐 Qwen3-ASR 0.6B"
            );
        }
    }

    #[test]
    fn languages_outside_the_aligner_eleven_recommend_qwen_plus_ctc() {
        for lang in ["th", "vi", "ar", "id", "hi"] {
            assert_eq!(
                super::recommended_asr_for_language(lang),
                ModelId::Qwen3Asr06B,
                "{lang} 应推荐 Qwen3-ASR 0.6B"
            );
            assert_eq!(
                super::recommended_aligner_for(ModelId::Qwen3Asr06B, lang),
                ModelId::OmniAsrCtc300M,
                "{lang} 应推荐 omniASR-CTC 300M"
            );
        }

        for lang in ["zh", "en", "ja", "ko", "fr", "ru"] {
            assert_eq!(
                super::recommended_aligner_for(ModelId::Qwen3Asr06B, lang),
                ModelId::QwenAlignUltra,
                "{lang} 仍用 ForcedAligner Ultra"
            );
        }

        assert_eq!(
            super::recommended_aligner_for(ModelId::FluidSpeechPro, "nl"),
            ModelId::OmniAsrCtc300M
        );
        assert_eq!(
            super::recommended_aligner_for(ModelId::FluidSpeechPro, "de"),
            ModelId::QwenAlignUltra
        );

        let mut s = state();
        s.language = "th".into();
        s.asr_base = super::recommended_asr_for_language(&s.language);
        assert_eq!(s.recommended_asr(), ModelId::Qwen3Asr06B);
        assert_eq!(s.recommended_aligner(), ModelId::OmniAsrCtc300M);
        assert!(s.needs_aligner(), "出字幕就要一个时间轴模型");
    }

    #[test]
    fn the_language_picker_offers_every_registered_language() {
        let more = super::more_languages();
        assert!(!more.supports_auto, "快捷卡已经提供自动识别");
        assert_eq!(more.ids.len(), 35, "39 种语种去掉 4 种快捷卡");
        for id in super::QUICK_LANGUAGES {
            assert!(!more.ids.contains(&id), "{id} 不该在「更多语言」里重复");
        }
        assert_eq!(super::QUICK_LANGUAGES.len(), 5);
        assert_eq!(oneasr_core::lang::ALL_LANGUAGES.len(), 39);
        for lang in oneasr_core::lang::ALL_LANGUAGES {
            let covered = super::QUICK_LANGUAGES.contains(&lang.id) || more.ids.contains(&lang.id);
            assert!(covered, "{} 不在可选语种里", lang.id);
        }
    }

    #[test]
    fn fluid_native_timestamps_skips_aligner_step_symmetrically() {
        let mut s = state();
        s.asr_base = ModelId::FluidSpeechPro;
        s.output_srt = true;
        s.fluid_native_timestamps = true;
        assert!(!s.needs_aligner(), "Fluid 开自带时间轴时不需要时间轴模型");
        assert_eq!(s.required_models(), vec![ModelId::FluidSpeechPro]);
        assert_eq!(
            SetupStep::AsrModel.next_for(s.needs_aligner()),
            Some(SetupStep::Download)
        );
        assert_eq!(
            SetupStep::Download.prev_for(s.needs_aligner()),
            Some(SetupStep::AsrModel)
        );
        assert_eq!(s.visible_steps().len(), 5);

        s.fluid_native_timestamps = false;
        assert!(s.needs_aligner(), "Fluid 关自带时间轴后必须进时间轴步骤");
        assert_eq!(
            SetupStep::AsrModel.next_for(s.needs_aligner()),
            Some(SetupStep::AlignerModel)
        );
        assert_eq!(
            SetupStep::Download.prev_for(s.needs_aligner()),
            Some(SetupStep::AlignerModel)
        );
        assert_eq!(s.visible_steps().len(), 6);
    }
}

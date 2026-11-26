//! 首启向导：语言 → 字幕格式 → 转写模型 → 时间轴模型 → 下载 → 完成。
//!
//! 草稿与状态机都在 `SetupState`：第 1–4 步纯内存，第 4 步进第 5 步时统一落盘，
//! 下载直接复用 app 层的 `downloading` / `Msg::DownloadDone`，不另起一套。

use std::collections::BTreeMap;

use gpui_kit::assets::IconName;

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable, Icon, Sizable, Size};
use gpui_kit::*;

use oneasr_core::i18n::Str;
use oneasr_core::settings::Settings;
use oneasr_core::{ModelId, ModelKind};

use crate::app::{DirTarget, Notice, NoticeKind, OneAsrApp};
use crate::design::tokens::{fs, radius, space};
use crate::design::{Ink, ink};
use crate::i18n::{self, L, t};
use crate::ui::btn;

// ---------------------------------------------------------------------------
// 状态
// ---------------------------------------------------------------------------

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
    fn index(self) -> usize {
        match self {
            SetupStep::Language => 0,
            SetupStep::Formats => 1,
            SetupStep::AsrModel => 2,
            SetupStep::AlignerModel => 3,
            SetupStep::Download => 4,
            SetupStep::Done => 5,
        }
    }

    pub(crate) fn next(self) -> Option<Self> {
        match self {
            SetupStep::Language => Some(SetupStep::Formats),
            SetupStep::Formats => Some(SetupStep::AsrModel),
            SetupStep::AsrModel => Some(SetupStep::AlignerModel),
            SetupStep::AlignerModel => Some(SetupStep::Download),
            SetupStep::Download => Some(SetupStep::Done),
            SetupStep::Done => None,
        }
    }

    pub(crate) fn prev(self) -> Option<Self> {
        match self {
            SetupStep::Language => None,
            SetupStep::Formats => Some(SetupStep::Language),
            SetupStep::AsrModel => Some(SetupStep::Formats),
            SetupStep::AlignerModel => Some(SetupStep::AsrModel),
            SetupStep::Download => Some(SetupStep::AlignerModel),
            SetupStep::Done => Some(SetupStep::Download),
        }
    }

    fn eyebrow(self) -> Str {
        match self {
            SetupStep::Language => L::SETUP_STEP_LANGUAGE,
            SetupStep::Formats => L::SETUP_STEP_FORMATS,
            SetupStep::AsrModel => L::SETUP_STEP_ASR,
            SetupStep::AlignerModel => L::SETUP_STEP_ALIGNER,
            SetupStep::Download => L::SETUP_STEP_DOWNLOAD,
            SetupStep::Done => L::SETUP_STEP_DONE,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct SetupState {
    pub(crate) step: SetupStep,
    pub(crate) language: String,
    pub(crate) output_srt: bool,
    pub(crate) output_txt: bool,
    pub(crate) output_ass: bool,
    /// 始终是 base（0.6B / 1.7B），量化单独记在 `asr_quantized`。
    pub(crate) asr_base: ModelId,
    pub(crate) asr_quantized: bool,
    pub(crate) aligner: ModelId,
    /// key = model_id.as_str()；只放真正的失败，取消不进这里。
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
            output_ass: s.output_ass,
            asr_base: asr.asr_base(),
            asr_quantized: asr.is_quantized(),
            aligner: s.selected_aligner_id(),
            errors: BTreeMap::new(),
        }
    }

    pub(crate) fn effective_asr(&self) -> ModelId {
        self.asr_base.with_quant(self.asr_quantized)
    }

    /// 只有纯 TXT 输出才不需要时间轴模型。
    pub(crate) fn needs_aligner(&self) -> bool {
        oneasr_core::settings::timed_output_selected(self.output_srt, self.output_ass)
    }

    pub(crate) fn required_models(&self) -> Vec<ModelId> {
        let mut out = vec![self.effective_asr()];
        if self.needs_aligner() {
            out.push(self.aligner);
        }
        out
    }
}

// ---------------------------------------------------------------------------
// 根布局：顶栏 notice / 中间滚动 / 固定底栏
// ---------------------------------------------------------------------------

pub(crate) fn render(
    app: &OneAsrApp,
    _window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let Some(setup) = app.setup.as_ref() else {
        return div().into_any_element();
    };
    let step = setup.step;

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
                .flex()
                .flex_col()
                .items_center()
                .px(px(space::S6))
                .py(px(space::S7))
                .gap(px(space::S6))
                .child(
                    div()
                        .w_full()
                        .max_w(px(680.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(fs::META))
                                .text_color(ink.muted)
                                .child(t(step.eyebrow())),
                        )
                        .child(
                            btn::ghost("setup-skip")
                                .xsmall()
                                .label(t(L::SETUP_SKIP))
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.setup_finish_to(None, window, cx)
                                })),
                        ),
                )
                .child(match step {
                    SetupStep::Language => language_step(app, cx),
                    SetupStep::Formats => formats_step(app, cx),
                    SetupStep::AsrModel => asr_step(app, cx),
                    SetupStep::AlignerModel => aligner_step(app, cx),
                    SetupStep::Download => download_step(app, cx),
                    SetupStep::Done => done_step(app, cx),
                }),
        );

    let mut root = div()
        .id("setup-root")
        .relative()
        .track_focus(&app.focus)
        .size_full()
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
        .filter(|n| matches!(n.kind, NoticeKind::Warn | NoticeKind::Error))
    {
        root = root.child(notice_bar(notice, &ink));
    }
    root.child(body)
        .child(footer(app, step, &ink, cx))
        .into_any_element()
}

fn notice_bar(notice: &Notice, ink: &Ink) -> Div {
    let (icon, color) = match notice.kind {
        NoticeKind::Warn => (IconName::TriangleAlert, ink.warn),
        NoticeKind::Error => (IconName::CircleX, ink.danger),
        _ => (IconName::Info, ink.muted),
    };
    div()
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
                .child(notice.text.clone()),
        )
}

fn footer(app: &OneAsrApp, step: SetupStep, ink: &Ink, cx: &mut Context<OneAsrApp>) -> Div {
    let back =
        if let Some(prev) = step.prev() {
            btn::ghost("setup-back")
                .label(t(L::SETUP_BACK))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.setup_go(prev, window, cx)
                }))
                .into_any_element()
        } else {
            div().into_any_element()
        };

    let dots = div()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .children((0..6).map(|ix| {
            div()
                .w(px(if ix == step.index() { 20.0 } else { 6.0 }))
                .h(px(6.0))
                .rounded(px(3.0))
                .bg(if ix == step.index() {
                    ink.accent
                } else {
                    ink.border
                })
        }));

    let right = match step {
        SetupStep::Language | SetupStep::Formats | SetupStep::AsrModel => {
            btn::primary("setup-next")
                .label(t(L::SETUP_NEXT))
                .on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| this.setup_next(window, cx)),
                )
                .into_any_element()
        }
        SetupStep::AlignerModel => btn::primary("setup-next")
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
        .items_center()
        .justify_between()
        .gap(px(space::S4))
        .px(px(space::S6))
        .py(px(space::S4))
        .border_t_1()
        .border_color(ink.border)
        .bg(ink.surface)
        .child(back)
        .child(dots)
        .child(right)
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

// ---------------------------------------------------------------------------
// 页面标题
// ---------------------------------------------------------------------------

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
                .text_size(px(fs::BODY))
                .text_color(ink.muted)
                .child(hint),
        )
}

// ---------------------------------------------------------------------------
// 各步骤
// ---------------------------------------------------------------------------

fn language_step(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let selected = app
        .setup
        .as_ref()
        .map(|s| s.language.as_str())
        .unwrap_or("zh");
    let mut grid = div()
        .flex()
        .flex_wrap()
        .justify_center()
        .gap(px(space::S2))
        .max_w(px(720.0));
    for lang in oneasr_core::lang::SOURCE_LANGUAGES {
        let active = lang.id == selected;
        let id = lang.id;
        let label = i18n::source_language_label(lang.id, oneasr_core::i18n::ui_lang());
        grid = grid.child(choice_pill(&label, active, &ink).on_click(
            cx.listener(move |this, _: &ClickEvent, _, cx| this.setup_set_language(id, cx)),
        ));
    }
    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(space::S6))
        .child(step_head(
            t(L::SETUP_LANG_TITLE),
            t(L::SETUP_LANG_HINT),
            &ink,
        ))
        .child(grid)
        .into_any_element()
}

fn formats_step(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let (srt, txt, ass) = app
        .setup
        .as_ref()
        .map(|s| (s.output_srt, s.output_txt, s.output_ass))
        .unwrap_or((true, false, false));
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

fn asr_step(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let Some(setup) = app.setup.as_ref() else {
        return div().into_any_element();
    };
    let mut cards = div().flex().flex_wrap().justify_center().gap(px(space::S4));
    for base in ModelId::ASR_CHOICES {
        let effective = base.with_quant(setup.asr_quantized);
        let selected = setup.asr_base == base;
        // 穷尽 match：`ASR_CHOICES` 加一项时，这里不写描述就编不过。
        let desc = match base {
            ModelId::Qwen3Asr06B => t(L::SETUP_ASR_06B_DESC),
            ModelId::Qwen3Asr17B => t(L::SETUP_ASR_17B_DESC),
            ModelId::FluidSpeechPro => t(L::SETUP_ASR_FLUID_DESC),
            // `ASR_CHOICES` 里不会出现这些（单测保证两边同集合），但分支必须写满。
            ModelId::Qwen3Asr06BInt8
            | ModelId::Qwen3Asr17BInt8
            | ModelId::QwenAlignUltra
            | ModelId::OmniAsrCtc300M
            | ModelId::SenseVoiceSmall => t(L::SETUP_ASR_17B_DESC),
        };
        cards = cards.child(model_choice_card(
            base,
            effective,
            selected,
            base == ModelId::Qwen3Asr06B,
            app.model_ready(effective),
            desc,
            &ink,
            OneAsrApp::setup_set_asr,
            cx,
        ));
    }

    let fp16 = oneasr_core::model::model_total_bytes(setup.asr_base);
    let int8 = oneasr_core::model::model_total_bytes(setup.asr_base.with_quant(true));
    let hint = i18n::setup_quant_hint(&i18n::format_size(fp16), &i18n::format_size(int8));
    let switch = Switch::new("setup-quant")
        .checked(setup.asr_quantized)
        .accessibility_label(t(L::SETUP_QUANT))
        .on_change(cx.listener(|this, on: &bool, _, cx| this.setup_set_quant(*on, cx)));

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
                .max_w(px(680.0))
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
                                .text_size(px(fs::BODY))
                                .text_color(ink.fg)
                                .child(t(L::SETUP_QUANT)),
                        )
                        .child(
                            div()
                                .text_size(px(fs::META))
                                .text_color(ink.muted)
                                .child(hint),
                        ),
                )
                .child(switch),
        )
        .into_any_element()
}

fn aligner_step(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let Some(setup) = app.setup.as_ref() else {
        return div().into_any_element();
    };
    // 产品顺序：推荐在前。ALIGNER_CHOICES 是 CTC / Ultra，这里显式排成 Ultra / CTC。
    let order = [ModelId::QwenAlignUltra, ModelId::OmniAsrCtc300M];
    let mut cards = div().flex().flex_wrap().justify_center().gap(px(space::S4));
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
            id == ModelId::default_aligner(),
            app.model_ready(id),
            desc,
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
    rows = rows.child(download_row(
        setup.aligner,
        ModelKind::Align,
        needs,
        app,
        &ink,
        cx,
    ));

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
    } else {
        t(L::SETUP_NOT_NEEDED).to_owned()
    };
    let formats = setup
        .output_srt
        .then_some("SRT")
        .into_iter()
        .chain(setup.output_ass.then_some("ASS"))
        .chain(setup.output_txt.then_some("TXT"))
        .collect::<Vec<_>>()
        .join("/");
    let summary = format!(
        "{} · {} · {} · {}",
        i18n::source_language_label(&setup.language, oneasr_core::i18n::ui_lang()),
        formats,
        setup.effective_asr().label(oneasr_core::i18n::ui_lang()),
        align_text,
    );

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
                .px(px(space::S4))
                .py(px(space::S2))
                .rounded(px(radius::CONTROL))
                .bg(ink.hover)
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .child(summary),
        )
        .into_any_element()
}

// ---------------------------------------------------------------------------
// 可复用卡片
// ---------------------------------------------------------------------------

fn choice_pill(label: &str, active: bool, ink: &Ink) -> Stateful<Div> {
    let label = label.to_owned();
    div()
        .id(ElementId::Name(format!("setup-pill-{label}").into()))
        .px(px(space::S4))
        .py(px(space::S2))
        .rounded(px(radius::CONTROL))
        .border_1()
        .border_color(if active { ink.accent } else { ink.border })
        .bg(if active { ink.accent_soft } else { ink.surface })
        .text_size(px(fs::BODY))
        .text_color(if active { ink.accent_fg } else { ink.muted })
        .hover(|style| style.bg(if active { ink.accent_soft } else { ink.hover }))
        .child(label)
}

fn format_card(
    id: &str,
    title: &'static str,
    desc: &'static str,
    checked: bool,
    ink: &Ink,
    handler: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    // 整张卡片是点击目标：复选框只负责画状态，命中区域由卡片统一接管，
    // 点标题、说明或留白都能切换。键盘仍只有复选框一个 Tab 停靠点。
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
    ink: &Ink,
    on_pick: fn(&mut OneAsrApp, ModelId, &mut Context<OneAsrApp>),
    cx: &mut Context<OneAsrApp>,
) -> Stateful<Div> {
    let label = effective.label(oneasr_core::i18n::ui_lang());
    let size = i18n::format_size(oneasr_core::model::model_total_bytes(effective));
    let badge = if selected {
        Some(t(L::SETUP_SELECTED))
    } else if recommended {
        Some(t(L::SETUP_RECOMMENDED))
    } else {
        None
    };
    let border = if selected { ink.accent } else { ink.border };
    let bg = if selected {
        ink.accent_soft
    } else {
        ink.surface
    };
    let id = ElementId::Name(format!("setup-model-{}", base.as_str()).into());
    let aria = format!("{label} · {size}");

    let mut head = div()
        .id(ElementId::Name(
            format!("setup-model-head-{}", base.as_str()).into(),
        ))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(space::S2))
        .test_support();
    head = head.child(div().text_size(px(fs::META)).text_color(ink.muted).child(t(
        if effective.kind() == ModelKind::Asr {
            L::SETUP_ROLE_ASR
        } else {
            L::SETUP_ROLE_ALIGN
        },
    )));
    // 徽章位永远占位：既没选中、也不是推荐的卡片也要把胶囊的高度算进头部行高。
    // 少了这块占位，点选后徽章出现会把标题、说明、就绪状态整体往下推 8px；
    // 用空格撑出行高（而不是只留 padding），字号或缩放变了也不会跳。
    let pill = div()
        .px(px(space::S2))
        .py(px(space::S1))
        .rounded(px(radius::PILL))
        .bg(if selected { ink.accent } else { ink.hover })
        .text_color(if selected { ink.on_accent } else { ink.muted })
        .text_size(px(fs::META));
    head = head.child(match badge {
        Some(text) => pill.child(text),
        None => pill.child(" ").invisible(),
    });

    div()
        .id(id)
        .w(px(300.0))
        .min_h(px(150.0))
        .flex()
        .flex_col()
        .gap(px(space::S3))
        .p(px(space::S5))
        .rounded(px(radius::PANEL))
        .border_1()
        .border_color(border)
        .bg(bg)
        .hover(|style| style.bg(if selected { ink.accent_soft } else { ink.hover }))
        .role(Role::RadioButton)
        .aria_label(aria)
        .aria_selected(selected)
        .tab_index(0)
        .focus_visible(|style| style.border_2().border_color(ink.accent))
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| on_pick(this, base, cx)))
        .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, _, cx| {
            if ev.keystroke.key == "enter" || ev.keystroke.key == " " {
                on_pick(this, base, cx);
                cx.stop_propagation();
            }
        }))
        .child(head)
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
                .font_features(crate::design::tabular())
                .child(size),
        )
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .child(desc),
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
    } else if let Some(error) = error {
        div()
            .flex()
            .items_center()
            .gap(px(space::S1))
            .text_size(px(fs::META))
            .text_color(ink.danger)
            .child(Icon::new(IconName::CircleX).xsmall())
            .child(error)
    } else if let Some(pct) = pct {
        div()
            .flex()
            .items_center()
            .gap(px(space::S2))
            .child(
                Progress::new(ElementId::Name(format!("setup-prog-{key}").into()))
                    .value(pct as f32 / 100.0)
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
            .label(t(L::SETUP_CANCEL))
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
        div()
            .flex()
            .items_center()
            .gap(px(space::S2))
            .child(
                btn::ghost(ElementId::Name(format!("setup-dir-{key}").into()))
                    .icon(IconName::FolderOpen)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.pick_dir(DirTarget::Model(id), cx)
                    })),
            )
            .child(
                btn::secondary(ElementId::Name(format!("setup-dl-{key}").into()))
                    .label(if retry {
                        t(L::SETUP_RETRY)
                    } else {
                        t(L::SETUP_DOWNLOAD)
                    })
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

// ---------------------------------------------------------------------------
// 测试：纯函数守护规则
// ---------------------------------------------------------------------------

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
}

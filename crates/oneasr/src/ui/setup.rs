//! 首启向导：语言 → 字幕格式 → 转写模型 → 时间轴模型 → 下载 → 完成。
//!
//! 草稿与状态机都在 `SetupState`：第 1–4 步纯内存，第 4 步进第 5 步时统一落盘，
//! 下载直接复用 app 层的 `downloading` / `Msg::DownloadDone`，不另起一套。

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
    pub(crate) fn next_for(self, needs_aligner: bool) -> Option<Self> {
        match self {
            SetupStep::Language => Some(SetupStep::Formats),
            SetupStep::Formats => Some(SetupStep::AsrModel),
            SetupStep::AsrModel if needs_aligner => Some(SetupStep::AlignerModel),
            SetupStep::AsrModel => Some(SetupStep::Download),
            SetupStep::AlignerModel => Some(SetupStep::Download),
            SetupStep::Download => Some(SetupStep::Done),
            SetupStep::Done => None,
        }
    }

    pub(crate) fn prev_for(self, needs_aligner: bool) -> Option<Self> {
        match self {
            SetupStep::Language => None,
            SetupStep::Formats => Some(SetupStep::Language),
            SetupStep::AsrModel => Some(SetupStep::Formats),
            SetupStep::AlignerModel => Some(SetupStep::AsrModel),
            SetupStep::Download if needs_aligner => Some(SetupStep::AlignerModel),
            SetupStep::Download => Some(SetupStep::AsrModel),
            SetupStep::Done => Some(SetupStep::Download),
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

/// 欧洲语言（含自动检测）默认推荐 Fluid Speech Pro；中日韩粤默认推荐 Qwen3-ASR 0.6B。
pub(crate) fn recommended_asr_for_language(lang: &str) -> ModelId {
    if oneasr_core::lang::is_auto_language(lang)
        || oneasr_core::lang::FLUID_LANGUAGE_IDS.contains(&lang)
    {
        ModelId::FluidSpeechPro
    } else {
        ModelId::Qwen3Asr06B
    }
}

/// 对齐模型的推荐：只要当前语种不在 ForcedAligner Ultra 的 11 种里，就推 CTC。
///
/// 这与 ASR 是谁无关：选泰语 / 越南语 / 阿拉伯语 / 印尼语时，光换 ASR 选不到能用
/// 的对齐模型，而 CTC 的 1600+ 语种不需要语言提示，能直接接住。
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
    /// 始终是 base（0.6B / 1.7B / Fluid），量化单独记在 `asr_quantized`。
    pub(crate) asr_base: ModelId,
    pub(crate) asr_quantized: bool,
    pub(crate) fluid_native_timestamps: bool,
    pub(crate) fluid_clean_mode: bool,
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

    /// 纯 TXT 或 ASR 开启自带时间轴时，不需要外挂时间轴模型。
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
        let mut steps = vec![SetupStep::Language, SetupStep::Formats, SetupStep::AsrModel];
        if self.needs_aligner() {
            steps.push(SetupStep::AlignerModel);
        }
        steps.push(SetupStep::Download);
        steps.push(SetupStep::Done);
        steps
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
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let Some(setup) = app.setup.as_ref() else {
        return div().into_any_element();
    };
    let step = setup.step;
    let step_id = format!("setup-step-{step:?}");

    // 进度只画一遍：底部那 6 个点已经说了「第几步 / 共几步」，这里再写一次
    // 「第 X 步，共 N 步」就是同一句话两遍，而且把正文标题挤得更小。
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
                // 撑满可视高度，短步骤（4/5/6）才能靠 `my_auto` 在剩余空间里
                // 垂直居中；内容比窗口高时 auto 外边距归零，从顶部开始滚，
                // 不会被「居中」裁掉头。
                .min_h(relative(1.0))
                .flex()
                .flex_col()
                .items_center()
                .px(px(space::S6))
                .py(px(space::S7))
                .gap(px(space::S6))
                .child(
                    div().w_full().max_w(px(820.0)).flex().items_center().child(
                        div()
                            .text_size(px(fs::META))
                            .text_color(ink.muted)
                            .child(eyebrow),
                    ),
                )
                .child(
                    div()
                        .w_full()
                        .my_auto()
                        .flex()
                        .flex_col()
                        .items_center()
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

    // 向导挂在 `ui/mod.rs` 的竖向 flex 列里、`titlebar` 之下：这里必须
    // `flex_1 + min_h_0`，不能 `size_full` —— 后者按父容器的**整高**取 100%，
    // 于是「整页 + 标题栏」比窗口高一截，footer 被顶到窗口外（1180×760 下
    // 「下一步」有一半在 y=746..778 的位置，点不到也看不见）。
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
        .filter(|n| matches!(n.kind, NoticeKind::Warn | NoticeKind::Error))
    {
        root = root.child(notice_bar(notice, app.ui_lang(), &ink));
    }
    root.child(body)
        .child(footer(app, step, &ink, window, cx))
        .into_any_element()
}

fn notice_bar(notice: &Notice, lang: oneasr_core::i18n::UiLang, ink: &Ink) -> Div {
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

    // 步骤胶囊的宽度是唯一的动画几何：弹簧只改宽度，6 ↔ 22 px；
    // 每个点各自一根弹簧，切步时按当前值 + 速度续接，静止后不排帧。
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
                .max_w(px(640.0))
                .text_center()
                .text_size(px(fs::BODY))
                .line_height(crate::design::line_body())
                .text_color(ink.muted)
                .child(hint),
        )
}

// ---------------------------------------------------------------------------
// 各步骤
// ---------------------------------------------------------------------------

/// 第 1 步：识别语言。
///
/// 前 5 种高频语言 + 自动识别做成 3×2 的一键卡片；其余语言仍走原来的
/// `setup-lang` 浮层，占第 6 格，选中冷门语言时这一格高亮。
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

    let avail = oneasr_core::AvailableLanguages {
        ids: oneasr_core::lang::ALL_LANGUAGES
            .iter()
            .map(|lang| lang.id)
            .collect(),
        supports_auto: true,
    };

    let quick: [&str; 5] = [oneasr_core::lang::LANG_AUTO, "zh", "en", "ja", "ko"];
    let mut grid = div()
        .w_full()
        .max_w(px(720.0))
        .flex()
        .flex_wrap()
        .justify_center()
        .gap(px(space::S3));
    for id in quick {
        grid = grid.child(language_choice_card(id, current.as_str(), ui, &ink, cx));
    }

    let native = !quick.contains(&current.as_str());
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
                t(L::SETUP_LANG_MORE).to_owned()
            })
            .accessibility_label(tip.clone())
            .tooltip(tip),
    );
    let picker = crate::ui::lang_picker::language_popover(
        app,
        "setup".to_owned(),
        avail,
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
                    .text_size(px(fs::BODY))
                    .font_weight(FontWeight(500.0))
                    .text_color(ink.fg)
                    .child(t(L::SETUP_LANG_MORE)),
            )
            .child(div().child(picker)),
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

/// 卡片宽度（两列 = 820 - 12 的间距）。
///
/// 用固定宽度而不是 `flex_1`：`flex_1` 的行内卡片会按行各自铺满，四张卡
/// 分成 3 + 1 时上下两行宽度不一样，看着像少了一张。
const ASR_CARD_W: f32 = 404.0;

/// 第 3 步：转写模型。
///
/// int8 量化开关长在**选中的那张卡**里（它是这张卡的第二个选项，不是屏幕
/// 下方另起一块的独立设置）；卡片也不再重复「转写模型」这四个字 ——
/// 四张卡都写一遍，只会把「选哪个」的标题淹掉。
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
        // 穷尽 match：`ASR_CHOICES` 加一项时，这里不写描述就编不过。
        let desc = match base {
            ModelId::Qwen3Asr06B => t(L::SETUP_ASR_06B_DESC),
            ModelId::Qwen3Asr17B => t(L::SETUP_ASR_17B_DESC),
            ModelId::FluidSpeechPro => t(L::SETUP_ASR_FLUID_DESC),
            ModelId::SenseVoiceSmall => t(L::SETUP_ASR_SENSEVOICE_DESC),
            // `ASR_CHOICES` 里不会出现这些（单测保证两边同集合），但分支必须写满。
            ModelId::Qwen3Asr06BInt8
            | ModelId::Qwen3Asr17BInt8
            | ModelId::QwenAlignUltra
            | ModelId::OmniAsrCtc300M => t(L::SETUP_ASR_17B_DESC),
        };
        let quant = (selected && base.has_quantized()).then(|| quant_switch(setup, &ink, cx));
        cards = cards.child(model_choice_card(
            base,
            effective,
            selected,
            base == recommended,
            app.model_ready(effective),
            desc,
            quant,
            ASR_CARD_W,
            &ink,
            OneAsrApp::setup_set_asr,
            cx,
        ));
    }

    // Fluid 自带时间轴 / 清洗两个开关仍是一块独立设置：它们不属于某一个尺寸，
    // 只在这张模型被选中时才有意义。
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
    } else {
        div().into_any_element()
    };

    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(space::S6))
        .child(step_head(t(L::SETUP_ASR_TITLE), t(L::SETUP_ASR_HINT), &ink))
        .child(cards)
        .child(options_panel)
        .into_any_element()
}

/// 选中卡片里的 int8 开关：与卡片同宽、贴在底部，用一条发丝线隔开。
fn quant_switch(setup: &SetupState, ink: &Ink, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let base = setup.asr_base;
    let fp16 = oneasr_core::model::model_total_bytes(base);
    let int8 = oneasr_core::model::model_total_bytes(base.with_quant(true));
    let hint = i18n::setup_quant_hint(&i18n::format_size(fp16), &i18n::format_size(int8));
    div()
        .w_full()
        .pt(px(space::S3))
        .border_t_1()
        .border_color(ink.border)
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

/// 时间轴卡片的宽度：660 的容器正好两列（2 × 322 + 16）。
const ALIGN_CARD_W: f32 = 322.0;

fn aligner_step(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let Some(setup) = app.setup.as_ref() else {
        return div().into_any_element();
    };
    let recommended = setup.recommended_aligner();
    // 产品顺序：ForcedAligner Ultra 与 omniASR-CTC 300M 并列。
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
            None,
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
        // 时间轴由这个 ASR 自己出，摘要里就该写它，不写「模型自带」。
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
        // 四条摘要各占一行：挤成一行「语言 · SRT/ASS · 模型 · 时间轴模型」时，
        // 模型名一长就会折行，读的人分不清哪一段属于哪一项。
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

/// 完成页的一行摘要：左侧标签、右侧取值，行间一条发丝线。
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

// ---------------------------------------------------------------------------
// 可复用卡片
// ---------------------------------------------------------------------------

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
    // 卡片底部的附加选项（当前只有 int8 开关），只有选中的卡才有。
    footer: Option<AnyElement>,
    width: f32,
    ink: &Ink,
    on_pick: fn(&mut OneAsrApp, ModelId, &mut Context<OneAsrApp>),
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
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

    // 头部只留徽章：每张卡再写一遍「转写模型 / 时间轴模型」是把步骤标题
    // 抄了四遍，读的人只会看到四面相同的墙。
    let mut head = div()
        .id(ElementId::Name(
            format!("setup-model-head-{}", base.as_str()).into(),
        ))
        .flex()
        .items_center()
        .justify_end()
        .gap(px(space::S2))
        .test_support();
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

    let card = div()
        .id(id)
        .test_support()
        .w(px(width))
        .min_h(px(150.0))
        .flex()
        .flex_col()
        .gap(px(space::S3))
        .p(px(space::S5))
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
                .line_height(crate::design::line_meta())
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
        );

    // 底部选项贴到卡片最下面：卡片在行内是 stretch 的，同一行的两张卡等高，
    // 开关因此始终落在同一水平线。
    match footer {
        Some(footer) => card.child(div().flex_1()).child(footer).into_any_element(),
        None => card.into_any_element(),
    }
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
        // 泰语 / 越南语 / 阿拉伯语 / 印尼语 / 印地语都不在 ForcedAligner Ultra 的
        // 11 种里，也都不是 Fluid 的语种：第一步选它们就该推「Qwen3-ASR + CTC」。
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

        // 11 种之内的语种仍然推 ForcedAligner Ultra。
        for lang in ["zh", "en", "ja", "ko", "fr", "ru"] {
            assert_eq!(
                super::recommended_aligner_for(ModelId::Qwen3Asr06B, lang),
                ModelId::QwenAlignUltra,
                "{lang} 仍用 ForcedAligner Ultra"
            );
        }

        // 推荐只看「对齐模型认不认」，不看 ASR 是谁：Fluid 那一批欧语同理。
        assert_eq!(
            super::recommended_aligner_for(ModelId::FluidSpeechPro, "nl"),
            ModelId::OmniAsrCtc300M
        );
        assert_eq!(
            super::recommended_aligner_for(ModelId::FluidSpeechPro, "de"),
            ModelId::QwenAlignUltra
        );

        // 第一步选泰语后，整条向导自己就能走到「Qwen3-ASR 0.6B + CTC」。
        let mut s = state();
        s.language = "th".into();
        s.asr_base = super::recommended_asr_for_language(&s.language);
        assert_eq!(s.recommended_asr(), ModelId::Qwen3Asr06B);
        assert_eq!(s.recommended_aligner(), ModelId::OmniAsrCtc300M);
        assert!(s.needs_aligner(), "出字幕就要一个时间轴模型");
    }

    #[test]
    fn the_language_picker_offers_every_registered_language() {
        // 第 1 步不再把语种铺成按钮墙，但「能选到全部语种」这条必须守恒：
        // 选择浮层的语种表就是注册表本身（39 条），另加自动识别。
        let avail = oneasr_core::AvailableLanguages {
            ids: oneasr_core::lang::ALL_LANGUAGES
                .iter()
                .map(|lang| lang.id)
                .collect(),
            supports_auto: true,
        };
        assert_eq!(avail.ids.len(), oneasr_core::lang::ALL_LANGUAGES.len());
        assert_eq!(avail.ids.len(), 39, "注册表 39 种语种");
        assert!(avail.supports_auto, "首启向导里也要能选自动识别");
        // 每个语种都在表里，才能保证「用户选得到」而不是只显示得出来。
        for lang in oneasr_core::lang::ALL_LANGUAGES {
            assert!(avail.ids.contains(&lang.id), "{} 不在可选语种里", lang.id);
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

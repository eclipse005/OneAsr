use gpui_kit::component::ActiveTheme as _;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::motion::spring;

use gpui_kit::component::button::{ButtonCustomVariant, ButtonRounded};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable, Icon, Sizable, Size};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use oneasr_core::settings::Settings;
use oneasr_core::{ModelId, ModelKind};

use crate::app::{DirTarget, Notice, NoticeAction, NoticeKind, OneAsrApp};
use crate::design::tokens::{fs, radius, space};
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
}

/// 按用户选的语言推荐转写模型。
///
/// 规则只有一条：**这个模型是不是这个语言最该用的那个**。
///
/// - 自动识别 → Cohere Transcribe 2.0（14 种语言 + 自动识别，精度 5.0）
/// - Cohere 覆盖的 14 种语言（含中文）→ Cohere Transcribe 2.0
///   （中文也是 5.0 分，与英文同档，还自带 10ms 词级时间轴，不用外挂对齐器）
/// - **只有 Fluid 能转**的 9 种语言（乌克兰语、斯洛文尼亚语等）→ Fluid Speech Pro：
///   别的模型根本不支持这些语言，不推荐就等于让用户去挑一个用不了的
/// - 其余（Qwen3-ASR 覆盖的 30 语里剩下的）→ Qwen3-ASR 0.6B
pub(crate) fn recommended_asr_for_language(lang: &str) -> ModelId {
    let key = oneasr_core::lang::to_lang_key(lang);
    if oneasr_core::lang::is_auto_language(&key) {
        return ModelId::CohereTranscribe2B;
    }
    if ModelId::CohereTranscribe2B.supports_language(&key) {
        return ModelId::CohereTranscribe2B;
    }
    // Fluid 只在「它是唯一能转这个语言的模型」时才被推荐。逐个遍历候选、
    // 排除它自己再看有没有人支持——目录里加新模型时规则自动跟着对，
    // 不用回来补一个比较对象（以前只排除 Qwen，一个新模型就能让它漂移）。
    if ModelId::FluidSpeechPro.supports_language(&key)
        && ModelId::asr_choices()
            .iter()
            .all(|id| *id == ModelId::FluidSpeechPro || !id.supports_language(&key))
    {
        return ModelId::FluidSpeechPro;
    }
    ModelId::Qwen3Asr06B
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
    pub(crate) output_lrc: bool,
    pub(crate) output_json: bool,
    pub(crate) asr_base: ModelId,
    pub(crate) asr_variant: bool,
    /// 「更多」有没有展开：默认收起，顶部只留一张卡。
    pub(crate) asr_more_open: bool,
    pub(crate) native_timestamps: bool,
    pub(crate) clean_mode: bool,
    pub(crate) aligner: ModelId,
    pub(crate) errors: BTreeMap<String, String>,
    /// 是不是从设置页「重新引导」拉起来的：这一步的取消/Esc 应回到设置，
    /// 而不是用首启向导的「暂时跳过」（那会把 welcome_done 写成 true）。
    pub(crate) launched_from_settings: bool,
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
            output_lrc: s.output_lrc,
            output_json: s.output_json,
            asr_base: asr.asr_base(),
            asr_variant: asr.is_variant(),
            asr_more_open: false,
            native_timestamps: s.uses_native_timestamps(),
            clean_mode: s.clean_mode_of(asr),
            aligner: s.timeline_aligner(),
            errors: BTreeMap::new(),
            launched_from_settings: false,
        }
    }

    /// 换到一张基础卡时，把规格、口语净化、内置时间轴三项一起对齐到新卡：
    /// 规格从标准起步，另两项读这张卡在设置里记着的值。
    pub(crate) fn adopt_asr_base(&mut self, base: ModelId, settings: &Settings) {
        let base = base.asr_base();
        self.asr_base = base;
        self.asr_variant = false;
        self.clean_mode = settings.clean_mode_of(base);
        self.native_timestamps = matches!(
            settings.asr_timing_of(base),
            oneasr_core::settings::AsrTiming::Builtin
        );
    }

    pub(crate) fn effective_asr(&self) -> ModelId {
        self.asr_base.with_variant(self.asr_variant)
    }

    pub(crate) fn needs_aligner(&self) -> bool {
        // 与管线计划共用同一套判定（单一出处）。
        setup_planned_pipeline(self, &Settings::default()).needs_aligner()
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

    let p = motion::enter_progress(
        ("setup-step", step_id),
        cx.theme().motion_tokens().duration_normal,
        window,
        cx,
    );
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
                        // 模型步顶对齐：选中卡高度随配置项行数变（1–3 行），
                        // 若跟其它步一样垂直居中，切换模型时整列会上下跳。
                        .when(step != SetupStep::AsrModel, |this| this.my_auto())
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(space::S3))
                        .child(
                            div()
                                .opacity(p)
                                .relative()
                                .top(motion::slide_offset(
                                    p,
                                    cx.theme().motion_tokens().distance_medium,
                                    window,
                                ))
                                .child(match step {
                                    SetupStep::Language => language_step(app, window, cx),
                                    SetupStep::Formats => formats_step(app, cx),
                                    SetupStep::AsrModel => asr_step(app, window, cx),
                                    SetupStep::AlignerModel => aligner_step(app, window, cx),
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
        root = root.child(notice_bar(notice, app.ui_lang(), &ink, cx));
    }
    root.child(body)
        .child(footer(app, step, &ink, window, cx))
        .into_any_element()
}

fn notice_bar(
    notice: &Notice,
    lang: oneasr_core::i18n::UiLang,
    ink: &Ink,
    cx: &mut Context<OneAsrApp>,
) -> impl IntoElement {
    let (icon, color) = match notice.kind {
        NoticeKind::Warn => (IconName::TriangleAlert, ink.warn),
        NoticeKind::Error => (IconName::CircleX, ink.danger),
        _ => (IconName::Info, ink.muted),
    };
    let mut bar = div()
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
        );
    if notice.action == Some(NoticeAction::GoUnsaved) {
        let label = t(L::DIRTY_GO_SAVE);
        bar = bar.child(
            btn::ghost("setup-notice-go")
                .small()
                .label(label)
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.setup = None;
                    this.go_dirty_target(window, cx);
                })),
        );
    }
    bar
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

    let launched_from_settings = app.setup.as_ref().is_some_and(|s| s.launched_from_settings);
    let back = if let Some(prev) = step.prev_for(needs_aligner) {
        btn::ghost("setup-back")
            .label(t(L::SETUP_BACK))
            .on_click(
                cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.setup_go(prev, window, cx)
                }),
            )
            .into_any_element()
    } else if launched_from_settings {
        btn::ghost("setup-back-settings")
            .label(t(L::SETUP_BACK_SETTINGS))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.setup_back_to_settings(cx)))
            .into_any_element()
    } else {
        btn::ghost("setup-skip")
            .label(t(L::SETUP_SKIP))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.setup_finish_to(None, window, cx)
            }))
            .into_any_element()
    };

    let mut dots = div().flex().items_center().gap(px(space::S2));
    for ix in 0..visible.len() {
        let target = if ix == current_ix { 22.0 } else { 6.0 };
        // 官方 spring 驱动圆点宽度（与侧栏胶囊同一试点路线，参数走令牌）。
        let width = spring(
            format!("setup-step-pill-{ix}"),
            target,
            motion::spring_snappy_px(),
            window,
            cx,
        );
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

fn step_head(title: &'static str, hint: &'static str, ink: &Ink) -> AnyElement {
    div()
        .id("setup-step-head")
        .test_support()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(space::S2))
        .child(
            div()
                .id("setup-step-title")
                .test_support()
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
        .into_any_element()
}

pub(crate) const QUICK_LANGUAGES: [&str; 5] =
    [oneasr_core::lang::LANG_AUTO, "zh", "en", "ja", "ko"];

/// 语言卡的尺寸。第 6 格（更多语言）也是这个尺寸——
/// 六个方框一样大，摆在一起才像一排，不像一格高一格。
pub(crate) const LANG_CARD_W: f32 = 228.0;
pub(crate) const LANG_CARD_H: f32 = 60.0;

/// 当前语言是不是「更多」里的那种（不在快捷卡上）。
///
/// 快捷卡之外的语言都收在「更多」的下拉里；选了其中一种时，第 6 格要改成
/// 显示那个语言，否则六个方框里一个都没标出选中项。
pub(crate) fn more_langs_selected(current: &str) -> bool {
    !QUICK_LANGUAGES.contains(&current)
}

/// 第 6 格前面放什么。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MoreLangsLead<'a> {
    /// 选了「更多」里的语言：显示那面旗子。
    Flag(&'a str),
    /// 没选：显示水平三点。
    ///
    /// 应用里别的「更多」入口（队列行、模型卡、文稿行）都是这个字形，
    /// 这里跟着用同一个，一眼就知道点开是一串选项。
    /// 不用地球图——那是「自动检测」那一格的东西，两格都用会让人误会。
    Ellipsis,
}

/// 第 6 格前面放什么：选了语言放旗子，没选放水平三点。
pub(crate) fn more_langs_lead(current: &str) -> MoreLangsLead<'_> {
    if more_langs_selected(current) {
        MoreLangsLead::Flag(current)
    } else {
        MoreLangsLead::Ellipsis
    }
}

/// 第 6 格显示的文字。
///
/// 没选「更多」里的语言时只写「更多」两个字：格子跟语言卡一样大，
/// 标题式的「更多语言」会把它撑成一格高一格。选了其中一种语言就换成那个名字。
pub(crate) fn more_langs_text(current: &str, ui: oneasr_core::i18n::UiLang) -> String {
    if more_langs_selected(current) {
        i18n::source_language_label(current, ui)
    } else {
        L::SETUP_LANG_MORE.get(ui).to_owned()
    }
}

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

fn language_step(app: &OneAsrApp, window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let ui = app.ui_lang();
    let current = app
        .setup
        .as_ref()
        .map(|s| s.language.as_str())
        .unwrap_or(oneasr_core::lang::LANG_AUTO)
        .to_owned();
    let label = i18n::source_language_label(&current, ui);

    // 滑动选框：量测六格（快捷卡 + 更多触发器），弹簧跟随当前语言所在格。
    let rects = crate::ui::motion::frame::card_rects_state(window, cx, "setup-lang");
    let measured = rects.clone();
    let target = QUICK_LANGUAGES
        .iter()
        .position(|id| *id == current.as_str())
        .or(Some(QUICK_LANGUAGES.len()));
    let frame = crate::ui::motion::frame::sliding_card_frame(
        "setup-lang",
        &rects,
        target,
        &ink,
        window,
        cx,
    );

    let mut grid = div()
        .relative()
        .on_children_prepainted(move |bounds, window, _| {
            crate::ui::motion::frame::measure_card_rects(
                &measured,
                &bounds,
                QUICK_LANGUAGES.len() + 1,
                window,
            );
        })
        .w_full()
        .max_w(px(720.0))
        .flex()
        .flex_wrap()
        .justify_center()
        .gap(px(space::S3));
    grid = grid.child(crate::ui::motion::frame::card_frame_anchor());
    for id in QUICK_LANGUAGES {
        grid = grid.child(language_choice_card(
            id,
            current.as_str(),
            ui,
            &ink,
            window,
            cx,
        ));
    }

    // 第 6 格：跟语言卡一样大的下拉触发器。
    //
    // 以前这里是「更多语言」标题 + 里面一个按钮，整格 86 高，比语言卡高一截，
    // 一排六个方框歪着一块。现在整格就是触发器：文字 + 三角箭头
    // （选了「更多」里的语言，就换成那面旗子 + 语言名），
    // 尺寸、圆角、边框跟语言卡完全一致。
    let native = more_langs_selected(&current);
    let more_text = more_langs_text(&current, ui);
    // 前面那一格二选一：旗子（选了哪种语言）或水平三点（还没选）。
    let more_lead = match more_langs_lead(&current) {
        MoreLangsLead::Flag(flag) => div()
            .flex_shrink_0()
            .child(crate::ui::flags::flag_element(flag, ink.border))
            .into_any_element(),
        MoreLangsLead::Ellipsis => Icon::new(IconName::Ellipsis)
            .small()
            .text_color(ink.muted)
            .into_any_element(),
    };
    // 选了「更多」里的语言时，提示语说清是哪种语言；没选就只说「点开可选别的」。
    let more_tip = if native {
        i18n::queue_language(&label, ui)
    } else {
        t(L::SETUP_LANG_PICK_OTHER).to_owned()
    };
    let trigger = btn::secondary("setup-lang")
        .custom(
            ButtonCustomVariant::new(cx)
                // 状态色只住这一层：variant 的常态边框取 color()、常态字色取
                // foreground（gpui-kit 的 border_color/text_color 对 Custom 的实现），
                // hover/active 也走这里。不要再在 Button 上直写 .border_color/
                // .text_color——那是把同一组值写第二遍，哪层生效靠样式层叠顺序。
                // 选中态由滑动选框表达，触发器本身不再自绘选中色。
                .color(ink.border)
                .foreground(ink.fg)
                .hover(ink.hover)
                .active(ink.accent_soft),
        )
        .w(px(LANG_CARD_W))
        .h(px(LANG_CARD_H))
        .px(px(space::S3))
        .rounded(ButtonRounded::Size(px(radius::CARD)))
        // 边框宽度必须直写：非 outline 的 Custom variant 不加边框边。
        .border_1()
        // 底色也必须直写：variant 常态底色是 color() 与透明的 80% 混色，
        // 界面要的是 surface / accent_soft，只能在实例层压一层；hover 与按压
        // 态仍由上面的 variant 提供，叠在这层之上。
        .bg(ink.surface)
        .accessibility_label(more_tip.clone())
        .tooltip(more_tip)
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(space::S2))
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(space::S2))
                        .child(more_lead)
                        .child(
                            div()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(fs::BODY))
                                .font_weight(FontWeight(500.0))
                                .text_color(ink.fg)
                                .child(more_text),
                        ),
                )
                .child(
                    Icon::new(IconName::ChevronDown)
                        .small()
                        .text_color(ink.faint),
                ),
        );
    let picker = crate::ui::lang_picker::language_popover_flat(
        app,
        crate::ui::lang_picker::LangPickerSpec {
            key: "setup".to_owned(),
            avail: more_languages(),
            current: &current,
            locked: false,
            footer: None,
        },
        trigger,
        OneAsrApp::setup_set_language,
        window,
        cx,
    );
    grid = grid.child(picker);
    grid = grid.when_some(frame, |this, el| this.child(el));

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
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let selected = id == current;
    // 显式句柄才能被测试看见焦点。tab_index 单独用时 GPUI 会另建一个
    // 观察不到的隐式句柄，Enter 和空格对不上这张卡。
    let focus = window.use_keyed_state(
        ElementId::Name(format!("setup-lang-focus-{id}").into()),
        cx,
        |_, cx| cx.focus_handle().tab_stop(true).tab_index(0),
    );
    let focus = focus.read(cx).clone();
    div()
        .id(ElementId::Name(format!("setup-lang-{id}").into()))
        .test_support()
        .track_focus(&focus)
        .tab_index(0)
        .focus_visible(|style| style.border_color(ink.accent))
        .w(px(LANG_CARD_W))
        .h(px(LANG_CARD_H))
        .flex()
        .flex_col()
        .justify_center()
        .px(px(space::S3))
        .rounded(px(radius::CARD))
        .border_1()
        .border_color(ink.border)
        .bg(ink.surface)
        .role(Role::RadioButton)
        .aria_selected(selected)
        .aria_label(i18n::source_language_label(id, ui))
        .hover(|style| style.bg(ink.hover))
        // 只挂 on_click：聚焦的可点击元素在 Enter/Space 松开时会再合成一次
        // 点击，再挂 on_key_down 会触发两次。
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
                        .flex()
                        .items_center()
                        .gap(px(space::S2))
                        // 国旗：一眼认出语种。
                        .child(
                            div()
                                .flex_shrink_0()
                                .child(crate::ui::flags::flag_element(id, ink.border)),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(fs::BODY))
                                .font_weight(FontWeight(500.0))
                                .text_color(ink.fg)
                                .child(i18n::source_language_label(id, ui)),
                        ),
                )
                .when(selected, |this| {
                    this.child(Icon::new(IconName::Check).small().text_color(ink.accent))
                }),
        )
        .into_any_element()
}

fn formats_step(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let (srt, txt, vtt, ass, lrc, json) = app
        .setup
        .as_ref()
        .map(|s| {
            (
                s.output_srt,
                s.output_txt,
                s.output_vtt,
                s.output_ass,
                s.output_lrc,
                s.output_json,
            )
        })
        .unwrap_or((true, false, false, false, false, false));
    let enabled = [srt, txt, vtt, ass, lrc, json]
        .into_iter()
        .filter(|on| *on)
        .count();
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
            srt && enabled == 1,
            &ink,
            cx,
        ))
        .child(format_card(
            "vtt",
            t(L::SETUP_FMT_VTT),
            t(L::SETUP_FMT_VTT_DESC),
            vtt,
            vtt && enabled == 1,
            &ink,
            cx,
        ))
        .child(format_card(
            "ass",
            t(L::SETUP_FMT_ASS),
            t(L::SETUP_FMT_ASS_DESC),
            ass,
            ass && enabled == 1,
            &ink,
            cx,
        ))
        .child(format_card(
            "lrc",
            t(L::SETUP_FMT_LRC),
            t(L::SETUP_FMT_LRC_DESC),
            lrc,
            lrc && enabled == 1,
            &ink,
            cx,
        ))
        .child(format_card(
            "txt",
            t(L::SETUP_FMT_TXT),
            t(L::SETUP_FMT_TXT_DESC),
            txt,
            txt && enabled == 1,
            &ink,
            cx,
        ))
        .child(format_card(
            "json",
            t(L::SETUP_FMT_JSON),
            t(L::SETUP_FMT_JSON_DESC),
            json,
            json && enabled == 1,
            &ink,
            cx,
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
const MODEL_CARD_H: f32 = 124.0;
/// 顶部那张卡占满一行（下面网格里两列加起来也是 820）。
const FEATURED_CARD_W: f32 = 820.0;

/// 一张 ASR 卡的说明：讲的是它适合什么场景。
fn asr_card_desc(base: ModelId) -> &'static str {
    match base {
        ModelId::Qwen3Asr06B => t(L::SETUP_ASR_06B_DESC),
        ModelId::Qwen3Asr17B => t(L::SETUP_ASR_17B_DESC),
        ModelId::FluidSpeechPro => t(L::SETUP_ASR_FLUID_DESC),
        ModelId::CohereTranscribe2B => t(L::SETUP_ASR_COHERE_DESC),
        ModelId::CohereTranscribeNano => t(L::SETUP_ASR_NANO_DESC),
        ModelId::SenseVoiceSmall => t(L::SETUP_ASR_SENSEVOICE_DESC),
        ModelId::Qwen3Asr06BInt8
        | ModelId::Qwen3Asr17BInt8
        | ModelId::CohereTranscribe2BInt8
        | ModelId::CohereTranscribeNanoInt8
        | ModelId::QwenAlignUltra
        | ModelId::OmniAsrCtc300M => t(L::SETUP_ASR_17B_DESC),
    }
}

/// 「更多」展开时的其余模型卡网格。只抽出来被展开分支调用——
/// 收起是向导默认状态，见 `asr_step` 里的 `then`。
fn asr_more_grid(
    app: &OneAsrApp,
    selected: ModelId,
    recommended: ModelId,
    window: &mut Window,
    ink: &Ink,
    tip: &crate::ui::scores::TipHandler,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let mut grid = div()
        .w_full()
        .max_w(px(820.0))
        .flex()
        .flex_wrap()
        .justify_center()
        .gap(px(space::S3));
    for base in ModelId::asr_choices() {
        if base == selected {
            continue;
        }
        // 画廊里每张卡展示的就是点它之后会选中的规格（标准规格）：
        // 不能把顶部卡的量化开关传染给兄弟卡，否则卡面与点选结果对不上。
        grid = grid.child(model_choice_card(
            ModelChoiceSpec {
                base,
                effective: base,
                selected: false,
                paint_selected: true,
                recommended: base == recommended,
                ready: app.model_ready(base),
                desc: asr_card_desc(base),
                width: ASR_CARD_W,
                footer: None,
            },
            window,
            ink,
            tip,
            OneAsrApp::setup_set_asr,
            cx,
        ));
    }
    grid
}

fn asr_step(app: &OneAsrApp, window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let Some(setup) = app.setup.as_ref() else {
        return div().into_any_element();
    };
    let recommended = setup.recommended_asr();
    let selected = setup.asr_base;
    // 评分浮层回调整步建一次、往下传（理由见 models::render）。
    let tip = OneAsrApp::score_tip_handler(cx);

    // 配置项直接挂在选中卡上：规格切换（量化版）、内置时间轴、口语净化——
    // 各自按模型能力出现，跟着选中的卡走，不再单开一格放在最下面（那会和
    // 上面的卡脱节，换卡时还要对着底部面板猜哪张卡的设置）。
    let mut option_rows: Vec<(String, String, Switch)> = Vec::new();
    if setup.asr_base.has_variant() {
        option_rows.push(variant_switch_row(setup, cx));
    }
    if setup.asr_base.has_native_timestamps() {
        option_rows.push((
            t(L::MODELS_NATIVE_TS).to_owned(),
            t(L::MODELS_NATIVE_TS_HINT).to_owned(),
            Switch::new("setup-native-ts")
                .checked(setup.native_timestamps)
                .accessibility_label(t(L::MODELS_NATIVE_TS))
                .on_change(
                    cx.listener(|this, on: &bool, _, cx| this.setup_set_native_timestamps(*on, cx)),
                ),
        ));
    }
    // 「口语净化」只有模型支持时才给：Fluid 与 Cohere 都支持，别的模型没有这根开关。
    if setup.asr_base.supports_clean_mode() {
        option_rows.push((
            t(L::MODELS_CLEAN).to_owned(),
            t(L::MODELS_CLEAN_HINT).to_owned(),
            Switch::new("setup-clean")
                .checked(setup.clean_mode)
                .accessibility_label(t(L::MODELS_CLEAN))
                .on_change(
                    cx.listener(|this, on: &bool, _, cx| this.setup_set_clean_mode(*on, cx)),
                ),
        ));
    }
    let options_footer: Option<AnyElement> = if option_rows.is_empty() {
        None
    } else {
        let mut col = div().flex().flex_col().gap(px(space::S3));
        for (ix, (title, hint, control)) in option_rows.into_iter().enumerate() {
            col = col.child(option_row(&title, &hint, control, &ink, ix > 0));
        }
        Some(col.into_any_element())
    };

    // 顶部那张卡 = 当前选中的模型。刚选完语言时它就是按语言推荐的那一个；
    // 用户从「更多」里换了模型，顶部也跟着换成他选的那张——推荐与选择
    // 不再互相打架（以前会出现「上面写着推荐 Fluid、实际选中的是 Cohere」）。
    let featured = model_choice_card(
        ModelChoiceSpec {
            base: selected,
            effective: setup.effective_asr(),
            selected: true,
            paint_selected: true,
            recommended: selected == recommended,
            ready: app.model_ready(setup.effective_asr()),
            desc: asr_card_desc(selected),
            width: FEATURED_CARD_W,
            footer: options_footer,
        },
        window,
        &ink,
        &tip,
        OneAsrApp::setup_set_asr,
        cx,
    );

    // 置顶卡换卡：内容原地淡入上移（预览面保持稳定，见 motion.md）；
    // 外层高度弹簧跟着量到的卡高走，选项行数变化时下方按钮与网格滑行不跳。
    // 动画键只用基础卡 id：切规格（同卡 int8）不重播淡入。
    let featured_h =
        window.use_keyed_state(ElementId::Name("setup-featured-h".into()), cx, |_, _| {
            Rc::new(Cell::new(0.0f32))
        });
    let h_cell = featured_h.read(cx).clone();
    let measured_h = h_cell.get();
    let p = motion::enter_progress(
        ("setup-featured-in", selected.as_str()),
        cx.theme().motion_tokens().duration_normal,
        window,
        cx,
    );
    let crossfade = div()
        .on_children_prepainted(move |bounds, window, _| {
            let Some(first) = bounds.first() else {
                return;
            };
            let h = f32::from(first.size.height);
            if h > 0.0 && (h - h_cell.get()).abs() > 0.5 {
                h_cell.set(h);
                window.request_animation_frame();
            }
        })
        .child(featured)
        .opacity(p)
        .relative()
        .top(motion::slide_offset(
            p,
            cx.theme().motion_tokens().distance_medium,
            window,
        ));
    let mut featured_slot = div()
        .id(ElementId::Name("setup-featured".into()))
        .test_support()
        .child(crossfade);
    if measured_h > 0.0 {
        let h = spring(
            "setup-featured-h".to_string(),
            measured_h,
            motion::spring_bounded_px(cx),
            window,
            cx,
        );
        featured_slot = featured_slot.h(px(h)).overflow_hidden();
    }
    let featured = featured_slot.into_any_element();

    // 「更多」按钮：其余模型收在它后面。
    let more = div().w_full().flex().justify_center().child(
        btn::secondary("setup-asr-more")
            .label(t(if setup.asr_more_open {
                L::SETUP_ASR_LESS
            } else {
                L::SETUP_ASR_MORE
            }))
            .icon(Icon::new(if setup.asr_more_open {
                IconName::ChevronUp
            } else {
                IconName::ChevronDown
            }))
            .aria_expanded(setup.asr_more_open)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.setup_toggle_asr_more(cx))),
    );

    // 网格只在展开时才建：`bool::then` 的闭包在条件为假时不执行，
    // 收起状态下那四张卡的构造（刻度、回调、字符串）就不用白做一遍。
    let grid = setup
        .asr_more_open
        .then(|| asr_more_grid(app, selected, recommended, window, &ink, &tip, cx));

    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(space::S6))
        .child(step_head(t(L::SETUP_ASR_TITLE), t(L::SETUP_ASR_HINT), &ink))
        .child(featured)
        .child(more)
        .when_some(grid, |this, grid| this.child(grid))
        .into_any_element()
}

/// 规格切换行：Qwen 与 Cohere 2.0 都是原版/量化，标签跟着规格走。
fn variant_switch_row(setup: &SetupState, cx: &mut Context<OneAsrApp>) -> (String, String, Switch) {
    let base = setup.asr_base;
    let variant = base.with_variant(true);
    let label = i18n::setup_variant_label(variant);
    (
        label.clone(),
        i18n::setup_variant_hint(oneasr_core::i18n::ui_lang()).to_owned(),
        Switch::new("setup-variant")
            .checked(setup.asr_variant)
            .accessibility_label(label)
            .on_change(cx.listener(|this, on: &bool, _, cx| this.setup_set_variant(*on, cx))),
    )
}

/// 选项区的一行：标题与说明并排（说明过长就省略），右边是开关。
///
/// 单行排是有原因的：Cohere 同时有规格切换、时间轴、口语净化三项，
/// 两行排的话三根开关撑破固定槽位，把下面的按钮顶出去。
fn option_row(title: &str, hint: &str, control: Switch, ink: &Ink, separated: bool) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(space::S4))
        .when(separated, |this| {
            this.pt(px(space::S3)).border_t_1().border_color(ink.border)
        })
        .child(
            div()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(space::S3))
                .child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(fs::BODY))
                        .text_color(ink.fg)
                        .child(title.to_owned()),
                )
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .child(hint.to_owned()),
                ),
        )
        .child(control)
}

const ALIGN_CARD_W: f32 = 322.0;

fn aligner_step(app: &OneAsrApp, window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let Some(setup) = app.setup.as_ref() else {
        return div().into_any_element();
    };
    let recommended = setup.recommended_aligner();
    let tip = OneAsrApp::score_tip_handler(cx);
    let order = [ModelId::QwenAlignUltra, ModelId::OmniAsrCtc300M];
    // 滑动选框：与语言步同一套机制，弹簧跟随当前时间轴模型所在卡。
    let rects = crate::ui::motion::frame::card_rects_state(window, cx, "setup-aligner");
    let measured = rects.clone();
    let target = order.iter().position(|id| *id == setup.aligner);
    let frame = crate::ui::motion::frame::sliding_card_frame(
        "setup-aligner",
        &rects,
        target,
        &ink,
        window,
        cx,
    );
    let mut cards = div()
        .relative()
        .on_children_prepainted(move |bounds, window, _| {
            crate::ui::motion::frame::measure_card_rects(&measured, &bounds, order.len(), window);
        })
        .w_full()
        .max_w(px(660.0))
        .flex()
        .flex_wrap()
        .justify_center()
        .gap(px(space::S4));
    cards = cards.child(crate::ui::motion::frame::card_frame_anchor());
    for id in order {
        let desc = if id == ModelId::QwenAlignUltra {
            t(L::SETUP_ALIGN_QWEN_DESC)
        } else {
            t(L::SETUP_ALIGN_CTC_DESC)
        };
        cards = cards.child(model_choice_card(
            ModelChoiceSpec {
                base: id,
                effective: id,
                selected: setup.aligner == id,
                paint_selected: false,
                recommended: id == recommended,
                ready: app.model_ready(id),
                desc,
                width: ALIGN_CARD_W,
                footer: None,
            },
            window,
            &ink,
            &tip,
            OneAsrApp::setup_set_aligner,
            cx,
        ));
    }
    cards = cards.when_some(frame, |this, el| this.child(el));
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

/// 从向导草稿推导保存后会跑的 `PipelinePlan`（与 `apply_setup_draft` 写入的时间轴/格式同规则）。
pub(crate) fn setup_planned_pipeline(
    draft: &SetupState,
    base: &Settings,
) -> oneasr_core::PipelinePlan {
    let mut s = base.clone();
    s.output_srt = draft.output_srt;
    s.output_txt = draft.output_txt;
    s.output_vtt = draft.output_vtt;
    s.output_ass = draft.output_ass;
    s.output_lrc = draft.output_lrc;
    s.output_json = draft.output_json;
    s.select_asr_model(draft.effective_asr());
    let asr_base = draft.effective_asr().asr_base();
    let timing = if draft.native_timestamps && asr_base.has_native_timestamps() {
        oneasr_core::settings::AsrTiming::Builtin
    } else {
        oneasr_core::settings::AsrTiming::Aligner(draft.aligner)
    };
    s.set_asr_timing(asr_base, timing);
    oneasr_core::PipelinePlan::for_transcribe(&s, &Default::default())
}

pub(crate) fn setup_done_timing_text(
    plan: &oneasr_core::PipelinePlan,
    lang: oneasr_core::i18n::UiLang,
) -> String {
    if !plan.wants_timed_output() {
        L::TIMING_NONE.get(lang).to_owned()
    } else {
        match plan.timing() {
            oneasr_core::TimingSource::Native => L::MODELS_BADGE_NATIVE_TIMING.get(lang).to_owned(),
            oneasr_core::TimingSource::Aligner(id) => id.label(lang).to_owned(),
        }
    }
}

fn done_step(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let Some(setup) = app.setup.as_ref() else {
        return div().into_any_element();
    };
    let missing_count = setup
        .required_models()
        .iter()
        .filter(|id| !app.model_ready(**id))
        .count();
    let all_ready = missing_count == 0;
    let (title, hint) = if all_ready {
        (t(L::SETUP_DONE_READY_TITLE), t(L::SETUP_DONE_READY_HINT))
    } else {
        (t(L::SETUP_DONE_SAVED_TITLE), t(L::SETUP_DONE_SAVED_HINT))
    };
    let lang = oneasr_core::i18n::ui_lang();
    let plan = setup_planned_pipeline(setup, app.settings());
    let align_text = setup_done_timing_text(&plan, lang);
    let formats = setup
        .output_srt
        .then_some("SRT")
        .into_iter()
        .chain(setup.output_ass.then_some("ASS"))
        .chain(setup.output_lrc.then_some("LRC"))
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
                    "setup-done-language",
                    t(L::SETUP_STEP_NAME_LANGUAGE),
                    i18n::source_language_label(&setup.language, oneasr_core::i18n::ui_lang()),
                    &ink,
                ))
                .child(summary_row(
                    "setup-done-formats",
                    t(L::SETUP_STEP_NAME_FORMATS),
                    formats,
                    &ink,
                ))
                .child(summary_row(
                    "setup-done-asr",
                    t(L::SETUP_STEP_NAME_ASR),
                    setup
                        .effective_asr()
                        .label(oneasr_core::i18n::ui_lang())
                        .to_owned(),
                    &ink,
                ))
                .child(summary_row(
                    "setup-done-timing",
                    t(L::SETUP_STEP_NAME_ALIGNER),
                    align_text,
                    &ink,
                ))
                .when(missing_count > 0, |card| {
                    card.child(summary_row(
                        "setup-done-missing",
                        t(L::SETUP_DONE_MISSING_LABEL),
                        i18n::setup_done_missing_count(lang, missing_count),
                        &ink,
                    ))
                }),
        )
        .into_any_element()
}

fn summary_row(id: &'static str, label: &str, value: String, ink: &Ink) -> Div {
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
                .id(id)
                .test_support()
                .min_w_0()
                .text_right()
                .text_size(px(fs::BODY))
                .text_color(ink.fg)
                .aria_label(value.clone())
                .child(value),
        )
}

fn format_card(
    id: &'static str,
    title: &'static str,
    desc: &'static str,
    checked: bool,
    only_one: bool,
    ink: &Ink,
    cx: &mut Context<OneAsrApp>,
) -> impl IntoElement {
    // 最后一种格式：复选框禁用，悬停文案与设置页同一句。
    // 禁用的复选框会把点击冒泡到卡片，卡片这里也必须空操作。
    let weak = cx.entity().downgrade();
    let check = Checkbox::new(ElementId::Name(format!("setup-fmt-{id}").into()))
        .checked(checked)
        .disabled(only_one)
        .label(title)
        .tooltip(if only_one { t(L::S_ONE_FORMAT) } else { title })
        // 复选框本身就是键盘可达的开关（Tab 停上去，Space/Enter 切换）：
        // 回调必须直连到格式开关，同时阻断冒泡，免得卡片再点一次抵销。
        .on_change(move |on: &bool, _window, cx| {
            let on = *on;
            let _ = weak.update(cx, |this, cx| {
                this.setup_set_format(id, on, cx);
            });
            cx.stop_propagation();
        });
    div()
        .id(ElementId::Name(format!("setup-fmt-card-{id}").into()))
        .test_support()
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
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            if only_one {
                return;
            }
            this.setup_set_format(id, !checked, cx);
        }))
        .child(check)
        .child(
            div()
                .text_size(px(fs::META))
                .line_height(crate::design::line_meta())
                .text_color(ink.muted)
                .child(desc),
        )
}

/// 向导模型卡的静态规格：身份、选中、就绪、宽度与页脚同住一个结构体。
struct ModelChoiceSpec {
    base: ModelId,
    effective: ModelId,
    selected: bool,
    paint_selected: bool,
    recommended: bool,
    ready: bool,
    desc: &'static str,
    width: f32,
    footer: Option<AnyElement>,
}

fn model_choice_card(
    spec: ModelChoiceSpec,
    window: &mut Window,
    ink: &Ink,
    tip: &crate::ui::scores::TipHandler,
    on_pick: fn(&mut OneAsrApp, ModelId, &mut Context<OneAsrApp>),
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ModelChoiceSpec {
        base,
        effective,
        selected,
        paint_selected,
        recommended,
        ready,
        desc,
        width,
        footer,
    } = spec;
    let label = effective.label(oneasr_core::i18n::ui_lang());
    let size = i18n::format_size(oneasr_core::model::model_total_bytes(effective));
    // paint_selected=false 时选中态只由外层滑动选框表达（时间轴步）。
    let paint = selected && paint_selected;
    let border = if paint { ink.accent } else { ink.border };
    let bg = if paint { ink.accent_soft } else { ink.surface };
    let id = ElementId::Name(format!("setup-model-{}", base.as_str()).into());
    let aria = format!("{label} · {size}");
    let focus = crate::ui::keyed_tab_focus(
        window,
        cx,
        ElementId::Name(format!("setup-model-focus-{}", base.as_str()).into()),
    );

    let pill = |text: &str| {
        div()
            .px(px(space::S2))
            .py(px(space::S1))
            .rounded(px(radius::PILL))
            .bg(ink.accent)
            .text_color(ink.on_accent)
            .text_size(px(fs::META))
            .whitespace_nowrap()
            .child(text.to_owned())
    };

    // 卡头：左边是名字 +「推荐」徽章，右边统一是就绪状态。
    // 选中的卡不挂「已选择」徽章——选中本来就由边框与底色说清楚了。
    let head = div()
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
                        .text_size(px(fs::CARD_TITLE))
                        .font_weight(FontWeight(600.0))
                        .text_color(ink.fg)
                        .child(label),
                )
                // 没有徽章的卡留一个看不见的占位：徽章出现时卡头行的高度才不会跳。
                .child(if recommended {
                    pill(t(L::SETUP_RECOMMENDED))
                } else {
                    pill(" ").invisible()
                }),
        )
        .child(
            div()
                .id(ElementId::Name(
                    format!("setup-model-status-{}", base.as_str()).into(),
                ))
                .test_support()
                .flex_shrink_0()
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

    // 主体：说明 + 体积 + 精度/速度刻度。
    let body = div()
        .w_full()
        .flex_1()
        .flex()
        .flex_col()
        .justify_between()
        .gap(px(space::S2))
        .child(head)
        .child(
            div()
                .w_full()
                .flex()
                .items_start()
                .justify_between()
                .gap(px(space::S3))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .text_size(px(fs::META))
                        .line_height(crate::design::line_meta())
                        .text_color(ink.muted)
                        .child(desc),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .font_features(crate::design::tabular())
                        .child(size),
                ),
        )
        // 精度与速度：与模型页同一套刻度，鼠标停上去看明细。
        .child(crate::ui::scores::meter(effective, ink, true, tip.clone()));

    div()
        .id(id)
        .test_support()
        .w(px(width))
        // 无配置项时保持固定卡高（网格等高）；带配置项时高度随内容长，
        // 配置区就挂在卡底（见 asr_step 的 options_footer）。
        .when(footer.is_none(), |this| this.h(px(MODEL_CARD_H)))
        .flex()
        .flex_col()
        .gap(px(space::S2))
        .p(px(space::S4))
        .rounded(px(radius::PANEL))
        .border_2()
        .border_color(border)
        .bg(bg)
        .hover(|style| style.bg(if paint { ink.accent_soft } else { ink.hover }))
        .track_focus(&focus)
        .role(Role::RadioButton)
        .aria_label(aria)
        .aria_selected(selected)
        .tab_index(0)
        .focus_visible(|style| style.border_color(ink.accent))
        // 只挂 on_click：Enter/Space 由原生可点击元素合成为同一次点击。
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| on_pick(this, base, cx)))
        .child(body)
        .when_some(footer, |this, footer| {
            this.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(space::S3))
                    .pt(px(space::S3))
                    .border_t_1()
                    .border_color(ink.border)
                    .child(footer),
            )
        })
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
        btn::danger_icon(
            ElementId::Name(format!("setup-cancel-{key}").into()),
            IconName::X,
            t(L::SETUP_CANCEL),
        )
        .small()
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
                btn::icon(
                    ElementId::Name(format!("setup-dir-{key}").into()),
                    IconName::FolderOpen,
                    t(L::SETUP_PICK_DIR_TIP),
                )
                .small()
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.pick_dir(DirTarget::Model(id), cx)
                })),
            )
            .child(
                btn::icon(
                    ElementId::Name(format!("setup-dl-{key}").into()),
                    IconName::Download,
                    dl_tip,
                )
                .small()
                .on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.download_model_id(id, cx)),
                ),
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
        // 样本用没有自带时间轴的 Qwen 0.6B（默认 ASR 已是 Cohere Nano，
        // 它自带时间轴，向导的「要不要时间轴模型」判据测不出来）。
        SetupState::from_settings(&Settings {
            asr_model: ModelId::Qwen3Asr06B.as_str().into(),
            ..Settings::default()
        })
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

        // 仅勾选 LRC 且当前模型无内置时间轴时，仍需要对齐器。
        s.output_txt = false;
        s.output_lrc = true;
        assert!(s.needs_aligner());
        assert!(s.required_models().contains(&s.aligner));
    }

    #[test]
    fn switching_spec_changes_the_effective_model() {
        let mut s = state();
        s.asr_base = ModelId::Qwen3Asr06B;
        s.asr_variant = false;
        assert_eq!(s.effective_asr(), ModelId::Qwen3Asr06B);
        s.asr_variant = true;
        assert_eq!(s.effective_asr(), ModelId::Qwen3Asr06BInt8);

        // Cohere 2.0 的另一个规格是量化版（Nano 自成一卡，不走这里）。
        s.asr_base = ModelId::CohereTranscribe2B;
        s.asr_variant = false;
        assert_eq!(s.effective_asr(), ModelId::CohereTranscribe2B);
        s.asr_variant = true;
        assert_eq!(s.effective_asr(), ModelId::CohereTranscribe2BInt8);
    }

    #[test]
    fn done_summary_timing_matches_plan_without_missing_suffix() {
        use oneasr_core::i18n::UiLang;
        let base = Settings::default();
        let mut s = super::SetupState::from_settings(&base);
        s.output_srt = false;
        s.output_vtt = false;
        s.output_ass = false;
        s.output_json = false;
        s.output_txt = true;
        let txt_plan = super::setup_planned_pipeline(&s, &base);
        assert!(!txt_plan.wants_timed_output());
        assert_eq!(
            super::setup_done_timing_text(&txt_plan, UiLang::Zh),
            "无需时间轴"
        );
        assert_eq!(
            super::setup_done_timing_text(&txt_plan, UiLang::En),
            "No timeline needed"
        );

        s.output_srt = true;
        s.output_txt = false;
        s.asr_base = ModelId::CohereTranscribe2B;
        s.asr_variant = false;
        s.native_timestamps = true;
        let native_plan = super::setup_planned_pipeline(&s, &base);
        assert_eq!(
            super::setup_done_timing_text(&native_plan, UiLang::Zh),
            "内置时间轴"
        );

        s.native_timestamps = false;
        s.aligner = ModelId::QwenAlignUltra;
        let ext_plan = super::setup_planned_pipeline(&s, &base);
        assert_eq!(
            super::setup_done_timing_text(&ext_plan, UiLang::Zh),
            "ForcedAligner Ultra"
        );
        assert_eq!(
            super::setup_done_timing_text(&ext_plan, UiLang::En),
            "ForcedAligner Ultra"
        );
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
    fn the_recommendation_follows_the_chosen_language() {
        // Cohere 覆盖的 14 种语言：中文英文都是 5.0 分，日韩阿拉伯越南也都在它的 14 语里。
        for lang in [
            "zh", "en", "ja", "ko", "ar", "de", "el", "es", "fr", "it", "nl", "pl", "pt", "vi",
        ] {
            assert_eq!(
                super::recommended_asr_for_language(lang),
                ModelId::CohereTranscribe2B,
                "{lang} 应推荐 Cohere Transcribe 2.0"
            );
        }
        // 自动识别：只有 Cohere 既能自动识别，又给得出英文 5.0。
        assert_eq!(
            super::recommended_asr_for_language("auto"),
            ModelId::CohereTranscribe2B,
            "自动识别应推荐 Cohere Transcribe 2.0"
        );
        // 只有 Fluid 能转的 9 种语言：别的模型不支持，推荐 Fluid 才对。
        for lang in ["uk", "bg", "hr", "et", "lv", "lt", "mt", "sk", "sl"] {
            assert_eq!(
                super::recommended_asr_for_language(lang),
                ModelId::FluidSpeechPro,
                "{lang} 只有 Fluid Speech Pro 能转"
            );
        }
        // 其余：Qwen3-ASR 0.6B 兜底（它覆盖 30 语）。
        for lang in [
            "yue", "ru", "cs", "sv", "da", "fi", "hu", "ro", "id", "th", "tr", "hi", "ms", "fil",
            "fa", "mk",
        ] {
            assert_eq!(
                super::recommended_asr_for_language(lang),
                ModelId::Qwen3Asr06B,
                "{lang} 应推荐 Qwen3-ASR 0.6B"
            );
        }
    }

    #[test]
    fn the_recommended_model_always_covers_the_chosen_language() {
        // 推荐错语种是最糟的一种错：用户照着推荐下模型，结果那个模型根本不会这门语言。
        for language in oneasr_core::lang::ALL_LANGUAGES {
            let recommended = super::recommended_asr_for_language(language.id);
            assert!(
                recommended.supports_language(language.id),
                "{} 推荐的 {} 不支持这个语言",
                language.id,
                recommended.as_str()
            );
        }
        assert!(
            super::recommended_asr_for_language("auto").supports_language("auto"),
            "自动识别也要有模型接得住"
        );
    }

    #[test]
    fn languages_outside_the_aligner_eleven_recommend_qwen_plus_ctc() {
        for lang in ["th", "id", "hi"] {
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
    fn the_more_languages_cell_reads_more_and_follows_the_picked_language() {
        use oneasr_core::i18n::UiLang;

        // 快捷卡上的语言：第 6 格只写「更多」，不再顶着「更多语言」四个字。
        for id in super::QUICK_LANGUAGES {
            assert!(
                !super::more_langs_selected(id),
                "{id} 在快捷卡上，不算「更多」"
            );
            assert_eq!(super::more_langs_text(id, UiLang::Zh), "更多");
            assert_eq!(super::more_langs_text(id, UiLang::En), "More");
        }

        // 没选「更多」里的语言时前面放水平三点，不放旗子——
        // 地球图是「自动检测」那一格的东西。
        assert_eq!(super::more_langs_lead("zh"), super::MoreLangsLead::Ellipsis);
        assert_eq!(
            super::more_langs_lead("fr"),
            super::MoreLangsLead::Flag("fr")
        );

        // 「更多」里的语言被选中：第 6 格改成显示那个语言，六个方框才有一个标着选中。
        assert!(super::more_langs_selected("fr"));
        assert_eq!(
            super::more_langs_text("fr", UiLang::Zh),
            crate::i18n::source_language_label("fr", UiLang::Zh)
        );
        assert_ne!(super::more_langs_text("fr", UiLang::Zh), "更多");
    }

    #[test]
    fn native_timestamps_skips_aligner_step_symmetrically() {
        let mut s = state();
        s.asr_base = ModelId::FluidSpeechPro;
        s.output_srt = true;
        s.native_timestamps = true;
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

        s.native_timestamps = false;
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

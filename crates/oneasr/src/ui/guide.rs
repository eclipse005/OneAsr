//! 指南屏：回答"我还缺什么才能开始转写"。
//!
//! 四步全部给**真实状态**（不是勾选清单）：模型、输出格式、转过没有、文稿对齐。
//! 每一步都配一个当场能做的动作，用户不需要先去别的屏找入口。

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Icon, Sizable, Size};
use gpui_kit::*;

use crate::app::{DirTarget, DownloadTarget, OneAsrApp};
use crate::design::ink;
use crate::design::tokens::{fs, radius, size, space};
use crate::i18n::{self, L, t};
use crate::ui::manual::{self, ManualTab};
use oneasr_core::ModelId;
use oneasr_core::i18n::Str;

/// 指南内部：首页 / 说明书。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Home,
    Manual(ManualTab),
}

impl Page {
    /// 返回上一层；首页没有上一层。
    pub(crate) fn parent(self) -> Self {
        match self {
            Self::Manual(_) | Self::Home => Self::Home,
        }
    }
}

/// 一张模型卡的内容。事实字段先按已核实的写，未知不编。
pub(super) struct ModelCard {
    pub(super) id: ModelId,
    pub(super) family: &'static str,
    pub(super) type_label: Str,
    pub(super) params: &'static str,
    pub(super) precision: &'static str,
    pub(super) languages: Str,
    pub(super) summary: Str,
    /// 卡面给用户看的三件事：这东西多大、干什么用、什么时候才需要下。
    /// 参数量 / 精度那类词汇挪到背面「规格」，正面只留能直接做决定的。
    pub(super) usage: Str,
    pub(super) when: Str,
    pub(super) fit: &'static [Str],
    pub(super) avoid: &'static [Str],
    pub(super) arch: &'static str,
    pub(super) developer: &'static str,
    pub(super) license: Str,
    pub(super) source: Str,
    pub(super) watermark: &'static str,
    /// 是否支持 int8 量化；只作为卡上的标签，不再单独建卡。
    pub(super) quant: Option<Str>,
}

const FIT_06B: [Str; 3] = [L::MODEL_06B_FIT_1, L::MODEL_06B_FIT_2, L::MODEL_06B_FIT_3];
const AVOID_06B: [Str; 2] = [L::MODEL_06B_AVOID_1, L::MODEL_06B_AVOID_2];

const CARD_06B: ModelCard = ModelCard {
    id: ModelId::Qwen3Asr06B,
    family: "Qwen3-ASR",
    type_label: L::MODEL_TYPE_ASR,
    params: "0.6B",
    precision: "fp16",
    languages: L::MODEL_LANG_MULTI,
    summary: L::MODEL_06B_SUMMARY,
    usage: L::MODEL_USE_TRANSCRIBE,
    when: L::MODEL_WHEN_REQUIRED,
    fit: &FIT_06B,
    avoid: &AVOID_06B,
    arch: "Qwen3-ASR",
    developer: "Qwen",
    license: L::MODEL_LICENSE_SEE,
    source: L::MODEL_SOURCE_QWEN,
    watermark: "0.6B",
    quant: Some(L::MODEL_QUANT_INT8),
};

const FIT_17B: [Str; 3] = [L::MODEL_17B_FIT_1, L::MODEL_17B_FIT_2, L::MODEL_17B_FIT_3];
const AVOID_17B: [Str; 2] = [L::MODEL_17B_AVOID_1, L::MODEL_17B_AVOID_2];

const CARD_17B: ModelCard = ModelCard {
    id: ModelId::Qwen3Asr17B,
    family: "Qwen3-ASR",
    type_label: L::MODEL_TYPE_ASR,
    params: "1.7B",
    precision: "fp16",
    languages: L::MODEL_LANG_MULTI,
    summary: L::MODEL_17B_SUMMARY,
    usage: L::MODEL_USE_TRANSCRIBE,
    when: L::MODEL_WHEN_REQUIRED,
    fit: &FIT_17B,
    avoid: &AVOID_17B,
    arch: "Qwen3-ASR",
    developer: "Qwen",
    license: L::MODEL_LICENSE_SEE,
    source: L::MODEL_SOURCE_QWEN,
    watermark: "1.7B",
    quant: Some(L::MODEL_QUANT_INT8),
};

const FIT_CTC: [Str; 3] = [L::MODEL_CTC_FIT_1, L::MODEL_CTC_FIT_2, L::MODEL_CTC_FIT_3];
const AVOID_CTC: [Str; 1] = [L::MODEL_CTC_AVOID_1];

const CARD_CTC: ModelCard = ModelCard {
    id: ModelId::OmniAsrCtc300M,
    family: "omniASR-CTC",
    type_label: L::MODEL_TYPE_ALIGN,
    params: "300M",
    precision: "—",
    languages: L::MODEL_LANG_DASH,
    summary: L::MODEL_CTC_SUMMARY,
    usage: L::MODEL_USE_SCRIPT,
    when: L::MODEL_WHEN_SCRIPT,
    fit: &FIT_CTC,
    avoid: &AVOID_CTC,
    arch: "Wav2Vec2-CTC",
    developer: "Meta",
    license: L::MODEL_LICENSE_APACHE,
    source: L::MODEL_SOURCE_CTC,
    watermark: "300M",
    quant: None,
};

const FIT_QWEN_ALIGN: [Str; 2] = [L::MODEL_QWEN_ALIGN_FIT_1, L::MODEL_QWEN_ALIGN_FIT_2];
const AVOID_QWEN_ALIGN: [Str; 1] = [L::MODEL_QWEN_ALIGN_AVOID_1];

const CARD_QWEN_ALIGN: ModelCard = ModelCard {
    id: ModelId::QwenAlignUltra,
    family: "ForcedAligner",
    type_label: L::MODEL_TYPE_ALIGN,
    params: "Ultra",
    precision: "—",
    languages: L::MODEL_LANG_DASH,
    summary: L::MODEL_QWEN_ALIGN_SUMMARY,
    usage: L::MODEL_USE_ALIGN,
    when: L::MODEL_WHEN_SUBTITLE,
    fit: &FIT_QWEN_ALIGN,
    avoid: &AVOID_QWEN_ALIGN,
    arch: "Qwen3-ASR TokenClassification + Local Head",
    developer: "eclipse005",
    license: L::MODEL_LICENSE_SEE,
    source: L::MODEL_SOURCE_QWEN_ULTRA,
    watermark: "Ultra",
    quant: None,
};

const FIT_SENSEVOICE: [Str; 3] = [
    L::MODEL_SENSEVOICE_FIT_1,
    L::MODEL_SENSEVOICE_FIT_2,
    L::MODEL_SENSEVOICE_FIT_3,
];
const AVOID_SENSEVOICE: [Str; 2] = [L::MODEL_SENSEVOICE_AVOID_1, L::MODEL_SENSEVOICE_AVOID_2];

const CARD_SENSEVOICE: ModelCard = ModelCard {
    id: ModelId::SenseVoiceSmall,
    family: "SenseVoice",
    type_label: L::MODEL_TYPE_ASR,
    params: "—",
    precision: "—",
    languages: L::MODEL_LANG_FIVE,
    summary: L::MODEL_SENSEVOICE_SUMMARY,
    usage: L::MODEL_USE_HOTWORD,
    when: L::MODEL_WHEN_HOTWORD,
    fit: &FIT_SENSEVOICE,
    avoid: &AVOID_SENSEVOICE,
    arch: "SenseVoice",
    developer: "FunAudioLLM",
    license: L::MODEL_LICENSE_SEE,
    source: L::MODEL_SOURCE_SENSEVOICE,
    watermark: "SV",
    quant: None,
};

pub(super) fn model_card(id: ModelId) -> Option<&'static ModelCard> {
    Some(match id {
        ModelId::Qwen3Asr06B => &CARD_06B,
        ModelId::Qwen3Asr17B => &CARD_17B,
        ModelId::OmniAsrCtc300M => &CARD_CTC,
        ModelId::QwenAlignUltra => &CARD_QWEN_ALIGN,
        ModelId::SenseVoiceSmall => &CARD_SENSEVOICE,
        // int8 是同一张卡上的量化标签，不再单独建卡。
        ModelId::Qwen3Asr06BInt8 | ModelId::Qwen3Asr17BInt8 => return None,
    })
}

/// 模型库从左到右的顺序（5 张基础模型卡）。
pub(super) const LIBRARY_ORDER: [ModelId; 5] = [
    ModelId::Qwen3Asr06B,
    ModelId::Qwen3Asr17B,
    ModelId::OmniAsrCtc300M,
    ModelId::QwenAlignUltra,
    ModelId::SenseVoiceSmall,
];

/// 这一屏的“就绪”判据：模型 + 至少一种输出格式。
fn all_ready(app: &OneAsrApp) -> bool {
    let (asr, aligner) = app.engine_status();
    let formats = [
        app.settings.output_srt,
        app.settings.output_txt,
        app.settings.output_ass,
    ]
    .into_iter()
    .filter(|v| *v)
    .count();
    asr.ready && (aligner.ready || aligner.skipped.is_some()) && formats > 0
}

/// 顶条左侧：首页是就绪状态；说明书是返回 + 当前对象。
pub fn context(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    match app.guide_page {
        Page::Home => home_context(app, cx),
        Page::Manual(_) => subpage_context(t(L::M_TITLE), t(L::NAV_GUIDE), cx),
    }
}

fn home_context(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let ready = all_ready(app);
    div()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .child(
            Icon::new(if ready {
                IconName::CircleCheck
            } else {
                IconName::TriangleAlert
            })
            .with_size(Size::Size(px(18.0)))
            .text_color(if ready { ink.success } else { ink.warn }),
        )
        .child(
            div()
                .text_size(px(fs::BODY))
                .text_color(ink.fg)
                .child(if ready {
                    t(L::GUIDE_ALL_READY)
                } else {
                    t(L::GUIDE_STEPS_LEFT)
                }),
        )
        .into_any_element()
}

/// 子页顶条：“← 上一层 + 当前对象”。返回是 Button，不是 Link。
fn subpage_context(
    title: &'static str,
    back: &'static str,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    div()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .child(
            Button::new("guide-back")
                .ghost()
                .small()
                .icon(IconName::ArrowLeft)
                .label(back)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.guide_back(cx))),
        )
        // 上一级与当前页之间的分隔：只有「← 指南 说明书」时，用户分不清
        // 这两个词哪个是位置、哪个能点。
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child("/"),
        )
        .child(
            div()
                .text_size(px(fs::BODY))
                .font_weight(FontWeight(500.0))
                .text_color(ink.fg)
                .child(title),
        )
        .into_any_element()
}

/// 顶条右侧：首页给「说明书」常驻入口 + 当前该做的那一个动作；
/// 说明书的子页保持纯阅读，不放动作。
pub fn actions(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    if app.guide_page != Page::Home {
        return div().into_any_element();
    }
    let manual = Button::new("guide-manual")
        .ghost()
        .icon(IconName::BookOpenText)
        .label(t(L::M_TITLE))
        .on_click(
            cx.listener(|this, _: &ClickEvent, _, cx| this.open_manual(ManualTab::Features, cx)),
        );
    let action: Option<Button> = if all_ready(app) {
        Some(
            Button::new("guide-go-queue")
                .primary()
                .icon(IconName::ListChecks)
                .label(t(L::GUIDE_GO_QUEUE))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.finish_welcome(cx))),
        )
    } else if !app.settings.welcome_done {
        Some(
            Button::new("guide-skip")
                .ghost()
                .label(t(L::GUIDE_SKIP))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.finish_welcome(cx))),
        )
    } else {
        None
    };
    let mut row = div().flex().items_center().gap(px(space::S2)).child(manual);
    if let Some(action) = action {
        row = row.child(action);
    }
    row.into_any_element()
}

pub fn render(app: &OneAsrApp, window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
    match app.guide_page {
        Page::Home => home(app, window, cx),
        Page::Manual(tab) => manual::render(app, tab, window, cx),
    }
}

fn home(app: &OneAsrApp, window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    // 窄窗把动作收到文字下方：320px 固定动作列在英文 880 宽下会压进说明列。
    let stacked = window.viewport_size().width < px(1000.0);
    let (asr, aligner) = app.engine_status();
    let formats = [
        app.settings.output_srt,
        app.settings.output_txt,
        app.settings.output_ass,
    ]
    .into_iter()
    .filter(|v| *v)
    .count();
    let done = app.stats.tasks_ok;
    let models_ready = asr.ready && (aligner.ready || aligner.skipped.is_some());
    let all_ready = models_ready && formats > 0;

    // 一条列表 + 行间 1px 分隔线，不再给每一步各套一张描边卡片。
    let mut steps = div()
        .flex()
        .flex_col()
        .border_t_1()
        .border_color(ink.border);

    // ① 模型：两个动作都指向**缺的那一个**。只缺对齐器时把 ASR 目录
    // 再选一遍是无效动作（走查 P2-1 的兄弟问题）。
    let (missing_dir, missing_download) = if !asr.ready {
        (DirTarget::Asr, DownloadTarget::Asr)
    } else {
        (DirTarget::Aligner, DownloadTarget::Aligner)
    };
    let pick_model = Button::new("guide-pick-model")
        .icon(IconName::FolderOpen)
        .label(t(L::GUIDE_PICK_MODEL))
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.pick_dir(missing_dir, cx)));
    let settings_btn = Button::new("guide-open-settings")
        .ghost()
        .icon(IconName::Settings)
        .label(t(L::GUIDE_GO_SETTINGS))
        .on_click(
            cx.listener(|this, _: &ClickEvent, window, cx| this.open_settings_models(window, cx)),
        );
    let download_btn = Button::new("guide-download")
        .icon(IconName::Download)
        .label(t(L::GUIDE_DOWNLOAD))
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.download_model(missing_download, cx)
        }));
    let mut model_actions = div()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .child(if all_ready {
            pick_model.ghost()
        } else {
            pick_model.secondary()
        });
    // 模型不在位时把“下载”直接给出来，不用先去设置屏找（契约 #78）。
    if !models_ready {
        model_actions = model_actions.child(download_btn.secondary());
    } else {
        model_actions = model_actions.child(download_btn.ghost());
    }
    model_actions = model_actions.child(settings_btn);
    steps = steps.child(step(
        "1",
        if models_ready {
            StepState::Done
        } else {
            StepState::Pending
        },
        t(L::GUIDE_STEP_MODEL).to_owned(),
        if models_ready {
            i18n::guide_models_ready(&asr.label, &aligner.label)
        } else {
            let missing = if !asr.ready { &asr } else { &aligner };
            // 状态栏放短句；core 的完整文件名清单留在日志/复制里。
            i18n::guide_model_short(
                &missing.label,
                i18n::engine_reason(missing.reason.as_deref().unwrap_or("")),
            )
        },
        model_actions,
        &ink,
        stacked,
    ));

    // ② 输出格式
    let output_btn = Button::new("guide-output")
        .icon(IconName::FileText)
        .label(t(L::GUIDE_GO_OUTPUT))
        .on_click(
            cx.listener(|this, _: &ClickEvent, window, cx| this.open_settings_output(window, cx)),
        );
    steps = steps.child(step(
        "2",
        if formats > 0 {
            StepState::Done
        } else {
            StepState::Pending
        },
        t(L::GUIDE_STEP_OUTPUT).to_owned(),
        if formats > 0 {
            i18n::guide_formats(formats)
        } else {
            t(L::GUIDE_NO_FORMAT).to_owned()
        },
        if all_ready {
            output_btn.ghost()
        } else {
            output_btn.secondary()
        },
        &ink,
        stacked,
    ));

    // ③ 转第一个文件：没就绪时它是唯一的主操作；已经就绪就把主操作让给顶部「去队列」。
    let add_btn = Button::new("guide-add")
        .icon(IconName::Plus)
        .label(t(L::GUIDE_ADD_FILE))
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.pick_files(cx)));
    let file_title = if done > 0 {
        t(L::GUIDE_STEP_FILE_MORE)
    } else {
        t(L::GUIDE_STEP_FILE)
    };
    steps = steps.child(step(
        "3",
        if all_ready {
            StepState::Ready
        } else {
            StepState::Pending
        },
        file_title.to_owned(),
        if done > 0 {
            i18n::guide_done(done)
        } else {
            t(L::GUIDE_DRAG_HINT).to_owned()
        },
        if all_ready {
            add_btn.ghost()
        } else {
            add_btn.secondary()
        },
        &ink,
        stacked,
    ));

    // ④ 文稿对齐：产品的第二条核心路径；指南不能只讲“转写”。
    let script_btn = Button::new("guide-script")
        .icon(IconName::FileText)
        .label(t(L::GUIDE_GO_SCRIPT))
        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
            this.go_screen(crate::ui::Screen::Transcript, window, cx);
        }));
    steps = steps.child(step(
        "4",
        if all_ready {
            StepState::Ready
        } else {
            StepState::Pending
        },
        t(L::GUIDE_STEP_SCRIPT).to_owned(),
        t(L::GUIDE_SCRIPT_HINT).to_owned(),
        if all_ready {
            script_btn.ghost()
        } else {
            script_btn.secondary()
        },
        &ink,
        stacked,
    ));

    // 与说明书用同一条整页宽度、同样居中：两页之间来回切时，正文左沿不会跳。
    div()
        .id("guide-home")
        .flex_1()
        .min_h_0()
        .w_full()
        .px(px(space::S5))
        .overflow_y_scrollbar()
        .flex()
        .flex_col()
        .items_center()
        .child(
            div()
                .w_full()
                .max_w(px(size::PAGE_MAX))
                .flex()
                .flex_col()
                .gap(px(space::S5))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(space::S1))
                        .child(
                            div()
                                .text_size(px(fs::SECTION))
                                .font_weight(FontWeight(600.0))
                                .text_color(ink.fg)
                                .child(t(L::GUIDE_TITLE)),
                        )
                        .child(
                            div()
                                .text_size(px(fs::META))
                                .text_color(ink.faint)
                                .child(t(L::GUIDE_HINT)),
                        ),
                )
                .child(steps)
                .child(manual_entry(cx)),
        )
        .into_any_element()
}

/// 首页的“说明书”入口。
fn manual_entry(cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    div()
        .id("guide-manual-entry")
        .role(Role::Button)
        .aria_label(t(L::M_TITLE))
        .tab_index(0)
        .focus_visible(|style| style.border_2().border_color(ink.accent))
        .on_click(
            cx.listener(|this, _: &ClickEvent, _, cx| this.open_manual(ManualTab::Features, cx)),
        )
        .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
            if ev.keystroke.key == "enter" || ev.keystroke.key == " " {
                this.open_manual(ManualTab::Features, cx);
                cx.stop_propagation();
            }
        }))
        .w_full()
        .flex()
        .items_center()
        .gap(px(space::S3))
        .p(px(space::S3))
        .rounded(px(radius::CARD))
        .border_1()
        .border_color(ink.border)
        .bg(ink.surface)
        .hover(|style| style.bg(ink.hover))
        .child(
            div()
                .size(px(36.0))
                .rounded(px(radius::CONTROL))
                .bg(ink.raised)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Icon::new(IconName::BookOpenText)
                        .small()
                        .text_color(ink.muted),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(fs::BODY))
                        .font_weight(FontWeight(500.0))
                        .text_color(ink.fg)
                        .child(t(L::M_TITLE)),
                )
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.faint)
                        .child(t(L::M_DESC)),
                ),
        )
        .child(
            Icon::new(IconName::ChevronRight)
                .small()
                .text_color(ink.faint),
        )
        .into_any_element()
}

/// 检查单每一步的状态。
///
/// 别用一个布尔糊过去：前两步是**前置条件**（满足就打勾），后两步是**动作**
/// （能开始就是能开始，永远不算「已完成」）。混成一个 `ok` 会让「文稿对齐」
/// 这种可选动作挂上勾，等于对用户撒谎。
#[derive(Clone, Copy, PartialEq, Eq)]
enum StepState {
    /// 前置条件已满足。
    Done,
    /// 现在就能做（下一步该点这里）。
    Ready,
    /// 还差东西。
    Pending,
}

fn step(
    index: &'static str,
    state: StepState,
    title: String,
    detail: String,
    action: impl IntoElement,
    ink: &crate::design::Ink,
    stacked: bool,
) -> Div {
    let head = div()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(space::S3))
        // 前置条件打勾，动作保持数字：勾是「这件事已经不用管了」的意思，
        // 给一个还能做的动作打勾，用户就不再去看它了。
        .child(match state {
            StepState::Done => div()
                .size(px(24.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(ink.success_soft)
                .child(
                    Icon::new(IconName::Check)
                        .size(px(14.0))
                        .text_color(ink.success),
                )
                .into_any_element(),
            StepState::Ready => div()
                .size(px(24.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .border_1()
                .border_color(ink.accent)
                .bg(ink.accent_soft)
                .text_size(px(fs::META))
                .font_weight(FontWeight(600.0))
                .text_color(ink.accent)
                .child(index)
                .into_any_element(),
            StepState::Pending => div()
                .size(px(24.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .border_1()
                .border_color(ink.control)
                .text_size(px(fs::META))
                .font_weight(FontWeight(600.0))
                .text_color(ink.muted)
                .child(index)
                .into_any_element(),
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(fs::BODY))
                        .font_weight(if state == StepState::Ready {
                            FontWeight(600.0)
                        } else {
                            FontWeight(500.0)
                        })
                        .text_color(ink.fg)
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(if state == StepState::Pending {
                            ink.warn
                        } else {
                            ink.muted
                        })
                        .child(detail),
                ),
        );
    let actions = div()
        .flex()
        .flex_wrap()
        .justify_end()
        .gap(px(space::S2))
        .child(action);

    let row = div()
        .w_full()
        .min_h(px(72.0))
        .border_b_1()
        .border_color(ink.border);
    if stacked {
        row.py(px(space::S2))
            .flex()
            .flex_col()
            .items_start()
            .gap(px(space::S2))
            .child(head)
            .child(div().w_full().flex().justify_start().child(actions))
    } else {
        row.flex()
            .items_center()
            .gap(px(space::S3))
            .child(head.flex_1())
            // 固定动作列宽：第一行两个按钮、二三条一个，右沿仍然对齐。
            .child(
                div()
                    .min_w(px(320.0))
                    .flex_shrink_0()
                    .flex()
                    .justify_end()
                    .child(actions),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{LIBRARY_ORDER, model_card};
    use oneasr_core::ModelId;

    /// 模型库只收 5 张基础模型；int8 是标签，不是单独卡。
    #[test]
    fn library_has_five_base_cards_and_no_int8_cards() {
        assert_eq!(LIBRARY_ORDER.len(), 5);
        for id in LIBRARY_ORDER {
            assert!(model_card(id).is_some(), "{} 没有模型卡", id.as_str());
        }
        assert!(model_card(ModelId::Qwen3Asr06BInt8).is_none());
        assert!(model_card(ModelId::Qwen3Asr17BInt8).is_none());
    }

    /// 五张卡各一次，0.6B 排在第一个。
    #[test]
    fn library_order_is_complete_and_starts_with_06b() {
        for id in LIBRARY_ORDER {
            assert_eq!(
                LIBRARY_ORDER.iter().filter(|&&other| other == id).count(),
                1,
                "{} 在模型库里出现了不止一次",
                id.as_str()
            );
        }
        assert_eq!(LIBRARY_ORDER[0], ModelId::Qwen3Asr06B);
    }

    /// 卡面必填事实不能是空串；未知一律写 "—"，不能留白。
    /// int8 只出现在 0.6B / 1.7B 的量化标签上。
    #[test]
    fn card_facts_are_filled_and_quant_is_a_label() {
        for id in LIBRARY_ORDER {
            let card = model_card(id).expect("card");
            for (field, value) in [
                ("family", card.family),
                ("params", card.params),
                ("precision", card.precision),
                ("usage", card.usage.zh),
                ("when", card.when.zh),
                ("arch", card.arch),
                ("developer", card.developer),
                ("watermark", card.watermark),
            ] {
                assert!(!value.trim().is_empty(), "{} 的 {field} 为空", id.as_str());
            }
            assert!(!card.fit.is_empty());
            assert!(!card.avoid.is_empty());
            let expect_quant = matches!(id, ModelId::Qwen3Asr06B | ModelId::Qwen3Asr17B);
            assert_eq!(
                card.quant.is_some(),
                expect_quant,
                "{} 的量化标签不对",
                id.as_str()
            );
        }
    }
}

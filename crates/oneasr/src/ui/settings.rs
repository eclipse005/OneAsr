//! 设置屏：两栏布局（标签列 + 面板），五个分区。
//!
//! 规则来自 `docs/design/screens.md` §7：**一屏一保存**——否则用户不知道改到哪一步算生效。
//! 保存 / 放弃在顶条右侧，落在磁盘上由 `Settings::save()`（core）负责 normalize。

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::Selectable;
use gpui_kit::component::button::{Button, ButtonGroup, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::slider::Slider;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable, Sizable};
use gpui_kit::*;
use oneasr_core::settings::Settings;

use crate::app::{DirTarget, DownloadTarget, OneAsrApp};
use crate::design::tokens::{fs, radius, size, space};
use crate::design::{Ink, ink};
use crate::i18n::{self, L, t};

/// 顶条右侧：保存入口常驻，但**没改动时不写「未保存/已保存」**。
///
/// 以前整条隐藏，用户第一次进设置根本找不到保存按钮；改成常驻一个禁用态的
/// 「保存」，有改动时才点亮并补上「未保存 · 放弃」。标签不描述发生过什么，
/// 只描述这个按钮现在能不能按，避开用户明确不喜欢的"改动前就报状态"。
pub fn actions(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let dirty = app.settings_dirty;
    let mut row = div().flex().items_center().gap(px(space::S2));
    if dirty {
        row = row
            .child(
                div()
                    .text_size(px(fs::META))
                    .text_color(ink.warn)
                    .child(t(L::S_UNSAVED)),
            )
            .child(
                Button::new("settings-discard")
                    .ghost()
                    .label(t(L::S_DISCARD))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.settings_discard(window, cx)
                    })),
            );
    }
    row.child(
        Button::new("settings-save")
            .primary()
            .icon(IconName::Save)
            .label(t(L::S_SAVE))
            .disabled(!dirty)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.settings_save(cx))),
    )
    .into_any_element()
}

/// 分页标签：顺序与 `settings_tab` 的下标一致。
fn tab_labels() -> [&'static str; 5] {
    [
        t(L::S_TAB_GENERAL),
        t(L::S_TAB_OUTPUT),
        t(L::S_TAB_MODELS),
        t(L::S_TAB_INFERENCE),
        t(L::S_TAB_SYSTEM),
    ]
}

/// 顶条左侧：设置分区（Tab）。设置屏没有“当前对象”，分区就是它的上下文。
/// 与保存按钮同一排，内容区从分区标题开始，五个屏的顶栏读法一致。
pub fn context(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    // 官方 ButtonGroup：一个轮廓、中间不开口，选中态由组件统一。
    let buttons: Vec<Button> = tab_labels()
        .iter()
        .enumerate()
        .map(|(ix, label)| {
            Button::new(ElementId::Name(format!("settings-tab-{ix}").into()))
                .label(*label)
                .selected(ix == app.settings_tab)
        })
        .collect();
    ButtonGroup::new("settings-tabs")
        .outline()
        .children(buttons)
        .on_click(cx.listener(|this, ixs: &Vec<usize>, _, cx| {
            if let Some(ix) = ixs.first() {
                this.set_settings_tab(*ix, cx);
            }
        }))
        .into_any_element()
}

pub fn render(app: &OneAsrApp, window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let s = &app.settings;
    let (asr_status, aligner_status) = app.engine_status();
    let sensevoice_status = app.sensevoice_status();
    let wide = window.viewport_size().width >= px(1500.0);

    // ── 通用 ──────────────────────────────────────────────
    let general = section(
        &ink,
        t(L::S_TAB_GENERAL),
        t(L::S_GENERAL_DESC),
        div()
            .flex()
            .flex_col()
            .gap(px(space::S4))
            .child(field(
                &ink,
                t(L::S_UI_LANG),
                t(L::S_UI_LANG_DESC),
                seg3(
                    "ui-lang",
                    [t(L::S_UI_LANG_SYSTEM), t(L::S_UI_LANG_ZH), "English"],
                    match s.ui_language.as_str() {
                        "zh" => 1,
                        "en" => 2,
                        _ => 0,
                    },
                    cx,
                    |this, ix, cx| {
                        let value = match ix {
                            1 => "zh",
                            2 => "en",
                            _ => "system",
                        };
                        this.update_settings(cx, |s| s.ui_language = value.to_owned());
                        oneasr_core::i18n::set_ui_lang(match value {
                            "zh" => oneasr_core::i18n::UiLang::Zh,
                            "en" => oneasr_core::i18n::UiLang::En,
                            _ => oneasr_core::i18n::UiLang::Zh,
                        });
                    },
                ),
            ))
            .child(field(
                &ink,
                t(L::S_DEFAULT_LANG),
                t(L::S_DEFAULT_LANG_DESC),
                div()
                    .flex()
                    .items_center()
                    .child(default_language_menu(s, cx)),
            ))
            .child(switch_row(
                t(L::S_SOUND),
                t(L::S_SOUND_DESC),
                s.sound,
                cx,
                |this, on, cx| this.update_settings(cx, |s| s.sound = on),
            ))
            .child(switch_row(
                t(L::S_TRAY),
                t(L::S_TRAY_DESC),
                s.close_to_tray,
                cx,
                |this, on, cx| this.update_settings(cx, |s| s.close_to_tray = on),
            )),
    );

    // 输出格式至少要留一个：这里先把"当前启用了几个"算好传下去，
    // 不能在渲染过程中再 read(cx)（同一实体正在 update，会 panic）。
    let enabled_formats = [s.output_srt, s.output_txt, s.output_ass]
        .into_iter()
        .filter(|v| *v)
        .count();

    // ── 输出 ──────────────────────────────────────────────
    let output = section(
        &ink,
        t(L::S_TAB_OUTPUT),
        t(L::S_OUTPUT_DESC),
        div()
            .flex()
            .flex_col()
            .gap(px(space::S4))
            .child(switch_row(
                t(L::S_ALONGSIDE),
                t(L::S_ALONGSIDE_DESC),
                s.save_next_to_source,
                cx,
                |this, on, cx| this.update_settings(cx, |s| s.save_next_to_source = on),
            ))
            .child(path_row(
                t(L::S_OUTPUT_DIR),
                &s.output_dir.display().to_string(),
                DirTarget::Output,
                // 开关打开时写源文件旁边，输出目录这一行不会生效；
                // 仍然可点会让人以为改了这里就会生效。
                s.save_next_to_source,
                cx,
            ))
            .child(field(
                &ink,
                t(L::S_FORMATS),
                t(L::S_KEEP_ONE),
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .child(format_toggle(
                        "srt",
                        "SRT",
                        s.output_srt,
                        enabled_formats,
                        cx,
                    ))
                    .child(format_toggle(
                        "txt",
                        "TXT",
                        s.output_txt,
                        enabled_formats,
                        cx,
                    ))
                    .child(format_toggle(
                        "ass",
                        "ASS",
                        s.output_ass,
                        enabled_formats,
                        cx,
                    )),
            ))
            .child(switch_row(
                t(L::S_POLISH),
                t(L::S_POLISH_DESC),
                s.subtitle_beautify,
                cx,
                |this, on, cx| this.update_settings(cx, |s| s.subtitle_beautify = on),
            ))
            .child(field(
                &ink,
                t(L::S_HAN),
                t(L::S_HAN_DESC),
                seg2(
                    "text-script",
                    [t(L::S_HAN_SIMPLIFIED), t(L::S_HAN_TRADITIONAL)],
                    usize::from(s.text_script == "traditional"),
                    cx,
                    |this, ix, cx| {
                        this.update_settings(cx, |s| {
                            s.text_script =
                                if ix == 1 { "traditional" } else { "simplified" }.to_owned()
                        })
                    },
                ),
            ))
            .child(field(
                &ink,
                t(L::S_SEGMENT),
                t(L::S_SEGMENT_DESC),
                seg3(
                    "preset",
                    [t(L::S_SEG_SHORT), t(L::S_SEG_NORMAL), t(L::S_SEG_LOOSE)],
                    match s.subtitle_length_preset.as_str() {
                        "short" => 0,
                        "loose" => 2,
                        _ => 1,
                    },
                    cx,
                    |this, ix, cx| {
                        let v = match ix {
                            0 => "short",
                            2 => "loose",
                            _ => "standard",
                        };
                        this.update_settings(cx, |s| s.subtitle_length_preset = v.to_owned())
                    },
                ),
            )),
    );

    // ── 模型 ──────────────────────────────────────────────
    let models = section(
        &ink,
        t(L::S_TAB_MODELS),
        t(L::S_MODELS_DESC),
        div()
            .flex()
            .flex_col()
            .gap(px(space::S4))
            .child(field(
                &ink,
                t(L::S_ASR_MODEL),
                t(L::S_ASR_MODEL_DESC),
                model_choice_row(
                    "settings-asr-model",
                    &ASR_MODEL_CHOICES,
                    oneasr_core::ModelId::parse_asr(&s.asr_model),
                    cx,
                    |this, id, cx| {
                        this.update_settings(cx, |s| s.select_asr_model(id));
                    },
                ),
            ))
            .child(path_row_open(
                t(L::S_ASR_DIR),
                &s.asr_model_dir.display().to_string(),
                DirTarget::Asr,
                cx,
            ))
            .child(form_row(
                &ink,
                t(L::S_MODEL_STATE),
                None,
                download_row(app, DownloadTarget::Asr, &asr_status, cx),
            ))
            .child(field(
                &ink,
                t(L::S_ALIGN_MODEL),
                t(L::S_ALIGN_DESC),
                model_choice_row(
                    "settings-aligner",
                    &oneasr_core::ModelId::ALIGNER_CHOICES,
                    s.selected_aligner_id(),
                    cx,
                    |this, id, cx| {
                        this.update_settings(cx, |s| s.select_aligner_model(id));
                    },
                ),
            ))
            .child(path_row_open(
                t(L::S_ALIGN_DIR),
                &s.aligner_model_dir.display().to_string(),
                DirTarget::Aligner,
                cx,
            ))
            .child(form_row(
                &ink,
                t(L::S_MODEL_STATE),
                None,
                download_row(app, DownloadTarget::Aligner, &aligner_status, cx),
            ))
            .child(path_row_open(
                t(L::S_SENSEVOICE_DIR),
                &s.sensevoice_model_dir.display().to_string(),
                DirTarget::SenseVoice,
                cx,
            ))
            .child(form_row(
                &ink,
                t(L::S_MODEL_STATE),
                None,
                download_row(app, DownloadTarget::SenseVoice, &sensevoice_status, cx),
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pt(px(space::S2))
                    .border_t_1()
                    .border_color(ink.border)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(fs::BODY))
                                    .text_color(ink.fg)
                                    .child(t(L::S_MODELS_RESET)),
                            )
                            .child(
                                div()
                                    .text_size(px(fs::META))
                                    .text_color(ink.faint)
                                    .child(t(L::S_MODELS_RESET_DESC)),
                            ),
                    )
                    .child(
                        Button::new("settings-models-reset")
                            .ghost()
                            .icon(IconName::RotateCcw)
                            .label(t(L::S_MODELS_RESET))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.reset_model_config(cx);
                            })),
                    ),
            ),
    );

    // ── 推理 ──────────────────────────────────────────────
    let infer = section(
        &ink,
        t(L::S_TAB_INFERENCE),
        t(L::S_INFERENCE_DESC),
        div()
            .flex()
            .flex_col()
            .gap(px(space::S4))
            .child(field(
                &ink,
                t(L::S_BACKEND),
                t(L::S_BACKEND_DESC),
                seg3(
                    "backend",
                    [t(L::S_AUTO), "GPU", "CPU"],
                    match s.backend.as_str() {
                        "gpu" => 1,
                        "cpu" => 2,
                        _ => 0,
                    },
                    cx,
                    |this, ix, cx| {
                        let v = match ix {
                            1 => "gpu",
                            2 => "cpu",
                            _ => "auto",
                        };
                        this.update_settings(cx, |s| s.backend = v.to_owned())
                    },
                ),
            ))
            .child(stepper_row(
                t(L::S_MAX_TOKENS),
                t(L::S_MAX_TOKENS_DESC),
                s.max_new_tokens,
                cx,
                |this, delta, cx| {
                    this.update_settings(cx, |s| {
                        s.max_new_tokens = s.max_new_tokens.saturating_add_signed(delta as isize)
                    })
                },
            ))
            .child(field(
                &ink,
                t(L::S_CHUNK_SEC),
                t(L::S_CHUNK_SEC_DESC),
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(space::S4))
                    .child(
                        Slider::new(&app.chunk_slider)
                            .flex_1()
                            .accessibility_label(t(L::S_CHUNK_SEC)),
                    )
                    .child(
                        div()
                            .w(px(64.0))
                            .text_size(px(fs::META))
                            .text_color(ink.muted)
                            .child(i18n::duration_s(s.chunk_target_seconds as u64)),
                    ),
            )),
    );

    // ── 系统 ──────────────────────────────────────────────
    let config_path = oneasr_core::paths::settings_path();
    let system = section(
        &ink,
        t(L::S_TAB_SYSTEM),
        t(L::S_SYSTEM_DESC),
        div()
            .flex()
            .flex_col()
            .gap(px(space::S4))
            .child(update_row(app, cx))
            .child(field(
                &ink,
                t(L::S_CONFIG_FILE),
                t(L::S_CONFIG_FILE_DESC),
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(fs::META))
                            .text_color(ink.muted)
                            .child(config_path.display().to_string()),
                    )
                    .child(
                        Button::new("settings-copy-path")
                            .ghost()
                            .small()
                            .icon(IconName::Copy)
                            .accessibility_label(t(L::S_COPY_PATH))
                            .tooltip(t(L::S_COPY_PATH))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.copy_config_path(cx);
                            })),
                    ),
            ))
            .child(field(
                &ink,
                t(L::S_TASK_LOG),
                t(L::S_TASK_LOG_DESC),
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(fs::META))
                            .text_color(ink.muted)
                            .child(crate::crashlog::log_path().display().to_string()),
                    )
                    .child(
                        Button::new("log-open")
                            .ghost()
                            .small()
                            .icon(IconName::FileText)
                            .label(t(L::S_LOG_OPEN))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.open_task_log(cx);
                            })),
                    )
                    .child(
                        Button::new("log-reveal")
                            .ghost()
                            .small()
                            .icon(IconName::Folder)
                            .accessibility_label(t(L::S_LOG_REVEAL))
                            .tooltip(t(L::S_LOG_REVEAL))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.reveal_task_log(cx);
                            })),
                    )
                    .child(
                        Button::new("log-clear")
                            .ghost()
                            .small()
                            .icon(IconName::Trash)
                            .accessibility_label(t(L::S_LOG_CLEAR))
                            .tooltip(t(L::S_LOG_CLEAR))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.clear_task_log(cx);
                            })),
                    ),
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pt(px(space::S2))
                    .border_t_1()
                    .border_color(ink.border)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(fs::BODY))
                                    .text_color(ink.fg)
                                    .child(t(L::S_RESET)),
                            )
                            .child(
                                div()
                                    .text_size(px(fs::META))
                                    .text_color(ink.faint)
                                    .child(t(L::S_RESET_DESC)),
                            ),
                    )
                    .child(
                        Button::new("settings-reset")
                            .ghost()
                            .label(t(L::S_RESET))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.settings_reset_default(window, cx);
                            })),
                    ),
            ),
    );

    let active = match app.settings_tab {
        1 => output.into_any_element(),
        2 => models.into_any_element(),
        3 => infer.into_any_element(),
        4 => system.into_any_element(),
        _ => general.into_any_element(),
    };

    let active = div()
        .w_full()
        .child(active)
        .with_animation(
            ElementId::Name(format!("settings-tab-{}", app.settings_tab).into()),
            crate::design::motion::enter(crate::design::motion::DUR_LAYER),
            |this, p| this.opacity(p),
        )
        .into_any_element();

    let body = if wide {
        div()
            .w_full()
            .flex()
            .items_start()
            .justify_between()
            .gap(px(space::S6))
            .child(div().flex_1().min_w_0().max_w(px(1120.0)).child(active))
            .child(status_rail(
                &ink,
                &asr_status,
                &aligner_status,
                &sensevoice_status,
            ))
            .into_any_element()
    } else {
        div().w_full().child(active).into_any_element()
    };

    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(space::S4))
        .child(
            div()
                .id("settings-panel")
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scrollbar()
                .child(body),
        )
        .into_any_element()
}

/// 宽窗口右栏：当前三个引擎的就绪状态与配置文件。给 1920 宽屏一个稳定的右沿，
/// 表单本身限宽 1120，避免标签和控件被拉到两端。
fn status_rail(
    ink: &Ink,
    asr: &crate::app::EngineStatus,
    aligner: &crate::app::EngineStatus,
    sensevoice: &crate::app::EngineStatus,
) -> Div {
    let config = oneasr_core::paths::settings_path();
    div()
        .w(px(300.0))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(space::S4))
        .pt(px(space::S2))
        .child(
            div()
                .text_size(px(fs::META))
                .font_weight(FontWeight(600.0))
                .text_color(ink.fg)
                .child(t(L::S_STATUS)),
        )
        .child(rail_row(asr, ink))
        .child(rail_row(aligner, ink))
        .child(rail_row(sensevoice, ink))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(space::S1))
                .pt(px(space::S3))
                .border_t_1()
                .border_color(ink.border)
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.faint)
                        .child(t(L::S_CONFIG_FILE)),
                )
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(config.display().to_string()),
                ),
        )
}

fn rail_row(status: &crate::app::EngineStatus, ink: &Ink) -> Div {
    let (state, color) = if status.skipped.is_some() {
        (t(L::ENGINE_SKIPPED), ink.muted)
    } else if status.ready {
        (t(L::S_MODEL_READY), ink.success)
    } else {
        (t(L::S_MODEL_MISSING), ink.warn)
    };
    div()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .child(div().size(px(6.0)).rounded_full().bg(color))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_size(px(fs::META))
                .text_color(ink.fg)
                .child(status.label.clone()),
        )
        .child(div().text_size(px(fs::META)).text_color(color).child(state))
}

// ── 区块积木 ────────────────────────────────────────────────────

/// 一个分区：标题/说明 + 1px 线内的表单行（行内 280px 标签列 + 控件列）。
fn section(
    ink: &Ink,
    title: &'static str,
    hint: &'static str,
    panel: impl IntoElement,
) -> Stateful<Div> {
    div()
        .id(ElementId::Name(format!("sec-{title}").into()))
        .role(Role::Section)
        .aria_label(title)
        .w_full()
        .flex()
        .flex_col()
        .gap(px(space::S4))
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(space::S2))
                .child(
                    div()
                        .text_size(px(fs::SECTION))
                        .font_weight(FontWeight(600.0))
                        .text_color(ink.fg)
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.faint)
                        .child(hint),
                ),
        )
        .child(
            // 不再套“大灰托盘”：与指南 / 历史一样，内容直接落在页面上，
            // 只用上下两条 1px 线把分区圈住。
            div()
                .w_full()
                .py(px(space::S5))
                .border_t_1()
                .border_b_1()
                .border_color(ink.border)
                .child(panel),
        )
}

/// 四档转写模型：两档尺寸 × fp16 / int8。量化不再是一个独立开关，
/// 它就是这两个 int8 选项；选哪档，目录 / 下载 / 就绪都跟着该档走。
const ASR_MODEL_CHOICES: [oneasr_core::ModelId; 4] = [
    oneasr_core::ModelId::Qwen3Asr06B,
    oneasr_core::ModelId::Qwen3Asr06BInt8,
    oneasr_core::ModelId::Qwen3Asr17B,
    oneasr_core::ModelId::Qwen3Asr17BInt8,
];

/// 模型选择：所有候选**平铺**成官方 ButtonGroup，不再点一下换一个。
fn model_choice_row(
    group: &'static str,
    ids: &'static [oneasr_core::ModelId],
    current: oneasr_core::ModelId,
    cx: &mut Context<OneAsrApp>,
    on_pick: impl Fn(&mut OneAsrApp, oneasr_core::ModelId, &mut Context<OneAsrApp>) + 'static,
) -> Div {
    let lang = oneasr_core::i18n::ui_lang();
    let buttons: Vec<Button> = ids
        .iter()
        .map(|id| {
            Button::new(ElementId::Name(format!("{group}-{}", id.as_str()).into()))
                .label(id.short_label())
                .tooltip(id.label(lang))
                .selected(*id == current)
        })
        .collect();
    let on_pick = Rc::new(on_pick);
    div().w_full().flex().items_center().child(
        ButtonGroup::new(group)
            .outline()
            .children(buttons)
            .on_click(cx.listener(move |this, ixs: &Vec<usize>, _, cx| {
                if let Some(ix) = ixs.first() {
                    on_pick(this, ids[*ix], cx);
                }
            })),
    )
}

/// 设置表单的一行：280px 标签列 + 控件列。整屏共用同一条左沿与同一条控件左沿，
/// 开关、按钮、路径都落在 280 之后，眼睛不用横跨整块画布去配对。
fn form_row(
    ink: &Ink,
    label: &'static str,
    hint: Option<&'static str>,
    control: impl IntoElement,
) -> Div {
    let mut label_col = div()
        .w(px(280.0))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(space::S1))
        .child(
            div()
                .text_size(px(fs::BODY))
                .font_weight(FontWeight(500.0))
                .text_color(ink.fg)
                .child(label),
        );
    if let Some(hint) = hint {
        label_col = label_col.child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(hint),
        );
    }
    div()
        .flex()
        .items_center()
        .gap(px(space::S6))
        .py(px(space::S3))
        .border_b_1()
        .border_color(ink.border)
        .child(label_col)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .child(control),
        )
}

/// 一行字段：标签在左，控件在右。
fn field(ink: &Ink, label: &'static str, hint: &'static str, control: impl IntoElement) -> Div {
    form_row(ink, label, Some(hint), control)
}

/// 版本与更新：**一个按钮**，按 [`crate::app::UpdateState`] 换文案与动作。
///
/// 产品口径：只检查，不下载。查到新版本时按钮变成「下载 vX」，点击只是用默认
/// 浏览器打开 release 页，安装仍旧是用户自己下包。
fn update_row(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> Div {
    use crate::app::UpdateState;
    let ink = ink(cx);
    let version = crate::ui::chrome::APP_VERSION;

    let (label, primary, enabled, hint) = match &app.update {
        UpdateState::Idle => (
            t(L::UPDATE_CHECK).to_owned(),
            false,
            true,
            crate::i18n::update_current(version),
        ),
        UpdateState::Checking => (
            t(L::UPDATE_CHECKING).to_owned(),
            false,
            false,
            crate::i18n::update_current(version),
        ),
        UpdateState::UpToDate => (
            t(L::UPDATE_RECHECK).to_owned(),
            false,
            true,
            crate::i18n::update_latest(version),
        ),
        UpdateState::Available { tag, .. } => (
            crate::i18n::update_download(tag),
            true,
            true,
            crate::i18n::update_available(tag),
        ),
        UpdateState::Failed(reason) => (
            t(L::UPDATE_RETRY).to_owned(),
            false,
            true,
            crate::i18n::update_failed(reason, oneasr_core::i18n::ui_lang()),
        ),
    };
    let available = matches!(app.update, UpdateState::Available { .. });
    let url = match &app.update {
        UpdateState::Available { url, .. } => url.clone(),
        _ => String::new(),
    };

    let mut button = Button::new("update-action").label(label).disabled(!enabled);
    button = if primary {
        button.primary()
    } else {
        button.ghost().icon(IconName::RefreshCw)
    };
    let button = button.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
        if available {
            this.open_release_page(&url, cx);
        } else {
            this.check_update(cx);
        }
    }));

    let hue = if matches!(app.update, UpdateState::Failed(_)) {
        ink.warn
    } else {
        ink.muted
    };

    field(
        &ink,
        t(L::S_UPDATE),
        t(L::S_UPDATE_DESC),
        div()
            .flex()
            .items_center()
            .gap(px(space::S3))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(fs::META))
                    .text_color(hue)
                    .child(hint),
            )
            .child(button),
    )
}

fn switch_row(
    label: &'static str,
    hint: &'static str,
    checked: bool,
    cx: &mut Context<OneAsrApp>,
    on_change: impl Fn(&mut OneAsrApp, bool, &mut Context<OneAsrApp>) + 'static,
) -> Div {
    let ink = ink(cx);
    let switch = Switch::new(ElementId::Name(format!("sw-{label}").into()))
        .checked(checked)
        .accessibility_label(label)
        .on_click(cx.listener(move |this, on: &bool, _, cx| on_change(this, *on, cx)));
    form_row(
        &ink,
        label,
        Some(hint),
        div().flex().items_center().child(switch),
    )
}

/// 目录一行：路径 + 「选择」（模型行额外给一个「打开文件夹」）。
fn path_row(
    label: &'static str,
    path: &str,
    target: DirTarget,
    disabled: bool,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    path_row_inner(label, path, target, false, disabled, cx)
}

/// 模型目录一行：「选择目录」旁再加一个直接打开系统文件管理器的入口（契约 #47）。
fn path_row_open(
    label: &'static str,
    path: &str,
    target: DirTarget,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    path_row_inner(label, path, target, true, false, cx)
}

fn path_row_inner(
    label: &'static str,
    path: &str,
    target: DirTarget,
    openable: bool,
    disabled: bool,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let ink = ink(cx);
    let mut buttons = div().flex().items_center().gap(px(space::S2)).child(
        Button::new(ElementId::Name(format!("pick-{label}").into()))
            .secondary()
            .small()
            .icon(IconName::FolderOpen)
            .label(t(L::S_BROWSE))
            .disabled(disabled)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.pick_dir(target, cx);
            })),
    );
    if openable {
        buttons = buttons.child(
            Button::new(ElementId::Name(format!("open-{label}").into()))
                .ghost()
                .small()
                .icon(IconName::Folder)
                .accessibility_label(t(L::S_OPEN_FOLDER))
                .tooltip(t(L::S_OPEN_FOLDER))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.open_model_folder(target, cx);
                })),
        );
    }
    form_row(
        &ink,
        label,
        None,
        div()
            .flex()
            .items_center()
            .gap(px(space::S2))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h(px(size::CONTROL_FIELD))
                    .flex()
                    .items_center()
                    .px(px(space::S3))
                    .rounded(px(radius::CONTROL))
                    .bg(ink.surface)
                    .border_1()
                    .border_color(ink.border)
                    .text_size(px(fs::META))
                    .text_color(if disabled { ink.faint } else { ink.muted })
                    .opacity(if disabled { 0.65 } else { 1.0 })
                    .overflow_hidden()
                    .child(
                        div()
                            .w_full()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(path.to_owned()),
                    ),
            )
            .child(buttons),
    )
}

/// 三选一的分段控件（原版 Toggle 的 segmented 形态）。
fn seg3(
    id: &'static str,
    labels: [&'static str; 3],
    selected: usize,
    cx: &mut Context<OneAsrApp>,
    on_pick: impl Fn(&mut OneAsrApp, usize, &mut Context<OneAsrApp>) + Clone + 'static,
) -> impl IntoElement {
    let buttons: Vec<Button> = labels
        .into_iter()
        .enumerate()
        .map(|(ix, label)| {
            Button::new(ElementId::Name(format!("{id}-{ix}").into()))
                .label(label)
                .selected(ix == selected)
        })
        .collect();
    ButtonGroup::new(ElementId::Name(format!("seg-{id}").into()))
        .outline()
        .small()
        .children(buttons)
        .on_click(cx.listener(move |this, ixs: &Vec<usize>, _, cx| {
            if let Some(ix) = ixs.first() {
                on_pick(this, *ix, cx);
            }
        }))
}

/// 两选一的分段控件（同一套形态，少一格）。
fn seg2(
    id: &'static str,
    labels: [&'static str; 2],
    selected: usize,
    cx: &mut Context<OneAsrApp>,
    on_pick: impl Fn(&mut OneAsrApp, usize, &mut Context<OneAsrApp>) + Clone + 'static,
) -> impl IntoElement {
    let buttons: Vec<Button> = labels
        .into_iter()
        .enumerate()
        .map(|(ix, label)| {
            Button::new(ElementId::Name(format!("{id}-{ix}").into()))
                .label(label)
                .selected(ix == selected)
        })
        .collect();
    ButtonGroup::new(ElementId::Name(format!("seg-{id}").into()))
        .outline()
        .small()
        .children(buttons)
        .on_click(cx.listener(move |this, ixs: &Vec<usize>, _, cx| {
            if let Some(ix) = ixs.first() {
                on_pick(this, *ix, cx);
            }
        }))
}

/// 输出格式开关：至少留一个（关掉最后一个时按钮禁用）。
fn format_toggle(
    id: &'static str,
    label: &'static str,
    checked: bool,
    enabled: usize,
    cx: &mut Context<OneAsrApp>,
) -> impl IntoElement {
    let only_one = checked && enabled == 1;

    // 官方 Checkbox：独立多选就用它，不用 Toggle 冒充。
    Checkbox::new(ElementId::Name(format!("fmt-{id}").into()))
        .checked(checked)
        .disabled(only_one)
        .label(label)
        .tooltip(if only_one { t(L::S_ONE_FORMAT) } else { label })
        .on_click(cx.listener(move |this, on: &bool, _, cx| {
            this.update_settings(cx, |s| match id {
                "srt" => s.output_srt = *on,
                "txt" => s.output_txt = *on,
                _ => s.output_ass = *on,
            });
        }))
}

/// 数字加减行。
fn stepper_row(
    label: &'static str,
    hint: &'static str,
    value: usize,
    cx: &mut Context<OneAsrApp>,
    on_step: impl Fn(&mut OneAsrApp, i64, &mut Context<OneAsrApp>) + Clone + 'static,
) -> Div {
    let ink = ink(cx);
    let minus = on_step.clone();
    let control = div()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .child(
            Button::new(ElementId::Name(format!("dec-{label}").into()))
                .ghost()
                .small()
                .icon(IconName::Minus)
                .accessibility_label(t(L::S_STEP_DOWN))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| minus(this, -1, cx))),
        )
        .child(
            div()
                .w(px(56.0))
                .flex()
                .justify_center()
                .text_size(px(fs::BODY))
                .text_color(ink.fg)
                .child(value.to_string()),
        )
        .child(
            Button::new(ElementId::Name(format!("inc-{label}").into()))
                .ghost()
                .small()
                .icon(IconName::Plus)
                .accessibility_label(t(L::S_STEP_UP))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| on_step(this, 1, cx))),
        );
    form_row(&ink, label, Some(hint), control)
}

/// 默认识别语言：一次拉开 11 项，当前项打勾；不再“点一次切一个”。
fn default_language_menu(s: &Settings, cx: &mut Context<OneAsrApp>) -> impl IntoElement {
    type MenuHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
    let langs = oneasr_core::lang::SOURCE_LANGUAGES;
    let handlers: Vec<MenuHandler> = langs
        .iter()
        .map(|lang| {
            let id = lang.id;
            Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.update_settings(cx, |s| s.language = id.to_owned());
            })) as MenuHandler
        })
        .collect();
    let items: Vec<(&'static str, bool)> = langs
        .iter()
        .map(|lang| (lang.label, lang.id == s.language))
        .collect();
    Button::new("settings-language")
        .secondary()
        .icon(IconName::Languages)
        .label(lang_label(&s.language))
        .dropdown_menu(move |menu, _, _| {
            let mut menu = menu;
            for (ix, (label, checked)) in items.iter().enumerate() {
                let handler = handlers[ix].clone();
                menu = menu.item(
                    PopupMenuItem::new(*label)
                        .checked(*checked)
                        .on_click(move |e, w, cx| (*handler)(e, w, cx)),
                );
            }
            menu
        })
}

fn lang_label(id: &str) -> &'static str {
    oneasr_core::lang::source_language_by_id(id)
        .map(|l| l.label)
        .unwrap_or(t(L::S_LANG_FALLBACK))
}

/// 让 `Settings` 的类型在本模块内可见（避免 unused import 警告）。
#[allow(dead_code)]
fn _settings_ty(_: &Settings) {}

/// 一个模型的下载状态行：已就绪 / 下载中（带百分比）/ 可下载。
fn download_row(
    app: &OneAsrApp,
    which: DownloadTarget,
    status: &crate::app::EngineStatus,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let ink = ink(cx);
    // 按模型 key 判忙：另一个模型在下载不该把这一行也锁住（契约 #45）。
    let key = app.download_key(which);
    let busy = app.downloading.contains_key(&key);

    let mut row = div().flex().items_center().gap(px(space::S2)).child(
        div()
            .text_size(px(fs::META))
            .text_color(color_of(status, busy, &ink))
            .child(if busy {
                app.downloading
                    .get(&key)
                    .map(|pct| i18n::download_progress(*pct))
                    .unwrap_or_default()
            } else if status.ready {
                t(L::S_MODEL_READY).to_owned()
            } else if status.skipped.is_some() {
                t(L::S_MODEL_NOT_NEEDED).to_owned()
            } else {
                t(L::S_MODEL_MISSING).to_owned()
            }),
    );

    if busy {
        if let Some(pct) = app.downloading.get(&key) {
            row = row.child(
                Progress::new(ElementId::Name(
                    format!("dl-progress-{}", status.label).into(),
                ))
                .value(*pct as f32 / 100.0)
                .w(px(140.0)),
            );
        }
        row = row.child(
            Button::new(ElementId::Name(
                format!("dl-cancel-{}", status.label).into(),
            ))
            .ghost()
            .small()
            .icon(IconName::X)
            .label(t(L::S_MODEL_CANCEL))
            .on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| this.cancel_download(which, cx)),
            ),
        );
    } else if !status.ready && status.skipped.is_none() {
        row = row.child(
            Button::new(ElementId::Name(format!("dl-{}", status.label).into()))
                .secondary()
                .small()
                .icon(IconName::Download)
                .label(t(L::S_MODEL_DOWNLOAD))
                .tooltip(t(L::S_MODEL_DOWNLOAD_TIP))
                .on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.download_model(which, cx)),
                ),
        );
    }
    row
}

fn color_of(status: &crate::app::EngineStatus, busy: bool, ink: &crate::design::Ink) -> Hsla {
    if busy {
        ink.warn
    } else if status.ready {
        ink.success
    } else {
        ink.muted
    }
}

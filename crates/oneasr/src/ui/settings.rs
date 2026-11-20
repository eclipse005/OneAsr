use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::Scrollbar;
use gpui_kit::component::Selectable;
use gpui_kit::component::button::{Button, ButtonGroup, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use oneasr_core::settings::Settings;

use crate::app::{DirTarget, DownloadTarget, OneAsrApp};
use crate::design::tokens::{fs, radius, size, space};
use crate::design::{Ink, ink};
use crate::i18n::{self, L, t};
use crate::ui::btn;

pub fn actions(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let dirty = app.settings_dirty;
    let mut row = div().flex().items_center().gap(px(space::S2)).child(
        btn::ghost("settings-manual")
            .small()
            .icon(IconName::CircleQuestionMark)
            .accessibility_label(t(L::M_OPEN_MANUAL))
            .tooltip(t(L::M_OPEN_MANUAL))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.open_manual(crate::ui::manual::ManualTab::Settings, cx);
            })),
    );
    if dirty {
        row = row
            .child(
                div()
                    .text_size(px(fs::META))
                    .text_color(ink.warn)
                    .child(t(L::S_UNSAVED)),
            )
            .child(
                btn::ghost("settings-discard")
                    .label(t(L::S_DISCARD))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.settings_discard(window, cx)
                    })),
            );
    }

    let save = btn::primary("settings-save")
        .icon(IconName::Save)
        .label(t(L::S_SAVE))
        .tooltip(if dirty {
            t(L::SAVE_SHORTCUT)
        } else {
            t(L::S_NO_CHANGES)
        })
        .disabled(!dirty)
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.settings_save(cx)));
    row.child(save).into_any_element()
}

pub fn context(_app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    div()
        .text_size(px(fs::META))
        .text_color(ink.muted)
        .child(t(L::S_PAGE_HINT))
        .into_any_element()
}

pub fn render(app: &OneAsrApp, _window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let s = &app.settings;
    let (asr_status, aligner_status) = app.engine_status();
    let sensevoice_status = app.sensevoice_status();

    let general = section(
        &ink,
        "general",
        t(L::S_TAB_GENERAL),
        t(L::S_GENERAL_DESC),
        div()
            .flex()
            .flex_col()
            .child(field(
                &ink,
                t(L::S_UI_LANG),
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
                div()
                    .flex()
                    .items_center()
                    .child(default_language_menu(s, cx)),
            ))
            .child(switch_row(t(L::S_SOUND), s.sound, cx, |this, on, cx| {
                this.update_settings(cx, |s| s.sound = on)
            }))
            .child(switch_row(
                t(L::S_TRAY),
                s.close_to_tray,
                cx,
                |this, on, cx| this.update_settings(cx, |s| s.close_to_tray = on),
            ))
            .child(field(
                &ink,
                t(L::S_BACKEND),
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
            .child(field(&ink, t(L::S_BATCH), batch_stepper(s.asr_batch, cx)))
            .child(switch_row(
                t(L::SETTINGS_RESIDENT),
                s.resident_models,
                cx,
                |this, on, cx| this.update_settings(cx, |s| s.resident_models = on),
            )),
    );

    let enabled_formats = [s.output_srt, s.output_txt, s.output_ass]
        .into_iter()
        .filter(|v| *v)
        .count();

    let output = section(
        &ink,
        "output",
        t(L::S_TAB_OUTPUT),
        t(L::S_OUTPUT_DESC),
        div()
            .flex()
            .flex_col()
            .child(switch_row(
                t(L::S_ALONGSIDE),
                s.save_next_to_source,
                cx,
                |this, on, cx| this.update_settings(cx, |s| s.save_next_to_source = on),
            ))
            .when(!s.save_next_to_source, |this| {
                this.child(path_row(
                    t(L::S_OUTPUT_DIR),
                    &s.output_dir.display().to_string(),
                    DirTarget::Output,
                    cx,
                ))
            })
            .child(field(
                &ink,
                t(L::S_FORMATS),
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
                s.subtitle_beautify,
                cx,
                |this, on, cx| this.update_settings(cx, |s| s.subtitle_beautify = on),
            ))
            .when(matches!(s.language.as_str(), "zh" | "yue"), |this| {
                this.child(field(
                    &ink,
                    t(L::S_HAN),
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
            })
            .child(field(
                &ink,
                t(L::S_SEGMENT),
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

    let models = section(
        &ink,
        "models",
        t(L::S_TAB_MODELS),
        t(L::S_MODELS_DESC),
        div()
            .flex()
            .flex_col()
            .child(field(
                &ink,
                t(L::S_ASR_MODEL),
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
                t(L::S_ASR_STATE),
                download_row(app, DownloadTarget::Asr, &asr_status, cx),
            ))
            .child(field(
                &ink,
                t(L::S_ALIGN_MODEL),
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
                t(L::S_ALIGN_STATE),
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
                t(L::S_SENSEVOICE_STATE),
                download_row(app, DownloadTarget::SenseVoice, &sensevoice_status, cx),
            )),
    );

    let config_path = oneasr_core::paths::settings_path();
    let system = section(
        &ink,
        "system",
        t(L::S_TAB_SYSTEM),
        t(L::S_SYSTEM_DESC),
        div()
            .flex()
            .flex_col()
            .child(update_row(app, cx))
            .child(field(
                &ink,
                t(L::S_CONFIG_FILE),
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
                        btn::ghost("settings-copy-path")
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
                        btn::ghost("log-open")
                            .small()
                            .icon(IconName::FileText)
                            .label(t(L::S_LOG_OPEN))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.open_task_log(cx);
                            })),
                    )
                    .child(
                        btn::ghost("log-reveal")
                            .small()
                            .icon(IconName::Folder)
                            .accessibility_label(t(L::S_LOG_REVEAL))
                            .tooltip(t(L::S_LOG_REVEAL))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.reveal_task_log(cx);
                            })),
                    )
                    .child(
                        btn::ghost("log-clear")
                            .small()
                            .icon(IconName::Trash)
                            .accessibility_label(t(L::S_LOG_CLEAR))
                            .tooltip(t(L::S_LOG_CLEAR))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.request_clear_task_log(window, cx);
                            })),
                    ),
            ))
            .child(form_row(
                &ink,
                t(L::S_RESET_LABEL),
                btn::ghost("settings-reset")
                    .label(t(L::S_RESET))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.request_reset_default(window, cx);
                    })),
            )),
    );

    div()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .child(
            div()
                .id(ElementId::Name("settings-scroll".into()))
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .flex_wrap()
                .items_start()
                .gap(px(space::S4))
                .track_scroll(&app.settings_scroll)
                .overflow_y_scroll()
                // 宽窗口两列。模型比通用高，按行对调会在通用底下空出一块，
                // 所以左列是通用、输出，右列是模型、系统。窄窗口仍自上而下单列。
                .child(
                    div()
                        .flex_1()
                        .min_w(px(700.0))
                        .flex()
                        .flex_col()
                        .gap(px(space::S4))
                        .child(general)
                        .child(output),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(700.0))
                        .flex()
                        .flex_col()
                        .gap(px(space::S4))
                        .child(models)
                        .child(system),
                ),
        )
        .child(Scrollbar::vertical(&app.settings_scroll))
        .into_any_element()
}

fn section(
    ink: &Ink,
    id: &'static str,
    title: &'static str,
    hint: &'static str,
    panel: impl IntoElement,
) -> Stateful<Div> {
    div()
        .id(ElementId::Name(format!("settings-block-{id}").into()))
        .role(Role::Section)
        .aria_label(title)
        .w_full()
        .p(px(space::S4))
        .bg(ink.surface)
        .border_1()
        .border_color(ink.border)
        .rounded(px(radius::CARD))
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
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .child(hint),
                ),
        )
        .child(div().mt(px(space::S3)).child(panel))
}

const ASR_MODEL_CHOICES: [oneasr_core::ModelId; 4] = [
    oneasr_core::ModelId::Qwen3Asr06B,
    oneasr_core::ModelId::Qwen3Asr06BInt8,
    oneasr_core::ModelId::Qwen3Asr17B,
    oneasr_core::ModelId::Qwen3Asr17BInt8,
];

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
            btn::secondary(ElementId::Name(format!("{group}-{}", id.as_str()).into()))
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

fn form_row(ink: &Ink, label: &'static str, control: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(space::S6))
        .py(px(10.0))
        .border_b_1()
        .border_color(ink.border)
        .child(
            div()
                .w(px(220.0))
                .flex_shrink_0()
                .text_size(px(fs::BODY))
                .font_weight(FontWeight(500.0))
                .text_color(ink.fg)
                .child(label),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .child(control),
        )
}

fn field(ink: &Ink, label: &'static str, control: impl IntoElement) -> Div {
    form_row(ink, label, control)
}

fn batch_stepper(value: usize, cx: &mut Context<OneAsrApp>) -> Div {
    let shown = oneasr_core::clamp_asr_batch(value);
    let at_min = shown <= oneasr_core::ASR_BATCH_MIN;
    let at_max = shown >= oneasr_core::ASR_BATCH_MAX;
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(space::S2))
        .child(
            btn::ghost("asr-batch-less")
                .small()
                .label("−")
                .disabled(at_min)
                .accessibility_label(t(L::S_BATCH_LESS))
                .tooltip(t(L::S_BATCH_LESS))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.update_settings(cx, |s| {
                        let current = oneasr_core::clamp_asr_batch(s.asr_batch);
                        s.asr_batch = current.saturating_sub(1).max(oneasr_core::ASR_BATCH_MIN);
                    });
                })),
        )
        .child(
            div()
                .w(px(size::CONTROL_FIELD_INNER))
                .flex_shrink_0()
                .text_center()
                .text_size(px(fs::BODY))
                .font_features(crate::design::tabular())
                .child(shown.to_string()),
        )
        .child(
            btn::ghost("asr-batch-more")
                .small()
                .label("+")
                .disabled(at_max)
                .accessibility_label(t(L::S_BATCH_MORE))
                .tooltip(t(L::S_BATCH_MORE))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.update_settings(cx, |s| {
                        let current = oneasr_core::clamp_asr_batch(s.asr_batch);
                        s.asr_batch = (current + 1).min(oneasr_core::ASR_BATCH_MAX);
                    });
                })),
        )
}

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
        button.secondary()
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
    checked: bool,
    cx: &mut Context<OneAsrApp>,
    on_change: impl Fn(&mut OneAsrApp, bool, &mut Context<OneAsrApp>) + 'static,
) -> Div {
    let ink = ink(cx);
    let switch = Switch::new(ElementId::Name(format!("sw-{label}").into()))
        .checked(checked)
        .accessibility_label(label)
        .on_click(cx.listener(move |this, on: &bool, _, cx| on_change(this, *on, cx)));
    form_row(&ink, label, div().flex().items_center().child(switch))
}

fn path_row(
    label: &'static str,
    path: &str,
    target: DirTarget,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    path_row_inner(label, path, target, false, cx)
}

fn path_row_open(
    label: &'static str,
    path: &str,
    target: DirTarget,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    path_row_inner(label, path, target, true, cx)
}

fn path_row_inner(
    label: &'static str,
    path: &str,
    target: DirTarget,
    openable: bool,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let ink = ink(cx);
    let browse = btn::secondary(ElementId::Name(format!("pick-{label}").into()))
        .small()
        .icon(IconName::FolderOpen)
        .label(t(L::S_BROWSE))
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.pick_dir(target, cx);
        }));
    let mut buttons = div().flex().items_center().gap(px(space::S2)).child(browse);
    if openable {
        buttons = buttons.child(
            btn::ghost(ElementId::Name(format!("open-{label}").into()))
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
        div()
            .flex()
            .items_center()
            .gap(px(space::S2))
            .child(
                div()
                    .flex_1()
                    .min_w(px(160.0))
                    .max_w(px(360.0))
                    .h(px(size::CONTROL_FIELD))
                    .flex()
                    .items_center()
                    .px(px(space::S3))
                    .rounded(px(radius::CONTROL))
                    .bg(ink.surface)
                    .border_1()
                    .border_color(ink.border)
                    .text_size(px(fs::META))
                    .text_color(ink.muted)
                    .bg(ink.surface)
                    .overflow_hidden()
                    .child(
                        div()
                            .w_full()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(path.to_owned()),
                    ),
            )
            .child(buttons),
    )
}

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
            btn::secondary(ElementId::Name(format!("{id}-{ix}").into()))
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
            btn::secondary(ElementId::Name(format!("{id}-{ix}").into()))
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

fn format_toggle(
    id: &'static str,
    label: &'static str,
    checked: bool,
    enabled: usize,
    cx: &mut Context<OneAsrApp>,
) -> impl IntoElement {
    let only_one = checked && enabled == 1;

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
    let items: Vec<(String, bool)> = langs
        .iter()
        .map(|lang| {
            (
                crate::i18n::source_language_label(lang.id, oneasr_core::i18n::ui_lang()),
                lang.id == s.language,
            )
        })
        .collect();
    btn::secondary("settings-language")
        .icon(IconName::Languages)
        .label(lang_label(&s.language))
        .dropdown_menu(move |menu, _, _| {
            let mut menu = menu;
            for (ix, (label, checked)) in items.iter().enumerate() {
                let handler = handlers[ix].clone();
                menu = menu.item(
                    PopupMenuItem::new(label.clone())
                        .checked(*checked)
                        .on_click(move |e, w, cx| (*handler)(e, w, cx)),
                );
            }
            menu
        })
}

fn lang_label(id: &str) -> String {
    if oneasr_core::lang::source_language_by_id(id).is_none() {
        return t(L::S_LANG_FALLBACK).to_owned();
    }
    crate::i18n::source_language_label(id, oneasr_core::i18n::ui_lang())
}

fn _settings_ty(_: &Settings) {}

fn download_row(
    app: &OneAsrApp,
    which: DownloadTarget,
    status: &crate::app::EngineStatus,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let ink = ink(cx);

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
            btn::ghost(ElementId::Name(
                format!("dl-cancel-{}", status.label).into(),
            ))
            .small()
            .icon(IconName::X)
            .label(t(L::S_MODEL_CANCEL))
            .on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| this.cancel_download(which, cx)),
            ),
        );
    } else if !status.ready && status.skipped.is_none() {
        row = row.child(
            btn::secondary(ElementId::Name(format!("dl-{}", status.label).into()))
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
        ink.accent
    } else if status.ready {
        ink.success
    } else {
        ink.muted
    }
}

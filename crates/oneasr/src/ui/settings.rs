use gpui_kit::assets::IconName;
use gpui_kit::base::Scrollbar;
use gpui_kit::component::Selectable;
use gpui_kit::component::button::{Button, ButtonGroup, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use oneasr_core::settings::Settings;

use crate::app::{DirTarget, OneAsrApp};
use crate::design::theme::{self, AppTheme};
use crate::design::tokens::{fs, layout, radius, size, space};
use crate::design::{Ink, ink};
use crate::i18n::{L, t};
use crate::ui::btn;

use std::rc::Rc;

type ThemeMenuHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

pub fn actions(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let dirty = app.settings_dirty();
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

pub fn render(app: &OneAsrApp, window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let width = layout::Width::from_px(f32::from(window.viewport_size().width));
    let s = app.settings();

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
                t(L::S_THEME),
                div().flex().items_center().child(theme_menu(app, s, cx)),
            ))
            .child(field(
                &ink,
                t(L::S_DEFAULT_LANG),
                div()
                    .flex()
                    .items_center()
                    .child(default_language_menu(app, s, cx)),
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
            .when(s.asr_supports_batch(), |this| {
                this.child(field(&ink, t(L::S_BATCH), batch_stepper(s.asr_batch, cx)))
            })
            .child(switch_row(
                t(L::SETTINGS_RESIDENT),
                s.resident_models,
                cx,
                |this, on, cx| this.update_settings(cx, |s| s.resident_models = on),
            )),
    );

    let enabled_formats = [s.output_srt, s.output_txt, s.output_vtt, s.output_ass]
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
                        "vtt",
                        "VTT",
                        s.output_vtt,
                        enabled_formats,
                        cx,
                    ))
                    .child(format_toggle(
                        "ass",
                        "ASS",
                        s.output_ass,
                        enabled_formats,
                        cx,
                    ))
                    .child(format_toggle(
                        "json",
                        "JSON",
                        s.output_json,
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
                t(L::FEEDBACK),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(space::S1))
                    .child(
                        btn::secondary("settings-feedback")
                            .label(t(L::FEEDBACK_BUTTON))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.open_feedback(cx);
                            })),
                    )
                    .child(
                        div()
                            .max_w(px(420.0))
                            .text_size(px(fs::META))
                            .text_color(ink.muted)
                            .child(t(L::TIP_FEEDBACK)),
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

    let scroll = div()
        .id(ElementId::Name("settings-scroll".into()))
        .test_support()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_wrap()
        .items_start()
        .gap(px(space::S4))
        .track_scroll(&app.settings_scroll)
        .overflow_y_scroll();

    let scroll = if width.is_wide() {
        scroll
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(space::S4))
                    .child(general),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(space::S4))
                    .child(output)
                    .child(system),
            )
    } else {
        scroll.child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(space::S4))
                .child(general)
                .child(output)
                .child(system),
        )
    };

    div()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .child(scroll)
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

    let update = app.update_state();
    let (label, primary, enabled, hint) = match update {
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
    let available = matches!(update, UpdateState::Available { .. });
    let url = match update {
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

    let hue = if matches!(update, UpdateState::Failed(_)) {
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
        .on_change(cx.listener(move |this, on: &bool, _, cx| on_change(this, *on, cx)));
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
        .on_change(cx.listener(move |this, on: &bool, _, cx| {
            this.update_settings(cx, |s| match id {
                "srt" => s.output_srt = *on,
                "txt" => s.output_txt = *on,
                "vtt" => s.output_vtt = *on,
                "json" => s.output_json = *on,
                _ => s.output_ass = *on,
            });
        }))
}

fn default_language_menu(
    app: &OneAsrApp,
    s: &Settings,
    cx: &mut Context<OneAsrApp>,
) -> impl IntoElement {
    let trigger = btn::secondary("settings-language")
        .icon(IconName::Languages)
        .label(lang_label(&s.language));
    crate::ui::lang_picker::language_popover(
        app,
        "settings".to_owned(),
        s.available_languages(),
        &s.language,
        false,
        trigger,
        |this, id, cx| {
            this.update_settings(cx, |s| s.language = id.to_owned());
        },
        None,
        cx,
    )
}

fn theme_menu(_app: &OneAsrApp, s: &Settings, cx: &mut Context<OneAsrApp>) -> impl IntoElement {
    let current = AppTheme::from_id(&s.selected_theme);
    let trigger = btn::secondary("settings-theme")
        .icon(IconName::Palette)
        .label(theme_label(current.id))
        .accessibility_label(t(L::S_THEME));

    let handlers: Vec<ThemeMenuHandler> = theme::ALL
        .iter()
        .map(|item| {
            let id = item.id;
            Rc::new(
                cx.listener(move |this: &mut OneAsrApp, _: &ClickEvent, _, cx| {
                    this.update_settings(cx, |s| s.selected_theme = id.to_owned());
                    theme::apply_by_id(id, cx);
                }),
            ) as ThemeMenuHandler
        })
        .collect();

    trigger
        .dropdown_menu(move |menu, _, _| {
            let mut menu = menu;
            for (ix, item) in theme::ALL.iter().enumerate() {
                let handler = handlers[ix].clone();
                menu = menu.item(
                    PopupMenuItem::new(theme_label(item.id).to_owned())
                        .checked(item.id == current.id)
                        .on_click(move |e, w, cx| (*handler)(e, w, cx)),
                );
            }
            menu
        })
        .into_any_element()
}

fn theme_label(id: &str) -> &'static str {
    match id {
        theme::ID_CELADON => t(L::THEME_CELADON),
        theme::ID_PAPER => t(L::THEME_PAPER),
        theme::ID_MOONLIGHT => t(L::THEME_MOONLIGHT),
        theme::ID_PINE_SOOT => t(L::THEME_PINE_SOOT),
        theme::ID_DUSK_HILL => t(L::THEME_DUSK_HILL),
        _ => t(L::THEME_CELADON),
    }
}

fn lang_label(id: &str) -> String {
    if oneasr_core::lang::is_auto_language(id) {
        return crate::i18n::source_language_label(
            oneasr_core::lang::LANG_AUTO,
            oneasr_core::i18n::ui_lang(),
        );
    }
    if oneasr_core::lang::source_language_by_id(id).is_none() {
        return t(L::S_LANG_FALLBACK).to_owned();
    }
    crate::i18n::source_language_label(id, oneasr_core::i18n::ui_lang())
}

fn _settings_ty(_: &Settings) {}

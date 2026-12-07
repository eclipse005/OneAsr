use gpui_kit::assets::IconName;
use gpui_kit::base::Scrollbar;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use oneasr_core::settings::{MOTION_OFF, MOTION_ON, MOTION_SYSTEM, Settings};

use crate::app::{DirTarget, OneAsrApp};
use crate::design::theme;
use crate::design::tokens::{fs, layout, radius, size, space};
use crate::design::{Ink, ink};
use crate::i18n::{L, t};
use crate::ui::btn;

/// 单栏设置页里卡片的宽度上限。整页 1280 而每行只有「标签 + 一个控件」时，
/// 右边会空掉一大半；封住上限再居中，表单的左右两段看起来才像同一张表。
const SINGLE_COL_MAX: f32 = 760.0;
const LABEL_COL_W: f32 = 196.0;
const LABEL_COL_W_COMPACT: f32 = 144.0;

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

pub fn render(app: &OneAsrApp, window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let width = layout::Width::from_px(f32::from(window.viewport_size().width));
    let label_w = if matches!(width, layout::Width::Compact) {
        LABEL_COL_W_COMPACT
    } else {
        LABEL_COL_W
    };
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
                label_w,
                false,
                t(L::S_UI_LANG),
                seg3(
                    "ui-lang",
                    [t(L::S_UI_LANG_SYSTEM), t(L::S_UI_LANG_ZH), "English"],
                    match s.ui_language.as_str() {
                        "zh" => 1,
                        "en" => 2,
                        _ => 0,
                    },
                    window,
                    cx,
                    |this, ix, cx| {
                        let value = match ix {
                            1 => "zh",
                            2 => "en",
                            _ => "system",
                        };
                        this.set_ui_language(value, cx);
                    },
                ),
            ))
            .child(field(
                &ink,
                label_w,
                false,
                t(L::S_THEME),
                theme_chips(app, s, cx),
            ))
            .child(field(
                &ink,
                label_w,
                false,
                t(L::S_DEFAULT_LANG),
                div()
                    .flex()
                    .items_center()
                    .child(default_language_menu(app, s, cx)),
            ))
            .child(switch_row(
                label_w,
                t(L::S_SOUND),
                s.sound,
                cx,
                |this, on, cx| this.update_settings(cx, |s| s.sound = on),
            ))
            .child(switch_row(
                label_w,
                t(L::S_TRAY),
                s.close_to_tray,
                cx,
                |this, on, cx| this.update_settings(cx, |s| s.close_to_tray = on),
            ))
            .child(field(
                &ink,
                label_w,
                true,
                t(L::S_MOTION),
                seg3(
                    "motion",
                    [t(L::S_MOTION_SYSTEM), t(L::S_MOTION_ON), t(L::S_MOTION_OFF)],
                    match s.motion.as_str() {
                        MOTION_ON => 1,
                        MOTION_OFF => 2,
                        _ => 0,
                    },
                    window,
                    cx,
                    |this, ix, cx| {
                        let value = match ix {
                            1 => MOTION_ON,
                            2 => MOTION_OFF,
                            _ => MOTION_SYSTEM,
                        };
                        this.update_settings(cx, |s| s.motion = value.to_owned());
                        // 立刻生效：用户选完就能看到界面变安静（或恢复），
                        // 不用先保存再回来验证。
                        this.apply_motion_preference(cx);
                    },
                ),
            )),
    );

    let engine = section(
        &ink,
        "engine",
        t(L::S_TAB_ENGINE),
        t(L::S_ENGINE_DESC),
        div()
            .flex()
            .flex_col()
            .child(field(
                &ink,
                label_w,
                false,
                t(L::S_BACKEND),
                seg3(
                    "backend",
                    [t(L::S_AUTO), "GPU", "CPU"],
                    match s.backend.as_str() {
                        "gpu" => 1,
                        "cpu" => 2,
                        _ => 0,
                    },
                    window,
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
                this.child(field(
                    &ink,
                    label_w,
                    false,
                    t(L::S_BATCH),
                    batch_stepper(s.asr_batch, cx),
                ))
            })
            .child(switch_row_last(
                label_w,
                t(L::SETTINGS_RESIDENT),
                s.resident_models,
                cx,
                |this, on, cx| this.update_settings(cx, |s| s.resident_models = on),
            )),
    );

    let enabled_formats = [
        s.output_srt,
        s.output_txt,
        s.output_vtt,
        s.output_ass,
        s.output_json,
    ]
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
                label_w,
                t(L::S_ALONGSIDE),
                s.save_next_to_source,
                cx,
                |this, on, cx| this.update_settings(cx, |s| s.save_next_to_source = on),
            ))
            .when(!s.save_next_to_source, |this| {
                this.child(path_row(
                    label_w,
                    t(L::S_OUTPUT_DIR),
                    &s.output_dir.display().to_string(),
                    DirTarget::Output,
                    cx,
                ))
            })
            .child(field(
                &ink,
                label_w,
                false,
                t(L::S_FORMATS),
                formats_control(&ink, s, enabled_formats, cx),
            ))
            .child(switch_row(
                label_w,
                t(L::S_POLISH),
                s.subtitle_beautify,
                cx,
                |this, on, cx| this.update_settings(cx, |s| s.subtitle_beautify = on),
            ))
            .when(matches!(s.language.as_str(), "zh" | "yue"), |this| {
                this.child(field(
                    &ink,
                    label_w,
                    false,
                    t(L::S_HAN),
                    seg2(
                        "text-script",
                        [t(L::S_HAN_SIMPLIFIED), t(L::S_HAN_TRADITIONAL)],
                        usize::from(s.text_script == "traditional"),
                        window,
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
                label_w,
                true,
                t(L::S_SEGMENT),
                seg3(
                    "preset",
                    [t(L::S_SEG_SHORT), t(L::S_SEG_NORMAL), t(L::S_SEG_LOOSE)],
                    match s.subtitle_length_preset.as_str() {
                        "short" => 0,
                        "loose" => 2,
                        _ => 1,
                    },
                    window,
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
            .child(update_row(app, label_w, cx))
            .child(field(
                &ink,
                label_w,
                false,
                t(L::S_CONFIG_FILE),
                div()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap(px(space::S2))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(fs::META))
                            .text_color(ink.muted)
                            .child(
                                config_path
                                    .file_name()
                                    .map(|name| name.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| config_path.display().to_string()),
                            ),
                    )
                    .child(
                        btn::ghost("settings-copy-path")
                            .small()
                            .icon(IconName::Copy)
                            .accessibility_label(t(L::S_COPY_PATH))
                            .tooltip(t(L::S_COPY_PATH))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.copy_config_path(cx);
                            })),
                    )
                    .child(
                        btn::ghost("settings-reveal-config")
                            .small()
                            .icon(IconName::Folder)
                            .accessibility_label(t(L::S_REVEAL_PATH))
                            .tooltip(t(L::S_REVEAL_PATH))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.reveal_config_path(cx);
                            })),
                    ),
            ))
            .child(field(
                &ink,
                label_w,
                false,
                t(L::S_TASK_LOG),
                div()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap(px(space::S2))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(fs::META))
                            .text_color(ink.muted)
                            .child({
                                let path = crate::crashlog::log_path();
                                path.file_name()
                                    .map(|name| name.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| path.display().to_string())
                            }),
                    )
                    .child(
                        btn::ghost("log-copy")
                            .small()
                            .icon(IconName::Copy)
                            .accessibility_label(t(L::S_LOG_COPY))
                            .tooltip(t(L::S_LOG_COPY))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.copy_task_log_path(cx);
                            })),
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
                    .child(div().w(px(1.0)).h(px(18.0)).bg(ink.border))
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
                label_w,
                false,
                t(L::FEEDBACK),
                // 只要一个按钮：说明文字不再堆在下面（会把控件撑出卡片右边界，
                // 也把一行设置变成两块）。`form_row` 的控件列本来就左对齐、
                // 不拉伸，按钮按自己的内容宽排。
                btn::secondary("settings-feedback")
                    .icon(IconName::ExternalLink)
                    .label(t(L::FEEDBACK_BUTTON))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.open_feedback(cx);
                    })),
            ))
            .child(form_row(
                &ink,
                label_w,
                true,
                t(L::S_RESET_LABEL),
                btn::secondary("settings-reset")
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
                    .child(general)
                    .child(engine),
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
                .items_center()
                .gap(px(space::S4))
                .child(
                    div()
                        .w_full()
                        .max_w(px(SINGLE_COL_MAX))
                        .flex()
                        .flex_col()
                        .gap(px(space::S4))
                        .child(general)
                        .child(engine)
                        .child(output)
                        .child(system),
                ),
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
) -> impl IntoElement {
    div()
        .id(ElementId::Name(format!("settings-block-{id}").into()))
        .role(Role::Section)
        .aria_label(title)
        // UI 用例按 id 量卡片边界：任何一行控件都不许越过它。
        .test_support()
        .w_full()
        .min_w_0()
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
                ),
        )
        .child(div().mt(px(space::S3)).min_w_0().child(panel))
}

fn form_row(
    ink: &Ink,
    label_w: f32,
    is_last: bool,
    label: &'static str,
    control: impl IntoElement,
) -> Div {
    div()
        .flex()
        .min_w_0()
        .items_center()
        .gap(px(space::S4))
        .py(px(10.0))
        .when(!is_last, |this| this.border_b_1().border_color(ink.border))
        .child(
            div()
                .w(px(label_w))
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
                .justify_end()
                .child(control),
        )
}

fn field(
    ink: &Ink,
    label_w: f32,
    is_last: bool,
    label: &'static str,
    control: impl IntoElement,
) -> Div {
    form_row(ink, label_w, is_last, label, control)
}

fn batch_stepper(value: usize, cx: &mut Context<OneAsrApp>) -> Div {
    let shown = oneasr_core::clamp_asr_batch(value);
    let at_min = shown <= oneasr_core::ASR_BATCH_MIN;
    let at_max = shown >= oneasr_core::ASR_BATCH_MAX;
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .h(px(size::CONTROL_FIELD))
        .gap(px(2.0))
        .px(px(2.0))
        .rounded(px(radius::CONTROL))
        .border_1()
        .border_color(ink(cx).border)
        .bg(ink(cx).raised)
        .child(
            btn::ghost("asr-batch-less")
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

fn update_row(app: &OneAsrApp, label_w: f32, cx: &mut Context<OneAsrApp>) -> Div {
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
        label_w,
        false,
        t(L::S_UPDATE),
        div()
            .flex()
            .min_w_0()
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
    label_w: f32,
    label: &'static str,
    checked: bool,
    cx: &mut Context<OneAsrApp>,
    on_change: impl Fn(&mut OneAsrApp, bool, &mut Context<OneAsrApp>) + 'static,
) -> Div {
    switch_row_inner(label_w, false, label, checked, cx, on_change)
}

fn switch_row_last(
    label_w: f32,
    label: &'static str,
    checked: bool,
    cx: &mut Context<OneAsrApp>,
    on_change: impl Fn(&mut OneAsrApp, bool, &mut Context<OneAsrApp>) + 'static,
) -> Div {
    switch_row_inner(label_w, true, label, checked, cx, on_change)
}

fn switch_row_inner(
    label_w: f32,
    is_last: bool,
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
    form_row(
        &ink,
        label_w,
        is_last,
        label,
        div().flex().items_center().child(switch),
    )
}

fn path_row(
    label_w: f32,
    label: &'static str,
    path: &str,
    target: DirTarget,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    path_row_inner(label_w, label, path, target, false, cx)
}

fn path_row_inner(
    label_w: f32,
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
        label_w,
        false,
        label,
        div()
            .flex_1()
            .min_w_0()
            .justify_end()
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
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
    on_pick: impl Fn(&mut OneAsrApp, usize, &mut Context<OneAsrApp>) + Clone + 'static,
) -> AnyElement {
    crate::ui::segmented::segmented(id, &labels, &[], selected, window, cx, on_pick)
}

fn seg2(
    id: &'static str,
    labels: [&'static str; 2],
    selected: usize,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
    on_pick: impl Fn(&mut OneAsrApp, usize, &mut Context<OneAsrApp>) + Clone + 'static,
) -> AnyElement {
    crate::ui::segmented::segmented(id, &labels, &[], selected, window, cx, on_pick)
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

/// 输出格式复选框 + 「最后一种格式不能关」的原因。
///
/// 原因单独占一行：挤在复选框同一行的末尾时，卡片右边缘会把它截成
/// 「至少保留一」——用户看不到结论，只看到一条被裁掉的句子。
fn formats_control(ink: &Ink, s: &Settings, enabled: usize, cx: &mut Context<OneAsrApp>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(space::S1))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(space::S2))
                .child(format_toggle("srt", "SRT", s.output_srt, enabled, cx))
                .child(format_toggle("txt", "TXT", s.output_txt, enabled, cx))
                .child(format_toggle("vtt", "VTT", s.output_vtt, enabled, cx))
                .child(format_toggle("ass", "ASS", s.output_ass, enabled, cx))
                .child(format_toggle("json", "JSON", s.output_json, enabled, cx)),
        )
        .when(enabled == 1, |this| {
            this.child(
                div()
                    .text_size(px(fs::META))
                    .line_height(crate::design::line_meta())
                    .text_color(ink.muted)
                    .child(t(L::S_ONE_FORMAT)),
            )
        })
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
        crate::ui::dropdown_button(&ink(cx), trigger),
        |this, id, cx| {
            this.update_settings(cx, |s| s.language = id.to_owned());
        },
        None,
        cx,
    )
}

/// 五张主题预览卡：三枚色块（底色 / 卡面 / 强调）+ 名字，选完立刻生效。
///
/// 常驻边框宽度不变，选中只换边框与底色（见 docs/lessons.md §1）。
fn theme_chips(_app: &OneAsrApp, s: &Settings, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let mut row = div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_end()
        .gap(px(space::S2));
    for item in theme::ALL {
        let id = item.id;
        let selected = id == s.selected_theme;
        let preview = theme::preview(id);
        row = row.child(
            div()
                .id(ElementId::Name(format!("theme-pick-{id}").into()))
                .test_support()
                .h(px(size::CONTROL_FIELD))
                .px(px(space::S2))
                .flex()
                .items_center()
                .gap(px(space::S2))
                .rounded(px(radius::CONTROL))
                .border_1()
                .border_color(if selected { ink.accent } else { ink.border })
                .bg(if selected {
                    ink.accent_soft
                } else {
                    ink.raised
                })
                .role(Role::RadioButton)
                .aria_label(theme_label(id))
                .aria_selected(selected)
                .hover(|style| style.bg(if selected { ink.accent_soft } else { ink.hover }))
                .on_click(
                    cx.listener(move |this: &mut OneAsrApp, _: &ClickEvent, _, cx| {
                        this.update_settings(cx, |s| s.selected_theme = id.to_owned());
                        theme::apply_by_id(id, cx);
                    }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(2.0))
                        .child(swatch(preview.ground, &ink))
                        .child(swatch(preview.surface, &ink))
                        .child(swatch(preview.accent, &ink)),
                )
                .child(
                    div()
                        .whitespace_nowrap()
                        .text_size(px(fs::META))
                        .text_color(if selected { ink.accent_fg } else { ink.fg })
                        .child(theme_label(id)),
                ),
        );
    }
    row.into_any_element()
}

fn swatch(color: Hsla, ink: &Ink) -> Div {
    div()
        .size(px(10.0))
        .rounded(px(radius::PILL))
        .border_1()
        .border_color(ink.border)
        .bg(color)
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

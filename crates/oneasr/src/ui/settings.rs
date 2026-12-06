use gpui_kit::assets::IconName;
use gpui_kit::base::Scrollbar;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use oneasr_core::settings::{MOTION_OFF, MOTION_ON, MOTION_SYSTEM, Settings};

use crate::app::{DirTarget, OneAsrApp};
use crate::design::motion;
use crate::design::theme::{self, AppTheme};
use crate::design::tokens::{fs, layout, radius, size, space};
use crate::design::{Ink, ink};
use crate::i18n::{L, t};
use crate::ui::btn;

use std::cell::RefCell;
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
                    window,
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
            .child(update_row(app, cx))
            .child(field(
                &ink,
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
        .child(div().mt(px(space::S3)).min_w_0().child(panel))
}

fn form_row(ink: &Ink, label: &'static str, control: impl IntoElement) -> Div {
    div()
        .flex()
        .min_w_0()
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
            .min_w_0()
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
    segmented(id, &labels, selected, window, cx, on_pick)
}

fn seg2(
    id: &'static str,
    labels: [&'static str; 2],
    selected: usize,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
    on_pick: impl Fn(&mut OneAsrApp, usize, &mut Context<OneAsrApp>) + Clone + 'static,
) -> AnyElement {
    segmented(id, &labels, selected, window, cx, on_pick)
}

/// 分段控件里一格的几何：相对第一格左边缘的 `x` 与自身宽度。
/// 格子宽度由文案决定、彼此不等，所以选中块的位置只能量、不能算。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct SegCell {
    x: f32,
    w: f32,
}

/// 分段控件容器的内缩：边框 1px + 内边距 2px。内外圆角按设计指南的
/// `inner = outer - gap` 取，选中块才和容器同一个轮廓（不把端部的角切成方的）。
const SEG_INSET: f32 = 2.0;
const SEG_BORDER: f32 = 1.0;
const SEG_INNER_RADIUS: f32 = radius::CONTROL - SEG_INSET - SEG_BORDER;

/// 选中块的位置状态。它要跨帧活着，但不属于设置模型（不落盘）。
struct SegThumbState {
    /// prepaint 量出来的格子几何。第一帧还是空的，量到之后补一帧才画得对。
    cells: Rc<RefCell<Vec<SegCell>>>,
    /// 选中块的下标位置，可以是小数：目标变了就从当前采样值继续，不从旧端点重来。
    pos: motion::Tween,
    selected: usize,
}

/// 一组单选的焦点句柄：整组共用一个 Tab 停靠点，方向键靠它们在格子之间移动焦点。
/// 句柄必须跨帧稳定，才能记住“焦点现在在哪一格”；格子数是静态的（`seg2` / `seg3`
/// 传的是定长数组），所以只在第一次挂载时按格数建一次。
struct SegFocus {
    handles: Vec<FocusHandle>,
}

/// 选中块在两个格子之间插值：`pos` 是小数下标。
fn thumb_rect(cells: &[SegCell], pos: f32) -> Option<(f32, f32)> {
    let last = cells.len().checked_sub(1)?;
    let pos = pos.clamp(0.0, last as f32);
    let ix = pos.floor() as usize;
    let t = pos - ix as f32;
    let from = cells[ix];
    let to = cells.get(ix + 1).copied().unwrap_or(from);
    Some((from.x + (to.x - from.x) * t, from.w + (to.w - from.w) * t))
}

/// 分段控件：容器 + 绝对定位的选中块 + 上面的文字格子。
///
/// 不直接用 `ButtonGroup`：它把选中填充画在每个按钮自己身上，块就没法从一个格子
/// 滑到另一个格子。但键盘语义仍按单选组（ARIA radio group）来：
///
/// - **整组一个 Tab 停靠点**：只有选中的那一格是 `tab_stop`，其余格子进不了 Tab 序；
/// - **方向键（左/右/上/下）换选项**：选中跟随焦点，到头绕回第一格；
/// - Enter / Space 激活当前格：gpui 为“聚焦且可点击”的元素在这两个键的 key-up 上
///   合成一次 `ClickEvent::Keyboard`（`gpui-pre/src/elements/div.rs`），所以这里不
///   再手写一份，手写会跟内置的各触发一遍。
fn segmented(
    id: &'static str,
    labels: &[&'static str],
    selected: usize,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
    on_pick: impl Fn(&mut OneAsrApp, usize, &mut Context<OneAsrApp>) + Clone + 'static,
) -> AnyElement {
    let ink = ink(cx);
    let now = cx.background_executor().now();
    let selected = selected.min(labels.len().saturating_sub(1));
    let focus: Rc<Vec<FocusHandle>> = Rc::new(
        window
            .use_keyed_state(
                ElementId::Name(format!("seg-focus-{id}").into()),
                cx,
                |_, cx| SegFocus {
                    handles: (0..labels.len()).map(|_| cx.focus_handle()).collect(),
                },
            )
            .read(cx)
            .handles
            .clone(),
    );

    let state = window.use_keyed_state(
        ElementId::Name(format!("seg-state-{id}").into()),
        cx,
        |_, _| SegThumbState {
            cells: Rc::new(RefCell::new(Vec::new())),
            pos: motion::Tween::with_duration(selected as f32, now, motion::DUR_POPOVER),
            selected,
        },
    );
    if state.read(cx).selected != selected {
        state.update(cx, |state, _| {
            state.pos.retarget(selected as f32, now);
            state.selected = selected;
        });
    }
    let (cells, pos, running) = {
        let state = state.read(cx);
        (
            state.cells.clone(),
            state.pos.value(now),
            state.pos.is_running(now),
        )
    };
    // 只有还在滑的时候才补下一帧，静止时分段控件不占帧。
    if running {
        window.request_animation_frame();
    }

    let thumb = thumb_rect(&cells.borrow(), pos).map(|(x, w)| {
        div()
            // UI 用例按 id 读它的几何，断言选中块真的落在选中的那一格上。
            .id(ElementId::Name(format!("seg-thumb-{id}").into()))
            .test_support()
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(x))
            .w(px(w))
            .rounded(px(SEG_INNER_RADIUS))
            .bg(ink.surface)
    });

    // 只量格子：`on_children_prepainted` 的顺序与子元素顺序一致。
    let measured = cells.clone();
    let mut cells_row = div().flex().items_center().h_full().on_children_prepainted(
        move |bounds: Vec<Bounds<Pixels>>, window, _| {
            let Some((first, rest)) = bounds.split_first() else {
                return;
            };
            let mut next = Vec::with_capacity(bounds.len());
            next.push(SegCell {
                x: 0.0,
                w: f32::from(first.size.width),
            });
            for bound in rest {
                next.push(SegCell {
                    x: f32::from(bound.origin.x - first.origin.x),
                    w: f32::from(bound.size.width),
                });
            }
            if *measured.borrow() != next {
                *measured.borrow_mut() = next;
                // 本帧的选中块已经拿旧几何画完了，量到变化必须再要一帧。
                window.request_animation_frame();
            }
        },
    );

    let cell_count = labels.len() as isize;
    for (ix, label) in labels.iter().enumerate() {
        let is_selected = ix == selected;
        let Some(handle) = focus.get(ix).cloned() else {
            continue;
        };
        // 单一 Tab 停靠点：只有选中的那一格能 Tab 到，其余格子仍按 0 号序排，
        // 但 `tab_stop(false)` 让它们进不了 Tab 序。停靠点必须写在句柄上：
        // 显式 `track_focus` 的元素会忽略元素级的 `tab_index` / `tab_stop`。
        let handle = handle.tab_index(0).tab_stop(is_selected);
        let on_click = on_pick.clone();
        let on_key = on_pick.clone();
        let peers = focus.clone();
        cells_row = cells_row.child(
            div()
                .id(ElementId::Name(format!("{id}-{ix}").into()))
                // 纯 div 的 id 不进测试观察表（组件是在自己的 base 上挂
                // `.test_support()` 才被看见的），这里显式挂上，UI 用例才找得到格子。
                .test_support()
                .track_focus(&handle)
                .h_full()
                .px(px(space::S3))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(SEG_INNER_RADIUS))
                // 焦点框用常驻透明边框只换颜色：状态不改几何（见 docs/lessons.md §1）。
                .border_1()
                .border_color(gpui_kit::transparent_black())
                .text_size(px(fs::META))
                .text_color(if is_selected { ink.fg } else { ink.muted })
                .when(!is_selected, |this| this.hover(|s| s.bg(ink.hover)))
                .role(Role::RadioButton)
                .aria_label((*label).to_owned())
                .aria_selected(is_selected)
                .focus_visible(|s| s.border_color(ink.accent))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| on_click(this, ix, cx)))
                .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
                    let step = match ev.keystroke.key.as_str() {
                        "right" | "down" => 1isize,
                        "left" | "up" => -1,
                        // Enter / Space 交给 gpui 的“聚焦元素键盘激活”，这里不碰。
                        _ => return,
                    };
                    if ev.keystroke.modifiers.modified() {
                        return;
                    }
                    let next = (ix as isize + step).rem_euclid(cell_count) as usize;
                    // 单选组：选中跟随焦点，到头绕回第一格。
                    if let Some(handle) = peers.get(next) {
                        window.focus(handle, cx);
                    }
                    on_key(this, next, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                }))
                .child(*label),
        );
    }

    div()
        .id(ElementId::Name(format!("seg-{id}").into()))
        .test_support()
        .role(Role::RadioGroup)
        .aria_orientation(Orientation::Horizontal)
        .flex()
        .items_center()
        .h(px(size::CONTROL_FIELD))
        .p(px(SEG_INSET))
        .rounded(px(radius::CONTROL))
        .border_1()
        .border_color(ink.border)
        .bg(ink.control)
        .child(
            div()
                .relative()
                .flex()
                .items_center()
                .h_full()
                .children(thumb)
                .child(cells_row),
        )
        .into_any_element()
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

#[cfg(test)]
mod tests {
    // 只引被测的两个符号：`super::*` 会把整个 UI 模块的大型泛型拖进 `#[test]`
    // 的宏展开，撞上 crate 默认的 recursion_limit。
    use super::{SegCell, thumb_rect};

    /// 三格宽度故意不一样：位置只能量、不能按 `1/n` 算，插值必须吃实测几何。
    fn cells() -> Vec<SegCell> {
        vec![
            SegCell { x: 0.0, w: 40.0 },
            SegCell { x: 40.0, w: 64.0 },
            SegCell { x: 104.0, w: 48.0 },
        ]
    }

    #[test]
    fn thumb_rect_sits_exactly_on_a_cell_when_settled() {
        let cells = cells();
        assert_eq!(thumb_rect(&cells, 0.0), Some((0.0, 40.0)));
        assert_eq!(thumb_rect(&cells, 1.0), Some((40.0, 64.0)));
        assert_eq!(thumb_rect(&cells, 2.0), Some((104.0, 48.0)));
    }

    #[test]
    fn thumb_rect_interpolates_between_uneven_cells() {
        let cells = cells();
        let (x, w) = thumb_rect(&cells, 0.5).expect("半路应有位置");
        assert!((x - 20.0).abs() < 1e-3, "x = {x}");
        assert!((w - 52.0).abs() < 1e-3, "宽度也要插值，实际 {w}");
    }

    #[test]
    fn thumb_rect_clamps_and_tolerates_unmeasured_cells() {
        let cells = cells();
        assert_eq!(thumb_rect(&cells, -3.0), Some((0.0, 40.0)));
        assert_eq!(thumb_rect(&cells, 99.0), Some((104.0, 48.0)));
        // 第一帧还没量到：没有选中块可画，调用方据此不画。
        assert_eq!(thumb_rect(&[], 1.0), None);
    }
}

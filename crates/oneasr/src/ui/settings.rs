use gpui_kit::assets::IconName;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use oneasr_core::i18n::UiLang;
use oneasr_core::settings::Settings;

use crate::app::{DirTarget, KeybindingFeedback, OneAsrApp};
use crate::design::theme;
use crate::design::tokens::{fs, layout, radius, size, space};
use crate::design::{Ink, ink};
use crate::i18n::{L, ShortcutPlatform, t};
use crate::keymap::{self, ShortcutGroup};
use crate::ui::btn;
use crate::ui::segmented::SegIcon;

const SINGLE_COL_MAX: f32 = 760.0;

/// 行内说明那一列的宽度上限：说明在标签下面，最多占这么宽，
/// 控件区不会被挤没（说明再长也是两行以内的事）。
const HINT_COL: f32 = 300.0;

pub fn actions(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let dirty = app.settings_dirty();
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
                btn::danger_ghost("settings-discard")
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
            crate::i18n::shortcut(t(L::SAVE_SHORTCUT))
        } else {
            t(L::S_NO_CHANGES).to_owned()
        })
        .disabled(!dirty)
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.settings_save(cx)));
    row.child(save).into_any_element()
}

pub fn render(app: &OneAsrApp, window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let width = layout::Width::from_px(f32::from(window.viewport_size().width));
    let s = app.settings();

    let lang = oneasr_core::i18n::ui_lang();
    let (ui_lang_labels, ui_lang_hints) = ui_lang_choices(lang);
    let (backend_labels, backend_hints) = backend_choices(lang);
    let (segment_labels, segment_hints) = segment_choices(lang);
    let (han_labels, han_hints) = han_choices(lang);

    let general = section(
        &ink,
        "general",
        t(L::S_TAB_GENERAL),
        div()
            .flex()
            .flex_col()
            .child(field(
                &ink,
                false,
                t(L::S_UI_LANG),
                None,
                seg(
                    "ui-lang",
                    ui_lang_labels,
                    ui_lang_hints,
                    &UI_LANG_ICONS,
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
                false,
                t(L::S_THEME),
                None,
                theme_chips(app, s, width, window, cx),
            ))
            .child(switch_row(
                "sound",
                false,
                t(L::S_SOUND),
                None,
                s.sound,
                cx,
                |this, on, cx| this.update_settings(cx, |s| s.sound = on),
            ))
            .child(switch_row(
                "tray",
                false,
                t(L::S_TRAY),
                Some(t(L::S_HINT_TRAY)),
                s.close_to_tray,
                cx,
                |this, on, cx| this.update_settings(cx, |s| s.close_to_tray = on),
            )),
        section_top_rule(0, width.is_wide()),
    );

    let engine = section(
        &ink,
        "engine",
        t(L::S_TAB_ENGINE),
        div()
            .flex()
            .flex_col()
            .child(field(
                &ink,
                false,
                t(L::S_DEFAULT_LANG),
                Some(t(L::S_HINT_DEFAULT_LANG)),
                div()
                    .flex()
                    .items_center()
                    .child(default_language_menu(app, s, window, cx)),
            ))
            .child(field(
                &ink,
                false,
                t(L::S_BACKEND),
                None,
                seg(
                    "backend",
                    backend_labels,
                    backend_hints,
                    &[],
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
            .child(switch_row(
                "vad-refine",
                false,
                t(L::S_VAD_REFINE),
                Some(t(L::S_HINT_VAD_REFINE)),
                s.vad_refine,
                cx,
                |this, on, cx| this.update_settings(cx, |s| s.vad_refine = on),
            ))
            .when(s.asr_supports_batch(), |this| {
                this.child(field(
                    &ink,
                    false,
                    t(L::S_BATCH),
                    Some(t(L::S_HINT_BATCH)),
                    batch_stepper(s.asr_batch, cx),
                ))
            })
            .child(switch_row(
                "resident",
                true,
                t(L::SETTINGS_RESIDENT),
                Some(t(L::S_HINT_RESIDENT)),
                s.resident_models,
                cx,
                |this, on, cx| this.update_settings(cx, |s| s.resident_models = on),
            )),
        section_top_rule(1, width.is_wide()),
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
        div()
            .flex()
            .flex_col()
            .child(switch_row(
                "alongside",
                false,
                t(L::S_ALONGSIDE),
                Some(t(L::S_HINT_ALONGSIDE)),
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
            .child(formats_row(
                &ink,
                t(L::S_FORMATS),
                t(L::S_HINT_FORMATS),
                formats_control(s, enabled_formats, cx),
            ))
            .child(switch_row(
                "polish",
                false,
                t(L::S_POLISH),
                Some(t(L::S_HINT_POLISH)),
                s.subtitle_beautify,
                cx,
                |this, on, cx| this.update_settings(cx, |s| s.subtitle_beautify = on),
            ))
            .when(matches!(s.language.as_str(), "zh" | "yue"), |this| {
                this.child(field(
                    &ink,
                    false,
                    t(L::S_HAN),
                    None,
                    seg(
                        "text-script",
                        han_labels,
                        han_hints,
                        &[],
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
            .child(form_row(
                &ink,
                true,
                Some("segment"),
                t(L::S_SEGMENT),
                Some(t(L::S_HINT_SEGMENT)),
                seg(
                    "preset",
                    segment_labels,
                    segment_hints,
                    &[],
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
        section_top_rule(2, width.is_wide()),
    );

    let config_path = oneasr_core::paths::settings_path();
    let system = section(
        &ink,
        "system",
        t(L::S_TAB_SYSTEM),
        div()
            .flex()
            .flex_col()
            .child(update_row(app, cx))
            .child(field(
                &ink,
                false,
                t(L::S_CONFIG_FILE),
                None,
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
                        btn::icon("settings-copy-path", IconName::Copy, t(L::S_COPY_PATH))
                            .small()
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.copy_config_path(cx);
                            })),
                    )
                    .child(
                        btn::icon(
                            "settings-reveal-config",
                            IconName::Folder,
                            t(L::S_REVEAL_PATH),
                        )
                        .small()
                        .on_click(cx.listener(
                            |this, _: &ClickEvent, _, cx| {
                                this.reveal_config_path(cx);
                            },
                        )),
                    ),
            ))
            .child(field(
                &ink,
                false,
                t(L::S_TASK_LOG),
                None,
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
                        btn::icon("log-copy", IconName::Copy, t(L::S_LOG_COPY))
                            .small()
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
                        btn::icon("log-reveal", IconName::Folder, t(L::S_LOG_REVEAL))
                            .small()
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.reveal_task_log(cx);
                            })),
                    )
                    .child(div().w(px(1.0)).h(px(18.0)).bg(ink.border))
                    .child(
                        btn::danger_icon("log-clear", IconName::Trash, t(L::S_LOG_CLEAR))
                            .small()
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.request_clear_task_log(window, cx);
                            })),
                    ),
            ))
            .child(form_row(
                &ink,
                false,
                None,
                t(L::FEEDBACK),
                None,
                btn::secondary("settings-feedback")
                    .icon(IconName::ExternalLink)
                    .label(t(L::FEEDBACK_BUTTON))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.open_feedback(cx);
                    })),
            ))
            .child(form_row(
                &ink,
                false,
                None,
                t(L::S_RESET_LABEL),
                None,
                btn::secondary("settings-reset")
                    .label(t(L::S_RESET))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.request_reset_default(window, cx);
                    })),
            ))
            .child(form_row(
                &ink,
                true,
                None,
                t(L::S_RESTART_SETUP),
                None,
                btn::secondary("settings-restart-setup")
                    .icon(IconName::WandSparkles)
                    .label(t(L::GUIDE_RESTART_SETUP))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.restart_setup(window, cx);
                    })),
            )),
        section_top_rule(3, width.is_wide()),
    );

    let shortcuts = section(
        &ink,
        "shortcuts",
        t(L::S_TAB_SHORTCUTS),
        shortcuts_panel(app, &ink, width.is_wide(), cx),
        true,
    );

    let body = if width.is_wide() {
        let left = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(space::S5))
            .child(general)
            .child(engine);
        let right = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(space::S5))
            .child(output)
            .child(system);
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(space::S5))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_start()
                    // 双栏中缝比组内间距宽一档（32px）：左右两列是两个独立分组，
                    // 中缝太窄时右列像左列的续行，分组关系读不出来。
                    .gap(px(space::S7))
                    .child(left)
                    .child(right),
            )
            .child(shortcuts)
    } else {
        let col = div()
            .w_full()
            .max_w(px(SINGLE_COL_MAX))
            .flex()
            .flex_col()
            .gap(px(space::S5))
            .child(general)
            .child(engine)
            .child(output)
            .child(system)
            .child(shortcuts);
        div().w_full().flex().flex_col().items_center().child(col)
    };

    crate::ui::page_scroll("settings-scroll", &app.settings_scroll, width, body)
}

/// 分组顶部的轻分隔线：每列首组不挂，其余组挂一条发丝线。
///
/// 宽屏双栏时列首是第 0、2 组，单栏时只有第 0 组。以前四组各套一张
/// 带边框圆角的卡，分隔靠卡与卡的间距；现在分组平铺，组与组之间只剩
/// 一条线和标题层级——双栏里若把第 2 组也挂上线，右栏顶部会多一条
/// 无主的横线。序号即 `render` 里建分区的顺序，与双栏分配同源。
fn section_top_rule(index: usize, wide: bool) -> bool {
    index != 0 && !(wide && index == 2)
}

/// 一个设置分区：标题 + 内容。
///
/// 标题下面不挂解释：字段就摆在下面，再补一句「这一节决定什么」只是噪音。
/// 分区本身不套卡：组内行与行之间已有发丝线，再套一层边框卡就是
/// 卡在卡里（列表行画在卡面、外面再包一圈分隔，两层线抢戏）。
fn section<T: IntoElement>(
    ink: &Ink,
    id: &'static str,
    title: &'static str,
    panel: T,
    top_rule: bool,
) -> AnyElement {
    div()
        .id(ElementId::Name(format!("settings-block-{id}").into()))
        .role(Role::Section)
        .aria_label(title)
        .test_support()
        .w_full()
        .min_w_0()
        .when(top_rule, |this| {
            this.border_t_1().border_color(ink.border).pt(px(space::S4))
        })
        .child(
            div()
                .id(ElementId::Name(format!("settings-block-{id}-title").into()))
                .test_support()
                .text_size(px(fs::CARD_TITLE))
                .font_weight(FontWeight(600.0))
                .text_color(ink.fg)
                .child(title),
        )
        .child(
            div()
                .id(ElementId::Name(format!("settings-block-{id}-panel").into()))
                .test_support()
                .mt(px(space::S3))
                .min_w_0()
                .child(panel),
        )
        .into_any_element()
}

/// 一行设置：标签 +（可选）行内说明 + 控件。
///
/// 行内说明只给「标签看不出会改变什么」的那几行——不是每行都挂一句。
/// 说明贴在标签下面、控件左边，不占控件的位置。
fn form_row(
    ink: &Ink,
    is_last: bool,
    hint_id: Option<&'static str>,
    label: &'static str,
    hint: Option<&'static str>,
    control: impl IntoElement,
) -> Div {
    div()
        .flex()
        .min_w_0()
        .items_center()
        .gap(px(space::S3))
        .py(px(10.0))
        .when(!is_last, |this| this.border_b_1().border_color(ink.border))
        .child(
            div()
                .flex_shrink_0()
                .max_w(px(HINT_COL))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .whitespace_nowrap()
                        .text_size(px(fs::BODY))
                        .font_weight(FontWeight(500.0))
                        .text_color(ink.fg)
                        .child(label),
                )
                .when_some(hint, |this, hint| {
                    let row = div()
                        .text_size(px(fs::META))
                        .line_height(crate::design::line_meta())
                        .text_color(ink.faint)
                        .child(hint);
                    let row = if let Some(id) = hint_id {
                        row.id(ElementId::Name(format!("settings-hint-{id}").into()))
                            .test_support()
                            .aria_label(hint)
                            .into_any_element()
                    } else {
                        row.into_any_element()
                    };
                    this.child(row)
                }),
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
    is_last: bool,
    label: &'static str,
    hint: Option<&'static str>,
    control: impl IntoElement,
) -> Div {
    form_row(ink, is_last, None, label, hint, control)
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

    // 更新动作只留图标：刷新图标在版本行里人人看得懂，文字交给
    // tooltip 与可达名（与旁边的 GitHub 图标钮同规格、同排）。
    let action_icon = if primary {
        IconName::Download
    } else {
        IconName::RefreshCw
    };
    let button = btn::icon("update-action", action_icon, label)
        .small()
        .when(primary, |button| button.secondary())
        .disabled(!enabled);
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
        false,
        t(L::S_UPDATE),
        None,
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
            .child(button)
            .child(
                btn::icon("update-homepage", IconName::Globe, t(L::S_HOMEPAGE))
                    .small()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.open_release_page(oneasr_core::update::HOMEPAGE, cx);
                    })),
            )
            .child(
                btn::icon("update-github", IconName::Github, t(L::S_REPO_PAGE))
                    .small()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.open_release_page(oneasr_core::update::REPO_PAGE, cx);
                    })),
            ),
    )
}

fn switch_row(
    id: &'static str,
    is_last: bool,
    label: &'static str,
    hint: Option<&'static str>,
    checked: bool,
    cx: &mut Context<OneAsrApp>,
    on_change: impl Fn(&mut OneAsrApp, bool, &mut Context<OneAsrApp>) + 'static,
) -> Div {
    let ink = ink(cx);
    // 元素 id 不跟界面语言走：测试、焦点与键盘定位都要一个稳定的名字。
    let switch = Switch::new(ElementId::Name(format!("sw-{id}").into()))
        .checked(checked)
        .accessibility_label(label)
        .on_change(cx.listener(move |this, on: &bool, _, cx| on_change(this, *on, cx)));
    form_row(
        &ink,
        is_last,
        Some(id),
        label,
        hint,
        div().flex().items_center().child(switch),
    )
}

fn path_row(
    label: &'static str,
    path: &str,
    target: DirTarget,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let ink = ink(cx);
    // 元素 id 用目标的稳定 slug，不跟界面语言变。
    let browse = btn::secondary(ElementId::Name(format!("pick-{}", target.slug()).into()))
        .small()
        .icon(IconName::FolderOpen)
        .label(t(L::S_BROWSE))
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.pick_dir(target, cx);
        }));
    form_row(
        &ink,
        false,
        None,
        label,
        None,
        div()
            .flex_1()
            .min_w_0()
            .flex()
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
            .child(browse),
    )
}

/// 一组选择的分段控件：每个选项自带一句「选它会怎样」。
///
/// 说明同时进 aria_description（读屏念得到），悬停也有原生 tooltip。
#[allow(clippy::too_many_arguments)]
fn seg<const N: usize>(
    id: &'static str,
    labels: [&'static str; N],
    hints: [&'static str; N],
    icons: &[SegIcon],
    selected: usize,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
    on_pick: impl Fn(&mut OneAsrApp, usize, &mut Context<OneAsrApp>) + Clone + 'static,
) -> AnyElement {
    crate::ui::segmented::segmented_with(
        crate::ui::segmented::SegmentedSpec {
            id,
            group: None,
            labels: &labels,
            hints: &hints,
            marks: &[],
            icons,
            selected,
            full: false,
        },
        window,
        cx,
        on_pick,
    )
}

/// 界面语言这一组每个选项前面的图标：跟随系统是显示器，中文 / English 是国旗。
const UI_LANG_ICONS: [SegIcon; 3] = [
    SegIcon::Icon(IconName::Monitor),
    SegIcon::Flag("zh"),
    SegIcon::Flag("en"),
];

/// 界面语言这一组的选项与说明。
fn ui_lang_choices(lang: UiLang) -> ([&'static str; 3], [&'static str; 3]) {
    (
        [
            L::S_UI_LANG_SYSTEM.get(lang),
            L::S_UI_LANG_ZH.get(lang),
            "English",
        ],
        [
            L::S_OPT_UI_LANG_SYSTEM.get(lang),
            L::S_OPT_UI_LANG_ZH.get(lang),
            L::S_OPT_UI_LANG_EN.get(lang),
        ],
    )
}

/// 推理后端这一组的选项与说明。
fn backend_choices(lang: UiLang) -> ([&'static str; 3], [&'static str; 3]) {
    (
        [L::S_AUTO.get(lang), "GPU", "CPU"],
        [
            L::S_OPT_BACKEND_AUTO.get(lang),
            L::S_OPT_BACKEND_GPU.get(lang),
            L::S_OPT_BACKEND_CPU.get(lang),
        ],
    )
}

/// 字幕长度这一组的选项与说明。
fn segment_choices(lang: UiLang) -> ([&'static str; 3], [&'static str; 3]) {
    (
        [
            L::S_SEG_SHORT.get(lang),
            L::S_SEG_NORMAL.get(lang),
            L::S_SEG_LOOSE.get(lang),
        ],
        [
            L::S_OPT_SEG_SHORT.get(lang),
            L::S_OPT_SEG_NORMAL.get(lang),
            L::S_OPT_SEG_LOOSE.get(lang),
        ],
    )
}

/// 中文字形这一组的选项与说明。
fn han_choices(lang: UiLang) -> ([&'static str; 2], [&'static str; 2]) {
    (
        [
            L::S_HAN_SIMPLIFIED.get(lang),
            L::S_HAN_TRADITIONAL.get(lang),
        ],
        [
            L::S_OPT_HAN_SIMPLIFIED.get(lang),
            L::S_OPT_HAN_TRADITIONAL.get(lang),
        ],
    )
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

/// 输出格式有 5 枚复选框，长说明占住左侧时宽屏双栏也会把 JSON 挤到第二行。
/// 把标签与复选框排在第一行（左标签、右复选框一行排齐），说明独占下面一行。
fn formats_row(ink: &Ink, label: &'static str, hint: &'static str, control: Div) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .min_w_0()
        .py(px(10.0))
        .border_b_1()
        .border_color(ink.border)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S3))
                .min_w_0()
                .child(
                    div()
                        .flex_shrink_0()
                        .whitespace_nowrap()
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
                ),
        )
        .child(
            div()
                .id("settings-hint-formats")
                .test_support()
                .aria_label(hint)
                .text_size(px(fs::META))
                .line_height(crate::design::line_meta())
                .text_color(ink.faint)
                .child(hint),
        )
}

fn formats_control(s: &Settings, enabled: usize, cx: &mut Context<OneAsrApp>) -> Div {
    // 「至少保留一种格式」不再常驻一行说明：只剩一项时那枚复选框已经是禁用的，
    // 悬停它就是原生 tooltip（t(L::S_ONE_FORMAT)），说明不丢。
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_end()
        .gap(px(space::S2))
        .child(format_toggle("srt", "SRT", s.output_srt, enabled, cx))
        .child(format_toggle("txt", "TXT", s.output_txt, enabled, cx))
        .child(format_toggle("vtt", "VTT", s.output_vtt, enabled, cx))
        .child(format_toggle("ass", "ASS", s.output_ass, enabled, cx))
        .child(format_toggle("json", "JSON", s.output_json, enabled, cx))
}

fn default_language_menu(
    app: &OneAsrApp,
    s: &Settings,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> impl IntoElement {
    let trigger = btn::secondary("settings-language")
        .icon(IconName::Languages)
        .label(lang_label(&s.language));
    crate::ui::lang_picker::language_popover(
        app,
        crate::ui::lang_picker::LangPickerSpec {
            key: "settings".to_owned(),
            avail: s.available_languages(),
            current: &s.language,
            locked: false,
            footer: None,
        },
        crate::ui::dropdown_button(&ink(cx), trigger),
        |this, id, cx| {
            this.update_settings(cx, |s| s.language = id.to_owned());
        },
        window,
        cx,
    )
}

fn theme_chips(
    _app: &OneAsrApp,
    s: &Settings,
    width: layout::Width,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let lang = s.resolved_ui_language();
    // Wide 双栏里控件区只剩 450–490 px，而五枚色卡按英文全名排开要 581 px，
    // 一行只能压成省略号（Celadon → Cela…）。宽屏因此改排 3 列 × 2 行的等宽网格，
    // 每格 ≥146 px；单栏（Compact / Medium）控件区有 676 px，仍守一行。
    let grid = width.is_wide();
    // 两种排布都要 min_w_0 + max_w_full，否则 Taffy 下默认 min-width: auto
    // 会按五枚色卡的自然总宽撑开，英文标签在双栏里会向左顶出卡片。
    let mut row = if grid {
        div()
            .id("settings-theme-grid")
            .test_support()
            .grid()
            .grid_cols(3)
            .w_full()
            .gap(px(6.0))
    } else {
        div()
            .id("settings-theme-row")
            .test_support()
            .flex()
            .flex_wrap()
            .min_w_0()
            .max_w_full()
            .items_center()
            .justify_end()
            .gap(px(6.0))
    };
    row = row.role(Role::RadioGroup).aria_label(t(L::S_THEME));
    for item in theme::ALL {
        let id = item.id;
        let selected = id == s.selected_theme;
        let preview = theme::preview(id);
        let label = theme_label(id, lang);
        let focus = crate::ui::keyed_tab_focus(
            window,
            cx,
            ElementId::Name(format!("theme-pick-focus-{id}").into()),
        );
        row = row.child(
            div()
                .id(ElementId::Name(format!("theme-pick-{id}").into()))
                .test_support()
                .track_focus(&focus)
                .tab_index(0)
                .h(px(size::CONTROL_FIELD))
                .min_w_0()
                .px(px(space::S2))
                .flex()
                .items_center()
                .gap(px(6.0))
                // 网格里色卡撑满格子、内容居中；单栏里按内容取宽，不许被压缩。
                .when(grid, |this| this.w_full().justify_center())
                .when(!grid, |this| this.flex_shrink_0())
                .rounded(px(radius::CONTROL))
                .border_1()
                .border_color(if selected { ink.accent } else { ink.border })
                .bg(if selected {
                    ink.accent_soft
                } else {
                    ink.raised
                })
                .role(Role::RadioButton)
                .aria_label(label)
                .aria_selected(selected)
                // 焦点只换描边颜色，不改边框宽度（避免卡片位置跳动）。
                .focus_visible(|style| style.border_color(ink.accent))
                // 万一某种语言的译名仍宽过格子，省略号旁边要有全名的恢复路径。
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(label).build(window, cx)
                })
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
                        .flex_shrink_0()
                        .items_center()
                        .gap(px(2.0))
                        .child(swatch(preview.ground, &ink))
                        .child(swatch(preview.surface, &ink))
                        .child(swatch(preview.accent, &ink)),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .whitespace_nowrap()
                        .text_size(px(fs::META))
                        .text_color(if selected { ink.accent_fg } else { ink.fg })
                        .child(label),
                ),
        );
    }
    row.into_any_element()
}

/// 色点描边：取前景色加透明度，比 `ink.border` 对比强——
/// 浅色主题的白底药丸与深色主题的深底药丸上都看得见圆点。
fn swatch_stroke(fg: Hsla) -> Hsla {
    fg.alpha(0.24)
}

fn swatch(color: Hsla, ink: &Ink) -> Div {
    div()
        .size(px(9.0))
        .rounded(px(radius::PILL))
        .border_1()
        .border_color(swatch_stroke(ink.fg))
        .bg(color)
}

fn theme_label(id: &str, lang: oneasr_core::i18n::UiLang) -> &'static str {
    match id {
        theme::ID_CELADON => L::THEME_CELADON.get(lang),
        theme::ID_PAPER => L::THEME_PAPER.get(lang),
        theme::ID_MOONLIGHT => L::THEME_MOONLIGHT.get(lang),
        theme::ID_PINE_SOOT => L::THEME_PINE_SOOT.get(lang),
        theme::ID_DUSK_HILL => L::THEME_DUSK_HILL.get(lang),
        _ => L::THEME_CELADON.get(lang),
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

fn shortcuts_panel(
    app: &OneAsrApp,
    ink: &Ink,
    wide: bool,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let overrides = &app.settings().keybindings;
    let platform = ShortcutPlatform::current();
    let lang = app.ui_lang();
    let recording = app.keybinding_recording;
    let feedback_text = app
        .keybinding_feedback
        .as_ref()
        .map(|feedback| match feedback {
            KeybindingFeedback::Problem(problem) => {
                crate::i18n::sc_problem(*problem, lang).to_owned()
            }
            KeybindingFeedback::Conflict { with, chord } => {
                let with_label = keymap::command_by_id(with)
                    .map(|spec| spec.label.get(lang))
                    .unwrap_or(with);
                crate::i18n::sc_conflict(with_label, chord, lang)
            }
        });
    let feedback_label = feedback_text.clone().unwrap_or_default();
    let mut col = div().flex().flex_col().w_full().min_w_0();
    col = col.child(
        div()
            .flex()
            .items_center()
            .gap(px(space::S3))
            .pb(px(space::S2))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(fs::META))
                    .text_color(ink.muted)
                    .child(t(L::S_SHORTCUTS_HINT)),
            )
            .child(
                div().flex_shrink_0().child(
                    btn::secondary("sc-reset-all")
                        .small()
                        .label(t(L::S_SHORTCUTS_RESET_ALL))
                        .disabled(overrides.is_empty())
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.reset_all_keybindings(cx);
                        })),
                ),
            ),
    );
    col = col.child(
        div()
            .id("sc-feedback")
            .test_support()
            .h(px(20.0))
            .min_w_0()
            .flex()
            .items_center()
            .opacity(if feedback_text.is_some() { 1.0 } else { 0.0 })
            .child(
                div()
                    .id("sc-feedback-text")
                    .test_support()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(fs::META))
                    .text_color(ink.warn)
                    .aria_label(feedback_label.clone())
                    .child(feedback_label),
            ),
    );
    let render_group_col = |groups: &[ShortcutGroup], cx: &mut Context<OneAsrApp>| {
        let mut group_col = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(space::S2));
        for group in groups {
            let mut section_col = div().flex().flex_col().w_full().min_w_0();
            section_col = section_col.child(
                div()
                    .id(ElementId::Name(format!("sc-group-{group:?}").into()))
                    .test_support()
                    .pt(px(space::S2))
                    .pb(px(space::S1))
                    .border_b_1()
                    .border_color(ink.border)
                    .text_size(px(fs::META))
                    .font_weight(FontWeight(600.0))
                    .text_color(ink.fg)
                    .child(group.label().get(lang)),
            );
            let specs: Vec<&'static keymap::CommandSpec> = keymap::COMMANDS
                .iter()
                .filter(|spec| spec.group == *group && spec.editable)
                .collect();
            for (ix, spec) in specs.iter().enumerate() {
                let is_last = ix + 1 == specs.len();
                section_col = section_col.child(shortcut_setting_row(
                    spec, ink, overrides, platform, lang, recording, is_last, cx,
                ));
            }
            group_col = group_col.child(section_col);
        }
        group_col
    };
    if wide {
        let left_groups = [ShortcutGroup::Playback, ShortcutGroup::Global];
        let right_groups = [
            ShortcutGroup::Proofreading,
            ShortcutGroup::TimingAndSplit,
            ShortcutGroup::SelectionAndNav,
        ];
        col = col.child(
            div()
                .w_full()
                .flex()
                .items_start()
                .gap(px(space::S7))
                .child(render_group_col(&left_groups, cx))
                .child(render_group_col(&right_groups, cx)),
        );
    } else {
        col = col.child(render_group_col(&ShortcutGroup::ALL, cx));
    }
    col.into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn shortcut_setting_row(
    spec: &'static keymap::CommandSpec,
    ink: &Ink,
    overrides: &std::collections::BTreeMap<String, String>,
    platform: ShortcutPlatform,
    lang: UiLang,
    recording: Option<&'static str>,
    is_last: bool,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let customized = overrides.contains_key(spec.id);
    let is_recording = recording == Some(spec.id);
    let chord = keymap::shortcut_hint_for(spec.id, overrides, platform);
    let chord_label = if is_recording {
        t(L::S_SHORTCUTS_RECORDING).to_owned()
    } else {
        chord.clone()
    };
    let reset_label = t(L::S_SHORTCUTS_RESET_ONE);
    let record_tip = if is_recording {
        t(L::S_SHORTCUTS_RECORDING).to_owned()
    } else {
        chord
    };
    div()
        .flex()
        .items_center()
        .min_w_0()
        .gap(px(space::S2))
        .py(px(8.0))
        .when(!is_last, |el| el.border_b_1().border_color(ink.border))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(fs::BODY))
                        .text_color(ink.fg)
                        .child(spec.label.get(lang)),
                )
                .child(
                    div()
                        .id(ElementId::Name(format!("sc-custom-{}", spec.id).into()))
                        .test_support()
                        .flex_shrink_0()
                        .px(px(space::S1))
                        .rounded(px(radius::PILL))
                        .bg(ink.accent_soft)
                        .text_size(px(fs::META))
                        .text_color(ink.accent_fg)
                        .opacity(if customized { 1.0 } else { 0.0 })
                        .child(t(L::SC_SHEET_CUSTOMIZED_SHORT)),
                ),
        )
        .child(
            btn::secondary(ElementId::Name(format!("sc-record-{}", spec.id).into()))
                .small()
                .w(px(132.0))
                .label(chord_label)
                .when(is_recording, |b| {
                    b.border_color(ink.accent)
                        .text_color(ink.accent_fg)
                        .bg(ink.accent_soft)
                })
                .tooltip(record_tip)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.begin_keybinding_record(spec.id, window, cx);
                })),
        )
        .child(
            btn::icon(
                ElementId::Name(format!("sc-reset-{}", spec.id).into()),
                IconName::RotateCcw,
                reset_label,
            )
            .small()
            .w(px(24.0))
            .h(px(24.0))
            .disabled(!customized)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.reset_keybinding(spec.id, cx);
            })),
        )
        .into_any_element()
}

fn _settings_ty(_: &Settings) {}

#[cfg(test)]
mod tests {
    use super::{
        UI_LANG_ICONS, backend_choices, han_choices, section_top_rule, segment_choices,
        swatch_stroke, ui_lang_choices,
    };

    #[test]
    fn section_top_rule_skips_only_column_heads() {
        for wide in [false, true] {
            assert!(
                !section_top_rule(0, wide),
                "第 0 组是任何排布的列首，不挂线"
            );
        }
        assert!(section_top_rule(1, false), "单栏第 1 组要与第 0 组分开");
        assert!(section_top_rule(2, false), "单栏第 2 组要与第 1 组分开");
        assert!(section_top_rule(3, false), "单栏第 3 组要分开");
        assert!(section_top_rule(1, true), "宽屏左栏第 1 组要分开");
        assert!(
            !section_top_rule(2, true),
            "宽屏第 2 组是右栏列首，挂线会在栏顶多一条无主横线"
        );
        assert!(section_top_rule(3, true), "宽屏右栏第 3 组要分开");
    }
    use crate::ui::segmented::SegIcon;
    use gpui_kit::assets::IconName;
    use oneasr_core::i18n::UiLang;

    /// 一组取舍贴在那一组：每个选项都要有一句「选它会怎样」。
    ///
    /// 选项数与说明数必须一样多——少一句就有一格悬停是空的，
    /// 而那正是「这一格选它会怎样」唯一说得清的地方。
    #[test]
    fn every_choice_option_explains_itself() {
        for lang in [UiLang::Zh, UiLang::En] {
            let (lang_labels, lang_hints) = ui_lang_choices(lang);
            let (backend_labels, backend_hints) = backend_choices(lang);
            let (segment_labels, segment_hints) = segment_choices(lang);
            let (han_labels, han_hints) = han_choices(lang);
            let groups: [(&[&'static str], &[&'static str]); 4] = [
                (&lang_labels, &lang_hints),
                (&backend_labels, &backend_hints),
                (&segment_labels, &segment_hints),
                (&han_labels, &han_hints),
            ];
            for (labels, hints) in groups {
                assert_eq!(labels.len(), hints.len(), "选项与说明必须一一对应");
                for (label, hint) in labels.iter().zip(hints.iter()) {
                    assert!(!label.trim().is_empty(), "选项不能是空的");
                    assert!(!hint.trim().is_empty(), "「{label}」必须带一句说明");
                }
            }
        }
    }

    /// 界面语言这一组的三个选项前面各有一个图标：跟随系统是显示器，
    /// 中文 / English 是国旗。旗子必须真的取得到——取不到界面上就是空白。
    #[test]
    fn the_ui_language_options_lead_with_an_icon() {
        assert_eq!(UI_LANG_ICONS.len(), 3);
        assert_eq!(UI_LANG_ICONS[0], SegIcon::Icon(IconName::Monitor));
        assert_eq!(UI_LANG_ICONS[1], SegIcon::Flag("zh"));
        assert_eq!(UI_LANG_ICONS[2], SegIcon::Flag("en"));
        for icon in UI_LANG_ICONS {
            if let SegIcon::Flag(lang) = icon {
                assert!(
                    crate::ui::flags::flag_png(lang).is_some(),
                    "{lang} 没有旗子"
                );
            }
        }
    }

    #[test]
    fn theme_swatch_stroke_uses_a_visible_foreground_alpha() {
        for l in [0.15_f32, 0.95] {
            let fg = gpui_kit::hsla(0.0, 0.0, l, 1.0);
            let stroke = swatch_stroke(fg);
            assert!(
                (stroke.a - 0.24).abs() < 1e-6,
                "色点描边必须用高对比的前景色透明度，不能被 ink.border 般的淡色淹死：{stroke:?}"
            );
            assert_ne!(stroke, fg, "描边仍应是半透明而不是实心盖住色点");
        }
    }
}

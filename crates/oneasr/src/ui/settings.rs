//! 设置屏：两栏布局（标签列 + 面板），五个分区。
//!
//! 规则来自 `docs/design/screens.md` §7：**一屏一保存**——否则用户不知道改到哪一步算生效。
//! 保存 / 放弃在顶条右侧，落在磁盘上由 `Settings::save()`（core）负责 normalize。

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants, Toggle, ToggleVariants};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable, Sizable};
use gpui_kit::*;
use oneasr_core::settings::Settings;

use crate::app::{DirTarget, DownloadTarget, OneAsrApp};
use crate::design::tokens::{fs, radius, space};
use crate::design::{Ink, ink};

/// 顶条右侧：保存 / 放弃 / 改动标记。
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
                    .child("未保存"),
            )
            .child(
                Button::new("settings-discard")
                    .ghost()
                    .label("放弃")
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.settings_discard(cx))),
            );
    }

    row.child(
        Button::new("settings-save")
            .primary()
            .icon(IconName::Save)
            .label(if dirty { "保存" } else { "已保存" })
            .disabled(!dirty)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.settings_save(cx))),
    )
    .into_any_element()
}

const TABS: [&str; 5] = ["通用", "输出", "模型", "推理", "系统"];

pub fn render(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let s = &app.settings;
    let (asr_status, aligner_status) = app.engine_status();

    // 顶部分页：一屏只放一个分区，不再靠滚动找设置项。
    //
    // 用原版 Toggle 的 segmented 形态而不是 TabBar：TabBar 的 tab 在 UIA 里
    // 只是一个 text 节点，按键与读屏都点不到；Toggle 是带名字的 button，
    // 读屏与 computer-use 都能按名字按下去，视觉上同样是库的分段控件。
    let mut tabs = div().flex().items_center().gap(px(2.0));
    for (ix, label) in TABS.iter().enumerate() {
        tabs = tabs.child(
            Toggle::new(ElementId::Name(format!("settings-tab-{ix}").into()))
                .outline()
                .checked(ix == app.settings_tab)
                .label(*label)
                .tooltip(*label)
                .on_click(cx.listener(move |this, _: &bool, _, cx| {
                    this.set_settings_tab(ix, cx);
                })),
        );
    }

    // ── 通用 ──────────────────────────────────────────────
    let general = section(
        &ink,
        "通用",
        "界面语言、默认识别语言、提示音、关窗行为",
        div()
            .flex()
            .flex_col()
            .gap(px(space::S4))
            .child(field(
                &ink,
                "界面语言",
                "切换后立即生效（保存即落盘）",
                seg3(
                    "ui-lang",
                    ["跟随系统", "中文", "English"],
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
                "默认识别语言",
                "新加入的任务默认用它，行上还能单独改",
                div().flex().items_center().child(
                    Button::new("settings-language")
                        .secondary()
                        .icon(IconName::Languages)
                        .label(lang_label(&s.language))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            let langs = oneasr_core::lang::SOURCE_LANGUAGES;
                            let current = langs
                                .iter()
                                .position(|l| l.id == this.settings.language)
                                .unwrap_or(0);
                            let next = langs[(current + 1) % langs.len()].id;
                            this.update_settings(cx, |s| s.language = next.to_owned());
                        })),
                ),
            ))
            .child(switch_row(
                "提示音",
                "点击音与完成提示音",
                s.sound,
                cx,
                |this, on, cx| this.update_settings(cx, |s| s.sound = on),
            ))
            .child(switch_row(
                "关窗到托盘",
                "关闭窗口时隐藏到托盘，任务继续跑",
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
        "输出",
        "字幕格式、保存位置、排版规则",
        div()
            .flex()
            .flex_col()
            .gap(px(space::S4))
            .child(switch_row(
                "保存到源文件旁边",
                "关掉则写入下面这个输出目录",
                s.save_next_to_source,
                cx,
                |this, on, cx| this.update_settings(cx, |s| s.save_next_to_source = on),
            ))
            .child(path_row(
                "输出目录",
                &s.output_dir.display().to_string(),
                DirTarget::Output,
                cx,
            ))
            .child(field(
                &ink,
                "输出格式",
                "至少保留一个",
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
                "字幕美化",
                "标点、全半角、中英文之间加空格（不重新断行）",
                s.subtitle_beautify,
                cx,
                |this, on, cx| this.update_settings(cx, |s| s.subtitle_beautify = on),
            ))
            .child(field(
                &ink,
                "中文字形",
                "仅中文/粤语源生效",
                seg2(
                    "text-script",
                    ["简体", "繁体"],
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
                "字幕长度",
                "断句时的目标行长",
                seg3(
                    "preset",
                    ["短", "标准", "宽松"],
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
        "模型",
        "转写、对齐、人声分离、热词粗转各自的权重目录",
        div()
            .flex()
            .flex_col()
            .gap(px(space::S4))
            .child(field(
                &ink,
                "转写模型",
                "尺寸决定速度与精度；每个尺寸各记一个目录",
                div().flex().items_center().gap(px(space::S2)).child(
                    Button::new("settings-asr-model")
                        .secondary()
                        .icon(IconName::Cpu)
                        .label(s.asr_model.replace("-hf", ""))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.cycle_asr_model(cx);
                        })),
                ),
            ))
            .child(path_row(
                "转写模型目录",
                &s.asr_model_dir.display().to_string(),
                DirTarget::Asr,
                cx,
            ))
            .child(download_row(app, DownloadTarget::Asr, &asr_status, cx))
            .child(field(
                &ink,
                "对齐模型",
                "只出 TXT 时不需要对齐",
                div().flex().items_center().child(
                    Button::new("settings-aligner")
                        .secondary()
                        .icon(IconName::TextAlignStart)
                        .label(s.aligner_model.replace("-hf", ""))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.cycle_aligner(cx);
                        })),
                ),
            ))
            .child(path_row(
                "对齐模型目录",
                &s.aligner_model_dir.display().to_string(),
                DirTarget::Aligner,
                cx,
            ))
            .child(download_row(
                app,
                DownloadTarget::Aligner,
                &aligner_status,
                cx,
            ))
            .child(path_row(
                "人声分离权重",
                &s.resolved_demucs_model_dir().display().to_string(),
                DirTarget::Demucs,
                cx,
            ))
            .child(path_row(
                "热词模型目录",
                &s.sensevoice_model_dir.display().to_string(),
                DirTarget::SenseVoice,
                cx,
            )),
    );

    // ── 推理 ──────────────────────────────────────────────
    let infer = section(
        &ink,
        "推理",
        "后端与分块参数",
        div()
            .flex()
            .flex_col()
            .gap(px(space::S4))
            .child(field(
                &ink,
                "推理后端",
                "自动 = 有显卡用显卡，否则回落到 CPU",
                seg3(
                    "backend",
                    ["自动", "GPU", "CPU"],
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
                "单块最大 token",
                "长音频按这个上限切块",
                s.max_new_tokens,
                cx,
                |this, delta, cx| {
                    this.update_settings(cx, |s| {
                        s.max_new_tokens = s.max_new_tokens.saturating_add_signed(delta as isize)
                    })
                },
            ))
            .child(stepper_row(
                "分块目标时长（秒）",
                "VAD 之后每块的目标长度",
                s.chunk_target_seconds as usize,
                cx,
                |this, delta, cx| {
                    this.update_settings(cx, |s| {
                        s.chunk_target_seconds =
                            (s.chunk_target_seconds as isize + delta as isize).max(0) as u32
                    })
                },
            )),
    );

    // ── 系统 ──────────────────────────────────────────────
    let config_path = oneasr_core::paths::settings_path();
    let system = section(
        &ink,
        "系统",
        "配置文件位置与恢复默认",
        div()
            .flex()
            .flex_col()
            .gap(px(space::S4))
            .child(field(
                &ink,
                "配置文件",
                "保存后写入这里",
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
                            .tooltip("复制路径")
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.copy_config_path(cx);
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
                                    .text_size(px(fs::CELL))
                                    .text_color(ink.fg)
                                    .child("恢复默认"),
                            )
                            .child(
                                div()
                                    .text_size(px(fs::META))
                                    .text_color(ink.faint)
                                    .child("只改界面里的值，保存后才落盘"),
                            ),
                    )
                    .child(
                        Button::new("settings-reset")
                            .ghost()
                            .label("恢复默认")
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.settings_reset_default(cx);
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

    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(space::S4))
        .child(tabs)
        .child(
            div()
                .id("settings-panel")
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scroll()
                .child(active),
        )
        .into_any_element()
}

// ── 区块积木 ────────────────────────────────────────────────────

/// 一个分区：左标签列 220px + 右面板（`raised` 填充，无边框无阴影）。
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
            div()
                .w_full()
                .p(px(space::S5))
                .rounded(px(radius::CARD))
                .bg(ink.raised)
                .child(panel),
        )
}

/// 一行字段：标签在上，控件在 8px 之下。
fn field(ink: &Ink, label: &'static str, hint: &'static str, control: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(space::S2))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .child(
                    div()
                        .text_size(px(fs::META))
                        .font_weight(FontWeight(500.0))
                        .text_color(ink.fg)
                        .child(label),
                )
                .child(
                    div()
                        .text_size(px(fs::PILL))
                        .text_color(ink.faint)
                        .child(hint),
                ),
        )
        .child(control)
}

fn switch_row(
    label: &'static str,
    hint: &'static str,
    checked: bool,
    cx: &mut Context<OneAsrApp>,
    on_change: impl Fn(&mut OneAsrApp, bool, &mut Context<OneAsrApp>) + 'static,
) -> Div {
    let ink = ink(cx);
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(space::S4))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(fs::CELL))
                        .text_color(ink.fg)
                        .child(label),
                )
                .child(
                    div()
                        .text_size(px(fs::PILL))
                        .text_color(ink.faint)
                        .child(hint),
                ),
        )
        .child(
            Switch::new(ElementId::Name(format!("sw-{label}").into()))
                .checked(checked)
                .accessibility_label(label)
                .on_click(cx.listener(move |this, on: &bool, _, cx| on_change(this, *on, cx))),
        )
}

/// 目录一行：路径 + 「选择」。
fn path_row(
    label: &'static str,
    path: &str,
    target: DirTarget,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let ink = ink(cx);
    div()
        .flex()
        .flex_col()
        .gap(px(space::S2))
        .child(
            div()
                .text_size(px(fs::META))
                .font_weight(FontWeight(500.0))
                .text_color(ink.fg)
                .child(label),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .px(px(space::S3))
                        .py(px(space::S2))
                        .rounded(px(radius::CONTROL))
                        .bg(ink.surface)
                        .border_1()
                        .border_color(ink.border)
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .child(path.to_owned()),
                )
                .child(
                    Button::new(ElementId::Name(format!("pick-{label}").into()))
                        .secondary()
                        .small()
                        .icon(IconName::FolderOpen)
                        .label("选择")
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.pick_dir(target, cx);
                        })),
                ),
        )
}

/// 三选一的分段控件（原版 Toggle 的 segmented 形态）。
fn seg3(
    id: &'static str,
    labels: [&'static str; 3],
    selected: usize,
    cx: &mut Context<OneAsrApp>,
    on_pick: impl Fn(&mut OneAsrApp, usize, &mut Context<OneAsrApp>) + Clone + 'static,
) -> Stateful<Div> {
    let mut row = div()
        .id(ElementId::Name(format!("seg-{id}").into()))
        .flex()
        .items_center()
        .gap(px(2.0));
    for (ix, label) in labels.into_iter().enumerate() {
        let on_pick = on_pick.clone();
        row = row.child(
            Toggle::new(ElementId::Name(format!("{id}-{ix}").into()))
                .outline()
                .checked(ix == selected)
                .label(label)
                .tooltip(label)
                .on_click(cx.listener(move |this, _: &bool, _, cx| on_pick(this, ix, cx))),
        );
    }
    row
}

/// 两选一的分段控件（同一套形态，少一格）。
fn seg2(
    id: &'static str,
    labels: [&'static str; 2],
    selected: usize,
    cx: &mut Context<OneAsrApp>,
    on_pick: impl Fn(&mut OneAsrApp, usize, &mut Context<OneAsrApp>) + Clone + 'static,
) -> Stateful<Div> {
    let mut row = div()
        .id(ElementId::Name(format!("seg-{id}").into()))
        .flex()
        .items_center()
        .gap(px(2.0));
    for (ix, label) in labels.into_iter().enumerate() {
        let on_pick = on_pick.clone();
        row = row.child(
            Toggle::new(ElementId::Name(format!("{id}-{ix}").into()))
                .outline()
                .checked(ix == selected)
                .label(label)
                .on_click(cx.listener(move |this, _: &bool, _, cx| on_pick(this, ix, cx))),
        );
    }
    row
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

    Toggle::new(ElementId::Name(format!("fmt-{id}").into()))
        .outline()
        .checked(checked)
        .disabled(only_one)
        .label(label)
        .tooltip(if only_one {
            "至少保留一种输出格式"
        } else {
            label
        })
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
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(space::S4))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(fs::CELL))
                        .text_color(ink.fg)
                        .child(label),
                )
                .child(
                    div()
                        .text_size(px(fs::PILL))
                        .text_color(ink.faint)
                        .child(hint),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .child(
                    Button::new(ElementId::Name(format!("dec-{label}").into()))
                        .ghost()
                        .small()
                        .icon(IconName::Minus)
                        .on_click(
                            cx.listener(move |this, _: &ClickEvent, _, cx| minus(this, -1, cx)),
                        ),
                )
                .child(
                    div()
                        .w(px(56.0))
                        .flex()
                        .justify_center()
                        .text_size(px(fs::CELL))
                        .text_color(ink.fg)
                        .child(value.to_string()),
                )
                .child(
                    Button::new(ElementId::Name(format!("inc-{label}").into()))
                        .ghost()
                        .small()
                        .icon(IconName::Plus)
                        .on_click(
                            cx.listener(move |this, _: &ClickEvent, _, cx| on_step(this, 1, cx)),
                        ),
                ),
        )
}

fn lang_label(id: &str) -> &'static str {
    oneasr_core::lang::source_language_by_id(id)
        .map(|l| l.label)
        .unwrap_or("中文普通话")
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
    let busy = app
        .downloading
        .as_ref()
        .is_some_and(|(label, _)| label == &status.label);

    let mut row = div().flex().items_center().gap(px(space::S2)).child(
        div()
            .text_size(px(fs::META))
            .text_color(color_of(status, busy, &ink))
            .child(if busy {
                app.downloading
                    .as_ref()
                    .map(|(_, pct)| format!("下载中 · {pct}%"))
                    .unwrap_or_default()
            } else if status.ready {
                "已就绪".to_owned()
            } else if status.skipped.is_some() {
                "当前输出格式不需要它".to_owned()
            } else {
                "权重不在位".to_owned()
            }),
    );

    if busy {
        row = row.child(
            Button::new(ElementId::Name(
                format!("dl-cancel-{}", status.label).into(),
            ))
            .ghost()
            .small()
            .icon(IconName::X)
            .label("取消下载")
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.cancel_download(cx))),
        );
    } else if !status.ready && status.skipped.is_none() {
        row = row.child(
            Button::new(ElementId::Name(format!("dl-{}", status.label).into()))
                .secondary()
                .small()
                .icon(IconName::Download)
                .label("下载权重")
                .tooltip("下载到这个模型自己的目录")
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

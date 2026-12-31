//! 交互式键盘透视图快捷键工作台：
//! - 固定尺寸弹窗，切换分类/筛选/搜索时外框与底栏零跳动；
//! - 顶部迷你实体键盘实时映射当前草稿绑定：已绑定高亮、悬停命令同步点亮整组组合键、
//!   点键反查功能（录制态可直接点空闲键一步绑定）；
//! - 独立草稿编辑，底栏点「保存」才单独落盘并热重载。

use std::collections::{BTreeMap, HashMap};

use gpui_kit::assets::IconName;
use gpui_kit::base::{Scrollbar, ScrollbarMode};
use gpui_kit::component::input::Input;
use gpui_kit::component::{ActiveTheme as _, Disableable, Icon, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use oneasr_core::i18n::UiLang;

use crate::app::{KeybindingFeedback, OneAsrApp};
use crate::design::motion;
use crate::design::tokens::{fs, radius, size, space};
use crate::design::{Ink, ink};
use crate::i18n::{L, ShortcutPlatform, t};
use crate::keymap::{self, CommandSpec, KeyChord, ShortcutGroup};
use crate::ui::btn;
use oneasr_core::i18n::Str;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ShortcutSheetTab {
    #[default]
    All,
    Group(ShortcutGroup),
    Mouse,
}

#[derive(Clone, Copy)]
struct MouseGestureSpec {
    id: &'static str,
    label: Str,
    gesture: Str,
    uses_primary: bool,
    uses_alt: bool,
}

const MOUSE_GESTURES: &[MouseGestureSpec] = &[
    MouseGestureSpec {
        id: "zoom-timeline",
        label: L::SC_MOUSE_ZOOM_TIMELINE,
        gesture: L::SC_MOUSE_ZOOM_GESTURE,
        uses_primary: true,
        uses_alt: false,
    },
    MouseGestureSpec {
        id: "pan-timeline",
        label: L::SC_MOUSE_PAN_TIMELINE,
        gesture: L::SC_MOUSE_PAN_GESTURE,
        uses_primary: false,
        uses_alt: false,
    },
    MouseGestureSpec {
        id: "snap-bypass",
        label: L::SC_MOUSE_SNAP_BYPASS,
        gesture: L::SC_MOUSE_SNAP_GESTURE,
        uses_primary: false,
        uses_alt: true,
    },
    MouseGestureSpec {
        id: "wave-height",
        label: L::SC_MOUSE_WAVE_HEIGHT,
        gesture: L::SC_MOUSE_WAVE_GESTURE,
        uses_primary: false,
        uses_alt: false,
    },
    MouseGestureSpec {
        id: "playback-speed",
        label: L::SC_MOUSE_SPEED,
        gesture: L::SC_MOUSE_SPEED_GESTURE,
        uses_primary: false,
        uses_alt: false,
    },
    MouseGestureSpec {
        id: "playback-volume",
        label: L::SC_MOUSE_VOLUME,
        gesture: L::SC_MOUSE_VOLUME_GESTURE,
        uses_primary: false,
        uses_alt: false,
    },
    MouseGestureSpec {
        id: "cue-pointer",
        label: L::SC_MOUSE_CUE_EDIT,
        gesture: L::SC_MOUSE_CUE_GESTURE,
        uses_primary: false,
        uses_alt: false,
    },
];

fn mouse_gesture_uses_key(
    spec: &MouseGestureSpec,
    token: &str,
    platform: ShortcutPlatform,
) -> bool {
    match token {
        "ctrl" => matches!(platform, ShortcutPlatform::Other) && spec.uses_primary,
        "cmd" => matches!(platform, ShortcutPlatform::Mac) && spec.uses_primary,
        "alt" => spec.uses_alt,
        _ => false,
    }
}

fn mouse_gesture_matches_search(
    spec: &MouseGestureSpec,
    query: &str,
    platform: ShortcutPlatform,
    lang: UiLang,
) -> bool {
    let q = crate::i18n::shortcut_query(query);
    if q.is_empty() {
        return true;
    }
    let gesture_zh = crate::i18n::shortcut_for(platform, spec.gesture.zh);
    let gesture_en = crate::i18n::shortcut_for(platform, spec.gesture.en);
    spec.label.get(lang).to_ascii_lowercase().contains(&q)
        || spec.label.zh.to_ascii_lowercase().contains(&q)
        || spec.label.en.to_ascii_lowercase().contains(&q)
        || L::SC_GROUP_MOUSE
            .get(lang)
            .to_ascii_lowercase()
            .contains(&q)
        || gesture_zh.to_ascii_lowercase().contains(&q)
        || gesture_en.to_ascii_lowercase().contains(&q)
}

/// 键盘网格单键单位（100 = 1u）：主区每行严格相加 1500，侧区每行严格相加 300。
const MAIN_UNITS: u32 = 1500;
const SIDE_UNITS: u32 = 300;
const CLUSTER_GAP: f32 = 12.0;
const KEY_H: f32 = 26.0;
const KEY_PAD_X: f32 = 2.0;
const KEY_ROW_GAP: f32 = 4.0;

#[derive(Clone, Copy)]
struct KbKey {
    /// 空白占位（例如方向键上方空位）为 `None`。
    token: Option<&'static str>,
    label: &'static str,
    width_u: u32,
}

const fn k(token: &'static str, label: &'static str, width_u: u32) -> KbKey {
    KbKey {
        token: Some(token),
        label,
        width_u,
    }
}

const fn gap(width_u: u32) -> KbKey {
    KbKey {
        token: None,
        label: "",
        width_u,
    }
}

const ROW_0_MAIN: &[KbKey] = &[
    k("escape", "Esc", 120),
    k("f1", "F1", 100),
    k("f2", "F2", 100),
    k("f3", "F3", 100),
    k("f4", "F4", 100),
    k("f5", "F5", 100),
    k("f6", "F6", 100),
    k("f7", "F7", 100),
    k("f8", "F8", 100),
    k("f9", "F9", 100),
    k("f10", "F10", 100),
    k("f11", "F11", 100),
    k("f12", "F12", 100),
    k("delete", "Del", 180),
];
const ROW_0_SIDE: &[KbKey] = &[k("home", "Home", 150), k("end", "End", 150)];

const ROW_1_MAIN: &[KbKey] = &[
    k("`", "`", 100),
    k("1", "1", 100),
    k("2", "2", 100),
    k("3", "3", 100),
    k("4", "4", 100),
    k("5", "5", 100),
    k("6", "6", 100),
    k("7", "7", 100),
    k("8", "8", 100),
    k("9", "9", 100),
    k("0", "0", 100),
    k("-", "-", 100),
    k("=", "=", 100),
    k("backspace", "Back", 200),
];
const ROW_1_SIDE: &[KbKey] = &[gap(300)];

const ROW_2_MAIN: &[KbKey] = &[
    k("tab", "Tab", 150),
    k("q", "Q", 100),
    k("w", "W", 100),
    k("e", "E", 100),
    k("r", "R", 100),
    k("t", "T", 100),
    k("y", "Y", 100),
    k("u", "U", 100),
    k("i", "I", 100),
    k("o", "O", 100),
    k("p", "P", 100),
    k("[", "[", 100),
    k("]", "]", 100),
    k("\\", "\\", 150),
];
const ROW_2_SIDE: &[KbKey] = &[gap(300)];

const ROW_3_MAIN: &[KbKey] = &[
    KbKey {
        token: None,
        label: "Caps",
        width_u: 175,
    },
    k("a", "A", 100),
    k("s", "S", 100),
    k("d", "D", 100),
    k("f", "F", 100),
    k("g", "G", 100),
    k("h", "H", 100),
    k("j", "J", 100),
    k("k", "K", 100),
    k("l", "L", 100),
    k(";", ";", 100),
    k("'", "'", 100),
    k("enter", "Enter", 225),
];
const ROW_3_SIDE: &[KbKey] = &[gap(300)];

const ROW_4_MAIN: &[KbKey] = &[
    k("shift", "Shift", 225),
    k("z", "Z", 100),
    k("x", "X", 100),
    k("c", "C", 100),
    k("v", "V", 100),
    k("b", "B", 100),
    k("n", "N", 100),
    k("m", "M", 100),
    k(",", ",", 100),
    k(".", ".", 100),
    k("/", "/", 100),
    k("shift", "Shift", 275),
];
const ROW_4_SIDE: &[KbKey] = &[gap(100), k("up", "↑", 100), gap(100)];

const ROW_5_MAIN_OTHER: &[KbKey] = &[
    k("ctrl", "Ctrl", 150),
    k("alt", "Alt", 150),
    k("space", "Space", 900),
    k("alt", "Alt", 150),
    k("ctrl", "Ctrl", 150),
];
const ROW_5_MAIN_MAC: &[KbKey] = &[
    k("ctrl", "Ctrl", 125),
    k("alt", "Opt", 125),
    k("cmd", "Cmd", 125),
    k("space", "Space", 750),
    k("cmd", "Cmd", 125),
    k("alt", "Opt", 125),
    k("ctrl", "Ctrl", 125),
];
const ROW_5_SIDE: &[KbKey] = &[
    k("left", "←", 100),
    k("down", "↓", 100),
    k("right", "→", 100),
];

fn keyboard_rows(platform: ShortcutPlatform) -> [(&'static [KbKey], &'static [KbKey]); 6] {
    let bottom = match platform {
        ShortcutPlatform::Mac => ROW_5_MAIN_MAC,
        ShortcutPlatform::Other => ROW_5_MAIN_OTHER,
    };
    [
        (ROW_0_MAIN, ROW_0_SIDE),
        (ROW_1_MAIN, ROW_1_SIDE),
        (ROW_2_MAIN, ROW_2_SIDE),
        (ROW_3_MAIN, ROW_3_SIDE),
        (ROW_4_MAIN, ROW_4_SIDE),
        (bottom, ROW_5_SIDE),
    ]
}

fn chord_uses_key(chord: &KeyChord, token: &str, platform: ShortcutPlatform) -> bool {
    match token {
        "ctrl" => match platform {
            ShortcutPlatform::Mac => chord.ctrl,
            ShortcutPlatform::Other => chord.ctrl || chord.cmd,
        },
        "cmd" => chord.cmd,
        "alt" => chord.alt,
        "shift" => chord.shift,
        other => chord.key.eq_ignore_ascii_case(other),
    }
}

fn spec_uses_key(
    spec: &CommandSpec,
    token: &str,
    overrides: &BTreeMap<String, String>,
    platform: ShortcutPlatform,
) -> bool {
    let chord = keymap::effective_chord(spec, overrides, platform);
    if chord_uses_key(&chord, token, platform) {
        return true;
    }
    spec.aliases
        .iter()
        .any(|alias| KeyChord::parse(alias).is_some_and(|c| chord_uses_key(&c, token, platform)))
}

fn matches_search(
    spec: &CommandSpec,
    query: &str,
    overrides: &BTreeMap<String, String>,
    platform: ShortcutPlatform,
    lang: UiLang,
) -> bool {
    let q = crate::i18n::shortcut_query(query);
    if q.is_empty() {
        return true;
    }
    if spec.label.get(lang).to_ascii_lowercase().contains(&q)
        || spec.label.zh.to_ascii_lowercase().contains(&q)
        || spec.label.en.to_ascii_lowercase().contains(&q)
        || spec
            .group
            .label()
            .get(lang)
            .to_ascii_lowercase()
            .contains(&q)
    {
        return true;
    }
    let chord = keymap::effective_chord(spec, overrides, platform);
    if chord.format_for(platform).to_ascii_lowercase().contains(&q) {
        return true;
    }
    alias_hint(spec.aliases, platform)
        .to_ascii_lowercase()
        .contains(&q)
}

fn key_display_label(token: &str, platform: ShortcutPlatform) -> String {
    match token {
        "ctrl" => "Ctrl".to_owned(),
        "cmd" => "Cmd".to_owned(),
        "alt" => match platform {
            ShortcutPlatform::Mac => "Opt".to_owned(),
            ShortcutPlatform::Other => "Alt".to_owned(),
        },
        "shift" => "Shift".to_owned(),
        "escape" => "Esc".to_owned(),
        "backspace" => "Backspace".to_owned(),
        "delete" => "Delete".to_owned(),
        "space" => "Space".to_owned(),
        "enter" => "Enter".to_owned(),
        "tab" => "Tab".to_owned(),
        "home" => "Home".to_owned(),
        "end" => "End".to_owned(),
        "up" => "↑".to_owned(),
        "down" => "↓".to_owned(),
        "left" => "←".to_owned(),
        "right" => "→".to_owned(),
        other => other.to_ascii_uppercase(),
    }
}

pub(crate) fn layer(
    app: &OneAsrApp,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let open = app.shortcut_sheet_open;
    let sample = motion::presence_sample(
        "shortcut-sheet-presence",
        open,
        cx.theme().motion_tokens().duration_normal,
        window,
        cx,
    );
    let offset = motion::overlay_slide_offset(
        "shortcut-sheet-presence",
        open,
        sample.should_render(),
        -cx.theme()
            .motion_tokens()
            .distance_medium
            .to_pixels(window.rem_size()),
        window,
        cx,
    );
    if !sample.should_render() {
        return div().into_any_element();
    }
    let exiting = !open;
    let ink = ink(cx);
    let lang = app.ui_lang();
    let bindings = app.shortcut_sheet_bindings();
    let active_tab = app.shortcut_sheet_tab;
    let key_filter = app.shortcut_sheet_key_filter.as_deref();
    let search_query = app.shortcut_sheet_search_query.as_str();
    let hovered_id = app.shortcut_sheet_hover;
    let recording = app.keybinding_recording;
    let dirty_count = app.shortcut_sheet_dirty_count();
    let dirty = app.shortcut_sheet_dirty();
    let platform = ShortcutPlatform::current();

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

    let viewport = window.viewport_size();
    let card_w = (f32::from(viewport.width) - 80.0).clamp(640.0, 920.0);
    let card_h = (f32::from(viewport.height) - 80.0).clamp(520.0, 680.0);
    let tray_inner_w = (card_w - space::S6 * 2.0 - space::S3 * 2.0).max(480.0);

    // 建立「键位 -> 绑定命令列表」索引，供透视图着色、悬停联动与 tooltip 共享。
    let mut key_map: HashMap<String, Vec<(&'static CommandSpec, String)>> = HashMap::new();
    for spec in keymap::COMMANDS {
        let chord = keymap::effective_chord(spec, bindings, platform);
        let hint = chord.format_for(platform);
        key_map
            .entry(chord.key.to_ascii_lowercase())
            .or_default()
            .push((spec, hint.clone()));
        for alias in spec.aliases {
            if let Some(alias_chord) = KeyChord::parse(alias) {
                let alias_hint = alias_chord.format_for(platform);
                key_map
                    .entry(alias_chord.key.to_ascii_lowercase())
                    .or_default()
                    .push((spec, alias_hint));
            }
        }
    }
    let bound_key_count = key_map.len();

    // 悬停或录制中的命令点亮其完整组合键（含修饰键）。
    let active_chord = recording
        .or(hovered_id)
        .and_then(keymap::command_by_id)
        .map(|spec| keymap::effective_chord(spec, bindings, platform));

    let header = render_header(app, &ink, exiting, window, cx);
    let keyboard = visual_keyboard(
        tray_inner_w,
        platform,
        lang,
        &ink,
        &key_map,
        bound_key_count,
        active_chord.as_ref(),
        key_filter,
        recording.is_some(),
        exiting,
        window,
        cx,
    );
    let tabs = group_tabs(
        active_tab, key_filter, platform, &ink, lang, exiting, window, cx,
    );

    let filtered_specs: Vec<&'static CommandSpec> = keymap::COMMANDS
        .iter()
        .filter(|spec| match active_tab {
            ShortcutSheetTab::All => true,
            ShortcutSheetTab::Group(g) => spec.group == g,
            ShortcutSheetTab::Mouse => false,
        })
        .filter(|spec| {
            key_filter.is_none_or(|token| spec_uses_key(spec, token, bindings, platform))
        })
        .filter(|spec| matches_search(spec, search_query, bindings, platform, lang))
        .collect();
    let filtered_mouse: Vec<&'static MouseGestureSpec> = MOUSE_GESTURES
        .iter()
        .filter(|_| matches!(active_tab, ShortcutSheetTab::All | ShortcutSheetTab::Mouse))
        .filter(|spec| key_filter.is_none_or(|token| mouse_gesture_uses_key(spec, token, platform)))
        .filter(|spec| mouse_gesture_matches_search(spec, search_query, platform, lang))
        .collect();
    let visible_count = filtered_specs.len() + filtered_mouse.len();

    let list_body = if filtered_specs.is_empty() && filtered_mouse.is_empty() {
        let empty_text = if let Some(token) = key_filter {
            crate::i18n::sc_kb_empty_key(&key_display_label(token, platform), lang)
        } else {
            t(L::SC_KB_EMPTY_SEARCH).to_owned()
        };
        div()
            .id("shortcut-sheet-empty")
            .test_support()
            .h_full()
            .w_full()
            .rounded(px(radius::CARD))
            .border_1()
            .border_color(ink.border)
            .bg(ink.bg.alpha(0.35))
            .flex()
            .items_center()
            .justify_center()
            .px(px(space::S6))
            .text_size(px(fs::META))
            .text_color(ink.muted)
            .child(empty_text)
            .into_any_element()
    } else {
        let groups_to_show: Vec<ShortcutGroup> = match active_tab {
            ShortcutSheetTab::Group(group) => vec![group],
            ShortcutSheetTab::All => ShortcutGroup::ALL.to_vec(),
            ShortcutSheetTab::Mouse => Vec::new(),
        };
        let mut stack = div().flex().flex_col().gap(px(space::S3)).min_w_0();
        for group in groups_to_show {
            let specs: Vec<&'static CommandSpec> = filtered_specs
                .iter()
                .copied()
                .filter(|spec| spec.group == group)
                .collect();
            if specs.is_empty() {
                continue;
            }
            stack = stack.child(group_card(
                group, &specs, &ink, bindings, platform, lang, recording, hovered_id, exiting, cx,
            ));
        }
        if !filtered_mouse.is_empty() {
            stack = stack.child(mouse_group_card(&filtered_mouse, &ink, platform, lang));
        }
        stack.into_any_element()
    };

    let feedback = div()
        .id("sc-feedback")
        .test_support()
        .px(px(space::S6))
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
        );

    let status_text = if recording.is_some() {
        t(L::SC_KB_RECORD_TIP).to_owned()
    } else {
        crate::i18n::sc_sheet_status(dirty_count, visible_count, lang)
    };
    let footer = div()
        .px(px(space::S6))
        .py(px(space::S3))
        .border_t_1()
        .border_color(ink.border)
        .bg(ink.bg.alpha(0.35))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(space::S3))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S3))
                .min_w_0()
                .child(
                    btn::secondary("sc-reset-all")
                        .small()
                        .label(t(L::S_SHORTCUTS_RESET_ALL))
                        .disabled(bindings.is_empty())
                        .when(!exiting && !bindings.is_empty(), |el| {
                            el.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.reset_all_keybindings(cx);
                            }))
                        }),
                )
                .child(
                    div()
                        .id("shortcut-sheet-status")
                        .test_support()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(fs::META))
                        .text_color(if recording.is_some() {
                            ink.accent_fg
                        } else if dirty {
                            ink.warn
                        } else {
                            ink.faint
                        })
                        .child(status_text),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .flex_shrink_0()
                .gap(px(space::S2))
                .child(
                    btn::secondary("shortcut-sheet-cancel")
                        .label(t(L::SC_SHEET_CANCEL))
                        .when(!exiting, |el| {
                            el.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.close_shortcut_sheet(cx);
                            }))
                        }),
                )
                .child(
                    btn::primary("shortcut-sheet-save")
                        .icon(IconName::Save)
                        .label(t(L::SC_SHEET_SAVE))
                        .tooltip(if dirty {
                            crate::i18n::shortcut(t(L::SAVE_SHORTCUT))
                        } else {
                            t(L::S_NO_CHANGES).to_owned()
                        })
                        .disabled(!dirty)
                        .when(!exiting && dirty, |el| {
                            el.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.save_shortcut_sheet(cx);
                            }))
                        }),
                ),
        );

    let card = div()
        .id("shortcut-sheet")
        .test_support()
        .aria_label(t(L::SC_SHEET_TITLE))
        .w(px(card_w))
        .h(px(card_h))
        .max_w_full()
        .max_h_full()
        .bg(ink.surface)
        .border_1()
        .border_color(ink.border)
        .rounded(px(radius::PANEL))
        .shadow_lg()
        .overflow_hidden()
        .flex()
        .flex_col()
        .opacity(sample.progress.clamp(0.0, 1.0))
        .relative()
        .top(offset)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(header)
        .child(keyboard)
        .child(tabs)
        .child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(
                    div()
                        .id("shortcut-sheet-scroll")
                        .test_support()
                        .h_full()
                        .pl(px(space::S6))
                        .pr(px(space::S6 + size::SCROLLBAR_GUTTER * 0.5))
                        .pb(px(space::S2))
                        .overflow_y_scroll()
                        .track_scroll(&app.shortcut_sheet_scroll)
                        .child(list_body),
                )
                .child(
                    Scrollbar::vertical(&app.shortcut_sheet_scroll)
                        .id("shortcut-sheet-scrollbar")
                        .mode(ScrollbarMode::Always),
                ),
        )
        .child(feedback)
        .child(footer)
        .when(!exiting, |el| el.occlude());

    div()
        .id("shortcut-sheet-layer")
        .test_support()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .id("shortcut-sheet-backdrop")
                .test_support()
                .absolute()
                .inset_0()
                .bg(black().alpha(0.32 * sample.progress.clamp(0.0, 1.0)))
                .when(!exiting, |el| {
                    el.on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, _, cx| {
                            this.close_shortcut_sheet(cx);
                        }),
                    )
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.close_shortcut_sheet(cx);
                    }))
                }),
        )
        .child(card)
        .into_any_element()
}

fn render_header(
    app: &OneAsrApp,
    ink: &Ink,
    exiting: bool,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let search = app.shortcut_sheet_search_input.as_ref().map(|input| {
        let focused = input.read(cx).focus_handle(cx).is_focused(window);
        div()
            .id("shortcut-search")
            .test_support()
            .w(px(220.0))
            .h(px(30.0))
            .px(px(space::S2))
            .flex()
            .items_center()
            .gap(px(6.0))
            .rounded(px(radius::CONTROL))
            .border_1()
            .border_color(if focused { ink.accent } else { ink.control })
            .bg(ink.bg.alpha(0.5))
            .child(Icon::new(IconName::Search).xsmall().text_color(ink.faint))
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(input)
                        .appearance(false)
                        .focus_bordered(false)
                        .small()
                        .px_0()
                        .aria_label(t(L::SC_KB_SEARCH_PH)),
                ),
            )
    });
    div()
        .px(px(space::S6))
        .pt(px(space::S4))
        .pb(px(space::S2))
        .flex()
        .items_center()
        .gap(px(space::S3))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .id("shortcut-sheet-title")
                        .test_support()
                        .text_size(px(fs::CARD_TITLE))
                        .font_weight(FontWeight(600.0))
                        .text_color(ink.fg)
                        .child(t(L::SC_SHEET_TITLE)),
                )
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(t(L::S_SHORTCUTS_HINT)),
                ),
        )
        .when_some(search, |el, s| el.child(s))
        .child(
            btn::icon(
                "shortcut-sheet-close",
                IconName::Close,
                t(L::SC_SHEET_CLOSE),
            )
            .small()
            .when(!exiting, |el| {
                el.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.close_shortcut_sheet(cx);
                }))
            }),
        )
}

#[allow(clippy::too_many_arguments)]
fn visual_keyboard(
    inner_w: f32,
    platform: ShortcutPlatform,
    lang: UiLang,
    ink: &Ink,
    key_map: &HashMap<String, Vec<(&'static CommandSpec, String)>>,
    bound_key_count: usize,
    active_chord: Option<&KeyChord>,
    key_filter: Option<&str>,
    is_recording: bool,
    exiting: bool,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let unit_w = (inner_w - CLUSTER_GAP) / ((MAIN_UNITS + SIDE_UNITS) as f32 / 100.0);
    let mut rows_col = div().flex().flex_col().gap(px(KEY_ROW_GAP));
    for (row_ix, (main_keys, side_keys)) in keyboard_rows(platform).into_iter().enumerate() {
        let mut main_row = div().flex().items_center().flex_shrink_0();
        for (ix, key) in main_keys.iter().enumerate() {
            main_row = main_row.child(render_keycap(
                format!("m-{row_ix}-{ix}"),
                *key,
                unit_w,
                platform,
                lang,
                ink,
                key_map,
                active_chord,
                key_filter,
                is_recording,
                exiting,
                window,
                cx,
            ));
        }
        let mut side_row = div().flex().items_center().flex_shrink_0();
        for (ix, key) in side_keys.iter().enumerate() {
            side_row = side_row.child(render_keycap(
                format!("s-{row_ix}-{ix}"),
                *key,
                unit_w,
                platform,
                lang,
                ink,
                key_map,
                active_chord,
                key_filter,
                is_recording,
                exiting,
                window,
                cx,
            ));
        }
        rows_col = rows_col.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(CLUSTER_GAP))
                .child(main_row)
                .child(side_row),
        );
    }

    let legend = div()
        .pt(px(6.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(space::S3))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S4))
                .child(legend_item(
                    ink.accent_soft,
                    ink.accent.alpha(0.35),
                    &crate::i18n::sc_kb_bound_legend(bound_key_count, lang),
                    ink,
                ))
                .child(legend_item(
                    ink.accent,
                    ink.accent,
                    t(L::SC_KB_LEGEND_ACTIVE),
                    ink,
                ))
                .child(legend_item(
                    ink.accent_soft,
                    ink.accent,
                    t(L::SC_KB_LEGEND_FILTER),
                    ink,
                ))
                .child(legend_item(
                    ink.surface.alpha(0.7),
                    ink.border,
                    t(L::SC_KB_LEGEND_FREE),
                    ink,
                )),
        )
        .when(is_recording, |el| {
            el.child(
                div()
                    .text_size(px(11.0))
                    .font_weight(FontWeight(500.0))
                    .text_color(ink.accent_fg)
                    .child(t(L::SC_KB_RECORD_TIP)),
            )
        });

    div().px(px(space::S6)).pb(px(space::S3)).child(
        div()
            .id("shortcut-kb")
            .test_support()
            .w_full()
            .p(px(space::S3))
            .rounded(px(radius::CARD))
            .border_1()
            .border_color(ink.border)
            .bg(ink.bg.alpha(0.55))
            .flex()
            .flex_col()
            .child(rows_col)
            .child(legend),
    )
}

fn legend_item(bg: Hsla, border: Hsla, label: &str, ink: &Ink) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(5.0))
        .child(
            div()
                .w(px(10.0))
                .h(px(10.0))
                .rounded(px(3.0))
                .bg(bg)
                .border_1()
                .border_color(border),
        )
        .child(
            div()
                .text_size(px(11.0))
                .text_color(ink.faint)
                .child(label.to_owned()),
        )
}

#[allow(clippy::too_many_arguments)]
fn render_keycap(
    slot_id: String,
    key: KbKey,
    unit_w: f32,
    platform: ShortcutPlatform,
    lang: UiLang,
    ink: &Ink,
    key_map: &HashMap<String, Vec<(&'static CommandSpec, String)>>,
    active_chord: Option<&KeyChord>,
    key_filter: Option<&str>,
    is_recording: bool,
    exiting: bool,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let slot_w = (key.width_u as f32 / 100.0) * unit_w;
    let Some(token) = key.token else {
        if key.label.is_empty() {
            return div()
                .w(px(slot_w))
                .h(px(KEY_H))
                .flex_shrink_0()
                .into_any_element();
        }
        return div()
            .w(px(slot_w))
            .h(px(KEY_H))
            .flex_shrink_0()
            .px(px(KEY_PAD_X))
            .child(
                div()
                    .w_full()
                    .h(px(KEY_H))
                    .rounded(px(radius::CONTROL))
                    .border_1()
                    .border_color(ink.border.alpha(0.7))
                    .bg(ink.surface.alpha(0.45))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(10.0))
                    .text_color(ink.faint.alpha(0.7))
                    .child(key.label),
            )
            .into_any_element();
    };
    let bound = key_map.get(token);
    let bound_count = bound.map_or(0, Vec::len);
    let is_active = active_chord.is_some_and(|c| chord_uses_key(c, token, platform));
    let is_filtered = key_filter == Some(token);
    let is_modifier = matches!(token, "ctrl" | "cmd" | "alt" | "shift");

    let (bg, border, fg) = if is_active {
        (ink.accent, ink.accent, ink.on_accent)
    } else if is_filtered {
        (ink.accent_soft, ink.accent, ink.accent_fg)
    } else if bound_count > 0 {
        (
            ink.accent_soft.alpha(0.75),
            ink.accent.alpha(0.32),
            ink.accent_fg,
        )
    } else {
        (ink.surface.alpha(0.85), ink.border, ink.faint)
    };

    let tip = if is_recording && !is_modifier {
        t(L::SC_KB_RECORD_TIP).to_owned()
    } else if let Some(list) = bound {
        list.iter()
            .map(|(spec, hint)| format!("{} ({hint})", spec.label.get(lang)))
            .collect::<Vec<_>>()
            .join(" · ")
    } else {
        format!(
            "{} · {}",
            key_display_label(token, platform),
            t(L::SC_KB_FREE_TIP)
        )
    };

    let cap_id = if matches!(
        slot_id.as_str(),
        "m-4-11" | "m-5-3" | "m-5-4" | "m-5-5" | "m-5-6"
    ) {
        ElementId::Name(format!("shortcut-kb-key-{token}-{slot_id}").into())
    } else {
        ElementId::Name(format!("shortcut-kb-key-{token}").into())
    };

    let cap_focus = window
        .use_keyed_state(
            ElementId::Name(format!("shortcut-kb-key-focus-{token}").into()),
            cx,
            |_, cx| cx.focus_handle(),
        )
        .read(cx)
        .clone()
        .tab_index(0)
        .tab_stop(!exiting);

    let cap = div()
        .id(cap_id)
        .test_support()
        .aria_label(key_display_label(token, platform))
        .w_full()
        .h(px(KEY_H))
        .rounded(px(radius::CONTROL))
        .border_1()
        .border_color(border)
        .bg(bg)
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(if key.label.len() > 2 { 10.0 } else { 11.5 }))
        .font_weight(if is_active || is_filtered || bound_count > 0 {
            FontWeight(600.0)
        } else {
            FontWeight(500.0)
        })
        .text_color(fg)
        .when(!exiting, |el| {
            el.role(Role::Button)
                .aria_selected(is_filtered)
                .track_focus(&cap_focus)
                .tab_index(0)
                .focus_visible(|s| s.border_color(ink.accent))
                .hover(|s| {
                    if is_active {
                        s.bg(ink.accent)
                    } else {
                        s.bg(ink.hover).border_color(ink.control)
                    }
                })
        })
        .when(exiting, |el| el.aria_disabled(true))
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
        })
        .child(key.label)
        .when(is_filtered && !is_active, |el| {
            el.child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(radius::CONTROL))
                    .border_2()
                    .border_color(ink.accent),
            )
        })
        .when(bound_count > 1 && !is_active, |el| {
            el.child(
                div()
                    .absolute()
                    .top(px(2.0))
                    .right(px(3.0))
                    .size(px(4.0))
                    .rounded_full()
                    .bg(ink.accent.alpha(0.75)),
            )
        })
        .when(!exiting, |el| {
            el.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.click_visual_keyboard_key(token, cx);
            }))
        });

    div()
        .w(px(slot_w))
        .h(px(KEY_H))
        .flex_shrink_0()
        .px(px(KEY_PAD_X))
        .child(cap)
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn group_tabs(
    active: ShortcutSheetTab,
    key_filter: Option<&str>,
    platform: ShortcutPlatform,
    ink: &Ink,
    lang: UiLang,
    exiting: bool,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let mut left = div().flex().flex_wrap().items_center().gap(px(space::S2));
    left = left.child(group_tab(
        "shortcut-tab-all",
        t(L::SC_SHEET_ALL),
        keymap::COMMANDS.len() + MOUSE_GESTURES.len(),
        ShortcutSheetTab::All,
        active == ShortcutSheetTab::All,
        ink,
        exiting,
        window,
        cx,
    ));
    for group in ShortcutGroup::ALL {
        let count = keymap::COMMANDS
            .iter()
            .filter(|spec| spec.group == group)
            .count();
        left = left.child(group_tab(
            ElementId::Name(format!("shortcut-tab-{group:?}").into()),
            group.label().get(lang),
            count,
            ShortcutSheetTab::Group(group),
            active == ShortcutSheetTab::Group(group),
            ink,
            exiting,
            window,
            cx,
        ));
    }
    left = left.child(group_tab(
        "shortcut-tab-mouse",
        t(L::SC_GROUP_MOUSE),
        MOUSE_GESTURES.len(),
        ShortcutSheetTab::Mouse,
        active == ShortcutSheetTab::Mouse,
        ink,
        exiting,
        window,
        cx,
    ));

    let filter_chip = key_filter.map(|token| {
        let label = crate::i18n::sc_kb_filter_chip(&key_display_label(token, platform), lang);
        let chip_focus = window
            .use_keyed_state(
                ElementId::Name("shortcut-kb-filter-clear-focus".into()),
                cx,
                |_, cx| cx.focus_handle(),
            )
            .read(cx)
            .clone()
            .tab_index(0)
            .tab_stop(!exiting);
        div()
            .id("shortcut-kb-filter-clear")
            .test_support()
            .aria_label(t(L::SC_KB_FILTER_CLEAR))
            .h(px(26.0))
            .px(px(space::S2))
            .rounded_full()
            .border_1()
            .border_color(ink.accent.alpha(0.45))
            .bg(ink.accent_soft)
            .text_size(px(fs::META))
            .text_color(ink.accent_fg)
            .font_weight(FontWeight(500.0))
            .flex()
            .items_center()
            .gap(px(4.0))
            .child(label)
            .child(
                Icon::new(IconName::Close)
                    .xsmall()
                    .text_color(ink.accent_fg),
            )
            .when(!exiting, |el| {
                el.role(Role::Button)
                    .track_focus(&chip_focus)
                    .tab_index(0)
                    .focus_visible(|s| s.border_color(ink.accent))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.clear_shortcut_key_filter(cx);
                    }))
            })
            .when(exiting, |el| el.aria_disabled(true))
    });

    div()
        .px(px(space::S6))
        .pb(px(space::S2))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(space::S2))
        .child(left)
        .when_some(filter_chip, |el, chip| el.child(chip))
}

#[allow(clippy::too_many_arguments)]
fn group_tab(
    id: impl Into<ElementId>,
    label: &'static str,
    count: usize,
    target: ShortcutSheetTab,
    selected: bool,
    ink: &Ink,
    exiting: bool,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let id = id.into();
    let focus = window
        .use_keyed_state(
            ElementId::Name(format!("shortcut-tab-focus-{label}").into()),
            cx,
            |_, cx| cx.focus_handle(),
        )
        .read(cx)
        .clone()
        .tab_index(0)
        .tab_stop(!exiting);
    div()
        .id(id)
        .test_support()
        .aria_label(label)
        .h(px(26.0))
        .px(px(space::S3))
        .rounded_full()
        .border_1()
        .border_color(if selected {
            ink.accent.alpha(0.35)
        } else {
            ink.border
        })
        .bg(if selected {
            ink.accent_soft
        } else {
            ink.raised.alpha(0.6)
        })
        .flex()
        .items_center()
        .gap(px(6.0))
        .text_size(px(fs::META))
        .font_weight(if selected {
            FontWeight(600.0)
        } else {
            FontWeight(500.0)
        })
        .text_color(if selected { ink.accent_fg } else { ink.muted })
        .child(label)
        .child(
            div()
                .text_size(px(11.0))
                .font_features(crate::design::tabular())
                .text_color(if selected {
                    ink.accent_fg.alpha(0.8)
                } else {
                    ink.faint
                })
                .child(count.to_string()),
        )
        .when(!exiting, |el| {
            el.role(Role::Button)
                .aria_selected(selected)
                .track_focus(&focus)
                .tab_index(0)
                .focus_visible(|s| s.border_color(ink.accent))
                .hover(|s| s.bg(if selected { ink.accent_soft } else { ink.hover }))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.set_shortcut_sheet_tab(target, cx);
                }))
        })
        .when(exiting, |el| el.aria_disabled(true))
        .into_any_element()
}

fn mouse_group_card(
    specs: &[&'static MouseGestureSpec],
    ink: &Ink,
    platform: ShortcutPlatform,
    lang: UiLang,
) -> Div {
    let mut list = div()
        .w_full()
        .rounded(px(radius::CARD))
        .border_1()
        .border_color(ink.border)
        .bg(ink.bg.alpha(0.45))
        .overflow_hidden()
        .flex()
        .flex_col();
    for (ix, spec) in specs.iter().enumerate() {
        let is_last = ix + 1 == specs.len();
        let gesture = crate::i18n::shortcut_for(platform, spec.gesture.get(lang));
        list = list.child(
            div()
                .id(ElementId::Name(
                    format!("shortcut-mouse-{}", spec.id).into(),
                ))
                .test_support()
                .h(px(38.0))
                .px(px(space::S4))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(space::S3))
                .min_w_0()
                .when(!is_last, |el| el.border_b_1().border_color(ink.border))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(fs::BODY))
                        .text_color(ink.fg)
                        .child(spec.label.get(lang)),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .px(px(space::S2))
                        .py(px(3.0))
                        .rounded(px(radius::CONTROL))
                        .border_1()
                        .border_color(ink.border)
                        .bg(ink.surface)
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .whitespace_nowrap()
                        .child(gesture),
                ),
        );
    }
    div()
        .flex()
        .flex_col()
        .gap(px(space::S1))
        .min_w_0()
        .child(
            div()
                .id("shortcut-group-Mouse")
                .test_support()
                .px(px(2.0))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(fs::META))
                        .font_weight(FontWeight(600.0))
                        .text_color(ink.muted)
                        .child(L::SC_GROUP_MOUSE.get(lang)),
                )
                .child(
                    div()
                        .text_size(px(fs::META))
                        .font_features(crate::design::tabular())
                        .text_color(ink.faint)
                        .child(specs.len().to_string()),
                ),
        )
        .child(list)
}

#[allow(clippy::too_many_arguments)]
fn group_card(
    group: ShortcutGroup,
    specs: &[&'static CommandSpec],
    ink: &Ink,
    overrides: &BTreeMap<String, String>,
    platform: ShortcutPlatform,
    lang: UiLang,
    recording: Option<&'static str>,
    hovered_id: Option<&'static str>,
    exiting: bool,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let mut list = div()
        .w_full()
        .rounded(px(radius::CARD))
        .border_1()
        .border_color(ink.border)
        .bg(ink.bg.alpha(0.45))
        .overflow_hidden()
        .flex()
        .flex_col();
    for (ix, spec) in specs.iter().enumerate() {
        let is_last = ix + 1 == specs.len();
        list = list.child(command_row(
            spec,
            ink,
            overrides,
            platform,
            lang,
            recording,
            hovered_id == Some(spec.id),
            exiting,
            is_last,
            cx,
        ));
    }
    div()
        .flex()
        .flex_col()
        .gap(px(space::S1))
        .min_w_0()
        .child(
            div()
                .id(ElementId::Name(format!("shortcut-group-{group:?}").into()))
                .test_support()
                .px(px(2.0))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(fs::META))
                        .font_weight(FontWeight(600.0))
                        .text_color(ink.muted)
                        .child(group.label().get(lang)),
                )
                .child(
                    div()
                        .text_size(px(fs::META))
                        .font_features(crate::design::tabular())
                        .text_color(ink.faint)
                        .child(specs.len().to_string()),
                ),
        )
        .child(list)
}

#[allow(clippy::too_many_arguments)]
fn command_row(
    spec: &'static CommandSpec,
    ink: &Ink,
    overrides: &BTreeMap<String, String>,
    platform: ShortcutPlatform,
    lang: UiLang,
    recording: Option<&'static str>,
    is_hovered: bool,
    exiting: bool,
    is_last: bool,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let chord = keymap::effective_chord(spec, overrides, platform);
    let hint = chord.format_for(platform);
    let customized = overrides.contains_key(spec.id);
    let is_recording = recording == Some(spec.id);
    let alias_text = alias_hint(spec.aliases, platform);
    let button_label = if is_recording {
        t(L::S_SHORTCUTS_RECORDING).to_owned()
    } else {
        hint.clone()
    };
    let button_tip = if is_recording {
        t(L::SC_KB_RECORD_TIP).to_owned()
    } else {
        hint
    };
    let reset_label = t(L::S_SHORTCUTS_RESET_ONE);
    div()
        .id(ElementId::Name(format!("shortcut-row-{}", spec.id).into()))
        .test_support()
        .h(px(38.0))
        .px(px(space::S4))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(space::S3))
        .min_w_0()
        .when(is_hovered || is_recording, |el| {
            el.bg(ink.accent_soft.alpha(0.42))
        })
        .when(!is_last, |el| el.border_b_1().border_color(ink.border))
        .when(!exiting, |el| {
            el.on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered {
                    this.set_shortcut_sheet_hover(Some(spec.id), cx);
                } else if this.shortcut_sheet_hover == Some(spec.id) {
                    this.set_shortcut_sheet_hover(None, cx);
                }
            }))
        })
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
                        .text_size(px(fs::BODY))
                        .text_color(ink.fg)
                        .child(spec.label.get(lang)),
                )
                .child(
                    div()
                        .id(ElementId::Name(
                            format!("shortcut-custom-{}", spec.id).into(),
                        ))
                        .test_support()
                        .aria_label(t(L::SC_SHEET_CUSTOMIZED))
                        .flex_shrink_0()
                        .size(px(6.0))
                        .rounded_full()
                        .bg(ink.accent)
                        .opacity(if customized { 1.0 } else { 0.0 }),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .flex_shrink_0()
                .gap(px(space::S2))
                .when(!alias_text.is_empty(), |el| {
                    el.child(
                        div()
                            .id(ElementId::Name(
                                format!("shortcut-alias-{}", spec.id).into(),
                            ))
                            .test_support()
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(radius::PILL))
                            .bg(ink.raised)
                            .text_size(px(fs::META))
                            .text_color(ink.faint)
                            .whitespace_nowrap()
                            .child(alias_text),
                    )
                })
                .child(
                    btn::secondary(ElementId::Name(format!("sc-record-{}", spec.id).into()))
                        .small()
                        .h(px(26.0))
                        .min_w(px(64.0))
                        .px(px(space::S3))
                        .font_features(crate::design::tabular())
                        .label(button_label)
                        .disabled(!spec.editable)
                        .bg(if is_recording || customized {
                            ink.accent_soft
                        } else {
                            ink.surface
                        })
                        .border_color(if is_recording {
                            ink.accent
                        } else if customized {
                            ink.accent.alpha(0.45)
                        } else {
                            ink.control
                        })
                        .when(is_recording || customized, |b| b.text_color(ink.accent_fg))
                        .tooltip(button_tip)
                        .when(!exiting && spec.editable, |b| {
                            b.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.begin_keybinding_record(spec.id, window, cx);
                            }))
                        }),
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
                    .opacity(if customized { 1.0 } else { 0.0 })
                    .when(!exiting && customized, |b| {
                        b.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.reset_keybinding(spec.id, cx);
                        }))
                    }),
                ),
        )
        .into_any_element()
}

fn alias_hint(aliases: &[&'static str], platform: ShortcutPlatform) -> String {
    aliases
        .iter()
        .filter_map(|alias| keymap::KeyChord::parse(alias).map(|chord| chord.format_for(platform)))
        .collect::<Vec<_>>()
        .join(" / ")
}

#[cfg(test)]
mod tests {
    use super::{
        MAIN_UNITS, MOUSE_GESTURES, SIDE_UNITS, keyboard_rows, matches_search,
        mouse_gesture_matches_search,
    };
    use crate::i18n::ShortcutPlatform;
    use crate::keymap;
    use oneasr_core::i18n::UiLang;
    use std::collections::{BTreeMap, HashSet};

    #[test]
    fn keyboard_rows_have_uniform_main_and_side_widths() {
        for platform in [ShortcutPlatform::Mac, ShortcutPlatform::Other] {
            for (row_ix, (main_keys, side_keys)) in keyboard_rows(platform).into_iter().enumerate()
            {
                let main_sum: u32 = main_keys.iter().map(|k| k.width_u).sum();
                let side_sum: u32 = side_keys.iter().map(|k| k.width_u).sum();
                assert_eq!(
                    main_sum, MAIN_UNITS,
                    "{platform:?} 第 {row_ix} 行主键盘区宽度应为 {MAIN_UNITS}，实际 {main_sum}"
                );
                assert_eq!(
                    side_sum, SIDE_UNITS,
                    "{platform:?} 第 {row_ix} 行侧区宽度应为 {SIDE_UNITS}，实际 {side_sum}"
                );
            }
        }
    }

    #[test]
    fn every_default_command_key_exists_on_visual_keyboard() {
        for platform in [ShortcutPlatform::Mac, ShortcutPlatform::Other] {
            let tokens: HashSet<&'static str> = keyboard_rows(platform)
                .into_iter()
                .flat_map(|(main, side)| main.iter().chain(side.iter()))
                .filter_map(|k| k.token)
                .collect();
            for spec in keymap::COMMANDS {
                let chord = keymap::default_chord(spec, platform);
                assert!(
                    tokens.contains(chord.key.as_str()),
                    "{platform:?} 下命令 {} 的键 {:?} 没出现在交互键盘上",
                    spec.id,
                    chord.key
                );
            }
        }
    }

    #[test]
    fn search_matches_label_and_formatted_chord() {
        let spec = keymap::command_by_id("split-at-playhead").unwrap();
        let empty = BTreeMap::new();
        assert!(matches_search(
            spec,
            "分割",
            &empty,
            ShortcutPlatform::Other,
            UiLang::Zh
        ));
        assert!(matches_search(
            spec,
            "拆分",
            &empty,
            ShortcutPlatform::Other,
            UiLang::Zh
        ));
        assert!(matches_search(
            spec,
            "split",
            &empty,
            ShortcutPlatform::Other,
            UiLang::En
        ));
        assert!(matches_search(
            spec,
            "S",
            &empty,
            ShortcutPlatform::Other,
            UiLang::Zh
        ));
        assert!(!matches_search(
            spec,
            "不存在的功能",
            &empty,
            ShortcutPlatform::Other,
            UiLang::Zh
        ));
    }

    #[test]
    fn mouse_gesture_search_matches_zoom_and_wheel_terms() {
        let zoom = MOUSE_GESTURES
            .iter()
            .find(|g| g.id == "zoom-timeline")
            .unwrap();
        assert!(mouse_gesture_matches_search(
            zoom,
            "滚轮",
            ShortcutPlatform::Other,
            UiLang::Zh
        ));
        assert!(mouse_gesture_matches_search(
            zoom,
            "zoom",
            ShortcutPlatform::Other,
            UiLang::En
        ));
        assert!(mouse_gesture_matches_search(
            zoom,
            "ctrl",
            ShortcutPlatform::Other,
            UiLang::Zh
        ));
        assert!(mouse_gesture_matches_search(
            zoom,
            "cmd",
            ShortcutPlatform::Mac,
            UiLang::En
        ));
    }
}

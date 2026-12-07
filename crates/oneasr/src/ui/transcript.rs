use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::{Scrollbar, v_virtual_list};
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::{ContextMenuExt, DropdownMenu, PopupMenuItem};
use gpui_kit::component::{Disableable, Icon, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::app::task::{StagedTranscript, Task};
use crate::design::ink;
use crate::design::motion;
use crate::design::tokens::{fs, layout, radius, size, space};
use crate::i18n::{self, L, t};
use crate::ui::btn;

pub fn context(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let task = app.selected_task();
    let can_step = app.tasks().len() > 1;

    let (title, second) = match task {
        None => (
            t(L::TR_NO_TASK_TITLE).to_owned(),
            t(L::TR_NO_TASK_HINT).to_owned(),
        ),
        Some(task) => {
            let transcript_name = task
                .script()
                .and_then(|t| t.path.as_ref())
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned());
            let stats = match task.script() {
                Some(st) => {
                    let mut s = i18n::transcript_size(st.line_count(), st.char_count());
                    if let Some(rate) = task
                        .duration_seconds()
                        .and_then(|secs| st.speech_rate(secs))
                    {
                        s.push_str(" · ");
                        s.push_str(&i18n::transcript_rate(rate.per_second, !rate.spaced));
                    }
                    s
                }
                None => t(L::TR_NONE_ROW).to_owned(),
            };
            let second = match transcript_name {
                Some(name) => format!("{name} · {stats}"),
                None => stats,
            };
            (task.name.clone(), second)
        }
    };

    // 两行都必须可压缩：文件名 + 统计在 880 px 下比工具条本身还长，
    // 不可截断的话被挤出去的是右侧的按钮。
    let lines = div()
        .flex()
        .flex_col()
        .min_w_0()
        .gap(px(2.0))
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(fs::BODY))
                .font_weight(FontWeight(500.0))
                .text_color(ink.fg)
                .child(title),
        )
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(second),
        );

    div()
        .flex()
        .items_center()
        .gap(px(space::S4))
        .children(task.is_some().then(|| {
            btn::ghost("tr-back")
                .small()
                .icon(IconName::ArrowLeft)
                .label(t(L::TR_BACK))
                .tooltip(t(L::TR_BACK_TIP))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.go_to_queue(cx)))
        }))
        .children(task.is_some().then(|| {
            btn::ghost("tr-prev")
                .small()
                .icon(IconName::ChevronLeft)
                .accessibility_label(t(L::TR_PREV))
                .tooltip(t(L::TR_PREV))
                .disabled(!can_step)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.select_prev_task(cx);
                }))
        }))
        .children(task.is_some().then(|| {
            btn::ghost("tr-next")
                .small()
                .icon(IconName::ChevronRight)
                .accessibility_label(t(L::TR_NEXT))
                .tooltip(t(L::TR_NEXT))
                .disabled(!can_step)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.select_next_task(cx);
                }))
        }))
        .child(div().flex_1().min_w_0().child(lines))
        .into_any_element()
}

/// 文稿工具条右侧的操作组。
///
/// 紧凑视口（≤1100 px）只留「保存文稿」「智能断句」，其余三个图标操作折进
/// 「…」菜单：五个按钮并排时，最右边的「移除文稿」在 880 px 下会被推出窗口。
pub fn actions(app: &OneAsrApp, width: layout::Width, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let specs = script_action_specs(app, cx);
    let compact = matches!(width, layout::Width::Compact);

    let mut row = div().flex().items_center().gap(px(space::S2));
    let unsaved = specs
        .iter()
        .any(|spec| spec.action == ScriptAction::Save && spec.enabled);
    if !compact && unsaved {
        row = row.child(
            div()
                .text_size(px(fs::META))
                .text_color(ink(cx).warn)
                .child(t(L::TR_UNSAVED)),
        );
    }
    for spec in specs
        .iter()
        .filter(|spec| !compact || spec.action.is_primary())
    {
        row = row.child(spec_button(spec));
    }
    if compact {
        let folded: Vec<&ScriptActionSpec> = specs
            .iter()
            .filter(|spec| !spec.action.is_primary())
            .collect();
        if !folded.is_empty() {
            row = row.child(overflow_menu(folded));
        }
    }
    row.into_any_element()
}

fn inspector_actions(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let specs = script_action_specs(app, cx);
    let save = specs.iter().find(|spec| spec.action == ScriptAction::Save);
    let secondary: Vec<&ScriptActionSpec> = specs
        .iter()
        .filter(|spec| spec.action != ScriptAction::Save)
        .collect();

    div()
        .flex()
        .flex_col()
        .gap(px(space::S2))
        .children(save.map(inspector_save_button))
        .child(
            // 四个次级动作并排成一行（与上方「保存文稿」等宽），不再一排一个图标竖着挂在左边。
            div()
                .id("transcript-inspector-tools")
                .test_support()
                .w_full()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .children(secondary.into_iter().map(inspector_tool_button)),
        )
        .into_any_element()
}

fn inspector_save_button(spec: &ScriptActionSpec) -> AnyElement {
    let handler = spec.handler.clone();
    btn::primary(spec.action.element_id())
        .w_full()
        .icon(spec.icon)
        .label(spec.label)
        .accessibility_label(spec.label)
        .tooltip(spec.why.clone())
        .disabled(!spec.enabled)
        .on_click(move |e, w, cx| (*handler)(e, w, cx))
        .into_any_element()
}

fn inspector_tool_button(spec: &ScriptActionSpec) -> AnyElement {
    let handler = spec.handler.clone();
    btn::secondary(spec.action.element_id())
        .flex_1()
        .icon(spec.icon)
        .accessibility_label(spec.label)
        .tooltip(spec.why.clone())
        .disabled(!spec.enabled)
        .on_click(move |e, w, cx| (*handler)(e, w, cx))
        .into_any_element()
}

type ActionHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// 文稿操作的身份：只用来分派 handler 与决定「常驻还是折叠」。
#[derive(Clone, Copy, PartialEq, Eq)]
enum ScriptAction {
    Save,
    Split,
    Polish,
    Reread,
    Remove,
}

impl ScriptAction {
    /// 紧凑工具条上常驻的两个；其余进「…」。
    fn is_primary(self) -> bool {
        matches!(self, Self::Save | Self::Split)
    }

    fn element_id(self) -> &'static str {
        match self {
            Self::Save => "tr-save",
            Self::Split => "tr-smart",
            Self::Polish => "tr-polish",
            Self::Reread => "tr-reread",
            Self::Remove => "tr-remove",
        }
    }
}

/// 一个操作的全 部事实：标签、图标、可用态、禁用原因、handler。
///
/// 工具条、检查器与紧凑视口的「…」菜单都从这里取，所以同一个动作在三处
/// 不会出现三种叫法、两套禁用条件、两份 handler。
struct ScriptActionSpec {
    action: ScriptAction,
    label: &'static str,
    icon: IconName,
    enabled: bool,
    /// 禁用原因（也是 tooltip）。
    why: String,
    handler: ActionHandler,
}

fn script_action_specs(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> Vec<ScriptActionSpec> {
    let task = app.selected_task();
    let script = task.and_then(|t| t.script());
    let has_script = script.is_some();
    let locked = task.is_some_and(|t| t.status.locks_transcript_actions());
    let can_edit = has_script && !locked;
    let can_save =
        can_edit && script.is_some_and(|t| t.dirty()) && script.is_some_and(|t| t.path.is_some());
    let task_id = task.map(|t| t.id.clone()).unwrap_or_default();

    let why_no_edit = if task.is_none() {
        t(L::WHY_NO_TASK)
    } else if !has_script {
        t(L::WHY_NO_SCRIPT)
    } else {
        t(L::WHY_LOCKED)
    };
    let why_no_save = if !has_script {
        if task.is_none() {
            t(L::WHY_NO_TASK)
        } else {
            t(L::WHY_NO_SCRIPT)
        }
    } else if locked {
        t(L::WHY_LOCKED)
    } else {
        t(L::S_NO_CHANGES)
    };

    let spec =
        |action: ScriptAction, label: &'static str, icon: IconName, enabled: bool, why: String| {
            let id = task_id.clone();
            let handler: ActionHandler = Rc::new(cx.listener(
                move |this: &mut OneAsrApp, _: &ClickEvent, window, cx| match action {
                    ScriptAction::Save => this.save_transcript(&id, cx),
                    ScriptAction::Split => this.smart_break(&id, cx),
                    ScriptAction::Polish => this.request_polish(&id, window, cx),
                    ScriptAction::Reread => this.reread_transcript(&id, window, cx),
                    ScriptAction::Remove => this.remove_transcript(&id, cx),
                },
            ));
            ScriptActionSpec {
                action,
                label,
                icon,
                enabled,
                why,
                handler,
            }
        };

    vec![
        spec(
            ScriptAction::Save,
            t(L::TR_SAVE),
            IconName::Save,
            can_save,
            if can_save {
                format!("{} · {}", t(L::TR_SAVE_TIP), t(L::SAVE_SHORTCUT))
            } else {
                why_no_save.to_owned()
            },
        ),
        spec(
            ScriptAction::Split,
            t(L::TR_SPLIT),
            IconName::Scissors,
            can_edit,
            if can_edit {
                t(L::TR_SPLIT_TIP).to_owned()
            } else {
                why_no_edit.to_owned()
            },
        ),
        spec(
            ScriptAction::Polish,
            t(L::TR_POLISH),
            IconName::WandSparkles,
            can_edit,
            if can_edit {
                t(L::TR_POLISH_TIP).to_owned()
            } else {
                why_no_edit.to_owned()
            },
        ),
        spec(
            ScriptAction::Reread,
            t(L::TR_RELOAD),
            IconName::RefreshCw,
            can_edit,
            if can_edit {
                t(L::TR_RELOAD_TIP).to_owned()
            } else {
                why_no_edit.to_owned()
            },
        ),
        spec(
            ScriptAction::Remove,
            t(L::TR_REMOVE),
            IconName::Trash,
            can_edit,
            if can_edit {
                t(L::TR_REMOVE_TIP).to_owned()
            } else if locked {
                t(L::WHY_LOCKED).to_owned()
            } else {
                if task.is_none() {
                    t(L::WHY_NO_TASK)
                } else {
                    t(L::WHY_NO_INPUT)
                }
                .to_owned()
            },
        ),
    ]
}

fn spec_button(spec: &ScriptActionSpec) -> AnyElement {
    let handler = spec.handler.clone();
    let mut button = btn::ghost(spec.action.element_id())
        .icon(spec.icon)
        .accessibility_label(spec.label)
        .tooltip(spec.why.clone())
        .disabled(!spec.enabled)
        .on_click(move |e, w, cx| (*handler)(e, w, cx));
    // 保存是这一步的默认提交（带文字），其余是图标动作，标签由 tooltip 与读屏名承担。
    button = if spec.action == ScriptAction::Save {
        button.primary().label(spec.label)
    } else {
        button
    };
    button.into_any_element()
}

/// 紧凑视口下的「…」：折叠掉的次级动作。内容与按钮组同源，只是换个容器。
fn overflow_menu(specs: Vec<&ScriptActionSpec>) -> impl IntoElement {
    let label = t(L::TASK_MORE);
    let rows: Vec<(String, IconName, bool, ActionHandler)> = specs
        .iter()
        .map(|spec| {
            (
                spec.label.to_owned(),
                spec.icon,
                spec.enabled,
                spec.handler.clone(),
            )
        })
        .collect();
    btn::ghost("tr-more")
        .small()
        .h(px(size::CONTROL_ROW))
        .icon(IconName::Ellipsis)
        .accessibility_label(label)
        .tooltip(label)
        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
            let mut menu = menu;
            for (label, icon, enabled, handler) in &rows {
                let handler = handler.clone();
                menu = menu.item(
                    PopupMenuItem::new(label.clone())
                        .icon(*icon)
                        .disabled(!enabled)
                        .on_click(move |e, w, cx| (*handler)(e, w, cx)),
                );
            }
            menu
        })
}

const TEXT_COLUMN_LEFT: f32 = space::S4 + 32.0 + space::S4;

/// 文稿行高：编辑态与非编辑态共用，进入编辑时不改变后续行的位置。
pub(crate) const TRANSCRIPT_ROW_H: f32 = 40.0;

const GUIDE_GRAB_PX: f32 = 6.0;

/// 参考线读数的最大宽度：它只是一句「18 字 · 7 行超长」，比这更长的是题外话。
const READOUT_MAX_W: f32 = 220.0;

/// 英文/拉丁语系每个词的平均半角字符数（与 `sentence_boundary::profile::latin_char_limit_for` 同源）。
const LATIN_CHARS_PER_WORD: f32 = 5.5;

/// 按文稿实际文字体系校准行长预算：
/// 任务语言设成 `auto`（或默认英文却挂了中文文稿）时，不能把中文按空格分「词」算——
/// 那样既会把整句中文算成 1 词（0 行超长），也会让参考线步进落到汉字中间。
pub(crate) fn budget_for_transcript(
    preset: &str,
    task_language: &str,
    staged: &StagedTranscript,
) -> oneasr_core::sentence_boundary::SubtitleLineBudget {
    let budget = oneasr_core::sentence_boundary::subtitle_line_budget(preset, task_language);
    if staged.char_count() == 0 {
        return budget;
    }
    if !budget.char_based && !staged.is_spaced() {
        oneasr_core::sentence_boundary::subtitle_line_budget(preset, "zh")
    } else if budget.char_based && staged.is_spaced() {
        oneasr_core::sentence_boundary::subtitle_line_budget(preset, "en")
    } else {
        budget
    }
}

pub(crate) fn guide_offset(limit_chars: f32, char_based: bool) -> f32 {
    let em = fs::BODY;
    limit_chars * if char_based { em } else { em * 0.5 }
}

/// 把参考线夹回正文卡片里。
///
/// 窗口变窄（或从宽屏拖过来）时，之前拖到的位置可能已经在卡片右边之外：线整根
/// 消失，读数也翻到左边看不见，用户既看不到当前长度，也没有东西可以拖回来。
/// 左端允许一直拖到正文起点（`0.0`），不加人为下限。
/// 宽度还没测到（首帧 `content_w == 0`）时不猜，保留原值。
pub(crate) fn clamped_guide_offset(raw: f32, _unit: f32, content_w: f32) -> f32 {
    if content_w <= 0.0 {
        return raw.max(0.0);
    }
    let max = (content_w - TEXT_COLUMN_LEFT - space::S4).max(0.0);
    raw.clamp(0.0, max)
}

pub(crate) fn snapped_guide_offset(raw: f32, unit: f32) -> f32 {
    if unit.is_nan() || unit <= 0.0 {
        return raw.clamp(0.0, fs::BODY * 160.0);
    }
    let clamped = raw.clamp(0.0, unit * 160.0);
    (clamped / unit).round() * unit
}

/// 读数挂在哪一侧（已换算成相对正文层的定位）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum ReadoutAnchor {
    /// 挂在线右侧：`left` 像素，从正文左边缘量起。
    After(f32),
    /// 翻到线左侧：`right` 像素，从正文右边缘量起（贴边时是 0）。
    Before(f32),
}

/// 参考线读数按哪一侧摆。
///
/// 默认挂在线右侧；右侧放不下（按 `READOUT_MAX_W` 预留）就翻到左侧，并且用**右边缘**
/// 贴住线——翻过去以后还按左侧定位的话，读数会离线的左侧老远，看着像跟错了行。
/// 线被拖到文稿边缘之外时贴住右边界（`Before(0.0)`），不越出卡片。
pub(crate) fn readout_anchor(guide_x: f32, content_w: f32) -> ReadoutAnchor {
    let gap = GUIDE_GRAB_PX * 2.0 + space::S1;
    let line = TEXT_COLUMN_LEFT + guide_x;
    if line + gap + READOUT_MAX_W <= content_w {
        ReadoutAnchor::After(line + gap)
    } else {
        ReadoutAnchor::Before((content_w - (line - gap)).max(0.0))
    }
}

pub fn render(app: &OneAsrApp, window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let width = layout::Width::from_px(f32::from(window.viewport_size().width));
    let Some(task) = app.selected_task() else {
        return empty_state(app, cx, None);
    };
    let Some(staged) = task.script() else {
        return empty_state(app, cx, Some(task.id.clone()));
    };

    let budget = budget_for_transcript(
        &app.settings().subtitle_length_preset,
        &task.language,
        staged,
    );
    let guide_x = app
        .transcript_guide()
        .unwrap_or_else(|| guide_offset(budget.display_chars as f32, budget.char_based));
    let lines: Rc<Vec<String>> = Rc::new(staged.text().lines().map(ToOwned::to_owned).collect());
    let over_budget_count = lines
        .iter()
        .filter(|line| line_exceeds_budget(line, budget))
        .count();
    // 读数的位置靠正文的实际宽度算。测而不算：内边距、检查器面板宽度这些布局
    // 常量一改，从视口宽度减出来的数字就会跟实际错位，读数会提前或延后越界。
    let body_width = window
        .use_keyed_state(
            ElementId::Name("transcript-body-width".into()),
            cx,
            |_, _| Rc::new(std::cell::Cell::new(0.0_f32)),
        )
        .read(cx)
        .clone();
    // 窗口变窄后，上次拖到的位置可能已经落在卡片外面：线会整根消失，
    // 既看不见当前长度，也没有东西可以再拖回来。
    let guide_x = clamped_guide_offset(guide_x, guide_unit(budget.char_based), body_width.get());
    let drag = app.is_dragging_guide();
    // 拖动与悬停时参考线本身就是「这一行允许多长」，读数随吸附后的位置实时变。
    let readout = (drag || app.is_hovering_guide()).then(|| {
        let units = (guide_x / guide_unit(budget.char_based)).round().max(0.0) as usize;
        let over = lines
            .iter()
            .filter(|line| line_units(line, budget.char_based) > units)
            .count();
        i18n::guide_readout(units, over, budget.char_based, oneasr_core::i18n::ui_lang())
    });
    let item_sizes: Rc<Vec<Size<Pixels>>> = Rc::new(
        (0..lines.len())
            .map(|_| size(px(0.0), px(TRANSCRIPT_ROW_H)))
            .collect(),
    );
    let task_id = task.id.clone();
    let list = v_virtual_list(
        cx.entity(),
        "transcript-lines",
        item_sizes,
        move |app, range, window, cx| {
            let mut rows = Vec::with_capacity(range.len());
            for ix in range {
                if let Some(line) = lines.get(ix) {
                    let over_budget = line_exceeds_budget(line, budget);
                    rows.push(
                        line_row(
                            app,
                            &task_id,
                            ix,
                            line,
                            LineRowStyle {
                                height: TRANSCRIPT_ROW_H,
                                over_budget,
                                dragging_guide: drag,
                            },
                            window,
                            cx,
                        )
                        .into_any_element(),
                    );
                }
            }
            rows
        },
    )
    .track_scroll(&app.transcript_scroll)
    .bg(ink.surface);

    let guide = div()
        .id("transcript-guide")
        .test_support()
        .occlude()
        .cursor_col_resize()
        // 参考线是鼠标拖拽的把手，没有键盘等价动作；用悬停提示说明它是什么，
        // 而不是挂一个读屏里会被过滤掉的空角色。
        .tooltip(|window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(t(L::TR_GUIDE_HANDLE)).build(window, cx)
        })
        .absolute()
        .top_0()
        .bottom_0()
        .left(px(TEXT_COLUMN_LEFT + guide_x - GUIDE_GRAB_PX))
        .w(px(GUIDE_GRAB_PX * 2.0 + 1.0))
        .flex()
        .justify_center()
        .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
            this.set_guide_hover(*hovered, cx);
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.start_guide_drag(
                    guide_x,
                    f32::from(ev.position.x),
                    guide_unit(budget.char_based),
                    cx,
                );
            }),
        )
        .child(
            div()
                .w(px(1.0))
                .h_full()
                .bg(if drag || app.is_hovering_guide() {
                    ink.accent
                } else {
                    ink.control
                }),
        )
        // 顶端常驻的抓取柄：一根 1px 的竖线看起来只是分隔线，加一枚 6×12 的
        // 圆角块，它才读成「可以拖的东西」。绝对定位，不占布局、不改线宽。
        .child(
            div()
                .absolute()
                .top(px(space::S1))
                .left(px(GUIDE_GRAB_PX - 3.0))
                .w(px(6.0))
                .h(px(12.0))
                .rounded(px(radius::PILL))
                .bg(if drag || app.is_hovering_guide() {
                    ink.accent
                } else {
                    ink.control
                }),
        );

    // 读数挂在正文层上，不挂在线上：线拖到文稿右边缘时，它要能翻到线的左侧，
    // 而不是跟着线一起跑出卡片。
    let readout = readout
        .map(|text| guide_readout_label(text, readout_anchor(guide_x, body_width.get()), &ink));

    let document = div()
        .id("transcript-document")
        .test_support()
        .flex()
        .flex_col()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .border_t_1()
        .border_color(ink.border)
        .child(header(&ink, readout))
        .child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .on_children_prepainted({
                    let body_width = body_width.clone();
                    move |bounds: Vec<Bounds<Pixels>>, window, _| {
                        // 第一个孩子是文稿列表（`w_full`），它的宽度就是正文宽度。
                        let Some(first) = bounds.first() else {
                            return;
                        };
                        let width = f32::from(first.size.width);
                        if (body_width.get() - width).abs() > 0.5 {
                            body_width.set(width);
                            // 本帧的读数已经拿旧宽度画完了，量到变化必须再要一帧。
                            window.request_animation_frame();
                        }
                    }
                })
                .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                    this.move_guide_drag(
                        ev.pressed_button == Some(MouseButton::Left),
                        f32::from(ev.position.x),
                        snapped_guide_offset,
                        cx,
                    );
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseUpEvent, _, cx| {
                        this.end_guide_drag(cx);
                    }),
                )
                .on_mouse_up_out(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseUpEvent, _, cx| {
                        this.end_guide_drag(cx);
                    }),
                )
                .child(list)
                .child(Scrollbar::vertical(&app.transcript_scroll))
                // 拖动参考竖线时铺一层透明捕获罩：隔断下方字幕行的 hover/click，
                // 避免指针跨过离散吸附步进时所在行来回闪烁或误触行内编辑。
                .when(drag, |this| {
                    this.child(
                        div()
                            .id("transcript-guide-drag-shield")
                            .test_support()
                            .absolute()
                            .inset_0()
                            .occlude()
                            .cursor_col_resize(),
                    )
                })
                .child(guide),
        );

    if width.is_wide() {
        return div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .gap(px(space::S4))
            .p(px(space::S4))
            .bg(ink.bg)
            .child(
                document
                    .flex_1()
                    .min_w_0()
                    .border_1()
                    .border_color(ink.border)
                    .rounded(px(radius::CARD))
                    .bg(ink.surface),
            )
            .child(inspector_panel(
                app,
                task,
                staged,
                budget,
                over_budget_count,
                &ink,
                cx,
            ))
            .into_any_element();
    }

    document.into_any_element()
}

struct LineRowStyle {
    height: f32,
    over_budget: bool,
    dragging_guide: bool,
}

fn line_row(
    app: &OneAsrApp,
    task_id: &str,
    ix: usize,
    line: &str,
    style: LineRowStyle,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let LineRowStyle {
        height,
        over_budget,
        dragging_guide,
    } = style;
    let ink = ink(cx);
    let editing = app
        .transcript_edit
        .as_ref()
        .filter(|(id, at, _)| id == task_id && *at == ix)
        .map(|(_, _, state)| state.clone());
    let focused = editing
        .as_ref()
        .is_some_and(|state| state.read(cx).focus_handle(cx).is_focused(window));
    // 编辑中的行整行变成 raised 底 + 1px accent 描边（描边是绝对定位的一层，
    // 不改几何）：bx 里的输入框与行内文字才读成「这一行正在改」。
    let bg = if editing.is_some() {
        ink.raised
    } else if over_budget {
        ink.warn_soft
    } else {
        ink.surface
    };
    let mut row = div()
        .id(ElementId::Name(format!("line-{task_id}-{ix}").into()))
        .test_support()
        .w_full()
        .h(px(height))
        .flex()
        .items_center()
        .gap(px(space::S4))
        .pl(px(space::S4))
        .pr(px(size::SCROLLBAR_GUTTER + space::S1))
        .bg(bg)
        .border_b_1()
        .border_color(ink.border)
        .child(
            div()
                .w(px(32.0))
                .flex_shrink_0()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .font_features(crate::design::tabular())
                .child(format!("{}", ix + 1)),
        );
    if let Some(state) = editing {
        row = row
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                        if ev.keystroke.key.eq_ignore_ascii_case("escape") {
                            cx.stop_propagation();
                            this.cancel_transcript_line(cx);
                        }
                    }))
                    .child(
                        Input::new(&state)
                            .appearance(false)
                            .focus_bordered(false)
                            .h(px(24.0)),
                    ),
            )
            .child(
                div()
                    .w(px(56.0))
                    .flex()
                    .justify_end()
                    .text_size(px(fs::META))
                    .text_color(ink.faint)
                    .font_features(crate::design::tabular())
                    .child(line.chars().count().to_string()),
            )
            // 常驻 1px、只换颜色：焦点进出不改行的尺寸（见 docs/lessons.md §1）。
            .when(focused, |this| {
                this.child(
                    div()
                        .absolute()
                        .inset_0()
                        .border_1()
                        .border_color(ink.accent),
                )
            });
    } else {
        let task_id = task_id.to_owned();
        let key_task = task_id.clone();
        let click_task = task_id.clone();
        // 可点的行必须有悬停反馈；超长行常驻 `warn_soft`，悬停时在同一族
        // 颜色上叠一层 warn（不是新的硬编码颜色），既不丢掉“这行超长”
        // 的提示，又能看出它可以点。只改颜色，不改几何。
        let hover_bg = if over_budget {
            ink.warn_soft.blend(ink.warn.opacity(0.10))
        } else {
            ink.hover
        };
        let aria_label = if over_budget {
            format!(
                "{} · {} · {}",
                line,
                t(L::TR_EDIT_TIP),
                t(L::TR_OVER_BUDGET)
            )
        } else {
            format!("{} · {}", line, t(L::TR_EDIT_TIP))
        };
        row = row
            .role(Role::Button)
            .aria_label(aria_label)
            .accessibility_id(format!("line-{task_id}-{ix}"))
            .tab_index(0)
            .focus_visible(|style| style.border_color(ink.accent))
            .when(!dragging_guide, |this| {
                this.hover(|style| style.bg(hover_bg))
            })
            .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
                if ev.keystroke.key == "enter" || ev.keystroke.key == " " {
                    this.begin_edit_transcript_line(&key_task, ix, window, cx);
                }
            }))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                if this.is_dragging_guide() {
                    return;
                }
                this.begin_edit_transcript_line(&click_task, ix, window, cx);
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(fs::BODY))
                    .text_color(ink.fg)
                    .child(line.to_owned()),
            )
            .child(
                div()
                    .w(px(56.0))
                    .flex()
                    .justify_end()
                    .text_size(px(fs::META))
                    .text_color(ink.faint)
                    .font_features(crate::design::tabular())
                    .child(line.chars().count().to_string()),
            );
        // 右键菜单包一层 `ContextMenu`（类型与编辑分支的 `Stateful<Div>` 不同，
        // 所以两条分支各自交给 `AnyElement`）。只读行的菜单：与单击、回车是同一个
        // 动作（进入编辑），再加一个不进入编辑就能取走原文的「复制这一行」。
        // 编辑中的行**不挂**菜单：那里右键归 `Input` 自己（选区 / 复制 / 粘贴）。
        let edit: crate::ui::MenuHandler = Rc::new(cx.listener({
            let edit_id = task_id.clone();
            move |this, _: &ClickEvent, window, cx| {
                this.begin_edit_transcript_line(&edit_id, ix, window, cx);
            }
        }));
        let copy: crate::ui::MenuHandler = {
            let copy_text = line.to_owned();
            Rc::new(cx.listener(move |this, _, _, cx| {
                this.copy_transcript_line(&copy_text, cx);
            }))
        };
        return row
            .context_menu(move |menu, _, _| {
                let edit = edit.clone();
                let copy = copy.clone();
                menu.item(
                    PopupMenuItem::new(t(L::TR_EDIT_LINE))
                        .icon(IconName::PenLine)
                        .on_click(move |e, w, cx| (*edit)(e, w, cx)),
                )
                .item(
                    PopupMenuItem::new(t(L::TR_COPY_LINE))
                        .icon(IconName::Copy)
                        .on_click(move |e, w, cx| (*copy)(e, w, cx)),
                )
            })
            .into_any_element();
    }
    row.into_any_element()
}

fn line_units(line: &str, char_based: bool) -> usize {
    if char_based {
        line.chars().count()
    } else {
        line.split_whitespace().count()
    }
}

fn line_exceeds_budget(
    line: &str,
    budget: oneasr_core::sentence_boundary::SubtitleLineBudget,
) -> bool {
    line_units(line, budget.char_based) > budget.limit as usize
}

fn inspector_panel(
    app: &OneAsrApp,
    task: &Task,
    staged: &StagedTranscript,
    budget: oneasr_core::sentence_boundary::SubtitleLineBudget,
    over_budget_count: usize,
    ink: &crate::design::Ink,
    cx: &mut Context<OneAsrApp>,
) -> impl IntoElement {
    let settings = app.settings();
    let formats = [
        (settings.output_srt, "SRT"),
        (settings.output_txt, "TXT"),
        (settings.output_vtt, "VTT"),
        (settings.output_ass, "ASS"),
        (settings.output_json, "JSON"),
    ]
    .into_iter()
    .filter_map(|(enabled, name)| enabled.then_some(name))
    .collect::<Vec<_>>()
    .join(" · ");
    let budget_value = format!(
        "{} {}",
        budget.limit,
        if budget.char_based {
            t(L::TR_UNIT_CHARS)
        } else {
            t(L::TR_WORDS)
        }
    );
    let stats = i18n::transcript_size(staged.line_count(), staged.char_count());

    let mut panel = div()
        .id("transcript-inspector")
        .test_support()
        .w(px(layout::DETAIL_PANEL_W))
        .flex_shrink_0()
        .min_h_0()
        .flex()
        .flex_col()
        .gap(px(space::S4))
        .p(px(space::S5))
        .bg(ink.raised)
        .border_1()
        .border_color(ink.border)
        .rounded(px(radius::CARD))
        .overflow_y_scroll()
        .child(
            div()
                .text_size(px(fs::CARD_TITLE))
                .font_weight(FontWeight(600.0))
                .text_color(ink.fg)
                .child(t(L::TR_DETAIL_TITLE)),
        )
        .child(
            div()
                .text_size(px(fs::BODY))
                .font_weight(FontWeight(500.0))
                .text_color(ink.fg)
                .child(task.name.clone()),
        )
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .child(stats),
        )
        .child(inspector_section(t(L::TR_LINE_BUDGET), budget_value, ink))
        .child(inspector_section(t(L::S_FORMATS), formats, ink));

    if over_budget_count > 0 {
        panel = panel.child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .px(px(space::S3))
                .py(px(space::S2))
                .rounded(px(radius::CONTROL))
                .bg(ink.warn_soft)
                .text_size(px(fs::META))
                .text_color(ink.warn)
                .child(Icon::new(IconName::TriangleAlert).small())
                .child(i18n::transcript_over_budget(over_budget_count)),
        );
    }

    panel.child(inspector_actions(app, cx))
}

fn inspector_section(label: &str, value: String, ink: &crate::design::Ink) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(space::S1))
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(label.to_owned()),
        )
        .child(
            div()
                .text_size(px(fs::BODY))
                .text_color(ink.fg)
                .child(value),
        )
}

/// 参考线每一格的像素步长：
/// 中日韩按 1 个全角汉字（`1em`），拉丁语系按 1 个词（`5.5 × 0.5em`），
/// 保证拖动步进与表头读数（N 字 / N 词）一一对应，不会把线卡在汉字中间。
pub(crate) fn guide_unit(char_based: bool) -> f32 {
    if char_based {
        fs::BODY
    } else {
        fs::BODY * 0.5 * LATIN_CHARS_PER_WORD
    }
}

/// 拖动参考线时钉在它顶端附近的读数：绝对定位，不占布局层。
///
/// `anchor` 由 `readout_anchor` 给出，决定挂在线右侧还是翻到左侧贴住线。
fn guide_readout_label(
    text: String,
    anchor: ReadoutAnchor,
    ink: &crate::design::Ink,
) -> impl IntoElement {
    let label = div()
        .id("transcript-guide-readout")
        .test_support()
        .absolute()
        // 表头高约 33px，读数 20px：贴住表头中线，整条都留在表头带内。
        .top(px(space::S1))
        .max_w(px(READOUT_MAX_W))
        .overflow_hidden()
        .whitespace_nowrap()
        .px(px(space::S2))
        .py(px(space::S1))
        .rounded(px(radius::PILL))
        .bg(ink.raised)
        .border_1()
        .border_color(ink.border)
        .text_size(px(fs::META))
        .text_color(ink.fg)
        .font_features(crate::design::tabular());
    let label = match anchor {
        ReadoutAnchor::After(left) => label.left(px(left)),
        ReadoutAnchor::Before(right) => label.right(px(right)),
    };
    label
        // 一个可读节点：读屏读到的是“18 字 · 7 行超长”，
        // 而不是被拆开的数字与单位。
        .aria_label(text.clone())
        .child(text)
        .with_animation(
            ElementId::Name("guide-readout-in".into()),
            motion::enter(motion::DUR_MICRO),
            |this, p| this.opacity(p),
        )
}

fn header(ink: &crate::design::Ink, readout: Option<impl IntoElement>) -> Div {
    let head = div()
        .relative()
        .flex()
        .items_center()
        .gap(px(space::S4))
        .pl(px(space::S4))
        .pr(px(size::SCROLLBAR_GUTTER + space::S1))
        .py(px(space::S2))
        .border_b_1()
        .border_color(ink.border)
        .bg(ink.raised)
        .child(
            div()
                .w(px(32.0))
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(t(L::TR_COL_INDEX)),
        );
    head.child(
        div()
            .flex_1()
            .min_w_0()
            .text_size(px(fs::META))
            .text_color(ink.faint)
            .child(t(L::TR_COL_TEXT)),
    )
    .child(
        div()
            .w(px(56.0))
            .flex()
            .justify_end()
            .text_size(px(fs::META))
            .text_color(ink.faint)
            .child(t(L::TR_COL_CHARS)),
    )
    // 读数画在表头带里：它永远在行 1 之上，不会盖住正文。
    .children(readout)
}

fn empty_state(
    app: &OneAsrApp,
    cx: &mut Context<OneAsrApp>,
    task_id: Option<String>,
) -> AnyElement {
    let ink = ink(cx);
    let has_task = task_id.is_some();
    let mut actions = div().flex().items_center().gap(px(space::S2));
    if let Some(id) = task_id {
        actions = actions.child(
            btn::secondary("tr-pick")
                .icon(IconName::FileText)
                .label(t(L::TR_PICK))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.pick_transcript(&id, cx);
                })),
        );
    } else {
        actions = actions.child(
            btn::secondary("tr-go-queue")
                .icon(IconName::ArrowLeft)
                .label(t(L::GUIDE_GO_QUEUE))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.go_to_queue(cx))),
        );
    }

    let mut card = crate::ui::empty_card(
        &ink,
        "tr-empty-title",
        IconName::FileText,
        if has_task {
            t(L::TR_NONE_ROW)
        } else {
            t(L::TR_NO_TASK_EMPTY)
        },
        if has_task {
            t(L::TR_PAIR_HINT)
        } else {
            t(L::TR_NO_TASK_EMPTY_HINT)
        },
        actions.into_any_element(),
    );

    if !has_task {
        let pickers: Vec<AnyElement> = app
            .tasks()
            .iter()
            .take(4)
            .map(|task| {
                let id = task.id.clone();
                let ext = task.path.extension().and_then(|e| e.to_str()).unwrap_or("");
                let icon = if oneasr_core::media::is_video_ext(ext) {
                    IconName::Video
                } else {
                    IconName::AudioLines
                };
                div()
                    .id(format!("tr-pick-{id}"))
                    .test_support()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .px(px(space::S2))
                    .py(px(space::S1))
                    .rounded(px(radius::CONTROL))
                    .hover(|s| s.bg(ink.hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.select(&id, cx);
                    }))
                    .child(Icon::new(icon).small().text_color(ink.muted))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(fs::BODY))
                            .text_color(ink.fg)
                            .child(task.name.clone()),
                    )
                    .child(
                        Icon::new(IconName::ChevronRight)
                            .size(px(12.0))
                            .text_color(ink.faint),
                    )
                    .into_any_element()
            })
            .collect();
        if !pickers.is_empty() {
            card = card.child(
                div()
                    .id("transcript-pickers")
                    .test_support()
                    .w_full()
                    .mt(px(space::S3))
                    .border_t_1()
                    .border_color(ink.border)
                    .pt(px(space::S3))
                    .flex()
                    .flex_col()
                    .gap(px(space::S1))
                    .children(pickers),
            );
        }
    }

    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .p(px(space::S4))
        .child(card)
        .into_any_element()
}

#[cfg(test)]
mod tests {

    use super::{
        ReadoutAnchor, clamped_guide_offset, guide_offset, guide_unit, line_exceeds_budget,
        readout_anchor, snapped_guide_offset,
    };
    use crate::design::tokens::{fs, space};

    #[test]
    fn over_budget_uses_characters_for_cjk_and_words_for_latin() {
        let zh = oneasr_core::sentence_boundary::subtitle_line_budget("standard", "zh");
        let en = oneasr_core::sentence_boundary::subtitle_line_budget("standard", "en");

        assert!(!line_exceeds_budget(
            "一二三四五六七八九十一二三四五六七八九十一",
            zh
        ));
        assert!(line_exceeds_budget(
            "一二三四五六七八九十一二三四五六七八九十一二三",
            zh
        ));
        assert!(!line_exceeds_budget(
            "one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen",
            en
        ));
        assert!(line_exceeds_budget(
            "one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen",
            en
        ));
    }

    #[test]
    fn guide_defaults_track_the_subtitle_length_budget() {
        assert_eq!(guide_offset(22.0, true), 22.0 * fs::BODY);
        assert_eq!(guide_offset(16.0, true), 16.0 * fs::BODY);

        assert_eq!(guide_offset(88.0, false), 88.0 * fs::BODY * 0.5);
    }

    #[test]
    fn guide_unit_matches_the_default_offsets_step() {
        assert_eq!(guide_unit(true), fs::BODY, "中日韩 1em（1 字）");
        assert_eq!(
            guide_unit(false),
            fs::BODY * 0.5 * super::LATIN_CHARS_PER_WORD,
            "拉丁 1 词（5.5 × 0.5em）"
        );

        assert_eq!(guide_offset(1.0, true), guide_unit(true));
        assert_eq!(guide_offset(22.0, true), 22.0 * guide_unit(true));
        // 英文标准预设 16 词 = 88 半角字符，除以 1 词步长正好还原成 16 词。
        assert_eq!(guide_offset(88.0, false), 16.0 * guide_unit(false));
    }

    #[test]
    fn budget_follows_actual_script_when_task_language_mismatches() {
        use crate::app::task::StagedTranscript;
        use oneasr_core::transcript::{Transcript, TranscriptKind};

        let zh_staged = StagedTranscript::from_core(
            &Transcript {
                text: "预计投资总额达到375亿。\n自2011年转型以来，华谊".into(),
                kind: TranscriptKind::Plain,
                original: String::new(),
                encoding: None,
            },
            None,
        );
        // 任务语言为 auto 或 en 但实际文稿是中文时，必须按字计，不能按词算成 0 行超长。
        for lang in ["auto", "en"] {
            let b = super::budget_for_transcript("standard", lang, &zh_staged);
            assert!(b.char_based, "lang={lang} 下中文文稿必须按字计");
            assert_eq!(b.limit, 22);
        }

        let en_staged = StagedTranscript::from_core(
            &Transcript {
                text: "This is an English subtitle line with enough words.".into(),
                kind: TranscriptKind::Plain,
                original: String::new(),
                encoding: None,
            },
            None,
        );
        let b = super::budget_for_transcript("standard", "zh", &en_staged);
        assert!(!b.char_based, "英文文稿应按词计");
        assert_eq!(b.limit, 16);
    }

    #[test]
    fn dragging_snaps_to_whole_characters() {
        let unit = fs::BODY;
        assert_eq!(snapped_guide_offset(308.0, unit), 308.0, "整格不动");
        assert_eq!(snapped_guide_offset(303.0, unit), 308.0, "差半个字吸到格上");
        assert_eq!(snapped_guide_offset(297.0, unit), 294.0, "往前吸一格");

        assert_eq!(snapped_guide_offset(104.0, 7.0), 105.0);
    }

    #[test]
    fn snapping_keeps_the_guide_inside_the_text_column() {
        let unit = fs::BODY;
        // 允许一直拖到最左边缘（0 字 / 0 词），不再卡在 3 格。
        assert_eq!(snapped_guide_offset(-10_000.0, unit), 0.0);
        assert_eq!(snapped_guide_offset(0.0, unit), 0.0);
        assert_eq!(snapped_guide_offset(unit, unit), unit);
        assert_eq!(snapped_guide_offset(10_000.0, unit), unit * 160.0);
        assert_eq!(snapped_guide_offset(-10_000.0, 0.0), 0.0);
    }

    #[test]
    fn a_narrower_card_pulls_the_guide_back_inside() {
        let unit = fs::BODY;
        // 900 px 的正文放得下 700 px 的偏移（700 + 64 + 16 < 900）。
        assert_eq!(clamped_guide_offset(700.0, unit, 900.0), 700.0);
        // 窗口变窄到 400 px：必须收回到正文右边缘以内。
        let pulled = clamped_guide_offset(700.0, unit, 400.0);
        assert_eq!(pulled, 400.0 - super::TEXT_COLUMN_LEFT - space::S4);
        assert!(pulled < 700.0);
        // 左端允许贴到 0，不会强推到 3 格。
        assert_eq!(clamped_guide_offset(0.0, unit, 10.0), 0.0);
        assert_eq!(clamped_guide_offset(-20.0, unit, 900.0), 0.0);
        // 宽度还没测到：不猜，保留原值（首帧不能把线突然拽回起点）。
        assert_eq!(clamped_guide_offset(700.0, unit, 0.0), 700.0);
    }

    #[test]
    fn the_readout_flips_left_and_hugs_the_line() {
        let content = 900.0;
        let gap = super::GUIDE_GRAB_PX * 2.0 + space::S1;
        let line = super::TEXT_COLUMN_LEFT + 100.0;

        // 线靠左：读数照旧挂在线的右侧，左边缘留出 gap。
        assert_eq!(
            readout_anchor(100.0, content),
            ReadoutAnchor::After(line + gap)
        );

        // 线靠右：右侧放不下预留宽度 → 翻到线左侧，**右边缘**贴着线。
        match readout_anchor(700.0, content) {
            ReadoutAnchor::Before(right) => {
                let readout_right = content - right;
                assert!(
                    (readout_right - (super::TEXT_COLUMN_LEFT + 700.0 - gap)).abs() < 1e-3,
                    "翻边后读数的右边缘必须贴着线：{readout_right}"
                );
            }
            other => panic!("靠右时必须翻到线的左侧，实际 {other:?}"),
        }

        // 线被拖到文稿之外（吸附上限远大于卡片宽度）：贴住右边界。
        assert_eq!(readout_anchor(9_000.0, content), ReadoutAnchor::Before(0.0));

        // 不变式：任何位置、任何宽度，读数都不会被推到右边界之外。
        for guide in [-50.0, 0.0, 100.0, 700.0, 9_000.0] {
            for content in [400.0, 800.0] {
                if let ReadoutAnchor::Before(right) = readout_anchor(guide, content) {
                    assert!(
                        right >= 0.0,
                        "guide={guide} content={content} → right={right}"
                    );
                }
            }
        }
    }
}

//! 队列屏幕：行、空态、行内动作。
//!
//! 视觉来自 `docs/design/screens.md` §3；控件用 gpui-kit 原版（`Button` / `Tag` / `Icon`）。

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::button::{Toggle, ToggleVariants};
use gpui_kit::component::hover_card::HoverCard;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{Disableable, Icon, Sizable, Size};
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::app::task::{Task, TaskStatus};
use crate::design::tokens::{fs, radius, size, space};
use crate::design::{Ink, ink};
use crate::i18n::{self, L, t};

pub fn render(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> impl IntoElement {
    let ink = ink(cx);
    if app.tasks.is_empty() {
        return empty_state(&ink, cx).into_any_element();
    }

    let mut list = div()
        .id("queue-list")
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .overflow_y_scroll()
        // 列表占满下方整块：与操作区之间只有一条分隔线，不再套一层带边距的卡片。
        .border_t_1()
        .border_color(ink.border)
        .bg(ink.surface);

    for task in &app.tasks {
        list = list.child(row(app, task, cx));
    }

    list.into_any_element()
}

/// 空态：用一档底色把"这里还没有内容"说出来，不套虚线框。
///
/// 虚线框把空态读成一个"待填的容器"，用户明确不喜欢；现在是整块地面降一档
/// （raised），中间只有一句大号事实与一句做法，字级用 SECTION / BODY 两档拉开。
fn empty_state(ink: &Ink, cx: &mut Context<OneAsrApp>) -> Div {
    div()
        .flex_1()
        .h_full()
        .min_h_0()
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(space::S2))
                .child(
                    Icon::new(IconName::AudioLines)
                        .with_size(Size::Large)
                        .text_color(ink.faint),
                )
                .child(
                    div()
                        .text_size(px(fs::SECTION))
                        .font_weight(FontWeight(600.0))
                        .text_color(ink.fg)
                        .child(t(L::QUEUE_EMPTY)),
                )
                .child(
                    div()
                        .text_size(px(fs::BODY))
                        .text_color(ink.muted)
                        .child(t(L::QUEUE_EMPTY_HINT)),
                )
                // 第一动作放在数据将出现的位置：视线在空态中央，按钮就别只待在右上角。
                .child(
                    Button::new("queue-empty-add")
                        .secondary()
                        .icon(IconName::Plus)
                        .label(t(L::QUEUE_ADD))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.pick_files(cx))),
                ),
        )
}

fn row(app: &OneAsrApp, task: &Task, cx: &mut Context<OneAsrApp>) -> impl IntoElement {
    let ink = ink(cx);
    let selected = app.selected.as_deref() == Some(task.id.as_str());
    let bg = if selected {
        ink.accent_soft
    } else {
        ink.surface
    };
    let id = task.id.clone();

    let icon = if oneasr_core::media::is_video_ext(&task.format) {
        IconName::Video
    } else {
        IconName::AudioLines
    };

    let row = div()
        .id(ElementId::Name(format!("row-{}", task.id).into()))
        .h(px(size::ROW_2))
        .w_full()
        .flex()
        .items_center()
        .gap(px(space::S3))
        .px(px(space::S4))
        .border_b_1()
        .border_color(ink.border)
        .bg(bg)
        .cursor_pointer()
        // 无障碍：一行在 UIA 里就是一个可选中项，名字给出文件名与状态。
        .role(Role::ListItem)
        .aria_label(format!("{} · {}", task.name, status_label(task.status)))
        .accessibility_id(format!("task-{}", task.id))
        .aria_selected(selected)
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.select(&id, cx)))
        // 媒体类型方块：形状区分音频/视频，不用彩色图标底
        .child(
            div()
                .w(px(40.0))
                .h(px(40.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(radius::CONTROL))
                .bg(ink.raised)
                .child(Icon::new(icon).small().text_color(ink.muted)),
        )
        // 身份列：文件名 + 第二行事实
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
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(task.name.clone()),
                )
                // 第二行只写**事实**：大小与时长（跑起来时补一个百分比）；
                // 完成后补总用时，悬停看每阶段（契约 #7 / #17）。
                // 状态由右侧那个胶囊负责 —— 同一句话在一行里出现两次，
                // 读的人会以为它们是两件事。
                .child(row_facts(app, task, &ink)),
        )
        // 三段语义分开摆：可改的参数 / 只读的状态 / 能点的动作。
        // 原来六种控件平铺成一条，读的人分不出哪个是输入、哪个是结果。
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .child(language_chip(task, cx))
                .child(vocal_chip(app, task, cx))
                .child(hotword_chip(app, task, cx)),
        )
        .child(group_divider(&ink))
        .child(status_tag(task, &ink))
        .child(group_divider(&ink))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S2))
                // 文稿入口：有文稿时进文稿屏，没挂时直接开文件对话框。
                .child(transcript_button(app, task, cx))
                // 运行 / 停止：整个产品最主要的一个动作，永远可见。
                .child(run_button(task, cx))
                // 打开所在目录、删除收在 ⋯ 里，不再各占一个常驻按钮。
                .child(more_menu(task, cx)),
        );

    // 主题里 `raised` 与 `accent_soft` 恰好是同一个 secondary 值：悬停若也用它，
    // 鼠标划过哪一行看起来都像"被选中"。非选中行悬停只降一档到页面地面色。
    let row = if selected {
        row
    } else {
        row.hover(|s| s.bg(ink.bg))
    };
    // 行到达：140ms 淡入（EASE_OUT）。oneshot + 稳定 id = 只在这一行第一次出现时播；
    // 系统开了「减少动态效果」时 `with_animation` 会直接给终态，不排帧。
    row.with_animation(
        ElementId::Name(format!("row-enter-{}", task.id).into()),
        crate::design::motion::enter(crate::design::motion::DUR_ROW_ENTER),
        |this, p| this.opacity(p),
    )
}

/// 行第二行：大小 / 时长 / 进度，完成后补总用时；有阶段明细时悬停展开。
///
/// 明细卡用原版 `HoverCard`，不自画浮层：位置、键盘可访问性与“减少动态效果”
/// 由组件统一处理。没明细时就是一个普通文本，不包一层空浮层。
fn row_facts(app: &OneAsrApp, task: &Task, ink: &Ink) -> AnyElement {
    // 失败的行先说**原因**：状态胶囊只说“失败”，不说为什么（契约 #27）。
    // 文案可能很长：行内单行裁切，悬停看全文 + 重试提示。
    if task.status == TaskStatus::Error {
        let reason = task
            .error
            .clone()
            .unwrap_or_else(|| t(L::TASK_FAILED).to_owned());
        return HoverCard::new(ElementId::Name(format!("error-{}", task.id).into()))
            .trigger(
                div()
                    .text_size(px(fs::META))
                    .text_color(ink.danger)
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(reason.clone()),
            )
            .child(
                div()
                    .max_w(px(360.0))
                    .flex()
                    .flex_col()
                    .gap(px(space::S1))
                    .child(
                        div()
                            .text_size(px(fs::META))
                            .text_color(ink.fg)
                            .child(reason),
                    )
                    .child(
                        div()
                            .text_size(px(fs::META))
                            .text_color(ink.muted)
                            .child(t(L::TASK_RETRY_HINT)),
                    ),
            )
            .into_any_element();
    }
    let facts = match task.status {
        TaskStatus::Processing => match app.progress.as_ref() {
            Some((pct, label)) => format!("{label} · {pct}%"),
            None => t(L::TASK_RUNNING).to_owned(),
        },
        _ => format!("{} · {}", task.size_label(), task.duration.label()),
    };
    let Some(timing) = task.timing.as_ref().filter(|t| !t.stages.is_empty()) else {
        return div()
            .text_size(px(fs::META))
            .text_color(ink.faint)
            .child(facts)
            .into_any_element();
    };

    let total = timing.total_label();
    let rows = timing.stage_rows();
    let trigger = format!("{facts} · {}", i18n::elapsed(&total));
    HoverCard::new(ElementId::Name(format!("timing-{}", task.id).into()))
        .trigger(
            div()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(trigger),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(space::S1))
                .p(px(space::S3))
                .child(
                    div()
                        .text_size(px(fs::META))
                        .font_weight(FontWeight(600.0))
                        .text_color(ink.fg)
                        .child(format!("{} · {total}", t(L::TASK_TIMING))),
                )
                .children(rows.into_iter().map(|row| {
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .child(row)
                })),
        )
        .into_any_element()
}

/// 行尾的「⋯」菜单：低频动作一次展开，不再各占一个常驻按钮。
///
/// 菜单里的 handler 用 `cx.listener` 预先造好再包进 `Rc`：下拉的 builder 是
/// `Fn`（菜单每次关掉再开会重跑），handler 因此不能按值搬进闭包。
fn more_menu(task: &Task, cx: &mut Context<OneAsrApp>) -> impl IntoElement {
    let open_path = task.path.clone();
    let remove_id = task.id.clone();
    let output_id = task.id.clone();
    let reveal_id = task.id.clone();
    let copy_err_id = task.id.clone();
    let apply_id = task.id.clone();
    let on_open: MenuHandler = Rc::new(cx.listener(move |_, _: &ClickEvent, _, _| {
        let _ = crate::shell::open_containing_folder(&open_path);
    }));
    let on_output: MenuHandler = Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
        this.open_task_output(&output_id, cx);
    }));
    let on_apply: MenuHandler = Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
        this.apply_task_to_all(&apply_id, cx);
    }));
    let on_reveal: MenuHandler = Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
        this.reveal_task_output(&reveal_id, cx);
    }));
    let on_copy_err: MenuHandler = Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
        this.copy_task_error(&copy_err_id, cx);
    }));
    let on_remove: MenuHandler = Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
        this.remove_task(&remove_id, cx);
    }));

    Button::new(ElementId::Name(format!("more-{}", task.id).into()))
        .ghost()
        .small()
        .icon(IconName::Ellipsis)
        .accessibility_label(t(L::TASK_MORE))
        .tooltip(t(L::TASK_MORE))
        .dropdown_menu(move |menu, _, _| {
            let open = on_open.clone();
            let output = on_output.clone();
            let reveal = on_reveal.clone();
            let copy_err = on_copy_err.clone();
            let apply = on_apply.clone();
            let remove = on_remove.clone();
            menu.item(
                PopupMenuItem::new(t(L::TASK_OPEN_DIR))
                    .icon(IconName::Folder)
                    .on_click(move |e, w, cx| (*open)(e, w, cx)),
            )
            .item(
                PopupMenuItem::new(t(L::TASK_OPEN_OUTPUT))
                    .on_click(move |e, w, cx| (*output)(e, w, cx)),
            )
            .item(
                PopupMenuItem::new(t(L::TASK_OPEN_OUTPUT_DIR))
                    .on_click(move |e, w, cx| (*reveal)(e, w, cx)),
            )
            .item(
                PopupMenuItem::new(t(L::TASK_COPY_ERROR))
                    .on_click(move |e, w, cx| (*copy_err)(e, w, cx)),
            )
            .separator()
            .item(
                PopupMenuItem::new(t(L::TASK_APPLY_ALL))
                    .on_click(move |e, w, cx| (*apply)(e, w, cx)),
            )
            .separator()
            .item(
                PopupMenuItem::new(t(L::TASK_REMOVE))
                    .icon(IconName::Trash)
                    .on_click(move |e, w, cx| (*remove)(e, w, cx)),
            )
        })
}

/// 下拉菜单项的点击处理器（`cx.listener` 产出的闭包类型无法写全，统一别名）。
type MenuHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

fn status_label(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::Pending => t(L::TASK_PENDING),
        TaskStatus::Queued => t(L::TASK_QUEUED),
        TaskStatus::Processing => t(L::TASK_RUNNING),
        TaskStatus::Done => t(L::TASK_DONE),
        TaskStatus::Error => t(L::TASK_FAILED),
    }
}

/// 状态胶囊：各自浅底 + 一圈 1px `control` 描边。
///
/// 选中行的底色是 `accent_soft`，跟「待处理」（原 `Tag::secondary()`）和
/// 「进行中」的胶囊底完全同色 —— 不加边就等于把它们擦掉了。描边比换底色
/// 稳妥：状态语义（绿/红/青）保持不变，选中行也仍是设计文档里的浅青。
fn status_tag(task: &Task, ink: &Ink) -> Tag {
    let edge = ink.control;
    // 状态是**只读**的：给它一个 6px 形状点，与两侧可点的 chip / 按钮区分开，
    // 也满足"颜色不是唯一通道"——文字 + 形状 + 颜色三重表达。
    let dot = match task.status {
        TaskStatus::Done => ink.success,
        TaskStatus::Error => ink.danger,
        TaskStatus::Processing => ink.accent,
        _ => ink.faint,
    };
    let body = || {
        div()
            .flex()
            .items_center()
            .gap(px(space::S1))
            .child(div().size(px(6.0)).rounded_full().bg(dot))
            .child(status_label(task.status))
    };
    match task.status {
        TaskStatus::Pending => Tag::custom(ink.surface, ink.muted, edge).child(body()),
        TaskStatus::Queued => Tag::custom(ink.raised, ink.muted, edge).child(body()),
        // 进行中是"浅调 + 墨色"，不是实心色块：一屏里实心只留给主操作。
        TaskStatus::Processing => Tag::custom(ink.accent_soft, ink.accent_fg, edge).child(body()),
        // 成功/失败也用"浅底 + 深墨"，不用实心色块。
        TaskStatus::Done => Tag::custom(ink.success_soft, ink.success, edge).child(body()),
        TaskStatus::Error => Tag::custom(ink.danger_soft, ink.danger, edge).child(body()),
    }
}

/// 三段之间的 1px 竖线：分组靠结构，不靠多套颜色。
fn group_divider(ink: &Ink) -> Div {
    div().w(px(1.0)).h(px(20.0)).flex_shrink_0().bg(ink.border)
}

/// 行尾的运行 / 停止按钮。
fn run_button(task: &Task, cx: &mut Context<OneAsrApp>) -> impl IntoElement {
    let id = task.id.clone();
    match task.status {
        TaskStatus::Processing | TaskStatus::Queued => {
            Button::new(ElementId::Name(format!("stop-{}", task.id).into()))
                .ghost()
                .small()
                .icon(IconName::Square)
                .accessibility_label(t(L::TASK_STOP))
                .tooltip(t(L::TASK_STOP))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.stop_task(&id, cx);
                }))
                .into_any_element()
        }
        _ => {
            let id = task.id.clone();
            Button::new(ElementId::Name(format!("run-{}", task.id).into()))
                .secondary()
                .small()
                .icon(IconName::Play)
                .accessibility_label(t(L::TASK_START))
                .tooltip(t(L::TASK_START_THIS))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.start_task(&id, cx);
                }))
                .into_any_element()
        }
    }
}

/// 语言 chip：一次点开、一次选中 11 种语言之一。
///
/// 原来点一下轮换到下一个：选第 11 种最坏要点 10 次，而且看不到候选全貌。
/// 现在用原版下拉，当前项打勾，键盘也能操作（菜单本身有焦点与方向键）。
fn language_chip(task: &Task, cx: &mut Context<OneAsrApp>) -> impl IntoElement {
    let langs = oneasr_core::lang::SOURCE_LANGUAGES;
    let current = langs
        .iter()
        .position(|l| l.id == task.language)
        .unwrap_or(0);
    let locked = task.status.locks_row_actions();
    let id = task.id.clone();
    let name = i18n::queue_language(langs[current].label);

    // builder 是 `Fn`（菜单每次关掉再开会重跑），handler 只能按引用反复取用。
    let handlers: Vec<MenuHandler> = langs
        .iter()
        .map(|l| {
            let lang = l.id;
            let task_id = id.clone();
            Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.set_language(&task_id, lang, cx);
            })) as MenuHandler
        })
        .collect();
    let items: Vec<(&'static str, bool)> = langs
        .iter()
        .map(|l| (l.label, l.id == task.language))
        .collect();

    Button::new(ElementId::Name(format!("lang-{}", task.id).into()))
        .outline()
        .small()
        .icon(IconName::Languages)
        .label(langs[current].short)
        .accessibility_label(name.clone())
        .tooltip(name)
        .disabled(locked)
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

/// 人声分离 chip：原版 Toggle 的选中态就是"开"。
///
/// 未装 Demucs 权重时**只锁“打开”**：已经打开的仍可关掉，否则用户会被困在一个
/// 跑不起来的开关上（契约 #9 要的是“禁用并说明原因”，不是不给退路）。
fn vocal_chip(app: &OneAsrApp, task: &Task, cx: &mut Context<OneAsrApp>) -> impl IntoElement {
    let ink = crate::design::ink(cx);
    let locked = task.status.locks_row_actions();
    let blocker = app.demucs_blocker();
    let tooltip = match blocker.as_deref() {
        Some(reason) if !task.vocal_separation => i18n::separation_unavailable(reason),
        _ => i18n::separation_tooltip(task.vocal_separation).to_owned(),
    };
    let id = task.id.clone();
    Toggle::new(ElementId::Name(format!("vocal-{}", task.id).into()))
        .outline()
        .tooltip(tooltip)
        .child(chip_body(IconName::AudioWaveform, t(L::SEP_ON), &ink))
        .checked(task.vocal_separation)
        .disabled(locked || (blocker.is_some() && !task.vocal_separation))
        .on_click(cx.listener(move |this, on: &bool, _, cx| {
            this.set_vocal_separation(&id, *on, cx);
        }))
}

/// 每行热词组（契约 #10）：只在中文 / 英文行出现（core 的 `supports_hotwords`
/// 是唯一判据）。换到其它语言时 `set_language` 已把绑定清掉，这里不再自己判断一次。
///
/// 组名可长可短：chip 上截到 10 个字符，完整名字放悬停提示；列表本身由菜单
/// 承担，不在行里再摆一个下拉框。
fn hotword_chip(app: &OneAsrApp, task: &Task, cx: &mut Context<OneAsrApp>) -> AnyElement {
    if !oneasr_core::lang::supports_hotwords(&task.language) {
        return div().into_any_element();
    }
    let lang = oneasr_core::i18n::ui_lang();
    let current = task.hotword_group.clone();
    let current_name = current.as_ref().and_then(|id| app.hotwords.label(id, lang));
    let label = i18n::chip_truncate(current_name.as_deref().unwrap_or(t(L::HW_CHIP)), 10);
    let tooltip = match &current_name {
        Some(name) => format!("{} · {name}", t(L::HW_CHIP_TOOLTIP)),
        None => t(L::HW_CHIP_TOOLTIP).to_owned(),
    };
    let options = app.hotwords.menu_options(lang);
    let items: Vec<(String, bool)> = options
        .iter()
        .map(|(id, name)| (name.clone(), current.as_deref() == Some(id.as_str())))
        .collect();
    let id = task.id.clone();
    let handlers: Vec<MenuHandler> = options
        .iter()
        .map(|(gid, _)| {
            let gid = gid.clone();
            let task_id = id.clone();
            Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.set_hotword_group(&task_id, Some(gid.clone()), cx);
            })) as MenuHandler
        })
        .collect();
    let clear_id = task.id.clone();
    let on_clear: MenuHandler = Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
        this.set_hotword_group(&clear_id, None, cx);
    }));
    let checked_none = current.is_none();

    Button::new(ElementId::Name(format!("hw-{}", task.id).into()))
        .outline()
        .small()
        .icon(IconName::Tags)
        .label(label)
        .accessibility_label(tooltip.clone())
        .tooltip(tooltip)
        .disabled(task.status.locks_row_actions())
        .dropdown_menu(move |menu, _, _| {
            let clear = on_clear.clone();
            let mut menu = menu.item(
                PopupMenuItem::new(t(L::HW_CHIP_NONE))
                    .checked(checked_none)
                    .on_click(move |e, w, cx| (*clear)(e, w, cx)),
            );
            for (ix, (name, checked)) in items.iter().enumerate() {
                let handler = handlers[ix].clone();
                menu = menu.item(
                    PopupMenuItem::new(name.clone())
                        .checked(*checked)
                        .on_click(move |e, w, cx| (*handler)(e, w, cx)),
                );
            }
            menu
        })
        .into_any_element()
}

/// chip 的内部布局：图标 + 4px + 文字，统一 12px、次要色。
fn chip_body(icon: IconName, label: &'static str, ink: &Ink) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(space::S1))
        .child(Icon::new(icon).small().text_color(ink.muted))
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.fg)
                .child(label),
        )
}

/// 行内的文稿入口：把"这一行有没有文稿"变成看得见的状态。
///
/// 交互约定（两屏由此关联）：
/// - 没文稿：灰色 + 图标，点击 = 选文件挂上；挂上后原地变 accent 浅底。
/// - 有文稿：accent 浅底，点击 = 直接打开文稿屏并选中这一行（不是再弹一次选择器）。
/// - 运行中：禁用（文稿是本次运行的输入，改不得）。
fn transcript_button(
    app: &OneAsrApp,
    task: &Task,
    cx: &mut Context<OneAsrApp>,
) -> impl IntoElement {
    let ink = ink(cx);
    let attached = task.transcript.is_some();
    let locked = task.status.locks_transcript_actions();
    let id = task.id.clone();
    let bg = if attached {
        ink.accent_soft
    } else {
        ink.surface
    };
    let fg = if attached { ink.accent_fg } else { ink.muted };
    let lines = task
        .transcript
        .as_ref()
        .map(|t| t.line_count())
        .unwrap_or_default();
    let label = if attached {
        i18n::script_lines(lines)
    } else {
        t(L::SCRIPT_ATTACH).to_owned()
    };

    let _ = app;
    Button::new(ElementId::Name(format!("tr-{}", task.id).into()))
        .small()
        .icon(IconName::FileText)
        .label(label)
        .disabled(locked)
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.open_transcript_for(&id, cx);
        }))
        .text_color(fg)
        .bg(bg)
        // 与状态胶囊同一条规矩：压在浅青选中行上，浅底按钮也要有轮廓。
        .border_1()
        .border_color(ink.control)
}

/// 队列顶条左侧：一句话事实（任务数 / 状态分布）。
pub fn context(app: &OneAsrApp, cx: &App) -> AnyElement {
    // 空态画布中央已经说了「还没有任务」，顶条与状态栏不再重复第三遍。
    if app.tasks.is_empty() {
        return div().into_any_element();
    }
    let ink = ink(cx);
    div()
        .text_size(px(fs::BODY))
        .text_color(ink.muted)
        .child(app.queue_summary())
        .into_any_element()
}

/// 队列顶条右侧：全部开始 / 清空 / 添加（一屏只有一个实心主按钮）。
pub fn actions(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let has_tasks = !app.tasks.is_empty();
    let mut row = div().flex().items_center().gap(px(space::S2));
    if has_tasks {
        row = row.child(
            Button::new("start-all")
                .secondary()
                .icon(IconName::Play)
                .label(t(L::QUEUE_START_ALL))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.start_all(cx))),
        );
        // 有任务在跑 / 排队时给一个「全部停止」入口（契约 #22）：不用等着去点某一行。
        if app
            .tasks
            .iter()
            .any(|t| matches!(t.status, TaskStatus::Processing | TaskStatus::Queued))
        {
            row = row.child(
                Button::new("stop-all")
                    .ghost()
                    .icon(IconName::Square)
                    .label(t(L::QUEUE_STOP_ALL))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.stop_all(cx))),
            );
        }
        row = row.child(
            Button::new("clear-all")
                .ghost()
                .icon(IconName::Trash)
                .label(t(L::QUEUE_CLEAR))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.clear_all(cx))),
        );
    }
    row.child(
        Button::new("add-media")
            .primary()
            .icon(IconName::Plus)
            .label(t(L::QUEUE_ADD))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.pick_files(cx))),
    )
    .into_any_element()
}

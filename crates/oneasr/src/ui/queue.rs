//! 队列屏幕：行、空态、行内动作。
//!
//! 视觉来自 `docs/design/screens.md` §3；控件用 gpui-kit 原版（`Button` / `Tag` / `Icon`）。

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::{Scrollbar, v_virtual_list};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::hover_card::HoverCard;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::{Disableable, Icon, Sizable, Size as CompSize};
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::app::task::{Task, TaskStatus};
use crate::design::tokens::{fs, radius, size, space};
use crate::design::{Ink, ink};
use crate::i18n::{self, L, t};
use crate::ui::btn;

pub fn render(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> impl IntoElement {
    let ink = ink(cx);
    if app.tasks.is_empty() {
        return empty_state(&ink, cx).into_any_element();
    }

    // 队列是唯一可能上千行的列表：用虚拟列表，只为可见范围建行。
    // 行高统一 56px，item_sizes 只填长度，不逐行量。
    let item_sizes: Rc<Vec<Size<Pixels>>> = Rc::new(
        (0..app.tasks.len())
            .map(|_| size(px(0.0), px(size::ROW_2)))
            .collect(),
    );
    let list = div()
        .id("queue-list-wrap")
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        // 点列表空白处取消选中；行自己的点击会先 stop_propagation。
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.clear_selection(cx)))
        // 列表占满下方整块：与操作区之间只有一条分隔线，不再套一层带边距的卡片。
        .border_t_1()
        .border_color(ink.border)
        .bg(ink.surface)
        .child(
            v_virtual_list(
                cx.entity(),
                "queue-list",
                item_sizes,
                |app, range, _window, cx| {
                    let mut rows = Vec::with_capacity(range.len());
                    for ix in range {
                        if let Some(task) = app.tasks.get(ix) {
                            rows.push(row(app, task, cx).into_any_element());
                        }
                    }
                    rows
                },
            )
            .track_scroll(&app.queue_scroll),
        )
        .child(Scrollbar::vertical(&app.queue_scroll));

    let banner = app.start_blocker().map(|reason| {
        let short = if crate::i18n::is_model_reason(&reason) {
            i18n::engine_reason(&reason).to_owned()
        } else {
            reason.clone()
        };
        div()
            .id("queue-blocked")
            .w_full()
            .px(px(space::S4))
            .py(px(space::S2))
            .flex()
            .items_center()
            .gap(px(space::S2))
            .bg(ink.warn_soft)
            .border_b_1()
            .border_color(ink.border)
            .text_size(px(fs::META))
            .text_color(ink.warn)
            .child(
                Icon::new(IconName::TriangleAlert)
                    .small()
                    .text_color(ink.warn),
            )
            .child(div().flex_1().min_w_0().child(i18n::queue_blocked(&short)))
            .child(
                btn::ghost("queue-blocked-settings")
                    .small()
                    .label(t(L::GUIDE_GO_SETTINGS))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.open_settings_models(window, cx);
                    })),
            )
    });

    if let Some(banner) = banner {
        return div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .child(banner)
            .child(list)
            .into_any_element();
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
                .w_full()
                .max_w(px(560.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(space::S3))
                .child(
                    Icon::new(IconName::AudioLines)
                        .with_size(CompSize::Large)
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
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::S2))
                        .child(
                            btn::primary("queue-empty-add")
                                .icon(IconName::Plus)
                                .label(t(L::QUEUE_ADD))
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.pick_files(cx);
                                })),
                        )
                        .child(
                            btn::ghost("queue-empty-guide")
                                .icon(IconName::Compass)
                                .label(t(L::NAV_GUIDE))
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.go_screen(crate::ui::Screen::Guide, window, cx);
                                })),
                        ),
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
    let status = status_text(task, app);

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
        // 无障碍：一行在 UIA 里就是一个可选中项，名字给出文件名与状态。
        .role(Role::ListItem)
        .aria_label(format!("{} · {status}", task.name))
        .accessibility_id(format!("task-{}", task.id))
        .aria_selected(selected)
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            this.select(&id, cx);
        }))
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
                        .text_ellipsis()
                        .child(task.name.clone()),
                )
                // 第二行：状态 + 事实（大小/时长/进度）。
                // 状态贴着文件名，宽屏下不再出现「名字在左、状态在 1.3k px 外」
                // 的串行；右侧只留可点的参数与动作。
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::S2))
                        .min_w_0()
                        .child(status_tag(&status, task.status, &ink))
                        .child(div().flex_1().min_w_0().child(row_facts(task, &ink))),
                ),
        )
        // 参数与文稿入口放在同一组：语言 / 热词 后移，与「加文稿」
        // 一起成为右侧可点的动作区；中间不再插分隔线。
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S1))
                .child(language_chip(task, cx))
                .child(hotword_chip(app, task, cx))
                // 文稿入口自己占固定宽度（见 transcript_button），
                // 标签只写「文稿 / 加文稿」，行数放 tooltip。
                .child(transcript_button(app, task, cx))
                // 运行 / 停止：整个产品最主要的一个动作，永远可见。
                .child(run_button(app, task, cx))
                // 打开目录、删除直接放在行尾：两个动作都不冷门，藏进「更多」
                // 只会让人多点一次。失败行额外给一个「复制错误」。
                .child(row_actions(task, cx)),
        );

    // 主题里 `raised` 与 `accent_soft` 恰好是同一个 secondary 值：悬停若也用它，
    // 鼠标划过哪一行看起来都像"被选中"。非选中行悬停只降一档到页面地面色。
    let row = if selected {
        row
    } else {
        row.hover(|s| s.bg(ink.hover))
    };
    // 行本身不再做进场：虚拟列表滚动时行会反复挂载/卸载，重播会闪。
    // 到达感由切屏那一次 240ms 淡入承担。
    row
}

/// 行第二行：大小 / 时长 / 进度，完成后补总用时；有阶段明细时悬停展开。
///
/// 明细卡用原版 `HoverCard`，不自画浮层：位置、键盘可访问性与“减少动态效果”
/// 由组件统一处理。没明细时就是一个普通文本，不包一层空浮层。
fn row_facts(task: &Task, ink: &Ink) -> AnyElement {
    // 失败的行先说原因（契约 #27）：状态位只说“失败”，这里说为什么。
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

    let facts = format!("{} · {}", task.size_label(), task.duration.label());
    let Some(timing) = task.timing.as_ref().filter(|t| !t.stages.is_empty()) else {
        return div()
            .text_size(px(fs::META))
            .font_features(crate::design::tabular())
            .text_color(ink.faint)
            .child(facts)
            .into_any_element();
    };

    let total = timing.total_label();
    let speed = crate::app::task::realtime_factor_label(
        task.duration_seconds(),
        timing.total_ms,
        oneasr_core::i18n::ui_lang(),
    );
    let trigger = format!("{facts} · {}", i18n::elapsed(&total));

    // 明细按「阶段 → 用时」两列排：一列名字一列数字，扫的时候不用自己拆字符串。
    let rows: Vec<(String, String)> = timing
        .stages
        .iter()
        .map(|(label, ms)| (label.clone(), oneasr_core::format_process_ms(*ms)))
        .collect();

    HoverCard::new(ElementId::Name(format!("timing-{}", task.id).into()))
        // 贴着触发这段文字的左上角落下来：默认 TopCenter 会把它顶到行上方，
        // 上方放不下时又翻到很远的地方。
        .anchor(Anchor::BottomLeft)
        .open_delay(std::time::Duration::from_millis(120))
        .trigger(
            div()
                .text_size(px(fs::META))
                .font_features(crate::design::tabular())
                .text_color(ink.faint)
                .hover(|style| style.text_color(ink.fg).underline())
                .child(trigger),
        )
        .child(
            div()
                .id(ElementId::Name(format!("timing-card-{}", task.id).into()))
                .w(px(260.0))
                .flex()
                .flex_col()
                .gap(px(space::S2))
                .p(px(space::S4))
                .rounded(px(radius::CARD))
                .bg(ink.surface)
                .border_1()
                .border_color(ink.border)
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .justify_between()
                        .gap(px(space::S2))
                        .child(
                            div()
                                .text_size(px(fs::BODY))
                                .font_weight(FontWeight(600.0))
                                .text_color(ink.fg)
                                .child(t(L::TASK_TIMING)),
                        )
                        .child(
                            div()
                                .text_size(px(fs::BODY))
                                .font_weight(FontWeight(600.0))
                                .font_features(crate::design::tabular())
                                .text_color(ink.accent)
                                .child(total),
                        ),
                )
                .children(speed.clone().map(|speed| {
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .child(speed)
                }))
                .child(div().h(px(1.0)).w_full().bg(ink.border))
                .children(rows.into_iter().map(|(label, value)| {
                    div()
                        .flex()
                        .items_baseline()
                        .justify_between()
                        .gap(px(space::S3))
                        .child(
                            div()
                                .text_size(px(fs::META))
                                .text_color(ink.muted)
                                .child(label),
                        )
                        .child(
                            div()
                                .text_size(px(fs::META))
                                .font_features(crate::design::tabular())
                                .text_color(ink.fg)
                                .child(value),
                        )
                }))
                // 淡入 120ms：展开的一瞬间有个"长出来"的过程，不是硬切。
                .with_animation(
                    ElementId::Name(format!("timing-in-{}", task.id).into()),
                    crate::design::motion::enter(crate::design::motion::DUR_MICRO),
                    |card, p| card.opacity(p),
                ),
        )
        .into_any_element()
}

/// 状态位显示什么：处理中直接给阶段 + 百分比，其余给固定状态词。
fn status_text(task: &Task, app: &OneAsrApp) -> String {
    match task.status {
        TaskStatus::Processing => match app.progress.as_ref() {
            Some((pct, label)) => format!("{label} {pct}%"),
            None => t(L::TASK_RUNNING).to_owned(),
        },
        _ => status_label(task.status).to_owned(),
    }
}

/// 行尾常驻动作：打开所在目录 / 复制错误（仅失败行）/ 删除。
fn row_actions(task: &Task, cx: &mut Context<OneAsrApp>) -> impl IntoElement {
    let open_path = task.path.clone();
    let remove_id = task.id.clone();
    let is_error = task.status == TaskStatus::Error;
    let copy_err_id = task.id.clone();
    let locked = task.status.locks_row_actions();

    let mut row = div().flex().items_center().gap(px(space::S1)).child(
        btn::ghost(ElementId::Name(format!("open-{}", task.id).into()))
            .small()
            .icon(IconName::Folder)
            .accessibility_label(t(L::TASK_OPEN_DIR))
            .tooltip(t(L::TASK_OPEN_DIR))
            .on_click(cx.listener(move |_, _: &ClickEvent, _, _| {
                let _ = crate::shell::open_containing_folder(&open_path);
            })),
    );
    if is_error {
        row = row.child(
            btn::ghost(ElementId::Name(format!("copy-err-{}", task.id).into()))
                .small()
                .icon(IconName::Copy)
                .accessibility_label(t(L::TASK_COPY_ERROR))
                .tooltip(t(L::TASK_COPY_ERROR))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.copy_task_error(&copy_err_id, cx);
                })),
        );
    }
    row.child(
        btn::ghost(ElementId::Name(format!("remove-{}", task.id).into()))
            .small()
            .icon(IconName::Trash)
            .accessibility_label(t(L::TASK_REMOVE))
            .tooltip(t(L::TASK_REMOVE))
            .disabled(locked)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.remove_task(&remove_id, cx);
            })),
    )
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
fn status_tag(status: &str, state: TaskStatus, ink: &Ink) -> Div {
    // 状态是**只读**的：不套胶囊、不加描边，就一个点 + 文字。
    // 固定一个槽位并右对齐：完成 / 待处理 / 分段规划 29% 都落在同一条右沿，
    // 后面的分隔线与动作列不会被文字长短顶着走。
    let (dot, color) = match state {
        TaskStatus::Done => (ink.success, ink.success),
        TaskStatus::Error => (ink.danger, ink.danger),
        TaskStatus::Processing => (ink.accent, ink.accent_fg),
        TaskStatus::Queued => (ink.faint, ink.muted),
        TaskStatus::Pending => (ink.faint, ink.muted),
    };
    div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(px(space::S1))
        .overflow_hidden()
        .child(div().size(px(6.0)).rounded_full().bg(dot))
        .child(
            div()
                .text_size(px(fs::META))
                .font_weight(FontWeight(500.0))
                .font_features(crate::design::tabular())
                .text_color(color)
                .whitespace_nowrap()
                .child(status.to_owned()),
        )
}

/// 行尾的运行 / 停止按钮。挂文稿的行说的是「打轴」，不是「转写」。
fn run_button(app: &OneAsrApp, task: &Task, cx: &mut Context<OneAsrApp>) -> impl IntoElement {
    let id = task.id.clone();
    let aligning = task.transcript.is_some();
    match task.status {
        TaskStatus::Processing | TaskStatus::Queued => {
            let label = if aligning {
                t(L::TASK_STOP_ALIGN)
            } else {
                t(L::TASK_STOP)
            };
            btn::ghost(ElementId::Name(format!("stop-{}", task.id).into()))
                .small()
                .h(px(size::CONTROL_ROW))
                .icon(Icon::default().data(STOP_GLYPH))
                .accessibility_label(label)
                .tooltip(label)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.stop_task(&id, cx);
                }))
                .into_any_element()
        }
        _ => {
            let id = task.id.clone();
            let label = if aligning {
                t(L::TASK_START_ALIGN)
            } else {
                t(L::TASK_START)
            };
            let mut button = btn::ghost(ElementId::Name(format!("run-{}", task.id).into()))
                .small()
                .h(px(size::CONTROL_ROW))
                .icon(IconName::Play)
                .accessibility_label(label)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.start_task(&id, cx);
                }));
            if let Some(reason) = app.start_blocker_for(task) {
                if i18n::is_model_reason(&reason) {
                    // 模型问题由队列横幅解释；行按钮禁用并给短原因。
                    let short = i18n::engine_reason(&reason).to_owned();
                    button = button.disabled(true).tooltip(short);
                } else {
                    // 热词组为空这类「这一行」的问题：保留可点，点了在状态栏
                    // 说清怎么改。禁用它会让原因藏进一个不显示的 tooltip。
                    button = button.tooltip(if aligning {
                        t(L::TASK_START_ALIGN)
                    } else {
                        t(L::TASK_START_THIS)
                    });
                }
            } else {
                button = button.tooltip(if aligning {
                    t(L::TASK_START_ALIGN)
                } else {
                    t(L::TASK_START_THIS)
                });
            }
            button.into_any_element()
        }
    }
}

/// 语言 chip：一次点开、一次选中 11 种语言之一。
///
/// 原来点一下轮换到下一个：选第 11 种最坏要点 10 次，而且看不到候选全貌。
/// 现在用原版下拉，当前项打勾，键盘也能操作（菜单本身有焦点与方向键）。
fn language_chip(task: &Task, cx: &mut Context<OneAsrApp>) -> impl IntoElement {
    let langs = oneasr_core::lang::SOURCE_LANGUAGES;
    let locked = task.status.locks_row_actions();
    let id = task.id.clone();
    let name = i18n::queue_language(&i18n::source_language_label(
        &task.language,
        oneasr_core::i18n::ui_lang(),
    ));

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
    let items: Vec<(String, bool)> = langs
        .iter()
        .map(|l| {
            (
                i18n::source_language_label(l.id, oneasr_core::i18n::ui_lang()),
                l.id == task.language,
            )
        })
        .collect();
    let apply_handler: MenuHandler = {
        let task_id = id.clone();
        Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.apply_language_to_all(&task_id, cx);
        }))
    };

    Button::new(ElementId::Name(format!("lang-{}", task.id).into()))
        .outline()
        .small()
        .compact()
        .h(px(size::CONTROL_ROW))
        .icon(IconName::Languages)
        .label(i18n::source_language_short(
            &task.language,
            oneasr_core::i18n::ui_lang(),
        ))
        .accessibility_label(name.clone())
        .tooltip(name)
        .disabled(locked)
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
            // 一批素材通常是同一种语言：选完顺手就能套到所有行。
            let apply = apply_handler.clone();
            menu.separator().item(
                PopupMenuItem::new(t(L::TASK_LANGUAGE_ALL))
                    .on_click(move |e, w, cx| (*apply)(e, w, cx)),
            )
        })
}

/// 每行热词组（契约 #10）：只在中文行出现（core 的 `supports_hotwords`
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
    // 中文 10 个字够用；英文单词更长，10 个字符会把 “No hotword group”
    // 截成 “No hotword…”。按语言给上限，不按一种语言的宽度定控件。
    let limit = match oneasr_core::i18n::ui_lang() {
        oneasr_core::i18n::UiLang::Zh => 10,
        oneasr_core::i18n::UiLang::En => 16,
    };
    let label = i18n::chip_truncate(current_name.as_deref().unwrap_or(t(L::HW_CHIP_NONE)), limit);
    let tooltip = match &current_name {
        Some(name) => format!("{} · {name}", t(L::HW_CHIP_TOOLTIP)),
        None => t(L::HW_CHIP_TOOLTIP).to_owned(),
    };
    let options = app.hotwords.menu_options_for_source(&task.language, lang);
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
        .compact()
        .h(px(size::CONTROL_ROW))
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
    let dirty = task.transcript.as_ref().is_some_and(|t| t.dirty());
    let bg = if dirty || attached {
        ink.accent_soft
    } else {
        ink.surface
    };
    let fg = if dirty {
        ink.warn
    } else if attached {
        ink.accent_fg
    } else {
        ink.muted
    };
    let lines = task
        .transcript
        .as_ref()
        .map(|t| t.line_count())
        .unwrap_or_default();
    let label = if attached {
        t(L::SCRIPT_LABEL).to_owned()
    } else {
        t(L::SCRIPT_ATTACH).to_owned()
    };
    // 行数只进 tooltip / 读屏名，不再撑宽按钮。
    let detail = if dirty {
        format!("{} · {}", t(L::SCRIPT_LABEL), i18n::script_unsaved(lines))
    } else if attached {
        i18n::script_lines(lines)
    } else {
        t(L::TR_PICK).to_owned()
    };
    // 两种文案在中文下只差一个字，固定同一格宽；英文的 “Add script” 需要更宽。
    let slot = match oneasr_core::i18n::ui_lang() {
        oneasr_core::i18n::UiLang::Zh => 78.0,
        oneasr_core::i18n::UiLang::En => 104.0,
    };

    let _ = app;
    Button::new(ElementId::Name(format!("tr-{}", task.id).into()))
        .small()
        .compact()
        .h(px(size::CONTROL_ROW))
        .w(px(slot))
        .ghost()
        .icon(IconName::FileText)
        .label(label)
        .accessibility_label(detail.clone())
        .tooltip(detail)
        .disabled(locked)
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.open_transcript_for(&id, cx);
        }))
        .text_color(fg)
        .bg(bg)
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

/// 停止用实心方块：Lucide 的 `square` 是描边方框，16px 下会被读成复选框；
/// `circle-stop` 是一圈套一点，也不够直接。这是组件图标之外唯一手绘的停止字形，
/// 只为一个所有播放器都通用的“停止”符号；颜色仍走 `currentColor`。
const STOP_GLYPH: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><rect x="6" y="6" width="12" height="12" rx="2" fill="currentColor"/></svg>"#;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum QueuePrimary {
    Stop,
    Start { enabled: bool },
}

/// 顶条那一格现在该显示什么：有行在跑/排队就只给停止；否则给开始，
/// 开始是否可按只看有没有待处理（全部完成时不能按）。
fn queue_primary(statuses: impl IntoIterator<Item = TaskStatus>) -> QueuePrimary {
    let mut pending = false;
    let mut active = false;
    for status in statuses {
        match status {
            TaskStatus::Pending => pending = true,
            TaskStatus::Queued | TaskStatus::Processing => active = true,
            TaskStatus::Done | TaskStatus::Error => {}
        }
    }
    if active {
        QueuePrimary::Stop
    } else {
        QueuePrimary::Start { enabled: pending }
    }
}

/// 队列顶条右侧：开始/停止（同一格）、清空、添加。
///
/// 开始与停止是**互斥**的两个状态，不该并排占两个按钮：空闲时只有一个
/// 实心「全部开始」，有行在跑/排队时同一格换成「全部停止」。宽度固定，
/// 切换不让右边那组动作横移；停止用 secondary，不与主按钮抢实心色。
pub fn actions(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let has_tasks = !app.tasks.is_empty();

    // 工具栏常驻：空队列时按钮也在，只是不可按；顶栏不在“空 / 有任务”之间换脸。
    let primary = match queue_primary(app.tasks.iter().map(|t| t.status)) {
        QueuePrimary::Stop => btn::secondary("stop-all")
            .icon(Icon::default().data(STOP_GLYPH))
            .label(t(L::QUEUE_STOP_ALL))
            .min_w(px(104.0))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.stop_all(cx))),
        QueuePrimary::Start { enabled } => {
            let blocked = app.start_blocker();
            let mut button = btn::primary("start-all")
                .icon(IconName::Play)
                .label(t(L::QUEUE_START_ALL))
                .min_w(px(104.0))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.start_all(cx)));
            button = match blocked {
                Some(reason) => {
                    let short = if crate::i18n::is_model_reason(&reason) {
                        i18n::engine_reason(&reason).to_owned()
                    } else {
                        reason
                    };
                    button.disabled(true).tooltip(short)
                }
                None if enabled => button,
                None => {
                    let why = if has_tasks {
                        t(L::WHY_NO_PENDING)
                    } else {
                        t(L::WHY_QUEUE_EMPTY)
                    };
                    button.disabled(true).tooltip(why)
                }
            };
            button
        }
    };

    div()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .child(primary)
        .child({
            let armed = app.clear_armed();
            let clear = btn::ghost("clear-all")
                .icon(IconName::Trash)
                .label(if armed {
                    t(L::QUEUE_CLEAR_CONFIRM)
                } else {
                    t(L::QUEUE_CLEAR)
                })
                .min_w(px(88.0))
                .disabled(!has_tasks)
                .tooltip(if has_tasks {
                    t(L::QUEUE_CLEAR)
                } else {
                    t(L::WHY_QUEUE_EMPTY)
                })
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.clear_all(cx)));
            if !has_tasks {
                clear
            } else if armed {
                clear.danger()
            } else {
                clear
            }
        })
        .child({
            let add = Button::new("add-media")
                .icon(IconName::Plus)
                .label(t(L::QUEUE_ADD))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.pick_files(cx)));
            // 空队列的主操作在空态里（居中、唯一实心）；顶条只留一个低权入口。
            // 有任务时主操作让给「全部开始」，顶条「添加」降为次级。
            if has_tasks {
                add.secondary()
            } else {
                add.ghost()
            }
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    // 显式导入：glob 会把 gpui 的宏带进来，#[test] 会撞递归上限。
    use super::{QueuePrimary, queue_primary};
    use crate::app::task::TaskStatus;

    #[test]
    fn queue_primary_stops_while_active_and_starts_when_idle() {
        assert_eq!(
            queue_primary([TaskStatus::Pending, TaskStatus::Queued]),
            QueuePrimary::Stop
        );
        assert_eq!(
            queue_primary([TaskStatus::Processing, TaskStatus::Pending]),
            QueuePrimary::Stop
        );
    }

    #[test]
    fn queue_primary_start_is_enabled_only_with_pending_rows() {
        assert_eq!(
            queue_primary([TaskStatus::Pending, TaskStatus::Done]),
            QueuePrimary::Start { enabled: true }
        );
        assert_eq!(
            queue_primary([TaskStatus::Done, TaskStatus::Error]),
            QueuePrimary::Start { enabled: false }
        );
        assert_eq!(queue_primary([]), QueuePrimary::Start { enabled: false });
    }
}

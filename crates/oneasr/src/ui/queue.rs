//! 队列屏幕：行、空态、行内动作。
//!
//! 视觉来自 `docs/design/screens.md` §3；控件用 gpui-kit 原版（`Button` / `Tag` / `Icon`）。

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::button::{Toggle, ToggleVariants};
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
        return empty_state(&ink).into_any_element();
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

/// 空态：保留框与标题，第一动作放在数据将出现的位置。
fn empty_state(ink: &Ink) -> Div {
    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .w(px(520.0))
                .py(px(space::S8))
                .px(px(space::S6))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(space::S2))
                .rounded(px(radius::CARD))
                .border_1()
                .border_dashed()
                .border_color(ink.border)
                .child(
                    Icon::new(IconName::AudioLines)
                        .with_size(Size::Large)
                        .text_color(ink.faint),
                )
                .child(
                    div()
                        .text_size(px(fs::BODY))
                        .text_color(ink.muted)
                        .child(t(L::QUEUE_EMPTY)),
                )
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.faint)
                        .child(t(L::QUEUE_EMPTY_HINT)),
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
    let remove_id = task.id.clone();
    let open_path = task.path.clone();

    let icon = if oneasr_core::media::is_video_ext(&task.format) {
        IconName::Video
    } else {
        IconName::AudioLines
    };

    div()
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
        .hover(|s| s.bg(ink.raised))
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
                        .text_size(px(fs::CELL))
                        .font_weight(FontWeight(500.0))
                        .text_color(ink.fg)
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(task.name.clone()),
                )
                .child(div().text_size(px(fs::META)).text_color(ink.faint).child(
                    match task.status {
                        TaskStatus::Processing => match app.progress.as_ref() {
                            Some((pct, label)) => format!("{label} · {pct}%"),
                            None => t(L::TASK_RUNNING).to_owned(),
                        },
                        _ => format!(
                            "{} · {} · {}",
                            task.size_label(),
                            task.duration.label(),
                            status_label(task.status)
                        ),
                    },
                )),
        )
        // 逐行参数：语言 + 人声分离（都是原版控件，运行中锁住）
        .child(language_chip(task, cx))
        .child(vocal_chip(task, cx))
        // 状态胶囊（原版 Tag）
        .child(status_tag(task, &ink))
        // 文稿状态：挂着文稿时是 accent 浅底（一眼看得出这行走文稿而不是识别），
        // 没挂时是灰色的「加上」入口。点它都进文稿屏 —— 队列与文稿屏由此连通。
        .child(transcript_button(app, task, cx))
        // 运行 / 停止：整个产品最主要的一个动作，永远可见
        .child(run_button(task, cx))
        // 行内动作：打开所在目录、删除
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S1))
                .child(
                    Button::new(ElementId::Name(format!("open-{}", task.id).into()))
                        .ghost()
                        .small()
                        .icon(IconName::Folder)
                        .accessibility_label(t(L::TASK_OPEN_DIR))
                        .tooltip(t(L::TASK_OPEN_DIR))
                        .on_click(cx.listener(move |_, _: &ClickEvent, _, _| {
                            let _ = crate::shell::open_containing_folder(&open_path);
                        })),
                )
                .child(
                    Button::new(ElementId::Name(format!("del-{}", task.id).into()))
                        .ghost()
                        .small()
                        .icon(IconName::Trash)
                        .accessibility_label(t(L::TASK_REMOVE))
                        .tooltip(t(L::TASK_REMOVE))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.remove_task(&remove_id, cx);
                        })),
                ),
        )
}

fn status_label(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::Pending => t(L::TASK_PENDING),
        TaskStatus::Queued => t(L::TASK_QUEUED),
        TaskStatus::Processing => t(L::TASK_RUNNING),
        TaskStatus::Done => t(L::TASK_DONE),
        TaskStatus::Error => t(L::TASK_FAILED),
    }
}

fn status_tag(task: &Task, ink: &Ink) -> Tag {
    match task.status {
        TaskStatus::Pending => Tag::secondary().child(status_label(task.status)),
        TaskStatus::Queued => {
            Tag::custom(ink.raised, ink.muted, ink.border).child(status_label(task.status))
        }
        // 进行中是"浅调 + 墨色"，不是实心色块：一屏里实心只留给主操作。
        TaskStatus::Processing => Tag::custom(ink.accent_soft, ink.accent_fg, ink.accent_soft)
            .child(status_label(task.status)),
        // 成功/失败也用"浅底 + 深墨"，不用实心色块：实心只留给主操作。
        TaskStatus::Done => Tag::custom(ink.success_soft, ink.success, ink.success_soft)
            .child(status_label(task.status)),
        TaskStatus::Error => Tag::custom(ink.danger_soft, ink.danger, ink.danger_soft)
            .child(status_label(task.status)),
    }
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

/// 语言 chip：原版 Toggle 做成"当前语言"的胶囊，点一下轮换到下一个语言。
///
/// 轮换而不是下拉是刻意的：语言只有 5 个，而每行都要点一次的场景是"整批都
/// 是英文"——那时「全部开始」之前的这一步越快越好。下拉在下一片接热词组时
/// 一起换成原版 DropdownButton。
fn language_chip(task: &Task, cx: &mut Context<OneAsrApp>) -> impl IntoElement {
    let ink = crate::design::ink(cx);
    let langs = oneasr_core::lang::SOURCE_LANGUAGES;
    let current = langs
        .iter()
        .position(|l| l.id == task.language)
        .unwrap_or(0);
    let label = langs[current].short;
    let locked = task.status.locks_row_actions();
    let id = task.id.clone();
    let next = langs[(current + 1) % langs.len()].id;

    Toggle::new(ElementId::Name(format!("lang-{}", task.id).into()))
        .outline()
        .tooltip(i18n::queue_language(label))
        .child(chip_body(IconName::Languages, label, &ink))
        .checked(false)
        .disabled(locked)
        .on_click(cx.listener(move |this, _: &bool, _, cx| {
            this.set_language(&id, next, cx);
        }))
}

/// 人声分离 chip：原版 Toggle 的选中态就是"开"。
fn vocal_chip(task: &Task, cx: &mut Context<OneAsrApp>) -> impl IntoElement {
    let ink = crate::design::ink(cx);
    let locked = task.status.locks_row_actions();
    let id = task.id.clone();
    Toggle::new(ElementId::Name(format!("vocal-{}", task.id).into()))
        .outline()
        .tooltip(i18n::separation_tooltip(task.vocal_separation))
        .child(chip_body(IconName::AudioWaveform, t(L::SEP_ON), &ink))
        .checked(task.vocal_separation)
        .disabled(locked)
        .on_click(cx.listener(move |this, on: &bool, _, cx| {
            this.set_vocal_separation(&id, *on, cx);
        }))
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
}

/// 队列顶条左侧：一句话事实（任务数 / 状态分布）。
pub fn context(app: &OneAsrApp, cx: &App) -> AnyElement {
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
        row = row
            .child(
                Button::new("start-all")
                    .secondary()
                    .icon(IconName::Play)
                    .label(t(L::QUEUE_START_ALL))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.start_all(cx))),
            )
            .child(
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

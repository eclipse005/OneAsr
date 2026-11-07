//! 热词屏：顶部是词组 Tab，下面是这一组的词条。
//!
//! 交互（`docs/design/screens.md` §5）：
//! - **点组名就改名**：选中那个 Tab 再点一下，名字原地变成输入框；
//!   Enter 或点别处即提交，没有"确定/取消"——**保存热词**才真正写盘。
//! - **删除**：选中 Tab 上的那个 ✕。
//! - 组多时 Tab 行横向滚动，"+" 跟在最后一个组后面。
//! - 组名在 Tab；词数与「保存热词」在顶条（与其他屏同一条基线）。

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants, Toggle, ToggleVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Disableable, Icon, Sizable, Size};
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::design::ink;
use crate::design::tokens::{fs, radius, size, space};
use crate::i18n::{self, L, t};

pub fn render(app: &OneAsrApp, window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let _ = window;

    // ── 组：一排 Tab ──
    let mut tab_row = div().flex().items_center().gap(px(2.0));
    for group in &app.hotwords.groups {
        let selected = app.hotword_current().as_deref() == Some(group.id.as_str());
        let renaming = app
            .hotword_rename
            .as_ref()
            .is_some_and(|(id, _)| id == &group.id);
        let name = if group.name.is_empty() {
            t(L::HW_UNNAMED).to_owned()
        } else {
            group.name.clone()
        };
        let group_id = group.id.clone();
        let can_delete = app.hotwords.groups.len() > 1;

        if selected && renaming {
            // 编辑态：**沿用选中 Tab 那个框**（同高同边同底色），输入框本身不再画边，
            // 删除 ✕ 只在这个状态出现 —— 平时选中不需要它，占地方也容易误点。
            let Some((_, state)) = app.hotword_rename.as_ref() else {
                continue;
            };
            let state = state.clone();
            let del_id = group_id.clone();
            tab_row = tab_row.child(
                div()
                    .id("hw-tab-editing")
                    .h(px(30.0))
                    .pl(px(space::S3))
                    .pr(px(space::S2))
                    .flex()
                    .items_center()
                    .gap(px(space::S1))
                    .rounded(px(radius::CONTROL))
                    .bg(ink.raised)
                    .child(
                        div().w(px(104.0)).child(
                            Input::new(&state)
                                .appearance(false)
                                .focus_bordered(false)
                                .h(px(26.0)),
                        ),
                    )
                    .child(if can_delete {
                        Button::new(ElementId::Name(format!("hw-del-{del_id}").into()))
                            .ghost()
                            .small()
                            .icon(IconName::X)
                            .accessibility_label(t(L::HW_DELETE_GROUP))
                            .tooltip(t(L::HW_DELETE_GROUP_TIP))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                this.remove_hotword_group_of(&del_id, cx)
                            }))
                            .into_any_element()
                    } else {
                        div().into_any_element()
                    })
                    // 点别处 = 收起并提交。
                    .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                        this.commit_rename_hotword_group(cx)
                    })),
            );
        } else if selected {
            let for_click = group_id.clone();
            tab_row = tab_row.child(
                div()
                    .id(ElementId::Name(format!("hw-tab-{group_id}").into()))
                    .role(Role::Button)
                    .aria_label(i18n::hotword_rename_tip(&name))
                    .accessibility_id(format!("hw-tab-{group_id}"))
                    .h(px(30.0))
                    .px(px(space::S3))
                    .flex()
                    .items_center()
                    .gap(px(space::S1))
                    .rounded(px(radius::CONTROL))
                    // 选中 = 填一档底色 + 深色字 + 中粗；未选中的是"纯文字"，
                    // 两者差的是**明暗与重量**，不是再加一条边框。
                    .bg(ink.raised)
                    .text_size(px(fs::BODY))
                    .font_weight(FontWeight(500.0))
                    .text_color(ink.fg)
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        // 已经是当前组：点一下即进入改名（删除 ✕ 这时才出现）。
                        this.begin_rename_hotword_group(&for_click, window, cx);
                    }))
                    // 铅笔是这个 Tab 唯一多出来的东西：不点开菜单也看得出“能改名”。
                    .child(name)
                    .child(
                        Icon::new(IconName::PenLine)
                            .with_size(Size::Size(px(12.0)))
                            .text_color(ink.faint),
                    ),
            );
        } else {
            let for_select = group_id.clone();
            tab_row = tab_row.child(
                Toggle::new(ElementId::Name(format!("hw-tab-{group_id}").into()))
                    .ghost()
                    .checked(false)
                    .label(name.clone())
                    .tooltip(i18n::hotword_group_words(
                        &name,
                        oneasr_core::hotword::count_group_words(&group.words),
                    ))
                    .on_click(cx.listener(move |this, _: &bool, _, cx| {
                        this.select_hotword_group(&for_select, cx)
                    })),
            );
        }
    }

    let tabs = div()
        .id("hotword-tabs")
        .w_full()
        .flex()
        .items_center()
        .pb(px(space::S2))
        .child(
            div()
                .id("hotword-tab-scroll")
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(2.0))
                .overflow_x_scrollbar()
                .child(tab_row)
                .child(
                    Button::new("hotwords-add-group")
                        .ghost()
                        .small()
                        .icon(IconName::Plus)
                        .accessibility_label(t(L::HW_NEW_GROUP))
                        .tooltip(t(L::HW_NEW_GROUP))
                        .on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.add_hotword_group(cx)),
                        ),
                ),
        );

    let Some(group) = app.hotword_current_group() else {
        return div()
            .flex_1()
            .flex()
            .flex_col()
            .gap(px(space::S4))
            .child(tabs)
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(fs::BODY))
                    .text_color(ink.muted)
                    .child(t(L::HW_EMPTY)),
            )
            .into_any_element();
    };

    let words: Vec<&str> = group
        .words
        .split([',', '，', '\n'])
        .map(|w| w.trim())
        .filter(|w| !w.is_empty())
        .collect();

    // ── 词条 ──
    let mut chips = div().flex().items_center().gap(px(space::S2)).flex_wrap();
    for word in &words {
        let word_owned = (*word).to_owned();
        let for_click = word_owned.clone();
        chips = chips.child(
            div()
                .id(ElementId::Name(format!("word-{word_owned}").into()))
                .role(Role::Button)
                .aria_label(i18n::hotword_delete(&word_owned))
                .accessibility_id(format!("word-{word_owned}"))
                .h(px(26.0))
                .px(px(space::S2))
                .flex()
                .items_center()
                .gap(px(space::S1))
                .rounded(px(radius::CONTROL))
                .border_1()
                .border_color(ink.border)
                .bg(ink.surface)
                .text_size(px(fs::META))
                .text_color(ink.fg)
                .cursor_pointer()
                .hover(|s| s.border_color(ink.danger))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.remove_hotword(&for_click, cx)
                }))
                .child(word_owned.clone())
                .child(
                    Icon::new(IconName::X)
                        .with_size(Size::Size(px(12.0)))
                        .text_color(ink.faint),
                ),
        );
    }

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
                .id("hotword-chips")
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scrollbar()
                // 左右不缩进：词条与「N 个词」同一左沿；上下留白即可。
                .py(px(space::S4))
                .flex()
                .flex_col()
                .items_start()
                .gap(px(space::S3))
                .child(word_entry(app, cx))
                .child(if words.is_empty() {
                    div()
                        .pt(px(space::S2))
                        .text_size(px(fs::BODY))
                        .text_color(ink.muted)
                        .child(t(L::HW_GROUP_EMPTY))
                        .into_any_element()
                } else {
                    chips.into_any_element()
                }),
        )
        .into_any_element()
}

/// 顶条左侧：当前组有多少词。组名已经在 Tab 上，这里不重复。
pub fn context(app: &OneAsrApp, cx: &App) -> AnyElement {
    let ink = ink(cx);
    let count = app
        .hotword_current_group()
        .map_or(0, |g| oneasr_core::hotword::count_group_words(&g.words));
    div()
        .text_size(px(fs::BODY))
        .text_color(ink.muted)
        .child(i18n::hotword_words(count))
        .into_any_element()
}

/// 顶条右侧：未保存标记 + 保存。与设置屏同一条规矩：有改动才出现。
pub fn actions(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let mut row = div().flex().items_center().gap(px(space::S2));
    if app.hotword_dirty {
        row = row.child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.warn)
                .child(t(L::S_UNSAVED)),
        );
    }
    row.child(
        Button::new("hotwords-save")
            .primary()
            .icon(IconName::Save)
            .label(t(L::HW_SAVE))
            .disabled(!app.hotword_dirty)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.save_hotwords(cx))),
    )
    .into_any_element()
}

/// 词条区第一行：常驻输入框。中英文逗号 / 换行都能批量分隔，Enter 或「添加」提交，
/// 提交后清空但**不收起**——接着粘下一批就行。
fn word_entry(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let Some(state) = app.hotword_new_word.as_ref() else {
        // 只有 `--screen hotwords` 这种绕过导航的入口会到这里：点一下再建框。
        return Button::new("hotwords-add-word")
            .ghost()
            .small()
            .icon(IconName::Plus)
            .label(t(L::HW_ADD_WORD))
            .on_click(
                cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.ensure_hotword_input(window, cx)
                }),
            )
            .into_any_element();
    };
    div()
        .w_full()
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
                        .w(px(520.0))
                        .h(px(size::CONTROL_FIELD))
                        .px(px(space::S3))
                        .flex()
                        .items_center()
                        .rounded(px(radius::CONTROL))
                        .border_1()
                        .border_color(ink.border)
                        .bg(ink.surface)
                        .child(
                            Input::new(state)
                                .appearance(false)
                                .focus_bordered(false)
                                .h(px(size::CONTROL_FIELD_INNER)),
                        ),
                )
                .child(
                    Button::new("hotwords-add-word-confirm")
                        .ghost()
                        .small()
                        .icon(IconName::Plus)
                        .label(t(L::HW_ADD_WORD))
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.commit_new_hotword_word(window, cx)
                        })),
                ),
        )
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(t(L::HW_ADD_WORD_TIP)),
        )
        .into_any_element()
}

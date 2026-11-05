//! 热词屏：组列表 + 词条管理。
//!
//! 热词只影响"识别"这条路（文稿匹配那条路不消费热词），所以这一屏的重点是
//! **看得见有哪些词、能快速删掉错词、能导入一份词表**。词的正文存在
//! `hotword.json`，与设置分开落盘（见 core 的 `HotwordStore`）。

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Disableable, Icon, Sizable, Size};
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::design::ink;
use crate::design::tokens::{fs, radius, space};

/// 顶条右侧：保存（有改动才亮）。
pub fn actions(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let mut row = div().flex().items_center().gap(px(space::S2));
    if app.hotword_dirty {
        row = row.child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.warn)
                .child("未保存"),
        );
    }
    row.child(
        Button::new("hotwords-save")
            .primary()
            .icon(IconName::Save)
            .label("保存热词")
            .disabled(!app.hotword_dirty)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.save_hotwords(cx))),
    )
    .into_any_element()
}

/// 顶条左侧：当前组与词数（一句话事实，不重复屏幕名）。
pub fn context(app: &OneAsrApp, cx: &App) -> AnyElement {
    let ink = ink(cx);
    let text = match app.hotword_current_group() {
        Some(group) => {
            let name = if group.name.is_empty() {
                "未命名".to_owned()
            } else {
                group.name.clone()
            };
            format!(
                "{name} · {} 个词",
                oneasr_core::hotword::count_group_words(&group.words)
            )
        }
        None => "还没有词组".to_owned(),
    };
    div()
        .text_size(px(fs::BODY))
        .text_color(ink.muted)
        .child(text)
        .into_any_element()
}

pub fn render(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);

    // 左：组列表
    let mut list = div()
        .w(px(220.0))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .pb(px(space::S2))
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.faint)
                        .child("词组"),
                )
                .child(
                    Button::new("hotwords-add-group")
                        .ghost()
                        .small()
                        .icon(IconName::Plus)
                        .accessibility_label("新建词组")
                        .tooltip("新建词组")
                        .on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.add_hotword_group(cx)),
                        ),
                ),
        );

    for group in &app.hotwords.groups {
        let selected = app.hotword_current().as_deref() == Some(group.id.as_str());
        let name = if group.name.is_empty() {
            "未命名".to_owned()
        } else {
            group.name.clone()
        };
        let group_id = group.id.clone();
        let word_count = oneasr_core::hotword::count_group_words(&group.words);
        list = list.child(
            div()
                .id(ElementId::Name(format!("hw-{}", group.id).into()))
                .role(Role::Button)
                .aria_label(name.clone())
                .accessibility_id(format!("hw-{}", group.id))
                .aria_selected(selected)
                .h(px(36.0))
                .px(px(space::S3))
                .flex()
                .items_center()
                .justify_between()
                .rounded(px(radius::CONTROL))
                .bg(if selected { ink.accent_soft } else { ink.bg })
                .text_size(px(fs::CELL))
                .text_color(if selected { ink.accent_fg } else { ink.muted })
                .cursor_pointer()
                .hover(|s| s.bg(ink.raised))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.select_hotword_group(&group_id, cx)
                }))
                .child(name)
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.faint)
                        .child(word_count.to_string()),
                ),
        );
    }

    // 右：词条
    let Some(group) = app.hotword_current_group() else {
        return div()
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .text_size(px(fs::BODY))
                    .text_color(ink.muted)
                    .child("还没有词组，点左边的 + 新建一个"),
            )
            .into_any_element();
    };

    let words: Vec<&str> = group
        .words
        .split([',', '，', '\n'])
        .map(|w| w.trim())
        .filter(|w| !w.is_empty())
        .collect();

    let mut chips = div().flex().items_center().gap(px(space::S2)).flex_wrap();
    for word in &words {
        let word_owned = (*word).to_owned();
        let for_click = word_owned.clone();
        chips = chips.child(
            div()
                .id(ElementId::Name(format!("word-{word_owned}").into()))
                .role(Role::Button)
                .aria_label(format!("删除热词 {word_owned}"))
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

    let mut toolbar = div().flex().items_center().gap(px(space::S2)).child(
        Button::new("hotwords-import")
            .secondary()
            .icon(IconName::FileText)
            .label("导入词表")
            .tooltip("从一个 .txt 导入，一行一个词")
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.import_hotwords(cx))),
    );
    if app.hotwords.groups.len() > 1 {
        toolbar = toolbar.child(
            Button::new("hotwords-remove-group")
                .ghost()
                .icon(IconName::Trash)
                .label("删除词组")
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.remove_hotword_group(cx))),
        );
    }

    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .gap(px(space::S6))
        .child(list)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(space::S4))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .text_size(px(fs::CELL))
                                        .font_weight(FontWeight(500.0))
                                        .text_color(ink.fg)
                                        .child(format!("{} 个词", words.len())),
                                )
                                .child(
                                    div()
                                        .text_size(px(fs::META))
                                        .text_color(ink.faint)
                                        .child("点词条可删除；导入会追加到本组末尾"),
                                ),
                        )
                        .child(toolbar),
                )
                .child(
                    div()
                        .id("hotword-chips")
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .overflow_y_scroll()
                        .p(px(space::S4))
                        .rounded(px(radius::CARD))
                        .border_1()
                        .border_color(ink.border)
                        .bg(ink.surface)
                        .child(if words.is_empty() {
                            div()
                                .text_size(px(fs::META))
                                .text_color(ink.faint)
                                .child("这一组还没有词（用「导入词表」加词）")
                                .into_any_element()
                        } else {
                            chips.into_any_element()
                        }),
                ),
        )
        .into_any_element()
}

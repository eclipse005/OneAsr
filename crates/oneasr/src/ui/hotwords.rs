//! 热词屏：顶部是词组 Tab，下面是这一组的词条。
//!
//! 交互约定（`docs/design/screens.md` §5）：
//! - **组名就是 Tab**：点它切组；选中那个 Tab 尾部带 ✕（删除只出现在选中项上）。
//! - **保存跟着编辑区走**：`N 个词 | 导入词表 · 保存热词` 同一行，不再钉在窗口右上角。
//! - 屏幕名与词数都不在上下文条重复：组名在 Tab、词数在面板。

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants, Toggle, ToggleVariants};
use gpui_kit::component::{Disableable, Icon, Sizable, Size};
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::design::ink;
use crate::design::tokens::{fs, radius, space};

pub fn render(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);

    // ── 组：一排 Tab，组多时横向滚动；"+" 跟在最后一个组后面 ──
    let mut tab_row = div().flex().items_center().gap(px(2.0));
    for group in &app.hotwords.groups {
        let selected = app.hotword_current().as_deref() == Some(group.id.as_str());
        let name = if group.name.is_empty() {
            "未命名".to_owned()
        } else {
            group.name.clone()
        };
        let count = oneasr_core::hotword::count_group_words(&group.words);
        let group_id = group.id.clone();

        if selected {
            // 选中项：整块作为一个 Tab，✕ 放在边框**里面** —— 否则它会看起来
            // 像是挂在下一个组上（实测过一次，很容易误读）。
            let for_select = group_id.clone();
            let for_delete = group_id.clone();
            tab_row = tab_row.child(
                div()
                    .id(ElementId::Name(format!("hw-tab-{group_id}").into()))
                    .role(Role::Button)
                    .aria_label(format!("{name}（当前组）"))
                    .accessibility_id(format!("hw-tab-{group_id}"))
                    .h(px(30.0))
                    .pl(px(space::S3))
                    .pr(px(space::S1))
                    .flex()
                    .items_center()
                    .gap(px(space::S1))
                    .rounded(px(radius::CONTROL))
                    .border_1()
                    .border_color(ink.border)
                    .bg(ink.surface)
                    .text_size(px(fs::CELL))
                    .text_color(ink.fg)
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.select_hotword_group(&for_select, cx)
                    }))
                    .child(name.clone())
                    .child(if app.hotwords.groups.len() > 1 {
                        Button::new(ElementId::Name(format!("hw-del-{for_delete}").into()))
                            .ghost()
                            .small()
                            .icon(IconName::X)
                            .accessibility_label("删除这个词组")
                            .tooltip("删除这个词组（保存后生效）")
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.remove_hotword_group_of(&for_delete, cx)
                            }))
                            .into_any_element()
                    } else {
                        div().into_any_element()
                    }),
            );
        } else {
            tab_row = tab_row.child(
                Toggle::new(ElementId::Name(format!("hw-tab-{group_id}").into()))
                    .outline()
                    .checked(false)
                    .label(name.clone())
                    .tooltip(format!("{name} · {count} 个词"))
                    .on_click(cx.listener(move |this, _: &bool, _, cx| {
                        this.select_hotword_group(&group_id, cx)
                    })),
            );
        }
    }

    let tabs = div()
        .id("hotword-tabs")
        .w_full()
        .flex()
        .items_center()
        .child(
            div()
                .id("hotword-tab-scroll")
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(2.0))
                .overflow_x_scroll()
                .child(tab_row)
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
                    .child("还没有词组，点右上角的 + 新建一个"),
            )
            .into_any_element();
    };

    let words: Vec<&str> = group
        .words
        .split([',', '，', '\n'])
        .map(|w| w.trim())
        .filter(|w| !w.is_empty())
        .collect();

    // ── 面板顶行：左侧词数，右侧导入 + 保存 ──
    let mut toolbar = div().flex().items_center().gap(px(space::S2)).child(
        Button::new("hotwords-import")
            .secondary()
            .icon(IconName::FileText)
            .label("导入词表")
            .tooltip("从一个 .txt 导入，一行一个词（追加到本组）")
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.import_hotwords(cx))),
    );
    if app.hotword_dirty {
        toolbar = toolbar.child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.warn)
                .child("未保存"),
        );
    }
    toolbar = toolbar.child(
        Button::new("hotwords-save")
            .primary()
            .icon(IconName::Save)
            .label("保存热词")
            .disabled(!app.hotword_dirty)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.save_hotwords(cx))),
    );

    // ── 词条 ──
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
                .flex()
                .items_center()
                .justify_between()
                .gap(px(space::S4))
                .child(
                    div()
                        .text_size(px(fs::CELL))
                        .font_weight(FontWeight(500.0))
                        .text_color(ink.fg)
                        .child(format!("{} 个词", words.len())),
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
        )
        .into_any_element()
}

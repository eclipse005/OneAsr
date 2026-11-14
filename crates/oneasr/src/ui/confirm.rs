//! 应用级确认层：退出守卫 / 美化文稿 / 删除热词组。
//!
//! 统一的遮罩 + 居中卡片 + 三个槽位（取消 / 次动作 / 主动作）。
//! 不用系统 AlertDialog：那里只有两个按钮，退出时「保存 / 放弃 / 继续编辑」
//! 三选一摆不下；而且这套样式与产品自己的表面层级一致。

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::app::confirm::Confirm;
use crate::design::ink;
use crate::design::tokens::{color, fs, radius, space};
use crate::i18n::t;

pub fn render(confirm: &Confirm, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let scrim: Hsla = color::TEXT.into();
    let mut footer = div()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(space::S2))
        .child(
            Button::new("confirm-cancel")
                .ghost()
                .label(confirm.cancel.clone())
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.confirm_cancel(cx))),
        );
    if let Some(secondary) = confirm.secondary.clone() {
        let button = Button::new("confirm-secondary").label(secondary);
        let button = if confirm.secondary_danger {
            button.danger()
        } else {
            button.secondary()
        };
        footer = footer.child(
            button.on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.confirm_secondary(cx))),
        );
    }
    let primary = Button::new("confirm-primary").label(confirm.primary.clone());
    let primary = if confirm.primary_danger {
        primary.danger()
    } else {
        primary.primary()
    };
    footer = footer.child(primary.on_click(
        cx.listener(|this, _: &ClickEvent, window, cx| this.confirm_primary(window, cx)),
    ));

    div()
        .id("confirm-scrim")
        .absolute()
        .inset_0()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .bg(scrim.opacity(0.28))
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.confirm_cancel(cx)))
        .child(
            div()
                .id("confirm-card")
                .role(Role::Dialog)
                .aria_label(confirm.title.clone())
                .w(px(460.0))
                .max_w(px(560.0))
                .flex()
                .flex_col()
                .gap(px(space::S3))
                .p(px(space::S5))
                .rounded(px(radius::CARD))
                .border_1()
                .border_color(ink.border)
                .bg(ink.surface)
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .text_size(px(fs::SECTION))
                        .font_weight(FontWeight(600.0))
                        .text_color(ink.fg)
                        .child(confirm.title.clone()),
                )
                .child(
                    div()
                        .text_size(px(fs::BODY))
                        .text_color(ink.muted)
                        .whitespace_normal()
                        .child(confirm.body.clone()),
                )
                .child(footer),
        )
        .into_any_element()
}

/// 状态栏「去保存」那一下：文字按钮，不抢状态栏的高度。
pub fn dirty_action(cx: &mut Context<OneAsrApp>) -> AnyElement {
    let label = t(crate::i18n::L::DIRTY_GO_SAVE).to_owned();
    div()
        .id("dirty-go")
        .role(Role::Button)
        .aria_label(label.clone())
        .tab_index(0)
        .cursor_pointer()
        .text_size(px(fs::META))
        .text_color(crate::design::ink(cx).accent_fg)
        .underline()
        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.go_dirty_target(window, cx)))
        .child(label)
        .into_any_element()
}

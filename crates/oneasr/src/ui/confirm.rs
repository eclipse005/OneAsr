//! 应用级确认层：退出守卫 / 美化文稿 / 删除热词组。
//!
//! 统一的遮罩 + 居中卡片 + 三个槽位（取消 / 次动作 / 主动作）。
//! 不用系统 AlertDialog：那里只有两个按钮，退出时「保存 / 放弃 / 继续编辑」
//! 三选一摆不下；而且这套样式与产品自己的表面层级一致。

use gpui_kit::base::FocusTrapElement as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::design::ink;
use crate::design::motion;
use crate::design::tokens::{color, fs, radius, space};

pub fn render(app: &OneAsrApp, _window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let Some(confirm) = app.confirm.as_ref() else {
        return div().into_any_element();
    };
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
            // 焦点陷阱挂在卡片外层：Tab 在按钮之间循环，不会跑到背景。
            // 卡片本身做一次 260ms 淡入；减少动态效果时 with_animation 直接给终态。
            div()
                .id("confirm-trap")
                .track_focus(&app.confirm_focus)
                .tab_index(0)
                .focus_trap(ElementId::Name("confirm-trap".into()), &app.confirm_focus)
                .focus_visible(|style| style.border_2().border_color(ink.accent))
                .rounded(px(radius::CARD))
                .child(
                    div()
                        .id("confirm-card")
                        .role(Role::Dialog)
                        .aria_label(confirm.title.clone())
                        .w(px(460.0))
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
                        .child(footer)
                        .with_animation(
                            ElementId::Name("confirm-enter".into()),
                            motion::enter(motion::DUR_DIALOG),
                            |this, p| this.opacity(p),
                        ),
                ),
        )
        .into_any_element()
}

/// 状态栏「去处理未保存改动」那一下：小号 ghost Button。
///
/// 不用下划线文字：它只是跳转到该保存的那一屏，不执行保存；
/// Button 才有正确的 focus ring、键盘 Enter 与 disabled 语义。
pub fn dirty_action(cx: &mut Context<OneAsrApp>) -> AnyElement {
    Button::new("dirty-go")
        .ghost()
        .xsmall()
        .label(crate::i18n::t(crate::i18n::L::DIRTY_GO_SAVE))
        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.go_dirty_target(window, cx)))
        .into_any_element()
}

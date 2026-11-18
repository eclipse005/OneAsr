use gpui_kit::base::FocusTrapElement as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::design::ink;
use crate::design::motion;
use crate::design::tokens::{color, fs, radius, space};
use crate::ui::btn;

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
            btn::ghost("confirm-cancel")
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
        primary.secondary()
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

pub fn dirty_action(cx: &mut Context<OneAsrApp>) -> AnyElement {
    btn::ghost("dirty-go")
        .xsmall()
        .label(crate::i18n::t(crate::i18n::L::DIRTY_GO_SAVE))
        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.go_dirty_target(window, cx)))
        .into_any_element()
}

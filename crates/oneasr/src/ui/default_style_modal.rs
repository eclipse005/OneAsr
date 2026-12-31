//! 设置页「默认字幕样式」专属编辑弹窗：只画独立 `DefaultStyleDraft`，
//! 复用字幕样式检查器的纯样式控件与样例渲染，不碰字幕文档与文档检查器状态。
//! 开合走 `Presence` + `overlay_slide_offset`，焦点圈在弹窗内，关闭归还触发按钮。

use gpui_kit::assets::IconName;
use gpui_kit::base::{FocusTrapElement as _, Scrollbar, ScrollbarMode};
use gpui_kit::component::input::Input;
use gpui_kit::component::{ActiveTheme as _, Disableable, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::design::tokens::{fs, radius, size, space};
use crate::design::{ink, motion};
use crate::i18n::{L, t};
use crate::ui::btn;

pub(crate) fn layer(
    app: &OneAsrApp,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let open = app.default_style_modal_open();
    let sample = motion::presence_sample(
        "default-style-modal-presence",
        open,
        cx.theme().motion_tokens().duration_fast,
        window,
        cx,
    );
    if !sample.should_render() {
        return div().into_any_element();
    }
    let offset = motion::overlay_slide_offset(
        "default-style-modal-presence",
        open,
        sample.should_render(),
        -cx.theme()
            .motion_tokens()
            .distance_medium
            .to_pixels(window.rem_size()),
        window,
        cx,
    );
    let Some(draft) = app.default_style_draft() else {
        return div().into_any_element();
    };

    let interactive = open;
    let ink = ink(cx);
    let lang = app.ui_lang();
    let progress = sample.progress.clamp(0.0, 1.0);
    let viewport = window.viewport_size();
    let card_w = (f32::from(viewport.width) - 64.0).clamp(280.0, 960.0);
    let card_h = (f32::from(viewport.height) - 64.0).clamp(320.0, 700.0);
    let side_w = ((card_w - 56.0) * 0.36).clamp(200.0, 320.0);

    let header = div()
        .w_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(space::S3))
        .px(px(space::S5))
        .py(px(space::S3))
        .border_b_1()
        .border_color(ink.border)
        .child(
            div()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(fs::SECTION))
                        .font_weight(FontWeight(600.0))
                        .text_color(ink.fg)
                        .child(t(L::DS_MODAL_TITLE)),
                )
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .child(format!(
                            "{}：{}",
                            L::DS_SOURCE_LABEL.get(lang),
                            draft.source_name
                        )),
                ),
        )
        .child(
            btn::icon("ds-close", IconName::X, t(L::HISTORY_EXPORT_CANCEL))
                .small()
                .disabled(!interactive)
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.close_default_style_modal(window, cx);
                })),
        );

    // 错误槽与说明槽固定高度：校验/写入错误出现时只改文字与颜色，不动输入框或卡片几何。
    let error_box = div()
        .id("ds-error-slot")
        .w_full()
        .h(px(48.0))
        .overflow_hidden()
        .children(draft.error.clone().map(|message| {
            div()
                .id("ds-error")
                .test_support()
                .role(Role::Alert)
                .aria_label(message.clone())
                .w_full()
                .whitespace_normal()
                .text_size(px(fs::META))
                .line_height(px(18.0))
                .text_color(ink.danger)
                .child(message)
        }));

    let left_column = div()
        .w(px(side_w))
        .h_full()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(space::S2))
        .child(crate::ui::subtitle_style::default_style_sample_card(
            app,
            &draft.style,
            &app.preview_font_family(&draft.style.font_name),
            t(L::DS_SAMPLE_TEXT),
            cx,
        ))
        .child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(space::S1))
                .child(
                    div()
                        .text_size(px(fs::META))
                        .font_weight(FontWeight(500.0))
                        .text_color(ink.fg)
                        .child(t(L::DS_NEW_NAME_LABEL)),
                )
                .child(
                    Input::new(draft.controls.preset_name_input())
                        .small()
                        .aria_label(t(L::DS_NEW_NAME_LABEL)),
                ),
        )
        .child(
            div()
                .w_full()
                .h(px(84.0))
                .overflow_hidden()
                .text_size(px(fs::META))
                .line_height(px(18.0))
                .whitespace_normal()
                .text_color(ink.muted)
                .child(t(L::DS_MODAL_HINT)),
        )
        .child(error_box);

    let cards = crate::ui::subtitle_style::default_style_parameter_cards(
        app,
        &draft.style,
        &draft.controls,
        interactive,
        window,
        cx,
    );
    let right_column = div()
        .flex_1()
        .min_w_0()
        .h_full()
        .relative()
        .child(
            div()
                .id("ds-controls-scroll")
                .test_support()
                .size_full()
                .track_scroll(&draft.scroll)
                .overflow_y_scroll()
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(space::S2))
                        .pr(px(size::SCROLLBAR_GUTTER + space::S1))
                        .children(cards),
                ),
        )
        .child(Scrollbar::vertical(&draft.scroll).mode(ScrollbarMode::Always));

    let body = div()
        .w_full()
        .flex_1()
        .min_h_0()
        .flex()
        .items_stretch()
        .gap(px(space::S4))
        .px(px(space::S5))
        .py(px(space::S3))
        .child(left_column)
        .child(right_column);

    let footer = div()
        .w_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(space::S2))
        .px(px(space::S5))
        .py(px(space::S3))
        .border_t_1()
        .border_color(ink.border)
        .child(
            btn::ghost("ds-cancel")
                .small()
                .label(t(L::HISTORY_EXPORT_CANCEL))
                .disabled(!interactive)
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.close_default_style_modal(window, cx);
                })),
        )
        .child(
            btn::primary("ds-confirm")
                .small()
                .label(t(L::DS_CONFIRM))
                .accessibility_label(t(L::DS_CONFIRM))
                .disabled(!interactive)
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.confirm_default_style_draft(window, cx);
                })),
        );

    let card = div()
        .id("default-style-modal")
        .test_support()
        .role(Role::Dialog)
        .aria_label(t(L::DS_MODAL_TITLE))
        .w(px(card_w))
        .h(px(card_h))
        .flex()
        .flex_col()
        .rounded(px(radius::CARD))
        .border_1()
        .border_color(ink.border)
        .bg(ink.bg)
        .shadow_lg()
        .overflow_hidden()
        .opacity(progress)
        .when(interactive, |el| el.occlude())
        .child(header)
        .child(body)
        .child(footer);

    let card: AnyElement = if interactive {
        card.track_focus(&draft.controls.focus)
            .focus_trap("default-style-modal", &draft.controls.focus)
            .into_any_element()
    } else {
        card.into_any_element()
    };

    div()
        .id("default-style-modal-layer")
        .test_support()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .id("ds-backdrop")
                .test_support()
                .absolute()
                .inset_0()
                .bg(black().alpha(0.32 * progress))
                .when(interactive, |el| {
                    el.on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, window, cx| {
                            this.close_default_style_modal(window, cx);
                            cx.stop_propagation();
                        }),
                    )
                }),
        )
        .child(div().relative().top(offset).child(card))
        .into_any_element()
}

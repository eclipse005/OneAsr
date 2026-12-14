use super::*;
use crate::app::transcript::TranscriptEditorState;
use gpui_kit::component::input::InputState;

fn field(
    input: &Entity<InputState>,
    label: &'static str,
    find: bool,
    window: &Window,
    cx: &App,
) -> Div {
    let ink = ink(cx);
    let focused = input.read(cx).focus_handle(cx).is_focused(window);
    div()
        .flex_1()
        .min_w_0()
        .h(px(28.))
        .pl(px(space::S2))
        .pr(px(if find { space::S1 } else { space::S2 }))
        .flex()
        .items_center()
        .gap(px(6.))
        .rounded(px(radius::CONTROL))
        .border_1()
        .border_color(if focused { ink.accent } else { ink.control })
        .bg(ink.raised)
        .when(find, |d| {
            d.child(Icon::new(IconName::Search).xsmall().text_color(ink.faint))
        })
        .child(
            div().flex_1().min_w_0().child(
                Input::new(input)
                    .appearance(false)
                    .focus_bordered(false)
                    .small()
                    .px_0()
                    .aria_label(label),
            ),
        )
}

pub(super) fn card(
    ed: &TranscriptEditorState,
    locked: bool,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> Option<AnyElement> {
    let sample = presence("transcript-search-presence", ed.search_open, window, cx);
    if !sample.should_render() {
        return None;
    }
    let expanded = ed.search_replace && !locked;
    let row = presence("transcript-replace-presence", expanded, window, cx);
    let ink = ink(cx);
    // 卡片退场时继续显示最后一帧的计数和颜色，避免读取已关闭的搜索会话。
    let cache = window.use_keyed_state("tr-search-count-cache", cx, |_, _| {
        std::cell::RefCell::new((false, String::new(), true))
    });
    if ed.search_open {
        let session = ed.state.read(cx).search_session();
        let matcher = &session.matcher;
        let empty = matcher.is_empty();
        let count = if empty {
            t(L::TR_SEARCH_NO_MATCH).to_string()
        } else {
            format!("{} / {}", matcher.current_match_index() + 1, matcher.len())
        };
        cache
            .read(cx)
            .replace((!session.query.is_empty(), count, empty));
    }
    let (show_count, count, empty) = cache.read(cx).borrow().clone();
    let icon = |id: &'static str, name, tip: &'static str| {
        btn::ghost(id)
            .small()
            .icon(Icon::new(name).small())
            .w(px(24.))
            .h(px(24.))
            .accessibility_label(tip)
            .tooltip(tip)
    };
    let toggle = icon(
        "tr-search-replace-toggle",
        if expanded {
            IconName::ChevronDown
        } else {
            IconName::ChevronRight
        },
        t(L::TR_REPLACE_TOGGLE_TIP),
    )
    .disabled(locked)
    .on_click(cx.listener(|this, _, window, cx| {
        if let Some(ed) = &mut this.transcript_editor {
            ed.search_replace = !ed.search_replace;
            let target = if ed.search_replace {
                &ed.replace_input
            } else {
                &ed.search_input
            };
            target.update(cx, |s, cx| s.focus(window, cx));
            cx.notify();
        }
    }));
    let case = icon(
        "tr-search-case",
        IconName::CaseSensitive,
        t(L::TR_CASE_SENSITIVE),
    )
    .w(px(20.))
    .h(px(20.))
    .rounded(px(radius::CONTROL))
    .text_color(ink.muted)
    .when(ed.search_case_sensitive, |b| {
        b.bg(ink.accent_soft).text_color(ink.accent_fg)
    })
    .on_click(cx.listener(|this, _, _, cx| {
        if let Some(ed) = &mut this.transcript_editor {
            ed.search_case_sensitive = !ed.search_case_sensitive;
            this.sync_transcript_search_query(cx);
        }
    }));
    let actions = div()
        .flex()
        .items_center()
        .gap(px(2.))
        .flex_shrink_0()
        .child(
            icon("tr-search-prev", IconName::ChevronUp, t(L::TR_SEARCH_PREV))
                .disabled(empty)
                .on_click(cx.listener(|this, _, _, cx| this.navigate_transcript_search(true, cx))),
        )
        .child(
            icon(
                "tr-search-next",
                IconName::ChevronDown,
                t(L::TR_SEARCH_NEXT),
            )
            .disabled(empty)
            .on_click(cx.listener(|this, _, _, cx| this.navigate_transcript_search(false, cx))),
        )
        .child(
            icon("tr-search-close", IconName::Close, t(L::TR_SEARCH_CLOSE)).on_click(
                cx.listener(|this, _, window, cx| this.close_transcript_search(window, cx)),
            ),
        );
    let find = div()
        .flex()
        .items_center()
        .gap(px(space::S1))
        .child(toggle)
        .child(
            field(
                &ed.search_input,
                t(L::TR_SEARCH_PLACEHOLDER),
                true,
                window,
                cx,
            )
            .child(case),
        )
        .when(show_count, |d| {
            d.child(
                div()
                    .id("tr-search-count")
                    .test_support()
                    .aria_label(count.clone())
                    .flex_shrink_0()
                    .px(px(space::S1))
                    .text_size(px(fs::META))
                    .font_features(crate::design::tabular())
                    .text_color(if empty { ink.danger } else { ink.muted })
                    .child(count),
            )
        })
        .child(actions);
    let wide = f32::from(window.viewport_size().width) >= TWO_PANE_MIN;
    Some(
        div()
            .id("transcript-search-bar")
            .test_support()
            .absolute()
            .top(px(space::S3))
            .right(px(space::S3))
            .w(px(if wide { 388. } else { 360. }))
            .max_w_full()
            .bg(ink.surface)
            .border_1()
            .border_color(ink.border)
            .rounded(px(radius::CARD))
            .shadow_md()
            .p(px(space::S2))
            .flex()
            .flex_col()
            .gap(px(space::S2))
            .occlude()
            // Input 已为 Tab 注册缩进动作，须在当前卡片上下文优先分派。
            .when(expanded, |d| d.key_context("TranscriptReplaceFields"))
            .on_action(
                cx.listener(|this, _: &crate::TranscriptCycleField, window, cx| {
                    if let Some(ed) = &this.transcript_editor {
                        let target = if ed.search_input.read(cx).focus_handle(cx).is_focused(window)
                        {
                            &ed.replace_input
                        } else {
                            &ed.search_input
                        };
                        target.update(cx, |s, cx| s.focus(window, cx));
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                }),
            )
            .child(find)
            .when(row.should_render(), |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::S1))
                        .pl(px(28.))
                        .child(field(
                            &ed.replace_input,
                            t(L::TR_REPLACE_PLACEHOLDER),
                            false,
                            window,
                            cx,
                        ))
                        .child(
                            btn::secondary("tr-replace-one")
                                .xsmall()
                                .h(px(28.))
                                .px(px(10.))
                                .min_w(px(48.))
                                .flex_shrink_0()
                                .border_1()
                                .border_color(ink.border)
                                .label(t(L::TR_REPLACE_ONE))
                                .disabled(empty || locked)
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.replace_transcript_matches(false, w, cx)
                                })),
                        )
                        .child(
                            btn::secondary("tr-replace-all")
                                .outline()
                                .xsmall()
                                .h(px(28.))
                                .px(px(10.))
                                .min_w(px(48.))
                                .flex_shrink_0()
                                .border_1()
                                .border_color(ink.border)
                                .label(t(L::TR_REPLACE_ALL))
                                .disabled(empty || locked)
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.replace_transcript_matches(true, w, cx)
                                })),
                        )
                        .with_animation(
                            "tr-replace-in",
                            motion::enter(motion::DUR_MICRO, cx.reduce_motion()),
                            move |d, p| d.opacity(p * row.progress),
                        ),
                )
            })
            .with_animation(
                "tr-search-in",
                motion::spring_pop_animation(cx.reduce_motion()),
                move |d, p| {
                    d.opacity((p * sample.progress).clamp(0., 1.))
                        .top(px(space::S3 + (p - 1.) * 8.))
                },
            )
            .into_any_element(),
    )
}

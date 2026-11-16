//! 热词屏：顶部是词组 Tab，下面是这一组的词条。
//!
//! 交互（`docs/design/screens.md` §5）：
//! - **改名走官方 Popover**：选中 Tab 名字后面的铅笔一开一个浮层（输入框 +
//!   删除），Esc / 点外即提交；没有"确定/取消"，**保存热词**才真正写盘。
//! - **删除**：选中 Tab 上的那个 ✕。
//! - 组多时 Tab 行横向滚动，"+" 跟在最后一个组后面。
//! - 组名在 Tab；词数与「保存热词」在顶条（与其他屏同一条基线）。

use gpui_kit::assets::IconName;
use gpui_kit::component::Selectable;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{Disableable, Icon, Sizable, Size};
use gpui_kit::*;

use crate::app::{DownloadTarget, OneAsrApp};
use crate::design::ink;
use crate::design::tokens::{fs, radius, size, space};
use crate::i18n::{self, L, t};

pub fn render(app: &OneAsrApp, window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let _ = window;

    // ── 组：官方 TabBar ──
    // 选中组的名字就是“当前上下文”；改名用一个挂在选中 Tab 铅笔上的
    // 官方 Popover，不再把 Tab 原地换成输入框（那会把整排 Tab 的宽度带走）。
    let current_id = app.hotword_current();
    let current_ix = current_id
        .as_deref()
        .and_then(|id| app.hotwords.groups.iter().position(|g| g.id == id))
        .unwrap_or(0);
    let mut tabs: Vec<Tab> = Vec::new();
    for (ix, group) in app.hotwords.groups.iter().enumerate() {
        let selected = ix == current_ix;
        let name = if group.name.is_empty() {
            t(L::HW_UNNAMED).to_owned()
        } else {
            group.name.clone()
        };
        let words = oneasr_core::hotword::count_group_words(&group.words);
        let group_id = group.id.clone();
        let for_click = group_id.clone();
        let mut tab = Tab::new()
            .label(name.clone())
            .aria_label(i18n::hotword_group_words(&name, words))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                // 点 Tab 只切换组；改名走旁边那颗铅笔，避免“再点一次就进编辑”
                // 这种没有可见提示的手势。
                this.commit_rename_hotword_group(cx);
                this.select_hotword_group(&for_click, cx);
            }));
        if selected {
            tab = tab.suffix(rename_popover(app, &group_id, &name, cx));
        }
        tabs.push(tab);
    }

    let add_group = Button::new("hotwords-add-group")
        .ghost()
        .small()
        .icon(IconName::Plus)
        .accessibility_label(t(L::HW_NEW_GROUP))
        .tooltip(t(L::HW_NEW_GROUP))
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.add_hotword_group(cx)));
    let tabs = div().id("hotword-tabs").w_full().pb(px(space::S2)).child(
        TabBar::new("hotword-tab-bar")
            .underline()
            .menu(app.hotwords.groups.len() > 1)
            .max_width(px(220.0))
            .selected_index(current_ix)
            .children(tabs)
            .suffix(add_group),
    );

    let banner = sensevoice_banner(app, cx);

    let Some(group) = app.hotword_current_group() else {
        let mut view = div()
            .flex_1()
            .w_full()
            .max_w(px(1100.0))
            .flex()
            .flex_col()
            .gap(px(space::S4));
        if let Some(banner) = banner {
            view = view.child(banner);
        }
        return view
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
        let for_key = word_owned.clone();
        chips = chips.child(
            div()
                .id(ElementId::Name(format!("word-{word_owned}").into()))
                .h(px(26.0))
                .pl(px(space::S2))
                .pr(px(space::S1))
                .flex()
                .items_center()
                .gap(px(space::S1))
                .rounded(px(radius::CONTROL))
                .border_1()
                .border_color(ink.border)
                .bg(ink.surface)
                .text_size(px(fs::META))
                .text_color(ink.fg)
                .child(word_owned.clone())
                .child(
                    // 只有这个小按钮删除；点词本身不再误删。
                    div()
                        .id(ElementId::Name(format!("word-del-{word_owned}").into()))
                        .role(Role::Button)
                        .aria_label(i18n::hotword_delete(&word_owned))
                        .accessibility_id(format!("word-{word_owned}"))
                        .size(px(20.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(radius::PILL))
                        .tab_index(0)
                        .focus_visible(|style| style.border_1().border_color(ink.accent))
                        .hover(|s| s.bg(ink.danger_soft))
                        .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, _, cx| {
                            if ev.keystroke.key == "enter" || ev.keystroke.key == " " {
                                this.remove_hotword(&for_key, cx);
                            }
                        }))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.remove_hotword(&for_click, cx)
                        }))
                        .child(
                            Icon::new(IconName::X)
                                .with_size(Size::Size(px(12.0)))
                                .text_color(ink.faint),
                        ),
                ),
        );
    }

    let mut view = div()
        .flex_1()
        .min_h_0()
        .w_full()
        .max_w(px(1100.0))
        .flex()
        .flex_col()
        .gap(px(space::S4));
    if let Some(banner) = banner {
        view = view.child(banner);
    }
    view = view.child(tabs).child(meta_row(app, cx));
    view.child(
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
            .child(word_entry(app, window, cx))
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

/// 热词模型未就绪时的提示条：不挡住词表编辑，只把“为什么不会生效”和
/// “去哪儿下载”说清楚。下载中显示真实进度与取消（契约 #41）。
fn sensevoice_banner(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> Option<AnyElement> {
    let status = app.sensevoice_status();
    if status.ready {
        return None;
    }
    let ink = ink(cx);
    let key = app.download_key(DownloadTarget::SenseVoice);
    let busy = app.downloading.get(&key).copied();

    let mut bar = div()
        .id("hotword-model-banner")
        .h(px(size::BANNER))
        .w_full()
        .flex()
        .items_center()
        .gap(px(space::S3))
        .px(px(space::S3))
        .rounded(px(radius::CONTROL))
        .bg(ink.accent_soft)
        .child(
            Icon::new(IconName::TriangleAlert)
                .with_size(Size::Size(px(16.0)))
                .text_color(ink.accent_fg),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(space::S1))
                .child(
                    div()
                        .text_size(px(fs::BODY))
                        .text_color(ink.accent_fg)
                        .child(t(L::HW_MODEL_MISSING)),
                )
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.accent_fg)
                        .child(t(L::HW_MODEL_HINT)),
                ),
        )
        .child(div().flex_1());

    if let Some(pct) = busy {
        bar = bar
            .child(
                Progress::new(ElementId::Name("hotword-model-progress".into()))
                    .value(pct as f32 / 100.0)
                    .w(px(140.0)),
            )
            .child(
                Button::new("hotword-model-cancel")
                    .ghost()
                    .small()
                    .icon(IconName::X)
                    .label(t(L::S_MODEL_CANCEL))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.cancel_download(DownloadTarget::SenseVoice, cx);
                    })),
            );
    } else {
        bar = bar.child(
            Button::new("hotword-model-download")
                .secondary()
                .small()
                .icon(IconName::Download)
                .label(t(L::HW_MODEL_DOWNLOAD))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.download_model(DownloadTarget::SenseVoice, cx);
                })),
        );
    }

    Some(bar.into_any_element())
}

/// 当前组的元信息：默认组、新任务默认。热词只服务中文，所以没有「适用语言」这一档了。
fn meta_row(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> Div {
    let ink = ink(cx);
    let Some(current) = app.hotword_current() else {
        return div();
    };
    let is_default = app.hotwords.default_group_id().as_deref() == Some(current.as_str());
    let enabled = app.hotwords.default_group_enabled;
    div()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .flex_wrap()
        .pb(px(space::S2))
        .child(
            Button::new("hw-default")
                .ghost()
                .small()
                .icon(IconName::Star)
                .label(if is_default {
                    t(L::HW_DEFAULT_BADGE)
                } else {
                    t(L::HW_SET_DEFAULT)
                })
                .selected(is_default)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.toggle_default_hotword_group(cx);
                })),
        )
        .child(
            // 第二个开关和「设为默认组」之间加一条竖线：两个开关挨着摆时，
            // 用户会以为右边这个是在开关左边的按钮。
            div()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .pl(px(space::S3))
                .border_l_1()
                .border_color(ink.border)
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.faint)
                        .child(t(L::HW_DEFAULT_ENABLED)),
                )
                .child(
                    Switch::new(ElementId::Name("hw-default-enabled".into()))
                        .checked(enabled)
                        .accessibility_label(t(L::HW_DEFAULT_ENABLED))
                        .on_click(cx.listener(|this, on: &bool, _, cx| {
                            this.set_default_hotword_enabled(*on, cx);
                        })),
                ),
        )
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(t(L::HW_DEFAULT_HINT)),
        )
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
    let save = Button::new("hotwords-save")
        .primary()
        .icon(IconName::Save)
        .label(t(L::HW_SAVE))
        .tooltip(if app.hotword_dirty {
            t(L::SAVE_SHORTCUT)
        } else {
            t(L::S_NO_CHANGES)
        })
        .disabled(!app.hotword_dirty)
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.save_hotwords(cx)));
    row.child(if app.hotword_dirty {
        save
    } else {
        crate::ui::quiet_disabled(save, &ink)
    })
    .into_any_element()
}

/// 词条区第一行：常驻输入框。中英文逗号 / 换行都能批量分隔，Enter 或「添加」提交，
/// 提交后清空但**不收起**——接着粘下一批就行。
fn word_entry(app: &OneAsrApp, window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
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
    let focused = state.read(cx).focus_handle(cx).is_focused(window);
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
                        .flex_1()
                        .min_w_0()
                        .max_w(px(720.0))
                        .h(px(size::CONTROL_FIELD))
                        .px(px(space::S3))
                        .flex()
                        .items_center()
                        .rounded(px(radius::CONTROL))
                        .border_1()
                        .border_color(if focused { ink.accent } else { ink.border })
                        .bg(ink.surface)
                        .child(
                            Input::new(state)
                                .appearance(false)
                                .focus_bordered(false)
                                .w_full()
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
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(t(L::HW_LANG_NOTE)),
        )
        .into_any_element()
}

/// 浮层里的点击回调（`Rc<dyn Fn>`，供 Button 的 `on_click` 直接取用）。
type ClickHandler = std::rc::Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// 选中 Tab 铅笔上的改名 Popover：Input + 删除。
///
/// 组名在 Tab 里保持稳定宽度；编辑面板浮在铅笔下方，Esc/点外即提交，
/// 删除只在编辑面板里出现（和原交互一致）。
fn rename_popover(app: &OneAsrApp, id: &str, name: &str, cx: &mut Context<OneAsrApp>) -> Popover {
    let input = app
        .hotword_rename
        .as_ref()
        .filter(|(group_id, _)| group_id == id)
        .map(|(_, state)| state.clone());
    let open = input.is_some();
    let can_delete = app.hotwords.groups.len() > 1;
    let id_open = id.to_owned();
    let on_open = cx.listener(move |this, open: &bool, window, cx| {
        if *open {
            this.begin_rename_hotword_group(&id_open, window, cx);
        } else {
            this.commit_rename_hotword_group(cx);
        }
    });
    let id_delete = id.to_owned();
    let delete: ClickHandler = std::rc::Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
        cx.stop_propagation();
        this.hotword_rename = None;
        this.request_remove_hotword_group_of(&id_delete, cx);
    }));
    let escape = std::rc::Rc::new(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
        if ev.keystroke.key.eq_ignore_ascii_case("escape") {
            // Esc 是取消，不是提交；点外面才是提交。
            this.cancel_rename_hotword_group(cx);
        }
    }));
    let tip = i18n::hotword_rename_tip(name);
    let trigger = Button::new(ElementId::Name(format!("hw-rename-trigger-{id}").into()))
        .ghost()
        .small()
        .icon(IconName::PenLine)
        .accessibility_label(tip.clone())
        .tooltip(tip)
        // 铅笔在 Tab 内部：别让点击再冒泡，把 Tab 的“点名字改名”重复触发一次。
        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.stop_propagation()));
    Popover::new(ElementId::Name(format!("hw-rename-popover-{id}").into()))
        .open(open)
        .on_open_change(move |open, window, cx| on_open(open, window, cx))
        .trigger(trigger)
        .content(move |_, _, _cx| {
            let Some(input) = input.as_ref() else {
                return div().into_any_element();
            };
            let mut body = div()
                .w(px(280.0))
                .p(px(space::S3))
                .flex()
                .flex_col()
                .gap(px(space::S2))
                .on_key_down({
                    let escape = escape.clone();
                    move |ev: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                        escape(ev, window, cx)
                    }
                })
                .child(Input::new(input).h(px(size::CONTROL_FIELD)));
            if can_delete {
                let delete = delete.clone();
                body = body.child(
                    div().flex().justify_end().child(
                        Button::new("hw-delete-group")
                            .danger()
                            .small()
                            .icon(IconName::Trash)
                            .label(t(L::HW_DELETE_GROUP))
                            .tooltip(t(L::HW_DELETE_GROUP_TIP))
                            .on_click(move |e, w, cx| delete(e, w, cx)),
                    ),
                );
            }
            body.into_any_element()
        })
}

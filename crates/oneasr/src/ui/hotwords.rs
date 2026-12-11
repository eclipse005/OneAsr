use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenu, PopupMenuItem};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Disableable, Icon, Sizable, Size};
use gpui_kit::*;

use crate::app::{DownloadTarget, OneAsrApp, hotword_group_is_default};
use crate::design::ink;
use crate::design::tokens::{fs, layout, radius, size, space};
use crate::i18n::{self, L, t};
use crate::ui::btn;

pub fn render(app: &OneAsrApp, window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let width = layout::Width::from_px(f32::from(window.viewport_size().width));
    let rail_w = match width {
        layout::Width::Wide | layout::Width::ExtraWide => 240.0,
        layout::Width::Medium => 212.0,
        layout::Width::Compact => 188.0,
    };

    let store = app.hotword_store();
    let current_id = app.hotword_current();
    let current_group = current_id.as_deref().and_then(|id| store.group(id));
    let banner = sensevoice_banner(app, cx);

    let mut rows = div()
        .id("hotword-group-list")
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_y_scrollbar()
        .pr(px(size::SCROLLBAR_GUTTER))
        .flex()
        .flex_col()
        .gap(px(space::S1));
    for group in &store.groups {
        let group_id = &group.id;
        let selected = current_group.is_some_and(|current| current.id == *group_id);
        let name = if group.name.is_empty() {
            t(L::HW_UNNAMED).to_owned()
        } else {
            group.name.clone()
        };
        let words = oneasr_core::hotword::count_group_words(&group.words);
        let is_default = hotword_group_is_default(store, group_id);
        let spec = hotword_tab_menu(app, group_id, cx);
        let for_click = group_id.clone();
        let for_key = group_id.clone();
        let mut row = div()
            .id(ElementId::Name(format!("hw-tab-{group_id}").into()))
            .test_support()
            .role(Role::Button)
            .aria_label(i18n::hotword_group_words(&name, words))
            .aria_selected(selected)
            .tab_index(0)
            .w_full()
            .flex_shrink_0()
            .min_h(px(34.0))
            .flex()
            .items_center()
            .gap(px(space::S2))
            .px(px(space::S2))
            .py(px(space::S1))
            .rounded(px(radius::CONTROL))
            .border_1()
            .border_color(if selected {
                ink.accent.alpha(0.45)
            } else {
                gpui_kit::transparent_black()
            })
            .bg(if selected {
                ink.accent_soft
            } else {
                gpui_kit::transparent_black()
            })
            .focus_visible(|style| style.border_color(ink.accent))
            .text_size(px(fs::BODY))
            .font_weight(if selected {
                FontWeight(500.0)
            } else {
                FontWeight(400.0)
            })
            .text_color(if selected { ink.accent_fg } else { ink.fg })
            .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key == "enter" || ev.keystroke.key == " " {
                    this.commit_rename_hotword_group(cx);
                    this.select_hotword_group(&for_key, cx);
                }
            }))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.commit_rename_hotword_group(cx);
                this.select_hotword_group(&for_click, cx);
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(name),
            );
        if !selected {
            row = row.hover(|style| style.bg(ink.hover));
        }
        if is_default {
            row = row.child(
                Icon::new(IconName::StarFill)
                    .with_size(Size::Size(px(12.0)))
                    .text_color(ink.accent),
            );
        }
        row = row.child(
            div()
                .flex_shrink_0()
                .text_size(px(fs::META))
                .font_features(crate::design::tabular())
                .text_color(if selected { ink.accent_fg } else { ink.faint })
                .child(words.to_string()),
        );
        rows =
            rows.child(row.context_menu(move |menu, window, cx| {
                hotword_tab_menu_items(&spec, menu, window, cx)
            }));
    }

    let add_group = btn::secondary("hotwords-add-group")
        .small()
        .icon(IconName::Plus)
        .label(t(L::HW_NEW_GROUP))
        .w_full()
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.add_hotword_group(cx)));
    let rail = div()
        .id("hotword-rail")
        .test_support()
        .w(px(rail_w))
        .flex_shrink_0()
        .min_h_0()
        .flex()
        .flex_col()
        .rounded(px(radius::CARD))
        .border_1()
        .border_color(ink.border)
        .bg(ink.raised)
        .pl(px(space::S3))
        .py(px(space::S3))
        .gap(px(space::S2))
        .child(div().w_full().pr(px(space::S3)).child(add_group))
        .child(rows);

    let Some(group) = current_group else {
        let mut view = div()
            .flex_1()
            .min_h_0()
            .w_full()
            .px(px(width.gutter()))
            .pb(px(width.gutter()))
            .flex()
            .flex_col()
            .gap(px(space::S4));
        if let Some(banner) = banner {
            view = view.child(banner);
        }
        return centered(view.child(crate::ui::empty_state(
            &ink,
            "hotwords-empty",
            IconName::List,
            t(L::HW_EMPTY),
            "",
            div().into_any_element(),
        )));
    };

    let group_id = group.id.clone();
    let words: Vec<&str> = group
        .words
        .split([',', '，', '\n'])
        .map(|w| w.trim())
        .filter(|w| !w.is_empty())
        .collect();
    let count = oneasr_core::hotword::count_group_words(&group.words);
    let name = if group.name.is_empty() {
        t(L::HW_UNNAMED).to_owned()
    } else {
        group.name.clone()
    };
    let is_default = hotword_group_is_default(store, &group_id);
    let can_delete = store.groups.len() > 1;

    // 飞行状态按词组分键：换组首帧只量测不飞。
    let fly_state = window.use_keyed_state(
        ElementId::Name(format!("hotword-fly-{group_id}").into()),
        cx,
        |_, _| crate::ui::motion::fly::FlyState::new(),
    );
    let fly_store = fly_state.read(cx).store.clone();
    let fly_now = cx.background_executor().now();
    let fly_words: Vec<String> = words.iter().map(|w| (*w).to_owned()).collect();
    let fly_chips_store = fly_store.clone();
    let fly_chips_words = fly_words.clone();
    let mut chips = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(space::S2))
        .on_children_prepainted(move |bounds, _window, _cx| {
            crate::ui::motion::fly::on_chips(&fly_chips_store, &fly_chips_words, bounds);
        });
    for word in &words {
        let word_owned = (*word).to_owned();
        let for_click = word_owned.clone();
        let for_key = word_owned.clone();
        let spec = hotword_word_menu(&word_owned, cx);
        let flying = crate::ui::motion::fly::is_flying(&fly_store, &word_owned, fly_now);
        chips = chips.child(
            div()
                .id(ElementId::Name(format!("word-{word_owned}").into()))
                .test_support()
                .h(px(26.0))
                .pl(px(space::S2))
                .pr(px(space::S1))
                .flex()
                .items_center()
                .gap(px(space::S1))
                .rounded(px(radius::CONTROL))
                .border_1()
                .border_color(ink.border)
                .bg(ink.raised)
                .opacity(if flying { 0.0 } else { 1.0 })
                .text_size(px(fs::META))
                .text_color(ink.fg)
                .context_menu(move |menu, window, cx| {
                    hotword_word_menu_items(&spec, menu, window, cx)
                })
                .child(word_owned.clone())
                .child(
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
                        .border_1()
                        .border_color(gpui_kit::transparent_black())
                        .tab_index(0)
                        .focus_visible(|style| style.border_color(ink.accent))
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

    let header = div()
        .pr(px(space::S5))
        .flex()
        .items_center()
        .gap(px(space::S2))
        .child(
            div()
                .min_w_0()
                .flex_1()
                .text_size(px(fs::CARD_TITLE))
                .font_weight(FontWeight(600.0))
                .text_color(ink.fg)
                .child(name.clone()),
        )
        .child(
            div()
                .flex_shrink_0()
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .font_features(crate::design::tabular())
                .child(count.to_string()),
        )
        .child(default_star(&group_id, is_default, cx))
        .child(rename_popover(app, &group_id, &name, cx))
        .child(
            btn::ghost(ElementId::Name(
                format!("hw-delete-group-{group_id}").into(),
            ))
            .small()
            .icon(IconName::Trash)
            .accessibility_label(t(L::HW_DELETE_GROUP))
            .tooltip(t(L::HW_DELETE_GROUP_TIP))
            .disabled(!can_delete)
            .on_click(cx.listener({
                let id = group_id.clone();
                move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.request_remove_hotword_group_of(&id, window, cx);
                }
            })),
        );

    let fly_area_store = fly_store.clone();
    let fly_area_words = fly_words.clone();
    let chip_area = div()
        .on_children_prepainted(move |bounds, window, cx| {
            crate::ui::motion::fly::on_area(&fly_area_store, &fly_area_words, bounds, window, cx);
        })
        .id("hotword-chips")
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_y_scrollbar()
        .pr(px(space::S5))
        .flex()
        .flex_col()
        .items_start()
        .gap(px(space::S3))
        .child(word_entry(app, window, cx, &fly_store))
        .child(if words.is_empty() {
            div()
                .text_size(px(fs::BODY))
                .text_color(ink.muted)
                .child(t(L::HW_GROUP_EMPTY))
                .into_any_element()
        } else {
            chips.into_any_element()
        })
        .children(crate::ui::motion::fly::layer(&fly_store, fly_now, &ink));

    let editor = div()
        .id("hotword-editor")
        .test_support()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .flex()
        .flex_col()
        .rounded(px(radius::CARD))
        .border_1()
        .border_color(ink.border)
        .bg(ink.surface)
        .pl(px(space::S5))
        .py(px(space::S5))
        .gap(px(space::S4))
        .child(header)
        .child(chip_area);

    let mut view = div()
        .flex_1()
        .min_h_0()
        .w_full()
        .px(px(width.gutter()))
        .pb(px(width.gutter()))
        .flex()
        .flex_col()
        .gap(px(space::S4));
    if let Some(banner) = banner {
        view = view.child(banner);
    }
    centered(
        view.child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .items_stretch()
                .gap(px(space::S4))
                .child(rail)
                .child(editor),
        ),
    )
}

struct HotwordWordMenu {
    copy: crate::ui::MenuHandler,
    remove: crate::ui::MenuHandler,
}

fn hotword_word_menu(word: &str, cx: &mut Context<OneAsrApp>) -> Rc<HotwordWordMenu> {
    let copy_text = word.to_owned();
    let copy = Rc::new(cx.listener(move |this, _, _, cx| {
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(copy_text.clone()));
        this.notice = Some(crate::app::Notice::ok(t(L::HW_WORD_COPIED).to_owned()));
        cx.notify();
    }));
    let remove_word = word.to_owned();
    let remove = Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
        this.remove_hotword(&remove_word, cx);
    }));
    Rc::new(HotwordWordMenu { copy, remove })
}

fn hotword_word_menu_items(
    spec: &Rc<HotwordWordMenu>,
    menu: PopupMenu,
    _window: &mut Window,
    _cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let copy = spec.copy.clone();
    let remove = spec.remove.clone();
    menu.item(
        PopupMenuItem::new(t(L::HW_COPY_WORD))
            .icon(IconName::Copy)
            .on_click(move |e, w, cx| (*copy)(e, w, cx)),
    )
    .item(PopupMenuItem::separator())
    .item(
        PopupMenuItem::new(t(L::HW_REMOVE_WORD))
            .icon(IconName::X)
            .danger()
            .on_click(move |e, w, cx| (*remove)(e, w, cx)),
    )
}

struct HotwordTabMenu {
    is_default: bool,
    can_delete: bool,
    rename: crate::ui::MenuHandler,
    toggle_default: crate::ui::MenuHandler,
    delete: crate::ui::MenuHandler,
}

fn hotword_tab_menu(
    app: &OneAsrApp,
    group_id: &str,
    cx: &mut Context<OneAsrApp>,
) -> Rc<HotwordTabMenu> {
    let rename_id = group_id.to_owned();
    let rename = Rc::new(cx.listener(move |this, _: &ClickEvent, window, cx| {
        this.select_hotword_group(&rename_id, cx);
        this.begin_rename_hotword_group(&rename_id, window, cx);
    }));
    let default_id = group_id.to_owned();
    let toggle_default = Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
        this.toggle_default_hotword_group_of(&default_id, cx);
    }));
    let delete_id = group_id.to_owned();
    let delete = Rc::new(cx.listener(move |this, _: &ClickEvent, window, cx| {
        this.request_remove_hotword_group_of(&delete_id, window, cx);
    }));
    Rc::new(HotwordTabMenu {
        is_default: hotword_group_is_default(app.hotword_store(), group_id),
        can_delete: app.hotword_store().groups.len() > 1,
        rename,
        toggle_default,
        delete,
    })
}

fn hotword_tab_menu_items(
    spec: &Rc<HotwordTabMenu>,
    menu: PopupMenu,
    _window: &mut Window,
    _cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let rename = spec.rename.clone();
    let toggle_default = spec.toggle_default.clone();
    let delete = spec.delete.clone();
    let default_label = if spec.is_default {
        t(L::HW_DEFAULT_CLEAR)
    } else {
        t(L::HW_DEFAULT_SET)
    };
    menu.item(
        PopupMenuItem::new(t(L::HW_RENAME))
            .icon(IconName::PenLine)
            .on_click(move |e, w, cx| (*rename)(e, w, cx)),
    )
    .item(
        PopupMenuItem::new(default_label)
            .icon(IconName::Star)
            .checked(spec.is_default)
            .on_click(move |e, w, cx| (*toggle_default)(e, w, cx)),
    )
    .item(PopupMenuItem::separator())
    .item(
        PopupMenuItem::new(t(L::HW_DELETE_GROUP))
            .icon(IconName::Trash)
            .danger()
            .disabled(!spec.can_delete)
            .on_click(move |e, w, cx| (*delete)(e, w, cx)),
    )
}

fn default_star(group_id: &str, is_default: bool, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let icon = if is_default {
        Icon::new(IconName::StarFill).text_color(ink.accent)
    } else {
        Icon::new(IconName::Star)
    };
    let tip = if is_default {
        t(L::HW_DEFAULT_CLEAR)
    } else {
        t(L::HW_SET_DEFAULT)
    };
    let id = group_id.to_owned();
    btn::ghost(ElementId::Name(format!("hw-default-{group_id}").into()))
        .small()
        .icon(icon)
        .toggled(is_default)
        .accessibility_label(t(L::HW_DEFAULT_BADGE))
        .tooltip(tip)
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            this.toggle_default_hotword_group_of(&id, cx);
        }))
        .into_any_element()
}

fn centered(view: Div) -> AnyElement {
    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .child(view)
        .into_any_element()
}

fn sensevoice_banner(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> Option<AnyElement> {
    let status = app.sensevoice_status();
    if status.ready {
        return None;
    }
    let ink = ink(cx);
    let key = app.download_key(DownloadTarget::SenseVoice);
    let busy = app.download_percent(&key);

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
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(fs::BODY))
                .text_color(ink.accent_fg)
                .child(t(L::HW_MODEL_MISSING)),
        )
        .child(div().flex_1());

    if let Some(pct) = busy {
        bar = bar
            .child(
                Progress::new(ElementId::Name("hotword-model-progress".into()))
                    .value(crate::ui::progress_percent(pct))
                    .w(px(140.0)),
            )
            .child(
                btn::ghost("hotword-model-cancel")
                    .small()
                    .icon(IconName::X)
                    .label(t(L::S_MODEL_CANCEL))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.cancel_download(DownloadTarget::SenseVoice, cx);
                    })),
            );
    } else {
        bar = bar.child(
            btn::secondary("hotword-model-download")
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

pub fn context(app: &OneAsrApp, cx: &App) -> AnyElement {
    let ink = ink(cx);
    let Some(group) = app.hotword_current_group() else {
        return div().into_any_element();
    };
    let count = oneasr_core::hotword::count_group_words(&group.words);
    let name = oneasr_core::hotword::display_name(group, oneasr_core::i18n::ui_lang());
    let ready = app.sensevoice_status().ready;
    div()
        .text_size(px(fs::META))
        .text_color(ink.muted)
        .child(i18n::hotword_context(&name, count, ready))
        .into_any_element()
}

pub fn actions(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let dirty = app.hotword_dirty();
    let mut row = div().flex().items_center().gap(px(space::S2));
    if dirty {
        row = row.child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.warn)
                .child(t(L::S_UNSAVED)),
        );
    }
    let save = btn::primary("hotwords-save")
        .icon(IconName::Save)
        .label(t(L::HW_SAVE))
        .tooltip(if dirty {
            t(L::SAVE_SHORTCUT)
        } else {
            t(L::S_NO_CHANGES)
        })
        .disabled(!dirty)
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.save_hotwords(cx)));
    row.child(save).into_any_element()
}

fn word_entry(
    app: &OneAsrApp,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
    fly_store: &crate::ui::motion::fly::FlyShared,
) -> AnyElement {
    let ink = ink(cx);
    let Some(state) = app.hotword_new_word.as_ref() else {
        return btn::secondary("hotwords-add-word")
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
    let fly_row_store = fly_store.clone();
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
                .on_children_prepainted(move |bounds, _window, _cx| {
                    crate::ui::motion::fly::on_input_row(&fly_row_store, bounds);
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h(px(size::CONTROL_FIELD))
                        .px(px(space::S3))
                        .flex()
                        .items_center()
                        .rounded(px(radius::CONTROL))
                        .border_1()
                        .border_color(if focused { ink.accent } else { ink.border })
                        .bg(ink.raised)
                        .child(
                            Input::new(state)
                                .appearance(false)
                                .focus_bordered(false)
                                .w_full()
                                .h(px(size::CONTROL_FIELD_INNER)),
                        ),
                )
                .child(
                    btn::secondary("hotwords-add-word-confirm")
                        .small()
                        .icon(IconName::Plus)
                        .label(t(L::HW_ADD_WORD))
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.commit_new_hotword_word(window, cx)
                        })),
                ),
        )
        .into_any_element()
}

type ClickHandler = std::rc::Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

fn rename_popover(app: &OneAsrApp, id: &str, name: &str, cx: &mut Context<OneAsrApp>) -> Popover {
    let input = app
        .hotword_rename
        .as_ref()
        .filter(|(group_id, _)| group_id == id)
        .map(|(_, state)| state.clone());
    let open = input.is_some();
    let can_delete = app.hotword_store().groups.len() > 1;
    let id_open = id.to_owned();
    let on_open = cx.listener(move |this, open: &bool, window, cx| {
        if *open {
            this.begin_rename_hotword_group(&id_open, window, cx);
        } else {
            this.commit_rename_hotword_group(cx);
        }
    });
    let id_delete = id.to_owned();
    let delete: ClickHandler =
        std::rc::Rc::new(cx.listener(move |this, _: &ClickEvent, window, cx| {
            cx.stop_propagation();
            this.request_remove_hotword_group_of(&id_delete, window, cx);
        }));
    let escape = std::rc::Rc::new(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
        if ev.keystroke.key.eq_ignore_ascii_case("escape") {
            this.cancel_rename_hotword_group(cx);
        }
    }));
    let tip = i18n::hotword_rename_tip(name);
    let trigger = btn::ghost(ElementId::Name(format!("hw-rename-trigger-{id}").into()))
        .small()
        .icon(IconName::PenLine)
        .accessibility_label(tip.clone())
        .tooltip(tip)
        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.stop_propagation()));
    let pop_in_id = ElementId::Name(format!("hw-rename-pop-in-{id}").into());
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
                        btn::danger("hw-delete-group")
                            .small()
                            .icon(IconName::Trash)
                            .label(t(L::HW_DELETE_GROUP))
                            .tooltip(t(L::HW_DELETE_GROUP_TIP))
                            .on_click(move |e, w, cx| delete(e, w, cx)),
                    ),
                );
            }
            // 受控 open 下官方外观动画看不见，补弹簧滑入（向下展开：自上方 10px 处滑入）。
            body.with_animation(
                pop_in_id.clone(),
                crate::design::motion::spring_pop_animation(),
                |this, p| this.opacity(p.clamp(0.0, 1.0)).top(px(-(1.0 - p) * 10.0)),
            )
            .into_any_element()
        })
}

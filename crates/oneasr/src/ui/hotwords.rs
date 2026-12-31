use std::rc::Rc;

use crate::ui::menu::{ContextMenuExt, OneAsrMenu, OneAsrMenuItem};
use gpui_kit::assets::IconName;
use gpui_kit::component::input::Input;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::{Disableable, Icon, Sizable, Size};
use gpui_kit::*;

use oneasr_core::ModelId;

use crate::app::{OneAsrApp, hotword_group_is_default};
use crate::design::tokens::{fs, layout, radius, size, space};
use crate::design::{Ink, ink};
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
    let banner = hotword_capability_banner(app, width.gutter(), cx);
    let group_scroll = app.hotword_group_scroll();

    let mut rows = div()
        .id("hotword-group-list")
        .test_support()
        .flex_1()
        .min_h_0()
        .w_full()
        .pr(px(size::SCROLLBAR_GUTTER))
        .flex()
        .flex_col()
        .gap(px(space::S1))
        .track_scroll(&group_scroll)
        .overflow_y_scroll();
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
        let row_focus = app.hotword_row_focus(group_id, cx);
        let rename_input = app
            .hotword_rename
            .as_ref()
            .filter(|(id, _)| id == group_id)
            .map(|(_, state)| state.clone());
        let mut row = div()
            .id(ElementId::Name(format!("hw-tab-{group_id}").into()))
            .test_support()
            .track_focus(&row_focus)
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
            .text_color(if selected { ink.accent_fg } else { ink.fg });
        if let Some(input_state) = rename_input {
            // 新建即在此行原地改名；输入框内部点击/Esc 不透传给词组行按钮。
            row = row.child(
                div()
                    .id(ElementId::Name(format!("hw-row-rename-{group_id}").into()))
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .h(px(24.0))
                    .px(px(space::S1))
                    .rounded(px(radius::CONTROL))
                    .border_1()
                    .border_color(ink.accent)
                    .bg(ink.raised)
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                        if ev.keystroke.key.eq_ignore_ascii_case("escape") {
                            cx.stop_propagation();
                            this.cancel_rename_hotword_group(window, cx);
                        }
                    }))
                    .child(
                        Input::new(&input_state)
                            .id(ElementId::Name(
                                format!("hotword-rename-input-{group_id}").into(),
                            ))
                            .aria_label(t(L::GROUP_NAME))
                            .appearance(false)
                            .focus_bordered(false)
                            .w_full()
                            .h(px(22.0)),
                    ),
            );
        } else {
            // 只挂 on_click：显式 focus 句柄的按钮在 Enter/Space 松开时会合成
            // 一次点击，再挂 on_key_down 会激活两次。
            row = row
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.commit_rename_hotword_group_no_focus(cx);
                    this.select_hotword_group(&for_click, window, cx);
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
        .on_click(
            cx.listener(|this, _: &ClickEvent, window, cx| this.add_hotword_group_in(window, cx)),
        );
    // 左轨贴窗口左缘：无圆角、无四边描边，只在与编辑区交界处留一条 1px 分隔线
    // （与侧边栏同一画法）；轨宽仍由响应式档位钉住，滚动条通道由列表的右内边距留出。
    let rail = div()
        .id("hotword-rail")
        .test_support()
        .w(px(rail_w))
        .flex_shrink_0()
        .min_h_0()
        .flex()
        .flex_col()
        .border_r_1()
        .border_color(ink.border)
        .bg(ink.raised)
        .pl(px(space::S3))
        .py(px(space::S3))
        .gap(px(space::S2))
        .child(div().w_full().pr(px(space::S3)).child(add_group))
        .child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .flex_col()
                .child(rows)
                .child(gpui_kit::base::Scrollbar::vertical(&group_scroll)),
        );

    let Some(group) = current_group else {
        // 零词组（删干净，或全新存储的初始态）：空态直接给新建入口，
        // 否则这页就成了没有出口的死路。空态只居中放标题与主操作，不再套白卡片。
        let new_group =
            btn::primary("hotwords-add-group")
                .icon(IconName::Plus)
                .label(t(L::HW_NEW_GROUP))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.add_hotword_group_in(window, cx)
                }))
                .into_any_element();
        let mut view = div().flex_1().min_h_0().w_full().flex().flex_col();
        if let Some(banner) = banner {
            view = view.child(banner);
        }
        return view
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .px(px(space::S4))
                    .child(crate::ui::empty_content(
                        &ink,
                        "hotwords-empty",
                        IconName::List,
                        t(L::HW_EMPTY),
                        t(L::HW_EMPTY_HINT),
                        new_group,
                    )),
            )
            .into_any_element();
    };

    let group_id = group.id.clone();
    // 磁盘里的词表可能带着重复词（外部编辑 / 旧文件）：渲染前按首次出现去重，
    // 保证词牌 ElementId 不碰撞。
    let mut seen_words: Vec<&str> = Vec::new();
    let words: Vec<&str> = group
        .words
        .split(['\r', '\n', ',', '，'])
        .map(|w| w.trim())
        .filter(|w| !w.is_empty())
        .filter(|w| {
            if seen_words.contains(w) {
                false
            } else {
                seen_words.push(w);
                true
            }
        })
        .collect();
    let count = oneasr_core::hotword::count_group_words(&group.words);
    let name = if group.name.is_empty() {
        t(L::HW_UNNAMED).to_owned()
    } else {
        group.name.clone()
    };
    let is_default = hotword_group_is_default(store, &group_id);

    // 飞行状态按词组分键：换组首帧只量测不飞。
    let fly_state = window.use_keyed_state(
        ElementId::Name(format!("hotword-fly-{group_id}").into()),
        cx,
        |_, _| crate::ui::motion::fly::FlyState::new(),
    );
    let fly_store = fly_state.read(cx).store.clone();
    let fly_scroll = fly_state.read(cx).scroll.clone();
    let fly_now = cx.background_executor().now();
    let reduce = cx.reduce_motion();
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
        let spec = hotword_word_menu(&word_owned, cx);
        let del_focus = crate::ui::keyed_tab_focus(
            window,
            cx,
            ElementId::Name(format!("word-del-focus-{word_owned}").into()),
        );
        // 飞行中 / 排队中 / 刚出现还没登记的词牌都隐身（占位不占视觉）：
        // 判定规则见 fly::chip_hidden——差这一步，新词牌会在落点先亮一帧。
        let hidden =
            crate::ui::motion::fly::is_chip_hidden(&fly_store, &word_owned, fly_now, reduce);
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
                .opacity(if hidden { 0.0 } else { 1.0 })
                .text_size(px(fs::META))
                .text_color(ink.fg)
                .context_menu(move |menu, window, cx| {
                    hotword_word_menu_items(&spec, menu, window, cx)
                })
                .child(word_owned.clone())
                .child({
                    let delete_label = i18n::hotword_delete(&word_owned);
                    div()
                        .id(ElementId::Name(format!("word-del-{word_owned}").into()))
                        .track_focus(&del_focus)
                        .role(Role::Button)
                        .aria_label(delete_label.clone())
                        .tooltip(move |window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(delete_label.clone())
                                .build(window, cx)
                        })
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
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.remove_hotword(&for_click, cx)
                        }))
                        .child(
                            Icon::new(IconName::X)
                                .with_size(Size::Size(px(12.0)))
                                .text_color(ink.faint),
                        )
                }),
        );
    }

    let header = div()
        .pr(px(space::S5))
        .flex()
        .items_center()
        .gap(px(space::S2))
        .child(group_name_editor(app, &group_id, &name, &ink, cx))
        .child(
            div()
                .flex_shrink_0()
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .font_features(crate::design::tabular())
                .child(count.to_string()),
        )
        .child(default_star(&group_id, is_default, cx))
        .child(
            btn::danger_icon(
                ElementId::Name(format!("hw-delete-group-{group_id}").into()),
                IconName::Trash,
                t(L::HW_DELETE_GROUP),
            )
            .small()
            .tooltip(t(L::HW_DELETE_GROUP_TIP))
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
    let fly_area_scroll = fly_scroll.clone();
    let chip_area = div()
        .on_children_prepainted(move |_bounds, window, cx| {
            if crate::ui::motion::fly::on_area(
                &fly_area_store,
                &fly_area_scroll,
                &fly_area_words,
                cx,
            ) {
                window.request_animation_frame();
            }
        })
        .id("hotword-chips")
        .test_support()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .track_scroll(&fly_scroll)
        .overflow_y_scroll()
        .pr(px(space::S5))
        .flex()
        .flex_col()
        .items_start()
        .gap(px(space::S3))
        .child(word_entry(app, window, cx, &fly_store, &fly_words))
        .child(if words.is_empty() {
            div()
                .text_size(px(fs::BODY))
                .text_color(ink.muted)
                .child(t(L::HW_GROUP_EMPTY))
                .into_any_element()
        } else {
            chips.into_any_element()
        })
        .children(crate::ui::motion::fly::layer(
            &fly_store, fly_now, &ink, reduce,
        ));

    // 视口可见区量测放在外层 wrapper 的第一个子元素（canvas 在 chip_area 之前
    // prepaint）：on_area 当帧拿到的就是本帧可见区，不落后一帧。
    let fly_viewport_store = fly_store.clone();
    let chip_area_with_viewport = div()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .child(
            canvas(
                move |bounds, _, _| {
                    crate::ui::motion::fly::on_viewport(&fly_viewport_store, bounds)
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0()
            .size_full(),
        )
        .child(chip_area)
        .child(gpui_kit::base::Scrollbar::vertical(&fly_scroll));

    // 编辑区与左轨一样贴边直角：外边距归零，靠左轨的 1px 右边框分栏；
    // 内容只在内部留 16px 呼吸（标题行与词牌区右缘再让出滚动条通道）。
    let editor = div()
        .id("hotword-editor")
        .test_support()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .flex()
        .flex_col()
        .bg(ink.surface)
        .pl(px(space::S4))
        .pt(px(space::S4))
        .pb(px(space::S3))
        .gap(px(space::S4))
        .child(header)
        .child(chip_area_with_viewport);

    let mut view = div().flex_1().min_h_0().w_full().flex().flex_col();
    if let Some(banner) = banner {
        view = view.child(banner);
    }
    view.child(
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .items_stretch()
            .child(rail)
            .child(editor),
    )
    .into_any_element()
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
    menu: OneAsrMenu,
    _window: &mut Window,
    _cx: &mut App,
) -> OneAsrMenu {
    let copy = spec.copy.clone();
    let remove = spec.remove.clone();
    menu.item(
        OneAsrMenuItem::new(t(L::HW_COPY_WORD))
            .icon(IconName::Copy)
            .on_click(move |e, w, cx| (*copy)(e, w, cx)),
    )
    .item(OneAsrMenuItem::separator())
    .item(
        OneAsrMenuItem::new(t(L::HW_REMOVE_WORD))
            .icon(IconName::X)
            .danger()
            .on_click(move |e, w, cx| (*remove)(e, w, cx)),
    )
}

struct HotwordTabMenu {
    is_default: bool,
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
        this.select_hotword_group(&rename_id, window, cx);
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
        rename,
        toggle_default,
        delete,
    })
}

fn hotword_tab_menu_items(
    spec: &Rc<HotwordTabMenu>,
    menu: OneAsrMenu,
    _window: &mut Window,
    _cx: &mut App,
) -> OneAsrMenu {
    let rename = spec.rename.clone();
    let toggle_default = spec.toggle_default.clone();
    let delete = spec.delete.clone();
    let default_label = if spec.is_default {
        t(L::HW_DEFAULT_CLEAR)
    } else {
        t(L::HW_DEFAULT_SET)
    };
    menu.item(
        OneAsrMenuItem::new(t(L::HW_RENAME))
            .icon(IconName::PenLine)
            .on_click(move |e, w, cx| (*rename)(e, w, cx)),
    )
    .item(
        OneAsrMenuItem::new(default_label)
            .icon(IconName::Star)
            .checked(spec.is_default)
            .on_click(move |e, w, cx| (*toggle_default)(e, w, cx)),
    )
    .item(OneAsrMenuItem::separator())
    .item(
        OneAsrMenuItem::new(t(L::HW_DELETE_GROUP))
            .icon(IconName::Trash)
            .danger()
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
    btn::icon(
        ElementId::Name(format!("hw-default-{group_id}").into()),
        icon,
        t(L::HW_DEFAULT_BADGE),
    )
    .small()
    .toggled(is_default)
    .tooltip(tip)
    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
        cx.stop_propagation();
        this.toggle_default_hotword_group_of(&id, cx);
    }))
    .into_any_element()
}

fn hotword_capability_banner(
    app: &OneAsrApp,
    gutter: f32,
    cx: &mut Context<OneAsrApp>,
) -> Option<AnyElement> {
    let state = app.hotword_banner();
    let needs_download = state.show_sensevoice_download();
    let warn_missing = state.missing_for_current();
    let text = state.text_in(app.ui_lang());
    let ink = ink(cx);
    let key = ModelId::SenseVoiceSmall.as_str();
    let busy = app.download_percent(key);

    // 四因素动态能力说明：模型能力、当前识别语言（auto 不宣称支持）、
    // SenseVoiceSmall 本地召回辅助就绪状态、默认组设置。文字允许折行，长句不破版。
    let mut bar = div()
        .id("hotword-model-banner")
        .test_support()
        .w_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(px(space::S3))
        .px(px(space::S3))
        .py(px(space::S2))
        .rounded(px(radius::CONTROL))
        .border_1()
        .border_color(ink.border)
        .bg(if warn_missing {
            ink.warn_soft
        } else {
            ink.raised
        })
        .child(
            Icon::new(if warn_missing {
                IconName::TriangleAlert
            } else {
                IconName::Info
            })
            .with_size(Size::Size(px(14.0)))
            .text_color(if warn_missing {
                ink.warn
            } else if state.enabled_for_current() {
                ink.accent
            } else {
                ink.muted
            }),
        )
        .child(
            div()
                .id("hotword-model-banner-text")
                .test_support()
                .role(Role::Label)
                .aria_label(text.clone())
                .flex_1()
                .min_w_0()
                .text_size(px(fs::META))
                .text_color(if warn_missing { ink.warn } else { ink.fg })
                .child(text),
        );

    if needs_download {
        if let Some(pct) = busy {
            bar = bar
                .child(
                    Progress::new(ElementId::Name("hotword-model-progress".into()))
                        .value(crate::ui::progress_percent(pct))
                        .w(px(140.0)),
                )
                .child(
                    btn::danger_ghost("hotword-model-cancel")
                        .small()
                        .icon(IconName::X)
                        .label(t(L::S_MODEL_CANCEL))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.cancel_download_id(ModelId::SenseVoiceSmall, cx);
                        })),
                );
        } else {
            bar = bar.child(
                btn::secondary("hotword-model-download")
                    .small()
                    .flex_shrink_0()
                    .icon(IconName::Download)
                    .label(format!(
                        "{} {}",
                        t(L::MODELS_ACT_DOWNLOAD),
                        crate::i18n::format_size(oneasr_core::model::model_total_bytes(
                            ModelId::SenseVoiceSmall
                        ))
                    ))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.download_model_id(ModelId::SenseVoiceSmall, cx);
                    })),
            );
        }
    }

    Some(
        div()
            .w_full()
            .flex_shrink_0()
            .px(px(gutter))
            .pt(px(space::S2))
            .child(bar)
            .into_any_element(),
    )
}

pub fn actions(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    let dirty = app.hotword_dirty();
    let mut row = div().flex().items_center().gap(px(space::S2));
    if dirty {
        row = row
            .child(
                div()
                    .text_size(px(fs::META))
                    .text_color(ink.warn)
                    .child(t(L::S_UNSAVED)),
            )
            .child(
                btn::danger_ghost("hotwords-discard")
                    .small()
                    .label(t(L::S_DISCARD))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.discard_hotwords(window, cx)
                    })),
            );
    }
    let has_group = app
        .hotword_current()
        .as_deref()
        .and_then(|id| app.hotword_store().group(id))
        .is_some();
    let save = btn::commit(
        "hotwords-save",
        crate::ui::policy::hotwords_save_is_primary(has_group),
    )
    .icon(IconName::Save)
    .label(t(L::HW_SAVE))
    .tooltip(if dirty {
        crate::i18n::shortcut(t(L::SAVE_SHORTCUT))
    } else {
        t(L::S_NO_CHANGES).to_owned()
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
    fly_words: &[String],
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
    let empty = state.read(cx).value().trim().is_empty();
    // 待飞与起飞期间抑制空框视觉 placeholder（aria_label 恒定保留无障碍名称）；
    // 飞行收尾/取消/reduce_motion 或用户已输入文字时恢复正常 placeholder。
    // 只在值不同时 set_placeholder，避免 render 期反复 notify。
    let fly_now = cx.background_executor().now();
    let reduce = cx.reduce_motion();
    let suppress = empty
        && crate::ui::motion::fly::flight_window_active(fly_store, fly_words, fly_now, reduce);
    let desired_placeholder: &str = if suppress {
        ""
    } else {
        t(L::HW_ADD_WORD_PLACEHOLDER)
    };
    let current_placeholder = state.read(cx).presentation().placeholder().to_string();
    if current_placeholder != desired_placeholder {
        let next = desired_placeholder.to_owned();
        state.update(cx, |input, cx| input.set_placeholder(next, window, cx));
    }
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
                                .id("hotword-word-input")
                                .aria_label(t(L::HW_ADD_WORD_PLACEHOLDER))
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
                        .disabled(empty)
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.commit_new_hotword_word(window, cx)
                        })),
                ),
        )
        .into_any_element()
}

/// 组名标题按钮：点击触发左侧词组列表对应行的行内改名（与新建词组同一入口、
/// 同一改名状态，全应用只挂载一个改名输入框）；删组走标题栏右侧删除按钮。
fn group_name_editor(
    app: &OneAsrApp,
    group_id: &str,
    name: &str,
    ink: &Ink,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let tip = i18n::hotword_rename_tip(name);
    let id_click = group_id.to_owned();
    let focus = app.hotword_group_name_focus(group_id, cx);
    div()
        .id(ElementId::Name(
            format!("hotword-group-name-{group_id}").into(),
        ))
        .test_support()
        .track_focus(&focus)
        .flex_1()
        .min_w_0()
        .px(px(space::S2))
        .py(px(2.0))
        .flex()
        .items_center()
        .rounded(px(radius::CONTROL))
        .border_1()
        .border_color(gpui_kit::transparent_black())
        .role(Role::Button)
        .aria_label(tip.clone())
        .tab_index(0)
        .focus_visible(|style| style.border_color(ink.accent).bg(ink.accent_soft))
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
        })
        .hover(|s| s.bg(ink.hover))
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.begin_rename_hotword_group(&id_click, window, cx);
        }))
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(fs::CARD_TITLE))
                .font_weight(FontWeight(600.0))
                .text_color(ink.fg)
                .child(name.to_owned()),
        )
        .into_any_element()
}

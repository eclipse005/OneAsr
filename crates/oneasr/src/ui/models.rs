use gpui_kit::assets::IconName;
use gpui_kit::base::Scrollbar;
use gpui_kit::component::hover_card::HoverCard;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::{Icon, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use gpui_kit::{BoxShadow, hsla, point};

use std::rc::Rc;

use crate::app::OneAsrApp;
use crate::design::tokens::{fs, radius, space};
use crate::design::{Ink, ink};
use crate::i18n::{L, t};
use crate::ui::btn;
use crate::ui::guide::base_card;
use oneasr_core::asr::ModelDirStatus;
use oneasr_core::{ModelId, ModelKind};

/// 内容区上限：1180 宽的窗口下不再把「状态/体积」甩到屏幕另一头。
const PAGE_MAX: f32 = 960.0;

const NAME_MIN: f32 = 200.0;
const STATE_COL: f32 = 120.0;
const SIZE_COL: f32 = 76.0;
const ACTION_COL: f32 = 148.0;
const ACTION_COL_COMPACT: f32 = 140.0;

/// 浮起高度。位移比底色更容易被眼睛抓到，3px 就够读成「抬起来」。
const LIFT_PX: f32 = 6.0;

/// 星标槽位：静态实心星与图标按钮同宽，默认项切换时按钮不跳位。
const DEFAULT_SLOT: f32 = 26.0;

pub fn context(_app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    div()
        .text_size(px(fs::META))
        .text_color(ink.muted)
        .child(t(L::MODELS_HINT))
        .into_any_element()
}

pub fn actions(app: &OneAsrApp, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let total = ModelId::all().count();
    let ready = ModelId::all()
        .filter(|id| {
            oneasr_core::asr::model_dir_status(*id, &app.model_home_dir(*id))
                == ModelDirStatus::Ready
        })
        .count();
    div()
        .flex()
        .items_center()
        .gap(px(space::S4))
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink(cx).muted)
                .child(crate::i18n::models_ready_summary(ready, total)),
        )
        .child(
            btn::ghost("models-open-root")
                .icon(IconName::FolderOpen)
                .label(t(L::MODELS_OPEN_ROOT))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.open_models_root(cx))),
        )
        .into_any_element()
}

/// 模型屏只回答一件事：本机有哪些模型、默认用哪套、缺的怎么补。
pub fn render(app: &OneAsrApp, window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let ink = ink(cx);
    // 880 宽（英文侧栏最宽）时体积列让位：宁可少一列，也不压扁名称与动作。
    let compact = window.viewport_size().width < px(1000.0);

    let mut groups = div().flex().flex_col().gap(px(space::S5));
    for kind in [ModelKind::Asr, ModelKind::Align, ModelKind::Hotword] {
        groups = groups.child(group(app, kind, compact, &ink, cx));
    }

    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .child(
            div()
                .id("models-scroll")
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .flex_col()
                .track_scroll(&app.models_scroll)
                .overflow_y_scroll()
                .child(
                    div()
                        .w_full()
                        .max_w(px(PAGE_MAX))
                        .flex()
                        .flex_col()
                        // 顶行浮起时要有的落脚空间，否则会被滚动区裁掉一截。
                        .pt(px(space::S2))
                        .child(groups),
                ),
        )
        .child(Scrollbar::vertical(&app.models_scroll))
        .into_any_element()
}

/// 组标题压成一行：标题 + 副标题同行，单行组（热词）不再头重脚轻。
fn group(
    app: &OneAsrApp,
    kind: ModelKind,
    compact: bool,
    ink: &Ink,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let (title, hint) = match kind {
        ModelKind::Asr => (t(L::MODELS_GROUP_ASR), t(L::MODELS_GROUP_ASR_HINT)),
        ModelKind::Align => (t(L::MODELS_GROUP_ALIGN), t(L::MODELS_GROUP_ALIGN_HINT)),
        ModelKind::Hotword => (t(L::MODELS_GROUP_HOTWORD), t(L::MODELS_GROUP_HOTWORD_HINT)),
    };

    let mut rows = div().flex().flex_col().gap(px(space::S2));
    for id in ModelId::of_kind(kind) {
        rows = rows.child(row(app, id, compact, ink, cx));
    }

    div()
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(space::S2))
                .pb(px(space::S2))
                .child(
                    div()
                        .text_size(px(fs::BODY))
                        .font_weight(FontWeight(600.0))
                        .text_color(ink.fg)
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .child(hint),
                ),
        )
        .child(rows)
}

fn row(
    app: &OneAsrApp,
    id: ModelId,
    compact: bool,
    ink: &Ink,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let lang = oneasr_core::i18n::ui_lang();
    let active = match id.kind() {
        ModelKind::Asr => app.settings.selected_asr_id() == id,
        ModelKind::Align => app.settings.selected_aligner_id() == id,
        ModelKind::Hotword => false,
    };
    let dir = app.model_home_dir(id);
    let percent = app.downloading.get(id.as_str()).copied();
    let status = oneasr_core::asr::model_dir_status(id, &dir);

    let (state_text, state_fg) = match percent {
        Some(pct) => (crate::i18n::models_downloading(pct), ink.accent),
        None => match status {
            ModelDirStatus::Ready => (t(L::MODELS_STATE_READY).to_owned(), ink.success),
            ModelDirStatus::Incomplete => (t(L::MODELS_STATE_INCOMPLETE).to_owned(), ink.warn),
            ModelDirStatus::Absent => (t(L::MODELS_STATE_ABSENT).to_owned(), ink.muted),
        },
    };

    // 名称只写模型本身：量化信息交给徽标，不在名字里重复一遍。
    let name = id.asr_base().label(lang);

    let mut tags = div().flex().items_center().gap(px(space::S1));
    if id.is_quantized() {
        tags = tags.child(fact_badge(t(L::MODELS_BADGE_INT8), ink));
    }

    let info_ink = *ink;

    let name_cell = div()
        .min_w(px(NAME_MIN))
        .flex_1()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .child(
            HoverCard::new(ElementId::Name(
                format!("models-info-{}", id.as_str()).into(),
            ))
            .open_delay(crate::design::motion::DUR_POPOVER)
            .anchor(Anchor::TopLeft)
            .trigger(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .child(
                        div()
                            .text_size(px(fs::BODY))
                            .font_weight(FontWeight(600.0))
                            .text_color(ink.fg)
                            .child(name),
                    )
                    .child(tags),
            )
            .content(move |_, _, _| info_card(id, active, &info_ink)),
        );

    let mut actions = div()
        .w(px(if compact {
            ACTION_COL_COMPACT
        } else {
            ACTION_COL
        }))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(space::S2));

    if percent.is_some() {
        actions = actions.child(
            btn::ghost(format!("models-cancel-{}", id.as_str()))
                .small()
                .icon(IconName::X)
                .accessibility_label(t(L::MODELS_ACT_CANCEL))
                .tooltip(t(L::MODELS_ACT_CANCEL))
                .on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.cancel_download_id(id, cx)),
                ),
        );
    } else if status != ModelDirStatus::Ready {
        let size = crate::i18n::format_size(oneasr_core::model::model_total_bytes(id));
        actions = actions.child(
            btn::ghost(format!("models-download-{}", id.as_str()))
                .small()
                .icon(IconName::Download)
                .accessibility_label(t(L::MODELS_ACT_DOWNLOAD))
                .tooltip(crate::i18n::models_download_tip(&size))
                .on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.download_model_id(id, cx)),
                ),
        );
    }

    // 默认项的星标跟热词组的收藏星一致：实心=当前默认，空心=点一下设为默认。
    if status == ModelDirStatus::Ready && id.kind() != ModelKind::Hotword {
        actions = actions.child(if active {
            div()
                .id(ElementId::Name(
                    format!("models-current-{}", id.as_str()).into(),
                ))
                .w(px(DEFAULT_SLOT))
                .flex()
                .items_center()
                .justify_center()
                .role(Role::Image)
                .aria_label(t(L::MODELS_DEFAULT_CURRENT))
                .child(Icon::new(IconName::StarFill).text_color(ink.accent))
                .into_any_element()
        } else {
            btn::ghost(ElementId::Name(
                format!("models-default-{}", id.as_str()).into(),
            ))
            .small()
            .icon(Icon::new(IconName::Star))
            .accessibility_label(t(L::MODELS_ACT_SET_DEFAULT))
            .tooltip(t(L::MODELS_ACT_SET_DEFAULT))
            .on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| this.set_default_model(id, cx)),
            )
            .into_any_element()
        });
    }

    actions = actions.child(
        btn::ghost(format!("models-open-{}", id.as_str()))
            .small()
            .icon(IconName::FolderOpen)
            .accessibility_label(t(L::MODELS_ACT_OPEN_DIR))
            .tooltip(t(L::MODELS_ACT_OPEN_DIR))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open_model_dir(id, cx))),
    );

    // 低频动作收进「…」：行内只留星标、下载、打开目录这三下最常用的。
    type MenuHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
    let custom_dir = app.settings.model_dir_is_custom(id);
    let pick: MenuHandler =
        Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| this.pick_model_dir(id, cx)));
    let reset: MenuHandler =
        Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| this.reset_model_dir(id, cx)));
    actions = actions.child(
        btn::ghost(ElementId::Name(
            format!("models-more-{}", id.as_str()).into(),
        ))
        .small()
        .icon(IconName::Ellipsis)
        .accessibility_label(t(L::MODELS_ACT_MORE))
        .tooltip(t(L::MODELS_ACT_MORE))
        .dropdown_menu(move |menu, _, _| {
            let pick = pick.clone();
            let reset = reset.clone();
            let mut menu = menu.item(
                PopupMenuItem::new(t(L::MODELS_MENU_PICK_DIR))
                    .on_click(move |e, w, cx| pick(e, w, cx)),
            );
            if custom_dir {
                menu = menu.item(
                    PopupMenuItem::new(t(L::MODELS_MENU_RESET))
                        .on_click(move |e, w, cx| reset(e, w, cx)),
                );
            }
            menu
        }),
    );

    let lift = app
        .models_hover
        .get(id.as_str())
        .copied()
        .unwrap_or(crate::app::ModelRowLift {
            lifted: false,
            epoch: 0,
            since: std::time::Instant::now(),
            from: 0.0,
        });
    let (lifted, epoch) = (lift.lifted, lift.epoch);
    let aria = format!("{} · {state_text}", name);

    // 视觉层：底色、描边、位移、阴影都在它身上。
    let card = div()
        .relative()
        .w_full()
        .flex()
        .items_center()
        .gap(px(space::S4))
        .px(px(space::S3))
        .py(px(space::S3))
        .rounded(px(radius::CARD))
        .border_1()
        .border_color(if active { ink.accent_soft } else { ink.border })
        .bg(if active { ink.accent_soft } else { ink.surface })
        .child(name_cell)
        .child(
            div()
                .w(px(STATE_COL))
                .flex_shrink_0()
                .text_size(px(fs::META))
                .text_color(state_fg)
                .child(state_text),
        )
        .when(!compact, |this| {
            this.child(
                div()
                    .w(px(SIZE_COL))
                    .flex_shrink_0()
                    .text_right()
                    .text_size(px(fs::META))
                    .text_color(ink.muted)
                    .child(crate::i18n::format_size(
                        oneasr_core::model::model_total_bytes(id),
                    )),
            )
        })
        .child(actions);

    // 没悬停过就不挂动画，免得首帧自己浮一下。
    let card = if epoch == 0 {
        card.into_any_element()
    } else {
        let anim_id = format!("models-lift-{}-{epoch}", id.as_str());
        card.with_animation(
            ElementId::Name(anim_id.into()),
            crate::design::motion::lift_animation(lift.from, lifted),
            move |this, t| this.top(px(-LIFT_PX * t)).shadow(lift_shadow(t)),
        )
        .into_any_element()
    };

    // 外壳不参与动画：它守住原来的位置与高度，鼠标停在下边缘时不会因为
    // 卡片抬起而脱离悬停区，也就不会 enter/leave 反复触发（曾经的抖动）。
    div()
        .id(ElementId::Name(
            format!("models-row-{}", id.as_str()).into(),
        ))
        .w_full()
        .role(Role::Row)
        .aria_label(aria)
        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
            this.set_model_row_hover(id, *hovered, cx);
        }))
        .child(card)
        .into_any_element()
}

/// 浮起的阴影：透明度跟着位移进度走，避免阴影"啪"地出现。
fn lift_shadow(t: f32) -> Vec<BoxShadow> {
    if t <= 0.001 {
        return Vec::new();
    }
    vec![BoxShadow {
        color: hsla(0.0, 0.0, 0.0, 0.16 * t),
        offset: point(px(0.0), px(8.0)),
        blur_radius: px(16.0),
        spread_radius: px(-4.0),
        inset: false,
    }]
}

/// 悬停信息面板：只放真实事实（语言 / 特点 / 适合 / 用途 / 体积 / 时间戳 / 量化）。
fn info_card(id: ModelId, active: bool, ink: &Ink) -> Div {
    let card = base_card(id);
    let lang = oneasr_core::i18n::ui_lang();

    let timing = match id.kind() {
        ModelKind::Asr => t(L::MODELS_TIMING_FROM_ALIGNER),
        ModelKind::Hotword => t(L::MODELS_TIMING_NONE),
        ModelKind::Align if id.strips_punctuation() => t(L::MODELS_TIMING_PER_CHAR),
        ModelKind::Align => t(L::MODELS_TIMING_WHOLE),
    };

    let mut panel = div()
        .w(px(340.0))
        .flex()
        .flex_col()
        .gap(px(space::S2))
        .p(px(space::S3))
        .bg(ink.surface)
        .border_1()
        .border_color(ink.border)
        .rounded(px(radius::CARD))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .pb(px(space::S1))
                .child(
                    div()
                        .text_size(px(fs::BODY))
                        .font_weight(FontWeight(600.0))
                        .text_color(ink.fg)
                        .child(id.asr_base().label(lang)),
                )
                .when(id.is_quantized(), |this| {
                    this.child(fact_badge(t(L::MODELS_BADGE_INT8), ink))
                })
                .when(active, |this| {
                    this.child(active_badge(t(L::MODELS_ACTIVE), ink))
                }),
        )
        .child(info_line(t(L::MODELS_INFO_LANGS), t(card.langs), ink))
        .child(info_line(t(L::MODELS_INFO_FIT), t(card.summary), ink))
        .child(info_line(t(L::MODELS_INFO_FOR), t(card.fit), ink))
        .child(info_line(
            t(L::MODELS_INFO_USE),
            format!("{} · {}", t(card.usage), t(card.when)),
            ink,
        ))
        .child(info_line(
            t(L::MODELS_INFO_SIZE),
            crate::i18n::format_size(oneasr_core::model::model_total_bytes(id)),
            ink,
        ))
        .child(info_line(t(L::MODELS_INFO_TIMING), timing, ink));

    // 原版模型若有量化版，面板里直接给出那个更小的选择。
    if id.kind() == ModelKind::Asr && !id.is_quantized() {
        let smaller = id.with_quant(true);
        if smaller != id {
            panel = panel.child(info_line(
                t(L::MODELS_INFO_QUANT),
                format!(
                    "{} · {}",
                    smaller.label(lang),
                    crate::i18n::format_size(oneasr_core::model::model_total_bytes(smaller))
                ),
                ink,
            ));
        }
    }

    panel
}

fn info_line(label: &'static str, value: impl IntoElement, ink: &Ink) -> Div {
    div()
        .flex()
        .items_start()
        .gap(px(space::S3))
        .child(
            div()
                .w(px(48.0))
                .flex_shrink_0()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .child(label),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(fs::META))
                .text_color(ink.fg)
                .child(value),
        )
}

fn active_badge(label: &'static str, ink: &Ink) -> Div {
    div()
        .px(px(6.0))
        .py(px(1.0))
        .rounded(px(radius::PILL))
        .bg(ink.accent)
        .text_size(px(10.5))
        .font_weight(FontWeight(600.0))
        .text_color(ink.surface)
        .child(label)
}

fn fact_badge(label: &'static str, ink: &Ink) -> Div {
    div()
        .px(px(6.0))
        .py(px(1.0))
        .rounded(px(radius::PILL))
        .bg(ink.raised)
        .border_1()
        .border_color(ink.border)
        .text_size(px(10.5))
        .text_color(ink.muted)
        .child(label)
}

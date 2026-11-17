//! 指南 → 说明书：功能与参数的查阅页。
//!
//! **这里的内容是设置屏的第二行说明的归宿。**
//! 设置行只留标签和控件；每条参数的“默认值、范围、和谁联动”都写在本文件的
//! 数据表里。新增/修改设置字段时，必须同时改这里。
//!
//! 版式按「查阅」设计，不按「阅读」：
//! * 参数章是三列定义表（参数名 / 说明 / 默认·范围），行高一致、列对齐，
//!   扫一列就能横向比较；不再是一条条堆三行文字。
//! * 功能章是两列卡片，和模型章同一套卡片语言。
//!
//! 文案全部走 `i18n::L` 的双语表。说明只写设置屏看不到的东西（默认值、范围、
//! 联动、副作用）：标签和一句话在设置屏已经有了，抄第二遍只会变成墙。

use gpui_kit::assets::IconName;
use gpui_kit::base::Scrollbar;
use gpui_kit::component::Icon;
use gpui_kit::component::Selectable;
use gpui_kit::component::Sizable;
use gpui_kit::component::button::{Button, ButtonGroup, ButtonVariants};
use gpui_kit::*;
use oneasr_core::i18n::Str;

use crate::app::OneAsrApp;
use crate::design::tokens::{fs, radius, size, space};
use crate::design::{Ink, ink};
use crate::i18n::{L, t};

/// 两列参数表 / 两列卡片要的窗口宽度；再窄就把说明并到标签下面。
const TWO_COLUMN_MIN_VIEWPORT: f32 = 1180.0;
/// 参数表第一列（参数名）。
const NAME_COL: f32 = 190.0;
/// 参数表第三列（默认 / 范围）。
const META_COL: f32 = 300.0;

/// 说明书的三章。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ManualTab {
    Features,
    Settings,
    Models,
}

impl ManualTab {
    pub const ALL: [Self; 3] = [Self::Features, Self::Settings, Self::Models];

    pub fn label(self) -> &'static str {
        match self {
            Self::Features => t(L::M_TAB_FEATURES),
            Self::Settings => t(L::M_TAB_SETTINGS),
            Self::Models => t(L::M_TAB_MODELS),
        }
    }
}

struct Feature {
    icon: IconName,
    title: Str,
    body: Str,
    points: &'static [Str],
}

const FEATURES: &[Feature] = &[
    Feature {
        icon: IconName::ListChecks,
        title: L::NAV_QUEUE,
        body: L::M_F_QUEUE_BODY,
        points: &[
            L::M_F_QUEUE_1,
            L::M_F_QUEUE_2,
            L::M_F_QUEUE_3,
            L::M_F_QUEUE_4,
        ],
    },
    Feature {
        icon: IconName::FileText,
        title: L::NAV_TRANSCRIPT,
        body: L::M_F_TR_BODY,
        points: &[L::M_F_TR_1, L::M_F_TR_2, L::M_F_TR_3, L::M_F_TR_4],
    },
    Feature {
        icon: IconName::Languages,
        title: L::NAV_HOTWORDS,
        body: L::M_F_HW_BODY,
        points: &[L::M_F_HW_1, L::M_F_HW_2, L::M_F_HW_3, L::M_F_HW_4],
    },
    Feature {
        icon: IconName::ChartColumn,
        title: L::NAV_STATS,
        body: L::M_F_STATS_BODY,
        points: &[L::M_F_STATS_1, L::M_F_STATS_2, L::M_F_STATS_3],
    },
    Feature {
        icon: IconName::FolderClock,
        title: L::NAV_HISTORY,
        body: L::M_F_HIST_BODY,
        points: &[L::M_F_HIST_1, L::M_F_HIST_2, L::M_F_HIST_3],
    },
];

struct ManualField {
    label: Str,
    body: Str,
    meta: Str,
}

struct ManualSection {
    title: Str,
    intro: Str,
    settings_section: usize,
    fields: &'static [ManualField],
}

const SECTIONS: &[ManualSection] = &[
    ManualSection {
        title: L::S_TAB_GENERAL,
        intro: L::S_GENERAL_DESC,
        settings_section: 0,
        fields: &[
            ManualField {
                label: L::S_UI_LANG,
                body: L::M_SET_UI_LANG,
                meta: L::M_META_UI_LANG,
            },
            ManualField {
                label: L::S_DEFAULT_LANG,
                body: L::M_SET_DEFAULT_LANG,
                meta: L::M_META_DEFAULT_LANG,
            },
            ManualField {
                label: L::S_SOUND,
                body: L::M_SET_SOUND,
                meta: L::M_META_SOUND,
            },
            ManualField {
                label: L::S_TRAY,
                body: L::M_SET_TRAY,
                meta: L::M_META_TRAY,
            },
            ManualField {
                label: L::S_BACKEND,
                body: L::M_SET_BACKEND,
                meta: L::M_META_BACKEND,
            },
        ],
    },
    ManualSection {
        title: L::S_TAB_OUTPUT,
        intro: L::S_OUTPUT_DESC,
        settings_section: 1,
        fields: &[
            ManualField {
                label: L::S_ALONGSIDE,
                body: L::M_SET_ALONGSIDE,
                meta: L::M_META_ALONGSIDE,
            },
            ManualField {
                label: L::S_OUTPUT_DIR,
                body: L::M_SET_OUTPUT_DIR,
                meta: L::M_META_OUTPUT_DIR,
            },
            ManualField {
                label: L::S_FORMATS,
                body: L::M_SET_FORMATS,
                meta: L::M_META_FORMATS,
            },
            ManualField {
                label: L::S_POLISH,
                body: L::M_SET_POLISH,
                meta: L::M_META_POLISH,
            },
            ManualField {
                label: L::S_HAN,
                body: L::M_SET_HAN,
                meta: L::M_META_HAN,
            },
            ManualField {
                label: L::S_SEGMENT,
                body: L::M_SET_SEGMENT,
                meta: L::M_META_SEGMENT,
            },
        ],
    },
    ManualSection {
        title: L::S_TAB_MODELS,
        intro: L::S_MODELS_DESC,
        settings_section: 2,
        fields: &[
            ManualField {
                label: L::S_ASR_MODEL,
                body: L::M_SET_ASR_MODEL,
                meta: L::M_META_ASR_MODEL,
            },
            ManualField {
                label: L::S_ASR_DIR,
                body: L::M_SET_ASR_DIR,
                meta: L::M_META_ASR_DIR,
            },
            ManualField {
                label: L::S_ASR_STATE,
                body: L::M_SET_ASR_STATE,
                meta: L::M_META_ASR_STATE,
            },
            ManualField {
                label: L::S_ALIGN_MODEL,
                body: L::M_SET_ALIGN_MODEL,
                meta: L::M_META_ALIGN_MODEL,
            },
            ManualField {
                label: L::S_ALIGN_DIR,
                body: L::M_SET_ALIGN_DIR,
                meta: L::M_META_ALIGN_DIR,
            },
            ManualField {
                label: L::S_ALIGN_STATE,
                body: L::M_SET_ALIGN_STATE,
                meta: L::M_META_ALIGN_STATE,
            },
            ManualField {
                label: L::S_SENSEVOICE_DIR,
                body: L::M_SET_HW_DIR,
                meta: L::M_META_HW_DIR,
            },
            ManualField {
                label: L::S_SENSEVOICE_STATE,
                body: L::M_SET_HW_STATE,
                meta: L::M_META_HW_STATE,
            },
        ],
    },
    ManualSection {
        title: L::S_TAB_SYSTEM,
        intro: L::S_SYSTEM_DESC,
        settings_section: 3,
        fields: &[
            ManualField {
                label: L::S_UPDATE,
                body: L::M_SET_UPDATE,
                meta: L::M_META_UPDATE,
            },
            ManualField {
                label: L::S_CONFIG_FILE,
                body: L::M_SET_CONFIG,
                meta: L::M_META_CONFIG,
            },
            ManualField {
                label: L::S_TASK_LOG,
                body: L::M_SET_LOG,
                meta: L::M_META_LOG,
            },
            ManualField {
                label: L::S_RESET_LABEL,
                body: L::M_SET_RESET,
                meta: L::M_META_RESET,
            },
        ],
    },
];

pub fn render(
    app: &OneAsrApp,
    tab: ManualTab,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let tabs = manual_tabs(tab, cx);
    // 两列卡片要够宽才排得下；窄窗落成一列，参数表的说明列也并到标签下面。
    let wide = window.viewport_size().width >= px(TWO_COLUMN_MIN_VIEWPORT);

    let body: AnyElement = match tab {
        ManualTab::Features => features(app, &ink),
        ManualTab::Settings => settings(app, wide, &ink, cx),
        // 模型章自己拥有滚动（卡片墙 + 缩放动画都在里面）；再套一层滚动容器
        // 就成了嵌套滚动，滚轮归属和布局都会被两边同时争。
        ManualTab::Models => super::guide_models::models(app, window, cx),
    };

    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .max_w(px(size::PAGE_MAX))
                .flex()
                .flex_col()
                .gap(px(space::S4))
                .child(tabs)
                .child(body),
        )
        .into_any_element()
}

fn manual_tabs(current: ManualTab, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let buttons: Vec<Button> = ManualTab::ALL
        .iter()
        .map(|tab| {
            Button::new(ElementId::Name(format!("manual-tab-{tab:?}").into()))
                .secondary()
                .label(tab.label())
                .selected(*tab == current)
        })
        .collect();
    ButtonGroup::new("manual-tabs")
        .outline()
        .children(buttons)
        .on_click(cx.listener(|this, ixs: &Vec<usize>, _, cx| {
            if let Some(ix) = ixs.first() {
                this.open_manual(ManualTab::ALL[*ix], cx);
            }
        }))
        .into_any_element()
}

/// 滚动区：正文唯一拥有者（滚动条也归它，不另开一层）。
fn scroll(app: &OneAsrApp, id: &'static str, content: impl IntoElement) -> AnyElement {
    // 滚动条必须是滚动容器的**兄弟**：挂在容器里会跟着内容一起滚，
    // 拖动时既不跟手、位置也不对。与文稿屏同一条做法。
    div()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .child(
            div()
                .id(ElementId::Name(format!("manual-scroll-{id}").into()))
                .flex_1()
                .min_h_0()
                .w_full()
                .px(px(space::S5))
                .track_scroll(&app.manual_scroll)
                .overflow_y_scroll()
                .child(div().w_full().child(content)),
        )
        .child(Scrollbar::vertical(&app.manual_scroll))
        .into_any_element()
}

fn features(app: &OneAsrApp, ink: &Ink) -> AnyElement {
    let mut grid = div()
        .w_full()
        .flex()
        .flex_wrap()
        .items_start()
        .gap(px(space::S4));
    for feature in FEATURES {
        grid = grid.child(card_slot(feature, ink));
    }
    // 奇数张时补一个空位：靠 flex_wrap + flex_1，最后一张要么被拉成整行，
    // 要么靠 max_w 停在固定像素——两者都不等于「和上面一样半宽」。
    // 补一个同宽的槽，宽度由布局自己算，换窗口大小也不会跑。
    if FEATURES.len() % 2 == 1 {
        grid = grid.child(div().flex_1().min_w(px(480.0)));
    }
    scroll(app, "features", grid)
}

fn card_slot(feature: &Feature, ink: &Ink) -> Div {
    div()
        .flex_1()
        .min_w(px(480.0))
        .child(feature_card(feature, ink))
}

fn feature_card(feature: &Feature, ink: &Ink) -> Div {
    let mut col = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(space::S2))
        .p(px(space::S4))
        .bg(ink.surface)
        .border_1()
        .border_color(ink.border)
        .rounded(px(radius::CARD))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(28.0))
                        .flex_shrink_0()
                        .rounded(px(radius::CONTROL))
                        .bg(ink.accent_soft)
                        .child(
                            Icon::new(feature.icon)
                                .size(px(16.0))
                                .text_color(ink.accent),
                        ),
                )
                .child(
                    div()
                        .text_size(px(fs::BODY))
                        .font_weight(FontWeight(600.0))
                        .text_color(ink.fg)
                        .child(t(feature.title)),
                ),
        )
        .child(
            div()
                .text_size(px(fs::BODY))
                .text_color(ink.muted)
                .whitespace_normal()
                .child(t(feature.body)),
        );
    for point in feature.points {
        col = col.child(
            div()
                .flex()
                .items_start()
                .gap(px(space::S2))
                .child(
                    div()
                        .mt(px(7.0))
                        .size(px(4.0))
                        .flex_shrink_0()
                        .rounded_full()
                        .bg(ink.faint),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(fs::META))
                        .text_color(ink.muted)
                        .whitespace_normal()
                        .child(t(*point)),
                ),
        );
    }
    col
}

fn settings(app: &OneAsrApp, wide: bool, ink: &Ink, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let mut col = div().w_full().flex().flex_col().gap(px(space::S6));
    for section in SECTIONS {
        col = col.child(section_block(section, wide, ink, cx));
    }
    scroll(app, "settings", col)
}

fn section_block(
    section: &ManualSection,
    wide: bool,
    ink: &Ink,
    cx: &mut Context<OneAsrApp>,
) -> Div {
    let ix = section.settings_section;
    let open = Button::new(ElementId::Name(format!("manual-open-settings-{ix}").into()))
        .ghost()
        .small()
        .icon(IconName::Settings)
        .label(t(L::M_OPEN_SETTINGS))
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.open_settings_section(ix, window, cx);
        }));
    let mut table = div()
        .w_full()
        .flex()
        .flex_col()
        .border_t_1()
        .border_color(ink.border)
        .child(table_header(wide, ink));
    for field in section.fields {
        table = table.child(field_row(field, wide, ink));
    }
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(space::S3))
        .child(
            div()
                .flex()
                .items_start()
                .justify_between()
                .gap(px(space::S4))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_basis(px(0.0))
                        .flex_col()
                        .gap(px(space::S1))
                        .child(
                            div()
                                .text_size(px(fs::SECTION))
                                .font_weight(FontWeight(600.0))
                                .text_color(ink.fg)
                                .child(t(section.title)),
                        )
                        .child(
                            div()
                                .text_size(px(fs::META))
                                .text_color(ink.muted)
                                .child(t(section.intro)),
                        ),
                )
                .child(div().flex_shrink_0().child(open)),
        )
        .child(table)
}

fn table_header(wide: bool, ink: &Ink) -> Div {
    let mut row = div()
        .flex()
        .items_center()
        .gap(px(space::S4))
        .py(px(space::S2))
        .border_b_1()
        .border_color(ink.border)
        .child(cell(NAME_COL, t(L::M_COL_NAME), ink.faint));
    if wide {
        row = row
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(fs::META))
                    .text_color(ink.faint)
                    .child(t(L::M_COL_BODY)),
            )
            .child(cell(META_COL, t(L::M_COL_DEFAULT), ink.faint));
    }
    row
}

fn field_row(field: &ManualField, wide: bool, ink: &Ink) -> Div {
    let mut row = div()
        .flex()
        .items_start()
        .gap(px(space::S4))
        .py(px(space::S3))
        .border_b_1()
        .border_color(ink.border)
        .child(
            div()
                .w(px(NAME_COL))
                .flex_shrink_0()
                .text_size(px(fs::BODY))
                .font_weight(FontWeight(600.0))
                .text_color(ink.fg)
                .child(t(field.label)),
        );
    if wide {
        row = row
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(fs::BODY))
                    .text_color(ink.muted)
                    .whitespace_normal()
                    .child(t(field.body)),
            )
            .child(
                div()
                    .w(px(META_COL))
                    .flex_shrink_0()
                    .font_features(crate::design::tabular())
                    .whitespace_normal()
                    .child(meta_value(t(field.meta), ink)),
            );
    } else {
        // 窄窗没有列可言：说明和默认值排到标签下面，但仍是两段分明的内容。
        row = row.child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(space::S1))
                .child(
                    div()
                        .text_size(px(fs::BODY))
                        .text_color(ink.muted)
                        .whitespace_normal()
                        .child(t(field.body)),
                )
                .child(
                    div()
                        .font_features(crate::design::tabular())
                        .whitespace_normal()
                        .child(meta_value(t(field.meta), ink)),
                ),
        );
    }
    row
}

/// 默认 · 范围：前者是「这次的取值」，后者是「还能选什么」。
///
/// 两种信息同级同色时整列只能被逐字读完；默认值加粗、范围退成浅色，
/// 扫一列就能先抓默认值，需要时再看范围。
fn meta_value(text: &str, ink: &Ink) -> Div {
    let (head, tail) = match text.split_once(" · ") {
        Some((head, tail)) => (head, Some(tail)),
        None => (text, None),
    };
    let mut row = div()
        .flex()
        .items_baseline()
        .gap(px(space::S1))
        .text_size(px(fs::META))
        .child(
            div()
                .text_color(ink.fg)
                .font_weight(FontWeight(600.0))
                .child(head.to_owned()),
        );
    if let Some(tail) = tail {
        row = row
            .child(div().text_color(ink.faint).child("·"))
            .child(div().text_color(ink.faint).child(tail.to_owned()));
    }
    row
}

fn cell(width: f32, label: &'static str, color: gpui_kit::Hsla) -> Div {
    div()
        .w(px(width))
        .flex_shrink_0()
        .text_size(px(fs::META))
        .text_color(color)
        .child(label)
}

#[cfg(test)]
mod tests {
    use super::{FEATURES, ManualTab, SECTIONS};

    /// 三个章节 + 四个设置块都要有内容；设置字段总数与设置屏对齐。
    #[test]
    fn manual_covers_every_settings_section() {
        assert_eq!(ManualTab::ALL.len(), 3);
        assert_eq!(SECTIONS.len(), 4);
        let sections: Vec<usize> = SECTIONS.iter().map(|s| s.settings_section).collect();
        assert_eq!(sections, vec![0, 1, 2, 3]);
        assert_eq!(SECTIONS.iter().map(|s| s.fields.len()).sum::<usize>(), 23);
        for section in SECTIONS {
            assert!(!section.fields.is_empty());
            for field in section.fields {
                assert!(!field.label.zh.is_empty() && !field.label.en.is_empty());
                assert!(!field.body.zh.is_empty() && !field.body.en.is_empty());
                assert!(!field.meta.zh.is_empty() && !field.meta.en.is_empty());
            }
        }
    }

    /// 功能章要覆盖五个功能，每项都要有说明和至少一条要点。
    #[test]
    fn manual_features_cover_the_product() {
        assert_eq!(FEATURES.len(), 5);
        for feature in FEATURES {
            assert!(!feature.body.zh.is_empty() && !feature.body.en.is_empty());
            assert!(feature.points.len() >= 3);
        }
    }

    /// 说明书的说明是**一列里的句子**，不是段落：中文超过 34 字就该拆或删。
    ///
    /// 断骨：把任意一条 `M_SET_*` 改回原来的长句，这条测试立刻报出是哪一条。
    #[test]
    fn manual_copy_stays_scannable() {
        const MAX_ZH: usize = 34;
        for section in SECTIONS {
            for field in section.fields {
                assert!(
                    field.body.zh.chars().count() <= MAX_ZH,
                    "参数说明太长（{} 字）：{} — {}",
                    field.body.zh.chars().count(),
                    field.label.zh,
                    field.body.zh
                );
            }
        }
        for feature in FEATURES {
            assert!(
                feature.body.zh.chars().count() <= MAX_ZH,
                "功能说明太长（{} 字）：{} — {}",
                feature.body.zh.chars().count(),
                feature.title.zh,
                feature.body.zh
            );
            for point in feature.points {
                assert!(
                    point.zh.chars().count() <= MAX_ZH,
                    "功能要点太长（{} 字）：{}",
                    point.zh.chars().count(),
                    point.zh
                );
            }
        }
    }
}

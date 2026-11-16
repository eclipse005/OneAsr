//! 指南 → 说明书：功能与参数的文字说明。
//!
//! **这里的内容是设置屏的第二行说明的归宿。**
//! 设置行只留标签和控件；每条参数的“它改什么、默认值、范围、和谁联动”
//! 都写在本文件的数据表里。新增/修改设置字段时，必须同时改这里。
//!
//! 文案全部走 `i18n::L` 的双语表；正文尽量复用 `S_*_DESC`，避免两处维护。

use gpui_kit::assets::IconName;
use gpui_kit::component::Selectable;
use gpui_kit::component::Sizable;
use gpui_kit::component::button::{Button, ButtonGroup, ButtonVariants};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::*;
use oneasr_core::i18n::Str;

use crate::app::OneAsrApp;
use crate::design::tokens::{fs, space};
use crate::design::{Ink, ink};
use crate::i18n::{L, t};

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
    title: Str,
    body: Str,
    points: &'static [Str],
}

const FEATURES: &[Feature] = &[
    Feature {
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
        title: L::NAV_TRANSCRIPT,
        body: L::M_F_TR_BODY,
        points: &[L::M_F_TR_1, L::M_F_TR_2, L::M_F_TR_3, L::M_F_TR_4],
    },
    Feature {
        title: L::NAV_HOTWORDS,
        body: L::M_F_HW_BODY,
        points: &[L::M_F_HW_1, L::M_F_HW_2, L::M_F_HW_3, L::M_F_HW_4],
    },
    Feature {
        title: L::NAV_HISTORY,
        body: L::M_F_HIST_BODY,
        points: &[L::M_F_HIST_1, L::M_F_HIST_2, L::M_F_HIST_3],
    },
    Feature {
        title: L::NAV_STATS,
        body: L::M_F_STATS_BODY,
        points: &[L::M_F_STATS_1, L::M_F_STATS_2, L::M_F_STATS_3],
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
    settings_tab: usize,
    fields: &'static [ManualField],
}

const SECTIONS: &[ManualSection] = &[
    ManualSection {
        title: L::S_TAB_GENERAL,
        intro: L::S_GENERAL_DESC,
        settings_tab: 0,
        fields: &[
            ManualField {
                label: L::S_UI_LANG,
                body: L::S_UI_LANG_DESC,
                meta: L::M_META_UI_LANG,
            },
            ManualField {
                label: L::S_DEFAULT_LANG,
                body: L::S_DEFAULT_LANG_DESC,
                meta: L::M_META_DEFAULT_LANG,
            },
            ManualField {
                label: L::S_SOUND,
                body: L::S_SOUND_DESC,
                meta: L::M_META_SOUND,
            },
            ManualField {
                label: L::S_TRAY,
                body: L::S_TRAY_DESC,
                meta: L::M_META_TRAY,
            },
        ],
    },
    ManualSection {
        title: L::S_TAB_OUTPUT,
        intro: L::S_OUTPUT_DESC,
        settings_tab: 1,
        fields: &[
            ManualField {
                label: L::S_ALONGSIDE,
                body: L::S_ALONGSIDE_DESC,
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
                body: L::S_POLISH_DESC,
                meta: L::M_META_POLISH,
            },
            ManualField {
                label: L::S_HAN,
                body: L::S_HAN_DESC,
                meta: L::M_META_HAN,
            },
            ManualField {
                label: L::S_SEGMENT,
                body: L::S_SEGMENT_DESC,
                meta: L::M_META_SEGMENT,
            },
        ],
    },
    ManualSection {
        title: L::S_TAB_MODELS,
        intro: L::S_MODELS_DESC,
        settings_tab: 2,
        fields: &[
            ManualField {
                label: L::S_ASR_MODEL,
                body: L::S_ASR_MODEL_DESC,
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
                body: L::S_ALIGN_DESC,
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
            ManualField {
                label: L::S_MODELS_RESET,
                body: L::S_MODELS_RESET_DESC,
                meta: L::M_META_MODELS_RESET,
            },
        ],
    },
    ManualSection {
        title: L::S_TAB_INFERENCE,
        intro: L::S_INFERENCE_DESC,
        settings_tab: 3,
        fields: &[
            ManualField {
                label: L::S_BACKEND,
                body: L::S_BACKEND_DESC,
                meta: L::M_META_BACKEND,
            },
            ManualField {
                label: L::S_MAX_TOKENS,
                body: L::S_MAX_TOKENS_DESC,
                meta: L::M_META_MAX_TOKENS,
            },
            ManualField {
                label: L::S_CHUNK_SEC,
                body: L::S_CHUNK_SEC_DESC,
                meta: L::M_META_CHUNK,
            },
        ],
    },
    ManualSection {
        title: L::S_TAB_SYSTEM,
        intro: L::S_SYSTEM_DESC,
        settings_tab: 4,
        fields: &[
            ManualField {
                label: L::S_UPDATE,
                body: L::S_UPDATE_DESC,
                meta: L::M_META_UPDATE,
            },
            ManualField {
                label: L::S_CONFIG_FILE,
                body: L::S_CONFIG_FILE_DESC,
                meta: L::M_META_CONFIG,
            },
            ManualField {
                label: L::S_TASK_LOG,
                body: L::S_TASK_LOG_DESC,
                meta: L::M_META_LOG,
            },
            ManualField {
                label: L::S_RESET_LABEL,
                body: L::S_RESET_DESC,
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
    let body: AnyElement = match tab {
        ManualTab::Features => scroll("features", features(&ink)),
        ManualTab::Settings => scroll("settings", settings(&ink, cx)),
        ManualTab::Models => super::guide_models::models(app, window, cx),
    };
    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(space::S4))
        .child(tabs)
        .child(body)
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

fn scroll(id: &'static str, content: impl IntoElement) -> AnyElement {
    div()
        .id(ElementId::Name(format!("manual-scroll-{id}").into()))
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_y_scrollbar()
        .child(div().w_full().max_w(px(980.0)).child(content))
        .into_any_element()
}

fn features(ink: &Ink) -> Div {
    let mut col = div().w_full().flex().flex_col().gap(px(space::S6));
    for feature in FEATURES {
        col = col.child(feature_section(feature, ink));
    }
    col
}

fn feature_section(feature: &Feature, ink: &Ink) -> Div {
    let mut col = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(space::S2))
        .pb(px(space::S5))
        .border_b_1()
        .border_color(ink.border)
        .child(
            div()
                .text_size(px(fs::SECTION))
                .font_weight(FontWeight(600.0))
                .text_color(ink.fg)
                .child(t(feature.title)),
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
                        .text_size(px(fs::BODY))
                        .text_color(ink.faint)
                        .child("·"),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(fs::BODY))
                        .text_color(ink.muted)
                        .whitespace_normal()
                        .child(t(*point)),
                ),
        );
    }
    col
}

fn settings(ink: &Ink, cx: &mut Context<OneAsrApp>) -> Div {
    let mut col = div().w_full().flex().flex_col().gap(px(space::S6));
    for section in SECTIONS {
        let tab = section.settings_tab;
        let open = Button::new(ElementId::Name(
            format!("manual-open-settings-{tab}").into(),
        ))
        .ghost()
        .small()
        .icon(IconName::Settings)
        .label(t(L::M_OPEN_SETTINGS))
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.open_settings_tab(tab, cx);
        }));
        let mut fields = div().w_full().flex().flex_col();
        for field in section.fields {
            fields = fields.child(field_row(field, ink));
        }
        col = col.child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(space::S2))
                .pb(px(space::S5))
                .border_b_1()
                .border_color(ink.border)
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_start()
                        .justify_between()
                        .gap(px(space::S4))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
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
                                        .text_size(px(fs::BODY))
                                        .text_color(ink.muted)
                                        .child(t(section.intro)),
                                ),
                        )
                        .child(div().flex_shrink_0().child(open)),
                )
                .child(fields),
        );
    }
    col
}

fn field_row(field: &ManualField, ink: &Ink) -> Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(space::S1))
        .py(px(space::S3))
        .border_b_1()
        .border_color(ink.border)
        .child(
            div()
                .text_size(px(fs::BODY))
                .font_weight(FontWeight(600.0))
                .text_color(ink.fg)
                .child(t(field.label)),
        )
        .child(
            div()
                .text_size(px(fs::BODY))
                .text_color(ink.muted)
                .whitespace_normal()
                .child(t(field.body)),
        )
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.faint)
                .font_features(crate::design::tabular())
                .child(t(field.meta)),
        )
}

#[cfg(test)]
mod tests {
    use super::{FEATURES, ManualTab, SECTIONS};

    /// 三个章节 + 五个设置分区都要有内容；设置字段总数与设置屏对齐。
    #[test]
    fn manual_covers_every_settings_tab() {
        assert_eq!(ManualTab::ALL.len(), 3);
        assert_eq!(SECTIONS.len(), 5);
        let tabs: Vec<usize> = SECTIONS.iter().map(|s| s.settings_tab).collect();
        assert_eq!(tabs, vec![0, 1, 2, 3, 4]);
        assert_eq!(SECTIONS.iter().map(|s| s.fields.len()).sum::<usize>(), 26);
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
}

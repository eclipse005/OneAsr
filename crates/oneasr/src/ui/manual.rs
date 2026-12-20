use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use oneasr_core::i18n::Str;

use crate::app::OneAsrApp;
use crate::design::tokens::{fs, layout, space};
use crate::design::{Ink, ink};
use crate::i18n::{L, t};

const NAME_COL: f32 = 190.0;

const META_COL: f32 = 300.0;

const PROSE_MAX_W: f32 = 640.0;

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
        title: L::SCR_QUEUE,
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
        title: L::SCR_TRANSCRIPT,
        body: L::M_F_TR_BODY,
        points: &[L::M_F_TR_1, L::M_F_TR_2, L::M_F_TR_3, L::M_F_TR_4],
    },
    Feature {
        icon: IconName::Captions,
        title: L::SCR_SUBTITLE_EDIT,
        body: L::M_F_SUBEDIT_BODY,
        points: &[
            L::M_F_SUBEDIT_1,
            L::M_F_SUBEDIT_2,
            L::M_F_SUBEDIT_3,
            L::M_F_SUBEDIT_4,
        ],
    },
    Feature {
        icon: IconName::Languages,
        title: L::SCR_HOTWORDS,
        body: L::M_F_HW_BODY,
        points: &[L::M_F_HW_1, L::M_F_HW_2, L::M_F_HW_3, L::M_F_HW_4],
    },
    Feature {
        icon: IconName::ChartColumn,
        title: L::SCR_STATS,
        body: L::M_F_STATS_BODY,
        points: &[L::M_F_STATS_1, L::M_F_STATS_2, L::M_F_STATS_3],
    },
    Feature {
        icon: IconName::FolderClock,
        title: L::SCR_HISTORY,
        body: L::M_F_HIST_BODY,
        points: &[L::M_F_HIST_1, L::M_F_HIST_2, L::M_F_HIST_3],
    },
    Feature {
        icon: IconName::Keyboard,
        title: L::M_TAB_SHORTCUTS,
        body: L::M_F_KEYS_BODY,
        points: &[L::M_F_KEYS_1, L::M_F_KEYS_2, L::M_F_KEYS_3],
    },
];

struct ManualField {
    label: Str,
    body: Str,
    meta: Str,
}

/// 说明书与设置页共用的分区。
///
/// 一个分区 = 一处决策的归属地：设置页的每一节、模型页的那一堆模型，
/// 在说明书里都有同名的一节。两边共用同一串分区说明（`L::S_*_DESC`），
/// 免得各写一份、慢慢说岔——说明书因此能当成设置页的「按分区查参数」。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ManualSection {
    General,
    Engine,
    Output,
    System,
    Models,
}

impl ManualSection {
    /// 说明书「参数」页签的全部分区。
    pub const ALL: [Self; 5] = [
        Self::General,
        Self::Engine,
        Self::Output,
        Self::System,
        Self::Models,
    ];

    /// 设置页上的分区（模型那一节在模型页上，不在设置页）。
    pub const SETTINGS: [Self; 4] = [Self::General, Self::Engine, Self::Output, Self::System];

    pub fn id(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Engine => "engine",
            Self::Output => "output",
            Self::System => "system",
            Self::Models => "models",
        }
    }

    pub fn title(self) -> Str {
        match self {
            Self::General => L::S_TAB_GENERAL,
            Self::Engine => L::S_TAB_ENGINE,
            Self::Output => L::S_TAB_OUTPUT,
            Self::System => L::S_TAB_SYSTEM,
            Self::Models => L::S_TAB_MODELS,
        }
    }
}

/// 说明书里的一节：一个分区 + 它那几行参数。
struct FieldBlock {
    section: ManualSection,
    fields: &'static [ManualField],
}

const BLOCKS: &[FieldBlock] = &[
    FieldBlock {
        section: ManualSection::General,
        fields: &[
            ManualField {
                label: L::S_UI_LANG,
                body: L::M_SET_UI_LANG,
                meta: L::M_META_UI_LANG,
            },
            ManualField {
                label: L::S_THEME,
                body: L::M_SET_THEME,
                meta: L::M_META_THEME,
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
        ],
    },
    FieldBlock {
        section: ManualSection::Engine,
        fields: &[
            ManualField {
                label: L::S_DEFAULT_LANG,
                body: L::M_SET_DEFAULT_LANG,
                meta: L::M_META_DEFAULT_LANG,
            },
            ManualField {
                label: L::S_BACKEND,
                body: L::M_SET_BACKEND,
                meta: L::M_META_BACKEND,
            },
            ManualField {
                label: L::S_VAD_REFINE,
                body: L::M_SET_VAD_REFINE,
                meta: L::M_META_VAD_REFINE,
            },
            ManualField {
                label: L::S_BATCH,
                body: L::M_SET_BATCH,
                meta: L::M_META_BATCH,
            },
            ManualField {
                label: L::SETTINGS_RESIDENT,
                body: L::M_SET_RESIDENT,
                meta: L::M_META_RESIDENT,
            },
        ],
    },
    FieldBlock {
        section: ManualSection::Output,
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
    FieldBlock {
        section: ManualSection::System,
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
                label: L::FEEDBACK,
                body: L::M_SET_FEEDBACK,
                meta: L::M_META_FEEDBACK,
            },
            ManualField {
                label: L::S_RESET_LABEL,
                body: L::M_SET_RESET,
                meta: L::M_META_RESET,
            },
        ],
    },
    FieldBlock {
        section: ManualSection::Models,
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
];

pub fn render(
    app: &OneAsrApp,
    tab: ManualTab,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let tabs = manual_tabs(tab, window, cx);

    let width = layout::Width::from_px(f32::from(window.viewport_size().width));
    let wide = width.is_wide();
    let gutter = width.gutter();

    let body: AnyElement = match tab {
        ManualTab::Features => features(app, width, &ink),
        ManualTab::Settings => settings(app, width, wide, &ink, window, cx),

        ManualTab::Models => scroll(
            app,
            "models",
            width,
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(space::S6))
                .child(super::guide_models::models(app, window, cx))
                .child(section_block(
                    BLOCKS
                        .iter()
                        .find(|block| block.section == ManualSection::Models)
                        .expect("models partition must exist in the field table"),
                    wide,
                    &ink,
                )),
        ),
    };

    // 页签区同样吃响应式阅读边距：顶部与正文同一条 gutter 缝，页签与
    // 内容之间不另加 gap——page_scroll 的顶部留白已经是正文的呼吸口。
    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .child(div().w_full().px(px(gutter)).pt(px(gutter)).child(tabs))
        .child(body)
        .into_any_element()
}

fn manual_tabs(current: ManualTab, window: &mut Window, cx: &mut Context<OneAsrApp>) -> AnyElement {
    let labels: Vec<&'static str> = ManualTab::ALL.iter().map(|tab| tab.label()).collect();
    let selected = ManualTab::ALL
        .iter()
        .position(|tab| *tab == current)
        .unwrap_or(0);
    div()
        .w_full()
        .flex()
        .child(crate::ui::segmented::segmented(
            "manual-tabs",
            &labels,
            &[],
            selected,
            window,
            cx,
            |this, ix, cx| this.open_manual(ManualTab::ALL[ix], cx),
        ))
        .into_any_element()
}

fn scroll(
    app: &OneAsrApp,
    id: &'static str,
    width: layout::Width,
    content: impl IntoElement,
) -> AnyElement {
    crate::ui::page_scroll(
        ElementId::Name(format!("manual-scroll-{id}").into()),
        &app.manual_scroll,
        width,
        content,
    )
}

fn features(app: &OneAsrApp, width: crate::design::tokens::layout::Width, ink: &Ink) -> AnyElement {
    use crate::design::tokens::layout::Width;
    let columns = match width {
        Width::Wide | Width::ExtraWide => 3,
        Width::Medium => 2,
        Width::Compact => 1,
    };
    let mut grid = div().w_full().flex().flex_col().gap(px(space::S4));
    for chunk in FEATURES.chunks(columns) {
        let mut row = div().w_full().flex().items_stretch().gap(px(space::S4));
        for feature in chunk {
            row = row.child(card_slot(feature, ink));
        }
        // 末行不足一整列时用空格补齐槽宽：不补的话最后一张会被 flex_1
        // 拉成整行横幅（七节功能在三列下就是 3+3+1）。
        for _ in chunk.len()..columns {
            row = row.child(div().flex_1().min_w_0());
        }
        grid = grid.child(row);
    }
    scroll(app, "features", width, grid)
}

fn card_slot(feature: &Feature, ink: &Ink) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .child(feature_card(feature, ink))
}

fn feature_card(feature: &Feature, ink: &Ink) -> Div {
    // 功能块不再套卡：网格的间距本身就是分隔，再套一层边框底色只是把
    // 说明文字包进一排空盒子。图标留一格槽位与标题对齐，不再垫底盒。
    let mut col = div()
        .w_full()
        .h_full()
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
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(28.0))
                        .flex_shrink_0()
                        .child(
                            Icon::new(feature.icon)
                                .size(px(20.0))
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
                .max_w(px(PROSE_MAX_W))
                .text_size(px(fs::BODY))
                .line_height(crate::design::line_body())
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
                .child({
                    let text = t(*point);
                    let cell = div()
                        .flex_1()
                        .min_w_0()
                        .max_w(px(PROSE_MAX_W))
                        .text_size(px(fs::BODY))
                        .line_height(crate::design::line_body())
                        .text_color(ink.muted)
                        .whitespace_normal();
                    if contains_shortcut_token(text) {
                        // 外层不再加 gap：词与词的间距写在片段尾部的 3px 上，
                        // 这样中文按字折行时字与字之间不会被 gap 撑开。
                        // 行高跟普通条目一样走父级的 line_body，不再另加一行间距。
                        cell.child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .w_full()
                                .min_w_0()
                                .children(render_with_keycaps(text, ink)),
                        )
                    } else {
                        cell.child(text)
                    }
                }),
        );
    }
    col
}

const SHORTCUT_TOKENS: &[&str] = &[
    "Ctrl+Shift+A",
    "Ctrl+O",
    "Ctrl+S",
    "Ctrl+Z",
    "Enter",
    "Delete",
    "Space",
    "Esc",
    "↑↓",
];

fn contains_shortcut_token(text: &str) -> bool {
    SHORTCUT_TOKENS.iter().any(|token| text.contains(token))
}

/// 快捷键之间的一段说明。拉丁文按空白切成单词（标点粘在词上）；
/// 没有空格的中文整段标成可折行，渲染时按字断开，不在字间插空。
#[derive(Debug, Clone, PartialEq, Eq)]
enum GuidePiece {
    Word(String),
    Soft(String),
    Keycap {
        token: &'static str,
        trailing: String,
    },
}

fn is_sticky_punct(c: char) -> bool {
    matches!(
        c,
        '.' | ','
            | ';'
            | ':'
            | '!'
            | '?'
            | ')'
            | ']'
            | '}'
            | '，'
            | '。'
            | '、'
            | '；'
            | '：'
            | '！'
            | '？'
            | '）'
            | '」'
            | '』'
    )
}

fn next_keycap(rest: &str) -> Option<(usize, &'static str)> {
    SHORTCUT_TOKENS
        .iter()
        .filter_map(|token| rest.find(token).map(|at| (at, *token)))
        .min_by(|a, b| a.0.cmp(&b.0).then(b.1.len().cmp(&a.1.len())))
}

fn take_sticky_punct(rest: &str) -> &str {
    let mut end = 0;
    for (i, ch) in rest.char_indices() {
        if is_sticky_punct(ch) {
            end = i + ch.len_utf8();
        } else {
            break;
        }
    }
    &rest[..end]
}

fn push_prose(out: &mut Vec<GuidePiece>, prose: &str) {
    for word in prose.split_whitespace() {
        if !word.is_ascii() {
            out.push(GuidePiece::Soft(word.to_owned()));
        } else {
            out.push(GuidePiece::Word(word.to_owned()));
        }
    }
}

fn split_guide_pieces(text: &str) -> Vec<GuidePiece> {
    let mut out = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let Some((at, token)) = next_keycap(rest) else {
            push_prose(&mut out, rest);
            break;
        };
        if at > 0 {
            push_prose(&mut out, &rest[..at]);
        }
        rest = &rest[at + token.len()..];
        let trailing = take_sticky_punct(rest);
        rest = &rest[trailing.len()..];
        out.push(GuidePiece::Keycap {
            token,
            trailing: trailing.to_owned(),
        });
    }
    out
}

fn with_gap(el: Div, gap: bool) -> AnyElement {
    el.when(gap, |el| el.pr(px(3.0))).into_any_element()
}

fn keycap_pill(token: &str, ink: &Ink) -> Div {
    div()
        .flex_shrink_0()
        .px(px(5.0))
        .py(px(1.0))
        .rounded(px(4.0))
        .border_1()
        .border_color(ink.control)
        .bg(ink.raised)
        .text_size(px(fs::META))
        .font_weight(FontWeight(500.0))
        .text_color(ink.fg)
        .whitespace_nowrap()
        .child(token.to_owned())
}

fn render_with_keycaps(text: &str, ink: &Ink) -> Vec<AnyElement> {
    let pieces = split_guide_pieces(text);
    let last = pieces.len().saturating_sub(1);
    let mut out = Vec::new();
    for (i, piece) in pieces.into_iter().enumerate() {
        let gap = i != last;
        match piece {
            GuidePiece::Word(word) => {
                out.push(with_gap(
                    div().flex_shrink_0().whitespace_nowrap().child(word),
                    gap,
                ));
            }
            GuidePiece::Soft(run) => {
                let chars: Vec<char> = run.chars().collect();
                let n = chars.len();
                for (j, ch) in chars.into_iter().enumerate() {
                    out.push(with_gap(
                        div()
                            .flex_shrink_0()
                            .whitespace_nowrap()
                            .child(ch.to_string()),
                        gap && j + 1 == n,
                    ));
                }
            }
            GuidePiece::Keycap { token, trailing } => {
                let mut group = div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .child(keycap_pill(token, ink));
                if !trailing.is_empty() {
                    group = group.child(div().flex_shrink_0().whitespace_nowrap().child(trailing));
                }
                out.push(with_gap(group, gap));
            }
        }
    }
    out
}

fn settings(
    app: &OneAsrApp,
    width: layout::Width,
    wide: bool,
    ink: &Ink,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let current = app.manual_section;
    let mut col = div().w_full().flex().flex_col().gap(px(space::S4));
    col = col.child(section_chips(current, window, cx));
    if let Some(block) = BLOCKS.iter().find(|block| block.section == current) {
        col = col.child(section_block(block, wide, ink));
    }
    scroll(app, "settings", width, col)
}

/// 分区切换：说明书里一次只讲一个分区，按分区查而不是一路翻到底。
fn section_chips(
    current: ManualSection,
    window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let labels: Vec<&'static str> = ManualSection::ALL
        .iter()
        .map(|section| t(section.title()))
        .collect();
    let selected = ManualSection::ALL
        .iter()
        .position(|section| *section == current)
        .unwrap_or(0);
    div()
        .w_full()
        .flex()
        .child(crate::ui::segmented::segmented(
            "manual-sections",
            &labels,
            &[],
            selected,
            window,
            cx,
            |this, ix, cx| this.set_manual_section(ManualSection::ALL[ix], cx),
        ))
        .into_any_element()
}

fn section_block(block: &FieldBlock, wide: bool, ink: &Ink) -> AnyElement {
    let mut table = div()
        .id(ElementId::Name(
            format!("manual-block-{}-table", block.section.id()).into(),
        ))
        .test_support()
        .w_full()
        .flex()
        .flex_col()
        .border_t_1()
        .border_color(ink.border)
        .child(table_header(wide, ink));
    for field in block.fields {
        table = table.child(field_row(field, wide, ink));
    }
    div()
        .id(ElementId::Name(
            format!("manual-block-{}", block.section.id()).into(),
        ))
        .test_support()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(space::S3))
        .child(
            div().flex().flex_col().gap(px(space::S1)).child(
                div()
                    .id(ElementId::Name(
                        format!("manual-block-{}-title", block.section.id()).into(),
                    ))
                    .test_support()
                    .text_size(px(fs::SECTION))
                    .font_weight(FontWeight(600.0))
                    .text_color(ink.fg)
                    .child(t(block.section.title())),
            ),
        )
        .child(table)
        .into_any_element()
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
                    .max_w(px(PROSE_MAX_W))
                    .text_size(px(fs::BODY))
                    .line_height(crate::design::line_body())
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
        row = row.child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(space::S1))
                .child(
                    div()
                        .max_w(px(PROSE_MAX_W))
                        .text_size(px(fs::BODY))
                        .line_height(crate::design::line_body())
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
    use super::{
        BLOCKS, FEATURES, GuidePiece, ManualSection, ManualTab, contains_shortcut_token,
        is_sticky_punct, split_guide_pieces,
    };
    use crate::i18n::L;

    /// 每个分区都要有自己的一节——说明书是设置的完整对照，不是零散几段。
    #[test]
    fn every_partition_has_its_own_section() {
        assert_eq!(ManualTab::ALL.len(), 3);
        assert_eq!(BLOCKS.len(), ManualSection::ALL.len());
        for part in ManualSection::ALL {
            let block = BLOCKS
                .iter()
                .find(|block| block.section == part)
                .unwrap_or_else(|| panic!("{} 没有对应的一节", part.id()));
            assert!(!block.fields.is_empty(), "{} 那一节是空的", part.id());
            for field in block.fields {
                assert!(!field.label.zh.is_empty() && !field.label.en.is_empty());
                assert!(!field.body.zh.is_empty() && !field.body.en.is_empty());
                assert!(!field.meta.zh.is_empty() && !field.meta.en.is_empty());
            }
        }
    }

    /// 设置页上的分区就是说明书里除模型以外的那几个：清单只住一处。
    #[test]
    fn the_settings_page_partitions_are_the_ones_without_models() {
        assert_eq!(ManualSection::SETTINGS.len(), ManualSection::ALL.len() - 1);
        for part in ManualSection::SETTINGS {
            assert_ne!(part, ManualSection::Models, "模型那一节在模型页上");
            assert!(
                BLOCKS.iter().any(|block| block.section == part),
                "{} 在说明书里没有对应的一节",
                part.id()
            );
        }
    }

    #[test]
    fn segment_numbers_match_the_pipeline_budget() {
        use crate::i18n::{L, t};
        use oneasr_core::sentence_boundary::subtitle_line_budget;

        let limits: Vec<u32> = ["short", "standard", "loose"]
            .iter()
            .map(|id| subtitle_line_budget(id, "zh").limit)
            .collect();
        assert_eq!(limits, vec![16, 22, 28]);

        let body = t(L::M_SET_SEGMENT);
        for limit in &limits {
            assert!(
                body.contains(&limit.to_string()),
                "说明里缺 {limit}：{body}"
            );
        }
        let meta = t(L::M_META_SEGMENT);
        assert!(
            meta.contains(&limits[1].to_string()),
            "默认值不是标准档：{meta}"
        );
    }

    #[test]
    fn manual_features_cover_the_product() {
        assert_eq!(FEATURES.len(), 7);
        // 字幕编辑是导航里的一页，说明书里必须有对应的一节（标题与导航同名）。
        assert_eq!(
            FEATURES
                .iter()
                .filter(|f| f.title.zh == crate::i18n::L::SCR_SUBTITLE_EDIT.zh)
                .count(),
            1,
            "缺字幕编辑那一节说明"
        );
        for feature in FEATURES {
            assert!(!feature.body.zh.is_empty() && !feature.body.en.is_empty());
            assert!(feature.points.len() >= 3);
        }
    }

    #[test]
    fn manual_copy_stays_scannable() {
        const MAX_ZH: usize = 34;
        for block in BLOCKS {
            for field in block.fields {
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
            // 快捷键那一节要按页面写实。键帽是拉丁文，34 字装不下三页各自的绑定。
            let max_zh = if feature.title.zh == L::M_TAB_SHORTCUTS.zh {
                120
            } else {
                MAX_ZH
            };
            assert!(
                feature.body.zh.chars().count() <= max_zh,
                "功能说明太长（{} 字）：{} — {}",
                feature.body.zh.chars().count(),
                feature.title.zh,
                feature.body.zh
            );
            for point in feature.points {
                assert!(
                    point.zh.chars().count() <= max_zh,
                    "功能要点太长（{} 字）：{}",
                    point.zh.chars().count(),
                    point.zh
                );
            }
        }
    }

    fn piece_text(piece: &GuidePiece) -> String {
        match piece {
            GuidePiece::Word(word) | GuidePiece::Soft(word) => word.clone(),
            GuidePiece::Keycap { token, trailing } => format!("{token}{trailing}"),
        }
    }

    /// 片段按原文顺序拼回去，只跳过片段之间原本就有的空白。
    fn assert_round_trip(src: &str) {
        let pieces = split_guide_pieces(src);
        assert!(!pieces.is_empty(), "{src}");
        let mut rest = src;
        for piece in &pieces {
            let text = piece_text(piece);
            assert!(!text.is_empty(), "空片段：{src}");
            assert!(
                !text.chars().all(char::is_whitespace),
                "空白片段：{text:?} in {src}"
            );
            rest = rest.trim_start_matches(char::is_whitespace);
            assert!(
                rest.starts_with(&text),
                "对不上 {src:?}：期望 {text:?}，剩下 {rest:?}"
            );
            rest = &rest[text.len()..];
            match piece {
                GuidePiece::Word(word) => {
                    assert!(
                        word.is_ascii() && !word.chars().any(char::is_whitespace),
                        "{word}"
                    );
                    assert_eq!(word.split_whitespace().count(), 1, "{word}");
                }
                GuidePiece::Soft(run) => {
                    assert!(!run.is_ascii(), "{run}");
                    assert!(!run.chars().any(char::is_whitespace), "{run}");
                }
                GuidePiece::Keycap { trailing, .. } => {
                    assert!(trailing.chars().all(is_sticky_punct), "{trailing:?}");
                }
            }
        }
        assert!(
            rest.trim_start_matches(char::is_whitespace).is_empty(),
            "剩下 {rest:?}，来自 {src}"
        );
    }

    #[test]
    fn english_enter_bullet_has_no_multi_word_token() {
        let src = L::M_F_TR_2.en;
        let pieces = split_guide_pieces(src);
        assert!(pieces.iter().any(|piece| {
            matches!(
                piece,
                GuidePiece::Keycap {
                    token: "Enter",
                    trailing
                } if trailing.is_empty()
            )
        }));
        assert!(
            pieces
                .iter()
                .any(|piece| matches!(piece, GuidePiece::Word(word) if word == "edit."))
        );
        assert!(
            pieces
                .iter()
                .any(|piece| matches!(piece, GuidePiece::Word(word) if word == "Backspace"))
        );
        for piece in &pieces {
            if let GuidePiece::Word(word) = piece {
                assert!(!word.contains(' '), "不可折的多词片段：{word}");
            }
        }
        assert_round_trip(src);
    }

    #[test]
    fn chinese_shortcut_bullets_keep_every_character() {
        let tr = split_guide_pieces(L::M_F_TR_2.zh);
        assert_eq!(
            tr,
            vec![
                GuidePiece::Soft("点击正文编辑，".into()),
                GuidePiece::Keycap {
                    token: "Enter",
                    trailing: String::new(),
                },
                GuidePiece::Soft("断行，行首按".into()),
                GuidePiece::Word("Backspace".into()),
                GuidePiece::Soft("合并。".into()),
            ]
        );
        let keys = split_guide_pieces(L::M_F_KEYS_3.zh);
        assert!(keys.iter().any(|piece| {
            matches!(
                piece,
                GuidePiece::Keycap {
                    token: "Ctrl+S",
                    ..
                }
            )
        }));
        assert!(keys.iter().any(|piece| {
            matches!(
                piece,
                GuidePiece::Keycap {
                    token: "Ctrl+Z",
                    ..
                }
            )
        }));
        assert!(
            keys.iter()
                .any(|piece| { matches!(piece, GuidePiece::Keycap { token: "Esc", .. }) })
        );
        for src in [L::M_F_TR_2.zh, L::M_F_KEYS_3.zh, L::M_F_KEYS_3.en] {
            assert_round_trip(src);
            let joined: String = split_guide_pieces(src).iter().map(piece_text).collect();
            let expected: String = src.chars().filter(|ch| !ch.is_whitespace()).collect();
            assert_eq!(joined, expected, "{src}");
        }
    }

    #[test]
    fn punctuation_after_a_keycap_is_not_its_own_gap() {
        assert_eq!(
            split_guide_pieces("Enter."),
            vec![GuidePiece::Keycap {
                token: "Enter",
                trailing: ".".into(),
            }]
        );
        assert_eq!(
            split_guide_pieces("Delete,"),
            vec![GuidePiece::Keycap {
                token: "Delete",
                trailing: ",".into(),
            }]
        );
        for src in ["[Enter].", "[Delete],"] {
            assert_round_trip(src);
            assert!(
                split_guide_pieces(src).iter().all(|piece| match piece {
                    GuidePiece::Word(word) | GuidePiece::Soft(word) => {
                        !word.chars().all(char::is_whitespace)
                    }
                    GuidePiece::Keycap { trailing, .. } =>
                        !trailing.chars().any(char::is_whitespace),
                }),
                "{src}"
            );
        }
    }

    #[test]
    fn the_longer_shortcut_wins_when_one_token_prefixes_another() {
        let pieces = split_guide_pieces(L::M_F_KEYS_2.en);
        assert!(pieces.iter().any(|piece| {
            matches!(
                piece,
                GuidePiece::Keycap {
                    token: "Ctrl+Shift+A",
                    ..
                }
            )
        }));
        assert!(!pieces.iter().any(|piece| {
            matches!(
                piece,
                GuidePiece::Keycap {
                    token: "Ctrl+S",
                    ..
                }
            )
        }));
        assert_round_trip(L::M_F_KEYS_2.zh);
        assert_round_trip(L::M_F_KEYS_2.en);
    }

    #[test]
    fn guide_shortcut_copy_is_honest_per_screen() {
        assert!(
            !L::M_F_KEYS_BODY.zh.contains("都可用键盘走完常用操作"),
            "不能再说三页共用同一套键"
        );
        assert!(!L::M_F_KEYS_BODY.en.contains("work across"));
        assert!(L::M_F_KEYS_BODY.zh.contains("字幕编辑"));
        assert!(L::M_F_KEYS_BODY.en.contains("Subtitle editing"));
        assert!(L::M_F_KEYS_1.zh.contains("语音转录") && L::M_F_KEYS_1.zh.contains("文稿匹配"));
        assert!(!L::M_F_KEYS_1.zh.contains("字幕编辑"));
        assert!(!L::M_F_KEYS_1.en.contains("Subtitle"));
        assert!(L::M_F_KEYS_1.zh.contains("Enter") && L::M_F_KEYS_1.zh.contains("Delete"));
        assert!(L::M_F_KEYS_2.zh.contains("Ctrl+O") && L::M_F_KEYS_2.zh.contains("Ctrl+Shift+A"));
        // 「Ctrl+S」是「Ctrl+Shift+A」的前缀，不能对原文做 contains。
        let keys2 = split_guide_pieces(L::M_F_KEYS_2.en);
        assert!(keys2.iter().any(|piece| {
            matches!(
                piece,
                GuidePiece::Keycap {
                    token: "Ctrl+Shift+A",
                    ..
                }
            )
        }));
        assert!(!keys2.iter().any(|piece| {
            matches!(
                piece,
                GuidePiece::Keycap {
                    token: "Ctrl+S",
                    ..
                }
            )
        }));
        assert!(L::M_F_KEYS_3.zh.contains("字幕编辑"));
        assert!(L::M_F_KEYS_3.zh.contains("Space") && L::M_F_KEYS_3.en.contains("plays"));
        assert!(L::M_F_KEYS_3.en.contains("seeks") && L::M_F_KEYS_3.en.contains("edits the cue"));
        assert!(L::M_F_KEYS_3.zh.contains("Ctrl+S") && L::M_F_KEYS_3.zh.contains("Ctrl+Z"));
        assert!(L::M_F_KEYS_3.en.contains("Esc") && L::M_F_KEYS_3.en.contains("cue edit"));
        for src in [
            L::M_F_KEYS_BODY.zh,
            L::M_F_KEYS_BODY.en,
            L::M_F_KEYS_1.zh,
            L::M_F_KEYS_1.en,
            L::M_F_KEYS_3.zh,
            L::M_F_KEYS_3.en,
        ] {
            assert_round_trip(src);
        }
    }

    #[test]
    fn every_shortcut_feature_round_trips_in_both_languages() {
        let mut seen = 0;
        for feature in FEATURES {
            for text in std::iter::once(feature.body).chain(feature.points.iter().copied()) {
                for src in [text.zh, text.en] {
                    if contains_shortcut_token(src) {
                        assert_round_trip(src);
                        seen += 1;
                    }
                }
            }
        }
        assert!(seen >= 12, "快捷键文案少了：{seen}");
    }
}

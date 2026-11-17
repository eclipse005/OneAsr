//! 指南 → 模型库：五张白色模型卡并排。
//!
//! 翻转是真正的中轴翻转：卡面是整层 SVG，翻牌只对整层做 scaleX = cos(πp)，
//! 原点在卡面中心；p 过 0.5 时正反切换，文字跟着整层缩放，不重排。
//! int8 不是单独一张卡，只是 0.6B / 1.7B 上的“可量化 int8”标签。

use std::f32::consts::PI;

use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::design::motion;
use crate::design::tokens::{fs, radius, space};
use crate::design::{Ink, ink};
use crate::i18n::{L, t};
use crate::ui::guide::{LIBRARY_ORDER, ModelCard, model_card};
use oneasr_core::i18n::{UiLang, ui_lang};

const CARD_W: f32 = 320.0;
const CARD_H: f32 = 448.0;
const WAVE: [f32; 28] = [
    10.0, 18.0, 26.0, 14.0, 30.0, 22.0, 38.0, 18.0, 28.0, 44.0, 24.0, 34.0, 16.0, 40.0, 30.0, 20.0,
    36.0, 26.0, 42.0, 18.0, 32.0, 24.0, 38.0, 14.0, 28.0, 20.0, 34.0, 12.0,
];

struct FaceLayer {
    data: String,
    color: Hsla,
}

pub(super) fn models(
    app: &OneAsrApp,
    _window: &mut Window,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let ink = ink(cx);
    let cards = LIBRARY_ORDER
        .iter()
        .filter_map(|id| model_card(*id))
        .map(|card| card_cell(app, card, &ink, cx))
        .collect::<Vec<_>>();

    let content = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(space::S5))
        .child(
            div()
                .flex()
                .items_end()
                .justify_between()
                .gap(px(space::S4))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(space::S1))
                        .child(
                            div()
                                .text_size(px(fs::SECTION))
                                .font_weight(FontWeight(600.0))
                                .text_color(ink.fg)
                                .child(t(L::MODEL_STAGE_TITLE)),
                        )
                        .child(
                            div()
                                .text_size(px(fs::META))
                                .text_color(ink.muted)
                                .child(t(L::MODEL_STAGE_HINT)),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_end()
                        .gap(px(space::S1))
                        .child(
                            div()
                                .text_size(px(fs::META))
                                .font_weight(FontWeight(600.0))
                                .text_color(ink.accent)
                                .child(t(L::MODEL_STAGE_COUNT)),
                        ),
                ),
        )
        .child(
            div()
                .w_full()
                .flex()
                .flex_wrap()
                .justify_center()
                .gap(px(space::S4))
                .children(cards),
        );

    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_y_scrollbar()
        .child(content)
        .into_any_element()
}

fn card_cell(
    app: &OneAsrApp,
    card: &'static ModelCard,
    ink: &Ink,
    cx: &mut Context<OneAsrApp>,
) -> AnyElement {
    let flipped = app.flipped_cards.contains(&card.id);
    let hovered = app.guide_hover == Some(card.id);
    let lang = ui_lang();
    let mut layers = face_layers(card.id, true, front_face(card, ink, lang), flipped);
    layers.extend(face_layers(
        card.id,
        false,
        back_face(card, ink, lang),
        flipped,
    ));

    let name = card.id.label(lang);
    let aria = format!(
        "{} · {}",
        name,
        if flipped {
            t(L::MODEL_FLIP_BACK)
        } else {
            t(L::MODEL_READ)
        }
    );
    let overlay = div()
        .id(ElementId::Name(
            format!("model-card-{}", card.id.as_str()).into(),
        ))
        .role(Role::Button)
        .aria_label(aria)
        .tab_index(0)
        .absolute()
        .inset_0()
        .rounded(px(radius::CARD))
        .when(hovered, |this| {
            this.border_1().border_color(ink.accent.opacity(0.55))
        })
        .focus_visible(|style| style.border_2().border_color(ink.accent))
        .on_click(
            cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_model_card(card.id, cx)),
        )
        .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, _, cx| {
            if ev.keystroke.key == "enter" || ev.keystroke.key == " " {
                this.toggle_model_card(card.id, cx);
                cx.stop_propagation();
            }
        }))
        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
            this.set_guide_hover_at((*hovered).then_some(card.id), cx);
        }));

    div()
        .relative()
        .w(px(CARD_W))
        .h(px(CARD_H))
        .children(layers)
        .child(overlay)
        // 不再做入场淡入：切换 tab 是在已有内容之间移动，等一段淡入只会
        // 让人以为在加载（同一页里的翻转动画已经说明了这是卡片）。
        .into_any_element()
}

fn face_layers(
    id: oneasr_core::ModelId,
    front: bool,
    layers: Vec<FaceLayer>,
    flipped: bool,
) -> Vec<AnyElement> {
    let side = if front { "front" } else { "back" };
    layers
        .into_iter()
        .enumerate()
        .map(|(index, layer)| {
            svg()
                .data(layer.data.as_bytes())
                .text_color(layer.color)
                .absolute()
                .top(px(0.0))
                .left(px(0.0))
                .w(px(CARD_W))
                .h(px(CARD_H))
                .with_spring(
                    ElementId::Name(format!("model-flip-{}-{side}-{index}", id.as_str()).into()),
                    SpringAnimation::new(motion::spring(motion::SPRING_FLIP)).to(flipped),
                    move |svg, phase| {
                        let p = phase.0.clamp(0.0, 1.0);
                        let c = (PI * p).cos();
                        let visible = if front { c >= 0.0 } else { c <= 0.0 };
                        svg.opacity(if visible { 1.0 } else { 0.0 })
                            .with_transformation(Transformation::scale(size(c.abs(), 1.0)))
                    },
                )
                .into_any_element()
        })
        .collect()
}

fn front_face(card: &'static ModelCard, ink: &Ink, lang: UiLang) -> Vec<FaceLayer> {
    let name = card.id.label(lang);
    let type_label = t(card.type_label);
    let summary = t(card.summary);
    // 卡面上的「特点」只有一行：超过一行就不是特点，是说明。
    let summary_lines = wrap_text(summary, 300.0, 15.0, 1);
    let tag = card.quant.map(t);
    let align = type_label == t(L::MODEL_TYPE_ALIGN);

    let base = svg_document(r##"<rect width="336" height="470" rx="10" fill="#000"/>"##);
    let art = svg_document(
        r##"<path d="M10 0H326A10 10 0 0 1 336 10V210H0V10A10 10 0 0 1 10 0Z" fill="#000"/>"##,
    );

    let mut details = String::new();
    details.push_str(r##"<g stroke="#000" stroke-width="1" stroke-opacity="0.07">"##);
    for i in 1..6 {
        let x = 336.0 * i as f32 / 6.0;
        details.push_str(&format!(r##"<line x1="{x}" y1="0" x2="{x}" y2="210"/>"##));
    }
    for i in 1..6 {
        let y = 210.0 * i as f32 / 6.0;
        details.push_str(&format!(r##"<line x1="0" y1="{y}" x2="336" y2="{y}"/>"##));
    }
    details.push_str("</g>");
    details.push_str(
        r##"<circle cx="168" cy="97" r="80" fill="none" stroke="#000" stroke-width="1" stroke-opacity="0.18"/><circle cx="168" cy="97" r="58" fill="none" stroke="#000" stroke-width="1" stroke-opacity="0.10"/>"##,
    );
    details.push_str(&svg_text(16.0, 30.0, 12.0, 500, 0.85, "start", card.family));
    details.push_str(
        r##"<rect x="296" y="12" width="24" height="24" rx="6" fill="#000" fill-opacity="0.10"/>"##,
    );
    if align {
        for y in [20.0_f32, 24.0, 28.0] {
            details.push_str(&format!(
                r##"<line x1="303" y1="{y}" x2="316" y2="{y}" stroke="#000" stroke-width="1.4" stroke-linecap="round" stroke-opacity="0.9"/>"##
            ));
        }
    } else {
        for (x, y1, y2) in [
            (304.0_f32, 22.0_f32, 28.0_f32),
            (310.0, 19.0, 31.0),
            (316.0, 23.0, 27.0),
        ] {
            details.push_str(&format!(
                r##"<line x1="{x}" y1="{y1}" x2="{x}" y2="{y2}" stroke="#000" stroke-width="1.4" stroke-linecap="round" stroke-opacity="0.9"/>"##
            ));
        }
    }
    details.push_str(&svg_text(
        168.0,
        120.0,
        56.0,
        600,
        1.0,
        "middle",
        card.watermark,
    ));
    details.push_str(r##"<g stroke="#000" stroke-width="2" stroke-linecap="round">"##);
    let wave_x = 168.0 - (WAVE.len() as f32 * 2.0 + 27.0 * 2.0) / 2.0;
    for (i, h) in WAVE.iter().enumerate() {
        let opacity = if i % 3 == 0 { 0.72 } else { 0.42 };
        details.push_str(&format!(
            r##"<line x1="{}" y1="194" x2="{}" y2="{}" stroke-opacity="{opacity}"/>"##,
            wave_x + i as f32 * 4.0,
            wave_x + i as f32 * 4.0,
            194.0 - h,
        ));
    }
    details.push_str("</g>");
    let tag_x = 16.0 + text_width(type_label, 12.0) + 8.0;
    let tag_text = tag.map(|q| svg_text(tag_x + 6.0, 260.0, 11.0, 500, 1.0, "start", q));
    let tag_body = if let Some(tag) = tag {
        format!(
            r##"<rect x="{tag_x}" y="247" width="{}" height="18" rx="6" fill="#000"/>"##,
            text_width(tag, 11.0) + 12.0
        )
    } else {
        String::new()
    };

    let mut text = String::new();
    text.push_str(&svg_text(16.0, 238.0, 17.0, 600, 1.0, "start", name));
    text.push_str(&svg_text(16.0, 259.0, 11.5, 400, 0.72, "start", type_label));
    if let Some(tag_text) = tag_text {
        text.push_str(&tag_text);
    }
    let mut tagline = String::new();
    for (line_index, line) in summary_lines.iter().enumerate() {
        tagline.push_str(&svg_text(
            16.0,
            292.0 + line_index as f32 * 20.0,
            16.0,
            600,
            1.0,
            "start",
            line,
        ));
    }
    text.push_str(
        r##"<line x1="16" y1="344" x2="320" y2="344" stroke="#000" stroke-width="1" stroke-opacity="0.12"/><line x1="16" y1="404" x2="320" y2="404" stroke="#000" stroke-width="1" stroke-opacity="0.12"/>"##,
    );
    let size = model_size(card.id);
    for (x, label, value) in [
        (16.0, t(L::MODEL_SIZE), size.as_str()),
        (121.0, t(L::MODEL_USAGE), t(card.usage)),
        (226.0, t(L::MODEL_WHEN), t(card.when)),
    ] {
        text.push_str(&svg_text(x, 366.0, 11.5, 400, 0.72, "start", label));
        text.push_str(&svg_text(x, 390.0, 15.5, 500, 1.0, "start", value));
    }
    text.push_str(
        r##"<rect x="0.5" y="0.5" width="335" height="469" rx="9.5" fill="none" stroke="#000" stroke-width="1" stroke-opacity="0.14"/>"##,
    );

    vec![
        FaceLayer {
            data: base,
            color: ink.surface,
        },
        FaceLayer {
            data: art,
            color: ink.accent_soft,
        },
        FaceLayer {
            data: svg_document(&details),
            color: ink.accent_fg,
        },
        FaceLayer {
            data: svg_document(&tag_body),
            color: ink.accent_soft,
        },
        // 特点单独一层：强调色 + 16px，正面第一眼看到的是它，不是型号名。
        FaceLayer {
            data: svg_document(&tagline),
            color: ink.accent,
        },
        FaceLayer {
            data: svg_document(&text),
            color: ink.fg,
        },
        FaceLayer {
            data: svg_document(&svg_text(
                16.0,
                438.0,
                12.0,
                500,
                1.0,
                "start",
                t(L::MODEL_READ),
            )),
            color: ink.accent,
        },
    ]
}

fn back_face(card: &'static ModelCard, ink: &Ink, lang: UiLang) -> Vec<FaceLayer> {
    let name = card.id.label(lang);
    let type_label = t(card.type_label);
    let tag = card.quant.map(t);
    let tag_x = 16.0 + text_width(type_label, 11.0) + 8.0;

    let base = svg_document(
        r##"<rect width="336" height="470" rx="10" fill="#000"/><rect x="0.5" y="0.5" width="335" height="469" rx="9.5" fill="none" stroke="#000" stroke-width="1" stroke-opacity="0.14"/>"##,
    );
    let mut details = String::new();
    details.push_str(&svg_text(
        320.0,
        34.0,
        11.0,
        400,
        0.72,
        "end",
        t(L::MODEL_FLIP_BACK),
    ));
    if let Some(tag) = tag {
        details.push_str(&format!(
            r##"<rect x="{tag_x}" y="42" width="{}" height="16" rx="5" fill="#000"/>"##,
            text_width(tag, 11.0) + 10.0
        ));
    }
    details.push_str(
        r##"<line x1="16" y1="176" x2="320" y2="176" stroke="#000" stroke-width="1" stroke-opacity="0.10"/>"##,
    );

    let mut text = String::new();
    text.push_str(&svg_text(16.0, 34.0, 14.0, 600, 1.0, "start", name));
    text.push_str(&svg_text(16.0, 52.0, 11.0, 400, 0.72, "start", type_label));
    if let Some(tag) = tag {
        text.push_str(&svg_text(tag_x + 5.0, 53.0, 11.0, 500, 1.0, "start", tag));
    }
    text.push_str(&svg_text(
        16.0,
        84.0,
        12.0,
        600,
        1.0,
        "start",
        t(L::MODEL_FIT),
    ));
    text.push_str(&svg_text(
        176.0,
        84.0,
        12.0,
        600,
        1.0,
        "start",
        t(L::MODEL_AVOID),
    ));
    let mut fit_y = 104.0;
    for item in card.fit.iter() {
        let lines = wrap_text(t(*item), 138.0, 11.0, 2);
        text.push_str(&svg_text(16.0, fit_y, 11.0, 400, 0.74, "start", "·"));
        for (line_ix, line) in lines.iter().enumerate() {
            text.push_str(&svg_text(
                26.0,
                fit_y + line_ix as f32 * 13.0,
                11.0,
                400,
                0.78,
                "start",
                line,
            ));
        }
        fit_y += 13.0 * lines.len() as f32;
    }
    let mut avoid_y = 104.0;
    for item in card.avoid.iter() {
        let lines = wrap_text(t(*item), 134.0, 11.0, 2);
        text.push_str(&svg_text(176.0, avoid_y, 11.0, 400, 0.74, "start", "·"));
        for (line_ix, line) in lines.iter().enumerate() {
            text.push_str(&svg_text(
                186.0,
                avoid_y + line_ix as f32 * 13.0,
                11.0,
                400,
                0.78,
                "start",
                line,
            ));
        }
        avoid_y += 13.0 * lines.len() as f32;
    }
    text.push_str(&svg_text(
        16.0,
        198.0,
        12.0,
        600,
        1.0,
        "start",
        t(L::MODEL_SPECS),
    ));
    let fields = [
        (t(L::MODEL_TYPE), t(card.type_label).to_owned()),
        (t(L::MODEL_PARAM), card.params.to_owned()),
        (t(L::MODEL_PRECISION), card.precision.to_owned()),
        (t(L::MODEL_LANG), t(card.languages).to_owned()),
        (t(L::MODEL_ARCH), card.arch.to_owned()),
        (t(L::MODEL_DEVELOPER), card.developer.to_owned()),
        (t(L::MODEL_LICENSE), t(card.license).to_owned()),
        (t(L::MODEL_SOURCE), t(card.source).to_owned()),
        (
            t(L::MODEL_QUANT),
            card.quant
                .map(|q| t(q).to_owned())
                .unwrap_or_else(|| "—".to_owned()),
        ),
    ];
    for (index, (label, value)) in fields.iter().enumerate() {
        // 两列 × 三行，标签在上、值在下。英文的 “See official model card”
        // 比中文长一倍，旧版 label 与 value 同排会在 160px 的列里互相压住。
        let column = index % 2;
        let row = index / 2;
        let x = 16.0 + column as f32 * 160.0;
        let y = 220.0 + row as f32 * 44.0;
        text.push_str(&svg_text(x, y, 11.0, 400, 0.72, "start", label));
        let lines = wrap_text(value, 144.0, 11.5, 2);
        for (line_ix, line) in lines.iter().enumerate() {
            text.push_str(&svg_text(
                x,
                y + 15.0 + line_ix as f32 * 13.0,
                11.5,
                500,
                0.9,
                "start",
                line,
            ));
        }
    }
    text.push_str(&svg_text(
        16.0,
        456.0,
        11.0,
        400,
        0.6,
        "start",
        "Model card · OneAsr",
    ));

    vec![
        FaceLayer {
            data: base,
            color: ink.surface,
        },
        FaceLayer {
            data: svg_document(&details),
            color: ink.accent_soft,
        },
        FaceLayer {
            data: svg_document(&text),
            color: ink.fg,
        },
    ]
}

fn svg_document(body: &str) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="336" height="470" viewBox="0 0 336 470">{body}</svg>"##
    )
}

fn svg_text(
    x: f32,
    y: f32,
    size: f32,
    weight: u16,
    opacity: f32,
    anchor: &str,
    value: &str,
) -> String {
    format!(
        r##"<text x="{x}" y="{y}" font-family="Segoe UI, Microsoft YaHei, PingFang SC, Noto Sans CJK SC, sans-serif" font-size="{size}" font-weight="{weight}" fill="#000" fill-opacity="{opacity}" text-anchor="{anchor}">{}</text>"##,
        escape_xml(value)
    )
}

fn escape_xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn text_width(value: &str, size: f32) -> f32 {
    value
        .chars()
        .map(|ch| if ch.is_ascii() { size * 0.55 } else { size })
        .sum()
}

/// 这张卡要下多少 —— 直接问 catalog 的文件清单，不手抄一份会过期的数字。
fn model_size(id: oneasr_core::ModelId) -> String {
    let bytes: u64 = oneasr_core::model::model_definition(id)
        .download_files
        .iter()
        .map(|file| file.expected_size)
        .sum();
    if bytes >= 1 << 30 {
        format!("{:.1} GB", bytes as f64 / (1u64 << 30) as f64)
    } else {
        format!("{} MB", bytes / (1 << 20))
    }
}

fn wrap_text(value: &str, max_width: f32, font: f32, max_lines: usize) -> Vec<String> {
    fn char_width(ch: char, font: f32) -> f32 {
        if ch.is_ascii() { font * 0.55 } else { font }
    }

    /// 把一个完整的西文单词放到当前行；放不下就先换行。
    fn push_word(
        lines: &mut Vec<String>,
        line: &mut String,
        line_width: &mut f32,
        word: &mut String,
        word_width: &mut f32,
        max_width: f32,
    ) {
        if word.is_empty() {
            return;
        }
        if !line.is_empty() && *line_width + *word_width > max_width {
            lines.push(std::mem::take(line));
            *line_width = 0.0;
        }
        line.push_str(word);
        *line_width += *word_width;
        word.clear();
        *word_width = 0.0;
    }

    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    let mut line_width = 0.0;
    let mut word = String::new();
    let mut word_width = 0.0;

    for ch in value.chars() {
        if ch.is_whitespace() {
            push_word(
                &mut lines,
                &mut line,
                &mut line_width,
                &mut word,
                &mut word_width,
                max_width,
            );
            if !line.is_empty() {
                let space = char_width(' ', font);
                if line_width + space > max_width {
                    lines.push(std::mem::take(&mut line));
                    line_width = 0.0;
                } else {
                    line.push(' ');
                    line_width += space;
                }
            }
        } else if ch.is_ascii() {
            word.push(ch);
            word_width += char_width(ch, font);
        } else {
            // CJK 可以在任意字之间断行；先冲掉前面的西文单词。
            push_word(
                &mut lines,
                &mut line,
                &mut line_width,
                &mut word,
                &mut word_width,
                max_width,
            );
            let width = char_width(ch, font);
            if !line.is_empty() && line_width + width > max_width {
                lines.push(std::mem::take(&mut line));
                line_width = 0.0;
            }
            line.push(ch);
            line_width += width;
        }
    }
    push_word(
        &mut lines,
        &mut line,
        &mut line_width,
        &mut word,
        &mut word_width,
        max_width,
    );
    if !line.is_empty() {
        lines.push(line);
    }
    if lines.len() > max_lines {
        lines.truncate(max_lines);
        if let Some(last) = lines.last_mut() {
            last.push('…');
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::{back_face, front_face, text_width, wrap_text};
    use crate::ui::guide::{LIBRARY_ORDER, model_card};
    use oneasr_core::i18n::UiLang;

    /// 正面/背面都必须真的生成 SVG 层，且卡面里有模型名。
    #[test]
    fn every_card_has_front_and_back_layers() {
        let Some(id) = LIBRARY_ORDER.first().copied() else {
            return;
        };
        let card = model_card(id).expect("card");
        let ink = ink_for_test();
        let front = front_face(card, &ink, UiLang::Zh);
        let back = back_face(card, &ink, UiLang::Zh);
        assert!(front.len() >= 5, "front layers: {}", front.len());
        assert!(back.len() >= 3, "back layers: {}", back.len());
        for layer in front.iter().chain(back.iter()) {
            assert!(layer.data.starts_with("<svg"));
            assert!(layer.data.len() > 80);
        }
        assert!(
            front
                .iter()
                .any(|layer| layer.data.contains(card.id.label(UiLang::Zh)))
        );
    }

    /// 摘要最多两行，不能把参数区顶掉。
    #[test]
    fn summary_wraps_to_at_most_two_lines() {
        for text in [
            "轻量、低显存；适合短音频与日常转写。",
            "Light and low-VRAM; good for short audio and everyday transcription.",
            "这是一段故意写得很长的中文摘要，用来确认第二行之后会被截断并补上省略号，不把参数条顶下去。",
        ] {
            let lines = wrap_text(text, 304.0, 12.0, 2);
            assert!(!lines.is_empty());
            assert!(lines.len() <= 2);
        }
    }

    /// 英文必须按词断行：旧版按字符断，会把 “everyday” 拆成 “e / veryday”。
    #[test]
    fn english_wraps_on_word_boundaries() {
        let lines = wrap_text(
            "Light and low-VRAM; good for short audio and everyday transcription.",
            300.0,
            12.0,
            2,
        );
        assert!(!lines.is_empty());
        assert!(
            lines.iter().all(|line| !line.starts_with("veryday")),
            "单词被拆到下一行：{lines:?}"
        );
        assert!(
            lines
                .iter()
                .all(|line| !line.ends_with(" e") && !line.ends_with(" a")),
            "单个字母被留在上一行：{lines:?}"
        );
    }

    /// 标签宽度估算必须随中英文变化，否则 pill 会压住类型文字。
    #[test]
    fn text_width_grows_with_content() {
        assert!(text_width("可量化 int8", 11.0) > text_width("int8", 11.0));
        assert!(text_width("语音识别", 12.0) > text_width("ASR", 12.0));
    }

    fn ink_for_test() -> crate::design::Ink {
        use crate::design::tokens::color;
        crate::design::Ink {
            bg: color::GROUND.into(),
            surface: color::SURFACE.into(),
            raised: color::RAISED.into(),
            hover: color::HOVER.into(),
            border: color::BORDER.into(),
            control: color::CONTROL.into(),
            fg: color::TEXT.into(),
            muted: color::MUTED.into(),
            faint: color::FAINT.into(),
            accent: color::ACCENT.into(),
            accent_fg: color::ACCENT_INK.into(),
            accent_soft: color::ACCENT_SOFT.into(),
            success: color::POSITIVE.into(),
            success_soft: color::POSITIVE_SOFT.into(),
            danger: color::NEGATIVE.into(),
            danger_soft: color::NEGATIVE_SOFT.into(),
            warn: color::WARNING.into(),
            warn_soft: color::WARNING_SOFT.into(),
        }
    }
}

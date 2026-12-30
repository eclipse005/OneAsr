use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::design::Ink;
use crate::design::tokens::{fs, space};
use crate::i18n::{L, score_tenths, t};
use oneasr_core::ModelId;
use oneasr_core::i18n::Str;

const STAR_FILL: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path fill="currentColor" d="M11.525 2.295a.53.53 0 0 1 .95 0l2.31 4.679a2.123 2.123 0 0 0 1.595 1.16l5.166.756a.53.53 0 0 1 .294.904l-3.736 3.638a2.123 2.123 0 0 0-.611 1.878l.882 5.14a.53.53 0 0 1-.771.56l-4.618-2.428a2.122 2.122 0 0 0-1.973 0L6.396 21.01a.53.53 0 0 1-.77-.56l.881-5.139a2.122 2.122 0 0 0-.611-1.879L2.16 9.795a.53.53 0 0 1 .294-.906l5.165-.755a2.122 2.122 0 0 0 1.597-1.16z"/></svg>"#;

const STAR: f32 = 12.0;
const MARKS: usize = 10;

/// 组内间距：标签↔刻度、刻度↔数字。两块本来就属于同一个读数，靠得近。
const GAUGE_GAP: f32 = space::S2;

/// 组间间距：两个指标之间。必须明显大于组内间距——
/// 并排时两个指标同在一条基线上，间距不分主次，刻度会被隔壁标签抢走
/// （「这个刻度太远了，感觉是速度的」就是这么来的）。
const GROUP_GAP: f32 = space::S6;

pub(crate) struct Rated {
    /// 精度条目，顺序即显示顺序：多语种模型一律**英文在前**——
    /// 卡片上那根「精度」主刻度只显示第一项，按约定主刻度显示英文精度。
    ///
    /// 分值单位是「分」，只走**半档**：3.0 / 3.5 / 4.0 / 4.5 / 5.0。
    /// 星块一格 1.0、半格 0.5，4.2 这种值在星块上画不出来——
    /// 数字与星形对不上，所以评分一律落在 5 的整数倍上。
    pub accuracy: &'static [(Str, u8)],
    pub speed: u8,
    pub timing: bool,
}

/// 评分跟「基础卡」走：量化版的精度与速度和原版一样；Nano 已自成一卡，
/// 在基础表里各记各的。
pub(crate) fn rated(id: ModelId) -> Option<Rated> {
    base_rated(id.asr_base())
}

/// 基础卡的评分。
fn base_rated(id: ModelId) -> Option<Rated> {
    Some(match id {
        ModelId::Qwen3Asr06B => Rated {
            accuracy: &[(L::MODELS_SCORE_EN, 40), (L::MODELS_SCORE_ZH, 45)],
            speed: 35,
            timing: false,
        },
        // 1.7B 是识别模型里最慢的一档：4.1 GB 权重，载入与逐段推理都最重。
        ModelId::Qwen3Asr17B => Rated {
            accuracy: &[(L::MODELS_SCORE_EN, 45), (L::MODELS_SCORE_ZH, 50)],
            speed: 30,
            timing: false,
        },
        ModelId::FluidSpeechPro => Rated {
            accuracy: &[(L::MODELS_SCORE_EU, 45)],
            speed: 45,
            timing: false,
        },
        ModelId::CohereTranscribe2B => Rated {
            accuracy: &[(L::MODELS_SCORE_EN, 50), (L::MODELS_SCORE_ZH, 50)],
            speed: 40,
            timing: false,
        },
        // Nano 比标准版弱一档：英文 4.5 / 中文 4.0，速度更快。
        ModelId::CohereTranscribeNano => Rated {
            accuracy: &[(L::MODELS_SCORE_EN, 45), (L::MODELS_SCORE_ZH, 40)],
            speed: 45,
            timing: false,
        },
        ModelId::SenseVoiceSmall => Rated {
            accuracy: &[(L::MODELS_SCORE_EN, 30), (L::MODELS_SCORE_ZH, 40)],
            speed: 50,
            timing: false,
        },
        // 实测同一段 2077.5 s 录音：Ultra 打轴 40 s，CTC 分块 47 s、一次过 41.7 s。
        // Ultra 在普通流水线里更快，CTC 在文稿匹配那条路上更快 → 收成半档差。
        ModelId::QwenAlignUltra => Rated {
            accuracy: &[(L::MODELS_SCORE_TIMING, 50)],
            speed: 45,
            timing: true,
        },
        ModelId::OmniAsrCtc300M => Rated {
            accuracy: &[(L::MODELS_SCORE_TIMING, 45)],
            speed: 50,
            timing: true,
        },
        _ => return None,
    })
}

pub(crate) fn cells(tenths: u8) -> [u8; 5] {
    let tenths = tenths.min(50);
    let mut out = [0u8; 5];
    let full = usize::from(tenths / 10).min(5);
    for slot in out.iter_mut().take(full) {
        *slot = 2;
    }
    if tenths % 10 >= 5 && full < 5 {
        out[full] = 1;
    }
    out
}

pub(crate) fn tip(id: ModelId) -> String {
    let Some(score) = rated(id) else {
        return String::new();
    };
    let mut parts = Vec::new();
    for (ix, (label, tenths)) in score.accuracy.iter().enumerate() {
        if ix == 0 && score.timing {
            parts.push(format!(
                "{} {}",
                t(L::MODELS_SCORE_TIMING),
                score_tenths(*tenths)
            ));
        } else if ix == 0 {
            parts.push(format!(
                "{} {} {}",
                t(L::MODELS_SCORE_ACCURACY),
                t(*label),
                score_tenths(*tenths)
            ));
        } else {
            parts.push(format!("{} {}", t(*label), score_tenths(*tenths)));
        }
    }
    parts.push(format!(
        "{} {}",
        t(L::MODELS_SCORE_SPEED),
        score_tenths(score.speed)
    ));
    parts.join(" · ")
}

/// 0–5 分用 10 格，每一格正好 0.5，不画半格。
pub(crate) fn lit_marks(tenths: u8) -> usize {
    usize::from(tenths.min(50) / 5)
}

/// 评分明细浮层的回调：刻度行把「鼠标在我这儿」和「鼠标在哪儿」报上来。
///
/// `None` 表示鼠标已经离开。
pub(crate) type TipHandler = Rc<dyn Fn(ModelId, Option<Point<Pixels>>, &mut App)>;

pub(crate) fn meter(
    id: ModelId,
    ink: &Ink,
    side_by_side: bool,
    tip: TipHandler,
) -> impl IntoElement {
    let score = rated(id);
    let primary = score
        .as_ref()
        .and_then(|score| score.accuracy.first().map(|(_, value)| *value))
        .unwrap_or(0);
    let speed = score.as_ref().map(|score| score.speed).unwrap_or(0);
    let accuracy_label = if score.as_ref().is_some_and(|score| score.timing) {
        t(L::MODELS_SCORE_TIMING)
    } else {
        t(L::MODELS_SCORE_ACCURACY)
    };
    let enter = tip.clone();
    let follow = tip.clone();
    div()
        .id(ElementId::Name(
            format!("models-meter-{}", id.as_str()).into(),
        ))
        .test_support()
        .w_full()
        .flex()
        // 并排：两个指标各占一个紧凑读数簇，组间留 GROUP_GAP；
        // 纵向：两行叠放，行距用 S1。
        .when(side_by_side, |this| this.flex_row().gap(px(GROUP_GAP)))
        .when(!side_by_side, |this| this.flex_col().gap(px(space::S1)))
        .child(ruler_row(
            id,
            "primary",
            accuracy_label,
            primary,
            ink,
            side_by_side,
        ))
        .child(ruler_row(
            id,
            "speed",
            t(L::MODELS_SCORE_SPEED),
            speed,
            ink,
            side_by_side,
        ))
        // 鼠标进来了：记下它在哪儿，明细浮层贴着光标显示。
        .on_hover(move |hovered: &bool, window: &mut Window, cx: &mut App| {
            let pos = if *hovered {
                Some(window.mouse_position())
            } else {
                None
            };
            (enter)(id, pos, cx);
        })
        // 鼠标动了：浮层跟着走。
        .on_mouse_move(
            move |ev: &MouseMoveEvent, _window: &mut Window, cx: &mut App| {
                (follow)(id, Some(ev.position), cx);
            },
        )
}

pub(crate) fn star_block(id: ModelId, ink: &Ink) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(space::S1))
        .child(accuracy_block(id, ink))
        .child(speed_block(id, ink))
}

/// 精度块：每条精度一行（英文/中文等注记在分数后）。给说明书表格的精度列用，
/// 列头已写明「精度」，行内不再带任何前导标签（对齐器的时间精度行
/// 也不写「时间精度」二字，星块即全部信息）。
pub(crate) fn accuracy_block(id: ModelId, ink: &Ink) -> Div {
    let Some(score) = rated(id) else {
        return div();
    };
    let mut block = div().flex().flex_col().gap(px(space::S1));
    for (label, tenths) in score.accuracy.iter() {
        let note = (!score.timing).then(|| t(*label));
        block = block.child(star_line(*tenths, note, ink));
    }
    block
}

/// 速度块：单行。给说明书表格的速度列用（列头已写明「速度」）。
pub(crate) fn speed_block(id: ModelId, ink: &Ink) -> Div {
    let Some(score) = rated(id) else {
        return div();
    };
    div().child(star_line(score.speed, None, ink))
}

/// 一行评分：标签 + 刻度 + 数字。
///
/// 两种摆法，看这一行是不是和另一个指标同处一条基线：
/// - 并排（`share`）：标签紧挨刻度、刻度紧挨数字，挤成一个紧凑读数簇。
///   同一行上还有隔壁那个指标的标签，刻度必须离自己的标签最近，
///   否则归属会被抢走——「这个刻度太远了，感觉是速度的」就是这么来的。
/// - 纵向：这一行是表格行——标签列固定在最左，刻度与数字贴在行尾，
///   数值在整张卡上对齐成一条脊（重复行要守同一组列位）。
fn ruler_row(model: ModelId, slot: &str, label: &str, tenths: u8, ink: &Ink, share: bool) -> Div {
    let lit = lit_marks(tenths);
    let gauge = div()
        .id(ElementId::Name(
            format!("models-meter-{}-{slot}-gauge", model.as_str()).into(),
        ))
        .test_support()
        .flex_shrink_0()
        .flex()
        .items_end()
        .gap(px(2.0))
        .children((0..MARKS).map(|i| {
            div()
                .w(px(2.0))
                .h(px(10.0))
                .rounded(px(1.0))
                .bg(if i < lit { ink.fg } else { ink.border })
        }));
    let value = div()
        .id(ElementId::Name(
            format!("models-meter-{}-{slot}-value", model.as_str()).into(),
        ))
        .test_support()
        .w(px(28.0))
        .flex_shrink_0()
        .flex()
        .justify_end()
        .text_size(px(fs::META))
        .text_color(ink.fg)
        .font_features(crate::design::tabular())
        .child(score_tenths(tenths));
    let name = div()
        .id(ElementId::Name(
            format!("models-meter-{}-{slot}-label", model.as_str()).into(),
        ))
        .test_support()
        .text_size(px(fs::META))
        .text_color(ink.faint)
        .child(label.to_owned());
    if share {
        div()
            .flex()
            .items_center()
            .gap(px(GAUGE_GAP))
            .child(name.flex_shrink_0())
            .child(gauge)
            .child(value)
    } else {
        div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(GAUGE_GAP))
            .child(name.w(px(72.0)).flex_shrink_0())
            .child(div().flex_1())
            .child(gauge)
            .child(value)
    }
}

fn star_line(tenths: u8, note: Option<&str>, ink: &Ink) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(space::S2))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(1.0))
                .children(cells(tenths).into_iter().map(|fill| star(fill, ink))),
        )
        .child(
            div()
                .text_size(px(fs::META))
                .text_color(ink.fg)
                .font_features(crate::design::tabular())
                .child(score_tenths(tenths)),
        )
        .children(note.map(|text| {
            div()
                .text_size(px(fs::META))
                .text_color(ink.muted)
                .child(text.to_owned())
        }))
}

fn star(fill: u8, ink: &Ink) -> Div {
    div()
        .relative()
        .size(px(STAR))
        .child(
            Icon::new(IconName::Star)
                .size(px(STAR))
                .text_color(ink.faint),
        )
        .when(fill > 0, |this| {
            this.child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .h_full()
                    .w(px(if fill == 2 { STAR } else { STAR / 2.0 }))
                    .overflow_hidden()
                    .child(
                        Icon::default()
                            .data(STAR_FILL)
                            .size(px(STAR))
                            .text_color(ink.fg),
                    ),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::{cells, lit_marks, rated, tip};
    use crate::i18n::L;
    use oneasr_core::ModelId;
    use oneasr_core::model::ModelKind;

    #[test]
    fn cohere_specs_have_their_own_scores() {
        let standard = rated(ModelId::CohereTranscribe2B).expect("标准版");
        let nano = rated(ModelId::CohereTranscribeNano).expect("Nano");
        assert_eq!(
            standard.accuracy[0].1, 50,
            "Cohere Transcribe 2.0 英文精度 5.0"
        );
        assert_eq!(
            standard.accuracy[1].1, 50,
            "Cohere Transcribe 2.0 中文精度 5.0"
        );
        assert_eq!(standard.speed, 40);
        assert_eq!(nano.accuracy[0].1, 45, "Nano 英文精度 4.5");
        assert_eq!(nano.accuracy[1].1, 40, "Nano 中文精度 4.0");
        assert_eq!(nano.speed, 45, "Nano 比标准版快");
        assert_ne!(
            standard.accuracy[0].1, nano.accuracy[0].1,
            "两个规格的精度必须不同，否则切换规格看不出变化"
        );
        // 量化版与原版同分：只省显存，不写「更快」。
        let quant = rated(ModelId::CohereTranscribe2BInt8).expect("量化版");
        let quant_vals: Vec<u8> = quant.accuracy.iter().map(|(_, v)| *v).collect();
        let std_vals: Vec<u8> = standard.accuracy.iter().map(|(_, v)| *v).collect();
        assert_eq!(quant_vals, std_vals, "量化版精度与原版一样");
        assert_eq!(quant.speed, standard.speed, "量化版速度与原版一样");
        let nano_quant = rated(ModelId::CohereTranscribeNanoInt8).expect("Nano 量化版");
        assert_eq!(
            nano_quant
                .accuracy
                .iter()
                .map(|(_, v)| *v)
                .collect::<Vec<_>>(),
            nano.accuracy.iter().map(|(_, v)| *v).collect::<Vec<_>>(),
            "Nano 量化版精度与 Nano 原版一样"
        );
        assert_eq!(
            nano_quant.speed, nano.speed,
            "Nano 量化版速度与 Nano 原版一样"
        );
    }

    /// 悬停明细里 Cohere 的中文也是 5.0。
    ///
    /// 卡面主刻度只显示英文，中文那一项只在这里露出来——它错了没人看得见，
    /// 所以钉一条。标签跟着界面语言走（英文界面下是 "Chinese 5.0"）。
    #[test]
    fn the_tooltip_shows_chinese_at_five_for_cohere() {
        let tip = tip(ModelId::CohereTranscribe2B);
        let zh = crate::i18n::t(L::MODELS_SCORE_ZH);
        assert!(
            tip.contains(&format!("{zh} 5.0")),
            "Cohere 的中文明细应是 5.0：{tip}"
        );
    }

    #[test]
    fn the_headline_shows_the_english_accuracy() {
        // 卡片上那根主刻度只显示一个数，按约定取英文精度：
        // Cohere Transcribe 2.0 英文 5.0 / 中文 5.0 → 5.0；
        // Qwen3-ASR 1.7B 英文 4.5 / 中文 5.0 → 4.5。
        let headline = |id| {
            rated(id)
                .expect("有评分")
                .accuracy
                .first()
                .map(|(_, value)| *value)
        };
        assert_eq!(
            headline(ModelId::CohereTranscribe2B),
            Some(50),
            "Cohere Transcribe 2.0 的主刻度是英文 5.0"
        );
        assert_eq!(
            headline(ModelId::CohereTranscribeNano),
            Some(45),
            "Nano 的主刻度是英文 4.5"
        );
        assert_eq!(
            headline(ModelId::Qwen3Asr17B),
            Some(45),
            "Qwen3-ASR 1.7B 的主刻度是英文 4.5，不是中文 5.0"
        );
        assert_eq!(
            headline(ModelId::SenseVoiceSmall),
            Some(30),
            "SenseVoice 的主刻度是英文 3.0"
        );
        assert_eq!(
            headline(ModelId::Qwen3Asr06B),
            Some(40),
            "Qwen3-ASR 0.6B 的主刻度是英文 4.0，不是中文 4.5"
        );
    }

    #[test]
    fn every_score_sits_on_a_half_step() {
        // 刻度只走半档：星块一格 1.0、半格 0.5。4.2 这类值画不出来，
        // 数字与星形会对不上，所以每张卡的每个分值都必须是 5 的整数倍。
        let mut checked = 0usize;
        for kind in [ModelKind::Asr, ModelKind::Align] {
            for id in ModelId::of_kind(kind) {
                let Some(score) = rated(id) else { continue };
                for (_, tenths) in score.accuracy {
                    let tenths = *tenths;
                    assert_eq!(
                        tenths % 5,
                        0,
                        "{} 的精度 {tenths} 不在半档上：只许 0.5 的整数倍",
                        id.as_str()
                    );
                    assert!(tenths <= 50, "{} 的精度 {tenths} 超过 5.0", id.as_str());
                }
                assert_eq!(
                    score.speed % 5,
                    0,
                    "{} 的速度 {} 不在半档上：只许 0.5 的整数倍",
                    id.as_str(),
                    score.speed
                );
                assert!(
                    score.speed <= 50,
                    "{} 的速度 {} 超过 5.0",
                    id.as_str(),
                    score.speed
                );
                checked += 1;
            }
        }
        assert!(checked >= 8, "至少要检查到 8 张卡，实际 {checked}");
    }

    #[test]
    fn the_chinese_ratings_follow_the_public_benchmarks() {
        // 中文口径：WenetSpeech test_meeting CER 与 AISHELL。
        // Qwen 1.7B 最好（5.88% / 2.71%），Cohere 标准版同档记 5.0；
        // Qwen 0.6B（6.88% / 3.15%）记 4.5；SenseVoice（7.44%）与 Cohere Nano 同档记 4.0。
        let zh = |id| rated(id).expect("有评分").accuracy[1].1;
        assert_eq!(zh(ModelId::Qwen3Asr17B), 50, "Qwen3-ASR 1.7B 中文 5.0");
        assert_eq!(zh(ModelId::Qwen3Asr06B), 45, "Qwen3-ASR 0.6B 中文 4.5");
        assert_eq!(zh(ModelId::CohereTranscribe2B), 50, "Cohere 标准版中文 5.0");
        assert_eq!(zh(ModelId::SenseVoiceSmall), 40, "SenseVoice 中文 4.0");
        assert_eq!(
            zh(ModelId::CohereTranscribeNano),
            40,
            "Cohere Nano 中文 4.0"
        );
    }

    #[test]
    fn the_speed_ladder_follows_the_measured_throughput() {
        // 同一段 2077.5 s 真实录音，软件里跑完整流程的转写耗时：
        // SenseVoice 9.0 s（231×）、Nano 15 s（139×）、Fluid 19 s（109×）、
        // Cohere 2.0 43 s（48×）、Qwen 0.6B 65 s（32×）、Qwen 1.7B 138 s（15×）。
        // 速度分按这个顺序逐档往下：相邻差得最少的一对（Nano 与 Fluid）同档。
        let ladder = [
            (ModelId::SenseVoiceSmall, 50),
            (ModelId::CohereTranscribeNano, 45),
            (ModelId::FluidSpeechPro, 45),
            (ModelId::CohereTranscribe2B, 40),
            (ModelId::Qwen3Asr06B, 35),
            (ModelId::Qwen3Asr17B, 30),
        ];
        for (id, expected) in ladder {
            assert_eq!(
                rated(id).expect("有评分").speed,
                expected,
                "{} 的速度档",
                id.as_str()
            );
        }
        // 对齐器：同一段录音，Ultra 打轴 40 s，CTC 分块 47 s、一次过 41.7 s。
        assert_eq!(rated(ModelId::QwenAlignUltra).expect("有评分").speed, 45);
        assert_eq!(rated(ModelId::OmniAsrCtc300M).expect("有评分").speed, 50);
        // 时间精度：Ultra 满档 5.0，CTC 4.5（两者都远超旧表里的 4.5/3.5）。
        assert_eq!(
            rated(ModelId::QwenAlignUltra).expect("有评分").accuracy[0].1,
            50,
            "Ultra 时间精度 5.0"
        );
        assert_eq!(
            rated(ModelId::OmniAsrCtc300M).expect("有评分").accuracy[0].1,
            45,
            "CTC 时间精度 4.5"
        );
    }

    #[test]
    fn the_big_qwen_is_the_slowest_recognition_model() {
        // Qwen3-ASR 1.7B 速度 3.0：识别模型里最慢的一个，其余都比它快。
        let speed = |id| rated(id).expect("有评分").speed;
        assert_eq!(speed(ModelId::Qwen3Asr17B), 30, "1.7B 速度 3.0");
        for id in [
            ModelId::Qwen3Asr06B,
            ModelId::FluidSpeechPro,
            ModelId::CohereTranscribe2B,
            ModelId::CohereTranscribeNano,
            ModelId::SenseVoiceSmall,
        ] {
            assert!(
                speed(id) > speed(ModelId::Qwen3Asr17B),
                "{} 不该比 1.7B 慢",
                id.as_str()
            );
        }
    }

    #[test]
    fn int8_keeps_the_scores_of_its_base_card() {
        let fp16 = rated(ModelId::Qwen3Asr06B).expect("原版");
        let int8 = rated(ModelId::Qwen3Asr06BInt8).expect("int8");
        assert_eq!(fp16.accuracy[0].1, int8.accuracy[0].1);
        assert_eq!(fp16.speed, int8.speed);
    }

    #[test]
    fn each_mark_is_half_a_point_on_the_full_scale() {
        assert_eq!(lit_marks(0), 0);
        assert_eq!(lit_marks(35), 7);
        assert_eq!(lit_marks(40), 8);
        assert_eq!(lit_marks(45), 9);
        assert_eq!(lit_marks(50), 10);
        assert_eq!(lit_marks(60), 10);
    }

    #[test]
    fn half_steps_fill_the_left_of_the_next_mark() {
        assert_eq!(cells(40), [2, 2, 2, 2, 0]);
        assert_eq!(cells(45), [2, 2, 2, 2, 1]);
        assert_eq!(cells(50), [2, 2, 2, 2, 2]);
        assert_eq!(cells(35), [2, 2, 2, 1, 0]);
        assert_eq!(cells(30), [2, 2, 2, 0, 0]);
    }
}

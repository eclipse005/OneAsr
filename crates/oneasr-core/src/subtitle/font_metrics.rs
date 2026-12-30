//! 内置字幕字体的精确水平度量表（由 `fonts/` 下钉死 SHA-256 的 7 个字体文件提取）。
//!
//! libass/VSFilter 按 `OS/2.usWinAscent + usWinDescent` 缩放 `Fontsize`，因此不同字体的
//! 实际前进宽差异很大（Montserrat `0.640`、Noto Sans SC `0.691`、Noto Serif SC `0.696`、
//! LXGW WenKai `0.759`、Smiley Sans `0.833`）。这里直接保存每个字面 ASCII 0x20..=0x7E
//! 的前进宽（千分 em）、CJK 全角宽与斜体外探余量，零新增依赖、零运行期磁盘 IO，
//! 跨平台纯函数结果一致；用户自定义字体回落通用估算表。

use crate::subtitle::styled::AssStyle;

#[derive(Debug, Clone, Copy)]
pub(super) struct FontFaceMetrics {
    /// `unitsPerEm / (OS/2.usWinAscent + OS/2.usWinDescent)`，将 em 换算为 libass Fontsize 倍数。
    pub em_scale: f32,
    /// ASCII 0x20..=0x7E 的字形前进宽（单位：1/1000 em）。
    pub ascii_milli_em: [u16; 95],
    /// 全角汉字/假名/谚文/全角标点前进宽（em）。
    pub cjk_em: f32,
    /// 字体自带斜体/倾斜外探余量（em），避免末字笔锋贴边或出框。
    pub oblique_overhang_em: f32,
    /// 盒内 `\an5` 光学垂直微调（相对 `font_size`），抵消 `winAscent`/`winDescent` 不对称偏下。
    pub optical_y_ratio: f32,
    /// 字体自带单字重时，若用户强行开启 `bold` 可能触发 FreeType 合成加粗。
    pub single_weight_not_bold: bool,
    /// 字体是否将 `× ÷ ± … • ‘ ’ “ ”` 等符号排成 1em 全角宽（Noto CJK 家族特征）。
    pub wide_cjk_symbols: bool,
}

const NOTO_SANS_REGULAR: FontFaceMetrics = FontFaceMetrics {
    em_scale: 0.6906,
    ascii_milli_em: [
        224, 323, 474, 555, 555, 921, 680, 278, 338, 338, 467, 555, 278, 347, 278, 392, 555, 555,
        555, 555, 555, 555, 555, 555, 555, 555, 278, 278, 555, 555, 555, 474, 946, 608, 657, 638,
        688, 589, 552, 689, 728, 293, 535, 646, 543, 812, 723, 742, 633, 742, 635, 596, 599, 721,
        575, 878, 573, 531, 603, 338, 392, 338, 555, 559, 606, 563, 618, 510, 620, 554, 325, 564,
        607, 275, 275, 552, 284, 926, 610, 606, 620, 620, 388, 468, 377, 607, 521, 802, 498, 521,
        475, 338, 270, 338, 555,
    ],
    cjk_em: 1.00,
    oblique_overhang_em: 0.00,
    optical_y_ratio: -0.04,
    single_weight_not_bold: false,
    wide_cjk_symbols: true,
};

const NOTO_SANS_BOLD: FontFaceMetrics = FontFaceMetrics {
    em_scale: 0.6906,
    ascii_milli_em: [
        227, 370, 574, 590, 590, 963, 740, 325, 378, 378, 507, 590, 325, 370, 325, 387, 590, 590,
        590, 590, 590, 590, 590, 590, 590, 590, 325, 325, 590, 590, 590, 514, 1007, 641, 681, 656,
        714, 615, 585, 717, 757, 330, 568, 686, 578, 853, 749, 770, 667, 770, 682, 624, 625, 748,
        619, 915, 627, 580, 613, 378, 387, 378, 590, 567, 626, 591, 644, 527, 644, 581, 372, 597,
        640, 304, 306, 604, 315, 964, 641, 626, 644, 644, 436, 495, 421, 637, 576, 863, 562, 574,
        511, 378, 296, 378, 590,
    ],
    cjk_em: 1.00,
    oblique_overhang_em: 0.00,
    optical_y_ratio: -0.04,
    single_weight_not_bold: false,
    wide_cjk_symbols: true,
};

const NOTO_SERIF_REGULAR: FontFaceMetrics = FontFaceMetrics {
    em_scale: 0.6959,
    ascii_milli_em: [
        256, 308, 376, 574, 550, 923, 779, 196, 364, 364, 478, 580, 327, 346, 327, 352, 557, 471,
        558, 557, 555, 558, 558, 549, 558, 562, 327, 327, 580, 580, 580, 432, 912, 718, 670, 691,
        770, 652, 629, 741, 853, 405, 403, 731, 625, 975, 796, 767, 641, 767, 715, 567, 659, 797,
        714, 1053, 700, 687, 605, 344, 352, 344, 580, 563, 435, 557, 638, 538, 629, 547, 388, 566,
        663, 332, 311, 607, 334, 974, 661, 596, 638, 607, 462, 473, 367, 653, 548, 838, 564, 552,
        498, 374, 316, 374, 580,
    ],
    cjk_em: 1.00,
    oblique_overhang_em: 0.00,
    optical_y_ratio: -0.05,
    single_weight_not_bold: false,
    wide_cjk_symbols: true,
};

const NOTO_SERIF_BOLD: FontFaceMetrics = FontFaceMetrics {
    em_scale: 0.6959,
    ascii_milli_em: [
        250, 355, 447, 615, 589, 966, 803, 235, 400, 400, 485, 603, 335, 370, 335, 400, 593, 466,
        594, 593, 593, 594, 594, 588, 594, 596, 335, 335, 603, 603, 603, 473, 970, 746, 708, 702,
        789, 666, 648, 757, 864, 426, 428, 767, 642, 1001, 815, 785, 673, 785, 751, 597, 695, 818,
        734, 1091, 726, 701, 627, 372, 400, 372, 603, 593, 447, 585, 672, 565, 658, 572, 402, 596,
        687, 349, 335, 651, 355, 1008, 685, 623, 671, 640, 500, 499, 393, 678, 578, 874, 599, 582,
        517, 380, 338, 380, 603,
    ],
    cjk_em: 1.00,
    oblique_overhang_em: 0.00,
    optical_y_ratio: -0.05,
    single_weight_not_bold: false,
    wide_cjk_symbols: true,
};

const SMILEY_SANS_OBLIQUE: FontFaceMetrics = FontFaceMetrics {
    em_scale: 0.8333,
    ascii_milli_em: [
        190, 322, 343, 493, 450, 690, 549, 203, 283, 313, 439, 471, 239, 295, 239, 394, 490, 286,
        416, 432, 444, 432, 475, 389, 469, 475, 240, 237, 418, 495, 418, 447, 612, 497, 482, 472,
        514, 429, 424, 519, 513, 211, 216, 460, 408, 657, 555, 527, 487, 547, 487, 472, 440, 498,
        466, 703, 435, 408, 383, 300, 291, 330, 450, 600, 600, 455, 459, 414, 456, 449, 272, 455,
        438, 198, 188, 401, 198, 675, 436, 460, 460, 455, 292, 379, 295, 415, 413, 667, 391, 413,
        367, 366, 286, 371, 486,
    ],
    cjk_em: 0.80,
    oblique_overhang_em: 0.14,
    optical_y_ratio: -0.02,
    single_weight_not_bold: true,
    wide_cjk_symbols: false,
};

const LXGW_WENKAI_MEDIUM: FontFaceMetrics = FontFaceMetrics {
    em_scale: 0.7593,
    ascii_milli_em: [
        350, 350, 350, 600, 600, 800, 700, 350, 350, 350, 500, 600, 350, 350, 350, 350, 600, 600,
        600, 600, 600, 600, 600, 600, 600, 600, 350, 350, 600, 600, 600, 600, 784, 690, 650, 703,
        728, 638, 582, 752, 700, 304, 492, 630, 547, 855, 738, 745, 618, 745, 635, 617, 577, 710,
        620, 880, 600, 600, 600, 350, 350, 350, 600, 500, 500, 575, 573, 530, 575, 543, 370, 580,
        588, 263, 301, 510, 263, 816, 588, 562, 572, 576, 430, 510, 360, 590, 490, 730, 500, 500,
        490, 350, 350, 350, 600,
    ],
    cjk_em: 1.00,
    oblique_overhang_em: 0.00,
    optical_y_ratio: 0.00,
    single_weight_not_bold: true,
    wide_cjk_symbols: false,
};

const MONTSERRAT_BOLD: FontFaceMetrics = FontFaceMetrics {
    em_scale: 0.6402,
    ascii_milli_em: [
        283, 289, 437, 720, 638, 877, 728, 230, 357, 358, 434, 599, 262, 386, 262, 392, 679, 392,
        590, 592, 689, 595, 637, 620, 660, 637, 262, 262, 599, 599, 599, 589, 1035, 766, 765, 724,
        826, 671, 639, 771, 808, 328, 541, 740, 604, 955, 808, 844, 732, 844, 735, 638, 618, 788,
        746, 1163, 714, 676, 671, 368, 392, 368, 600, 500, 600, 617, 690, 591, 692, 631, 387, 700,
        691, 301, 307, 655, 301, 1049, 691, 655, 690, 690, 431, 531, 435, 687, 598, 937, 595, 598,
        543, 391, 309, 391, 599,
    ],
    cjk_em: 1.00,
    oblique_overhang_em: 0.00,
    optical_y_ratio: 0.00,
    single_weight_not_bold: false,
    wide_cjk_symbols: false,
};

pub(super) fn lookup_builtin_face(font_name: &str, bold: bool) -> Option<&'static FontFaceMetrics> {
    let name = font_name.trim().to_ascii_lowercase();
    match name.as_str() {
        "noto sans sc" => Some(if bold {
            &NOTO_SANS_BOLD
        } else {
            &NOTO_SANS_REGULAR
        }),
        "noto serif sc" => Some(if bold {
            &NOTO_SERIF_BOLD
        } else {
            &NOTO_SERIF_REGULAR
        }),
        "smiley sans oblique" | "smiley sans" => Some(&SMILEY_SANS_OBLIQUE),
        "lxgw wenkai lite medium" | "lxgw wenkai lite" => Some(&LXGW_WENKAI_MEDIUM),
        "montserrat" => Some(&MONTSERRAT_BOLD),
        _ => None,
    }
}

pub(super) fn is_fullwidth_cjk(cp: u32) -> bool {
    (0x1100..=0x11FF).contains(&cp)
        || (0x2E80..=0x9FFF).contains(&cp)
        || (0xAC00..=0xD7AF).contains(&cp)
        || (0xF900..=0xFAFF).contains(&cp)
        || (0xFF00..=0xFF60).contains(&cp)
        || (0xFFE0..=0xFFE6).contains(&cp)
}

/// 通用回落单字宽度估算（em）。区分大小写、窄字符、宽字符、数字、全角字符。
pub(super) fn fallback_char_width_em(ch: char) -> f32 {
    if ch == ' ' {
        return 0.27;
    }
    if ch == '\t' {
        return 0.54;
    }
    if is_fullwidth_cjk(ch as u32) {
        return 1.0;
    }
    match ch {
        'i' | 'l' | 'j' | '.' | ',' | ':' | ';' | '\'' | '!' | '|' | '(' | ')' | '[' | ']' => 0.28,
        'f' | 't' | 'r' | '-' => 0.39,
        'm' | 'w' => 0.88,
        'M' | 'W' => 0.96,
        'A'..='Z' => 0.68,
        'À'..='Ö' | 'Ø'..='Þ' => 0.70,
        '0'..='9' => 0.56,
        '×' | '÷' | '±' | '—' | '…' | '•' | '‘' | '’' | '“' | '”' => 0.85,
        _ => 0.53,
    }
}

/// 通用回落字体 `em -> Fontsize` 比例（兼顾常见系统无衬线/中文字体）。
pub(super) const FALLBACK_LIBASS_EM_SCALE: f32 = 0.72;

/// 仅在全宽标点右侧存在 ≥0.45em 空白时收敛（实测 4 款内置 CJK 字体全部 ≥0.45em）。
pub(super) fn has_trailing_cjk_punct_blank(line: &str) -> bool {
    matches!(
        line.chars().last(),
        Some('，' | '。' | '、' | '；' | '：' | '！')
    )
}

const TRAILING_PUNCT_TRIM_EM: f32 = 0.45;

/// 单行文本前进宽（PlayRes px），供背景框测量与测试共用。
pub(super) fn measure_line_px(line: &str, style: &AssStyle) -> f32 {
    if let Some(face) = lookup_builtin_face(&style.font_name, style.bold) {
        let mut em = 0.0f32;
        for ch in line.chars() {
            let cp = ch as u32;
            if (0x20..=0x7E).contains(&cp) {
                em += f32::from(face.ascii_milli_em[(cp - 0x20) as usize]) / 1000.0;
            } else if ch == '\t' {
                em += f32::from(face.ascii_milli_em[0]) / 1000.0 * 2.0;
            } else if is_fullwidth_cjk(cp) {
                em += face.cjk_em;
            } else if face.wide_cjk_symbols
                && matches!(
                    ch,
                    '×' | '÷' | '±' | '—' | '…' | '·' | '•' | '‘' | '’' | '“' | '”'
                )
            {
                em += if ch == '—' { 0.93 } else { face.cjk_em };
            } else {
                em += fallback_char_width_em(ch);
            }
        }
        let mut extra = face.oblique_overhang_em;
        if style.italic && face.oblique_overhang_em == 0.0 {
            extra += 0.12;
        }
        if style.bold && face.single_weight_not_bold {
            // 单字重字体强制开粗时，FreeType 合成加粗会让每个字略微变宽。
            extra += 0.025 * line.chars().count() as f32;
        }
        (em + extra) * style.font_size * face.em_scale
    } else {
        let mut em: f32 = line.chars().map(fallback_char_width_em).sum();
        if style.italic {
            em += 0.12;
        }
        if style.bold {
            em *= 1.05;
        }
        em * style.font_size * FALLBACK_LIBASS_EM_SCALE
    }
}

/// 测量文本块在背景盒下的有效宽、高，以及为视觉居中 trailing CJK 标点所需的右移量。
pub(super) fn measure_boxed_text(text: &str, style: &AssStyle) -> (f32, f32, f32) {
    let mut max_w = 0.0f32;
    let mut lines = Vec::new();
    for line in text.split('\n') {
        let w = measure_line_px(line, style);
        max_w = max_w.max(w);
        lines.push((line, w));
    }
    let line_count = lines.len().max(1);
    let trim_px = if let Some(face) = lookup_builtin_face(&style.font_name, style.bold) {
        TRAILING_PUNCT_TRIM_EM * face.cjk_em * face.em_scale * style.font_size
    } else {
        TRAILING_PUNCT_TRIM_EM * FALLBACK_LIBASS_EM_SCALE * style.font_size
    };
    // 仅当每一条接近最宽行的行都以右侧留白标点结尾时才收敛，避免误裁邻近无标点行。
    let can_trim = max_w > trim_px
        && lines
            .iter()
            .all(|(line, w)| *w <= max_w - trim_px || has_trailing_cjk_punct_blank(line));
    let applied_trim = if can_trim { trim_px } else { 0.0 };
    (
        (max_w - applied_trim).max(0.0),
        line_count as f32 * super::styled::line_height(style.font_size),
        applied_trim,
    )
}

/// 盒内 `\an5` 光学垂直微调（PlayRes px）。
pub(super) fn optical_y_offset_px(style: &AssStyle) -> f32 {
    let ratio = lookup_builtin_face(&style.font_name, style.bold)
        .map_or(-0.03, |face| face.optical_y_ratio);
    ratio * style.font_size
}

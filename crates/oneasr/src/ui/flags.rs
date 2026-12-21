//! 语言旗子：光栅化后的 PNG，随 exe 一起编进去。
//!
//! 素材来自 [country-flag-icons](https://gitlab.com/catamphetamine/country-flag-icons)
//! （MIT，许可证全文见 `assets/flags/LICENSE-country-flag-icons.txt`），3:2 比例。
//! 源是 `assets/flags/svg/*.svg`，产物是 `assets/flags/png/*.png`
//! （`scripts/export_flags.py` 生成，48×32）。
//!
//! 为什么不是 SVG：GPUI 的 SVG 走 `window.paint_svg`，画出来的是 **alpha 蒙版**，
//! 再按文字颜色整体染色——带颜色的国旗会被涂成一个纯色方块（实测）。旗子只能
//! 先光栅化成 PNG，再用 `img()` 元素显示。
//!
//! 为什么不是 emoji 国旗：Unicode 2017 年起就不再新增区域指示符组合，
//! Windows 的 Segoe UI Emoji 也从来不渲染它们——🇨🇳 只会退化成 `CN`、`GB`
//! 这样的两位国家代码（2026-12-09 实机截图就是这样）。
//!
//! 旗子数据只放在这一处：引导页的语言卡与各处的语言下拉都从这里取。

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use gpui_kit::Image;
use gpui_kit::ImageFormat;
use gpui_kit::ImageSource;
use gpui_kit::*;

/// 旗子的显示尺寸（3:2）。跟语言名那一行齐平。
pub(crate) const FLAG_W: f32 = 21.0;
pub(crate) const FLAG_H: f32 = 14.0;

/// 语言 id → 旗子 PNG。
///
/// 只在这里列一次：查表、解码缓存、界面上显示的都是它。
const FLAGS: &[(&str, &[u8])] = &[
    ("auto", include_bytes!("../../assets/flags/png/GLOBE.png")),
    ("zh", include_bytes!("../../assets/flags/png/CN.png")),
    ("en", include_bytes!("../../assets/flags/png/GB.png")),
    ("yue", include_bytes!("../../assets/flags/png/HK.png")),
    ("ja", include_bytes!("../../assets/flags/png/JP.png")),
    ("ko", include_bytes!("../../assets/flags/png/KR.png")),
    ("fr", include_bytes!("../../assets/flags/png/FR.png")),
    ("de", include_bytes!("../../assets/flags/png/DE.png")),
    ("it", include_bytes!("../../assets/flags/png/IT.png")),
    ("es", include_bytes!("../../assets/flags/png/ES.png")),
    ("pt", include_bytes!("../../assets/flags/png/PT.png")),
    ("ru", include_bytes!("../../assets/flags/png/RU.png")),
    ("nl", include_bytes!("../../assets/flags/png/NL.png")),
    ("pl", include_bytes!("../../assets/flags/png/PL.png")),
    ("uk", include_bytes!("../../assets/flags/png/UA.png")),
    ("cs", include_bytes!("../../assets/flags/png/CZ.png")),
    ("sv", include_bytes!("../../assets/flags/png/SE.png")),
    ("da", include_bytes!("../../assets/flags/png/DK.png")),
    ("fi", include_bytes!("../../assets/flags/png/FI.png")),
    ("el", include_bytes!("../../assets/flags/png/GR.png")),
    ("hu", include_bytes!("../../assets/flags/png/HU.png")),
    ("ro", include_bytes!("../../assets/flags/png/RO.png")),
    ("bg", include_bytes!("../../assets/flags/png/BG.png")),
    ("hr", include_bytes!("../../assets/flags/png/HR.png")),
    ("et", include_bytes!("../../assets/flags/png/EE.png")),
    ("lv", include_bytes!("../../assets/flags/png/LV.png")),
    ("lt", include_bytes!("../../assets/flags/png/LT.png")),
    ("mt", include_bytes!("../../assets/flags/png/MT.png")),
    ("sk", include_bytes!("../../assets/flags/png/SK.png")),
    ("sl", include_bytes!("../../assets/flags/png/SI.png")),
    ("ar", include_bytes!("../../assets/flags/png/SA.png")),
    ("id", include_bytes!("../../assets/flags/png/ID.png")),
    ("th", include_bytes!("../../assets/flags/png/TH.png")),
    ("vi", include_bytes!("../../assets/flags/png/VN.png")),
    ("tr", include_bytes!("../../assets/flags/png/TR.png")),
    ("hi", include_bytes!("../../assets/flags/png/IN.png")),
    ("ms", include_bytes!("../../assets/flags/png/MY.png")),
    ("fil", include_bytes!("../../assets/flags/png/PH.png")),
    ("fa", include_bytes!("../../assets/flags/png/IR.png")),
    ("mk", include_bytes!("../../assets/flags/png/MK.png")),
];

/// 语言 id → 旗子 PNG 字节。
///
/// 语言不在表里就是 `None`（不画旗子，也不留空白）。别名先过
/// `to_lang_key` 归一，所以 `"English"`、`"chinese"` 也能取到。
pub(crate) fn flag_png(lang: &str) -> Option<&'static [u8]> {
    let key = oneasr_core::lang::to_lang_key(lang);
    FLAGS
        .iter()
        .find(|(id, _)| *id == key)
        .map(|(_, bytes)| *bytes)
}

/// 旗子图，按语言 id 缓存。
///
/// 解码与字节拷贝只做一次：语言下拉一次要画 39 面旗子，每次渲染都重新拷一遍
/// 字节是白花钱。
fn flag_images() -> &'static HashMap<&'static str, Arc<Image>> {
    static IMAGES: OnceLock<HashMap<&'static str, Arc<Image>>> = OnceLock::new();
    IMAGES.get_or_init(|| {
        FLAGS
            .iter()
            .map(|(id, bytes)| {
                (
                    *id,
                    Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec())),
                )
            })
            .collect()
    })
}

/// 语言旗子元素。没有旗子的语言给一个空 div（不留空白）。
/// `border` 用主题描边：白底旗（日、韩）在白卡片上仍有 1px 框，深色主题沿用各自的描边，不改旗面。
pub(crate) fn flag_element(lang: &str, border: Hsla) -> AnyElement {
    let key = oneasr_core::lang::to_lang_key(lang);
    // 旗子表与解码缓存是同一份数据：表里没有这门语言，就不画旗子。
    match (flag_png(&key), flag_images().get(key.as_str())) {
        (Some(_), Some(image)) => div()
            .w(px(FLAG_W))
            .h(px(FLAG_H))
            .flex_shrink_0()
            .overflow_hidden()
            .border_1()
            .border_color(border)
            .child(
                gpui_kit::img(ImageSource::Image(image.clone()))
                    .w_full()
                    .h_full(),
            )
            .into_any_element(),
        _ => div().into_any_element(),
    }
}

#[cfg(test)]
mod tests {
    use super::{FLAGS, flag_png};
    use oneasr_core::lang::ALL_LANGUAGES;

    /// PNG 的文件头。旗子是 PNG，不是 SVG——SVG 在 GPUI 里只能画单色。
    const PNG_MAGIC: &[u8] = b"\x89PNG\r\n\x1a\n";

    #[test]
    fn every_language_has_a_flag() {
        for lang in ALL_LANGUAGES {
            let png = flag_png(lang.id).unwrap_or_else(|| panic!("{} 没有旗子", lang.id));
            assert!(png.starts_with(PNG_MAGIC), "{} 的旗子不是 PNG", lang.id);
        }
    }

    #[test]
    fn auto_language_gets_its_own_globe() {
        let auto = flag_png("auto").expect("自动识别也要有个图");
        assert!(auto.starts_with(PNG_MAGIC), "自动识别的图不是 PNG");
        for (id, bytes) in FLAGS {
            if *id != "auto" {
                assert_ne!(auto, *bytes, "自动识别不能跟 {id} 用同一个图");
            }
        }
    }

    #[test]
    fn aliases_resolve_to_the_same_flag() {
        assert_eq!(flag_png("English"), flag_png("en"));
        assert_eq!(flag_png("chinese"), flag_png("zh"));
        assert_eq!(flag_png("zh-CN"), flag_png("zh"));
    }

    #[test]
    fn unknown_language_has_no_flag() {
        assert!(flag_png("xx").is_none());
    }

    /// PNG 头里的宽高（大端 u32，在字节 16..24）。
    fn png_size(bytes: &[u8]) -> (u32, u32) {
        let be = |off: usize| {
            u32::from_be_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
        };
        (be(16), be(20))
    }

    #[test]
    fn every_flag_is_rasterized_at_the_same_three_by_two_size() {
        // 旗子统一 48×32（3:2）：显示时压成 21×14 才不会被拉扁。
        // 地球图以前是 32×32（源 SVG 是方的），压扁后不但变形，还跟文字没中轴对齐。
        for (id, bytes) in FLAGS {
            assert_eq!(png_size(bytes), (48, 32), "{id} 的 PNG 不是 48×32");
        }
    }

    #[test]
    fn every_flag_is_registered_once() {
        let mut seen = std::collections::HashSet::new();
        for (id, _) in FLAGS {
            assert!(seen.insert(*id), "旗子表里有重复的语言：{id}");
        }
    }
}

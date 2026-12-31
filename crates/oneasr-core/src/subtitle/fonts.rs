//! 字幕字体目录扫描，以及给 libass / GPUI 用的家族名。
//!
//! libass 按 OpenType Name ID 1（`Smiley Sans Oblique`）找字体。Name ID 16
//! （`Smiley Sans`）对得上 GPUI 在 Windows DirectWrite / macOS Core Text /
//! Linux fontconfig 里登记的名字，但写进 ASS 会让 libass 退回 Arial。
//! 所以 `AssStyle.font_name` 存 Name ID 1，预览再经
//! [`resolve_preview_family`] 换成 GPUI 真正登记的那个名字。

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

/// 内置字幕字体在 ModelScope 上的钉死来源（与 `scripts/fonts-checksums.txt` 对账）。
pub const FONTS_MS_BASE_URL: &str = "https://modelscope.cn/models/eclipse005/cuda-runtime-12.8/resolve/06af611407eab63586743b76840122e25110ccea/fonts";

/// 单个按需下载的字体/许可文件规格。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltinFontFile {
    pub file_name: &'static str,
    pub expected_size: u64,
    pub sha256: &'static str,
}

/// 随按需下载的 SIL OFL 1.1 字体一并补齐的许可文本。
pub const BUILTIN_FONT_LICENSES: &[BuiltinFontFile] = &[
    BuiltinFontFile {
        file_name: "FONTS-NOTICE.txt",
        expected_size: 2_421,
        sha256: "48a772d490a835adaa83e4d1f928040ad12ee50a7e0f1da7256a78654838ccea",
    },
    BuiltinFontFile {
        file_name: "FONTS-OFL-1.1.txt",
        expected_size: 4_665,
        sha256: "47b0cee6924b3683a02d895656b480bd1159abcc15281fdf36aa8aa861812a0a",
    },
];

/// 按需下载单个内置字体家族的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FontDownloadOutcome {
    Completed,
    Cancelled,
    Failed(String),
}

/// 5 个 SIL OFL 1.1 字幕字体家族。顺序就是字体选择器里的顺序。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltinFontSpec {
    pub id: &'static str,
    pub file_name: &'static str,
    /// libass 匹配用的 Name ID 1。ASS 与烧录必须写这个，不能写 Name ID 16。
    pub ass_family: &'static str,
    /// GPUI 通常登记的 Name ID 16。与 Name ID 1 相同时两边写同一个。
    pub typographic_family: &'static str,
    pub zh_name: &'static str,
    pub en_name: &'static str,
    pub lang_tag_zh: &'static str,
    pub lang_tag_en: &'static str,
    /// 该家族需下载的全部字重文件（均落在 `fonts/` 目录）。
    pub files: &'static [BuiltinFontFile],
}

pub const BUILTIN_FONTS: &[BuiltinFontSpec] = &[
    BuiltinFontSpec {
        id: "noto-sans-sc",
        file_name: "NotoSansSC-Bold.otf",
        ass_family: "Noto Sans SC",
        typographic_family: "Noto Sans SC",
        zh_name: "思源黑体",
        en_name: "Noto Sans SC",
        lang_tag_zh: "中文 · 英语 · 日语 · 俄语",
        lang_tag_en: "ZH · EN · JA · RU",
        files: &[
            BuiltinFontFile {
                file_name: "NotoSansSC-Regular.otf",
                expected_size: 8_331_336,
                sha256: "faa6c9df652116dde789d351359f3d7e5d2285a2b2a1f04a2d7244df706d5ea9",
            },
            BuiltinFontFile {
                file_name: "NotoSansSC-Bold.otf",
                expected_size: 8_543_168,
                sha256: "c6cb5a93abaa9edc8ee7463b7ebb7f42d618d40e6ed2f7a5371c97b0b64767c0",
            },
        ],
    },
    BuiltinFontSpec {
        id: "smiley-sans",
        file_name: "SmileySans-Oblique.ttf",
        ass_family: "Smiley Sans Oblique",
        typographic_family: "Smiley Sans",
        zh_name: "得意黑",
        en_name: "Smiley Sans",
        lang_tag_zh: "简中 · 英语 · 俄语 · 日文假名",
        lang_tag_en: "ZH (Hans) · EN · RU · Kana",
        files: &[BuiltinFontFile {
            file_name: "SmileySans-Oblique.ttf",
            expected_size: 2_629_764,
            sha256: "b447d7e781f08bc95c4c9f23ba71ed2b8ebb639aa7184485c71c4ca5afcd25c4",
        }],
    },
    BuiltinFontSpec {
        id: "lxgw-wenkai",
        file_name: "LXGWWenKaiLite-Medium.ttf",
        ass_family: "LXGW WenKai Lite Medium",
        typographic_family: "LXGW WenKai Lite",
        zh_name: "霞鹜文楷",
        en_name: "LXGW WenKai",
        lang_tag_zh: "简繁中文 · 日语 · 英语 · 俄语",
        lang_tag_en: "ZH (Hans/Hant) · JA · EN · RU",
        files: &[BuiltinFontFile {
            file_name: "LXGWWenKaiLite-Medium.ttf",
            expected_size: 13_801_408,
            sha256: "9282063131640c9558a102560cf6d6f8ecc4bb441e74f2bcff032ce4786238d0",
        }],
    },
    BuiltinFontSpec {
        id: "noto-serif-sc",
        file_name: "NotoSerifSC-Bold.otf",
        ass_family: "Noto Serif SC",
        typographic_family: "Noto Serif SC",
        zh_name: "思源宋体",
        en_name: "Noto Serif SC",
        lang_tag_zh: "中文 · 英语 · 日语 · 俄语",
        lang_tag_en: "ZH · EN · JA · RU",
        files: &[
            BuiltinFontFile {
                file_name: "NotoSerifSC-Regular.otf",
                expected_size: 11_625_800,
                sha256: "e8f396decc1f0963a016a989c3d8852e863d1350996f573860a80767c83a1cd3",
            },
            BuiltinFontFile {
                file_name: "NotoSerifSC-Bold.otf",
                expected_size: 12_094_336,
                sha256: "24693d48bdb9152f0a06b02af625638a1097abd6de4010ebba027f6e82710527",
            },
        ],
    },
    BuiltinFontSpec {
        id: "montserrat",
        file_name: "Montserrat-Bold.ttf",
        ass_family: "Montserrat",
        typographic_family: "Montserrat",
        zh_name: "Montserrat",
        en_name: "Montserrat",
        lang_tag_zh: "英语 · 欧洲拉丁文字 · 俄语",
        lang_tag_en: "EN · Latin · RU",
        files: &[BuiltinFontFile {
            file_name: "Montserrat-Bold.ttf",
            expected_size: 454_864,
            sha256: "bc6e854971cea46b463be6f9eef4d9cd52f51cfc1fc0dd90c9d3e6483dc0ec61",
        }],
    },
];

pub fn builtin_by_id(id: &str) -> Option<&'static BuiltinFontSpec> {
    BUILTIN_FONTS.iter().find(|spec| spec.id == id)
}

/// 判断内置字体家族所需的全部字重文件是否都已就绪（按精确字节大小快判，不在渲染路径读整文件）。
pub fn builtin_font_installed(spec: &BuiltinFontSpec, fonts_dir: &Path) -> bool {
    spec.files.iter().all(|file| {
        std::fs::metadata(fonts_dir.join(file.file_name))
            .is_ok_and(|meta| meta.is_file() && meta.len() == file.expected_size)
    })
}

/// 按需下载指定内置字体家族到 `fonts_dir`（复用模型的 ModelScope 断点续传与 SHA-256 校验）。
/// 若提供 `licenses_dir` 且缺少 SIL OFL 许可文本，会顺带补齐（失败不影响已校验的字体本身）。
pub fn download_builtin_font(
    id: &str,
    fonts_dir: &Path,
    licenses_dir: Option<&Path>,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(u64, u64),
) -> FontDownloadOutcome {
    let Some(spec) = builtin_by_id(id) else {
        return FontDownloadOutcome::Failed(format!("unknown builtin font: {id}"));
    };
    let files: Vec<crate::model::download::RemoteAssetFile> = spec
        .files
        .iter()
        .map(|f| crate::model::download::RemoteAssetFile {
            file_name: f.file_name.to_owned(),
            url: format!("{FONTS_MS_BASE_URL}/{}", f.file_name),
            expected_size: f.expected_size,
            sha256: f.sha256,
        })
        .collect();
    let outcome = crate::model::download::download_resumable_files(
        &files,
        fonts_dir,
        cancel,
        0.06,
        |downloaded, total, _, _| on_progress(downloaded, total),
    );
    match outcome {
        crate::model::download::AssetDownloadOutcome::Completed => {
            if let Some(dir) = licenses_dir {
                let missing_licenses: Vec<crate::model::download::RemoteAssetFile> =
                    BUILTIN_FONT_LICENSES
                        .iter()
                        .filter(|f| {
                            !std::fs::metadata(dir.join(f.file_name))
                                .is_ok_and(|m| m.is_file() && m.len() == f.expected_size)
                        })
                        .map(|f| crate::model::download::RemoteAssetFile {
                            file_name: f.file_name.to_owned(),
                            url: format!("{FONTS_MS_BASE_URL}/{}", f.file_name),
                            expected_size: f.expected_size,
                            sha256: f.sha256,
                        })
                        .collect();
                if !missing_licenses.is_empty() {
                    let _ = crate::model::download::download_resumable_files(
                        &missing_licenses,
                        dir,
                        cancel,
                        0.5,
                        |_, _, _, _| {},
                    );
                }
            }
            FontDownloadOutcome::Completed
        }
        crate::model::download::AssetDownloadOutcome::Cancelled => FontDownloadOutcome::Cancelled,
        crate::model::download::AssetDownloadOutcome::Failed { message, .. } => {
            FontDownloadOutcome::Failed(message)
        }
    }
}

fn builtin_by_file_name(file_name: &str) -> Option<&'static BuiltinFontSpec> {
    // 常规体和粗体共享 ASS 家族，菜单只列一次，字重由粗体开关决定。
    if file_name.eq_ignore_ascii_case("NotoSansSC-Regular.otf") {
        return builtin_by_id("noto-sans-sc");
    }
    if file_name.eq_ignore_ascii_case("NotoSerifSC-Regular.otf") {
        return builtin_by_id("noto-serif-sc");
    }
    BUILTIN_FONTS
        .iter()
        .find(|spec| spec.file_name.eq_ignore_ascii_case(file_name))
}

/// `name` 表里读出来的家族名。损坏或截断的字节返回 `None`，不 panic。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontNames {
    /// Name ID 1。优先 Windows 英文（platform 3 / 0x0409），这是 libass 用的名字。
    pub family: String,
    /// Name ID 16。GPUI 常常登记这个，而不是 Name ID 1。
    pub typographic_family: Option<String>,
    /// Name ID 1 与 16 的其余写法（本地化名、Mac 名）。
    pub localized_families: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredFont {
    pub path: PathBuf,
    pub file_name: String,
    pub builtin_id: Option<&'static str>,
    /// 写进 ASS / 交给 libass 的家族名。内置字体用清单里核对过的 Name ID 1。
    pub ass_family: String,
    /// 给 GPUI 试的名字，排在前面的优先（typographic，然后本地化，然后 Name ID 1）。
    pub preview_candidates: Vec<String>,
}

pub fn read_otf_font_names(bytes: &[u8]) -> Option<FontNames> {
    let table = find_name_table(bytes)?;
    parse_name_table(table)
}

/// 扫描 `*.ttf` / `*.otf`（大小写不敏感）。内置字体按 [`BUILTIN_FONTS`] 的顺序
/// 排在前面，用户丢进来的其余文件按显示名排序。
pub fn scan_fonts_dir(dir: &Path) -> Vec<DiscoveredFont> {
    scan_fonts_with_faces(dir, |_, _| {})
}

/// 菜单按家族合并，渲染端仍需注册同一家族的所有字重。复用解析名称时读取的字节。
pub fn scan_fonts_with_faces(
    dir: &Path,
    register: impl FnMut(&Path, Vec<u8>),
) -> Vec<DiscoveredFont> {
    scan_fonts_with_cache(dir, |_, _, _| None, |_, _, _, _| {}, register)
}

/// 与 [`scan_fonts_with_faces`] 语义一致，但允许调用方按 `(path, len, mtime)` 缓存
/// 已注册字体的元数据，避免启动二次扫描与打开样式检查器时重复读入几十 MB 字体文件。
pub fn scan_fonts_with_cache(
    dir: &Path,
    mut cache_get: impl FnMut(&Path, u64, Option<std::time::SystemTime>) -> Option<DiscoveredFont>,
    mut cache_put: impl FnMut(&Path, u64, Option<std::time::SystemTime>, &DiscoveredFont),
    mut register: impl FnMut(&Path, Vec<u8>),
) -> Vec<DiscoveredFont> {
    let mut builtins: Vec<Option<DiscoveredFont>> = vec![None; BUILTIN_FONTS.len()];
    let mut customs = Vec::new();
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return Vec::new(),
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() || !is_font_file(&path) {
            continue;
        }
        let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let file_name = file_name.to_string();
        let meta = std::fs::metadata(&path).ok();
        let len = meta.as_ref().map(|m| m.len());
        let mtime = meta.as_ref().and_then(|m| m.modified().ok());
        if let Some(len) = len
            && let Some(cached) = cache_get(&path, len, mtime)
        {
            if let Some(spec) = builtin_by_file_name(&file_name) {
                let slot = &mut builtins[builtin_index(spec)];
                if slot.is_some() && !file_name.eq_ignore_ascii_case(spec.file_name) {
                    continue;
                }
                *slot = Some(cached);
            } else {
                customs.push(cached);
            }
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let parsed = read_otf_font_names(&bytes);
        register(&path, bytes);
        if let Some(spec) = builtin_by_file_name(&file_name) {
            let item = DiscoveredFont {
                path: path.clone(),
                file_name: file_name.clone(),
                builtin_id: Some(spec.id),
                ass_family: spec.ass_family.to_string(),
                preview_candidates: builtin_candidates(spec, parsed.as_ref()),
            };
            // 先写入元数据缓存再做菜单去重，避免同家族另一字重（如 Noto Regular）每次重复读盘。
            if let Some(len) = len {
                cache_put(&path, len, mtime, &item);
            }
            let slot = &mut builtins[builtin_index(spec)];
            if slot.is_some() && !file_name.eq_ignore_ascii_case(spec.file_name) {
                continue;
            }
            *slot = Some(item);
            continue;
        }
        let discovered = custom_font(path.clone(), file_name, parsed);
        if let Some(len) = len {
            cache_put(&path, len, mtime, &discovered);
        }
        customs.push(discovered);
    }
    customs.sort_by(|a, b| {
        display_name(a)
            .to_lowercase()
            .cmp(&display_name(b).to_lowercase())
            .then_with(|| a.file_name.to_lowercase().cmp(&b.file_name.to_lowercase()))
    });
    builtins.into_iter().flatten().chain(customs).collect()
}

/// 把 ASS 里的 Name ID 1 换成 GPUI `all_font_names()` 里真正登记的那个。
/// 对不上就原样返回，系统字体因此不用进 `discovered` 也能继续用。
pub fn resolve_preview_family(
    ass_family: &str,
    discovered: &[DiscoveredFont],
    available_families: &[String],
) -> String {
    let want = ass_family.trim();
    if want.is_empty() {
        return String::new();
    }
    if let Some(font) = discovered.iter().find(|font| font_matches(font, want)) {
        for candidate in &font.preview_candidates {
            if let Some(hit) = find_available(available_families, candidate) {
                return hit.to_string();
            }
        }
    }
    if let Some(hit) = find_available(available_families, want) {
        return hit.to_string();
    }
    want.to_string()
}

fn font_matches(font: &DiscoveredFont, want: &str) -> bool {
    font.ass_family.eq_ignore_ascii_case(want)
        || font
            .preview_candidates
            .iter()
            .any(|name| name.eq_ignore_ascii_case(want))
}

fn find_available<'a>(available: &'a [String], want: &str) -> Option<&'a str> {
    available
        .iter()
        .find(|name| name.eq_ignore_ascii_case(want))
        .map(String::as_str)
}

fn display_name(font: &DiscoveredFont) -> &str {
    font.preview_candidates
        .first()
        .map(String::as_str)
        .unwrap_or(&font.ass_family)
}

fn builtin_index(spec: &BuiltinFontSpec) -> usize {
    BUILTIN_FONTS
        .iter()
        .position(|item| item.id == spec.id)
        .unwrap_or(0)
}

fn builtin_candidates(spec: &BuiltinFontSpec, parsed: Option<&FontNames>) -> Vec<String> {
    let mut out = Vec::new();
    push_unique(&mut out, spec.typographic_family);
    if let Some(parsed) = parsed {
        if let Some(name) = parsed.typographic_family.as_deref() {
            push_unique(&mut out, name);
        }
        for name in &parsed.localized_families {
            push_unique(&mut out, name);
        }
        push_unique(&mut out, &parsed.family);
    }
    push_unique(&mut out, spec.ass_family);
    out
}

fn custom_font(path: PathBuf, file_name: String, parsed: Option<FontNames>) -> DiscoveredFont {
    let stem = Path::new(&file_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("font")
        .trim()
        .to_string();
    let Some(parsed) = parsed else {
        return DiscoveredFont {
            path,
            file_name,
            builtin_id: None,
            ass_family: stem.clone(),
            preview_candidates: vec![stem],
        };
    };
    let mut preview_candidates = Vec::new();
    if let Some(name) = parsed.typographic_family.as_deref() {
        push_unique(&mut preview_candidates, name);
    }
    for name in &parsed.localized_families {
        push_unique(&mut preview_candidates, name);
    }
    push_unique(&mut preview_candidates, &parsed.family);
    if preview_candidates.is_empty() {
        push_unique(&mut preview_candidates, &stem);
    }
    DiscoveredFont {
        path,
        file_name,
        builtin_id: None,
        ass_family: parsed.family,
        preview_candidates,
    }
}

fn push_unique(out: &mut Vec<String>, name: &str) {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 256 {
        return;
    }
    if out.iter().any(|have| have.eq_ignore_ascii_case(trimmed)) {
        return;
    }
    out.push(trimmed.to_string());
}

pub(crate) fn is_font_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("ttf") || ext.eq_ignore_ascii_case("otf"))
}

fn find_name_table(bytes: &[u8]) -> Option<&[u8]> {
    if bytes.len() < 12 {
        return None;
    }
    let scaler = u32_at(bytes, 0)?;
    if !matches!(scaler, 0x0001_0000 | 0x4F54_544F | 0x7472_7565) {
        return None;
    }
    let num_tables = u16_at(bytes, 4)? as usize;
    if num_tables == 0 || num_tables > 128 {
        return None;
    }
    let directory_end = 12usize.checked_add(num_tables.checked_mul(16)?)?;
    if directory_end > bytes.len() {
        return None;
    }
    for index in 0..num_tables {
        let rec = 12 + index * 16;
        if &bytes[rec..rec + 4] != b"name" {
            continue;
        }
        let offset = u32_at(bytes, rec + 8)? as usize;
        let length = u32_at(bytes, rec + 12)? as usize;
        let end = offset.checked_add(length)?;
        return bytes.get(offset..end);
    }
    None
}

fn parse_name_table(table: &[u8]) -> Option<FontNames> {
    if table.len() < 6 {
        return None;
    }
    let format = u16_at(table, 0)?;
    if format > 1 {
        return None;
    }
    let count = u16_at(table, 2)? as usize;
    if count > 512 {
        return None;
    }
    let string_offset = u16_at(table, 4)? as usize;
    let records_end = 6usize.checked_add(count.checked_mul(12)?)?;
    if records_end > table.len() || string_offset > table.len() {
        return None;
    }
    let mut records = Vec::new();
    for index in 0..count {
        let rec = 6 + index * 12;
        let platform = u16_at(table, rec)?;
        let encoding = u16_at(table, rec + 2)?;
        let language = u16_at(table, rec + 4)?;
        let name_id = u16_at(table, rec + 6)?;
        if name_id != 1 && name_id != 16 {
            continue;
        }
        let length = u16_at(table, rec + 8)? as usize;
        let offset = u16_at(table, rec + 10)? as usize;
        let start = string_offset.checked_add(offset)?;
        let end = start.checked_add(length)?;
        let Some(raw) = table.get(start..end) else {
            continue;
        };
        let Some(text) = decode_name(platform, encoding, raw) else {
            continue;
        };
        let score = name_score(platform, language);
        if score == 0 {
            continue;
        }
        records.push((name_id, score, text));
    }
    let family = best_name(&records, 1);
    let typographic = best_name(&records, 16);
    let family = family.or_else(|| typographic.clone())?;
    let mut localized_families = Vec::new();
    for (_, _, text) in &records {
        push_unique(&mut localized_families, text);
    }
    Some(FontNames {
        family,
        typographic_family: typographic,
        localized_families,
    })
}

fn best_name(records: &[(u16, u32, String)], name_id: u16) -> Option<String> {
    records
        .iter()
        .filter(|rec| rec.0 == name_id)
        .max_by_key(|rec| rec.1)
        .map(|rec| rec.2.clone())
}

fn name_score(platform: u16, language: u16) -> u32 {
    match (platform, language) {
        (3, 0x0409) => 500,
        (3, 0x0000) => 450,
        (3, _) => 300,
        (0, _) => 200,
        (1, 0) => 100,
        (1, _) => 80,
        _ => 0,
    }
}

fn decode_name(platform: u16, encoding: u16, raw: &[u8]) -> Option<String> {
    match (platform, encoding) {
        (3, 1 | 10) | (0, 0 | 1 | 3 | 4) => decode_utf16be(raw),
        (1, 0) => decode_mac_roman(raw),
        _ => None,
    }
}

fn decode_utf16be(raw: &[u8]) -> Option<String> {
    if raw.len() < 2 {
        return None;
    }
    let even = raw.len() & !1;
    let (chunks, _) = raw[..even].as_chunks::<2>();
    let units: Vec<u16> = chunks
        .iter()
        .map(|pair| u16::from_be_bytes(*pair))
        .collect();
    sanitize_name(&String::from_utf16_lossy(&units))
}

fn decode_mac_roman(raw: &[u8]) -> Option<String> {
    let mut out = String::with_capacity(raw.len());
    for &byte in raw {
        let ch = if byte < 0x80 {
            char::from_u32(u32::from(byte))?
        } else {
            char::from_u32(MAC_ROMAN_HIGH[usize::from(byte - 0x80)])?
        };
        out.push(ch);
    }
    sanitize_name(&out)
}

fn sanitize_name(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > 256
        || trimmed
            .chars()
            .any(|ch| ch == '\0' || ch == '\n' || ch == '\r')
    {
        return None;
    }
    Some(trimmed.to_string())
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    let pair = bytes.get(at..at + 2)?;
    Some(u16::from_be_bytes([pair[0], pair[1]]))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    let quad = bytes.get(at..at + 4)?;
    Some(u32::from_be_bytes([quad[0], quad[1], quad[2], quad[3]]))
}

/// Mac OS Roman 的 0x80..=0xFF。0x00..=0x7F 就是 ASCII，不在这张表里。
const MAC_ROMAN_HIGH: [u32; 128] = [
    0x00C4, 0x00C5, 0x00C7, 0x00C9, 0x00D1, 0x00D6, 0x00DC, 0x00E1, 0x00E0, 0x00E2, 0x00E4, 0x00E3,
    0x00E5, 0x00E7, 0x00E9, 0x00E8, 0x00EA, 0x00EB, 0x00ED, 0x00EC, 0x00EE, 0x00EF, 0x00F1, 0x00F3,
    0x00F2, 0x00F4, 0x00F6, 0x00F5, 0x00FA, 0x00F9, 0x00FB, 0x00FC, 0x2020, 0x00B0, 0x00A2, 0x00A3,
    0x00A7, 0x2022, 0x00B6, 0x00DF, 0x00AE, 0x00A9, 0x2122, 0x00B4, 0x00A8, 0x2260, 0x00C6, 0x00D8,
    0x221E, 0x00B1, 0x2264, 0x2265, 0x00A5, 0x00B5, 0x2202, 0x2211, 0x220F, 0x03C0, 0x222B, 0x00AA,
    0x00BA, 0x03A9, 0x00E6, 0x00F8, 0x00BF, 0x00A1, 0x00AC, 0x221A, 0x0192, 0x2248, 0x2206, 0x00AB,
    0x00BB, 0x2026, 0x00A0, 0x00C0, 0x00C3, 0x00D5, 0x0152, 0x0153, 0x2013, 0x2014, 0x201C, 0x201D,
    0x2018, 0x2019, 0x00F7, 0x25CA, 0x00FF, 0x0178, 0x2044, 0x20AC, 0x2039, 0x203A, 0xFB01, 0xFB02,
    0x2021, 0x00B7, 0x201A, 0x201E, 0x2030, 0x00C2, 0x00CA, 0x00C1, 0x00CB, 0x00C8, 0x00CD, 0x00CE,
    0x00CF, 0x00CC, 0x00D3, 0x00D4, 0xF8FF, 0x00D2, 0x00DA, 0x00DB, 0x00D9, 0x0131, 0x02C6, 0x02DC,
    0x00AF, 0x02D8, 0x02D9, 0x02DA, 0x00B8, 0x02DD, 0x02DB, 0x02C7,
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    struct NameSpec {
        platform: u16,
        encoding: u16,
        language: u16,
        name_id: u16,
        bytes: Vec<u8>,
    }

    fn utf16be(text: &str) -> Vec<u8> {
        text.encode_utf16()
            .flat_map(|unit| unit.to_be_bytes())
            .collect()
    }

    fn font_with_names(scaler: u32, names: &[NameSpec]) -> Vec<u8> {
        let mut records: Vec<u8> = Vec::new();
        let mut storage: Vec<u8> = Vec::new();
        for spec in names {
            let offset = u16::try_from(storage.len()).unwrap();
            let length = u16::try_from(spec.bytes.len()).unwrap();
            records.extend(spec.platform.to_be_bytes());
            records.extend(spec.encoding.to_be_bytes());
            records.extend(spec.language.to_be_bytes());
            records.extend(spec.name_id.to_be_bytes());
            records.extend(length.to_be_bytes());
            records.extend(offset.to_be_bytes());
            storage.extend(&spec.bytes);
        }
        let string_offset = u16::try_from(6 + records.len()).unwrap();
        let mut name = Vec::new();
        name.extend(0u16.to_be_bytes());
        name.extend(u16::try_from(names.len()).unwrap().to_be_bytes());
        name.extend(string_offset.to_be_bytes());
        name.extend(records);
        name.extend(storage);

        let mut font = Vec::new();
        font.extend(scaler.to_be_bytes());
        font.extend(1u16.to_be_bytes());
        font.extend(16u16.to_be_bytes());
        font.extend(0u16.to_be_bytes());
        font.extend(0u16.to_be_bytes());
        font.extend(b"name");
        font.extend(0u32.to_be_bytes());
        font.extend(28u32.to_be_bytes());
        font.extend(u32::try_from(name.len()).unwrap().to_be_bytes());
        font.extend(name);
        font
    }

    #[test]
    fn name_table_reads_id1_id16_utf16_and_mac_roman() {
        let font = font_with_names(
            0x0001_0000,
            &[
                NameSpec {
                    platform: 3,
                    encoding: 1,
                    language: 0x0409,
                    name_id: 1,
                    bytes: utf16be("Smiley Sans Oblique"),
                },
                NameSpec {
                    platform: 3,
                    encoding: 1,
                    language: 0x0409,
                    name_id: 16,
                    bytes: utf16be("Smiley Sans"),
                },
                NameSpec {
                    platform: 3,
                    encoding: 1,
                    language: 0x0804,
                    name_id: 1,
                    bytes: utf16be("得意黑"),
                },
                NameSpec {
                    platform: 1,
                    encoding: 0,
                    language: 0,
                    name_id: 16,
                    bytes: b"Smiley Sans".to_vec(),
                },
            ],
        );
        let names = read_otf_font_names(&font).expect("合法 name 表");
        assert_eq!(names.family, "Smiley Sans Oblique");
        assert_eq!(names.typographic_family.as_deref(), Some("Smiley Sans"));
        assert!(names.localized_families.iter().any(|name| name == "得意黑"));

        let mac = font_with_names(
            0x4F54_544F,
            &[NameSpec {
                platform: 1,
                encoding: 0,
                language: 0,
                name_id: 1,
                bytes: b"A\x80".to_vec(),
            }],
        );
        assert_eq!(read_otf_font_names(&mac).unwrap().family, "AÄ");
    }

    #[test]
    fn corrupt_name_tables_return_none_without_panicking() {
        let good = font_with_names(
            0x0001_0000,
            &[NameSpec {
                platform: 3,
                encoding: 1,
                language: 0x0409,
                name_id: 1,
                bytes: utf16be("Noto Sans SC"),
            }],
        );
        let mut truncated = good.clone();
        truncated.truncate(20);
        let mut huge_count = good.clone();
        huge_count[4] = 0xff;
        huge_count[5] = 0xff;
        for bytes in [
            &[][..],
            &[0u8][..],
            &good[..4],
            truncated.as_slice(),
            huge_count.as_slice(),
            &[0xff; 80][..],
        ] {
            let _ = read_otf_font_names(bytes);
        }
        let mut cut_record = good;
        let name_off = 28;
        cut_record[name_off + 8] = 0;
        cut_record[name_off + 9] = 50;
        assert!(
            read_otf_font_names(&cut_record).is_none(),
            "越界的 name 记录应被丢掉；只剩这一条时读不到家族名"
        );
    }

    fn temp_dir(tag: &str) -> PathBuf {
        static SEQ: AtomicU32 = AtomicU32::new(1);
        let dir = std::env::temp_dir().join(format!(
            "oneasr_fonts_{tag}_{}_{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn noto_weights_share_one_menu_entry_per_family() {
        let dir = temp_dir("weights");
        for family in ["Sans", "Serif"] {
            for weight in ["Regular", "Bold"] {
                std::fs::write(dir.join(format!("Noto{family}SC-{weight}.otf")), b"fixture")
                    .unwrap();
            }
        }
        let mut files = Vec::new();
        let found = scan_fonts_with_faces(&dir, |path, _| files.push(path.to_path_buf()));
        assert_eq!(files.len(), 4);
        assert!(
            found
                .iter()
                .all(|font| font.file_name.ends_with("-Bold.otf"))
        );
        let ids: Vec<_> = found.iter().map(|font| font.builtin_id).collect();
        assert_eq!(ids, vec![Some("noto-sans-sc"), Some("noto-serif-sc")]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn scan_orders_builtins_before_custom_fonts() {
        let dir = temp_dir("scan");
        let custom = font_with_names(
            0x0001_0000,
            &[
                NameSpec {
                    platform: 3,
                    encoding: 1,
                    language: 0x0409,
                    name_id: 1,
                    bytes: utf16be("Zed Face"),
                },
                NameSpec {
                    platform: 3,
                    encoding: 1,
                    language: 0x0409,
                    name_id: 16,
                    bytes: utf16be("Zed"),
                },
            ],
        );
        let earlier = font_with_names(
            0x0001_0000,
            &[NameSpec {
                platform: 3,
                encoding: 1,
                language: 0x0409,
                name_id: 1,
                bytes: utf16be("Alpha Face"),
            }],
        );
        std::fs::write(dir.join("notes.txt"), b"ignore").unwrap();
        std::fs::write(dir.join("Montserrat-Bold.ttf"), b"not-a-font").unwrap();
        std::fs::write(dir.join("SmileySans-Oblique.TTF"), b"not-a-font").unwrap();
        std::fs::write(dir.join("zed.otf"), &custom).unwrap();
        std::fs::write(dir.join("alpha.OTF"), &earlier).unwrap();

        let found = scan_fonts_dir(&dir);
        let ids: Vec<_> = found.iter().map(|font| font.builtin_id).collect();
        assert_eq!(
            ids,
            vec![Some("smiley-sans"), Some("montserrat"), None, None]
        );
        assert_eq!(found[0].ass_family, "Smiley Sans Oblique");
        assert_eq!(found[1].ass_family, "Montserrat");
        assert_eq!(found[2].ass_family, "Alpha Face");
        assert_eq!(found[3].ass_family, "Zed Face");
        assert_eq!(found[3].preview_candidates[0], "Zed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_preview_family_prefers_registered_typographic_name() {
        let discovered = vec![
            DiscoveredFont {
                path: PathBuf::from("smiley.ttf"),
                file_name: "SmileySans-Oblique.ttf".into(),
                builtin_id: Some("smiley-sans"),
                ass_family: "Smiley Sans Oblique".into(),
                preview_candidates: vec![
                    "Smiley Sans".into(),
                    "得意黑".into(),
                    "Smiley Sans Oblique".into(),
                ],
            },
            DiscoveredFont {
                path: PathBuf::from("noto.otf"),
                file_name: "NotoSansSC-Bold.otf".into(),
                builtin_id: Some("noto-sans-sc"),
                ass_family: "Noto Sans SC".into(),
                preview_candidates: vec!["Noto Sans SC".into()],
            },
        ];
        let available = vec![
            "Arial".into(),
            "smiley sans".into(),
            "Noto Sans SC".into(),
            "Microsoft YaHei".into(),
        ];
        assert_eq!(
            resolve_preview_family("Smiley Sans Oblique", &discovered, &available),
            "smiley sans"
        );
        assert_eq!(
            resolve_preview_family("Noto Sans SC", &discovered, &available),
            "Noto Sans SC"
        );
        assert_eq!(
            resolve_preview_family("Microsoft YaHei", &discovered, &available),
            "Microsoft YaHei"
        );
        assert_eq!(
            resolve_preview_family("Missing Font", &discovered, &available),
            "Missing Font"
        );
    }

    #[test]
    fn scan_fonts_with_cache_skips_rereading_unchanged_font() {
        use std::collections::HashMap;
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let dir = std::env::temp_dir().join(format!(
            "oneasr_fonts_cache_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let _cleanup = Cleanup(dir.clone());
        std::fs::write(dir.join("custom.ttf"), b"not-a-real-ttf").unwrap();

        type FontCacheEntry = (u64, Option<std::time::SystemTime>, DiscoveredFont);
        let cache: std::cell::RefCell<HashMap<PathBuf, FontCacheEntry>> =
            std::cell::RefCell::new(HashMap::new());
        let mut reads = 0usize;
        let first = scan_fonts_with_cache(
            &dir,
            |path, len, mtime| {
                cache
                    .borrow()
                    .get(path)
                    .filter(|(l, m, _)| *l == len && *m == mtime)
                    .map(|(_, _, f)| f.clone())
            },
            |path, len, mtime, font| {
                cache
                    .borrow_mut()
                    .insert(path.to_path_buf(), (len, mtime, font.clone()));
            },
            |_, _| reads += 1,
        );
        assert_eq!(first.len(), 1);
        assert_eq!(reads, 1);

        let second = scan_fonts_with_cache(
            &dir,
            |path, len, mtime| {
                cache
                    .borrow()
                    .get(path)
                    .filter(|(l, m, _)| *l == len && *m == mtime)
                    .map(|(_, _, f)| f.clone())
            },
            |path, len, mtime, font| {
                cache
                    .borrow_mut()
                    .insert(path.to_path_buf(), (len, mtime, font.clone()));
            },
            |_, _| reads += 1,
        );
        assert_eq!(second.len(), 1);
        assert_eq!(reads, 1, "未变更字体二次扫描必须命中缓存，不得重读文件");
        assert_eq!(first[0].file_name, second[0].file_name);

        // 同家族双字重（Bold + Regular）：即便菜单去重跳过 Regular，也必须缓存它避免反复重读。
        std::fs::write(dir.join("NotoSansSC-Bold.otf"), b"bold").unwrap();
        std::fs::write(dir.join("NotoSansSC-Regular.otf"), b"regular").unwrap();
        let family_reads = std::cell::Cell::new(0usize);
        let run_scan = || {
            scan_fonts_with_cache(
                &dir,
                |path, len, mtime| {
                    cache
                        .borrow()
                        .get(path)
                        .filter(|(l, m, _)| *l == len && *m == mtime)
                        .map(|(_, _, f)| f.clone())
                },
                |path, len, mtime, font| {
                    cache
                        .borrow_mut()
                        .insert(path.to_path_buf(), (len, mtime, font.clone()));
                },
                |_, _| family_reads.set(family_reads.get() + 1),
            )
        };
        let third = run_scan();
        assert_eq!(third.len(), 2, "同家族双字重在菜单中合并为 1 项");
        assert_eq!(family_reads.get(), 2, "首次扫入 Bold 与 Regular 各读一次");
        let fourth = run_scan();
        assert_eq!(fourth.len(), 2);
        assert_eq!(
            family_reads.get(),
            2,
            "二次扫描 Regular 也必须命中缓存不再重读"
        );
    }

    #[test]
    fn builtin_font_installed_requires_all_weights_and_exact_size() {
        let dir = temp_dir("installed");
        let spec = builtin_by_id("montserrat").expect("montserrat spec");
        assert!(!builtin_font_installed(spec, &dir));
        let path = dir.join(spec.files[0].file_name);
        std::fs::write(&path, b"short").unwrap();
        assert!(
            !builtin_font_installed(spec, &dir),
            "大小不符不得判为已安装"
        );
        std::fs::File::create(&path)
            .unwrap()
            .set_len(spec.files[0].expected_size)
            .unwrap();
        assert!(builtin_font_installed(spec, &dir));

        let noto = builtin_by_id("noto-sans-sc").expect("noto spec");
        std::fs::File::create(dir.join(noto.files[0].file_name))
            .unwrap()
            .set_len(noto.files[0].expected_size)
            .unwrap();
        assert!(
            !builtin_font_installed(noto, &dir),
            "双字重缺一不得判为已安装"
        );
        std::fs::File::create(dir.join(noto.files[1].file_name))
            .unwrap()
            .set_len(noto.files[1].expected_size)
            .unwrap();
        assert!(builtin_font_installed(noto, &dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn builtin_fonts_match_manifest_checksums() {
        let manifest_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("scripts")
            .join("fonts-checksums.txt");
        let text = std::fs::read_to_string(&manifest_path).expect("read fonts-checksums.txt");
        let mut manifest_entries = std::collections::BTreeMap::new();
        let mut cur_url = String::new();
        let mut cur_file = String::new();
        for raw in text.lines() {
            let line = raw.trim();
            if let Some(rest) = line.strip_prefix("# url ") {
                cur_url = rest.trim().to_string();
            } else if let Some(rest) = line.strip_prefix("# file ") {
                cur_file = rest.trim().to_string();
            } else if !line.is_empty() && !line.starts_with('#') {
                let mut parts = line.split_whitespace();
                let sha = parts.next().expect("sha").to_ascii_lowercase();
                let _dl = parts.next().expect("name");
                manifest_entries.insert(cur_file.clone(), (cur_url.clone(), sha));
            }
        }
        let mut seen = 0usize;
        for spec in BUILTIN_FONTS {
            for file in spec.files {
                let (url, sha) = manifest_entries
                    .get(file.file_name)
                    .unwrap_or_else(|| panic!("manifest missing {}", file.file_name));
                assert_eq!(url, &format!("{FONTS_MS_BASE_URL}/{}", file.file_name));
                assert_eq!(sha, file.sha256);
                seen += 1;
            }
        }
        assert_eq!(
            seen,
            manifest_entries.len(),
            "BUILTIN_FONTS 与 scripts/fonts-checksums.txt 条目数必须一致"
        );
    }
}

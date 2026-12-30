//! 跨项目共享的字幕样式预设。样式字段与 ASS 文件内的注释共用编解码。
use super::styled::{AssStyle, style_from_json, style_to_json};
use crate::{media, paths};
use serde_json::{Value, json};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

pub const MAX_USER_PRESETS: usize = 50;
pub const MAX_PRESET_NAME_CHARS: usize = 40;
/// 全局默认字幕样式引用（带命名空间前缀，避免自定义预设与内置预设 id 碰撞）。
pub const DEFAULT_STYLE_PRESET_ID: &str = "builtin:classic";
const BUILTIN_PREFIX: &str = "builtin:";
const USER_PREFIX: &str = "user:";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresetRef<'a> {
    Builtin(&'a str),
    User(&'a str),
}

pub fn builtin_preset_ref(id: &str) -> String {
    format!("{BUILTIN_PREFIX}{id}")
}

pub fn user_preset_ref(id: &str) -> String {
    format!("{USER_PREFIX}{id}")
}

pub fn parse_preset_ref(raw: &str) -> Option<PresetRef<'_>> {
    let trimmed = raw.trim();
    if let Some(id) = trimmed.strip_prefix(BUILTIN_PREFIX) {
        return (!id.is_empty()).then_some(PresetRef::Builtin(id));
    }
    if let Some(id) = trimmed.strip_prefix(USER_PREFIX) {
        return (!id.is_empty()).then_some(PresetRef::User(id));
    }
    None
}

#[derive(Debug, Clone, PartialEq)]
pub enum ResolvedStylePreset {
    Builtin {
        id: &'static str,
        style: AssStyle,
    },
    User {
        id: String,
        name: String,
        style: AssStyle,
    },
}

impl ResolvedStylePreset {
    pub fn ref_id(&self) -> String {
        match self {
            Self::Builtin { id, .. } => builtin_preset_ref(id),
            Self::User { id, .. } => user_preset_ref(id),
        }
    }

    pub fn style(&self) -> &AssStyle {
        match self {
            Self::Builtin { style, .. } | Self::User { style, .. } => style,
        }
    }
}

/// 统一解析全局默认字幕样式：未知/已删除/格式非法的引用一律安全回退 `builtin:classic`。
pub fn resolve_style_preset(raw: &str, user_store: &UserStylePresetStore) -> ResolvedStylePreset {
    match parse_preset_ref(raw) {
        Some(PresetRef::Builtin(id)) => {
            if let (Some(canonical), Some(style)) = (
                super::styled::canonical_preset_id(id),
                super::styled::preset_by_id(id),
            ) {
                return ResolvedStylePreset::Builtin {
                    id: canonical,
                    style,
                };
            }
        }
        Some(PresetRef::User(id)) => {
            if let Some(preset) = user_store.get(id) {
                return ResolvedStylePreset::User {
                    id: preset.id.clone(),
                    name: preset.name.clone(),
                    style: preset.style.clone(),
                };
            }
        }
        None => {}
    }
    ResolvedStylePreset::Builtin {
        id: "classic",
        style: super::styled::preset_by_id("classic").unwrap_or_default(),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct UserStylePreset {
    pub id: String,
    pub name: String,
    pub style: AssStyle,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct UserStylePresetStore {
    presets: Vec<UserStylePreset>,
}

fn clean_name(name: &str) -> Result<String, &'static str> {
    let name = name.trim();
    if name.is_empty() {
        return Err("empty-name");
    }
    Ok(name
        .chars()
        .take(MAX_PRESET_NAME_CHARS)
        .collect::<String>()
        .trim_end()
        .to_owned())
}

impl UserStylePresetStore {
    pub fn load_from(path: &Path) -> (Self, Option<String>) {
        let mut store = Self::default();
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == ErrorKind::NotFound => return (store, None),
            Err(e) => return (store, Some(e.to_string())),
        };
        let value: Value = match serde_json::from_slice(&bytes) {
            Ok(v) => v,
            Err(e) => {
                media::quarantine_corrupt(path, &bytes);
                return (store, Some(e.to_string()));
            }
        };
        let Some(items) = value["presets"].as_array() else {
            media::quarantine_corrupt(path, &bytes);
            return (store, Some("invalid-presets".into()));
        };
        for item in items {
            let Some(id) = item["id"]
                .as_str()
                .map(str::trim)
                .filter(|id| !id.is_empty())
            else {
                continue;
            };
            if store.get(id).is_some() {
                continue;
            }
            let Ok(name) = clean_name(item["name"].as_str().unwrap_or_default()) else {
                continue;
            };
            let Some(style) = style_from_json(&item["style"]) else {
                continue;
            };
            store.presets.push(UserStylePreset {
                id: id.to_owned(),
                name,
                style,
            });
            if store.presets.len() == MAX_USER_PRESETS {
                break;
            }
        }
        (store, None)
    }

    pub fn load() -> (Self, Option<String>) {
        if paths::data_root().is_ok() {
            Self::load_from(&paths::subtitle_presets_path())
        } else {
            (Self::default(), None)
        }
    }

    pub fn load_from_data_root(data_root: &Path) -> (Self, Option<String>) {
        Self::load_from(&data_root.join("subtitle_presets.json"))
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        let presets: Vec<_> = self
            .presets
            .iter()
            .map(|p| json!({"id":p.id,"name":p.name,"style":style_to_json(&p.style)}))
            .collect();
        let text = serde_json::to_string_pretty(&json!({"version":1,"presets":presets}))
            .map_err(|e| e.to_string())?;
        media::write_atomic(path, text).map_err(|e| e.to_string())
    }

    pub fn save(&self) -> Result<PathBuf, String> {
        let path = paths::subtitle_presets_path();
        self.save_to(&path)?;
        Ok(path)
    }

    pub fn presets(&self) -> &[UserStylePreset] {
        &self.presets
    }

    pub fn get(&self, id: &str) -> Option<&UserStylePreset> {
        self.presets.iter().find(|p| p.id == id)
    }

    pub fn matched_id(&self, style: &AssStyle) -> Option<&str> {
        let style = style.clone().clamped();
        self.presets
            .iter()
            .find(|p| p.style == style)
            .map(|p| p.id.as_str())
    }

    pub fn add(&mut self, name: &str, style: AssStyle) -> Result<&UserStylePreset, &'static str> {
        let name = clean_name(name)?;
        if self.presets.len() >= MAX_USER_PRESETS {
            return Err("limit-reached");
        }
        let mut n = 1;
        while self.get(&format!("user-{n}")).is_some() {
            n += 1;
        }
        self.presets.push(UserStylePreset {
            id: format!("user-{n}"),
            name,
            style: style.clamped(),
        });
        Ok(self.presets.last().unwrap())
    }

    pub fn rename(&mut self, id: &str, new_name: &str) -> Result<(), &'static str> {
        let name = clean_name(new_name)?;
        self.presets
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or("not-found")?
            .name = name;
        Ok(())
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let len = self.presets.len();
        self.presets.retain(|p| p.id != id);
        self.presets.len() != len
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Temp(PathBuf);
    impl Temp {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "oneasr-presets-{}-{tag}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn changes_and_limits() {
        let mut s = UserStylePresetStore::default();
        let style = AssStyle {
            font_size: 9999.,
            ..Default::default()
        };
        assert_eq!(s.add("  ", style.clone()), Err("empty-name"));
        assert_eq!(s.add(" 名 ", style.clone()).unwrap().name, "名");
        assert_eq!(s.get("user-1").unwrap().style, style.clone().clamped());
        s.add("同款", style.clone()).unwrap();
        assert_eq!(s.matched_id(&style), Some("user-1"));
        assert_eq!(s.rename("user-1", " "), Err("empty-name"));
        assert_eq!(s.rename("x", "名"), Err("not-found"));
        s.rename("user-1", &"字".repeat(45)).unwrap();
        assert_eq!(s.get("user-1").unwrap().name, "字".repeat(40));
        assert!(s.remove("user-1"));
        assert!(!s.remove("user-1"));
        assert_eq!(s.matched_id(&style), Some("user-2"));
        for _ in 1..MAX_USER_PRESETS {
            s.add("名", style.clone()).unwrap();
        }
        assert!(s.get("user-50").is_some());
        assert_eq!(s.add("满", style), Err("limit-reached"));
    }

    #[test]
    fn resolve_style_preset_handles_namespaces_and_fallback() {
        let mut s = UserStylePresetStore::default();
        let custom_style = AssStyle {
            underline: true,
            ..Default::default()
        };
        s.add("我的样式", custom_style.clone()).unwrap();

        let builtin = resolve_style_preset("builtin:cinema", &s);
        assert_eq!(builtin.ref_id(), "builtin:cinema");
        assert_eq!(
            builtin.style(),
            &super::super::styled::preset_by_id("cinema").unwrap()
        );

        let user = resolve_style_preset("user:user-1", &s);
        assert_eq!(user.ref_id(), "user:user-1");
        assert_eq!(user.style(), &custom_style.clamped());
        assert!(matches!(user, ResolvedStylePreset::User { name, .. } if name == "我的样式"));

        // 裸 id、未知内置、已删自定义全部安全回退 classic。
        for raw in ["cinema", "user-1", "builtin:nope", "user:user-99", ""] {
            let fallback = resolve_style_preset(raw, &s);
            assert_eq!(fallback.ref_id(), DEFAULT_STYLE_PRESET_ID, "raw={raw:?}");
        }
    }

    #[test]
    fn round_trip() {
        let dir = Temp::new("round");
        let path = dir.0.join("presets.json");
        let mut s = UserStylePresetStore::default();
        assert_eq!(UserStylePresetStore::load_from(&path), (s.clone(), None));
        let style = AssStyle {
            underline: true,
            shadow_color: [4, 5, 6, 77],
            karaoke_enabled: false,
            karaoke_color: [9, 8, 7, 255],
            animation: super::super::styled::AssAnimation::Pop,
            animation_ms: 320,
            margin_h: 88.,
            margin_v: 99.,
            ..super::super::styled::preset_by_id("doc").unwrap()
        };
        s.add("测试", style).unwrap();
        s.save_to(&path).unwrap();
        assert_eq!(UserStylePresetStore::load_from(&path), (s, None));
    }

    #[test]
    fn corrupt_backup() {
        let dir = Temp::new("bad");
        let path = dir.0.join("p.json");
        fs::write(&path, "{").unwrap();
        let (s, e) = UserStylePresetStore::load_from(&path);
        assert!(s.presets().is_empty() && e.is_some());
        assert_eq!(fs::read(dir.0.join("p.json.corrupt")).unwrap(), b"{");
    }

    #[test]
    fn dirty_entries() {
        let dir = Temp::new("dirty");
        let path = dir.0.join("p.json");
        let mut rows = vec![
            json!({"id":"a","name":" ","style":{}}),
            json!({"id":"b","name":"坏","style":false}),
            json!({"id":"a","name":" 好 ","style":{"font_size":9999}}),
            json!({"id":"a","name":"重复","style":{}}),
        ];
        rows.extend(
            (0..60)
                .map(|i| json!({"id":i.to_string(),"name":"长".repeat(55),"style":{"bold":true}})),
        );
        fs::write(&path, json!({"version":1,"presets":rows}).to_string()).unwrap();
        let (s, e) = UserStylePresetStore::load_from(&path);
        assert!(e.is_none());
        assert_eq!(s.presets().len(), 50);
        assert_eq!(s.presets()[0].name, "好");
        assert_eq!(
            s.presets()[0].style.font_size,
            super::super::styled::FONT_SIZE_MAX
        );
        assert_eq!(s.presets()[1].id, "0");
        assert_eq!(s.presets()[1].name.chars().count(), 40);
    }
}

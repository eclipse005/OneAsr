//! 场景预设选择器的界面偏好：收藏与分类，独立存档，不碰用户样式和字幕文件。
//!
//! 与 `presets::UserStylePresetStore`（`subtitle_presets.json`）分开：
//! 收藏只记 id，分类只记名称，任何损坏都按空偏好处理，不重写用户数据。

use crate::paths;
use serde_json::{Value, json};
use std::{collections::HashSet, fs, path::Path};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum PresetCategory {
    #[default]
    All,
    Landscape,
    Vertical,
    Mine,
}

impl PresetCategory {
    pub const ALL: [Self; 4] = [Self::All, Self::Landscape, Self::Vertical, Self::Mine];

    pub fn id(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Landscape => "landscape",
            Self::Vertical => "vertical",
            Self::Mine => "mine",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.id() == id)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PresetUiPrefs {
    /// 收藏的内置场景 id。
    favorites: HashSet<String>,
    category: PresetCategory,
}

impl PresetUiPrefs {
    pub fn load_from(path: &Path) -> Self {
        let Ok(bytes) = fs::read(path) else {
            return Self::default();
        };
        let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
            return Self::default();
        };
        let mut prefs = Self::default();
        if let Some(favorites) = value["favorites"].as_array() {
            for id in favorites.iter().filter_map(Value::as_str) {
                prefs.favorites.insert(id.trim().to_owned());
            }
        }
        if let Some(category) = value["category"].as_str().and_then(PresetCategory::from_id) {
            prefs.category = category;
        }
        prefs
    }

    pub fn load() -> Self {
        if paths::data_root().is_ok() {
            Self::load_from(&paths::subtitle_presets_ui_path())
        } else {
            Self::default()
        }
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        let mut favorites: Vec<&str> = self.favorites.iter().map(String::as_str).collect();
        favorites.sort_unstable();
        let text = serde_json::to_string_pretty(&json!({
            "version": 1,
            "favorites": favorites,
            "category": self.category.id(),
        }))
        .map_err(|err| err.to_string())?;
        crate::media::write_atomic(path, text).map_err(|err| err.to_string())
    }

    pub fn save(&self) -> Result<(), String> {
        if paths::data_root().is_err() {
            return Err("data root unavailable".into());
        }
        self.save_to(&paths::subtitle_presets_ui_path())
    }

    pub fn category(&self) -> PresetCategory {
        self.category
    }

    pub fn set_category(&mut self, category: PresetCategory) {
        self.category = category;
    }

    pub fn is_favorite(&self, id: &str) -> bool {
        self.favorites.contains(id)
    }

    pub fn toggle_favorite(&mut self, id: &str) -> bool {
        if !self.favorites.remove(id) {
            self.favorites.insert(id.to_owned());
            true
        } else {
            false
        }
    }

    /// 分类过滤：收藏与我的都包含自定义预设，避免空分类无入口。
    pub fn matches(
        &self,
        category: PresetCategory,
        id: &str,
        builtin: bool,
        vertical: bool,
    ) -> bool {
        match category {
            PresetCategory::All => true,
            PresetCategory::Landscape => builtin && !vertical,
            PresetCategory::Vertical => builtin && vertical,
            PresetCategory::Mine => !builtin || self.is_favorite(id),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::{io::ErrorKind, path::PathBuf};

    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            static SEQ: AtomicU32 = AtomicU32::new(1);
            let dir = std::env::temp_dir().join(format!(
                "oneasr-preset-ui-{}-{}",
                std::process::id(),
                SEQ.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn prefs_round_trip_and_filters_categories() {
        let dir = Temp::new();
        let path = dir.0.join("ui.json");
        let mut prefs = PresetUiPrefs::load_from(&path);
        assert_eq!(prefs.category(), PresetCategory::All);
        assert!(!prefs.is_favorite("cinema"));
        assert!(prefs.toggle_favorite("cinema"));
        assert!(!prefs.toggle_favorite("cinema"));
        assert!(prefs.toggle_favorite("cinema"));
        assert!(prefs.is_favorite("cinema"));
        prefs.set_category(PresetCategory::Vertical);

        prefs.save_to(&path).unwrap();
        let back = PresetUiPrefs::load_from(&path);
        assert_eq!(back, prefs);
        assert!(back.matches(PresetCategory::Vertical, "vertical", true, true));
        assert!(!back.matches(PresetCategory::Vertical, "cinema", true, false));
        assert!(back.matches(PresetCategory::Mine, "user-1", false, false));
        assert!(back.matches(PresetCategory::Mine, "cinema", true, false));
        assert!(!back.matches(PresetCategory::Mine, "streaming", true, false));
    }

    #[test]
    fn corrupt_prefs_fall_back_to_empty_without_crashing() {
        let dir = Temp::new();
        let path = dir.0.join("ui.json");
        fs::write(&path, "{bad json").unwrap();
        assert_eq!(PresetUiPrefs::load_from(&path), PresetUiPrefs::default());
        fs::write(
            &path,
            r#"{"favorites":[1,null,"cinema"],"category":"nope","modified":[true,"doc"]}"#,
        )
        .unwrap();
        let prefs = PresetUiPrefs::load_from(&path);
        assert!(prefs.is_favorite("cinema"));

        assert_eq!(prefs.category(), PresetCategory::All);
        let _ = fs::remove_file(&path);
        assert_eq!(fs::read(&path).unwrap_err().kind(), ErrorKind::NotFound);
    }
}

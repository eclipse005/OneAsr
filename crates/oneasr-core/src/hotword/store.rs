use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::count_words;
use crate::i18n::UiLang;
use crate::lang::to_lang_key;
use crate::model::ModelId;

pub const DEFAULT_HOTWORD_GROUP_ID: &str = "default";

pub const DEFAULT_TOP_K: usize = 20;

pub const DEFAULT_THRESHOLD: f64 = 0.85;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotwordGroup {
    pub id: String,

    #[serde(default)]
    pub name: String,

    #[serde(default)]
    pub words: String,

    #[serde(default)]
    pub language: String,
}

pub fn display_name(group: &HotwordGroup, lang: UiLang) -> String {
    if !group.name.trim().is_empty() {
        return group.name.clone();
    }
    crate::i18n::hotword_group_placeholder(lang, group.id == DEFAULT_HOTWORD_GROUP_ID).to_string()
}

pub fn count_group_words(words: &str) -> usize {
    count_words(words)
}

#[derive(Debug, Clone, PartialEq)]
pub struct HotwordRun {
    pub group_id: String,

    pub group_name: String,

    pub text: String,

    pub top_k: usize,

    pub threshold: f64,
}

impl HotwordRun {
    pub fn is_usable(&self) -> bool {
        !self.text.trim().is_empty()
    }

    pub fn word_count(&self) -> usize {
        count_words(&self.text)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HotwordStore {
    #[serde(default)]
    pub groups: Vec<HotwordGroup>,

    #[serde(default)]
    pub default_group: Option<String>,

    #[serde(default)]
    pub default_group_enabled: bool,

    #[serde(default = "default_top_k")]
    pub top_k: usize,

    #[serde(default = "default_threshold")]
    pub threshold: f64,
}

fn default_top_k() -> usize {
    DEFAULT_TOP_K
}

fn default_threshold() -> f64 {
    DEFAULT_THRESHOLD
}

impl Default for HotwordStore {
    fn default() -> Self {
        Self {
            // 空组是合法的初始状态：用户可以删干净，全新安装也直接从
            // 「还没有任何词组」开始，页面空态给新建入口，不预置一组。
            groups: Vec::new(),
            default_group: None,

            default_group_enabled: false,
            top_k: default_top_k(),
            threshold: default_threshold(),
        }
    }
}

impl Default for HotwordGroup {
    fn default() -> Self {
        Self {
            id: DEFAULT_HOTWORD_GROUP_ID.to_string(),
            name: String::new(),
            words: String::new(),
            language: String::new(),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum GroupLookup<'a> {
    Found(&'a HotwordGroup),

    Ambiguous(Vec<&'a str>),

    NotFound,
}

impl HotwordStore {
    pub fn config_path() -> Option<PathBuf> {
        crate::paths::data_root()
            .is_ok()
            .then(crate::paths::hotwords_path)
    }

    pub fn load() -> (Self, HotwordLoadReport) {
        let mut report = HotwordLoadReport {
            config_path: Self::config_path(),
            ..HotwordLoadReport::default()
        };

        if let Some(store) = Self::take_legacy(&mut report) {
            let mut store = store;
            store.normalize(&mut report.repairs);

            if let Err(e) = store.save() {
                report.save_error = Some(e);
            } else {
                strip_legacy_fields(&crate::paths::settings_path(), &mut report);
            }
            return (store, report);
        }
        let Some(path) = report.config_path.clone() else {
            let mut store = Self::default();
            store.normalize(&mut report.repairs);
            return (store, report);
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<HotwordStore>(&text) {
                Ok(mut store) => {
                    store.normalize(&mut report.repairs);
                    (store, report)
                }
                Err(e) => {
                    report.parse_error = Some(e.to_string());
                    // 回退空词库之前先留样本：下一次 save 会覆盖原档。
                    crate::media::quarantine_corrupt(&path, text.as_bytes());
                    let mut store = Self::default();
                    store.normalize(&mut report.repairs);
                    (store, report)
                }
            },

            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let mut store = Self::default();
                store.normalize(&mut report.repairs);
                (store, report)
            }
            Err(e) => {
                report.read_error = Some(e.to_string());
                let mut store = Self::default();
                store.normalize(&mut report.repairs);
                (store, report)
            }
        }
    }

    fn take_legacy(report: &mut HotwordLoadReport) -> Option<Self> {
        let target = Self::config_path()?;
        if target.exists() {
            return None;
        }
        let text = std::fs::read_to_string(crate::paths::settings_path()).ok()?;
        let store = Self::from_legacy_settings_json(&text)?;
        report.migrated_from_settings = true;
        Some(store)
    }

    pub fn from_legacy_settings_json(text: &str) -> Option<Self> {
        let value: serde_json::Value = serde_json::from_str(text).ok()?;
        let legacy_groups = value.get("hotword_groups")?.as_array()?;
        if legacy_groups.is_empty() {
            return None;
        }
        Some(Self {
            groups: serde_json::from_value(serde_json::Value::Array(legacy_groups.clone()))
                .unwrap_or_default(),
            default_group: value
                .get("hotword_default_group")
                .and_then(|v| v.as_str())
                .map(str::to_string),

            default_group_enabled: value
                .get("hotword_default_group")
                .and_then(|v| v.as_str())
                .is_some(),
            top_k: value
                .get("hotword_top_k")
                .and_then(serde_json::Value::as_u64)
                .map_or(DEFAULT_TOP_K, |n| n as usize),
            threshold: value
                .get("hotword_threshold")
                .and_then(serde_json::Value::as_f64)
                .unwrap_or(DEFAULT_THRESHOLD),
        })
    }

    pub fn save(&mut self) -> Result<PathBuf, String> {
        self.normalize_notes();
        let path = Self::config_path().ok_or_else(|| {
            let reason = crate::paths::data_root()
                .as_ref()
                .err()
                .map(|e| e.message())
                .unwrap_or("data directory unavailable");
            crate::i18n::settings_no_writable_dir(reason)
        })?;
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        crate::media::write_atomic(&path, text).map_err(|e| e.to_string())?;
        Ok(path)
    }

    fn normalize(&mut self, notes: &mut Vec<String>) {
        // 空组不复活：用户把最后一个词组删了就是删干净了，保存再加载
        // 也保持空（加载侧同理）。曾经这里会自动塞回一个默认组，导致
        // 最后一个组永远删不掉。
        dedupe_ids(&mut self.groups, notes);

        for group in &mut self.groups {
            let normalized = match group.language.trim().to_ascii_lowercase().as_str() {
                "" | "any" => String::new(),
                "zh" | "chinese" => "zh".into(),

                "en" | "english" => {
                    notes.push(format!(
                        "hotword group {} was English-only -> any",
                        group.id
                    ));
                    String::new()
                }
                other => {
                    notes.push(format!(
                        "hotword group {} had language {other:?} -> any",
                        group.id
                    ));
                    String::new()
                }
            };
            group.language = normalized;
        }
        let exists = self
            .groups
            .iter()
            .any(|g| Some(g.id.as_str()) == self.default_group.as_deref());
        if self.default_group.is_some() && !exists {
            self.default_group = None;
            notes.push("hotword default group no longer exists -> none".into());
        }

        if self.default_group_enabled && self.default_group.is_none() {
            self.default_group_enabled = false;
            notes.push("hotword default group gone -> new tasks won't use hotwords".into());
        }
        self.top_k = self.top_k.clamp(1, 100);
        if !self.threshold.is_finite() {
            self.threshold = DEFAULT_THRESHOLD;
            notes.push("hotword threshold was not a number -> 0.85".into());
        }
        self.threshold = self.threshold.clamp(0.0, 1.0);
    }

    fn normalize_notes(&mut self) {
        let mut notes = Vec::new();
        self.normalize(&mut notes);
    }

    pub fn group(&self, id: &str) -> Option<&HotwordGroup> {
        self.groups.iter().find(|g| g.id == id)
    }

    pub fn group_by_id_or_name(&self, query: &str) -> GroupLookup<'_> {
        let q = query.trim();
        if q.is_empty() {
            return GroupLookup::NotFound;
        }
        if let Some(g) = self.group(q) {
            return GroupLookup::Found(g);
        }
        let named = |exact: bool| -> Vec<&HotwordGroup> {
            self.groups
                .iter()
                .filter(|g| {
                    let name = g.name.trim();
                    !name.is_empty()
                        && if exact {
                            name == q
                        } else {
                            name.eq_ignore_ascii_case(q)
                        }
                })
                .collect()
        };
        let by_name = named(true);
        if !by_name.is_empty() {
            return match by_name.as_slice() {
                [g] => GroupLookup::Found(g),
                many => GroupLookup::Ambiguous(many.iter().map(|g| g.id.as_str()).collect()),
            };
        }
        let loose: Vec<&HotwordGroup> = self
            .groups
            .iter()
            .filter(|g| {
                g.id.eq_ignore_ascii_case(q)
                    || (!g.name.trim().is_empty() && g.name.trim().eq_ignore_ascii_case(q))
            })
            .collect();
        match loose.as_slice() {
            [] => GroupLookup::NotFound,
            [g] => GroupLookup::Found(g),
            many => GroupLookup::Ambiguous(many.iter().map(|g| g.id.as_str()).collect()),
        }
    }

    pub fn label(&self, id: &str, lang: UiLang) -> Option<String> {
        self.group(id).map(|g| display_name(g, lang))
    }

    pub fn menu_options(&self, lang: UiLang) -> Vec<(String, String)> {
        self.groups
            .iter()
            .map(|g| (g.id.clone(), display_name(g, lang)))
            .collect()
    }

    pub fn menu_options_for_model(
        &self,
        asr: ModelId,
        source_lang: &str,
        ui_lang: UiLang,
    ) -> Vec<(String, String)> {
        if !asr.supports_hotwords(source_lang) {
            return Vec::new();
        }
        let key = to_lang_key(source_lang);
        self.groups
            .iter()
            .filter(|g| g.language.is_empty() || g.language == key)
            .map(|g| (g.id.clone(), display_name(g, ui_lang)))
            .collect()
    }

    pub fn group_matches_language(&self, group_id: &str, source_lang: &str) -> bool {
        let Some(group) = self.group(group_id) else {
            return false;
        };
        group.language.is_empty() || group.language == to_lang_key(source_lang)
    }

    pub fn set_group_language(&mut self, id: &str, language: &str) {
        let normalized = match language.trim().to_ascii_lowercase().as_str() {
            "zh" | "chinese" => "zh",
            _ => "",
        };
        if let Some(group) = self.groups.iter_mut().find(|g| g.id == id) {
            group.language = normalized.into();
        }
    }

    pub fn word_count(&self, id: &str) -> usize {
        self.group(id).map_or(0, |g| count_words(&g.words))
    }

    pub fn default_group_id(&self) -> Option<String> {
        self.default_group.clone()
    }

    pub fn new_task_group_for_model(&self, asr: ModelId, source_lang: &str) -> Option<String> {
        if !asr.supports_hotwords(source_lang) {
            return None;
        }
        self.default_group_enabled
            .then(|| self.default_group.clone())
            .flatten()
            .filter(|id| self.group_matches_language(id, source_lang))
    }

    pub fn resolve_run_for_model(
        &self,
        asr: ModelId,
        group_id: Option<&str>,
        source_lang: &str,
        lang: UiLang,
    ) -> Option<HotwordRun> {
        if !asr.supports_hotwords(source_lang) {
            return None;
        }
        let group = self.group(group_id?)?;
        if !group.language.is_empty() && group.language != to_lang_key(source_lang) {
            return None;
        }
        Some(HotwordRun {
            group_id: group.id.clone(),
            group_name: display_name(group, lang),
            text: group.words.clone(),
            top_k: self.top_k,
            threshold: self.threshold,
        })
    }

    pub fn add_group(&mut self, name: &str) -> String {
        let id = self.next_free_id();
        self.groups.push(HotwordGroup {
            id: id.clone(),
            name: name.trim().to_string(),
            words: String::new(),
            language: String::new(),
        });
        id
    }

    pub fn remove_group(&mut self, id: &str) {
        self.groups.retain(|g| g.id != id);
        self.normalize_notes();
    }

    pub fn rename_group(&mut self, id: &str, name: &str) {
        if let Some(group) = self.groups.iter_mut().find(|g| g.id == id) {
            group.name = name.to_string();
        }
    }

    pub fn set_group_words(&mut self, id: &str, words: &str) {
        if let Some(group) = self.groups.iter_mut().find(|g| g.id == id) {
            group.words = words.to_string();
        }
    }

    pub fn set_default_group(&mut self, id: Option<&str>) {
        match id {
            Some(id) if self.groups.iter().any(|g| g.id == id) => {
                self.default_group = Some(id.to_string());
            }
            Some(_) => {}
            None => {
                self.default_group = None;
                self.default_group_enabled = false;
            }
        }
    }

    pub fn set_default_group_enabled(&mut self, enabled: bool, fallback: Option<&str>) {
        self.default_group_enabled = enabled;
        if enabled && self.default_group.is_none() {
            self.default_group = fallback
                .filter(|id| self.groups.iter().any(|g| g.id == *id))
                .map(str::to_string);
        }
        let mut notes = Vec::new();
        self.normalize(&mut notes);
    }

    fn next_free_id(&self) -> String {
        let mut next = self
            .groups
            .iter()
            .filter_map(|g| g.id.strip_prefix('g'))
            .filter_map(|rest| rest.parse::<u64>().ok())
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        loop {
            let candidate = format!("g{next}");
            if !self.groups.iter().any(|g| g.id == candidate) {
                return candidate;
            }
            next = next.saturating_add(1);
        }
    }
}

fn dedupe_ids(groups: &mut [HotwordGroup], notes: &mut Vec<String>) {
    let mut seen: Vec<String> = Vec::new();
    let mut repaired = 0usize;
    for group in groups.iter_mut() {
        if !seen.contains(&group.id) {
            seen.push(group.id.clone());
            continue;
        }
        let mut next = 1u64;
        let id = loop {
            let candidate = format!("g{next}");
            if !seen.contains(&candidate) {
                break candidate;
            }
            next += 1;
        };
        repaired += 1;
        group.id = id.clone();
        seen.push(id);
    }
    if repaired > 0 {
        notes.push(format!(
            "duplicate hotword group ids -> renumbered {repaired}"
        ));
    }
}

fn strip_legacy_fields(settings_path: &Path, report: &mut HotwordLoadReport) {
    let Ok(text) = std::fs::read_to_string(settings_path) else {
        return;
    };
    let Ok(mut value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return;
    };
    let Some(obj) = value.as_object_mut() else {
        return;
    };
    let mut removed = false;
    for key in [
        "hotword_groups",
        "hotword_default_group",
        "hotword_top_k",
        "hotword_threshold",
    ] {
        removed |= obj.remove(key).is_some();
    }
    if !removed {
        return;
    }
    match serde_json::to_string_pretty(&value) {
        Ok(pretty) => {
            if crate::media::write_atomic(settings_path, pretty).is_err() {
                report.migrated_from_settings = false;
            }
        }
        Err(_) => report.migrated_from_settings = false,
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HotwordLoadReport {
    pub config_path: Option<PathBuf>,

    pub repairs: Vec<String>,
    pub parse_error: Option<String>,
    pub read_error: Option<String>,

    pub save_error: Option<String>,

    pub migrated_from_settings: bool,
}

impl HotwordLoadReport {
    pub fn is_notable(&self) -> bool {
        self.migrated_from_settings
            || self.parse_error.is_some()
            || self.read_error.is_some()
            || self.save_error.is_some()
            || !self.repairs.is_empty()
    }

    pub fn summary(&self) -> String {
        let path = self
            .config_path
            .as_ref()
            .map_or_else(|| "<none>".to_string(), |p| p.display().to_string());
        let mut parts = vec![format!("hotword.json: {path}")];
        if self.migrated_from_settings {
            parts.push("migrated from settings.json".to_string());
        }
        if let Some(e) = &self.parse_error {
            parts.push(format!("parse error: {e}"));
        }
        if let Some(e) = &self.read_error {
            parts.push(format!("read error: {e}"));
        }
        if let Some(e) = &self.save_error {
            parts.push(format!("save error: {e}"));
        }
        if !self.repairs.is_empty() {
            parts.push(format!("repairs: {}", self.repairs.join("; ")));
        }
        parts.join(" | ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(id: &str, name: &str, words: &str) -> HotwordGroup {
        HotwordGroup {
            id: id.into(),
            name: name.into(),
            words: words.into(),
            language: String::new(),
        }
    }

    #[test]
    fn legacy_hotwords_in_settings_json_migrate_whole() {
        let legacy = r#"{
            "language": "zh",
            "hotword_groups": [
                {"id": "default", "name": "产品", "words": "OneAsr\n模型"},
                {"id": "g1", "name": "", "words": "窦神归来"}
            ],
            "hotword_default_group": "g1",
            "hotword_top_k": 12,
            "hotword_threshold": 0.7
        }"#;
        let mut store =
            HotwordStore::from_legacy_settings_json(legacy).expect("应当识别出待迁移的词表");
        store.normalize_notes();
        assert_eq!(store.groups.len(), 2);
        assert_eq!(store.groups[0].name, "产品");
        assert_eq!(store.groups[0].words, "OneAsr\n模型");
        assert_eq!(store.word_count("default"), 2);
        assert_eq!(store.default_group.as_deref(), Some("g1"));
        assert!(
            store.default_group_enabled,
            "老配置里有默认组 = 新任务会用它，迁移时开关要一并打开"
        );
        assert_eq!(store.top_k, 12);
        assert_eq!(store.threshold, 0.7);
    }

    #[test]
    fn settings_without_hotwords_is_not_migrated() {
        assert!(HotwordStore::from_legacy_settings_json(r#"{"language":"zh"}"#).is_none());
        assert!(HotwordStore::from_legacy_settings_json(r#"{"hotword_groups":[]}"#).is_none());
        assert!(HotwordStore::from_legacy_settings_json("not json").is_none());
    }

    #[test]
    fn legacy_migration_falls_back_to_default_knobs() {
        let store = HotwordStore::from_legacy_settings_json(
            r#"{"hotword_groups":[{"id":"default","name":"甲","words":"甲词"}]}"#,
        )
        .expect("只有组也该迁移");
        assert_eq!(store.top_k, DEFAULT_TOP_K);
        assert_eq!(store.threshold, DEFAULT_THRESHOLD);
        assert_eq!(store.default_group, None);
    }

    #[test]
    fn every_load_event_is_notable() {
        assert!(
            !HotwordLoadReport::default().is_notable(),
            "干净读入不该往日志里灌东西"
        );

        type Mark = fn(&mut HotwordLoadReport);
        let cases: [(&str, Mark); 5] = [
            ("从老 settings.json 迁移", |r| {
                r.migrated_from_settings = true
            }),
            ("解析失败", |r| r.parse_error = Some("bad json".into())),
            ("读失败", |r| {
                r.read_error = Some("permission denied".into())
            }),
            ("迁移落盘失败", |r| {
                r.save_error = Some("disk full".into())
            }),
            ("自愈过一次", |r| {
                r.repairs.push("renumbered g1".into())
            }),
        ];
        for (what, mark) in cases {
            let mut report = HotwordLoadReport::default();
            mark(&mut report);
            assert!(report.is_notable(), "{what} 必须进日志：{report:?}");
        }
    }

    #[test]
    fn summary_carries_the_path_and_every_event() {
        let report = HotwordLoadReport {
            config_path: Some(PathBuf::from("C:/data/hotword.json")),
            migrated_from_settings: true,
            parse_error: Some("bad json".into()),
            read_error: Some("permission denied".into()),
            save_error: Some("disk full".into()),
            repairs: vec!["renumbered g1".into()],
        };
        let line = report.summary();
        for needle in [
            "hotword.json",
            "migrated from settings.json",
            "parse error",
            "read error",
            "save error",
            "renumbered g1",
        ] {
            assert!(line.contains(needle), "摘要漏了 {needle:?}：{line}");
        }
    }

    #[test]
    fn added_groups_get_distinct_ids() {
        let mut s = HotwordStore::default();
        let a = s.add_group("甲");
        let b = s.add_group("乙");
        assert_ne!(a, b);
        assert_ne!(a, DEFAULT_HOTWORD_GROUP_ID);
        assert_ne!(b, DEFAULT_HOTWORD_GROUP_ID);
        assert_eq!(s.groups.len(), 2, "空存储起步，加两个组就是两个");
        assert_eq!(s.groups[0].name, "甲");
        assert!(s.groups[0].words.is_empty(), "新组不带词");
    }

    #[test]
    fn a_new_id_never_collides_with_ids_already_persisted() {
        let mut reloaded = HotwordStore {
            groups: vec![
                group(DEFAULT_HOTWORD_GROUP_ID, "", ""),
                group("g1", "上次建的", "甲"),
            ],
            ..HotwordStore::default()
        };
        let fresh = reloaded.add_group("这次建的");
        assert_eq!(
            fresh, "g2",
            "重启后新建的组撞上了已落盘的 id：{:?}",
            reloaded.groups
        );
        assert_eq!(reloaded.groups.len(), 3);
        assert_eq!(reloaded.groups[1].name, "上次建的", "旧组没被动过");
        assert_eq!(reloaded.groups[2].name, "这次建的");
    }

    #[test]
    fn next_id_is_derived_from_the_existing_max_suffix() {
        let mut s = HotwordStore {
            groups: vec![
                group(DEFAULT_HOTWORD_GROUP_ID, "", ""),
                group("g4", "", ""),
                group("g9", "", ""),
                group("custom", "", ""),
            ],
            ..HotwordStore::default()
        };
        assert_eq!(s.add_group(""), "g10");
        assert_eq!(s.add_group(""), "g11");
    }

    #[test]
    fn removing_the_last_group_leaves_the_store_empty() {
        // 最后一个词组删掉就删干净：不留默认组，悬空的默认组指针清掉、
        // 默认开关关掉。normalize_notes（save/remove 走的清理路）再跑一遍
        // 也不许把组复活回来——曾经这里会自动塞回一个默认组。
        let mut s = HotwordStore::default();
        let id = s.add_group("术语");
        s.set_default_group(Some(&id));
        s.set_default_group_enabled(true, Some(&id));
        s.remove_group(&id);
        assert!(s.groups.is_empty(), "删掉最后一个组应为空，一个都不要剩");
        assert_eq!(s.default_group, None);
        assert!(!s.default_group_enabled);
        s.normalize_notes();
        assert!(s.groups.is_empty(), "清理不得把删掉的默认组复活");
    }

    #[test]
    fn removing_the_default_group_clears_the_default() {
        let mut s = HotwordStore::default();
        let id = s.add_group("甲");
        s.set_default_group(Some(&id));
        s.remove_group(&id);
        assert_eq!(s.default_group, None);
        assert!(!s.groups.iter().any(|g| g.id == id));
    }

    #[test]
    fn normalize_keeps_a_default_group_that_still_exists() {
        let mut s = HotwordStore::default();
        let id = s.add_group("甲");
        s.set_default_group(Some(&id));
        s.top_k = 5;
        s.normalize_notes();
        assert_eq!(
            s.default_group.as_deref(),
            Some(id.as_str()),
            "清理悬空默认的判据必须是「这个 id 还在不在」，不是无条件清空"
        );
        assert_eq!(s.top_k, 5, "顺带夹一下参数不该动别的");
    }

    #[test]
    fn normalize_clamps_tuning_knobs() {
        let mut s = HotwordStore {
            top_k: 0,
            threshold: f64::NAN,
            ..HotwordStore::default()
        };
        s.normalize_notes();
        assert_eq!(s.top_k, 1);
        assert_eq!(s.threshold, DEFAULT_THRESHOLD);

        let mut s = HotwordStore {
            top_k: 9999,
            threshold: 4.2,
            ..HotwordStore::default()
        };
        s.normalize_notes();
        assert_eq!(s.top_k, 100);
        assert_eq!(s.threshold, 1.0);
    }

    #[test]
    fn normalize_renumbers_duplicate_ids_and_keeps_the_first() {
        let mut s = HotwordStore {
            groups: vec![
                group(DEFAULT_HOTWORD_GROUP_ID, "", ""),
                group("g1", "甲", "甲词"),
                group("g1", "乙", "乙词"),
            ],
            ..HotwordStore::default()
        };
        s.normalize_notes();
        let ids: Vec<&str> = s.groups.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(ids, ["default", "g1", "g2"], "后出现的那个被换号");
        assert_eq!(s.groups[1].name, "甲", "第一个保留原号");
        assert_eq!(s.groups[2].name, "乙");

        assert_eq!(s.group("g1").map(|g| g.words.as_str()), Some("甲词"));
        assert_eq!(s.group("g2").map(|g| g.words.as_str()), Some("乙词"));
    }

    #[test]
    fn resolve_run_carries_the_words_and_the_knobs() {
        let mut s = HotwordStore::default();
        let id = s.add_group("甲");
        s.set_group_words(&id, "窦神归来\n柳宗元");
        s.top_k = 7;
        s.threshold = 0.42;
        let run = s
            .resolve_run_for_model(ModelId::Qwen3Asr06B, Some(&id), "zh", UiLang::Zh)
            .expect("选中的组必须解析出参数");
        assert_eq!(run.group_id, id);
        assert_eq!(run.group_name, "甲");
        assert_eq!(run.text, "窦神归来\n柳宗元");
        assert_eq!(run.top_k, 7);
        assert_eq!(run.threshold, 0.42);
        assert_eq!(run.word_count(), 2);
        assert!(run.is_usable());
    }

    #[test]
    fn a_deleted_group_resolves_to_nothing() {
        let mut s = HotwordStore::default();
        let id = s.add_group("甲");
        s.set_group_words(&id, "甲词");
        s.remove_group(&id);
        assert_eq!(
            s.resolve_run_for_model(ModelId::Qwen3Asr06B, Some(&id), "zh", UiLang::Zh),
            None
        );
    }

    #[test]
    fn an_empty_group_resolves_to_an_unusable_run_not_to_none() {
        let mut s = HotwordStore::default();
        let id = s.add_group("空组");
        let run = s
            .resolve_run_for_model(ModelId::Qwen3Asr06B, Some(&id), "zh", UiLang::Zh)
            .expect("选中的组要解析出来");
        assert!(!run.is_usable(), "空组不能被当成「可用」");
        assert_eq!(run.group_name, "空组");
        assert_eq!(run.word_count(), 0);
        assert_eq!(
            s.resolve_run_for_model(ModelId::Qwen3Asr06B, None, "zh", UiLang::Zh),
            None,
            "没选组才是 None"
        );
    }

    #[test]
    fn lookup_finds_a_group_by_exact_id() {
        let s = HotwordStore {
            groups: vec![
                group(DEFAULT_HOTWORD_GROUP_ID, "", ""),
                group("terms", "术语表", "甲词"),
            ],
            ..HotwordStore::default()
        };
        assert_eq!(
            s.group_by_id_or_name("terms"),
            GroupLookup::Found(&s.groups[1])
        );
        assert_eq!(
            s.group_by_id_or_name("  terms  "),
            GroupLookup::Found(&s.groups[1]),
            "查询两侧空白该被 trim"
        );
    }

    #[test]
    fn lookup_falls_back_to_case_insensitive_name() {
        let s = HotwordStore {
            groups: vec![
                group(DEFAULT_HOTWORD_GROUP_ID, "", ""),
                group("g1", "Glossary", "alpha"),
            ],
            ..HotwordStore::default()
        };
        for query in ["Glossary", "glossary", "GLOSSARY"] {
            assert_eq!(
                s.group_by_id_or_name(query),
                GroupLookup::Found(&s.groups[1]),
                "query={query}"
            );
        }
    }

    #[test]
    fn lookup_refuses_to_pick_between_duplicate_names() {
        let s = HotwordStore {
            groups: vec![
                group(DEFAULT_HOTWORD_GROUP_ID, "", ""),
                group("g1", "甲", "a"),
                group("g2", "甲", "b"),
            ],
            ..HotwordStore::default()
        };
        assert_eq!(
            s.group_by_id_or_name("甲"),
            GroupLookup::Ambiguous(vec!["g1", "g2"])
        );
    }

    #[test]
    fn lookup_prefers_the_id_over_a_matching_name() {
        let s = HotwordStore {
            groups: vec![
                group(DEFAULT_HOTWORD_GROUP_ID, "", ""),
                group("terms", "乙", "a"),
                group("g1", "terms", "b"),
            ],
            ..HotwordStore::default()
        };
        assert_eq!(
            s.group_by_id_or_name("terms"),
            GroupLookup::Found(&s.groups[1]),
            "id 是稳定标识，同名时它赢"
        );
    }

    #[test]
    fn lookup_returns_not_found_for_empty_queries_and_placeholders() {
        let s = HotwordStore::default();
        assert_eq!(s.group_by_id_or_name(""), GroupLookup::NotFound);
        assert_eq!(s.group_by_id_or_name("   "), GroupLookup::NotFound);
        assert_eq!(s.group_by_id_or_name("nope"), GroupLookup::NotFound);
        assert_eq!(
            s.group_by_id_or_name("默认"),
            GroupLookup::NotFound,
            "占位名是显示层的，不进查找面"
        );
    }

    #[test]
    fn the_switch_only_decides_what_new_tasks_bind() {
        let mut s = HotwordStore::default();
        let id = s.add_group("甲");
        s.set_group_words(&id, "甲词");

        assert!(!s.default_group_enabled);
        assert_eq!(s.new_task_group_for_model(ModelId::Qwen3Asr06B, "zh"), None);

        s.set_default_group_enabled(true, Some(&id));
        assert_eq!(s.default_group.as_deref(), Some(id.as_str()));
        assert_eq!(
            s.new_task_group_for_model(ModelId::Qwen3Asr06B, "zh")
                .as_deref(),
            Some(id.as_str())
        );

        s.set_default_group_enabled(false, None);
        assert_eq!(s.new_task_group_for_model(ModelId::Qwen3Asr06B, "zh"), None);
        assert_eq!(
            s.default_group.as_deref(),
            Some(id.as_str()),
            "关开关不等于丢掉默认组"
        );

        s.set_default_group_enabled(true, None);
        assert_eq!(
            s.new_task_group_for_model(ModelId::Qwen3Asr06B, "zh")
                .as_deref(),
            Some(id.as_str())
        );
    }

    #[test]
    fn the_switch_cannot_stay_on_without_a_default_group() {
        let mut s = HotwordStore::default();
        let id = s.add_group("甲");
        s.set_default_group_enabled(true, Some(&id));

        s.remove_group(&id);
        assert!(!s.default_group_enabled, "默认组被删，开关必须跟着关");
        assert_eq!(s.new_task_group_for_model(ModelId::Qwen3Asr06B, "zh"), None);

        let other = s.add_group("乙");
        s.set_default_group_enabled(true, Some(&other));
        s.set_default_group(None);
        assert!(!s.default_group_enabled);
        assert_eq!(s.new_task_group_for_model(ModelId::Qwen3Asr06B, "zh"), None);
    }

    #[test]
    fn enabling_with_a_stale_fallback_does_not_mark_it() {
        let mut s = HotwordStore::default();
        s.set_default_group_enabled(true, Some("nope"));
        assert_eq!(s.default_group, None);
        assert!(!s.default_group_enabled);
        assert_eq!(s.new_task_group_for_model(ModelId::Qwen3Asr06B, "zh"), None);
    }

    #[test]
    fn group_language_and_the_chinese_only_gate() {
        let mut s = HotwordStore::default();

        let zh = s.add_group("中文组");
        s.set_group_words(&zh, "北京");
        s.set_group_language(&zh, "zh");
        assert!(
            s.resolve_run_for_model(ModelId::Qwen3Asr06B, Some(&zh), "zh", UiLang::Zh)
                .is_some()
        );
        assert!(
            s.resolve_run_for_model(ModelId::Qwen3Asr06B, Some(&zh), "en", UiLang::Zh)
                .is_none(),
            "英文任务不跑热词"
        );

        let any = s.add_group("不限组");
        s.set_group_words(&any, "上海");
        assert!(
            s.resolve_run_for_model(ModelId::Qwen3Asr06B, Some(&any), "zh", UiLang::Zh)
                .is_some()
        );
        assert_eq!(
            s.new_task_group_for_model(ModelId::Qwen3Asr06B, "zh")
                .as_deref(),
            None,
            "没标默认组时不自动绑"
        );

        s.set_default_group(Some(&any));
        s.set_default_group_enabled(true, Some(&any));
        assert_eq!(
            s.new_task_group_for_model(ModelId::Qwen3Asr06B, "zh")
                .as_deref(),
            Some(any.as_str())
        );
        assert_eq!(
            s.new_task_group_for_model(ModelId::Qwen3Asr06B, "en"),
            None,
            "英文新任务不该绑热词"
        );
    }

    #[test]
    fn a_model_without_hotword_capability_gets_nothing() {
        let mut s = HotwordStore::default();
        let id = s.add_group("甲");
        s.set_group_words(&id, "北京");
        s.set_default_group(Some(&id));
        s.set_default_group_enabled(true, Some(&id));

        for asr in [ModelId::QwenAlignUltra, ModelId::OmniAsrCtc300M] {
            assert!(!asr.supports_hotwords("zh"), "{asr:?}");
            assert_eq!(
                s.resolve_run_for_model(asr, Some(&id), "zh", UiLang::Zh),
                None,
                "{asr:?}"
            );
            assert_eq!(s.new_task_group_for_model(asr, "zh"), None, "{asr:?}");
            assert!(
                s.menu_options_for_model(asr, "zh", UiLang::Zh).is_empty(),
                "{asr:?} 的热词菜单必须是空的"
            );
        }

        let qwen = ModelId::Qwen3Asr06B;
        assert_eq!(
            s.resolve_run_for_model(qwen, Some(&id), "zh", UiLang::Zh)
                .map(|run| run.group_id),
            Some(id)
        );
        assert_eq!(
            s.menu_options_for_model(qwen, "zh", UiLang::Zh).len(),
            s.menu_options(UiLang::Zh).len()
        );
        assert!(
            s.menu_options_for_model(qwen, "ja", UiLang::Zh).is_empty(),
            "日语档没有热词菜单"
        );
    }

    #[test]
    fn group_language_normalizes_to_zh_or_any() {
        let mut s = HotwordStore::default();
        let id = s.add_group("甲");
        s.set_group_language(&id, "EN");
        assert_eq!(s.group(&id).unwrap().language, "", "英文档已取消");
        s.set_group_language(&id, "fr");
        assert_eq!(s.group(&id).unwrap().language, "");
        s.set_group_language(&id, "ZH");
        assert_eq!(s.group(&id).unwrap().language, "zh");
    }

    #[test]
    fn legacy_group_without_language_parses_as_any() {
        let parsed: HotwordGroup = serde_json::from_str(r#"{"id":"g1","name":"","words":"甲词"}"#)
            .expect("老格式必须能读");
        assert!(parsed.language.is_empty());
    }

    #[test]
    fn renaming_keeps_the_id_and_only_changes_the_name() {
        let mut s = HotwordStore::default();
        let id = s.add_group("旧名");
        s.rename_group(&id, "新名");
        assert_eq!(s.group(&id).map(|g| g.name.as_str()), Some("新名"));
        assert_eq!(s.group(&id).map(|g| g.id.as_str()), Some(id.as_str()));

        s.rename_group(&id, "带空格 ");
        assert_eq!(s.group(&id).map(|g| g.name.as_str()), Some("带空格 "));
    }

    #[test]
    fn word_count_matches_the_parser() {
        let mut s = HotwordStore::default();
        let id = s.add_group("");
        for text in [
            "",
            "   \n\t\n",
            "甲\r\n\r\n 乙 \n",
            "a\nb\nc\n",
            "甲,乙，丙",
            ",甲,,乙,",
        ] {
            s.set_group_words(&id, text);
            assert_eq!(
                s.word_count(&id),
                super::super::parse_word_list(text).len(),
                "{text:?}"
            );
        }

        assert_eq!(
            super::super::parse_word_list("甲，乙、丙"),
            ["甲", "乙、丙"]
        );
    }

    #[test]
    fn menu_options_keep_stable_ids() {
        let mut s = HotwordStore {
            groups: vec![group("default", "", ""), group("g1", "", "")],
            default_group: None,
            default_group_enabled: false,
            top_k: DEFAULT_TOP_K,
            threshold: DEFAULT_THRESHOLD,
        };
        assert_eq!(
            s.menu_options(UiLang::Zh),
            vec![
                ("default".to_string(), "默认".to_string()),
                ("g1".to_string(), "未命名".to_string()),
            ],
            "空名给本地化占位名：保留组「默认」、用户建的组「未命名」"
        );
        assert_eq!(
            s.menu_options(UiLang::En),
            vec![
                ("default".to_string(), "Default".to_string()),
                ("g1".to_string(), "Untitled".to_string()),
            ],
            "英文界面同一套占位名"
        );

        s.rename_group("g1", "乙");
        assert_eq!(
            s.menu_options(UiLang::En)[1],
            ("g1".to_string(), "乙".to_string())
        );
    }

    #[test]
    fn removing_a_middle_group_leaves_the_others_untouched() {
        let mut s = HotwordStore {
            groups: vec![
                group("default", "甲", ""),
                group("g1", "乙", ""),
                group("g2", "丙", ""),
            ],
            default_group: None,
            default_group_enabled: false,
            top_k: DEFAULT_TOP_K,
            threshold: DEFAULT_THRESHOLD,
        };
        s.remove_group("g1");
        let ids: Vec<String> = s
            .menu_options(UiLang::Zh)
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        assert_eq!(ids, vec!["default", "g2"]);
        assert_eq!(s.groups[1].name, "丙");
    }

    #[test]
    fn label_uses_the_placeholder_for_unnamed_groups() {
        // 「default」这个 id 的组若存在且没起名，显示名回占位「默认」；
        // 存储默认不再自带这个组，所以显式放一组进来再断言。
        let s = HotwordStore {
            groups: vec![group(DEFAULT_HOTWORD_GROUP_ID, "", "")],
            ..HotwordStore::default()
        };
        assert_eq!(
            s.label(DEFAULT_HOTWORD_GROUP_ID, UiLang::Zh).as_deref(),
            Some("默认")
        );
        assert_eq!(
            s.label(DEFAULT_HOTWORD_GROUP_ID, UiLang::En).as_deref(),
            Some("Default")
        );
        assert_eq!(s.label("g9", UiLang::Zh), None, "组不存在是 None");
    }

    #[test]
    fn default_group_ignores_unknown_ids_and_none_clears_it() {
        let mut s = HotwordStore::default();
        let id = s.add_group("甲");
        s.set_default_group(Some("nope"));
        assert_eq!(s.default_group, None, "悬空 id 不写进配置");
        s.set_default_group(Some(&id));
        assert_eq!(s.default_group.as_deref(), Some(id.as_str()));
        s.set_default_group(None);
        assert_eq!(s.default_group, None);
    }
}

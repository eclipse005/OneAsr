use gpui_kit::*;

use crate::app::confirm::{Confirm, ConfirmKind};
use crate::app::effects::AppEffects;
use crate::app::{Notice, OneAsrApp};
use crate::i18n::L;

pub(crate) fn reconcile_hotword_group(
    hotwords: &oneasr_core::HotwordStore,
    asr: oneasr_core::ModelId,
    language: &str,
    bound: Option<String>,
) -> Option<String> {
    if !asr.supports_hotwords(language) {
        return None;
    }

    bound.filter(|id| hotwords.group_matches_language(id, language))
}

pub(crate) fn hotword_group_is_default(hotwords: &oneasr_core::HotwordStore, id: &str) -> bool {
    hotwords.default_group_enabled && hotwords.default_group.as_deref() == Some(id)
}

pub(super) fn hotword_load_failed(report: &oneasr_core::hotword::HotwordLoadReport) -> bool {
    report.read_error.is_some() || report.parse_error.is_some()
}

pub(super) fn log_hotword_report(report: &oneasr_core::hotword::HotwordLoadReport) {
    if report.is_notable() {
        crate::crashlog::log_warn(format!("hotword load report: {}", report.summary()));
    }
}

pub(crate) fn hotwords_need_save(
    saved: &oneasr_core::HotwordStore,
    current: &oneasr_core::HotwordStore,
) -> bool {
    saved != current
}

const WORD_SEPARATORS: [char; 4] = ['\r', '\n', ',', '，'];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RenameOutcome {
    Renamed,
    Unchanged,
    EmptyName,
    DuplicateName,
}

pub(crate) struct HotwordState {
    store: oneasr_core::HotwordStore,
    saved: oneasr_core::HotwordStore,
    dirty: bool,
    current_group: Option<String>,
}

impl HotwordState {
    pub(crate) fn load() -> (Self, Option<Notice>) {
        let (store, report) = oneasr_core::HotwordStore::load();
        log_hotword_report(&report);
        let notice = hotword_load_failed(&report)
            .then(|| Notice::warn(crate::i18n::t(L::HOTWORDS_LOAD_FAILED)));
        (Self::from_store(store), notice)
    }

    pub(crate) fn from_store(store: oneasr_core::HotwordStore) -> Self {
        Self {
            saved: store.clone(),
            store,
            dirty: false,
            current_group: None,
        }
    }

    pub(crate) fn store(&self) -> &oneasr_core::HotwordStore {
        &self.store
    }

    pub(crate) fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub(crate) fn current_id(&self) -> Option<String> {
        self.current_group
            .clone()
            .or_else(|| self.store.default_group_id())
            .or_else(|| self.store.groups.first().map(|g| g.id.clone()))
    }

    pub(crate) fn ensure_selected_group(&mut self) {
        if self.current_group.is_none() {
            self.current_group = self.current_id();
        }
    }

    pub(crate) fn rename_seed(&self, id: &str) -> String {
        self.store
            .groups
            .iter()
            .find(|g| g.id == id)
            .map(|g| g.name.clone())
            .unwrap_or_default()
    }

    pub(crate) fn commit_rename(&mut self, id: &str, raw_name: &str) -> RenameOutcome {
        let name = raw_name.trim();
        if name.is_empty() {
            return RenameOutcome::EmptyName;
        }
        // CLI 按名字查找时同义词组会落成 GroupLookup::Ambiguous，
        // 所以重名（忽略大小写）也必须拒绝。
        if self
            .store
            .groups
            .iter()
            .any(|g| g.id != id && g.name.trim().eq_ignore_ascii_case(name))
        {
            return RenameOutcome::DuplicateName;
        }
        let mut changed = false;
        if let Some(group) = self.store.groups.iter_mut().find(|g| g.id == id)
            && group.name != name
        {
            group.name = name.to_owned();
            changed = true;
        }
        if changed {
            self.refresh_dirty();
            RenameOutcome::Renamed
        } else {
            RenameOutcome::Unchanged
        }
    }

    pub(crate) fn select_group(&mut self, id: &str) {
        self.current_group = Some(id.to_owned());
    }

    pub(crate) fn toggle_default(&mut self, id: &str) {
        if hotword_group_is_default(&self.store, id) {
            self.store.set_default_group(None);
        } else {
            self.store.set_default_group(Some(id));
            self.store.set_default_group_enabled(true, Some(id));
        }
        self.refresh_dirty();
    }

    pub(crate) fn add_group(&mut self, name: &str) {
        let id = self.store.add_group(name);
        self.current_group = Some(id);
        self.refresh_dirty();
    }

    pub(crate) fn request_remove_group(&self, id: &str) -> Option<Confirm> {
        let group = self.store.groups.iter().find(|g| g.id == id)?;
        let name = if group.name.is_empty() {
            crate::i18n::t(L::HW_UNNAMED).to_owned()
        } else {
            group.name.clone()
        };
        let words = oneasr_core::hotword::count_group_words(&group.words);
        Some(Confirm {
            kind: ConfirmKind::DeleteHotword {
                group: id.to_owned(),
            },
            title: crate::i18n::t(L::HW_DELETE_TITLE).to_owned(),
            body: crate::i18n::hotword_delete_body(&name, words),
            primary: crate::i18n::t(L::HW_DELETE_OK).to_owned(),
            secondary: None,
            cancel: crate::i18n::t(L::HISTORY_EXPORT_CANCEL).to_owned(),
            primary_danger: true,
            secondary_danger: false,
        })
    }

    pub(crate) fn remove_group_now(&mut self, id: &str) -> AppEffects {
        self.store.remove_group(id);
        let current_gone = self
            .current_group
            .as_deref()
            .is_some_and(|cur| cur == id || self.store.group(cur).is_none());
        if self.current_group.is_none() || current_gone {
            self.current_group = self
                .store
                .default_group_id()
                .filter(|id| self.store.group(id).is_some())
                .or_else(|| self.store.groups.first().map(|g| g.id.clone()));
        }
        self.refresh_dirty();
        AppEffects::notice(Notice::info(crate::i18n::t(L::HW_GROUP_DELETED)))
    }

    fn split_words(text: &str) -> impl Iterator<Item = &str> {
        text.split(WORD_SEPARATORS)
            .map(str::trim)
            .filter(|w| !w.is_empty())
    }

    /// 返回 (合并后的词表, 新增数量, 跳过的重复数量)。
    fn merge_hotwords(existing: &str, raw: &str) -> (String, usize, usize) {
        let mut words: Vec<String> = Self::split_words(existing).map(str::to_owned).collect();
        let mut added = 0usize;
        let mut skipped = 0usize;
        for word in Self::split_words(raw) {
            if words.iter().any(|w| w == word) {
                skipped += 1;
                continue;
            }
            words.push(word.to_owned());
            added += 1;
        }
        (words.join("\n"), added, skipped)
    }

    pub(crate) fn add_words_with_count(&mut self, raw: &str) -> (AppEffects, usize) {
        if raw.trim().is_empty() {
            return (AppEffects::default(), 0);
        }
        let Some(id) = self.current_id() else {
            return (AppEffects::default(), 0);
        };
        let Some(group) = self.store.groups.iter_mut().find(|g| g.id == id) else {
            return (AppEffects::default(), 0);
        };
        let (merged, added, skipped) = Self::merge_hotwords(&group.words, raw);
        if added == 0 && skipped == 0 {
            return (AppEffects::default(), 0);
        }
        group.words = merged;
        if added > 0 {
            self.refresh_dirty();
        }
        let effects = if added > 0 && skipped > 0 {
            AppEffects::notice(Notice::info(crate::i18n::hotword_words_added(
                added, skipped,
            )))
        } else if added > 0 {
            AppEffects::notice(Notice::info(crate::i18n::t(L::HW_WORD_ADDED)))
        } else {
            AppEffects::notice(Notice::warn(crate::i18n::t(L::HW_WORD_DUPLICATE)))
        };
        (effects, added)
    }

    #[cfg(test)]
    pub(crate) fn add_words(&mut self, raw: &str) -> AppEffects {
        self.add_words_with_count(raw).0
    }

    pub(crate) fn remove_word(&mut self, word: &str) {
        let Some(id) = self.current_id() else {
            return;
        };
        if let Some(group) = self.store.groups.iter_mut().find(|g| g.id == id) {
            let kept: Vec<&str> = Self::split_words(&group.words)
                .filter(|w| *w != word)
                .collect();
            group.words = kept.join("\n");
        }
        self.refresh_dirty();
    }

    fn refresh_dirty(&mut self) {
        self.dirty = hotwords_need_save(&self.saved, &self.store);
    }

    pub(crate) fn save_raw(&mut self) -> Result<(), String> {
        self.store.save().map(|_| {
            self.saved = self.store.clone();
            self.dirty = false;
        })
    }

    pub(crate) fn save(&mut self) -> AppEffects {
        match self.save_raw() {
            Ok(()) => AppEffects::notice(Notice::ok(crate::i18n::t(L::HW_SAVED)))
                .with_beep(crate::sfx::Sfx::Click),
            Err(err) => AppEffects::notice(Notice::error(err)),
        }
    }

    pub(crate) fn discard(&mut self) -> AppEffects {
        self.store = self.saved.clone();
        self.dirty = false;
        let current_exists = self
            .current_group
            .as_deref()
            .is_some_and(|id| self.store.group(id).is_some());
        if !current_exists {
            self.current_group = self
                .store
                .default_group_id()
                .filter(|id| self.store.group(id).is_some())
                .or_else(|| self.store.groups.first().map(|g| g.id.clone()));
        }
        AppEffects::notice(Notice::info(crate::i18n::t(L::SETTINGS_DISCARDED)))
    }
}

impl OneAsrApp {
    pub(crate) fn hotword_store(&self) -> &oneasr_core::HotwordStore {
        self.hotwords.store()
    }

    pub(crate) fn hotword_dirty(&self) -> bool {
        self.hotwords.is_dirty()
    }

    pub fn hotword_current(&self) -> Option<String> {
        self.hotwords.current_id()
    }

    pub(crate) fn begin_rename_hotword_group(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        super::note_activation();
        let current = self.hotwords.rename_seed(id);
        let state = cx.new(|cx| {
            let s = gpui_kit::component::input::InputState::new(window, cx);
            if current.is_empty() {
                s.placeholder(crate::i18n::t(L::GROUP_NAME))
            } else {
                s.default_value(current.clone())
            }
        });

        let sub = cx.subscribe_in(&state, window, |this, _, event, window, cx| {
            use gpui_kit::component::input::InputEvent;
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                this.commit_rename_hotword_group(window, cx);
            }
        });
        self.rename_sub = Some(sub);
        self.hotword_rename = Some((id.to_owned(), state.clone()));
        // 点组名即原地编辑：焦点直接落进输入框，键入即可改名。
        let handle = state.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    pub(crate) fn hotword_group_name_focus(
        &self,
        group_id: &str,
        cx: &mut Context<Self>,
    ) -> FocusHandle {
        let mut map = self.hotword_group_focus.borrow_mut();
        if let Some(handle) = map.get(group_id) {
            return handle.clone();
        }
        let handle = cx.focus_handle().tab_stop(true).tab_index(0);
        map.insert(group_id.to_owned(), handle.clone());
        handle
    }

    fn focus_hotword_group_name(
        &self,
        group_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let handle = self.hotword_group_name_focus(group_id, cx);
        window.focus(&handle, cx);
    }

    pub(crate) fn cancel_rename_hotword_group(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = self.hotword_rename.take().map(|(id, _)| id);
        self.rename_sub = None;
        if let Some(id) = id {
            self.focus_hotword_group_name(&id, window, cx);
        }
        cx.notify();
    }

    pub(crate) fn commit_rename_hotword_group(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.commit_rename_hotword_group_in(Some(window), cx);
    }

    pub(super) fn commit_rename_hotword_group_no_focus(&mut self, cx: &mut Context<Self>) {
        self.commit_rename_hotword_group_in(None, cx);
    }

    pub(super) fn commit_rename_hotword_group_in(
        &mut self,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        let Some((id, state)) = self.hotword_rename.take() else {
            return;
        };
        self.rename_sub = None;
        let name = state.read(cx).value().to_string();
        match self.hotwords.commit_rename(&id, &name) {
            RenameOutcome::EmptyName => {
                self.notice = Some(Notice::warn(crate::i18n::t(L::HW_NAME_EMPTY)));
            }
            RenameOutcome::DuplicateName => {
                self.notice = Some(Notice::warn(crate::i18n::t(L::HW_NAME_DUPLICATE)));
            }
            RenameOutcome::Renamed | RenameOutcome::Unchanged => {}
        }
        if let Some(window) = window {
            self.focus_hotword_group_name(&id, window, cx);
        }
        cx.notify();
    }

    pub(crate) fn select_hotword_group(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let changed = self.hotwords.current_id().as_deref() != Some(id);
        self.hotwords.select_group(id);
        if changed {
            self.clear_hotword_word_draft(window, cx);
        }
        cx.notify();
    }

    pub(crate) fn toggle_default_hotword_group_of(&mut self, id: &str, cx: &mut Context<Self>) {
        self.hotwords.toggle_default(id);
        cx.notify();
    }

    fn unique_hotword_group_name(&self) -> String {
        let mut n = 1usize;
        loop {
            let name = crate::i18n::hotword_default_group(n);
            let taken = self
                .hotwords
                .store()
                .groups
                .iter()
                .any(|g| g.name.trim().eq_ignore_ascii_case(&name));
            if !taken {
                return name;
            }
            n += 1;
        }
    }

    fn reset_hotword_word_draft(&mut self) {
        self.hotword_new_word = None;
        self.word_sub = None;
    }

    fn clear_hotword_word_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(state) = self.hotword_new_word.clone() {
            state.update(cx, |input, cx| input.set_value("", window, cx));
        }
    }

    #[cfg(test)]
    pub(crate) fn add_hotword_group(&mut self, cx: &mut Context<Self>) {
        self.add_hotword_group_inner(None, cx);
    }

    pub(crate) fn add_hotword_group_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.add_hotword_group_inner(Some(window), cx);
    }

    fn add_hotword_group_inner(&mut self, window: Option<&mut Window>, cx: &mut Context<Self>) {
        self.commit_rename_hotword_group_in(None, cx);
        if let Some(window) = window {
            self.clear_hotword_word_draft(window, cx);
        } else {
            self.reset_hotword_word_draft();
        }
        let name = self.unique_hotword_group_name();
        self.hotwords.add_group(&name);
        cx.notify();
    }

    pub(crate) fn request_remove_hotword_group_of(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // 要点确认后才清重命名状态，且只清被删那一组的；取消不能把其他组的
        // 编辑状态也弄丢。
        if let Some(confirm) = self.hotwords.request_remove_group(id) {
            self.present_confirm(window, cx, confirm);
        }
    }

    pub(super) fn remove_hotword_group_now(&mut self, id: &str, cx: &mut Context<Self>) {
        if self
            .hotword_rename
            .as_ref()
            .is_some_and(|(rid, _)| rid == id)
        {
            self.hotword_rename = None;
            self.rename_sub = None;
        }
        if self.hotwords.current_id().as_deref() == Some(id) {
            self.reset_hotword_word_draft();
        }
        let effects = self.hotwords.remove_group_now(id);
        self.apply_effects(effects, cx);
        cx.notify();
    }

    pub(crate) fn ensure_hotword_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hotword_new_word.is_some() {
            return;
        }
        let state = cx.new(|cx| {
            gpui_kit::component::input::InputState::new(window, cx)
                .placeholder(crate::i18n::t(L::HW_ADD_WORD_PLACEHOLDER))
        });
        let sub = cx.subscribe_in(&state, window, |this, _, event, window, cx| {
            use gpui_kit::component::input::InputEvent;
            match event {
                InputEvent::PressEnter { .. } => this.commit_new_hotword_word(window, cx),
                // 输入变化要让「添加」按钮的 disabled 状态跟着刷。
                InputEvent::Change => cx.notify(),
                _ => {}
            }
        });
        self.word_sub = Some(sub);
        self.hotword_new_word = Some(state);
        cx.notify();
    }

    pub(crate) fn commit_new_hotword_word(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = self.hotword_new_word.clone() else {
            return;
        };
        let raw = state.read(cx).value().to_string();
        if raw.trim().is_empty() {
            return;
        }
        let (effects, added) = self.hotwords.add_words_with_count(&raw);
        if added > 0 {
            state.update(cx, |input, cx| input.set_value("", window, cx));
        }
        self.apply_effects(effects, cx);
    }

    pub(crate) fn remove_hotword(&mut self, word: &str, cx: &mut Context<Self>) {
        self.hotwords.remove_word(word);
        cx.notify();
    }

    pub(crate) fn save_hotwords(&mut self, cx: &mut Context<Self>) {
        let effects = self.hotwords.save();
        self.apply_effects(effects, cx);
    }

    pub(crate) fn discard_hotwords(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_rename_hotword_group(window, cx);
        self.clear_hotword_word_draft(window, cx);
        let effects = self.hotwords.discard();
        self.apply_effects(effects, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        HotwordState, RenameOutcome, hotword_group_is_default, hotword_load_failed,
        hotwords_need_save, reconcile_hotword_group,
    };
    use oneasr_core::{HotwordGroup, HotwordStore};

    #[test]
    fn a_starred_group_only_counts_while_new_tasks_still_bind_it() {
        let mut store = HotwordStore {
            groups: vec![HotwordGroup {
                id: "g1".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(!hotword_group_is_default(&store, "g1"));

        store.set_default_group(Some("g1"));
        assert!(
            !hotword_group_is_default(&store, "g1"),
            "开关是关的老配置：新任务不绑，星标就不能显示成已点亮"
        );

        store.set_default_group_enabled(true, Some("g1"));
        assert!(hotword_group_is_default(&store, "g1"));
        assert!(!hotword_group_is_default(&store, "nope"));
    }

    #[test]
    fn switching_language_drops_a_hotword_binding_it_cannot_use() {
        let store = HotwordStore {
            groups: vec![
                HotwordGroup {
                    id: "g1".into(),
                    name: String::new(),
                    words: String::new(),
                    language: String::new(),
                },
                HotwordGroup {
                    id: "zh".into(),
                    name: String::new(),
                    words: String::new(),
                    language: "zh".into(),
                },
            ],
            ..Default::default()
        };
        assert_eq!(
            reconcile_hotword_group(
                &store,
                oneasr_core::ModelId::Qwen3Asr06B,
                "ja",
                Some("g1".into())
            ),
            None
        );
        assert_eq!(
            reconcile_hotword_group(
                &store,
                oneasr_core::ModelId::Qwen3Asr06B,
                "zh",
                Some("g1".into())
            ),
            Some("g1".into())
        );

        assert_eq!(
            reconcile_hotword_group(
                &store,
                oneasr_core::ModelId::Qwen3Asr06B,
                "en",
                Some("g1".into())
            ),
            None,
            "英文行不该保留任何热词绑定"
        );
        assert_eq!(
            reconcile_hotword_group(
                &store,
                oneasr_core::ModelId::Qwen3Asr06B,
                "en",
                Some("zh".into())
            ),
            None,
            "zh 组也不能挂到英文行"
        );
        assert_eq!(
            reconcile_hotword_group(
                &store,
                oneasr_core::ModelId::Qwen3Asr06B,
                "zh",
                Some("zh".into())
            ),
            Some("zh".into())
        );
        assert_eq!(
            reconcile_hotword_group(&store, oneasr_core::ModelId::Qwen3Asr06B, "en", None),
            None
        );
    }

    #[test]
    fn pasting_a_list_adds_all_words_and_skips_duplicates() {
        let (merged, added, skipped) = HotwordState::merge_hotwords("甲", "乙,丙，丁,甲");
        assert_eq!(merged, "甲\n乙\n丙\n丁");
        assert_eq!(added, 3);
        assert_eq!(skipped, 1, "重复词要被指出来");

        let (same, added, skipped) = HotwordState::merge_hotwords("甲", " , ，");
        assert_eq!(same, "甲");
        assert_eq!(added, 0);
        assert_eq!(skipped, 0);

        let (crushed, added, skipped) = HotwordState::merge_hotwords("", "甲\r乙\n丙");
        assert_eq!(crushed, "甲\n乙\n丙", "换行符（含 CR）也要与 core 一致切词");
        assert_eq!(added, 3);
        assert_eq!(skipped, 0);
    }

    #[test]
    fn renaming_rejects_empty_and_duplicate_names() {
        let mut hw = HotwordState::from_store(oneasr_core::HotwordStore::default());
        hw.add_group("术语");
        hw.add_group("医学");
        let first = hw.store.groups[0].id.clone();
        let second = hw.store.groups[1].id.clone();
        assert_eq!(hw.commit_rename(&first, "   "), RenameOutcome::EmptyName);
        assert_eq!(
            hw.commit_rename(&first, "医学"),
            RenameOutcome::DuplicateName,
            "重名会让 CLI 按名字查找变成 Ambiguous"
        );
        assert_eq!(hw.commit_rename(&first, "术语"), RenameOutcome::Unchanged);
        assert_eq!(hw.commit_rename(&first, "新名"), RenameOutcome::Renamed);
        assert_eq!(
            hw.commit_rename(&second, "新名"),
            RenameOutcome::DuplicateName
        );
    }

    #[test]
    fn removing_another_group_keeps_the_active_selection() {
        let mut hw = HotwordState::from_store(oneasr_core::HotwordStore::default());
        hw.add_group("第一组");
        let first = hw.store.groups[0].id.clone();
        hw.add_group("第二组");
        let second = hw.store.groups[1].id.clone();
        hw.select_group(&second);
        hw.remove_group_now(&first);
        assert_eq!(hw.current_id().as_deref(), Some(second.as_str()));
    }

    #[test]
    fn discard_keeps_the_current_group_when_it_still_exists() {
        let mut saved = oneasr_core::HotwordStore::default();
        saved.add_group("第一组");
        saved.add_group("第二组");
        let second = saved.groups[1].id.clone();
        let mut hw = HotwordState::from_store(saved);
        hw.select_group(&second);
        hw.add_words("甲");
        assert!(hw.is_dirty());
        let _ = hw.discard();
        assert_eq!(
            hw.current_id().as_deref(),
            Some(second.as_str()),
            "放弃后当前组还在 saved 里就该留住，不要跳回默认/第一组"
        );
    }

    #[test]
    fn hotword_load_failures_are_distinct_from_repairs() {
        let mut hotwords = oneasr_core::hotword::HotwordLoadReport::default();
        hotwords.repairs.push("renumbered g1".into());
        assert!(!hotword_load_failed(&hotwords));
        hotwords.read_error = Some("permission denied".into());
        assert!(hotword_load_failed(&hotwords));
    }

    #[test]
    fn hotword_dirty_follows_content_not_history() {
        // 存储默认是空组，先放一组再谈「改内容」比对。
        let mut saved = HotwordStore::default();
        saved.add_group("");

        let mut added = saved.clone();
        added.groups[0].words = "北京".to_string();
        assert!(hotwords_need_save(&saved, &added), "加了词就该提示保存");

        let mut round_trip = saved.clone();
        round_trip.groups[0].words = "北京".to_string();
        round_trip.groups[0].words = String::new();
        assert!(
            !hotwords_need_save(&saved, &round_trip),
            "只加又删，内容没变，不该提示保存"
        );

        let mut renamed = saved.clone();
        renamed.groups[0].name = "临时".to_string();
        renamed.groups[0].name = String::new();
        assert!(
            !hotwords_need_save(&saved, &renamed),
            "改名又改回，不该提示保存"
        );

        let mut toggled = saved.clone();
        toggled.groups[0].language = "zh".to_string();
        toggled.groups[0].language = String::new();
        toggled.default_group_enabled = true;
        toggled.default_group_enabled = false;
        assert!(
            !hotwords_need_save(&saved, &toggled),
            "开关来回切回原样，不该提示保存"
        );

        let mut real = saved.clone();
        real.groups[0].words = "上海".to_string();
        assert!(hotwords_need_save(&saved, &real));
    }

    #[test]
    fn hotword_state_tracks_rename_add_and_remove_cleanly() {
        let mut hw = HotwordState::from_store(HotwordStore::default());
        assert!(!hw.is_dirty());

        hw.add_group("术语");
        assert!(hw.is_dirty());
        let id = hw.current_id().expect("selected");

        assert_eq!(
            hw.commit_rename(&id, "  医疗术语  "),
            RenameOutcome::Renamed
        );
        assert_eq!(
            hw.store
                .groups
                .iter()
                .find(|g| g.id == id)
                .map(|g| g.name.as_str()),
            Some("医疗术语")
        );

        hw.add_words("阿司匹林, 布洛芬");
        assert_eq!(
            hw.store
                .groups
                .iter()
                .find(|g| g.id == id)
                .map(|g| g.words.as_str()),
            Some("阿司匹林\n布洛芬")
        );

        hw.remove_word("阿司匹林");
        assert_eq!(
            hw.store
                .groups
                .iter()
                .find(|g| g.id == id)
                .map(|g| g.words.as_str()),
            Some("布洛芬")
        );
    }

    #[test]
    fn deleting_the_last_group_leaves_an_empty_but_usable_store() {
        // 空存储起步（Default 不自带组），没有当前组也不炸。
        let mut hw = HotwordState::from_store(HotwordStore::default());
        assert_eq!(hw.current_id(), None);
        hw.add_group("术语");
        let id = hw.current_id().expect("selected");
        hw.remove_group_now(&id);
        assert!(hw.store.groups.is_empty(), "删干净就没组了，不要复活默认组");
        assert_eq!(hw.current_id(), None);
        // 删空之后还能再建（页面空态的「新建词组」走的就是这条路）。
        hw.add_group("新组");
        let id2 = hw.current_id().expect("selected again");
        assert_eq!(hw.store.group(&id2).map(|g| g.name.as_str()), Some("新组"));
    }

    #[test]
    fn discard_restores_the_saved_baseline() {
        let mut hw = HotwordState::from_store(HotwordStore::default());
        hw.add_group("术语");
        let id = hw.current_id().expect("selected");
        hw.add_words("阿司匹林");
        assert!(hw.is_dirty());
        assert!(hw.save_raw().is_ok());
        assert!(!hw.is_dirty());

        hw.add_words("布洛芬");
        hw.add_group("临时组");
        assert!(hw.is_dirty());

        let _ = hw.discard();
        assert!(!hw.is_dirty(), "放弃后不应再脏");
        assert_eq!(
            hw.store
                .groups
                .iter()
                .find(|g| g.id == id)
                .map(|g| g.words.as_str()),
            Some("阿司匹林"),
            "放弃应恢复到上次保存的词表"
        );
        assert!(
            hw.store.groups.iter().all(|g| g.name != "临时组"),
            "保存后新建的组应一并丢弃"
        );
        assert!(
            hw.store
                .groups
                .iter()
                .any(|g| Some(&g.id) == hw.current_id().as_ref()),
            "放弃后当前选中组必须落回现存的组"
        );
    }
}

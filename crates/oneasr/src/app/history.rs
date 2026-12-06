use std::collections::BTreeSet;
use std::path::Path;

use gpui_kit::base::VirtualListScrollHandle;
use gpui_kit::component::WindowExt as _;
use gpui_kit::*;

use crate::app::confirm::{Confirm, ConfirmKind};
use crate::app::effects::{AppCommand, AppEffects};
use crate::app::runner::settings_for_row;
use crate::app::{Notice, OneAsrApp};
use crate::history::HistoryEntry;
use crate::i18n::L;

#[derive(Debug, Clone, PartialEq, Eq)]
/// 导出确认时要交给目录选择器的那份快照。
pub(crate) struct HistoryExportPick {
    pub formats: BTreeSet<String>,
    pub ids: Vec<String>,
    pub clear_selection: bool,
}

pub(crate) struct HistoryExport {
    pub(crate) formats: BTreeSet<String>,
    pub(crate) available: BTreeSet<String>,
    /// 这次导出作用于哪些记录：顶部多选导出是勾选集合，单行导出只有该行。
    pub(crate) ids: Vec<String>,
    /// 来自勾选集合时，导出成功才清空勾选；单行导出不动用户的多选。
    pub(crate) from_selection: bool,
}

pub(crate) fn history_query_active(query: &str) -> bool {
    !query.trim().is_empty()
}

#[derive(Default)]
pub(crate) struct HistoryState {
    entries: Vec<HistoryEntry>,
    checked: BTreeSet<String>,
    query: String,
    export: Option<HistoryExport>,
}

impl HistoryState {
    pub(crate) fn load() -> Self {
        Self::from_entries(crate::history::load_all(&crate::history::root_dir()))
    }

    pub(crate) fn from_entries(entries: Vec<HistoryEntry>) -> Self {
        Self {
            entries,
            checked: BTreeSet::new(),
            query: String::new(),
            export: None,
        }
    }

    #[cfg(test)]
    pub(crate) fn entries(&self) -> &[HistoryEntry] {
        &self.entries
    }

    pub(crate) fn checked(&self) -> &BTreeSet<String> {
        &self.checked
    }

    pub(crate) fn export(&self) -> Option<&HistoryExport> {
        self.export.as_ref()
    }

    pub(crate) fn set_query(&mut self, query: String) {
        self.query = query;
    }

    pub(crate) fn clear_query(&mut self) {
        self.query.clear();
    }

    pub(crate) fn search_active(&self) -> bool {
        history_query_active(&self.query)
    }

    pub(crate) fn filtered(&self) -> Vec<&HistoryEntry> {
        let query = self.query.trim().to_lowercase();
        self.entries
            .iter()
            .filter(|entry| {
                query.is_empty()
                    || entry.name.to_lowercase().contains(&query)
                    || entry
                        .source
                        .to_string_lossy()
                        .to_lowercase()
                        .contains(&query)
                    || entry.day.contains(&query)
                    || entry.created_at.to_lowercase().contains(&query)
            })
            .collect()
    }

    pub(crate) fn toggle_checked(&mut self, id: &str, on: bool) {
        if on {
            self.checked.insert(id.to_owned());
        } else {
            self.checked.remove(id);
        }
    }

    pub(crate) fn toggle_all_filtered(&mut self, on: bool) {
        let ids: Vec<String> = self
            .filtered()
            .into_iter()
            .map(|entry| entry.id.clone())
            .collect();
        if on {
            self.checked.extend(ids);
        } else {
            for id in ids {
                self.checked.remove(&id);
            }
        }
    }

    pub(crate) fn selected_entries(&self) -> Vec<&HistoryEntry> {
        self.entries
            .iter()
            .filter(|entry| self.checked.contains(&entry.id))
            .collect()
    }

    /// 单行删除确认：绝不预先清空用户的多选集合，点取消时原勾选状态原封不动
    /// （TLA+ `HistoryMotionLifecycle::InvCancelDeletePreservesSelection`）。
    pub(crate) fn prepare_delete_single(&self, id: &str) -> Option<Confirm> {
        if !self.entries.iter().any(|entry| entry.id == id) {
            return None;
        }
        Some(Confirm {
            kind: ConfirmKind::DeleteHistory,
            title: crate::i18n::history_delete_title(1),
            body: crate::i18n::t(L::HISTORY_DELETE_DESC).to_owned(),
            primary: crate::i18n::t(L::HISTORY_DELETE).to_owned(),
            secondary: None,
            cancel: crate::i18n::t(L::HISTORY_EXPORT_CANCEL).to_owned(),
            primary_danger: true,
            secondary_danger: false,
        })
    }

    pub(crate) fn delete_single_now(&mut self, id: &str) -> AppEffects {
        let mut kept = Vec::new();
        let mut removed = 0usize;
        for entry in std::mem::take(&mut self.entries) {
            if entry.id == id {
                match crate::history::delete(&entry) {
                    Ok(()) => removed += 1,
                    Err(err) => {
                        crate::crashlog::log_warn(format!("history delete: {err}"));
                        kept.push(entry);
                    }
                }
            } else {
                kept.push(entry);
            }
        }
        self.entries = kept;
        self.checked.remove(id);
        AppEffects::notice(Notice::info(crate::i18n::history_deleted(removed)))
    }

    pub(crate) fn prepare_delete_checked(&self) -> Option<Confirm> {
        if self.checked.is_empty() {
            return None;
        }
        let count = self.checked.len();
        Some(Confirm {
            kind: ConfirmKind::DeleteHistory,
            title: crate::i18n::history_delete_title(count),
            body: crate::i18n::t(L::HISTORY_DELETE_DESC).to_owned(),
            primary: crate::i18n::t(L::HISTORY_DELETE).to_owned(),
            secondary: None,
            cancel: crate::i18n::t(L::HISTORY_EXPORT_CANCEL).to_owned(),
            primary_danger: true,
            secondary_danger: false,
        })
    }

    pub(crate) fn delete_checked_now(&mut self) -> AppEffects {
        let ids = self.checked.clone();
        let mut kept = Vec::new();
        let mut removed = 0usize;
        for entry in std::mem::take(&mut self.entries) {
            if ids.contains(&entry.id) {
                match crate::history::delete(&entry) {
                    Ok(()) => removed += 1,
                    Err(err) => {
                        crate::crashlog::log_warn(format!("history delete: {err}"));
                        kept.push(entry);
                    }
                }
            } else {
                kept.push(entry);
            }
        }
        self.entries = kept;
        self.checked.clear();
        AppEffects::notice(Notice::info(crate::i18n::history_deleted(removed)))
    }

    pub(crate) fn begin_export(&mut self) -> AppEffects {
        let ids = self
            .selected_entries()
            .iter()
            .map(|entry| entry.id.clone())
            .collect();
        self.begin_export_for_ids(ids, true)
    }

    /// 单行导出：先弹格式浮层，选完再选目录。
    pub(crate) fn begin_export_one(&mut self, id: &str) -> AppEffects {
        self.begin_export_for_ids(vec![id.to_owned()], false)
    }

    fn begin_export_for_ids(&mut self, ids: Vec<String>, from_selection: bool) -> AppEffects {
        // 每次打开都换掉上一次的范围：单行导出不能残留之前的勾选导出状态。
        self.export = None;
        let entries: Vec<&HistoryEntry> = self
            .entries
            .iter()
            .filter(|entry| ids.contains(&entry.id))
            .collect();
        let available = crate::history::available_formats(&entries);
        if available.is_empty() {
            return AppEffects::notice(Notice::warn(crate::i18n::t(L::HISTORY_NO_FORMATS)));
        }
        self.export = Some(HistoryExport {
            formats: available.clone(),
            available,
            ids,
            from_selection,
        });
        AppEffects::notify()
    }

    pub(crate) fn dismiss_export(&mut self) -> bool {
        self.export.take().is_some()
    }

    pub(crate) fn toggle_export_format(&mut self, format: &str, on: bool) {
        if let Some(export) = self.export.as_mut() {
            if on {
                export.formats.insert(format.to_owned());
            } else {
                export.formats.remove(format);
            }
        }
    }

    pub(crate) fn prepare_pick_export_dir(&self) -> Result<HistoryExportPick, Notice> {
        let Some(export) = self.export.as_ref().filter(|e| !e.formats.is_empty()) else {
            return Err(Notice::warn(crate::i18n::t(L::HISTORY_NO_FORMATS)));
        };
        Ok(HistoryExportPick {
            formats: export.formats.clone(),
            ids: export.ids.clone(),
            clear_selection: export.from_selection,
        })
    }

    pub(crate) fn export_to(
        &mut self,
        dest: &Path,
        formats: BTreeSet<String>,
        ids: &[String],
        clear_selection: bool,
    ) -> AppEffects {
        self.export = None;
        if formats.is_empty() {
            return AppEffects::notice(Notice::warn(crate::i18n::t(L::HISTORY_NO_FORMATS)));
        }
        let entries: Vec<HistoryEntry> = self
            .entries
            .iter()
            .filter(|entry| ids.contains(&entry.id))
            .cloned()
            .collect();
        match crate::history::export(&entries, &formats, dest) {
            Ok(report) => {
                if clear_selection {
                    self.checked.clear();
                }
                AppEffects::notice(Notice::ok_sticky(crate::i18n::history_exported(
                    report.written,
                    report.skipped,
                )))
            }
            Err(err) => AppEffects::notice(Notice::error(err)),
        }
    }

    pub(crate) fn push_entry(&mut self, entry: HistoryEntry) {
        self.entries.insert(0, entry);
    }
}

/// 历史视图向主壳发的上行事件（仅在用户于 `HistoryView` 内部直接交互时触发）。
/// 父壳主动调用 `HistoryView` 时严禁 `cx.emit`，一律走返回值，避免重入 panic。
#[derive(Clone)]
pub(crate) enum HistoryEvent {
    Notice(Notice),
    GoToQueue,
    SyncChrome,
}

impl EventEmitter<HistoryEvent> for HistoryView {}

pub(crate) struct HistoryView {
    state: HistoryState,
    scroll: VirtualListScrollHandle,
    search_input: Option<Entity<gpui_kit::component::input::InputState>>,
    search_sub: Option<Subscription>,
}

impl HistoryView {
    pub(crate) fn new() -> Self {
        Self::from_state(HistoryState::load())
    }

    pub(crate) fn from_state(state: HistoryState) -> Self {
        Self {
            state,
            scroll: VirtualListScrollHandle::new(),
            search_input: None,
            search_sub: None,
        }
    }

    pub(crate) fn state(&self) -> &HistoryState {
        &self.state
    }

    pub(crate) fn scroll(&self) -> &VirtualListScrollHandle {
        &self.scroll
    }

    pub(crate) fn search_input(&self) -> Option<&Entity<gpui_kit::component::input::InputState>> {
        self.search_input.as_ref()
    }

    // ---- 父壳下行调用（不发射 EventEmitter，全部通过返回值/直接返回生效） ----

    pub(crate) fn ensure_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.search_input.is_some() {
            return;
        }
        let state = cx.new(|cx| {
            gpui_kit::component::input::InputState::new(window, cx)
                .placeholder(crate::i18n::t(L::HISTORY_SEARCH))
        });
        let sub = cx.subscribe_in(&state, window, |this, state, event, _, cx| {
            use gpui_kit::component::input::InputEvent;
            if matches!(event, InputEvent::Change) {
                this.state.set_query(state.read(cx).value().to_string());
                cx.emit(HistoryEvent::SyncChrome);
                cx.notify();
            }
        });
        self.search_sub = Some(sub);
        self.search_input = Some(state);
        cx.notify();
    }

    pub(crate) fn push_entry(&mut self, entry: HistoryEntry, cx: &mut Context<Self>) {
        self.state.push_entry(entry);
        cx.notify();
    }

    pub(crate) fn toggle_all(&mut self, on: bool, cx: &mut Context<Self>) {
        self.state.toggle_all_filtered(on);
        cx.notify();
    }

    pub(crate) fn begin_export(&mut self, cx: &mut Context<Self>) -> AppEffects {
        let fx = self.state.begin_export();
        cx.notify();
        fx
    }

    pub(crate) fn dismiss_export(&mut self, cx: &mut Context<Self>) -> bool {
        let changed = self.state.dismiss_export();
        if changed {
            cx.notify();
        }
        changed
    }

    pub(crate) fn toggle_export_format(&mut self, format: &str, on: bool, cx: &mut Context<Self>) {
        self.state.toggle_export_format(format, on);
        cx.notify();
    }

    pub(crate) fn prepare_pick_export_dir(&self) -> Result<HistoryExportPick, Notice> {
        self.state.prepare_pick_export_dir()
    }

    pub(crate) fn export_to(
        &mut self,
        dest: &Path,
        formats: BTreeSet<String>,
        ids: &[String],
        clear_selection: bool,
        cx: &mut Context<Self>,
    ) -> AppEffects {
        let fx = self.state.export_to(dest, formats, ids, clear_selection);
        cx.notify();
        fx
    }

    /// 单行导出：只导出这一条，不动用户已有的多选。
    pub(crate) fn begin_export_one(&mut self, id: &str, cx: &mut Context<Self>) -> AppEffects {
        let fx = self.state.begin_export_one(id);
        cx.notify();
        cx.emit(HistoryEvent::SyncChrome);
        fx
    }

    pub(crate) fn prepare_delete_checked(&self) -> Option<Confirm> {
        self.state.prepare_delete_checked()
    }

    pub(crate) fn delete_checked_now(&mut self, cx: &mut Context<Self>) -> AppEffects {
        let fx = self.state.delete_checked_now();
        cx.notify();
        fx
    }

    #[cfg(test)]
    pub(crate) fn set_query_for_test(&mut self, query: &str, cx: &mut Context<Self>) {
        self.state.set_query(query.to_owned());
        cx.notify();
    }

    // ---- 子视图内部交互（仅在 HistoryView 自身回调里触发，可安全 cx.emit） ----

    pub(crate) fn on_clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.clear_query();
        if let Some(state) = self.search_input.as_ref() {
            state.update(cx, |input, cx| input.set_value("", window, cx));
        }
        cx.emit(HistoryEvent::SyncChrome);
        cx.notify();
    }

    pub(crate) fn on_toggle_row_checked(&mut self, id: &str, on: bool, cx: &mut Context<Self>) {
        self.state.toggle_checked(id, on);
        cx.emit(HistoryEvent::SyncChrome);
        cx.notify();
    }

    pub(crate) fn on_open_dir(&mut self, dir: &Path, cx: &mut Context<Self>) {
        if let Err(err) = crate::shell::open_dir(dir) {
            cx.emit(HistoryEvent::Notice(Notice::error(err)));
        }
    }

    /// 行菜单里的「复制路径」：整条输出目录进剪贴板，并给一条确认提示。
    ///
    /// 复制的是**目录**（与行上的「打开输出所在文件夹」同一个目标），不是
    /// 单个文件：历史条目可能有多种格式的输出。
    pub(crate) fn on_copy_path(&mut self, dir: &Path, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(dir.display().to_string()));
        cx.emit(HistoryEvent::Notice(Notice::ok(crate::i18n::t(
            L::PATH_COPIED,
        ))));
    }

    pub(crate) fn on_go_queue(&mut self, cx: &mut Context<Self>) {
        cx.emit(HistoryEvent::GoToQueue);
    }

    pub(crate) fn on_delete_entry(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(confirm) = self.state.prepare_delete_single(id) else {
            return;
        };
        if window.has_active_dialog(cx) {
            return;
        }
        let target_id = id.to_owned();
        let weak = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let weak = weak.clone();
            let target_id = target_id.clone();
            alert
                .confirm()
                .title(confirm.title.clone())
                .description(confirm.body.clone())
                .ok_text(confirm.primary.clone())
                .ok_variant(gpui_kit::component::button::ButtonVariant::Danger)
                .cancel_text(confirm.cancel.clone())
                .on_ok(move |_, _, cx| {
                    let target_id = target_id.clone();
                    let _ = weak.update(cx, |this, cx| {
                        let fx = this.state.delete_single_now(&target_id);
                        if let Some(notice) = fx.notice {
                            cx.emit(HistoryEvent::Notice(notice));
                        }
                        cx.emit(HistoryEvent::SyncChrome);
                        cx.notify();
                    });
                    true
                })
        });
    }
}

impl Render for HistoryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::history::render_view(self, window, cx)
    }
}

impl OneAsrApp {
    pub(crate) fn history_view(&self) -> &Entity<HistoryView> {
        &self.history
    }

    pub(super) fn on_history_event(&mut self, event: &HistoryEvent, cx: &mut Context<Self>) {
        match event {
            HistoryEvent::Notice(notice) => {
                self.notice = Some(notice.clone());
                cx.notify();
            }
            HistoryEvent::GoToQueue => {
                self.screen = crate::ui::Screen::Queue;
                cx.notify();
            }
            HistoryEvent::SyncChrome => {
                cx.notify();
            }
        }
    }

    pub(crate) fn ensure_history_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.history
            .update(cx, |view, cx| view.ensure_search(window, cx));
    }

    pub(crate) fn toggle_all_history(&mut self, on: bool, cx: &mut Context<Self>) {
        self.history.update(cx, |view, cx| view.toggle_all(on, cx));
        cx.notify();
    }

    pub(crate) fn begin_history_export(&mut self, cx: &mut Context<Self>) {
        let effects = self.history.update(cx, |view, cx| view.begin_export(cx));
        self.apply_effects(effects, cx);
        cx.notify();
    }

    pub(crate) fn dismiss_history_export(&mut self, cx: &mut Context<Self>) {
        if self.history.update(cx, |view, cx| view.dismiss_export(cx)) {
            cx.notify();
        }
    }

    pub(crate) fn toggle_history_export_format(
        &mut self,
        format: &str,
        on: bool,
        cx: &mut Context<Self>,
    ) {
        self.history
            .update(cx, |view, cx| view.toggle_export_format(format, on, cx));
        cx.notify();
    }

    pub(crate) fn pick_history_export_dir(&mut self, cx: &mut Context<Self>) {
        let pick = match self.history.read(cx).prepare_pick_export_dir() {
            Ok(pick) => pick,
            Err(notice) => {
                self.apply_effects(AppEffects::notice(notice), cx);
                return;
            }
        };
        self.pick_history_export(pick.formats, pick.ids, pick.clear_selection, cx);
    }

    fn pick_history_export(
        &mut self,
        formats: BTreeSet<String>,
        ids: Vec<String>,
        clear_selection: bool,
        cx: &mut Context<Self>,
    ) {
        if formats.is_empty() {
            self.apply_effects(
                AppEffects::notice(Notice::warn(crate::i18n::t(L::HISTORY_NO_FORMATS))),
                cx,
            );
            return;
        }
        if self.picking {
            return;
        }
        self.picking = true;
        self.apply_effects(
            AppEffects::command(AppCommand::PickHistoryExportDir {
                formats,
                ids,
                clear_selection,
            }),
            cx,
        );
    }

    pub(super) fn export_history_to(
        &mut self,
        dest: &Path,
        formats: BTreeSet<String>,
        ids: &[String],
        clear_selection: bool,
        cx: &mut Context<Self>,
    ) {
        let effects = self.history.update(cx, |view, cx| {
            view.export_to(dest, formats, ids, clear_selection, cx)
        });
        self.apply_effects(effects, cx);
        cx.notify();
    }

    pub(crate) fn confirm_delete_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(confirm) = self.history.read(cx).prepare_delete_checked() {
            self.present_confirm(window, cx, confirm);
        }
    }

    pub(super) fn delete_history_now(&mut self, cx: &mut Context<Self>) {
        let effects = self
            .history
            .update(cx, |view, cx| view.delete_checked_now(cx));
        self.apply_effects(effects, cx);
        cx.notify();
    }

    pub(super) fn record_history(
        &mut self,
        id: &str,
        output: Option<&Path>,
        timeline: Option<&Path>,
        process_sec: f64,
        cx: &mut Context<Self>,
    ) {
        let (Some(task), Some(output)) = (self.queue.find_task(id).cloned(), output) else {
            return;
        };
        let row = settings_for_row(
            self.settings.current(),
            self.hotwords.store(),
            &task,
            oneasr_core::i18n::ui_lang(),
        );
        match crate::history::record_success(
            &task,
            output,
            timeline,
            process_sec,
            &row,
            &crate::history::root_dir(),
        ) {
            Ok(entry) => {
                self.history
                    .update(cx, |view, cx| view.push_entry(entry, cx));
            }
            Err(err) => crate::crashlog::log_warn(format!("history: {err}")),
        }
        // 内部缓存只服务历史归档，复制完就删，别在 data 目录里堆积。
        if let Some(cache) = timeline {
            let _ = std::fs::remove_file(cache);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{HistoryState, history_query_active};
    use crate::app::NoticeKind;
    use crate::history::HistoryEntry;
    use std::path::PathBuf;

    fn entry(id: &str, name: &str, formats: &[&str]) -> HistoryEntry {
        HistoryEntry {
            id: id.into(),
            created_at: "2026-11-25 10:00:00".into(),
            day: "2026-11-25".into(),
            name: name.into(),
            stem: name.into(),
            source: PathBuf::from(format!("/media/{name}.wav")),
            language: "zh".into(),
            media_sec: 12.0,
            process_sec: 3.0,
            formats: formats.iter().map(|s| (*s).to_owned()).collect(),
            dir: PathBuf::from(format!("/history/{id}")),
            has_timeline: false,
            preset: "standard".into(),
            script: String::new(),
            beautify: false,
            has_transcript: false,
            alignment: false,
            asr_model: "0.6b".into(),
            aligner_model: "ultra".into(),
            size_bytes: 1024,
            stages: Vec::new(),
        }
    }

    #[test]
    fn blank_history_search_is_not_an_active_query() {
        assert!(!history_query_active(""));
        assert!(!history_query_active("   \t"));
        assert!(history_query_active("sample"));
    }

    #[test]
    fn history_state_filters_and_selects_only_visible_rows() {
        let mut st = HistoryState::from_entries(vec![
            entry("1", "会议一", &["srt"]),
            entry("2", "访谈二", &["txt"]),
        ]);
        st.set_query("会议".into());
        assert_eq!(st.filtered().len(), 1);
        assert_eq!(st.filtered()[0].id, "1");

        st.toggle_all_filtered(true);
        assert_eq!(st.checked().len(), 1);
        assert!(st.checked().contains("1"));
    }

    #[test]
    fn a_single_row_export_scopes_the_popover_to_that_row() {
        let mut st = HistoryState::from_entries(vec![
            entry("1", "会议一", &["srt"]),
            entry("2", "访谈二", &["txt"]),
        ]);
        st.toggle_checked("2", true);

        let fx = st.begin_export_one("1");
        assert!(fx.notify);
        let export = st.export().expect("single-row export opened");
        assert_eq!(export.ids, vec!["1".to_owned()]);
        assert!(!export.from_selection, "单行导出不该清空用户勾选");
        assert!(export.available.contains("srt"));
        assert_eq!(st.checked().len(), 1, "打开单行导出不该改勾选");
    }

    #[test]
    fn a_single_row_export_uses_only_that_rows_formats() {
        let mut st = HistoryState::from_entries(vec![
            entry("1", "会议一", &["srt"]),
            entry("2", "访谈二", &["txt"]),
        ]);
        st.begin_export_one("1");
        let formats = &st.export().expect("export open").available;
        assert!(formats.contains("srt"), "{formats:?}");
        assert!(formats.contains("txt"), "出字幕的记录也能导出纯文本");

        st.begin_export_one("missing");
        assert!(st.export().is_none(), "不存在的记录不该打开导出");
    }

    #[test]
    fn history_state_rejects_export_without_formats() {
        let mut st = HistoryState::from_entries(vec![entry("1", "空记录", &[])]);
        st.toggle_checked("1", true);
        let fx = st.begin_export();
        assert!(st.export().is_none());
        assert_eq!(fx.notice.as_ref().map(|n| n.kind), Some(NoticeKind::Warn));
    }

    /// 打开单行删除确认框时绝不能清空用户已有的多选勾选集合（TLA+ `InvCancelDeletePreservesSelection`）。
    #[test]
    fn single_delete_confirm_preserves_existing_multi_selection() {
        let dir2 = std::env::temp_dir().join(format!("oneasr-hist-del-{}", std::process::id()));
        std::fs::create_dir_all(&dir2).unwrap();
        let mut e2 = entry("2", "访谈二", &["txt"]);
        e2.dir = dir2.clone();
        let mut st = HistoryState::from_entries(vec![entry("1", "会议一", &["srt"]), e2]);
        st.toggle_checked("1", true);

        assert!(st.prepare_delete_single("2").is_some());
        assert!(
            st.checked().contains("1") && !st.checked().contains("2"),
            "仅仅打开单行删除弹窗绝不能破坏原有勾选"
        );

        let _ = st.delete_single_now("2");
        assert!(st.checked().contains("1"), "确认删第 2 条后第 1 条勾选仍在");
        assert_eq!(st.entries().len(), 1);
        assert!(!dir2.exists(), "确认删除的目录应被真实删掉");
    }
}

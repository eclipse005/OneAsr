use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::Path;
use std::rc::Rc;

use gpui_kit::base::VirtualListScrollHandle;
use gpui_kit::component::WindowExt as _;
use gpui_kit::*;

use crate::app::confirm::{Confirm, ConfirmKind};
use crate::app::effects::{AppCommand, AppEffects};
use crate::app::{Notice, OneAsrApp};
use crate::history::HistoryEntry;
use crate::i18n::L;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HistoryExportPick {
    pub formats: BTreeSet<String>,
    pub ids: Vec<String>,
    pub clear_selection: bool,
}

pub(crate) struct HistoryExport {
    pub(crate) formats: BTreeSet<String>,
    pub(crate) available: BTreeSet<String>,
    pub(crate) ids: Vec<String>,
    pub(crate) from_selection: bool,
}

pub(crate) fn history_query_active(query: &str) -> bool {
    !query.trim().is_empty()
}

/// (归一化 query, entries 修订号, 命中的条目索引)。
type FilteredCache = Option<(String, u64, Rc<Vec<usize>>)>;

#[derive(Default)]
pub(crate) struct HistoryState {
    entries: Vec<HistoryEntry>,
    checked: BTreeSet<String>,
    query: String,
    export: Option<HistoryExport>,
    /// 每条条目的小写搜索面，与 entries 一一平行，条目增删时同步维护。
    /// 原先 filtered() 每次对全部条目逐个 to_lowercase，页头渲染每帧都触发。
    haystacks: Vec<String>,
    /// entries 的修订号，只在条目增删时递增；filtered 缓存以 (query, revision) 为键。
    revision: u64,
    filtered_cache: RefCell<FilteredCache>,
}

fn haystack_of(entry: &HistoryEntry) -> String {
    format!(
        "{}\n{}\n{}\n{}",
        entry.name.to_lowercase(),
        entry.source.to_string_lossy().to_lowercase(),
        entry.day,
        entry.created_at.to_lowercase(),
    )
}

impl HistoryState {
    pub(crate) fn load() -> Self {
        Self::from_entries(crate::history::load_all(&crate::history::root_dir()))
    }

    pub(crate) fn from_entries(entries: Vec<HistoryEntry>) -> Self {
        let haystacks = entries.iter().map(haystack_of).collect();
        Self {
            entries,
            checked: BTreeSet::new(),
            query: String::new(),
            export: None,
            haystacks,
            revision: 0,
            filtered_cache: RefCell::new(None),
        }
    }

    #[cfg(test)]
    pub(crate) fn entries(&self) -> &[HistoryEntry] {
        &self.entries
    }

    /// 全部条目（新→旧，与历史页列表同序）：字幕编辑页挑历史结果时用。
    pub(crate) fn all_entries(&self) -> &[HistoryEntry] {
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
        self.export = None;
        if !self.checked.is_empty() {
            let visible: BTreeSet<_> = self.filtered().into_iter().map(|e| e.id.clone()).collect();
            self.checked.retain(|id| visible.contains(id));
        }
    }

    pub(crate) fn clear_query(&mut self) {
        self.query.clear();
        self.export = None;
    }

    pub(crate) fn search_active(&self) -> bool {
        history_query_active(&self.query)
    }

    pub(crate) fn filtered(&self) -> Vec<&HistoryEntry> {
        debug_assert_eq!(self.haystacks.len(), self.entries.len());
        let query = self.query.trim().to_lowercase();
        let indices = {
            let mut cache = self.filtered_cache.borrow_mut();
            let hit = cache
                .as_ref()
                .filter(|(q, rev, _)| *q == query && *rev == self.revision)
                .map(|(_, _, indices)| indices.clone());
            match hit {
                Some(indices) => indices,
                None => {
                    let indices: Vec<usize> = if query.is_empty() {
                        (0..self.entries.len()).collect()
                    } else {
                        self.haystacks
                            .iter()
                            .enumerate()
                            .filter(|(_, haystack)| haystack.contains(&query))
                            .map(|(ix, _)| ix)
                            .collect()
                    };
                    let indices = Rc::new(indices);
                    *cache = Some((query, self.revision, indices.clone()));
                    indices
                }
            }
        };
        indices.iter().map(|&ix| &self.entries[ix]).collect()
    }

    pub(crate) fn toggle_checked(&mut self, id: &str, on: bool) {
        if on {
            self.checked.insert(id.to_owned());
        } else {
            self.checked.remove(id);
        }
    }

    pub(crate) fn set_checked(&mut self, checked: BTreeSet<String>) {
        self.checked = checked;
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

    /// 历史页工具条与底栏共用的（可见条数, 勾选条数）。
    pub(crate) fn visible_and_selected_counts(&self) -> (usize, usize) {
        (self.filtered().len(), self.selected_entries().len())
    }

    pub(crate) fn selected_entries(&self) -> Vec<&HistoryEntry> {
        self.entries
            .iter()
            .filter(|entry| self.checked.contains(&entry.id))
            .collect()
    }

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
        let mut errors = Vec::new();
        for entry in std::mem::take(&mut self.entries) {
            if entry.id == id {
                match crate::history::delete(&entry) {
                    Ok(()) => removed += 1,
                    Err(err) => {
                        crate::crashlog::log_warn(format!("history delete: {err}"));
                        kept.push(entry);
                        errors.push(err);
                    }
                }
            } else {
                kept.push(entry);
            }
        }
        self.entries = kept;
        self.haystacks = self.entries.iter().map(haystack_of).collect();
        self.revision += 1;
        self.export = None;
        self.checked.remove(id);
        delete_notice(removed, &errors)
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
        let mut errors = Vec::new();
        for entry in std::mem::take(&mut self.entries) {
            if ids.contains(&entry.id) {
                match crate::history::delete(&entry) {
                    Ok(()) => removed += 1,
                    Err(err) => {
                        crate::crashlog::log_warn(format!("history delete: {err}"));
                        kept.push(entry);
                        errors.push(err);
                    }
                }
            } else {
                kept.push(entry);
            }
        }
        self.entries = kept;
        self.haystacks = self.entries.iter().map(haystack_of).collect();
        self.revision += 1;
        self.export = None;
        self.checked.clear();
        delete_notice(removed, &errors)
    }

    pub(crate) fn begin_export(&mut self) -> AppEffects {
        let ids = self
            .selected_entries()
            .iter()
            .map(|entry| entry.id.clone())
            .collect();
        self.begin_export_for_ids(ids, true)
    }

    pub(crate) fn begin_export_one(&mut self, id: &str) -> AppEffects {
        self.begin_export_for_ids(vec![id.to_owned()], false)
    }

    fn begin_export_for_ids(&mut self, ids: Vec<String>, from_selection: bool) -> AppEffects {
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
                let notice = if report.written == 0 && !report.errors.is_empty() {
                    Notice::error(crate::i18n::t(L::HISTORY_EXPORT_FAILED))
                        .with_detail(report.errors.join("; "))
                } else {
                    let notice = Notice::ok_sticky(crate::i18n::history_exported(
                        report.written,
                        report.skipped,
                    ));
                    if report.errors.is_empty() {
                        notice
                    } else {
                        notice.with_detail(report.errors.join("; "))
                    }
                };
                AppEffects::notice(notice)
            }
            Err(err) => AppEffects::notice(Notice::error(err)),
        }
    }

    pub(crate) fn push_entry(&mut self, entry: HistoryEntry) {
        let haystack = haystack_of(&entry);
        self.entries.insert(0, entry);
        self.haystacks.insert(0, haystack);
        self.revision += 1;
    }
}

fn delete_notice(removed: usize, errors: &[String]) -> AppEffects {
    if errors.is_empty() {
        return AppEffects::notice(Notice::info(crate::i18n::history_deleted(removed)));
    }
    AppEffects::notice(
        Notice::error(crate::i18n::t(L::HISTORY_DELETE_FAILED)).with_detail(format!(
            "{}; {}",
            crate::i18n::history_deleted(removed),
            errors.join("; ")
        )),
    )
}

#[derive(Clone)]
pub(crate) enum HistoryEvent {
    Notice(Notice),
    GoToQueue,
    OpenSubtitle(String),
    SyncChrome,
}

impl EventEmitter<HistoryEvent> for HistoryView {}

#[derive(Clone, Debug)]
struct HistorySwipe {
    anchor_id: String,
    last_id: String,
    base_checked: BTreeSet<String>,
    target_checked: bool,
    active: bool,
}

pub(crate) struct HistoryView {
    state: HistoryState,
    focus: FocusHandle,
    scroll: VirtualListScrollHandle,
    detail_scroll: ScrollHandle,
    search_input: Option<Entity<gpui_kit::component::input::InputState>>,
    search_sub: Option<Subscription>,
    /// 右键菜单正指着的那一行（行 id 与按下时的指针位置）。
    ///
    /// 菜单打开时 gpui-kit 在窗口上铺一层屏障，行元素脱离 hover 路径，
    /// 底色会立刻变回去、看着像没选中；这里记下目标行，渲染时给它常驻
    /// 底色。指针位置给「导出这一行」的浮层当锚点（从右键处展开）。
    menu_target: Option<(String, Point<Pixels>)>,
    /// 导出浮层展开点（窗口坐标）：单行按钮、右键菜单、工具栏按钮的点击位置。
    /// 浮层触发器是根上的隐形锚点，靠它定位，而不是固定挂在工具栏按钮上。
    export_anchor: Option<Point<Pixels>>,
    anchor: Option<String>,
    cursor: Option<String>,
    preview_cache: Option<(String, Option<crate::history::HistoryPreview>)>,
    timeline_source_cache: Option<(String, Option<crate::history::TimelineSourceSnapshot>)>,
    editable: bool,
    swipe: Option<HistorySwipe>,
    suppress_click: bool,
    last_scroll: Option<Point<Pixels>>,
}

impl HistoryView {
    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        Self::from_state(HistoryState::load(), cx)
    }

    pub(crate) fn from_state(state: HistoryState, cx: &mut Context<Self>) -> Self {
        Self {
            state,
            focus: cx.focus_handle(),
            scroll: VirtualListScrollHandle::new(),
            detail_scroll: ScrollHandle::new(),
            search_input: None,
            search_sub: None,
            menu_target: None,
            export_anchor: None,
            anchor: None,
            cursor: None,
            preview_cache: None,
            timeline_source_cache: None,
            editable: false,
            swipe: None,
            suppress_click: false,
            last_scroll: None,
        }
    }

    pub(crate) fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    pub(crate) fn state(&self) -> &HistoryState {
        &self.state
    }

    pub(crate) fn scroll(&self) -> &VirtualListScrollHandle {
        &self.scroll
    }

    pub(crate) fn detail_scroll(&self) -> &ScrollHandle {
        &self.detail_scroll
    }

    pub(crate) fn search_input(&self) -> Option<&Entity<gpui_kit::component::input::InputState>> {
        self.search_input.as_ref()
    }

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
        self.anchor = None;
        self.cursor = None;
        cx.notify();
    }

    #[cfg(test)]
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

    pub(crate) fn begin_export_one(
        &mut self,
        id: &str,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> AppEffects {
        self.export_anchor = Some(at);
        let fx = self.state.begin_export_one(id);
        if let Some(notice) = fx.notice.clone() {
            cx.emit(HistoryEvent::Notice(notice));
        }
        cx.notify();
        cx.emit(HistoryEvent::SyncChrome);
        fx
    }

    pub(crate) fn begin_export_checked_at(
        &mut self,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> AppEffects {
        self.export_anchor = Some(at);
        let fx = self.state.begin_export();
        if let Some(notice) = fx.notice.clone() {
            cx.emit(HistoryEvent::Notice(notice));
        }
        cx.notify();
        cx.emit(HistoryEvent::SyncChrome);
        fx
    }

    pub(crate) fn prepare_delete_checked(&self) -> Option<Confirm> {
        self.state.prepare_delete_checked()
    }

    pub(crate) fn delete_checked_now(&mut self, cx: &mut Context<Self>) -> AppEffects {
        self.preview_cache = None;
        let fx = self.state.delete_checked_now();
        cx.notify();
        fx
    }

    #[cfg(test)]
    pub(crate) fn set_query_for_test(&mut self, query: &str, cx: &mut Context<Self>) {
        self.state.set_query(query.to_owned());
        cx.notify();
    }

    pub(crate) fn on_clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.clear_query();
        if let Some(state) = self.search_input.as_ref() {
            state.update(cx, |input, cx| input.set_value("", window, cx));
        }
        cx.emit(HistoryEvent::SyncChrome);
        cx.notify();
    }

    pub(crate) fn search_is_focused(&self, window: &Window, cx: &App) -> bool {
        self.search_input
            .as_ref()
            .is_some_and(|input| input.read(cx).focus_handle(cx).is_focused(window))
    }

    /// 搜索框上的 Esc：有查询先清查询，否则把焦点还给历史列表；
    /// 绝不能顺手把勾选行也清掉。
    pub(crate) fn on_search_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.search_active() {
            self.on_clear_search(window, cx);
            return;
        }
        self.focus.focus(window, cx);
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn on_toggle_row_checked(&mut self, id: &str, on: bool, cx: &mut Context<Self>) {
        if self.consume_row_swipe_click() {
            return;
        }
        self.menu_target = None;
        self.state.toggle_checked(id, on);
        self.anchor = Some(id.to_owned());
        cx.emit(HistoryEvent::SyncChrome);
        cx.notify();
    }

    pub(crate) fn on_row_click(
        &mut self,
        id: &str,
        shift: bool,
        toggle: bool,
        cx: &mut Context<Self>,
    ) {
        if !self.consume_row_swipe_click() {
            self.select(id, shift, toggle, cx);
        }
    }

    fn select(&mut self, id: &str, shift: bool, toggle: bool, cx: &mut Context<Self>) {
        self.menu_target = None;
        self.cursor = Some(id.to_owned());
        let range = if shift {
            let rows = self.state.filtered();
            let a = rows
                .iter()
                .position(|e| Some(&e.id) == self.anchor.as_ref());
            let b = rows.iter().position(|e| e.id == id);
            a.zip(b).map(|(a, b)| {
                rows[a.min(b)..=a.max(b)]
                    .iter()
                    .map(|e| e.id.clone())
                    .collect()
            })
        } else {
            None
        };
        if let Some(range) = range {
            self.state.set_checked(range);
        } else {
            self.anchor = Some(id.to_owned());
            if toggle && !shift {
                self.state
                    .toggle_checked(id, !self.state.checked.contains(id));
            } else {
                self.state.set_checked(BTreeSet::from([id.to_owned()]));
            }
        }
        cx.emit(HistoryEvent::SyncChrome);
        cx.notify();
    }

    pub(crate) fn move_selection(&mut self, delta: isize, extend: bool, cx: &mut Context<Self>) {
        let rows = self.state.filtered();
        let current = rows
            .iter()
            .position(|e| Some(&e.id) == self.cursor.as_ref());
        let Some(next) = super::queue::next_selection(current, rows.len(), delta) else {
            return;
        };
        let ix = if extend && let Some(i) = current {
            i.saturating_add_signed(delta).min(rows.len() - 1)
        } else {
            next
        };
        // 每组前都有日期标题，包括首组。
        let headers = 1 + rows[..=ix]
            .windows(2)
            .filter(|pair| pair[0].day != pair[1].day)
            .count();
        let id = rows[ix].id.clone();
        self.select(&id, extend, false, cx);
        self.scroll
            .scroll_to_item(ix + headers, ScrollStrategy::Center);
    }

    pub(crate) fn preview(&self) -> Option<&crate::history::HistoryPreview> {
        self.preview_cache.as_ref()?.1.as_ref()
    }
    pub(crate) fn selected_timeline_source(
        &self,
    ) -> Option<crate::history::TimelineSourceSnapshot> {
        self.timeline_source_cache.as_ref().and_then(|(_, s)| *s)
    }
    pub(crate) fn editable(&self) -> bool {
        self.editable
    }

    pub(crate) fn copy_text(&self, id: &str, cx: &mut Context<Self>) {
        let text = self
            .state
            .entries
            .iter()
            .find(|e| e.id == id)
            .and_then(crate::history::read_plain_text);
        let notice = if let Some(text) = text {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            Notice::ok(crate::i18n::t(L::HISTORY_COPIED))
        } else {
            Notice::warn(crate::i18n::t(L::HISTORY_COPY_FAILED))
        };
        cx.emit(HistoryEvent::Notice(notice));
    }

    pub(crate) fn clear_checked(&mut self, cx: &mut Context<Self>) -> bool {
        if self.state.checked().is_empty() {
            return false;
        }
        self.state.set_checked(BTreeSet::new());
        self.anchor = None;
        self.cursor = None;
        cx.emit(HistoryEvent::SyncChrome);
        cx.notify();
        true
    }

    pub(crate) fn on_row_swipe_down(&mut self, id: &str, preserve: bool, cx: &mut Context<Self>) {
        self.clear_menu_target(cx);
        self.suppress_click = false;
        let base_checked = if preserve || self.state.checked.contains(id) {
            self.state.checked.clone()
        } else {
            BTreeSet::new()
        };
        let target_checked = !base_checked.contains(id);
        self.anchor = Some(id.to_owned());
        self.swipe = Some(HistorySwipe {
            anchor_id: id.to_owned(),
            last_id: id.to_owned(),
            base_checked,
            target_checked,
            active: false,
        });
    }

    pub(crate) fn on_row_swipe_move(
        &mut self,
        id: &str,
        pressed_left: bool,
        cx: &mut Context<Self>,
    ) {
        if !pressed_left {
            self.suppress_click = false;
            self.swipe = None;
            return;
        }
        let Some(swipe) = self.swipe.as_mut() else {
            return;
        };
        if swipe.last_id == id {
            return;
        }
        let ordered: Vec<String> = self
            .state
            .filtered()
            .into_iter()
            .map(|entry| entry.id.clone())
            .collect();
        let Some(anchor_ix) = ordered.iter().position(|x| x == &swipe.anchor_id) else {
            self.swipe = None;
            return;
        };
        let Some(target_ix) = ordered.iter().position(|x| x == id) else {
            return;
        };
        swipe.last_id = id.to_owned();
        swipe.active = true;
        self.cursor = Some(id.to_owned());
        let lo = anchor_ix.min(target_ix);
        let hi = anchor_ix.max(target_ix);
        let mut next = swipe.base_checked.clone();
        for item_id in &ordered[lo..=hi] {
            if swipe.target_checked {
                next.insert(item_id.clone());
            } else {
                next.remove(item_id);
            }
        }
        self.state.set_checked(next);
        cx.emit(HistoryEvent::SyncChrome);
        cx.notify();
    }

    pub(crate) fn consume_row_swipe_click(&mut self) -> bool {
        std::mem::take(&mut self.suppress_click) || self.swipe.take().is_some_and(|s| s.active)
    }

    pub(crate) fn end_row_swipe(&mut self) {
        self.suppress_click = self.swipe.take().is_some_and(|s| s.active);
    }

    /// 鼠标在各层之间松开：只清掉残存的 swipe，不动 suppress_click
    /// （列表自身已处理时，suppress_click 要留给紧随的 click）。
    pub(crate) fn clear_row_swipe(&mut self) {
        self.swipe = None;
    }

    /// 鼠标在列表外松开 / 离开列表：清 swipe 也不吞下一次点击。
    pub(crate) fn cancel_row_swipe(&mut self) {
        self.swipe = None;
        self.suppress_click = false;
    }

    /// 当前右键菜单指着的行（没有打开菜单时为 `None`）。
    pub(crate) fn menu_target(&self) -> Option<&str> {
        self.menu_target.as_ref().map(|(id, _)| id.as_str())
    }

    /// 右键按下时的指针位置：菜单项触发的浮层从这里展开。
    pub(crate) fn menu_target_point(&self) -> Option<Point<Pixels>> {
        self.menu_target.as_ref().map(|(_, at)| *at)
    }

    /// 行上右键按下：记下菜单目标（行底色常驻到菜单收起）。
    pub(crate) fn on_row_context_down(
        &mut self,
        id: &str,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let next = Some((id.to_owned(), at));
        if self.menu_target != next {
            self.menu_target = next;
            cx.notify();
        }
    }

    /// 导出浮层的展开点；从没打开过时在窗口原点（浮层不渲染，无所谓）。
    pub(crate) fn export_anchor(&self) -> Point<Pixels> {
        self.export_anchor.unwrap_or_else(|| point(px(0.), px(0.)))
    }

    /// 菜单目标收起（菜单项被点、日头被点等收尾路径共用）。
    pub(crate) fn clear_menu_target(&mut self, cx: &mut Context<Self>) {
        if self.menu_target.take().is_some() {
            cx.notify();
        }
    }

    pub(crate) fn on_open_dir(&mut self, dir: &Path, cx: &mut Context<Self>) {
        if let Err(err) = crate::shell::open_dir(dir) {
            cx.emit(HistoryEvent::Notice(Notice::error(err)));
        }
    }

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
                        this.preview_cache = None;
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

    pub(crate) fn on_delete_checked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(confirm) = self.state.prepare_delete_checked() else {
            return;
        };
        if window.has_active_dialog(cx) {
            return;
        }
        let weak = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let weak = weak.clone();
            alert
                .confirm()
                .title(confirm.title.clone())
                .description(confirm.body.clone())
                .ok_text(confirm.primary.clone())
                .ok_variant(gpui_kit::component::button::ButtonVariant::Danger)
                .cancel_text(confirm.cancel.clone())
                .on_ok(move |_, _, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.preview_cache = None;
                        let fx = this.state.delete_checked_now();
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
        let viewport = window.viewport_size();
        let resized = {
            let last = window.use_keyed_state("history-viewport", cx, |_, _| {
                std::cell::Cell::new(viewport)
            });
            let last = last.read(cx);
            let changed = last.get() != viewport;
            if changed {
                last.set(viewport);
            }
            changed
        };
        if resized {
            self.dismiss_export(cx);
        }
        let offset = self.scroll.offset();
        if self.last_scroll.is_some_and(|last| last != offset) {
            self.dismiss_export(cx);
        }
        self.last_scroll = Some(offset);
        if let [entry] = self.state.selected_entries().as_slice() {
            let editable = crate::history::can_open_in_editor(entry);
            let stale = self
                .preview_cache
                .as_ref()
                .is_none_or(|(id, _)| id != &entry.id)
                || self.editable != editable;
            if stale {
                self.editable = editable;
                self.preview_cache =
                    Some((entry.id.clone(), crate::history::load_preview(entry, 4)));
                self.detail_scroll.set_offset(point(px(0.), px(0.)));
            }
            if self
                .timeline_source_cache
                .as_ref()
                .is_none_or(|(id, _)| id != &entry.id)
            {
                self.timeline_source_cache = Some((
                    entry.id.clone(),
                    crate::history::load_timeline_source(entry),
                ));
            }
        } else {
            if self.preview_cache.take().is_some() {
                self.editable = false;
            }
            self.timeline_source_cache = None;
        }
        crate::ui::history::render_view(self, window, cx)
    }
}

impl OneAsrApp {
    pub(crate) fn history_view(&self) -> &Entity<HistoryView> {
        &self.history
    }

    pub(super) fn on_history_event(
        &mut self,
        event: &HistoryEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            HistoryEvent::Notice(notice) => {
                self.notice = Some(notice.clone());
                cx.notify();
            }
            HistoryEvent::OpenSubtitle(id) => {
                self.open_history_subtitle(id, window, cx);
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

    pub(crate) fn ensure_history_sub(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.history_sub.is_none() {
            self.history_sub = Some(cx.subscribe_in(
                &self.history,
                window,
                |this, _, event, window, cx| this.on_history_event(event, window, cx),
            ));
        }
    }

    pub(crate) fn ensure_history_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ensure_history_sub(window, cx);
        self.history
            .update(cx, |view, cx| view.ensure_search(window, cx));
    }

    pub(crate) fn toggle_all_history(&mut self, on: bool, cx: &mut Context<Self>) {
        self.history.update(cx, |view, cx| view.toggle_all(on, cx));
        cx.notify();
    }

    /// 从历史页打开一条成品字幕：先做脏检查/放弃确认，确认通过前绝不切页
    /// （切页会退出全屏预览并停掉播放，取消确认不能把用户搁在错页上）。
    pub(crate) fn open_history_subtitle(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let request = super::subtitle_edit::SubtitleOpenRequest::HistoryDone(id.to_owned());
        if !self.try_commit_subtitle_edit(cx) {
            return;
        }
        if self.subtitle_dirty() {
            self.present_confirm(
                window,
                cx,
                super::subtitle_edit::discard_subtitle_confirm(request),
            );
            return;
        }
        self.go_screen(crate::ui::Screen::SubtitleEdit, window, cx);
        self.load_subtitle(request, cx);
    }

    pub(crate) fn end_history_row_swipe(&mut self, cx: &mut Context<Self>) {
        self.history.update(cx, |view, _| view.clear_row_swipe());
    }

    pub(crate) fn cancel_history_row_swipe(&mut self, cx: &mut Context<Self>) {
        self.history.update(cx, |view, _| view.cancel_row_swipe());
    }

    #[cfg(test)]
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
        // 与其他文件/目录选择器一致：已有一个对话框在等时不重复弹、也不报错。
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
        history: &crate::history::RunHistorySnapshot,
        cx: &mut Context<Self>,
    ) {
        let (Some(task), Some(output)) = (self.queue.find_task(id).cloned(), output) else {
            return;
        };
        match crate::history::record_success(
            &task,
            output,
            timeline,
            process_sec,
            &history.settings,
            &crate::history::root_dir(),
            history.timeline_source,
        ) {
            Ok(entry) => {
                self.history
                    .update(cx, |view, cx| view.push_entry(entry, cx));
            }
            Err(err) => crate::crashlog::log_warn(format!("history: {err}")),
        }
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
        st.toggle_all_filtered(true);
        st.set_query("会议".into());
        assert!(!st.checked().contains("2"));
        assert_eq!(st.filtered().len(), 1);
        assert_eq!(st.filtered()[0].id, "1");

        st.toggle_all_filtered(true);
        assert_eq!(st.checked().len(), 1);
        assert!(st.checked().contains("1"));
    }

    #[test]
    fn filtered_cache_tracks_query_and_entry_changes() {
        let mut st = HistoryState::from_entries(vec![
            entry("1", "会议一", &["srt"]),
            entry("2", "访谈二", &["txt"]),
        ]);
        st.set_query("会议".into());
        assert_eq!(st.filtered()[0].id, "1");
        // 同 query 二次取用结果必须不变。
        assert_eq!(st.filtered()[0].id, "1");

        // query 变更必须绕过任何缓存。
        st.set_query("访谈".into());
        assert_eq!(st.filtered()[0].id, "2");

        // 大小写不敏感：路径里的 /media/ 对大写 query 也要命中。
        st.set_query("MEDIA".into());
        assert_eq!(st.filtered().len(), 2);

        // 新增条目后当前 query 的结果必须跟着变（缓存失效点）。
        st.set_query("新会议".into());
        assert!(st.filtered().is_empty());
        st.push_entry(entry("3", "新会议三", &["srt"]));
        assert_eq!(st.filtered().len(), 1);
        assert_eq!(st.filtered()[0].id, "3");

        st.clear_query();
        assert_eq!(st.filtered().len(), 3);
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

    #[test]
    fn deleting_a_missing_directory_entry_clears_the_row_as_removed() {
        let missing =
            std::env::temp_dir().join(format!("oneasr-hist-missing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&missing);
        let mut e = entry("gone", "gone", &["srt"]);
        e.dir = missing;
        let mut st = HistoryState::from_entries(vec![e]);
        let fx = st.delete_single_now("gone");
        assert!(st.entries().is_empty(), "磁盘已不存在的行必须能清掉");
        assert_eq!(
            fx.notice.as_ref().map(|n| n.kind),
            Some(NoticeKind::Info),
            "真删掉了就该报已删除，而不是报错"
        );
    }

    #[test]
    fn a_real_delete_error_keeps_the_row_and_reports_an_error_with_detail() {
        let path =
            std::env::temp_dir().join(format!("oneasr-hist-not-a-dir-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        std::fs::write(&path, b"not a directory").unwrap();
        let mut e = entry("stuck", "stuck", &["srt"]);
        e.dir = path.clone();
        let mut st = HistoryState::from_entries(vec![e]);
        let fx = st.delete_single_now("stuck");
        assert_eq!(st.entries().len(), 1, "删失败的条目必须留在列表里");
        let notice = fx.notice.expect("要有错误提示");
        assert_eq!(notice.kind, NoticeKind::Error, "不能假报成功：{notice:?}");
        assert!(
            notice.detail.as_deref().is_some_and(|d| !d.is_empty()),
            "错误提示要带具体原因：{notice:?}"
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn export_popover_dismisses_on_query_and_delete() {
        let root =
            std::env::temp_dir().join(format!("oneasr-hist-export-dismiss-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let mut e = entry("keep", "会议", &["srt"]);
        e.dir = root.join("keep");
        std::fs::create_dir_all(&e.dir).unwrap();
        let mut st = HistoryState::from_entries(vec![e]);
        st.begin_export_one("keep");
        assert!(st.export().is_some());
        st.set_query("会".into());
        assert!(st.export().is_none(), "改搜索词应关闭导出浮层");

        st.begin_export_one("keep");
        assert!(st.export().is_some());
        let _ = st.delete_single_now("keep");
        assert!(st.export().is_none(), "删除行应关闭导出浮层");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn timeline_export_failure_surfaces_an_error_notice_with_detail() {
        let root =
            std::env::temp_dir().join(format!("oneasr-hist-export-error-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let mut e = entry("broken", "broken", &["srt"]);
        e.dir = root.join("broken");
        e.has_timeline = true;
        std::fs::create_dir_all(&e.dir).unwrap();
        let mut st = HistoryState::from_entries(vec![e]);
        let fx = st.export_to(
            &root.join("dest"),
            std::collections::BTreeSet::from(["srt".to_string()]),
            &["broken".to_string()],
            false,
        );
        let notice = fx.notice.expect("失败要有提示");
        assert_eq!(notice.kind, NoticeKind::Error, "{notice:?}");
        assert!(notice.detail.is_some(), "失败原因不能丢：{notice:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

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
